use crate::countries;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Resposta de texto para perguntas do formulário.
/// `matches` = palavras-chave (sem acento, minúsculas) procuradas no rótulo da pergunta.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Answer {
    #[serde(rename = "match")]
    pub matches: Vec<String>,
    pub value: String,
}

/// Resposta de escolha (radio/checkbox): `answer` precisa casar com o texto de uma opção.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Choice {
    #[serde(rename = "match")]
    pub matches: Vec<String>,
    pub answer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Profile {
    #[serde(default)]
    pub answers: Vec<Answer>,
    #[serde(default)]
    pub choices: Vec<Choice>,
    /// Vagas com essas palavras no título/empresa são puladas
    #[serde(default)]
    pub skip_keywords: Vec<String>,
}

impl Profile {
    pub fn load(path: &str) -> Result<Profile> {
        let raw = std::fs::read_to_string(path).with_context(|| format!("lendo {path}"))?;
        serde_json::from_str(&raw).with_context(|| format!("JSON inválido em {path}"))
    }

    pub fn answers_json(&self) -> String {
        serde_json::to_string(&self.answers).unwrap_or_else(|_| "[]".into())
    }

    pub fn choices_json(&self) -> String {
        serde_json::to_string(&self.choices).unwrap_or_else(|_| "[]".into())
    }

    /// Atualiza a resposta cujo `match` coincide com `key` ou adiciona uma nova.
    /// Compara qualquer alias (não apenas o primeiro), evitando duplicados
    /// quando o perfil original usa "telefone" em vez de "phone".
    pub fn set_answer(&mut self, key: &str, value: &str) {
        let key_norm = countries::normalize(key);
        if key_norm.is_empty() {
            return;
        }
        if let Some(answer) = self.answers.iter_mut().find(|a| {
            a.matches
                .iter()
                .any(|m| countries::normalize(m) == key_norm)
        }) {
            answer.value = value.to_string();
        } else {
            self.answers.push(Answer {
                matches: vec![key.to_string()],
                value: value.to_string(),
            });
        }
    }

    /// Atualiza/adiciona uma resposta com vários `match` (ex.: pergunta vinda
    /// de `NEEDS_ANSWERS`). Se já existir uma resposta com qualquer match
    /// equivalente, essa resposta é atualizada e os restantes aliases são
    /// acrescentados.
    pub fn set_answer_with_matches(&mut self, matches: Vec<String>, value: &str) {
        let normalized: Vec<String> = matches
            .iter()
            .map(|m| countries::normalize(m))
            .filter(|m| !m.is_empty())
            .collect();
        if normalized.is_empty() {
            return;
        }

        if let Some(answer) = self.answers.iter_mut().find(|a| {
            a.matches.iter().any(|m| {
                let existing = countries::normalize(m);
                normalized.iter().any(|n| {
                    crate::validation::label_has_key(&existing, n)
                        || crate::validation::label_has_key(n, &existing)
                })
            })
        }) {
            answer.value = value.to_string();
            for matcher in matches {
                if !answer
                    .matches
                    .iter()
                    .any(|m| countries::normalize(m) == countries::normalize(&matcher))
                {
                    answer.matches.push(matcher);
                }
            }
        } else {
            self.answers.push(Answer {
                matches,
                value: value.to_string(),
            });
        }
    }

    pub fn set_choice(&mut self, key: &str, answer: &str) {
        let key_norm = countries::normalize(key);
        if key_norm.is_empty() {
            return;
        }
        if let Some(choice) = self.choices.iter_mut().find(|c| {
            c.matches
                .iter()
                .any(|m| countries::normalize(m) == key_norm)
        }) {
            choice.answer = answer.to_string();
        } else {
            self.choices.push(Choice {
                matches: vec![key.to_string()],
                answer: answer.to_string(),
            });
        }
    }

    pub fn set_choice_with_matches(&mut self, matches: Vec<String>, answer: &str) {
        let normalized: Vec<String> = matches
            .iter()
            .map(|m| countries::normalize(m))
            .filter(|m| !m.is_empty())
            .collect();
        if normalized.is_empty() {
            return;
        }
        if let Some(choice) = self.choices.iter_mut().find(|c| {
            c.matches.iter().any(|m| {
                let existing = countries::normalize(m);
                normalized.iter().any(|n| {
                    crate::validation::label_has_key(&existing, n)
                        || crate::validation::label_has_key(n, &existing)
                })
            })
        }) {
            choice.answer = answer.to_string();
            for matcher in matches {
                if !choice
                    .matches
                    .iter()
                    .any(|m| countries::normalize(m) == countries::normalize(&matcher))
                {
                    choice.matches.push(matcher);
                }
            }
        } else {
            self.choices.push(Choice {
                matches,
                answer: answer.to_string(),
            });
        }
    }

    pub fn remove_answer(&mut self, key: &str) {
        let key_norm = countries::normalize(key);
        self.answers.retain(|a| {
            !a.matches
                .iter()
                .any(|m| countries::normalize(m) == key_norm)
        });
    }

    pub fn remove_choice(&mut self, key: &str) {
        let key_norm = countries::normalize(key);
        self.choices.retain(|c| {
            !c.matches
                .iter()
                .any(|m| countries::normalize(m) == key_norm)
        });
    }

    pub fn value_for(&self, keys: &[&str]) -> Option<String> {
        crate::validation::profile_value(self, keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_answer_updates_by_any_alias() {
        let mut profile = Profile {
            answers: vec![Answer {
                matches: vec!["telefone".into(), "phone".into()],
                value: "antigo".into(),
            }],
            ..Default::default()
        };
        profile.set_answer("phone", "+351 900000000");
        assert_eq!(profile.answers.len(), 1);
        assert_eq!(profile.answers[0].value, "+351 900000000");
    }

    #[test]
    fn set_answer_with_matches_merges_aliases() {
        let mut profile = Profile::default();
        profile.set_answer_with_matches(vec!["salario".into()], "1000");
        profile.set_answer_with_matches(vec!["salario pretendido".into()], "2000");
        assert_eq!(profile.answers.len(), 1);
        assert_eq!(profile.answers[0].value, "2000");
        assert!(profile.answers[0].matches.len() >= 2);
    }

    #[test]
    fn choices_update_and_remove() {
        let mut profile = Profile::default();
        profile.set_choice("sponsorship", "No");
        profile.set_choice("sponsorship", "Yes");
        assert_eq!(profile.choices.len(), 1);
        assert_eq!(profile.choices[0].answer, "Yes");
        profile.remove_choice("sponsorship");
        assert!(profile.choices.is_empty());
    }
}
