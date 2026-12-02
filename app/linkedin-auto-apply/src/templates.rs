//! Variáveis de template e limite de caracteres do editor de mensagens.
//!
//! Módulo puro: substituição de `{{variavel}}` e contagem de caracteres,
//! testável sem UI. As variáveis referem-se a campos do perfil que a app já
//! conhece (primeiro nome, telefone, email, link) — não inventamos campos.

/// Limite de caracteres do editor (teto do campo no LinkedIn).
pub const CHAR_LIMIT: usize = 300;

/// Variáveis disponíveis: `(token, pt, en)`.
pub const TEMPLATE_VARS: &[(&str, &str, &str)] = &[
    ("first_name", "{{first_name}}", "Primeiro nome"),
    ("last_name", "{{last_name}}", "Sobrenome"),
    ("phone", "{{phone}}", "Telefone"),
    ("email", "{{email}}", "Email"),
    ("link", "{{link}}", "Link"),
];

/// Substitui `{{token}}` pelo valor correspondente. Variáveis desconhecidas
/// ou sem valor ficam como estavam (nada é perdido silenciosamente).
pub fn fill(text: &str, vars: &[(String, String)]) -> String {
    let mut out = text.to_string();
    for (token, value) in vars {
        if value.trim().is_empty() {
            continue;
        }
        let needle = format!("{{{{{token}}}}}");
        out = out.replace(&needle, value);
    }
    out
}

/// Número de caracteres (não bytes: acentos contam como um).
pub fn char_count(text: &str) -> usize {
    text.chars().count()
}

/// Caracteres restantes antes do limite.
pub fn remaining(text: &str) -> usize {
    CHAR_LIMIT.saturating_sub(char_count(text))
}

/// O texto passa do limite?
pub fn is_over_limit(text: &str) -> bool {
    char_count(text) > CHAR_LIMIT
}

/// Trunca para `max` caracteres, com reticências, para caber numa coluna.
pub fn truncate(text: &str, max: usize) -> String {
    if char_count(text) <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_substitutes_known_variables() {
        let vars = vec![
            ("first_name".to_string(), "Pedro".to_string()),
            ("phone".to_string(), "+351900000000".to_string()),
        ];
        let out = fill("Olá {{first_name}}, contacto {{phone}}.", &vars);
        assert_eq!(out, "Olá Pedro, contacto +351900000000.");
    }

    #[test]
    fn fill_keeps_unknown_and_empty_variables() {
        let vars = vec![("first_name".to_string(), String::new())];
        assert_eq!(fill("{{role}}", &vars), "{{role}}");
        assert_eq!(fill("{{first_name}}", &vars), "{{first_name}}");
    }

    #[test]
    fn char_limit_counts_characters_not_bytes() {
        assert_eq!(char_count("ação"), 4);
        assert_eq!(remaining(&"a".repeat(299)), 1);
        assert!(is_over_limit(&"a".repeat(301)));
        assert!(!is_over_limit(&"a".repeat(300)));
    }

    #[test]
    fn truncate_shortens_with_ellipsis() {
        assert_eq!(truncate("LinkedIn", 20), "LinkedIn");
        assert_eq!(truncate("LinkedIn", 5), "Link…");
    }
}
