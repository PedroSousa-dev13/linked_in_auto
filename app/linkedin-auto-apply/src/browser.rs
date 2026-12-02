use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chromiumoxide::cdp::browser_protocol::dom::SetFileInputFilesParams;
use chromiumoxide::cdp::browser_protocol::page::CaptureScreenshotParams;
use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
use chromiumoxide::{Browser, Page};
use futures::StreamExt;
use rand::Rng;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use crate::config::Config;

const BROWSER_CANDIDATES: &[&str] = &[
    r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
    r"C:\Program Files (x86)\BraveSoftware\Brave-Browser\Application\brave.exe",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Chromium\Application\chrome.exe",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/microsoft-edge",
];

const JS_FILE_INPUT: &str = r#"(() => {
  const scope = Array.from(document.querySelectorAll('dialog[open]')).filter(el => el.offsetWidth || el.offsetHeight).pop() || Array.from(document.querySelectorAll('div[role="dialog"], .jobs-easy-apply-modal')).pop() || document;
  const inputs = Array.from(scope.querySelectorAll('input[type="file"]'));
  return inputs.find(i => !i.files || i.files.length === 0) || null;
})()"#;

const JS_FILE_INPUT_PENDING: &str = r#"(() => {
  const scope = Array.from(document.querySelectorAll('dialog[open]')).filter(el => el.offsetWidth || el.offsetHeight).pop() || Array.from(document.querySelectorAll('div[role="dialog"], .jobs-easy-apply-modal')).pop() || document;
  return Array.from(scope.querySelectorAll('input[type="file"]')).some(i => !i.files || i.files.length === 0);
})()"#;

pub fn detect_browser(configured: &str) -> Result<String> {
    if !configured.trim().is_empty() {
        if Path::new(configured).exists() {
            return Ok(configured.to_string());
        }
        bail!("browser_path configurado não existe: {configured}");
    }
    for candidate in BROWSER_CANDIDATES {
        if Path::new(candidate).exists() {
            return Ok((*candidate).to_string());
        }
    }
    bail!("Nenhum Chromium (Chrome/Edge/Brave) encontrado. Ajuste browser_path no config.json")
}

fn abs_path(p: &str) -> PathBuf {
    let path = PathBuf::from(p);
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

/// Perfil padrão (o que tem os logins do utilizador) de cada navegador suportado.
fn default_user_data_dir(exe: &str) -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let exe = exe.to_ascii_lowercase();
    let rel = if exe.contains("brave") {
        r"BraveSoftware\Brave-Browser\User Data"
    } else if exe.contains("edge") {
        r"Microsoft\Edge\User Data"
    } else if exe.contains("chrome") || exe.contains("chromium") {
        r"Google\Chrome\User Data"
    } else {
        return None;
    };
    Some(PathBuf::from(local).join(rel))
}

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    norm(a) == norm(b)
}

/// Chromium 136+ (Brave incluído) ignora `--remote-debugging-port` quando o
/// `--user-data-dir` é o perfil padrão — exactamente o caso de "usar os meus
/// logins". Solução: abrir o MESMO perfil através de uma junction do Windows,
/// que aponta para os mesmos dados mas com outro caminho.
#[cfg(windows)]
fn debug_compatible_profile(udd: &Path, exe: &str) -> Result<PathBuf> {
    let Some(default_dir) = default_user_data_dir(exe) else {
        return Ok(udd.to_path_buf());
    };
    if !same_path(udd, &default_dir) {
        return Ok(udd.to_path_buf());
    }

    let link = PathBuf::from(std::env::var("LOCALAPPDATA")?)
        .join("linkedin-auto-apply")
        .join("browser-profile");
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("criando {}", parent.display()))?;
    }

    // Já aponta para o perfil certo?
    if let Ok(target) = std::fs::canonicalize(&link) {
        if same_path(
            &target,
            &std::fs::canonicalize(udd).unwrap_or_else(|_| udd.to_path_buf()),
        ) {
            return Ok(link);
        }
        // Remove só a junction, nunca o conteúdo do perfil real.
        let _ = std::fs::remove_dir(&link);
    }

    let out = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(udd)
        .output()
        .context("criando junction para o perfil real")?;
    if !link.exists() {
        bail!(
            "não foi possível ligar {} a {}: {}",
            link.display(),
            udd.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(link)
}

#[cfg(not(windows))]
fn debug_compatible_profile(udd: &Path, _exe: &str) -> Result<PathBuf> {
    Ok(udd.to_path_buf())
}

pub struct BrowserSession {
    pub browser: Browser,
    pub page: Page,
    child: Option<Child>,
    launched: bool,
}

impl BrowserSession {
    pub fn launched_by_app(&self) -> bool {
        self.launched
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// Fecha o navegador apenas quando foi o app que o abriu. Um navegador
    /// externo do utilizador (`launch_browser = false`) nunca é fechado.
    pub async fn shutdown(mut self) {
        if !self.launched {
            return;
        }

        let _ = tokio::time::timeout(Duration::from_secs(8), self.browser.close()).await;

        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                    _ => {
                        kill_tree(&mut child);
                        break;
                    }
                }
            }
        }
    }
}

fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .output();
        let _ = child.wait();
    }
    #[cfg(not(windows))]
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Abre o navegador (modo launch) e espera o arquivo DevToolsActivePort surgir.
/// O `Child` é devolvido para que o app possa encerrar o processo no fim.
fn launch_and_discover(config: &Config, locale: &str) -> Result<(String, Child)> {
    let exe = detect_browser(&config.browser_path)?;
    let configured_dir = abs_path(&config.user_data_dir);
    std::fs::create_dir_all(&configured_dir)
        .with_context(|| format!("criando diretório de perfil {}", configured_dir.display()))?;
    let udd = debug_compatible_profile(&configured_dir, &exe)?;

    // Um ficheiro DevToolsActivePort de uma execução anterior aponta para uma
    // porta morta. Apagá-lo antes de lançar evita ligar ao browser errado.
    let port_file = udd.join("DevToolsActivePort");
    let _ = std::fs::remove_file(&port_file);

    let mut child = std::process::Command::new(&exe)
        .arg(format!("--user-data-dir={}", udd.display()))
        .arg(format!("--profile-directory={}", config.profile_directory))
        .arg("--remote-debugging-port=0")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-notifications")
        .arg("--disable-blink-features=AutomationControlled")
        .arg("--window-size=1440,950")
        .arg(format!("--lang={locale}"))
        .arg(format!("--accept-lang={locale}"))
        .arg("about:blank")
        .spawn()
        .context("falha ao iniciar o navegador")?;

    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if let Ok(content) = std::fs::read_to_string(&port_file) {
            let mut lines = content.lines();
            if let (Some(port), Some(path)) = (lines.next(), lines.next()) {
                if let Ok(p) = port.trim().parse::<u16>() {
                    return Ok((format!("ws://127.0.0.1:{}{}", p, path.trim()), child));
                }
            }
        }
        // Se o processo morreu (perfil bloqueado, binário inválido), não vale
        // a pena esperar os 30 segundos.
        if let Ok(Some(status)) = child.try_wait() {
            bail!(
                "o navegador terminou logo após arrancar ({status}). \
                 Já existe uma janela aberta com este perfil ({}). \
                 Feche TODAS as janelas do navegador e tente de novo; \
                 o perfil só pode ser usado por uma instância de cada vez.",
                configured_dir.display()
            );
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let _ = child.kill();
    bail!(
        "o navegador não abriu a porta de debug em 30s. \
         Feche TODAS as janelas do navegador e tente de novo (o perfil pode estar em uso), \
         ou use launch_browser=false com o navegador já aberto em modo debug."
    )
}

/// Descobre a URL WebSocket de um navegador já aberto com --remote-debugging-port.
fn discover_existing(port: u16) -> Result<String> {
    use std::io::{Read, Write};
    let addr = format!("127.0.0.1:{port}");
    let mut stream = std::net::TcpStream::connect(&addr).with_context(|| {
        format!("nada escutando em {addr}. Abra o navegador com --remote-debugging-port={port}")
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(
        format!("GET /json/version HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )?;
    let mut buf = String::new();
    stream.read_to_string(&mut buf)?;
    let body = buf
        .split("\r\n\r\n")
        .nth(1)
        .context("resposta HTTP inválida")?;
    let v: serde_json::Value = serde_json::from_str(body.trim()).context("JSON inválido do CDP")?;
    v["webSocketDebuggerUrl"]
        .as_str()
        .map(str::to_string)
        .context("webSocketDebuggerUrl não encontrado")
}

/// Arranca/conecta ao navegador e devolve a sessão completa.
/// `locale` é aplicado via `--lang`/`--accept-lang` quando o app abre o browser.
pub async fn start_browser(config: &Config, locale: &str) -> Result<BrowserSession> {
    let (ws_url, child, launched) = if config.launch_browser {
        let (url, child) = launch_and_discover(config, locale)?;
        (url, Some(child), true)
    } else {
        (discover_existing(config.cdp_port)?, None, false)
    };

    let (browser, mut handler) = Browser::connect(ws_url)
        .await
        .context("conectando ao navegador via CDP")?;

    // O handler precisa ser drenado para o CDP funcionar.
    //
    // Importante: nunca parar no primeiro erro. Um evento CDP desconhecido
    // (ex.: `Page.frameRequestedNavigation`, do Chrome/Brave recente) faz o
    // parser falhar só nessa mensagem; abortar aqui fecharia a ligação toda e a
    // app perdia o controlo do browser (sintoma: "send failed because receiver
    // is gone") enquanto o browser continuava aberto.
    tokio::spawn(async move {
        let mut reported = 0u32;
        while let Some(ev) = handler.next().await {
            if let Err(err) = ev {
                if reported < 5 {
                    reported += 1;
                    eprintln!("aviso CDP (evento ignorado): {err}");
                }
            }
        }
    });

    let page = browser
        .new_page("about:blank")
        .await
        .context("abrindo aba")?;
    Ok(BrowserSession {
        browser,
        page,
        child,
        launched,
    })
}

/// `true` se a ligação CDP ao navegador ainda responde.
pub async fn is_alive(browser: &Browser) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(3), browser.version()).await,
        Ok(Ok(_))
    )
}

/// Avalia uma expressão JS e devolve o resultado como JSON.
pub async fn eval(page: &Page, js: &str) -> Result<serde_json::Value> {
    let res = page.evaluate(js).await.context("falha ao avaliar JS")?;
    Ok(res
        .into_value::<serde_json::Value>()
        .unwrap_or(serde_json::Value::Null))
}

/// Espera (polling) até a expressão JS virar true, ou estoura o timeout.
pub async fn wait_for(page: &Page, js_expr: &str, timeout: Duration) -> Result<bool> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        let v = eval(page, js_expr).await?;
        if v.as_bool().unwrap_or(false) {
            return Ok(true);
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    Ok(false)
}

/// Pausa aleatória — simula ritmo humano e reduz risco de detecção.
pub async fn sleep_rand(min_ms: u64, max_ms: u64) {
    let min = min_ms.min(max_ms);
    let max = max_ms.max(min_ms);
    let ms = rand::thread_rng().gen_range(min..=max);
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

/// `true` se o modal atual tem um input de ficheiro ainda vazio.
pub async fn file_input_pending(page: &Page) -> Result<bool> {
    Ok(eval(page, JS_FILE_INPUT_PENDING)
        .await?
        .as_bool()
        .unwrap_or(false))
}

/// Anexa um ficheiro a um `input[type=file]` via CDP (`DOM.setFileInputFiles`).
///
/// Atribuir `input.value = path` em JavaScript não funciona por segurança do
/// browser; esta é a forma correta e faz o LinkedIn tratar o upload como real.
pub async fn attach_file(page: &Page, path: &Path) -> Result<bool> {
    if !path.is_file() {
        bail!("ficheiro não encontrado: {}", path.display());
    }
    let absolute = std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string();

    let params = EvaluateParams::builder()
        .expression(JS_FILE_INPUT)
        .return_by_value(false)
        .await_promise(false)
        .build()
        .map_err(|e| anyhow::anyhow!("parâmetros CDP inválidos: {e}"))?;

    let result = page
        .evaluate_expression(params)
        .await
        .context("procurando input[type=file]")?;

    let Some(object_id) = result.object().object_id.clone() else {
        return Ok(false);
    };

    let mut params = SetFileInputFilesParams::new(vec![absolute]);
    params.object_id = Some(object_id);
    page.execute(params)
        .await
        .context("DOM.setFileInputFiles falhou")?;

    // Alguns componentes React só reagem ao evento `change` explícito.
    let _ = eval(
        page,
        r#"(() => {
          const scope = Array.from(document.querySelectorAll('dialog[open]')).filter(el => el.offsetWidth || el.offsetHeight).pop() || Array.from(document.querySelectorAll('div[role="dialog"], .jobs-easy-apply-modal')).pop() || document;
          const input = scope.querySelector('input[type="file"]');
          if (input) input.dispatchEvent(new Event('change', { bubbles: true }));
          return true;
        })()"#,
    )
    .await;

    Ok(true)
}

/// Clica num botão do DOM usando eventos de rato **reais** (CDP `Input`).
///
/// O LinkedIn ignora `element.click()` disparado por JavaScript: os handlers dos
/// botões da UI nova estão em `mouseup`/`click` de confiança, pelo que só eventos
/// sintetizados pelo browser abrem o modal do Easy Apply.
///
/// A escolha do botão é feita **dentro da página** (o matching é sobre o DOM
/// vivo) e devolve o índice em ordem de documento; o Rust só traduz esse índice
/// no elemento correspondente. Fazer o matching no Rust era instável: ler
/// `innerText` por CDP falha intermitentemente e o botão era descartado.
///
/// `needles` são fragmentos (minúsculos) procurados no texto ou no
/// `aria-label` do botão.
pub async fn click_button(page: &Page, needles: &[&str]) -> Result<bool> {
    let wanted = serde_json::to_string(needles)?;
    let js = format!(
        r#"(() => {{
          const needles = {wanted};
          const visible = (el) => !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length);
          const btns = Array.from(document.querySelectorAll('button'));
          const hit = btns.findIndex(b => {{
            const s = ((b.innerText || '') + ' ' + (b.getAttribute('aria-label') || '')).toLowerCase();
            return needles.some(n => s.includes(n)) && visible(b) && !b.disabled;
          }});
          return hit;
        }})()"#
    );
    let found = eval(page, &js).await?;
    let index = match found.as_i64() {
        Some(i) if i >= 0 => i as usize,
        _ => return Ok(false),
    };

    let elements = page.find_elements("button").await.unwrap_or_default();
    let element = match elements.get(index) {
        Some(element) => element,
        None => return Ok(false),
    };
    match element.click().await {
        Ok(_) => Ok(true),
        Err(_) => Ok(false),
    }
}

pub async fn screenshot(page: &Page, prefix: &str) -> Result<()> {
    let resp = page.execute(CaptureScreenshotParams::default()).await?;
    let data: String = resp.data.clone().into();
    let bytes = STANDARD.decode(data)?;
    std::fs::create_dir_all("debug")?;
    let name = format!(
        "debug/{}-{}.png",
        prefix,
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    std::fs::write(&name, bytes)?;
    println!("📸 screenshot salvo em {name}");
    Ok(())
}
