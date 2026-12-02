//! Tabela central de países: nome, ISO, prefixo telefónico, locale e formato
//! postal. Tudo o que depende de país deve passar por aqui para evitar
//! listas duplicadas e divergentes na UI e na automação.

#[derive(Debug, Clone, Copy)]
pub struct Country {
    pub name: &'static str,
    /// ISO 3166-1 alpha-2 (maiúsculas).
    pub iso: &'static str,
    /// Prefixo telefónico internacional, incluindo `+`.
    pub dial: &'static str,
    /// Locale BCP-47 para `--lang`/`--accept-lang`.
    pub locale: &'static str,
    /// Exemplo do formato postal (apenas ajuda visual/validação).
    pub postal_hint: &'static str,
    /// Nomes alternativos usados pelo LinkedIn (sem acentos ou no idioma local).
    pub aliases: &'static [&'static str],
}

pub const COUNTRIES: &[Country] = &[
    Country {
        name: "Portugal",
        iso: "PT",
        dial: "+351",
        locale: "pt-PT",
        postal_hint: "0000-000",
        aliases: &["pt"],
    },
    Country {
        name: "Spain",
        iso: "ES",
        dial: "+34",
        locale: "es-ES",
        postal_hint: "00000",
        aliases: &["españa", "espana", "es"],
    },
    Country {
        name: "France",
        iso: "FR",
        dial: "+33",
        locale: "fr-FR",
        postal_hint: "00000",
        aliases: &["fr"],
    },
    Country {
        name: "Germany",
        iso: "DE",
        dial: "+49",
        locale: "de-DE",
        postal_hint: "00000",
        aliases: &["deutschland", "de"],
    },
    Country {
        name: "United Kingdom",
        iso: "GB",
        dial: "+44",
        locale: "en-GB",
        postal_hint: "A9A 9AA",
        aliases: &[
            "uk",
            "great britain",
            "england",
            "scotland",
            "wales",
            "northern ireland",
            "gb",
        ],
    },
    Country {
        name: "Brazil",
        iso: "BR",
        dial: "+55",
        locale: "pt-BR",
        postal_hint: "00000-000",
        aliases: &["brasil", "br"],
    },
    Country {
        name: "United States",
        iso: "US",
        dial: "+1",
        locale: "en-US",
        postal_hint: "00000",
        aliases: &["usa", "estados unidos", "eua", "us"],
    },
    Country {
        name: "Italy",
        iso: "IT",
        dial: "+39",
        locale: "it-IT",
        postal_hint: "00000",
        aliases: &["italia", "it"],
    },
    Country {
        name: "Netherlands",
        iso: "NL",
        dial: "+31",
        locale: "nl-NL",
        postal_hint: "0000 AA",
        aliases: &["nederland", "holland", "nl"],
    },
    Country {
        name: "Belgium",
        iso: "BE",
        dial: "+32",
        locale: "nl-BE",
        postal_hint: "0000",
        aliases: &["belgica", "belgique", "belgie", "be"],
    },
    Country {
        name: "Ireland",
        iso: "IE",
        dial: "+353",
        locale: "en-IE",
        postal_hint: "A65 F4E2",
        aliases: &["eire", "ie"],
    },
    Country {
        name: "Austria",
        iso: "AT",
        dial: "+43",
        locale: "de-AT",
        postal_hint: "0000",
        aliases: &["osterreich", "österreich", "at"],
    },
    Country {
        name: "Switzerland",
        iso: "CH",
        dial: "+41",
        locale: "de-CH",
        postal_hint: "0000",
        aliases: &["schweiz", "suisse", "svizzera", "ch"],
    },
    Country {
        name: "Luxembourg",
        iso: "LU",
        dial: "+352",
        locale: "fr-LU",
        postal_hint: "0000",
        aliases: &["luxemburg", "lu"],
    },
    Country {
        name: "Denmark",
        iso: "DK",
        dial: "+45",
        locale: "da-DK",
        postal_hint: "0000",
        aliases: &["danmark", "dk"],
    },
    Country {
        name: "Sweden",
        iso: "SE",
        dial: "+46",
        locale: "sv-SE",
        postal_hint: "000 00",
        aliases: &["sverige", "se"],
    },
    Country {
        name: "Norway",
        iso: "NO",
        dial: "+47",
        locale: "nb-NO",
        postal_hint: "0000",
        aliases: &["norge", "no"],
    },
    Country {
        name: "Finland",
        iso: "FI",
        dial: "+358",
        locale: "fi-FI",
        postal_hint: "00000",
        aliases: &["suomi", "fi"],
    },
    Country {
        name: "Poland",
        iso: "PL",
        dial: "+48",
        locale: "pl-PL",
        postal_hint: "00-000",
        aliases: &["polska", "pl"],
    },
    Country {
        name: "Czech Republic",
        iso: "CZ",
        dial: "+420",
        locale: "cs-CZ",
        postal_hint: "000 00",
        aliases: &["czechia", "cesko", "česko", "cz"],
    },
    Country {
        name: "Greece",
        iso: "GR",
        dial: "+30",
        locale: "el-GR",
        postal_hint: "000 00",
        aliases: &["hellas", "ellada", "gr"],
    },
    Country {
        name: "Romania",
        iso: "RO",
        dial: "+40",
        locale: "ro-RO",
        postal_hint: "000000",
        aliases: &["ro"],
    },
    Country {
        name: "Canada",
        iso: "CA",
        dial: "+1",
        locale: "en-CA",
        postal_hint: "A9A 9A9",
        aliases: &["ca"],
    },
    Country {
        name: "Mexico",
        iso: "MX",
        dial: "+52",
        locale: "es-MX",
        postal_hint: "00000",
        aliases: &["méxico", "mx"],
    },
    Country {
        name: "Argentina",
        iso: "AR",
        dial: "+54",
        locale: "es-AR",
        postal_hint: "0000",
        aliases: &["ar"],
    },
    Country {
        name: "Chile",
        iso: "CL",
        dial: "+56",
        locale: "es-CL",
        postal_hint: "0000000",
        aliases: &["cl"],
    },
    Country {
        name: "Colombia",
        iso: "CO",
        dial: "+57",
        locale: "es-CO",
        postal_hint: "000000",
        aliases: &["co"],
    },
    Country {
        name: "Australia",
        iso: "AU",
        dial: "+61",
        locale: "en-AU",
        postal_hint: "0000",
        aliases: &["au"],
    },
    Country {
        name: "New Zealand",
        iso: "NZ",
        dial: "+64",
        locale: "en-NZ",
        postal_hint: "0000",
        aliases: &["aotearoa", "nz"],
    },
    Country {
        name: "Japan",
        iso: "JP",
        dial: "+81",
        locale: "ja-JP",
        postal_hint: "000-0000",
        aliases: &["nippon", "jp"],
    },
    Country {
        name: "India",
        iso: "IN",
        dial: "+91",
        locale: "en-IN",
        postal_hint: "000000",
        aliases: &["bharat"],
    },
    Country {
        name: "South Africa",
        iso: "ZA",
        dial: "+27",
        locale: "en-ZA",
        postal_hint: "0000",
        aliases: &["rsa", "za"],
    },
    Country {
        name: "China",
        iso: "CN",
        dial: "+86",
        locale: "zh-CN",
        postal_hint: "000000",
        aliases: &["prc", "cn"],
    },
];

/// Tokens curtos que colidem com palavras comuns em localizações ("in", "no",
/// "it", "at"). Não são usados sozinhos para decidir o país.
const AMBIGUOUS_TOKENS: &[&str] = &[
    "in", "no", "it", "at", "be", "is", "to", "do", "of", "on", "or", "as", "an", "a", "e",
];

pub const LANGUAGES: &[&str] = &[
    "Português",
    "English",
    "Español",
    "Français",
    "Deutsch",
    "Italiano",
    "Nederlands",
    "Polski",
];

pub fn all() -> &'static [Country] {
    COUNTRIES
}

pub fn find(name: &str) -> Option<&'static Country> {
    let wanted = normalize(name);
    if wanted.is_empty() {
        return None;
    }
    COUNTRIES.iter().find(|c| {
        normalize(c.name) == wanted
            || normalize(c.iso) == wanted
            || c.aliases.iter().any(|a| normalize(a) == wanted)
    })
}

pub fn dial_code(country: &str) -> &'static str {
    find(country).map(|c| c.dial).unwrap_or("")
}

pub fn postal_hint(country: &str) -> &'static str {
    find(country).map(|c| c.postal_hint).unwrap_or("")
}

pub fn locale_for_country(country: &str) -> &'static str {
    find(country).map(|c| c.locale).unwrap_or("en-US")
}

/// Locale a aplicar ao navegador. O idioma escolhido tem prioridade, mas
/// `Português` continua a respeitar `pt-BR` no Brasil.
pub fn locale_for(language: &str, country: &str) -> &'static str {
    let lang = normalize(language);
    let country_locale = locale_for_country(country);
    match lang.as_str() {
        "portugues" | "portuguese" => {
            if find(country).map(|c| c.iso) == Some("BR") {
                "pt-BR"
            } else {
                "pt-PT"
            }
        }
        "english" | "ingles" => country_locale,
        "espanol" | "spanish" => "es-ES",
        "frances" | "french" => "fr-FR",
        "deutsch" | "german" | "alemao" => "de-DE",
        "italiano" | "italian" => "it-IT",
        "nederlands" | "dutch" => "nl-NL",
        "polski" | "polish" => "pl-PL",
        _ => country_locale,
    }
}

/// Normaliza texto para comparação: minúsculas, sem acentos, pontuação
/// convertida em espaço e espaços colapsados. Não depende de crates externas.
pub fn normalize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        for lower in ch.to_lowercase() {
            if let Some(replacement) = fold_accent(lower) {
                out.push_str(replacement);
            } else if lower.is_alphanumeric() {
                out.push(lower);
            } else {
                push_separator(&mut out);
            }
        }
    }
    out.trim().to_string()
}

fn push_separator(out: &mut String) {
    if !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
}

fn fold_accent(c: char) -> Option<&'static str> {
    Some(match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' => "c",
        'ď' | 'đ' => "d",
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
        'ğ' => "g",
        'í' | 'ì' | 'î' | 'ï' | 'ī' | 'į' => "i",
        'ł' => "l",
        'ñ' | 'ń' | 'ň' => "n",
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => "o",
        'ř' => "r",
        'ś' | 'š' | 'ş' => "s",
        'ť' | 'ţ' => "t",
        'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => "u",
        'ý' | 'ÿ' => "y",
        'ž' | 'ź' | 'ż' => "z",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        _ => return None,
    })
}

/// `true` se o texto (localização de uma vaga) pertence ao país indicado.
pub fn text_matches(text: &str, country: &str) -> bool {
    let hay = normalize(text);
    if hay.is_empty() || country.trim().is_empty() {
        return false;
    }

    let tokens: Vec<String> = if let Some(info) = find(country) {
        std::iter::once(info.name)
            .chain(std::iter::once(info.iso))
            .chain(info.aliases.iter().copied())
            .map(normalize)
            .filter(|t| !t.is_empty() && !AMBIGUOUS_TOKENS.contains(&t.as_str()))
            .collect()
    } else {
        vec![normalize(country)]
    };

    tokens.iter().any(|token| contains_token(&hay, token))
}

fn contains_token(hay: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    if token.contains(' ') || token.chars().count() > 3 {
        hay.contains(token)
    } else {
        // ISO/abreviaturas curtas só contam como palavra inteira.
        hay.split_whitespace().any(|word| word == token)
    }
}

/// Substitui (ou adiciona) o prefixo telefónico do país selecionado.
/// Ex.: `+34 600...` em Portugal passa a `+351 600...`; um número local
/// `912345678` passa a `+351 912345678`.
pub fn apply_dial_code(phone: &str, country: &str) -> String {
    let code = dial_code(country);
    if code.is_empty() {
        return phone.trim().to_string();
    }

    let trimmed = phone.trim();
    if let Some(rest) = trimmed.strip_prefix('+') {
        let digits = rest
            .char_indices()
            .find(|(_, c)| !c.is_ascii_digit())
            .map(|(idx, _)| idx)
            .unwrap_or(rest.len());
        let after = rest[digits..].trim_start();
        if after.is_empty() {
            code.to_string()
        } else {
            format!("{code} {after}")
        }
    } else if trimmed.is_empty() {
        code.to_string()
    } else {
        format!("{code} {trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_removes_accents_and_punctuation() {
        assert_eq!(normalize("  São Paulo,  BR "), "sao paulo br");
        assert_eq!(normalize("C# .NET"), "c net");
        assert_eq!(normalize("Português"), "portugues");
    }

    #[test]
    fn country_matching_accepts_aliases_and_iso() {
        assert!(text_matches("Porto, Portugal", "Portugal"));
        assert!(text_matches("Madrid, España", "Spain"));
        assert!(text_matches("Berlin, Deutschland", "Germany"));
        assert!(text_matches("London, UK", "United Kingdom"));
        assert!(text_matches("São Paulo, Brasil", "Brazil"));
        assert!(text_matches("New York, NY, United States", "United States"));
        assert!(!text_matches("Dublin, Ireland", "Portugal"));
        assert!(!text_matches("Remote in Europe", "India"));
    }

    #[test]
    fn dial_code_is_replaced_not_duplicated() {
        assert_eq!(apply_dial_code("", "Portugal"), "+351");
        assert_eq!(
            apply_dial_code("912 345 678", "Portugal"),
            "+351 912 345 678"
        );
        assert_eq!(
            apply_dial_code("+34 600 000 000", "Portugal"),
            "+351 600 000 000"
        );
        assert_eq!(
            apply_dial_code("+1 (555) 010-9999", "Brazil"),
            "+55 (555) 010-9999"
        );
    }

    #[test]
    fn language_locale_respects_country() {
        assert_eq!(locale_for("Português", "Brazil"), "pt-BR");
        assert_eq!(locale_for("Português", "Portugal"), "pt-PT");
        assert_eq!(locale_for("English", "United Kingdom"), "en-GB");
        assert_eq!(locale_for("", "Spain"), "es-ES");
    }

    #[test]
    fn every_country_has_unique_iso() {
        let mut seen = std::collections::HashSet::new();
        for c in COUNTRIES {
            assert!(seen.insert(c.iso), "ISO duplicado: {}", c.iso);
            assert!(c.dial.starts_with('+'));
            assert!(!c.name.is_empty());
        }
    }
}
