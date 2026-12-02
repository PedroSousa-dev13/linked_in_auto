use crate::browser::{self, eval, sleep_rand, wait_for};
use crate::config::Config;
use crate::countries;
use crate::logging::{LogEntry, Logger};
use crate::pending::{PendingQuestion, PendingStore};
use crate::profile::Profile;
use crate::search::SearchSelection;
use crate::ui::UiEvent;
use anyhow::{bail, Result};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

// ---------------------------------------------------------------------------
// Status de cada vaga processada
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Sent,
    DryRun,
    Listed,
    SkippedApplied,
    SkippedKeyword,
    SkippedCountry,
    NoEasyApply,
    NeedsAnswers,
    Failed,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Status::Sent => "SENT",
            Status::DryRun => "DRY_RUN",
            Status::Listed => "LISTED",
            Status::SkippedApplied => "SKIPPED_ALREADY_APPLIED",
            Status::SkippedKeyword => "SKIPPED_KEYWORD",
            Status::SkippedCountry => "SKIPPED_COUNTRY",
            Status::NoEasyApply => "NO_EASY_APPLY",
            Status::NeedsAnswers => "NEEDS_ANSWERS",
            Status::Failed => "FAILED",
        }
    }
}

#[derive(Debug, Default)]
pub struct RunState {
    pub processed: HashSet<String>,
    pub sent_today: u32,
    pub processed_cards: u32,
    pub skipped_cards: u32,
    pub failed_cards: u32,
}

#[derive(Debug, Clone, Default)]
struct JobContext {
    id: String,
    title: String,
    company: String,
    location: String,
    url: String,
}

#[derive(Debug, Clone)]
struct MissingQuestion {
    question: String,
    kind: String,
}

#[derive(Debug, Clone)]
struct ApplicationOutcome {
    status: Status,
    note: String,
    missing: Vec<MissingQuestion>,
}

pub fn now_str() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

// ---------------------------------------------------------------------------
// JavaScripts (executados dentro da página via CDP)
// ---------------------------------------------------------------------------

/// Lista os cards de vaga da página de resultados.
///
/// A UI nova do LinkedIn (2025/26) usa `componentkey="job-card-component-ref-<id>"`
/// e classes CSS ofuscadas (`ekf...`), sem `li[data-occludable-job-id]` nem
/// links `/jobs/view/` nos cards. O texto de cada card traz título, empresa e
/// localização em linhas consecutivas; o `data-occludable-job-id` fica como
/// fallback para a UI antiga.
const JS_CARDS: &str = r#"(() => {
  const clean = (s) => (s || '').replace(/[\u200b\u00a0]/g, ' ').replace(/\s+/g, ' ').trim();
  const META = /^(selecionada|selecionado)\b|\bex-alunos\b|\bex-funcion|\btrabalham aqui\b|\banunciad[ao]\b|\bh[áa] \d|\bpromovid[ao]\b|\bvaga verificada\b|^visto$|^vista$|\bseja uma das primeiras\b|\bcandidatura simplificada\b|\beasy apply\b|\bcandidatura enviada\b|\bcandidatura submetida\b|^·$/i;

  const parseNew = (el, id) => {
    const lines = (el.innerText || '').split('\n').map(clean).filter(l => l && l !== '·');
    let title = lines[0] || '';
    title = title.replace(/^(selecionada|selecionado),?\s*/i, '')
                 .replace(/\s*\(vaga verificada\)\s*$/i, '')
                 .trim();
    if (!title) title = clean((el.querySelector('h2, h3, strong') || {}).innerText);
    let company = '';
    let location = '';
    for (let i = 1; i < lines.length; i++) {
      const l = lines[i];
      if (l === title || META.test(l)) continue;
      if (!company) { company = l; continue; }
      location = l;
      break;
    }
    const text = el.innerText || '';
    return {
      id,
      title,
      company,
      location,
      url: 'https://www.linkedin.com/jobs/view/' + id + '/',
      easy: /candidatura simplificada|easy apply/i.test(text),
      applied: /candidatura enviada|candidatura submetida|\bapplied\b/i.test(text)
    };
  };

  const cards = Array.from(document.querySelectorAll('[componentkey^="job-card-component-ref-"]'));
  const seen = new Set();
  const out = [];
  for (const el of cards) {
    const id = (el.getAttribute('componentkey') || '').replace('job-card-component-ref-', '');
    if (!id || seen.has(id)) continue;
    const c = parseNew(el, id);
    if (!c.title) continue;
    seen.add(id);
    out.push(c);
  }
  if (out.length) return out;

  const items = Array.from(document.querySelectorAll('li[data-occludable-job-id]'));
  return items.map(li => {
    const link = li.querySelector('a[href*="/jobs/view/"]');
    const titleEl = li.querySelector('.job-card-list__title, .artdeco-entity-lockup__title, .job-card-container__link');
    const companyEl = li.querySelector('.artdeco-entity-lockup__subtitle, .job-card-container__company-name');
    const locationEl = li.querySelector('.job-card-container__metadata-item, .artdeco-entity-lockup__caption, .job-card-container__metadata-wrapper, .job-card-list__footer-wrapper');
    const text = li.innerText || '';
    return {
      id: li.getAttribute('data-occludable-job-id') || '',
      title: ((titleEl && titleEl.innerText) || '').trim().split('\n')[0],
      company: ((companyEl && companyEl.innerText) || '').trim(),
      location: ((locationEl && locationEl.innerText) || '').trim().split('\n')[0],
      url: link ? link.href : '',
      easy: /easy apply|candidatura simplificada/i.test(text) || !!li.querySelector('.job-card-container__apply-method, .jobs-apply-button'),
      applied: /applied|candidatura enviada|candidatura submetida/i.test(text)
    };
  }).filter(c => c.id);
})()"#;

/// Expressão JS usada para esperar a lista de vagas carregar.
const JS_HAS_CARDS: &str = r#"(document.querySelectorAll('[componentkey^="job-card-component-ref-"]').length + document.querySelectorAll('li[data-occludable-job-id]').length) > 0"#;

const JS_CARD_COUNT: &str = r#"(document.querySelectorAll('[componentkey^="job-card-component-ref-"]').length || document.querySelectorAll('li[data-occludable-job-id]').length)"#;

/// Abre (clica) um card de vaga pelo id.
const JS_OPEN_CARD: &str = r#"(() => {
  let el = document.querySelector('[componentkey="job-card-component-ref-__JOB_ID__"]');
  if (!el) el = document.querySelector('li[data-occludable-job-id="__JOB_ID__"]');
  if (!el) return false;
  el.scrollIntoView({ block: 'center' });
  const link = el.querySelector('a[href*="/jobs/view/"]');
  (link || el).click();
  return true;
})()"#;

/// Lê título/empresa/localização do painel de detalhes e verifica Easy Apply.
const JS_READ_DETAILS: &str = r#"(() => {
  const clean = (s) => (s || '').replace(/\s+/g, ' ').trim();
  const t = (document.querySelector('.job-details-jobs-unified-top-card__job-title, .jobs-unified-top-card__job-title') || {}).innerText
    || (document.querySelector('main h1') || {}).innerText || '';
  const sub = (document.querySelector('.job-details-jobs-unified-top-card__company-name, .jobs-unified-top-card__company-name, .jobs-unified-top-card__subtitle') || {}).innerText || '';
  const locEl = document.querySelector('.job-details-jobs-unified-top-card__primary-description-container, .jobs-unified-top-card__primary-description');
  let loc = (locEl && locEl.innerText) || '';

  // UI nova: sem `.job-details-*`; o separador " | " do título do documento tem
  // "Vaga | Empresa | LinkedIn" e o card selecionado tem as linhas todas.
  const parts = (document.title || '').split(' | ').map(clean).filter(Boolean);
  let title = clean(t) || (parts.length >= 2 ? parts[0] : '');
  let company = clean(sub) || (parts.length >= 3 ? parts[1] : '');
  if (!loc) {
    const META = /^(selecionada|selecionado)\b|\bex-alunos\b|\bex-funcion|\btrabalham aqui\b|\banunciad[ao]\b|\bh[áa] \d|\bpromovid[ao]\b|\bvaga verificada\b|^visto$|^vista$|\bseja uma das primeiras\b|\bcandidatura simplificada\b|\beasy apply\b|^·$/i;
    // Card selecionado (não o primeiro da lista): o LinkedIn marca-o com
    // aria-current/aria-selected ou pela linha que começa com o título.
    const all = Array.from(document.querySelectorAll('[componentkey^="job-card-component-ref-"]'));
    const sel = all.find(el => el.getAttribute('aria-current') === 'true'
      || el.getAttribute('aria-selected') === 'true'
      || el.querySelector('[aria-selected="true"], [aria-current="true"]'));
    const card = sel || all.find(el => (el.innerText || '').includes(title)) || all[0] || null;
    const lines = ((card && card.innerText) || '').split('\n').map(clean).filter(Boolean);
    const from = Math.max(0, lines.findIndex(l => l === title) + 1);
    const candidates = lines
      .slice(from)
      .filter(l => l !== title && l !== company && !META.test(l));
    loc = candidates[0] || '';
  }

  const hasEasy = Array.from(document.querySelectorAll('button')).some(b => {
    const s = ((b.innerText || '') + ' ' + (b.getAttribute('aria-label') || '')).toLowerCase();
    return s.includes('easy apply') || s.includes('candidatura simplificada');
  });
  return {
    title: clean(title),
    company: clean(company),
    location: clean(loc).split('\n')[0],
    easy: hasEasy
  };
})()"#;

/// Clica no botão Easy Apply do painel de detalhes.
///
/// Preferência pelo clique real (eventos de rato do CDP, ver
/// [`browser::click_button`]); este JS é só o fallback, porque o LinkedIn
/// ignora `element.click()` disparado por JavaScript na UI nova.
const JS_CLICK_EASY_APPLY: &str = r#"(() => {
  const btns = Array.from(document.querySelectorAll('button')).filter(b => {
    const s = ((b.innerText || '') + ' ' + (b.getAttribute('aria-label') || '')).toLowerCase();
    return s.includes('easy apply') || s.includes('candidatura simplificada');
  });
  const b = btns.find(b => !b.disabled && (b.offsetWidth || b.offsetHeight || b.getClientRects().length));
  if (!b) return false;
  b.scrollIntoView({ block: 'center' });
  b.click();
  return true;
})()"#;

/// Expressão que localiza o contentor do modal Easy Apply.
///
/// A UI nova (2026) usa o elemento nativo `<dialog>` do HTML em vez de
/// `div[role="dialog"]`. O placeholder `__MODAL__` é substituído por esta
/// expressão em cada bloco JS que precisa do modal.
const JS_FIND_MODAL: &str = r#"(() => {
  const visible = (el) => !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
  let open = Array.from(document.querySelectorAll('dialog[open]')).filter(visible);
  if (!open.length) open = Array.from(document.querySelectorAll('dialog')).filter(visible);
  if (open.length) return open[open.length - 1];
  const legacy = Array.from(document.querySelectorAll('div[role="dialog"], .jobs-easy-apply-modal')).filter(d => visible(d) || d.querySelector('.jobs-easy-apply-modal'));
  return legacy.length ? legacy[legacy.length - 1] : null;
})()"#;

/// True quando o modal Easy Apply já tem um botão de avanço/revisão/envio
/// visível. O LinkedIn abre o `<dialog>` primeiro e só depois carrega o passo.
const JS_FORM_READY: &str = r#"(() => {
  const visible = (el) => !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
  let m = Array.from(document.querySelectorAll('dialog[open]')).filter(visible).pop();
  if (!m) m = Array.from(document.querySelectorAll('div[role="dialog"], .jobs-easy-apply-modal')).filter(d => visible(d) || d.querySelector('.jobs-easy-apply-modal')).pop();
  if (!m) return false;
  const norm = (s) => (s || '').trim().toLowerCase().replace(/\s+/g, ' ').normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  return Array.from(m.querySelectorAll('button')).some(b => {
    const t = norm((b.innerText || '') + ' ' + (b.getAttribute('aria-label') || ''));
    return ['next', 'proxima', 'proximo', 'avancar', 'continuar', 'continue', 'seguinte', 'review', 'revisar', 'rever', 'avaliar', 'submit', 'enviar candidatura', 'submeter'].some(n => t.includes(n));
  });
})()"#;

/// Diagnóstico: lista os botões e o texto do modal, para registar quando um
/// passo não é reconhecido.
const JS_STEP_DEBUG: &str = r#"(() => {
  const visible = (el) => !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
  let m = Array.from(document.querySelectorAll('dialog[open]')).filter(visible).pop();
  if (!m) m = Array.from(document.querySelectorAll('div[role="dialog"], .jobs-easy-apply-modal')).filter(d => visible(d) || d.querySelector('.jobs-easy-apply-modal')).pop();
  if (!m) return { modal: false };
  return {
    modal: true,
    tag: m.tagName.toLowerCase(),
    buttons: Array.from(m.querySelectorAll('button')).map(b => ({
      t: (b.innerText || '').trim(),
      aria: (b.getAttribute('aria-label') || '').trim(),
      vis: visible(b),
      dis: b.disabled
    })),
    text: (m.innerText || '').replace(/\s+/g, ' ').slice(0, 300)
  };
})()"#;

/// Um passo do formulário Easy Apply:
/// 1) procura campos vazios e preenche com `profile.json`;
/// 2) verifica uploads pendentes (o CV é anexado pelo Rust via CDP);
/// 3) clica Next/Review (nunca Submit — isso fica a cargo do Rust).
/// Devolve `{ ok, action?, missing?, error? }`.
const JS_FILL_STEP_TEMPLATE: &str = r#"(() => {
  const norm = (s) => (s || '').trim().toLowerCase().replace(/\s+/g, ' ').normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  const visible = (el) => !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
  const dialog = __MODAL__;
  if (!dialog) return { ok: false, error: 'modal do Easy Apply nao encontrado' };

  const ANSWERS = __ANSWERS__;
  const CHOICES = __CHOICES__;

  const findAnswer = (text) => {
    const t = norm(text);
    return ANSWERS.find(a => (a.match || []).some(m => t.includes(norm(m))));
  };
  const findChoice = (text) => {
    const t = norm(text);
    return CHOICES.find(c => (c.match || []).some(m => t.includes(norm(m))));
  };

  const setNativeValue = (el, value) => {
    const proto = el.tagName === 'TEXTAREA' ? window.HTMLTextAreaElement.prototype : window.HTMLInputElement.prototype;
    const desc = Object.getOwnPropertyDescriptor(proto, 'value');
    if (desc && desc.set) desc.set.call(el, value); else el.value = value;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };

  const groupOf = (el) => el.closest('.jobs-easy-apply-form-element')
    || el.closest('.artdeco-text-input--container')
    || el.closest('.artdeco-form-component')
    || el.closest('div[class*="form-elem"]')
    || el.closest('label')
    || el.parentElement;

  const textOf = (el) => {
    const g = groupOf(el);
    const l = g && g.querySelector('label');
    if (l && l.innerText && l.innerText.trim()) return l.innerText;
    if (el.getAttribute('aria-label')) return el.getAttribute('aria-label');
    if (el.getAttribute('placeholder')) return el.getAttribute('placeholder');
    const labelledBy = el.getAttribute('aria-labelledby');
    if (labelledBy) {
      const label = document.getElementById(labelledBy);
      if (label && label.innerText) return label.innerText;
    }
    return g ? (g.innerText || '').slice(0, 250) : '';
  };

  const missing = [];
  const addMissing = (label, kind) => {
    const t = (label || '').replace(/\s+/g, ' ').trim().slice(0, 180);
    if (t && !missing.some(m => m.question === t)) missing.push({ question: t, kind: kind || 'text' });
  };

  // 1) campos de texto
  // O LinkedIn marca obrigatoriedade com `*` no rótulo, não no DOM.
  const looksRequired = (text) => /\*\s*$/.test((text || '').trim());
  const fields = Array.from(dialog.querySelectorAll('input, textarea')).filter(el => {
    const t = (el.getAttribute('type') || 'text').toLowerCase();
    return visible(el) && !el.disabled && !el.readOnly
      && !['hidden', 'checkbox', 'radio', 'file', 'button', 'submit', 'search'].includes(t);
  });
  for (const el of fields) {
    if ((el.value || '').trim()) continue;
    const label = textOf(el);
    const ans = findAnswer(label);
    if (ans) { setNativeValue(el, ans.value); continue; }
    const req = el.required || el.getAttribute('aria-required') === 'true' || looksRequired(label);
    if (req) addMissing(label || el.name || el.id || 'campo obrigatorio', 'text');
  }

  // 2) selects
  const selects = Array.from(dialog.querySelectorAll('select')).filter(el => visible(el) && !el.disabled);
  for (const sel of selects) {
    if (sel.value && sel.value.trim() !== '') continue;
    const label = textOf(sel);
    const ans = findAnswer(label);
    if (ans) {
      const wanted = norm(ans.value);
      const opt = Array.from(sel.options).find(o => norm(o.textContent).includes(wanted));
      if (opt) {
        sel.value = opt.value;
        sel.dispatchEvent(new Event('change', { bubbles: true }));
        continue;
      }
    }
    const req = sel.required || sel.getAttribute('aria-required') === 'true' || looksRequired(label);
    if (req) addMissing(label || 'lista de opcoes obrigatoria', 'choice');
  }

  // 3) grupos radio/checkbox dentro de fieldset
  const fieldsets = Array.from(dialog.querySelectorAll('fieldset')).filter(fs => visible(fs) || fs.querySelector('legend'));
  for (const fs of fieldsets) {
    const chosen = Array.from(fs.querySelectorAll('input[type="radio"], input[type="checkbox"]')).some(i => i.checked);
    if (chosen) continue;
    const legend = ((fs.querySelector('legend') || {}).innerText || fs.innerText || '').slice(0, 250);
    const c = findChoice(legend);
    if (c) {
      const labels = Array.from(fs.querySelectorAll('label'));
      const target = labels.find(l => norm(l.innerText).includes(norm(c.answer)));
      if (target) { target.click(); continue; }
    }
    const req = Array.from(fs.querySelectorAll('input')).some(i => i.required || i.getAttribute('aria-required') === 'true')
      || looksRequired(legend);
    if (req && legend.trim()) addMissing(legend, 'choice');
  }

  // 4) radios fora de fieldset (agrupados por name)
  const groups = {};
  for (const radio of Array.from(dialog.querySelectorAll('input[type="radio"]'))) {
    if (radio.closest('fieldset')) continue;
    const key = radio.name || 'radio';
    (groups[key] = groups[key] || []).push(radio);
  }
  for (const key of Object.keys(groups)) {
    const group = groups[key];
    if (group.some(r => r.checked)) continue;
    const label = textOf(group[0]);
    const c = findChoice(label);
    if (c) {
      const target = group.map(r => {
        let l = r.closest('label');
        if (!l && r.id) l = document.querySelector('label[for="' + r.id + '"]');
        return { r, l };
      }).find(x => x.l && norm(x.l.innerText).includes(norm(c.answer)));
      if (target) { target.l.click(); continue; }
    }
    if (group.some(r => r.required || r.getAttribute('aria-required') === 'true')) addMissing(label, 'choice');
  }

  // 5) checkboxes obrigatórios fora de fieldset
  for (const cb of Array.from(dialog.querySelectorAll('input[type="checkbox"]'))) {
    if (cb.closest('fieldset') || cb.checked) continue;
    if (!(cb.required || cb.getAttribute('aria-required') === 'true')) continue;
    const label = textOf(cb);
    const c = findChoice(label);
    if (c) {
      let l = cb.closest('label');
      if (!l && cb.id) l = document.querySelector('label[for="' + cb.id + '"]');
      if (l) l.click(); else cb.click();
    } else {
      addMissing(label || 'checkbox obrigatorio', 'choice');
    }
  }

  // 6) uploads obrigatórios (o Rust já tentou anexar o PDF)
  for (const f of Array.from(dialog.querySelectorAll('input[type="file"]')).filter(visible)) {
    const empty = !f.files || f.files.length === 0;
    const req = f.required || f.getAttribute('aria-required') === 'true';
    if (empty && req) addMissing('upload de curriculo (PDF)', 'file');
  }

  const btns = Array.from(dialog.querySelectorAll('button')).filter(b => visible(b) && !b.disabled);
  const labelOf = (b) => norm((b.innerText || '') + ' ' + (b.getAttribute('aria-label') || ''));
  const exact = (names) => btns.find(b => names.some(n => labelOf(b) === norm(n)));
  const containing = (names) => btns.find(b => names.some(n => labelOf(b).includes(norm(n))));

  const next = exact(['next', 'proxima', 'proximo', 'avancar', 'continuar', 'continue', 'seguinte', 'prosseguir', 'siguiente', 'suivant', 'weiter', 'avanti', 'volgende', 'dalej', 'nastepny'])
    || containing(['proxima pagina', 'proximo passo']);
  // "Avaliar" é o nome do botão de revisão no LinkedIn em português.
  const review = exact(['review', 'revisar', 'rever', 'revisao', 'solicitar', 'revisar solicitud', 'avaliar', 'examinar', 'verificar', 'examiner', 'revisione', 'beoordelen', 'pruefen', 'bewertung']);
  const submit = exact(['submit application', 'enviar candidatura', 'enviar inscricao', 'submit', 'enviar solicitud', 'submeter candidatura', 'enviar', 'postuler', 'bewerbung senden', 'invia candidatura', 'solliciteer', 'aplikuj', 'envoyer', 'verzenden', 'wyslij'])
    || containing(['submit application', 'enviar candidatura']);

  if (missing.length > 0) return { ok: false, missing: missing };
  if (submit) return { ok: true, action: 'submit' };
  if (review) { review.click(); return { ok: true, action: 'next' }; }
  if (next) { next.click(); return { ok: true, action: 'next' }; }
  return { ok: false, error: 'nenhum botao next/review/submit visivel' };
})()"#;

/// Clica em Submit application (só chamado quando dry_run = false).
const JS_CLICK_SUBMIT: &str = r#"(() => {
  const visible = (el) => !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
  let dlg = Array.from(document.querySelectorAll('dialog[open]')).filter(visible).pop();
  if (!dlg) dlg = Array.from(document.querySelectorAll('div[role="dialog"], .jobs-easy-apply-modal')).filter(d => visible(d) || d.querySelector('.jobs-easy-apply-modal')).pop();
  if (!dlg) return false;
  const b = Array.from(dlg.querySelectorAll('button')).find(x => {
    const t = (x.innerText || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
    return !x.disabled && /submit application|enviar candidatura|enviar inscricao|enviar solicitud|postuler|bewerbung senden|invia candidatura|solliciteer|aplikuj/.test(t);
  });
  if (!b) return false;
  b.click();
  return true;
})()"#;

/// Confirmação de envio: modal fechou ou apareceu mensagem de sucesso.
const JS_CONFIRMATION: &str = r#"(() => !document.querySelector('dialog[open], div[role="dialog"], .jobs-easy-apply-modal') || /application sent|candidatura enviada|solicitud enviada|candidature envoyée|bewerbung gesendet/i.test(document.body.innerText))()"#;

/// Botão Done/Concluir pós-envio.
const JS_DONE: &str = r#"(() => {
  const b = Array.from(document.querySelectorAll('button')).find(x => (x.offsetWidth || x.offsetHeight) && /^(done|concluir|fechar|close)$/i.test((x.innerText || '').trim()));
  if (b) { b.click(); return true; }
  return false;
})()"#;

/// Descarta o formulário atual (Dismiss/Descartar).
const JS_DISMISS: &str = r#"(() => {
  const visible = (el) => !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
  let dlg = Array.from(document.querySelectorAll('dialog[open]')).filter(visible).pop();
  if (!dlg) dlg = Array.from(document.querySelectorAll('div[role="dialog"], .jobs-easy-apply-modal')).filter(d => visible(d) || d.querySelector('.jobs-easy-apply-modal')).pop();
  if (!dlg) return 'no-dialog';
  const b = Array.from(dlg.querySelectorAll('button')).find(x => {
    const t = ((x.innerText || '') + ' ' + (x.getAttribute('aria-label') || '')).normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
    return /dismiss|descartar|close|fechar/.test(t) && !/submit|enviar/.test(t);
  });
  if (!b) return 'no-button';
  b.click();
  return 'clicked';
})()"#;

/// Confirma o descarte ("Discard application?").
const JS_DISCARD_CONFIRM: &str = r#"(() => {
  const b = Array.from(document.querySelectorAll('button')).find(x => (x.offsetWidth || x.offsetHeight) && /^(discard|descartar)$/i.test((x.innerText || '').trim()));
  if (b) { b.click(); return true; }
  return false;
})()"#;

/// Detecta tela de login ou auth wall.
pub const JS_LOGIN_CHECK: &str = r#"(() => {
  const h = location.href;
  const host = location.hostname || '';
  return h.includes('/login') || h.includes('authwall') || h.includes('about:blank') ||
         host.includes('accounts.google.com') || host.endsWith('.google.com') ||
         !!document.querySelector('input[name="session_key"]');
})()"#;

/// Vai para a próxima página: botão Next, paginação numerada ou scroll infinito.
const JS_PAGINATE: &str = r#"(() => {
  const next = document.querySelector('button.jobs-search-pagination__button--next, button[aria-label="Next"], button[aria-label="Seguinte"], button[aria-label="Avançar"], button[aria-label="Avancar"]');
  if (next && !next.disabled) {
    next.scrollIntoView({ block: 'center' });
    next.click();
    return { ok: true, mode: 'button' };
  }

  const btns = Array.from(document.querySelectorAll('button[aria-label^="Page"], ul.artdeco-pagination__pages button'));
  const active = btns.find(b => b.getAttribute('aria-current') === 'page' || (b.parentElement && b.parentElement.classList.contains('selected')));
  let cur = active ? parseInt((active.innerText || '').trim(), 10) : 1;
  if (!cur) cur = 1;
  const numbered = btns.find(b => {
    if (b.disabled) return false;
    return parseInt((b.innerText || '').trim(), 10) === cur + 1;
  });
  if (numbered) {
    numbered.click();
    return { ok: true, mode: 'button' };
  }

  const list = document.querySelector('.jobs-search-results-list, .scaffold-layout__list, .jobs-search-results__list');
  if (list) {
    list.scrollTop = list.scrollHeight;
    return { ok: true, mode: 'scroll' };
  }
  window.scrollTo(0, document.body.scrollHeight);
  return { ok: true, mode: 'scroll' };
})()"#;

// ---------------------------------------------------------------------------
// Fluxo principal
// ---------------------------------------------------------------------------

pub async fn logged_out(page: &chromiumoxide::Page) -> Result<bool> {
    Ok(eval(page, JS_LOGIN_CHECK).await?.as_bool().unwrap_or(false))
}

fn emit_log(tx: &Option<mpsc::UnboundedSender<UiEvent>>, message: impl Into<String>) {
    let message = message.into();
    println!("{message}");
    if let Some(t) = tx {
        let _ = t.send(UiEvent::Log(message));
    }
}

fn emit_event(tx: &Option<mpsc::UnboundedSender<UiEvent>>, event: UiEvent) {
    if let Some(t) = tx {
        let _ = t.send(event);
    }
}

/// Espera em pequenos passos para que o botão Parar funcione mesmo com
/// intervalos de 15 minutos entre candidaturas. Se a fila for pausada, a
/// espera não conta (o intervalo só retoma quando se volta a retomar).
/// Devolve `true` se foi pedido Parar.
async fn sleep_or_stop(ms: u64, stop: &Arc<AtomicBool>, pause: &Arc<AtomicBool>) -> bool {
    let step = Duration::from_millis(250);
    let total = Duration::from_millis(ms);
    let mut waited = Duration::ZERO;
    loop {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        if !pause.load(Ordering::Relaxed) {
            waited += step;
            if waited >= total {
                return false;
            }
        }
        tokio::time::sleep(step).await;
    }
}

/// Bloqueia enquanto a fila está pausada (Pause/Resume da barra superior).
/// Devolve `true` se foi pedido Parar durante a pausa.
async fn wait_while_paused(
    pause: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    tx: &Option<mpsc::UnboundedSender<UiEvent>>,
) -> bool {
    let mut notified = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        if !pause.load(Ordering::Relaxed) {
            if notified {
                emit_log(tx, "▶ Fila retomada.");
            }
            return false;
        }
        if !notified {
            emit_log(tx, "⏸ Fila pausada — a aguardar retoma…");
            emit_event(tx, UiEvent::Status("Pausado".into()));
            notified = true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

pub async fn run_with(
    page: &chromiumoxide::Page,
    cfg: &Config,
    profile: &Profile,
    searches: &[SearchSelection],
    state: &mut RunState,
    log: &mut Logger,
    pending: &mut PendingStore,
    tx: Option<mpsc::UnboundedSender<UiEvent>>,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
) -> Result<()> {
    if searches.is_empty() {
        bail!("nenhuma pesquisa para executar");
    }

    for (index, search) in searches.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if wait_while_paused(&pause, &stop, &tx).await {
            return Ok(());
        }
        emit_log(
            &tx,
            format!(
                "🔎 Busca {}/{}: {} — {}",
                index + 1,
                searches.len(),
                if search.keywords.is_empty() {
                    "(sem palavras-chave)"
                } else {
                    &search.keywords
                },
                search.location
            ),
        );

        page.goto(&search.url).await?;
        let loaded = wait_for(page, JS_HAS_CARDS, Duration::from_secs(20)).await?;
        if logged_out(page).await? {
            bail!(
                "Você não está logado no LinkedIn neste navegador. \
                 Faça login na janela aberta e rode o script novamente."
            );
        }
        if !loaded {
            emit_log(
                &tx,
                "⚠️  Nenhuma vaga carregou nesta pesquisa (login, filtros ou HTML mudou).",
            );
            continue;
        }

        let mut previous_count = card_count(page).await.unwrap_or(0);
        for page_num in 1..=cfg.max_pages_per_search.max(1) {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if wait_while_paused(&pause, &stop, &tx).await {
                return Ok(());
            }

            process_list_page(
                page, cfg, profile, search, state, log, pending, &tx, &stop, &pause,
            )
            .await?;
            emit_event(&tx, UiEvent::SentCount(state.sent_today));

            if !cfg.list_only && state.sent_today >= cfg.max_applications_per_day {
                emit_log(
                    &tx,
                    format!(
                        "🛑 Limite diário de {} candidaturas atingido.",
                        cfg.max_applications_per_day
                    ),
                );
                return Ok(());
            }
            if page_num >= cfg.max_pages_per_search.max(1) {
                break;
            }
            if !paginate(page, previous_count).await? {
                emit_log(&tx, "ℹ️  Sem mais páginas de resultados.");
                break;
            }
            previous_count = card_count(page).await.unwrap_or(0);
        }
    }
    Ok(())
}

async fn card_count(page: &chromiumoxide::Page) -> Result<usize> {
    Ok(eval(page, JS_CARD_COUNT).await?.as_u64().unwrap_or(0) as usize)
}

async fn paginate(page: &chromiumoxide::Page, previous_count: usize) -> Result<bool> {
    let result = eval(page, JS_PAGINATE).await?;
    if !result["ok"].as_bool().unwrap_or(false) {
        return Ok(false);
    }
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let new_count = card_count(page).await.unwrap_or(0);
    if result["mode"].as_str() == Some("scroll") && new_count <= previous_count {
        return Ok(false);
    }
    Ok(true)
}

async fn process_list_page(
    page: &chromiumoxide::Page,
    cfg: &Config,
    profile: &Profile,
    search: &SearchSelection,
    state: &mut RunState,
    log: &mut Logger,
    pending: &mut PendingStore,
    tx: &Option<mpsc::UnboundedSender<UiEvent>>,
    stop: &Arc<AtomicBool>,
    pause: &Arc<AtomicBool>,
) -> Result<()> {
    let cards = eval(page, JS_CARDS).await?;
    let arr = cards.as_array().cloned().unwrap_or_default();
    if arr.is_empty() {
        emit_log(
            tx,
            "⚠️  Nenhuma vaga listada nesta página (verifique login/filtros).",
        );
        return Ok(());
    }
    let total = arr.len();
    emit_log(tx, format!("📋 {total} vagas listadas na página"));

    let skip_words: Vec<String> = profile
        .skip_keywords
        .iter()
        .map(|k| countries::normalize(k))
        .filter(|k| !k.is_empty())
        .collect();

    for (card_index, card) in arr.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if wait_while_paused(pause, stop, tx).await {
            return Ok(());
        }
        if !cfg.list_only && state.sent_today >= cfg.max_applications_per_day {
            return Ok(());
        }

        let id = card["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() || state.processed.contains(&id) {
            continue;
        }
        state.processed.insert(id.clone());

        let mut ctx = JobContext {
            id,
            title: card["title"].as_str().unwrap_or("").to_string(),
            company: card["company"].as_str().unwrap_or("").to_string(),
            location: card["location"].as_str().unwrap_or("").to_string(),
            url: card["url"].as_str().unwrap_or("").to_string(),
        };
        let started = Instant::now();
        let applied = card["applied"].as_bool().unwrap_or(false);

        emit_event(
            tx,
            UiEvent::Progress {
                current: card_index + 1,
                total,
                label: if ctx.title.is_empty() {
                    "A processar vaga...".into()
                } else {
                    format!("{} @ {}", ctx.title, ctx.company)
                },
            },
        );

        if !location_allowed(&ctx.location, &cfg.country, &search.location_tokens) {
            state.skipped_cards += 1;
            log_job(
                log,
                &ctx,
                &cfg.country,
                Status::SkippedCountry,
                "localização fora do país selecionado",
                started,
            )?;
            emit_log(
                tx,
                format!(
                    "   ⏭️  {} — {} (fora de {})",
                    ctx.title, ctx.location, cfg.country
                ),
            );
            continue;
        }
        if applied {
            state.skipped_cards += 1;
            log_job(log, &ctx, &cfg.country, Status::SkippedApplied, "", started)?;
            continue;
        }
        let hay = countries::normalize(&format!("{} {}", ctx.title, ctx.company));
        if skip_words.iter().any(|word| hay.contains(word)) {
            state.skipped_cards += 1;
            log_job(
                log,
                &ctx,
                &cfg.country,
                Status::SkippedKeyword,
                "palavra-chave de exclusão",
                started,
            )?;
            emit_log(tx, format!("   ⏭️  {} — palavra excluída", ctx.title));
            continue;
        }

        // Apenas listar: regista a vaga sem abrir o card nem o formulário.
        // LISTED não entra na deduplicação, para poder candidatar-se depois.
        if cfg.list_only {
            log_job(
                log,
                &ctx,
                &cfg.country,
                Status::Listed,
                "apenas listar (sem candidatura)",
                started,
            )?;
            emit_log(
                tx,
                format!("   📋 {} @ {} — {}", ctx.title, ctx.company, ctx.location),
            );
            continue;
        }

        let opened = eval(page, &JS_OPEN_CARD.replace("__JOB_ID__", &ctx.id)).await?;
        if !opened.as_bool().unwrap_or(false) {
            state.failed_cards += 1;
            log_job(
                log,
                &ctx,
                &cfg.country,
                Status::Failed,
                "card não abriu",
                started,
            )?;
            continue;
        }
        tokio::time::sleep(Duration::from_millis(1300)).await;
        let _ = wait_for(
            page,
            r#"!!document.querySelector('.jobs-apply-button, .job-details-jobs-unified-top-card__job-title, .jobs-unified-top-card__job-title') || Array.from(document.querySelectorAll('button')).some(b => /easy apply|candidatura simplificada/i.test((b.innerText || '') + ' ' + (b.getAttribute('aria-label') || '')))"#,
            Duration::from_secs(8),
        )
        .await;

        let details = eval(page, JS_READ_DETAILS).await?;
        let detail_title = details["title"].as_str().unwrap_or("").trim();
        let detail_company = details["company"].as_str().unwrap_or("").trim();
        let detail_location = details["location"].as_str().unwrap_or("").trim();
        if ctx.title.is_empty() && !detail_title.is_empty() {
            ctx.title = detail_title.to_string();
        }
        if ctx.company.is_empty() && !detail_company.is_empty() {
            ctx.company = detail_company.to_string();
        }
        if !detail_location.is_empty() {
            ctx.location = detail_location.to_string();
        }

        emit_log(
            tx,
            format!("📄 {} @ {} — {}", ctx.title, ctx.company, ctx.location),
        );

        if !location_allowed(&ctx.location, &cfg.country, &search.location_tokens) {
            state.skipped_cards += 1;
            log_job(
                log,
                &ctx,
                &cfg.country,
                Status::SkippedCountry,
                "painel de detalhes fora do país selecionado",
                started,
            )?;
            continue;
        }

        if !details["easy"].as_bool().unwrap_or(false) {
            state.skipped_cards += 1;
            log_job(
                log,
                &ctx,
                &cfg.country,
                Status::NoEasyApply,
                "painel sem Easy Apply",
                started,
            )?;
            continue;
        }

        // Clique real (eventos de rato do CDP) com repetição: o LinkedIn às vezes
        // renderiza o botão antes de lhe ligar os handlers, por isso o primeiro
        // clique pode ser perdido. Confirma-se sempre que o modal abriu.
        let mut clicked = false;
        for attempt in 0..3 {
            let any_click =
                browser::click_button(page, &["easy apply", "candidatura simplificada"])
                    .await
                    .unwrap_or(false)
                    || eval(page, JS_CLICK_EASY_APPLY)
                        .await?
                        .as_bool()
                        .unwrap_or(false);
            if any_click
                && wait_for(
                    page,
                    r#"!!(document.querySelector('dialog[open]') || document.querySelector('div[role="dialog"], .jobs-easy-apply-modal'))"#,
                    Duration::from_secs(6),
                )
                .await
                .unwrap_or(false)
            {
                clicked = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(900)).await;
            if attempt == 2 {
                emit_log(
                    tx,
                    format!(
                        "   ⚠️  botão Easy Apply sem resposta (tentativa {})",
                        attempt + 1
                    ),
                );
            }
        }
        if !clicked {
            state.skipped_cards += 1;
            log_job(
                log,
                &ctx,
                &cfg.country,
                Status::NoEasyApply,
                "modal do Easy Apply não abriu",
                started,
            )?;
            continue;
        }
        tokio::time::sleep(Duration::from_millis(800)).await;

        let outcome = run_application(page, cfg, profile, tx, stop).await?;
        let mut note = outcome.note.clone();

        if !outcome.missing.is_empty() {
            for missing in &outcome.missing {
                let question = PendingQuestion {
                    question: missing.question.clone(),
                    kind: missing.kind.clone(),
                    job_id: ctx.id.clone(),
                    title: ctx.title.clone(),
                    company: ctx.company.clone(),
                    url: ctx.url.clone(),
                    created_at: now_str(),
                };
                if pending.add(question.clone()) {
                    if let Err(e) = pending.save() {
                        emit_log(
                            tx,
                            format!("⚠️  Não foi possível guardar pergunta pendente: {e}"),
                        );
                    }
                    emit_event(tx, UiEvent::PendingQuestion(question));
                }
            }
            if note.is_empty() {
                note = format!(
                    "sem resposta para: {}",
                    outcome
                        .missing
                        .iter()
                        .map(|m| m.question.as_str())
                        .collect::<Vec<_>>()
                        .join(" | ")
                );
            }
        }

        match outcome.status {
            Status::Sent => {
                state.sent_today += 1;
                state.processed_cards += 1;
                emit_log(
                    tx,
                    format!(
                        "   ✅ Enviada! ({}/{} hoje)",
                        state.sent_today, cfg.max_applications_per_day
                    ),
                );
                emit_event(tx, UiEvent::SentCount(state.sent_today));
            }
            Status::DryRun => {
                state.processed_cards += 1;
                emit_log(tx, "   🧪 Dry run: formulário completo, nada foi enviado.");
            }
            Status::NeedsAnswers => {
                state.skipped_cards += 1;
                emit_log(tx, format!("   ⚠️  Sem resposta pronta → {note}"));
            }
            Status::Failed => {
                state.failed_cards += 1;
                emit_log(tx, format!("   ❌ Falhou → {note}"));
            }
            _ => {}
        }

        log_job(log, &ctx, &cfg.country, outcome.status, &note, started)?;
        if (outcome.status == Status::Failed || outcome.status == Status::NeedsAnswers)
            && cfg.screenshot_on_error
        {
            let _ = browser::screenshot(page, "erro").await;
        }

        if outcome.status == Status::Sent && cfg.application_interval_ms > 0 {
            emit_log(
                tx,
                format!(
                    "   ⏳ Aguardando {} min antes da próxima candidatura...",
                    cfg.application_interval_ms / 60_000
                ),
            );
            if sleep_or_stop(cfg.application_interval_ms, stop, pause).await {
                return Ok(());
            }
        } else {
            sleep_rand(cfg.min_delay_ms, cfg.max_delay_ms).await;
        }
    }
    Ok(())
}

/// Percorre todos os passos do modal Easy Apply até chegar ao Submit.
async fn run_application(
    page: &chromiumoxide::Page,
    cfg: &Config,
    profile: &Profile,
    tx: &Option<mpsc::UnboundedSender<UiEvent>>,
    stop: &Arc<AtomicBool>,
) -> Result<ApplicationOutcome> {
    let js = JS_FILL_STEP_TEMPLATE
        .replace("__MODAL__", JS_FIND_MODAL)
        .replace("__ANSWERS__", &profile.answers_json())
        .replace("__CHOICES__", &profile.choices_json());

    for step in 0..30 {
        if stop.load(Ordering::Relaxed) {
            dismiss(page).await;
            return Ok(ApplicationOutcome {
                status: Status::Failed,
                note: "cancelado pelo utilizador".into(),
                missing: Vec::new(),
            });
        }

        // O modal abre antes de o LinkedIn carregar o conteúdo do passo: sem esta
        // espera a primeira leitura não encontra os botões e a vaga falha.
        let _ = wait_for(page, JS_FORM_READY, Duration::from_secs(12)).await;

        // O upload real tem de ser feito por CDP antes de o JavaScript verificar
        // se o campo obrigatório está vazio.
        if !cfg.resume_path.trim().is_empty()
            && browser::file_input_pending(page).await.unwrap_or(false)
        {
            match browser::attach_file(page, Path::new(&cfg.resume_path)).await {
                Ok(true) => {
                    emit_log(tx, "   📎 Currículo anexado via CDP");
                    tokio::time::sleep(Duration::from_millis(800)).await;
                }
                Ok(false) => {}
                Err(e) => emit_log(tx, format!("   ⚠️  Falha ao anexar currículo: {e}")),
            }
        }

        let res = eval(page, &js).await?;

        if let Some(err) = res["error"].as_str() {
            // Diagnóstico: que botões existiam quando o passo não foi reconhecido.
            if let Ok(dump) = eval(page, JS_STEP_DEBUG).await {
                emit_log(
                    tx,
                    format!(
                        "   🔍 passo {}: {}",
                        step,
                        serde_json::to_string(&dump).unwrap_or_default()
                    ),
                );
            }
            dismiss(page).await;
            if cfg.screenshot_on_error {
                let _ = browser::screenshot(page, "passo").await;
            }
            return Ok(ApplicationOutcome {
                status: Status::Failed,
                note: err.to_string(),
                missing: Vec::new(),
            });
        }

        let missing = parse_missing(&res);
        if !missing.is_empty() {
            dismiss(page).await;
            let note = format!(
                "sem resposta para: {}",
                missing
                    .iter()
                    .map(|m| m.question.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ")
            );
            return Ok(ApplicationOutcome {
                status: Status::NeedsAnswers,
                note,
                missing,
            });
        }

        match res["action"].as_str().unwrap_or("") {
            "submit" => {
                if cfg.dry_run {
                    dismiss(page).await;
                    return Ok(ApplicationOutcome {
                        status: Status::DryRun,
                        note: "formulário completo (dry run: não enviado)".into(),
                        missing: Vec::new(),
                    });
                }
                // Clique real: o LinkedIn ignora cliques sintéticos por JavaScript.
                let ok = browser::click_button(
                    page,
                    &[
                        "submit application",
                        "enviar candidatura",
                        "enviar inscricao",
                        "enviar solicitud",
                        "bewerbung senden",
                        "invia candidatura",
                        "solliciteer",
                        "aplikuj",
                    ],
                )
                .await
                .unwrap_or(false);
                if !ok {
                    let ok_js = eval(page, JS_CLICK_SUBMIT)
                        .await?
                        .as_bool()
                        .unwrap_or(false);
                    if !ok_js {
                        dismiss(page).await;
                        return Ok(ApplicationOutcome {
                            status: Status::Failed,
                            note: "botão de envio não encontrado".into(),
                            missing: Vec::new(),
                        });
                    }
                }
                let confirmed = wait_for(page, JS_CONFIRMATION, Duration::from_secs(20)).await?;
                if !confirmed {
                    return Ok(ApplicationOutcome {
                        status: Status::Failed,
                        note: "envio não confirmado (timeout)".into(),
                        missing: Vec::new(),
                    });
                }
                tokio::time::sleep(Duration::from_millis(800)).await;
                let _ = eval(page, JS_DONE).await?;
                return Ok(ApplicationOutcome {
                    status: Status::Sent,
                    note: String::new(),
                    missing: Vec::new(),
                });
            }
            "next" => sleep_rand(700, 1600).await,
            other => {
                dismiss(page).await;
                return Ok(ApplicationOutcome {
                    status: Status::Failed,
                    note: format!("ação inesperada no passo {step}: {other:?}"),
                    missing: Vec::new(),
                });
            }
        }
    }

    dismiss(page).await;
    Ok(ApplicationOutcome {
        status: Status::Failed,
        note: "excedeu 30 passos no formulário".into(),
        missing: Vec::new(),
    })
}

fn parse_missing(result: &Value) -> Vec<MissingQuestion> {
    result["missing"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    if let Some(text) = item.as_str() {
                        return Some(MissingQuestion {
                            question: text.to_string(),
                            kind: "text".into(),
                        });
                    }
                    let question = item["question"].as_str()?.trim();
                    if question.is_empty() {
                        return None;
                    }
                    Some(MissingQuestion {
                        question: question.to_string(),
                        kind: item["kind"].as_str().unwrap_or("text").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn dismiss(page: &chromiumoxide::Page) {
    // Clique real primeiro (o LinkedIn ignora cliques por JS); JS é fallback.
    let clicked = browser::click_button(
        page,
        &["dismiss", "descartar", "fechar formulário", "close form"],
    )
    .await
    .unwrap_or(false);
    let r = if clicked {
        Value::String("clicked".into())
    } else {
        eval(page, JS_DISMISS).await.unwrap_or(Value::Null)
    };
    if r.as_str() == Some("clicked") {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let _ = eval(page, JS_DISCARD_CONFIRM).await;
        let _ = wait_for(
            page,
            r#"!document.querySelector('dialog[open], div[role="dialog"], .jobs-easy-apply-modal')"#,
            Duration::from_secs(4),
        )
        .await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
}

/// Valida a localização de um card/painel contra o país escolhido e contra a
/// cidade/código postal da pesquisa. Localização vazia não é descartada
/// (não há informação suficiente), mas localização de outro país é.
pub fn location_allowed(location: &str, country: &str, tokens: &[String]) -> bool {
    if country.trim().is_empty() || location.trim().is_empty() {
        return true;
    }
    if countries::text_matches(location, country) {
        return true;
    }

    // "Madrid, Spain" / "New York, NY": o último segmento nomeia outro país
    // (ou não é o escolhido). Sem a parte final, o LinkedIn já limitou a
    // pesquisa ao país — cidades como "Vila Nova de Gaia (Híbrido)" passam.
    if let Some((_, tail)) = location.rsplit_once(',') {
        let tail = tail.split('(').next().unwrap_or("").trim();
        if let Some(found) = countries::find(tail) {
            return countries::normalize(found.name) == countries::normalize(country);
        }
    }

    let normalized = countries::normalize(location);
    if tokens
        .iter()
        .filter(|token| !token.is_empty())
        .any(|token| normalized.contains(token))
    {
        return true;
    }

    !location.contains(',')
}

fn log_job(
    log: &mut Logger,
    ctx: &JobContext,
    country: &str,
    status: Status,
    note: &str,
    started: Instant,
) -> Result<()> {
    let timestamp = now_str();
    log.write(&LogEntry {
        timestamp: &timestamp,
        job_id: &ctx.id,
        title: &ctx.title,
        company: &ctx.company,
        location: &ctx.location,
        country,
        url: &ctx.url,
        status: status.as_str(),
        note,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_filter_accepts_country_and_search_tokens() {
        let tokens = vec!["porto".to_string()];
        assert!(location_allowed("Porto, Portugal", "Portugal", &tokens));
        assert!(location_allowed("Porto", "Portugal", &tokens));
        assert!(!location_allowed("Madrid, Spain", "Portugal", &tokens));
        assert!(location_allowed("", "Portugal", &tokens));
        assert!(location_allowed("Berlin", "", &tokens));
    }

    #[test]
    fn location_filter_accepts_other_portuguese_cities() {
        let tokens = vec!["porto".to_string(), "4000-000".to_string()];
        // Cidade portuguesa sem país explícito: a pesquisa já está em Portugal.
        assert!(location_allowed(
            "Vila Nova de Gaia (Híbrido)",
            "Portugal",
            &tokens
        ));
        assert!(location_allowed(
            "Braga, Portugal (Híbrido)",
            "Portugal",
            &tokens
        ));
        assert!(location_allowed("Gaia, PT", "Portugal", &tokens));
        // Outro país continua a ser descartado.
        assert!(!location_allowed("Berlin, Germany", "Portugal", &tokens));
        assert!(!location_allowed("New York, NY", "Portugal", &tokens));
    }

    #[test]
    fn missing_parser_accepts_strings_and_objects() {
        let value = serde_json::json!({
            "missing": [
                "campo antigo",
                { "question": "Pergunta nova", "kind": "choice" }
            ]
        });
        let missing = parse_missing(&value);
        assert_eq!(missing.len(), 2);
        assert_eq!(missing[1].kind, "choice");
    }

    #[test]
    fn status_strings_are_stable_for_csv() {
        assert_eq!(Status::SkippedCountry.as_str(), "SKIPPED_COUNTRY");
        assert_eq!(Status::Listed.as_str(), "LISTED");
        assert_eq!(Status::NeedsAnswers.as_str(), "NEEDS_ANSWERS");
    }
}
