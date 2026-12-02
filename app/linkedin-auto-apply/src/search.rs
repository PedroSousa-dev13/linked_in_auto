//! Construção e filtragem das pesquisas do LinkedIn.
//!
//! Regras:
//! - modo automático: país + cidade/código postal + palavras-chave geram URLs;
//! - modo manual: `config.searches` é usado como está, mas só entram URLs que
//!   contenham o país selecionado (nunca há fallback silencioso para todos);
//! - a localização de cada pesquisa é guardada em `location_tokens` para
//!   validar a localização dos cards (ex.: card "Porto" numa pesquisa do Porto).

use crate::config::Config;
use crate::countries;
use std::collections::HashSet;

const MAX_GENERATED: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchSelection {
    pub url: String,
    pub keywords: String,
    pub location: String,
    /// Partes da localização (cidade/região) que também validam um card.
    pub location_tokens: Vec<String>,
}

impl SearchSelection {
    fn new(keywords: &str, location: &str, remote_only: bool, city: &str) -> Self {
        Self {
            url: build_url(keywords, location, remote_only),
            keywords: keywords.to_string(),
            location: location.to_string(),
            location_tokens: location_tokens(location, city),
        }
    }

    fn from_url(url: &str, cfg: &Config) -> Self {
        let keywords = query_param(url, "keywords").unwrap_or_default();
        let location = query_param(url, "location").unwrap_or_default();
        Self {
            url: url.to_string(),
            keywords,
            location: location.clone(),
            location_tokens: location_tokens(&location, &cfg.city),
        }
    }
}

/// Percent-encoding suficiente para valores de query (UTF-8 por byte).
pub fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Descodifica `%XX` e `+` em valores de query.
pub fn decode_component(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = &value[i + 1..i + 3];
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    out.push(byte);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Lê um parâmetro da query sem depender do crate `url`.
pub fn query_param(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?').map(|(_, q)| q)?;
    let query = query.split('#').next().unwrap_or(query);
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == key {
            return Some(decode_component(value));
        }
    }
    None
}

pub fn keywords_from_searches(searches: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for url in searches {
        let Some(raw) = query_param(url, "keywords") else {
            continue;
        };
        let keyword = raw.trim();
        if keyword.is_empty() {
            continue;
        }
        let key = countries::normalize(keyword);
        if seen.insert(key) {
            out.push(keyword.to_string());
        }
    }
    out
}

pub fn locations_from_searches(searches: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for url in searches {
        let Some(raw) = query_param(url, "location") else {
            continue;
        };
        let location = raw.trim();
        if location.is_empty() {
            continue;
        }
        let key = countries::normalize(location);
        if seen.insert(key) {
            out.push(location.to_string());
        }
    }
    out
}

pub fn build_location(country: &str, city: &str, postal_code: &str) -> String {
    let mut parts = Vec::new();
    let postal = postal_code.trim();
    let city = city.trim();
    if !postal.is_empty() {
        parts.push(postal);
    } else if !city.is_empty() {
        parts.push(city);
    }
    let country = country.trim();
    if !country.is_empty() {
        parts.push(country);
    }
    parts.join(", ")
}

pub fn build_url(keywords: &str, location: &str, remote_only: bool) -> String {
    let mut url = format!(
        "https://www.linkedin.com/jobs/search/?keywords={}&location={}&f_TPR=r86400&f_AL=true",
        encode_component(keywords.trim()),
        encode_component(location.trim())
    );
    if remote_only {
        url.push_str("&f_WT=2");
    }
    url
}

/// `true` se a URL pertence ao país (analisa `location` e, em último caso,
/// a URL descodificada). Evita reutilizar pesquisas de outro país.
pub fn url_matches_country(url: &str, country: &str) -> bool {
    if country.trim().is_empty() {
        return true;
    }
    if let Some(location) = query_param(url, "location") {
        if countries::text_matches(&location, country) {
            return true;
        }
    }
    let decoded = decode_component(url);
    countries::text_matches(&decoded, country)
}

/// Cria a lista final de pesquisas que a automação deve percorrer.
pub fn plan(cfg: &Config) -> Result<Vec<SearchSelection>, String> {
    let country = cfg.country.trim();
    let explicit_keywords: Vec<String> = cfg
        .keywords
        .iter()
        .map(|k| k.trim())
        .filter(|k| !k.is_empty())
        .map(str::to_string)
        .collect();
    let keywords_from_manual = keywords_from_searches(&cfg.searches);
    let explicit_location = !cfg.postal_code.trim().is_empty() || !cfg.city.trim().is_empty();

    if cfg.auto_searches {
        if country.is_empty() {
            return Err(
                "Escolha um país antes de gerar pesquisas automáticas (Idioma e País).".into(),
            );
        }

        // Modo compatível: sem palavras-chave nem localização explícitas,
        // preserva as pesquisas manuais que já pertencem ao país escolhido.
        if explicit_keywords.is_empty() && !explicit_location && !cfg.searches.is_empty() {
            let preserved: Vec<SearchSelection> = cfg
                .searches
                .iter()
                .filter(|url| url_matches_country(url, country))
                .map(|url| {
                    let mut selection = SearchSelection::from_url(url, cfg);
                    if cfg.remote_only && !selection.url.contains("f_WT=2") {
                        selection.url.push_str("&f_WT=2");
                    }
                    selection
                })
                .collect();
            if !preserved.is_empty() {
                return Ok(preserved);
            }
        }

        let keywords = if explicit_keywords.is_empty() {
            keywords_from_manual
        } else {
            explicit_keywords
        };
        if keywords.is_empty() {
            return Err(
                "Defina pelo menos uma palavra-chave (aba Pesquisas) para gerar as pesquisas."
                    .into(),
            );
        }

        let locations: Vec<String> =
            if !cfg.postal_code.trim().is_empty() || !cfg.city.trim().is_empty() {
                vec![build_location(country, &cfg.city, &cfg.postal_code)]
            } else {
                let from_searches: Vec<String> = locations_from_searches(&cfg.searches)
                    .into_iter()
                    .filter(|location| countries::text_matches(location, country))
                    .collect();
                if from_searches.is_empty() {
                    vec![country.to_string()]
                } else {
                    unique_preserving_order(from_searches)
                }
            };

        let mut selections = Vec::new();
        for keyword in &keywords {
            for location in &locations {
                selections.push(SearchSelection::new(
                    keyword,
                    location,
                    cfg.remote_only,
                    &cfg.city,
                ));
                if selections.len() > MAX_GENERATED {
                    return Err(format!(
                        "A configuração geraria mais de {MAX_GENERATED} pesquisas. \
                         Reduza as palavras-chave ou use uma única cidade/código postal."
                    ));
                }
            }
        }
        Ok(selections)
    } else {
        if cfg.searches.is_empty() {
            return Err("Sem pesquisas configuradas. Adicione URLs na aba Pesquisas.".into());
        }
        let urls: Vec<String> = if country.is_empty() {
            cfg.searches.clone()
        } else {
            cfg.searches
                .iter()
                .filter(|url| url_matches_country(url, country))
                .cloned()
                .collect()
        };
        if urls.is_empty() {
            return Err(format!(
                "Nenhuma pesquisa manual contém o país \"{country}\". \
                 Corrija as URLs ou ative a geração automática."
            ));
        }
        Ok(urls
            .into_iter()
            .map(|url| SearchSelection::from_url(&url, cfg))
            .collect())
    }
}

fn location_tokens(location: &str, city: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut tokens = Vec::new();
    let mut push = |raw: &str| {
        let normalized = countries::normalize(raw);
        if normalized.chars().count() >= 3 && seen.insert(normalized.clone()) {
            tokens.push(normalized);
        }
    };

    for part in location.split(',') {
        let part = part.trim();
        if part.is_empty() || countries::find(part).is_some() {
            continue;
        }
        push(part);
    }
    if !city.trim().is_empty() {
        push(city);
    }
    tokens
}

fn unique_preserving_order(values: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .into_iter()
        .filter(|value| seen.insert(countries::normalize(value)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::default()
    }

    #[test]
    fn query_params_decode_spaces_and_unicode() {
        let url = "https://x.test/?keywords=junior%20backend&location=Porto%2C%20Portugal";
        assert_eq!(
            query_param(url, "keywords").as_deref(),
            Some("junior backend")
        );
        assert_eq!(
            query_param(url, "location").as_deref(),
            Some("Porto, Portugal")
        );
        assert_eq!(decode_component("c%23%20.net"), "c# .net");
    }

    #[test]
    fn extracts_unique_keywords_from_manual_searches() {
        let searches = vec![
            build_url("junior backend", "Porto, Portugal", false),
            build_url("Junior Backend", "Braga, Portugal", false),
            build_url("c# .net", "Porto, Portugal", false),
        ];
        let keywords = keywords_from_searches(&searches);
        assert_eq!(keywords, vec!["junior backend", "c# .net"]);
    }

    #[test]
    fn postal_code_overrides_location() {
        let mut c = cfg();
        c.country = "Portugal".into();
        c.postal_code = "4000-000".into();
        c.city = "Porto".into();
        c.keywords = vec!["backend".into()];
        c.searches = vec![build_url("antigo", "Lisboa, Portugal", false)];

        let plan = plan(&c).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].location, "4000-000, Portugal");
        assert!(plan[0].url.contains("location=4000-000%2C%20Portugal"));
        assert!(plan[0].location_tokens.iter().any(|t| t == "4000 000"));
    }

    #[test]
    fn explicit_keywords_and_city_generate_cross_product() {
        let mut c = cfg();
        c.country = "Spain".into();
        c.city = "Barcelona".into();
        c.keywords = vec!["backend".into(), "rust".into()];
        let plan = plan(&c).unwrap();
        assert_eq!(plan.len(), 2);
        assert!(plan.iter().all(|s| s.location == "Barcelona, Spain"));
    }

    #[test]
    fn preserves_manual_searches_when_no_explicit_keywords_or_location() {
        let mut c = cfg();
        c.country = "Portugal".into();
        c.searches = vec![
            build_url("backend", "Porto, Portugal", false),
            build_url("backend", "Madrid, Spain", false),
        ];
        let plan = plan(&c).unwrap();
        assert_eq!(plan.len(), 1);
        assert!(plan[0].location.contains("Porto"));
    }

    #[test]
    fn manual_mode_never_falls_back_to_other_countries() {
        let mut c = cfg();
        c.auto_searches = false;
        c.country = "Portugal".into();
        c.searches = vec![build_url("backend", "Madrid, Spain", false)];
        let error = plan(&c).unwrap_err();
        assert!(error.contains("Nenhuma pesquisa manual"));
    }

    #[test]
    fn country_matching_uses_location_param() {
        let url = build_url("backend", "Porto, Portugal", false);
        assert!(url_matches_country(&url, "Portugal"));
        assert!(!url_matches_country(&url, "Spain"));
    }

    #[test]
    fn remote_filter_is_appended() {
        let mut c = cfg();
        c.country = "Portugal".into();
        c.city = "Porto".into();
        c.keywords = vec!["rust".into()];
        c.remote_only = true;
        let plan = plan(&c).unwrap();
        assert!(plan[0].url.contains("f_WT=2"));
    }

    #[test]
    fn too_many_generated_searches_is_an_error() {
        let mut c = cfg();
        c.country = "Portugal".into();
        c.city = "Porto".into();
        c.keywords = (0..21).map(|i| format!("keyword {i}")).collect();
        c.searches = (0..2)
            .map(|i| build_url(&format!("antiga {i}"), "Porto, Portugal", false))
            .collect();
        // 21 keywords x 1 location = 21, dentro do limite.
        assert!(plan(&c).is_ok());
        c.keywords = (0..41).map(|i| format!("keyword {i}")).collect();
        assert!(plan(&c).is_err());
    }
}
