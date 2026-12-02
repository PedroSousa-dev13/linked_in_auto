//! Validação de dados antes de arrancar a automação.
//!
//! A UI deve mostrar os erros inline e recusar iniciar enquanto houver
//! qualquer erro. Avisos não bloqueiam, mas ficam visíveis.

use crate::config::Config;
use crate::countries;
use crate::profile::Profile;
use crate::search;
use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn error(&mut self, message: impl Into<String>) {
        self.errors.push(message.into());
    }

    pub fn warning(&mut self, message: impl Into<String>) {
        self.warnings.push(message.into());
    }

    pub fn errors_text(&self) -> String {
        self.errors.join("\n")
    }
}

pub fn validate_email(email: &str) -> Result<(), String> {
    let email = email.trim();
    if email.is_empty() {
        return Err("Email é obrigatório.".into());
    }
    if email.len() > 254 || email.chars().any(char::is_whitespace) {
        return Err("Email inválido.".into());
    }
    let Some((local, domain)) = email.split_once('@') else {
        return Err("Email deve conter @.".into());
    };
    if local.contains('@') || domain.contains('@') {
        return Err("Email inválido (demasiados @).".into());
    }
    if local.is_empty()
        || domain.is_empty()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err("Email inválido (domínio incompleto).".into());
    }
    Ok(())
}

pub fn validate_phone(phone: &str) -> Result<(), String> {
    let phone = phone.trim();
    if phone.is_empty() {
        return Err("Telefone é obrigatório.".into());
    }
    if !phone.starts_with('+') {
        return Err("Telefone deve incluir o prefixo internacional (ex.: +351).".into());
    }
    if !phone
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '(' | ')' | '.'))
    {
        return Err("Telefone contém caracteres inválidos.".into());
    }
    let digits = phone.chars().filter(|c| c.is_ascii_digit()).count();
    if !(7..=15).contains(&digits) {
        return Err("Telefone deve ter entre 7 e 15 dígitos.".into());
    }
    Ok(())
}

pub fn validate_postal_code(code: &str, country: &str) -> Result<(), String> {
    let code = code.trim();
    if code.is_empty() {
        return Ok(());
    }
    if !code
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
    {
        return Err("Código postal contém caracteres inválidos.".into());
    }

    let iso = countries::find(country).map(|c| c.iso).unwrap_or("");
    let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    let alnum_count = code.chars().filter(|c| c.is_alphanumeric()).count();
    let hint = countries::postal_hint(country);
    let invalid = |hint: &str| {
        if hint.is_empty() {
            "Código postal inválido para o país selecionado.".to_string()
        } else {
            format!("Código postal inválido para {country} (formato esperado: {hint}).")
        }
    };

    match iso {
        "PT" => {
            if digits.len() != 7 || alnum_count != 7 {
                return Err(invalid(hint));
            }
        }
        "ES" | "FR" | "DE" | "IT" | "MX" | "CZ" | "GR" | "SE" | "PL" => {
            if digits.len() != 5 || alnum_count != 5 {
                return Err(invalid(hint));
            }
        }
        "NL" => {
            let compact: String = code
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_uppercase();
            if compact.len() != 6
                || !compact[..4].chars().all(|c| c.is_ascii_digit())
                || !compact[4..].chars().all(|c| c.is_ascii_alphabetic())
            {
                return Err(invalid(hint));
            }
        }
        "BE" | "AT" | "CH" | "LU" | "DK" | "NO" | "AU" | "NZ" | "ZA" | "AR" => {
            if digits.len() != 4 || alnum_count != 4 {
                return Err(invalid(hint));
            }
        }
        "BR" => {
            if digits.len() != 8 || alnum_count != 8 {
                return Err(invalid(hint));
            }
        }
        "US" => {
            if !matches!(digits.len(), 5 | 9) || alnum_count != digits.len() {
                return Err(invalid(hint));
            }
        }
        "GB" => {
            if !(5..=7).contains(&alnum_count) || digits.is_empty() {
                return Err(invalid(hint));
            }
        }
        "CA" => {
            if alnum_count != 6 || code.chars().filter(|c| c.is_ascii_alphabetic()).count() < 2 {
                return Err(invalid(hint));
            }
        }
        "JP" | "CL" => {
            if digits.len() != 7 || alnum_count != 7 {
                return Err(invalid(hint));
            }
        }
        "FI" | "RO" | "CO" | "IN" | "CN" => {
            if digits.len() != 6 || alnum_count != 6 {
                return Err(invalid(hint));
            }
        }
        _ => {
            if !(3..=10).contains(&alnum_count) {
                return Err(invalid(hint));
            }
        }
    }
    Ok(())
}

pub fn validate_resume(path: &str) -> Result<(), String> {
    let path = path.trim();
    if path.is_empty() {
        return Ok(());
    }
    let file = Path::new(path);
    if !file.is_file() {
        return Err(format!("Currículo não encontrado: {path}"));
    }
    if file
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| !e.eq_ignore_ascii_case("pdf"))
        .unwrap_or(true)
    {
        return Err("O currículo deve ser um ficheiro PDF.".into());
    }
    match std::fs::metadata(file) {
        Ok(meta) if meta.len() == 0 => Err("O currículo está vazio.".into()),
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Não foi possível ler o currículo: {e}")),
    }
}

pub fn validate_for_run(cfg: &Config, profile: &Profile) -> ValidationReport {
    let mut report = ValidationReport::default();

    let first_name = profile_value(profile, &["first name", "primeiro nome"]);
    let last_name = profile_value(profile, &["last name", "sobrenome", "ultimo nome"]);
    let email = profile_value(profile, &["email", "e-mail"]);
    let phone = profile_value(profile, &["phone", "telefone", "celular", "mobile"]);

    if first_name.as_deref().unwrap_or("").trim().is_empty() {
        report.error("Preencha o primeiro nome.");
    }
    if last_name.as_deref().unwrap_or("").trim().is_empty() {
        report.error("Preencha o sobrenome.");
    }
    match email.as_deref() {
        Some(value) => {
            if let Err(e) = validate_email(value) {
                report.error(e);
            }
            if value.contains("seu@") || value.contains("example.com") || value.contains("exemplo")
            {
                report.warning("O email parece ser um exemplo. Use um email real.");
            }
        }
        None => report.error("Preencha o email."),
    }
    match phone.as_deref() {
        Some(value) => {
            if let Err(e) = validate_phone(value) {
                report.error(e);
            }
            let dial = countries::dial_code(&cfg.country);
            if !dial.is_empty() {
                let normalized = value.trim();
                let expected = format!("{dial} ");
                if !normalized.starts_with(&expected) && normalized != dial {
                    report.warning(format!(
                        "O telefone não começa com {dial} (prefixo de {}).",
                        cfg.country
                    ));
                }
            }
            if value.contains("99999") || value.contains("00000") {
                report.warning("O telefone parece ser um exemplo. Use um número real.");
            }
        }
        None => report.error("Preencha o telefone."),
    }

    if let Err(e) = validate_postal_code(&cfg.postal_code, &cfg.country) {
        report.error(e);
    }
    // Em modo "apenas listar" não há formulário, logo o CV é irrelevante.
    if !cfg.list_only {
        if let Err(e) = validate_resume(&cfg.resume_path) {
            report.error(e);
        } else if cfg.resume_path.trim().is_empty() {
            report.warning(
                "Nenhum currículo PDF anexado. Formulários com upload obrigatório \
                 ficarão como NEEDS_ANSWERS.",
            );
        }
    }

    if cfg.country.trim().is_empty() {
        if cfg.auto_searches {
            report.error("Escolha um país (Idioma e País) para gerar as pesquisas.");
        } else {
            report.warning("Nenhum país selecionado; as pesquisas manuais não serão filtradas.");
        }
    }

    if cfg.max_applications_per_day == 0 {
        report.error("O limite diário deve ser pelo menos 1.");
    } else if cfg.max_applications_per_day > 50 {
        report.error("O limite diário deve ser no máximo 50.");
    } else if cfg.max_applications_per_day > 20 {
        report.warning("Mais de 20 candidaturas/dia aumenta muito o risco de restrição da conta.");
    }

    if cfg.application_interval_ms == 0 {
        report.error("O intervalo entre candidaturas deve ser pelo menos 1 minuto.");
    } else if cfg.application_interval_ms < 60_000 {
        report.warning("Intervalos abaixo de 1 minuto são arriscados.");
    }
    if cfg.min_delay_ms > cfg.max_delay_ms {
        report.warning("O delay mínimo é maior que o máximo; os valores serão invertidos.");
    }
    if cfg.max_pages_per_search == 0 {
        report.error("O número de páginas por pesquisa deve ser pelo menos 1.");
    }

    if !cfg.dry_run {
        report.warning(
            "ENVIO REAL ativo: as candidaturas serão submetidas. Confirme que testou em dry run.",
        );
    }
    if profile.answers.is_empty() {
        report.warning("O perfil não tem respostas guardadas.");
    }
    if profile.choices.is_empty() {
        report.warning("O perfil não tem respostas de escolha (sim/não) guardadas.");
    }
    if profile.skip_keywords.is_empty() {
        report.warning("Sem palavras de exclusão (estágios, voluntariado, etc.).");
    }

    if let Err(e) = search::plan(cfg) {
        report.error(e);
    }

    report
}

/// Procura o valor de uma resposta cujo `match` contenha a chave indicada.
/// A comparação é feita por palavras normalizadas, para `phone` casar com
/// "phone number" mas `city` não casar com "citizenship".
pub fn profile_value(profile: &Profile, keys: &[&str]) -> Option<String> {
    for answer in &profile.answers {
        for matcher in &answer.matches {
            let matcher_norm = countries::normalize(matcher);
            for key in keys {
                if label_has_key(&matcher_norm, &countries::normalize(key)) {
                    return Some(answer.value.clone());
                }
            }
        }
    }
    None
}

pub(crate) fn label_has_key(label: &str, key: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    if label == key {
        return true;
    }
    let label_words: Vec<&str> = label.split_whitespace().collect();
    let key_words: Vec<&str> = key.split_whitespace().collect();
    if key_words.is_empty() || key_words.len() > label_words.len() {
        return false;
    }
    label_words
        .windows(key_words.len())
        .any(|window| window == key_words.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Answer, Choice, Profile};

    fn profile() -> Profile {
        Profile {
            answers: vec![
                Answer {
                    matches: vec!["first name".into()],
                    value: "Ana".into(),
                },
                Answer {
                    matches: vec!["last name".into()],
                    value: "Silva".into(),
                },
                Answer {
                    matches: vec!["phone".into(), "telefone".into()],
                    value: "+351 912345678".into(),
                },
                Answer {
                    matches: vec!["email".into()],
                    value: "ana@example.org".into(),
                },
            ],
            choices: vec![Choice {
                matches: vec!["sponsorship".into()],
                answer: "No".into(),
            }],
            skip_keywords: vec!["internship".into()],
        }
    }

    #[test]
    fn email_validation_cases() {
        assert!(validate_email("ana@example.org").is_ok());
        assert!(validate_email("ana@example").is_err());
        assert!(validate_email("ana example@org.com").is_err());
        assert!(validate_email("ana@@example.org").is_err());
    }

    #[test]
    fn phone_validation_cases() {
        assert!(validate_phone("+351 912 345 678").is_ok());
        assert!(validate_phone("912345678").is_err());
        assert!(validate_phone("+351 ABC").is_err());
        assert!(validate_phone("+1").is_err());
    }

    #[test]
    fn postal_validation_cases() {
        assert!(validate_postal_code("4000-000", "Portugal").is_ok());
        assert!(validate_postal_code("4000000", "Portugal").is_ok());
        assert!(validate_postal_code("4000", "Portugal").is_err());
        assert!(validate_postal_code("28013", "Spain").is_ok());
        assert!(validate_postal_code("1012 AB", "Netherlands").is_ok());
        assert!(validate_postal_code("1012", "Netherlands").is_err());
        assert!(validate_postal_code("01310-100", "Brazil").is_ok());
        assert!(validate_postal_code("", "Portugal").is_ok());
    }

    #[test]
    fn valid_config_has_no_errors() {
        let mut cfg = Config::default();
        cfg.country = "Portugal".into();
        cfg.city = "Porto".into();
        cfg.keywords = vec!["backend".into()];
        cfg.searches = vec![];
        cfg.resume_path = String::new();
        let report = validate_for_run(&cfg, &profile());
        assert!(report.is_ok(), "erros inesperados: {:?}", report.errors);
    }

    #[test]
    fn list_only_skips_resume_validation() {
        let mut cfg = Config::default();
        cfg.country = "Portugal".into();
        cfg.keywords = vec!["backend".into()];
        cfg.resume_path = "Z:\\pasta\\inexistente.pdf".into();
        assert!(!validate_for_run(&cfg, &profile()).is_ok());
        cfg.list_only = true;
        let report = validate_for_run(&cfg, &profile());
        assert!(report.is_ok(), "erros inesperados: {:?}", report.errors);
    }

    #[test]
    fn missing_country_blocks_auto_search() {
        let cfg = Config::default();
        let report = validate_for_run(&cfg, &profile());
        assert!(!report.is_ok());
        assert!(report.errors.iter().any(|e| e.contains("país")));
    }

    #[test]
    fn profile_value_matches_words_not_substrings() {
        let p = profile();
        assert_eq!(
            profile_value(&p, &["phone"]).as_deref(),
            Some("+351 912345678")
        );
        // "city" não pode casar com "citizenship".
        assert_eq!(profile_value(&p, &["city"]), None);
    }
}
