//! Perguntas que a automação não conseguiu responder (NEEDS_ANSWERS).
//!
//! Ficam guardadas em `pending_questions.json` para o utilizador responder na
//! UI. A resposta é convertida numa regra de `profile.json`, por isso a próxima
//! execução já a preenche automaticamente.

use crate::countries;
use crate::persist;
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingQuestion {
    pub question: String,
    /// `text`, `choice` ou `file`.
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub job_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub created_at: String,
}

fn default_kind() -> String {
    "text".into()
}

impl PendingQuestion {
    pub fn key(&self) -> String {
        countries::normalize(&self.question)
    }

    /// Dia da criação (prefixo ISO) para a fila de pendentes.
    pub fn day_label(&self) -> String {
        self.created_at.get(..10).unwrap_or("—").to_string()
    }
}

#[derive(Debug, Clone, Default)]
pub struct PendingStore {
    pub path: String,
    pub items: Vec<PendingQuestion>,
}

impl PendingStore {
    pub fn load(path: &str) -> Self {
        let (items, _report) = persist::load_json_report::<Vec<PendingQuestion>>(path);
        Self {
            path: path.to_string(),
            items,
        }
    }

    pub fn save(&self) -> Result<()> {
        persist::save_json(&self.path, &self.items)
    }

    /// Adiciona sem duplicar a mesma pergunta. Devolve `true` se entrou.
    pub fn add(&mut self, question: PendingQuestion) -> bool {
        let key = question.key();
        if key.is_empty() || self.items.iter().any(|q| q.key() == key) {
            return false;
        }
        self.items.push(question);
        true
    }

    /// Remove todas as entradas com a mesma pergunta normalizada.
    pub fn remove_question(&mut self, question: &str) -> bool {
        let key = countries::normalize(question);
        let before = self.items.len();
        self.items.retain(|q| q.key() != key);
        self.items.len() != before
    }

    pub fn remove_index(&mut self, index: usize) -> Option<PendingQuestion> {
        if index < self.items.len() {
            Some(self.items.remove(index))
        } else {
            None
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

/// Textos usados como `match` em `profile.json`.
///
/// Inclui a pergunta normalizada completa (truncada) e uma versão curta com as
/// primeiras palavras, para tolerar pequenas variações de rótulo do LinkedIn.
pub fn question_matches(question: &str) -> Vec<String> {
    let normalized = countries::normalize(question);
    if normalized.is_empty() {
        return Vec::new();
    }

    let mut matches = Vec::new();
    let full = truncate_words(&normalized, 160);
    if !full.is_empty() {
        matches.push(full);
    }

    let short = truncate_words(&normalized, 80);
    if !short.is_empty() && !matches.contains(&short) {
        matches.push(short);
    }
    matches
}

fn truncate_words(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    let mut out = String::new();
    for word in value.split_whitespace() {
        if out.chars().count() + word.chars().count() + 1 > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(label: &str) -> PendingQuestion {
        PendingQuestion {
            question: label.into(),
            kind: "text".into(),
            job_id: "1".into(),
            title: "Dev".into(),
            company: "ACME".into(),
            url: "https://x".into(),
            created_at: "2026-01-01 00:00:00".into(),
        }
    }

    #[test]
    fn store_dedupes_and_removes() {
        let path = std::env::temp_dir()
            .join(format!("laa-pending-{}.json", std::process::id()))
            .to_string_lossy()
            .to_string();
        let _ = std::fs::remove_file(&path);

        let mut store = PendingStore::load(&path);
        assert!(store.add(question("Qual o seu salário?")));
        assert!(!store.add(question("qual o seu salario")));
        assert_eq!(store.len(), 1);
        assert!(store.remove_question("QUAL O SEU SALÁRIO?"));
        assert!(store.is_empty());
    }

    #[test]
    fn question_matches_are_normalized() {
        let matches = question_matches("Qual é o seu salário pretendido?");
        assert!(matches.iter().any(|m| m.contains("salario")));
    }
}
