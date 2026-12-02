use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Preset nomeado de pesquisas (ex.: "Porto backend", "Braga .NET").
/// Guarda a configuração de pesquisa para reutilizar sem reescrever campos.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SearchProfile {
    pub name: String,
    pub keywords: Vec<String>,
    pub searches: Vec<String>,
    pub auto_searches: bool,
    pub remote_only: bool,
    pub city: String,
    pub postal_code: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    /// true = o próprio app abre o navegador (perfil dedicado em user_data_dir).
    /// false = conecta num navegador que VOCÊ abriu antes com --remote-debugging-port=cdp_port
    pub launch_browser: bool,
    /// Porta de debug usada quando launch_browser = false
    pub cdp_port: u16,
    /// Caminho do executável Chromium. Vazio = detecta Chrome/Edge/Brave automaticamente.
    pub browser_path: String,
    /// Diretório de perfil dedicado (mantém você logado entre execuções).
    pub user_data_dir: String,
    /// Sub-pasta do perfil dentro do user_data_dir
    pub profile_directory: String,
    /// URLs de busca do LinkedIn (modo manual/avançado). Dica: f_TPR=r86400 = últimas 24h,
    /// f_AL=true = só Easy Apply.
    pub searches: Vec<String>,
    /// Palavras-chave usadas para gerar pesquisas automaticamente (uma por linha na UI).
    pub keywords: Vec<String>,
    /// true = gera URLs a partir de país + cidade/código postal + palavras-chave.
    /// false = usa `searches` como modo avançado, filtrando pelo país escolhido.
    pub auto_searches: bool,
    /// true = acrescenta `f_WT=2` (apenas remoto) às pesquisas geradas.
    pub remote_only: bool,
    pub max_pages_per_search: u32,
    /// Limite de candidaturas reais (SENT) por dia — proteção anti-ban
    pub max_applications_per_day: u32,
    /// Pausa aleatória entre ações (ms)
    pub min_delay_ms: u64,
    pub max_delay_ms: u64,
    /// true = preenche tudo mas NÃO envia (recomendado nas primeiras execuções)
    pub dry_run: bool,
    /// true = apenas regista as vagas no CSV (LISTED), sem abrir formulários
    /// nem candidatar-se. Não consome o limite diário de candidaturas.
    #[serde(default)]
    pub list_only: bool,
    /// CSV onde cada candidatura/skip é registrado
    pub log_file: String,
    /// Salva PNG em ./debug quando algo falha
    pub screenshot_on_error: bool,
    /// Se true, pede dados ao usuário via stdin antes de rodar (modo interativo).
    pub interactive: bool,
    /// Caminho do currículo (PDF) para anexar em campos de upload obrigatório.
    pub resume_path: String,
    /// Intervalo mínimo entre envios de candidatura (ms). Padrão: 15 min (900000 ms).
    pub application_interval_ms: u64,
    /// Idioma selecionado para a interface/fluxo (ex.: "Português", "English").
    #[serde(default)]
    pub language: String,
    /// País selecionado para filtrar candidaturas/pesquisas (ex.: "Portugal").
    #[serde(default)]
    pub country: String,
    /// Cidade usada para montar a localização da pesquisa.
    #[serde(default)]
    pub city: String,
    /// Código postal para pesquisar vagas na área selecionada.
    #[serde(default)]
    pub postal_code: String,
    /// Presets nomeados de pesquisas, geridos na aba Pesquisas.
    #[serde(default)]
    pub search_profiles: Vec<SearchProfile>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            launch_browser: true,
            cdp_port: 9222,
            browser_path: String::new(),
            user_data_dir: "chrome-profile".into(),
            profile_directory: "Default".into(),
            searches: vec![],
            keywords: vec![],
            auto_searches: true,
            remote_only: false,
            max_pages_per_search: 3,
            max_applications_per_day: 25,
            min_delay_ms: 45_000,
            max_delay_ms: 120_000,
            dry_run: true,
            list_only: false,
            log_file: "applied.csv".into(),
            screenshot_on_error: false,
            interactive: true,
            resume_path: String::new(),
            application_interval_ms: 900_000,
            language: String::new(),
            country: String::new(),
            city: String::new(),
            postal_code: String::new(),
            search_profiles: Vec::new(),
        }
    }
}

impl Config {
    pub fn load(path: &str) -> Result<Config> {
        let raw = std::fs::read_to_string(path).with_context(|| format!("lendo {path}"))?;
        serde_json::from_str(&raw).with_context(|| format!("JSON inválido em {path}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_profiles_roundtrip_and_legacy_config() {
        let mut cfg = Config::default();
        cfg.search_profiles.push(SearchProfile {
            name: "Porto backend".into(),
            keywords: vec![".NET".into(), "backend".into()],
            city: "Porto".into(),
            postal_code: "4000-000".into(),
            auto_searches: true,
            ..Default::default()
        });
        let json = serde_json::to_string(&cfg).unwrap();
        let loaded: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.search_profiles, cfg.search_profiles);

        // Config antiga, sem o campo, continua válida.
        let legacy: Config = serde_json::from_str("{}").unwrap();
        assert!(legacy.search_profiles.is_empty());
        assert!(legacy.dry_run);
    }
}
