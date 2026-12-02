//! Interface desktop (egui): workspace operacional de 3 painéis.
//!
//! Uma única superfície densa (estilo Linear/Superhuman): barra superior com
//! Pause/Resume global, barra lateral com navegação/filtros/ritmo, fila
//! scaneável no centro e inspetor + editor à direita. A UI não contém regras
//! de automação: apenas recolhe dados, valida com [`crate::validation`],
//! persiste com [`crate::persist`] e lança a thread que corre o fluxo do
//! LinkedIn. Todo o estado visual vive em [`UiState`].

use crate::config::{Config, SearchProfile};
use crate::countries;
use crate::file_picker;
use crate::i18n::l;
use crate::logging::{self, Logger};
use crate::pending::{self, PendingQuestion, PendingStore};
use crate::persist;
use crate::profile::Profile;
use crate::queue::{self, QueueFilter, QueueItem, QueueStatus};
use crate::search;
use crate::templates;
use crate::theme::{self, tokens as t};
use crate::validation::{self, ValidationReport};
use eframe::egui;
use egui::{Align, Color32, Layout, RichText, Rounding, Stroke, Vec2};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex as AsyncMutex};

pub const CONFIG_PATH: &str = "config.json";
pub const PROFILE_PATH: &str = "profile.json";
pub const PENDING_PATH: &str = "pending_questions.json";

const FEED_URL: &str = "https://www.linkedin.com/feed/";
const LOGIN_WAIT_STEPS: usize = 100;
/// Quantas linhas da fila são desenhadas de cada vez.
const QUEUE_ROWS: usize = 200;

// ── Eventos da thread de automação ───────────────────────────────────────────

#[derive(Clone, Debug)]
pub enum UiEvent {
    Log(String),
    Status(String),
    Progress {
        current: usize,
        total: usize,
        label: String,
    },
    SentCount(u32),
    PendingQuestion(PendingQuestion),
    Finished,
}

/// Secções da barra lateral (substituem os antigos ecrãs + abas).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    /// Fila operacional (centro) + inspetor do item selecionado.
    Fila,
    Dados,
    Pesquisas,
    Respostas,
    Pendentes,
    Estatisticas,
    Historico,
}

impl NavSection {
    pub const ALL: [NavSection; 7] = [
        Self::Fila,
        Self::Dados,
        Self::Pesquisas,
        Self::Respostas,
        Self::Pendentes,
        Self::Estatisticas,
        Self::Historico,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fila => l("Fila", "Queue"),
            Self::Dados => l("Dados", "Profile"),
            Self::Pesquisas => l("Pesquisas", "Searches"),
            Self::Respostas => l("Respostas", "Answers"),
            Self::Pendentes => l("Pendentes", "Pending"),
            Self::Estatisticas => l("Estatísticas", "Stats"),
            Self::Historico => l("Histórico", "History"),
        }
    }
}

/// Modo de execução escolhido no Lobby. Traduz-se em dois interruptores do
/// `config.json` (`dry_run` e `list_only`), mantendo-os consistentes:
/// listar implica `dry_run` (não há candidatura) e envio real implica os dois
/// desligados.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RunMode {
    ListOnly,
    DryRun,
    Live,
}

impl RunMode {
    fn from_state(state: &UiState) -> Self {
        if state.list_only {
            Self::ListOnly
        } else if state.dry_run {
            Self::DryRun
        } else {
            Self::Live
        }
    }

    fn apply(self, state: &mut UiState) {
        match self {
            Self::ListOnly => {
                state.list_only = true;
                state.dry_run = true;
            }
            Self::DryRun => {
                state.list_only = false;
                state.dry_run = true;
            }
            Self::Live => {
                state.list_only = false;
                state.dry_run = false;
            }
        }
    }

    /// Nome curto usado nas etiquetas e nos *chips*.
    fn label(self) -> &'static str {
        match self {
            Self::ListOnly => l("Apenas listar", "List only"),
            Self::DryRun => "Dry run",
            Self::Live => l("Envio real", "Live send"),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::ListOnly => l("Apenas listar vagas", "List jobs only"),
            Self::DryRun => l(
                "Dry run (preencher sem enviar)",
                "Dry run (fill without sending)",
            ),
            Self::Live => l("Envio real", "Live send"),
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::ListOnly => l(
                "Lê as vagas, filtra por país/palavras e regista no CSV. Não abre formulários nem gasta o limite diário.",
                "Reads jobs, filters by country/keywords and logs them to the CSV. Opens no forms and uses no daily limit.",
            ),
            Self::DryRun => l(
                "Abre cada vaga e preenche o formulário Easy Apply, mas nunca clica em Submeter. Recomendado para testar.",
                "Opens each job and fills the Easy Apply form, but never clicks Submit. Recommended for testing.",
            ),
            Self::Live => l(
                "Submete candidaturas reais, respeitando o intervalo e o limite diário. Risco de restrição da conta.",
                "Submits real applications, respecting the interval and daily limit. Account restriction risk.",
            ),
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::ListOnly => t::PRIMARY_HOVER,
            Self::DryRun => t::SUCCESS,
            Self::Live => t::DANGER,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProgressInfo {
    pub current: usize,
    pub total: usize,
    pub label: String,
}

// ── Estado da UI ─────────────────────────────────────────────────────────────

pub struct UiState {
    /// Secção ativa da barra lateral.
    pub nav: NavSection,

    // execução
    pub running: bool,
    pub sent_count: u32,
    pub status_text: String,
    pub logs: Vec<String>,
    pub stop_flag: Arc<AtomicBool>,
    pub stop_requested: bool,
    pub autoscroll: bool,
    pub started_at: Option<Instant>,
    pub run_duration: Option<Duration>,
    pub progress: Option<ProgressInfo>,

    // pausa global da fila (Pause/Resume da barra superior)
    pub paused: bool,
    pub pause_flag: Arc<AtomicBool>,

    // feedback
    pub show_errors: bool,
    pub validation_open: bool,
    pub startup_error: Option<String>,
    pub message: Option<(String, bool)>,
    pub last_saved: Option<String>,

    // dados
    pub first_name: String,
    pub last_name: String,
    pub phone: String,
    pub email: String,
    pub experience: String,
    pub salary: String,
    pub notice: String,
    pub link: String,
    pub resume_path: String,

    // pesquisas
    pub keywords_text: String,
    pub searches_text: String,
    pub auto_searches: bool,
    pub remote_only: bool,
    pub max_pages: String,
    pub city: String,
    pub postal_code: String,

    // perfis de pesquisa
    pub search_profiles: Vec<SearchProfile>,
    pub selected_profile: String,
    pub profile_name: String,

    // respostas
    pub skip_keywords_text: String,

    // execução (formulário)
    pub interval_min: String,
    pub max_per_day: String,
    pub dry_run: bool,
    pub list_only: bool,

    // idioma / país
    pub language: String,
    pub country: String,
    pub show_language_country: bool,

    // pendentes
    pub pending: PendingStore,
    pub pending_answers: Vec<String>,
    /// Pergunta pendente selecionada (chave normalizada), para o inspetor.
    pub pending_selected: Option<String>,

    // fila operacional
    pub queue_items: Vec<QueueItem>,
    pub queue_filter: QueueFilter,
    pub queue_query: String,
    /// Id do item selecionado na fila (estável entre refrescos).
    pub queue_selected: Option<String>,

    // pacing (segundos/minutos, como na UI)
    pub delay_min_s: String,
    pub delay_max_s: String,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            nav: NavSection::Fila,
            running: false,
            paused: false,
            pause_flag: Arc::new(AtomicBool::new(false)),
            sent_count: 0,
            status_text: "Pronto para configurar".into(),
            logs: Vec::new(),
            stop_flag: Arc::new(AtomicBool::new(false)),
            stop_requested: false,
            autoscroll: true,
            started_at: None,
            run_duration: None,
            progress: None,
            show_errors: false,
            validation_open: false,
            startup_error: None,
            message: None,
            last_saved: None,
            first_name: String::new(),
            last_name: String::new(),
            phone: String::new(),
            email: String::new(),
            experience: String::new(),
            salary: String::new(),
            notice: String::new(),
            link: String::new(),
            resume_path: String::new(),
            keywords_text: String::new(),
            searches_text: String::new(),
            auto_searches: true,
            remote_only: false,
            max_pages: "3".into(),
            city: String::new(),
            postal_code: String::new(),
            search_profiles: Vec::new(),
            selected_profile: String::new(),
            profile_name: String::new(),
            skip_keywords_text: String::new(),
            interval_min: "15".into(),
            max_per_day: "10".into(),
            dry_run: true,
            list_only: false,
            language: String::new(),
            country: String::new(),
            show_language_country: false,
            pending: PendingStore::default(),
            pending_answers: Vec::new(),
            pending_selected: None,
            queue_items: Vec::new(),
            queue_filter: QueueFilter::All,
            queue_query: String::new(),
            queue_selected: None,
            delay_min_s: "45".into(),
            delay_max_s: "120".into(),
        }
    }
}

pub struct App {
    pub state: UiState,
    pub cfg: Config,
    pub profile: Profile,
    log: Option<Arc<AsyncMutex<Logger>>>,
    pub rx: mpsc::UnboundedReceiver<UiEvent>,
    pub tx: mpsc::UnboundedSender<UiEvent>,
    pid_slot: Arc<Mutex<Option<u32>>>,
    /// Última releitura do CSV para a fila (evita reler a cada frame).
    last_refresh: Option<Instant>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: Config,
        profile: Profile,
        tx: mpsc::UnboundedSender<UiEvent>,
        rx: mpsc::UnboundedReceiver<UiEvent>,
        pid_slot: Arc<Mutex<Option<u32>>>,
        startup_error: Option<String>,
    ) -> Self {
        theme::apply_theme(&cc.egui_ctx);

        let pending = PendingStore::load(PENDING_PATH);
        let mut state = UiState {
            pending_answers: vec![String::new(); pending.items.len()],
            pending,
            ..Default::default()
        };

        state.first_name = profile_text(&profile, &["first name", "primeiro nome"]);
        state.last_name = profile_text(
            &profile,
            &["last name", "sobrenome", "ultimo nome", "último nome"],
        );
        state.phone = profile_text(
            &profile,
            &["phone", "telefone", "celular", "mobile", "whatsapp"],
        );
        state.email = profile_text(&profile, &["email", "e-mail"]);
        state.experience = profile_text(
            &profile,
            &[
                "years of experience",
                "anos de experiencia",
                "anos de experiência",
                "tempo de experiencia",
                "tempo de experiência",
            ],
        );
        state.salary = profile_text(
            &profile,
            &[
                "salary",
                "salario",
                "salário",
                "pretensao",
                "pretensão",
                "remuneracao",
                "remuneração",
            ],
        );
        state.notice = profile_text(
            &profile,
            &[
                "notice",
                "aviso previo",
                "aviso prévio",
                "disponibilidade",
                "start date",
                "quando pode comecar",
                "quando pode começar",
            ],
        );
        state.link = profile_text(&profile, &["linkedin", "portfolio", "github", "site"]);
        state.skip_keywords_text = profile.skip_keywords.join("\n");

        state.resume_path = cfg.resume_path.clone();
        state.keywords_text = cfg.keywords.join("\n");
        state.searches_text = cfg.searches.join("\n");
        state.auto_searches = cfg.auto_searches;
        state.remote_only = cfg.remote_only;
        state.max_pages = cfg.max_pages_per_search.max(1).to_string();
        // A localização das pesquisas vive em config.json. Nunca é preenchida
        // a partir da resposta "city" do perfil: são conceitos diferentes e
        // misturá-los geraria pesquisas em locais errados.
        state.city = cfg.city.clone();
        state.postal_code = cfg.postal_code.clone();
        state.search_profiles = cfg.search_profiles.clone();
        state.interval_min = (cfg.application_interval_ms / 60_000).max(1).to_string();
        state.max_per_day = cfg.max_applications_per_day.to_string();
        state.dry_run = cfg.dry_run;
        state.list_only = cfg.list_only;
        state.language = cfg.language.clone();
        state.country = cfg.country.clone();
        state.delay_min_s = (cfg.min_delay_ms / 1000).max(1).to_string();
        state.delay_max_s = (cfg.max_delay_ms / 1000).max(1).to_string();

        let (log, log_error) = match Logger::open(&cfg.log_file) {
            Ok(logger) => (Some(Arc::new(AsyncMutex::new(logger))), None),
            Err(error) => (
                None,
                Some(format!(
                    "Não foi possível abrir o CSV de registo ({}): {error}",
                    cfg.log_file
                )),
            ),
        };
        state.sent_count = log
            .as_ref()
            .map(|l| l.blocking_lock().count_today())
            .unwrap_or(0);

        let mut startup_errors: Vec<String> = Vec::new();
        if let Some(error) = startup_error {
            startup_errors.push(error);
        }
        if let Some(error) = log_error {
            startup_errors.push(error);
        }
        if !startup_errors.is_empty() {
            state.startup_error = Some(startup_errors.join("\n\n"));
        }

        let mut app = Self {
            state,
            cfg,
            profile,
            log,
            rx,
            tx,
            pid_slot,
            last_refresh: None,
        };
        app.refresh_queue();
        app
    }

    // ── Fila operacional ────────────────────────────────────────────────────

    /// Reconstroi os itens da fila a partir do CSV (mais recentes primeiro).
    fn refresh_queue(&mut self) {
        let Some(log) = self.log.clone() else {
            return;
        };
        let records = log.blocking_lock().read_records();
        self.state.queue_items = records
            .into_iter()
            .rev()
            .map(QueueItem::from_record)
            .collect();
        // Mantém a seleção apontando para um item que ainda existe.
        if let Some(id) = &self.state.queue_selected {
            if !self.state.queue_items.iter().any(|item| &item.id() == id) {
                self.state.queue_selected = None;
            }
        }
        self.last_refresh = Some(Instant::now());
    }

    /// Releitura com intervalo mínimo, para não bater no CSV a cada frame.
    fn refresh_queue_throttled(&mut self) {
        let stale = self
            .last_refresh
            .map(|t| t.elapsed() >= Duration::from_secs(3))
            .unwrap_or(true);
        if stale {
            self.refresh_queue();
        }
    }

    /// Reconta os envios de hoje depois de uma ação manual no CSV.
    fn recount_today(&mut self) {
        if let Some(log) = self.log.clone() {
            self.state.sent_count = log.blocking_lock().count_today();
        }
    }

    /// Muda o estado de um registo da fila (SENT / NEEDS_ANSWERS / FAILED).
    fn set_queue_status(&mut self, item: &QueueItem, status: &str) {
        let Some(log) = self.log.clone() else {
            self.state.message = Some((
                l(
                    "O CSV de registo não está disponível.",
                    "The log CSV is not available.",
                )
                .into(),
                true,
            ));
            return;
        };
        // O lock é largado antes de agir sobre o estado (evita deadlock e locks longos).
        let outcome = {
            let mut guard = log.blocking_lock();
            guard.set_status(&item.record.timestamp, &item.record.job_id, status)
        };
        match outcome {
            Ok(true) => {
                self.recount_today();
                self.refresh_queue();
                let label = queue::QueueStatus::from_csv(status).label();
                self.state.message = Some((format!("{} {label}", l("Estado:", "Status:")), false));
            }
            Ok(false) => {
                self.state.message = Some((
                    l(
                        "Registo não encontrado no CSV.",
                        "Record not found in the CSV.",
                    )
                    .into(),
                    true,
                ));
            }
            Err(error) => {
                self.state.message = Some((
                    format!(
                        "{}{error}",
                        l(
                            "Não foi possível alterar o CSV: ",
                            "Could not update the CSV: "
                        )
                    ),
                    true,
                ));
            }
        }
    }

    /// Elimina um registo da fila (e do CSV).
    fn delete_queue_item(&mut self, item: &QueueItem) {
        let Some(log) = self.log.clone() else {
            self.state.message = Some((
                l(
                    "O CSV de registo não está disponível.",
                    "The log CSV is not available.",
                )
                .into(),
                true,
            ));
            return;
        };
        let outcome = {
            let mut guard = log.blocking_lock();
            guard.remove_record(&item.record.timestamp, &item.record.job_id)
        };
        match outcome {
            Ok(true) => {
                if self.state.queue_selected.as_deref() == Some(item.id().as_str()) {
                    self.state.queue_selected = None;
                }
                self.recount_today();
                self.refresh_queue();
                self.state.message = Some((
                    l("Vaga eliminada do registo.", "Job removed from the log.").into(),
                    false,
                ));
            }
            Ok(false) => {
                self.state.message = Some((
                    l(
                        "Registo não encontrado no CSV.",
                        "Record not found in the CSV.",
                    )
                    .into(),
                    true,
                ));
            }
            Err(error) => {
                self.state.message = Some((
                    format!(
                        "{}{error}",
                        l(
                            "Não foi possível reescrever o CSV: ",
                            "Could not rewrite the CSV: "
                        )
                    ),
                    true,
                ));
            }
        }
    }

    fn read_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                UiEvent::Log(line) => self.state.logs.push(line),
                UiEvent::Status(status) => self.state.status_text = status,
                UiEvent::Progress {
                    current,
                    total,
                    label,
                } => {
                    self.state.progress = Some(ProgressInfo {
                        current,
                        total,
                        label,
                    });
                }
                UiEvent::SentCount(count) => {
                    self.state.sent_count = count;
                    self.refresh_queue_throttled();
                }
                UiEvent::PendingQuestion(question) => {
                    if self.state.pending.add(question) {
                        self.state.pending_answers.push(String::new());
                    }
                }
                UiEvent::Finished => {
                    let was_stopping = self.state.stop_requested;
                    self.state.running = false;
                    self.state.stop_requested = false;
                    self.state.paused = false;
                    self.state.pause_flag.store(false, Ordering::Relaxed);
                    self.state.progress = None;
                    self.state.run_duration = self.state.started_at.map(|t| t.elapsed());
                    self.refresh_queue();
                    if was_stopping {
                        self.state.status_text = "Parado pelo utilizador".into();
                    } else if self.state.status_text == "Iniciando..."
                        || self.state.status_text == "A processar vagas…"
                    {
                        self.state.status_text = "Concluído".into();
                    }
                }
            }
            ctx.request_repaint();
        }
    }

    // ── Persistência ─────────────────────────────────────────────────────────

    fn build_config(&self) -> Config {
        config_from_state(&self.state, &self.cfg)
    }

    fn build_profile(&self) -> Profile {
        profile_from_state(&self.state, &self.profile)
    }

    fn save_all(&mut self) {
        let cfg = self.build_config();
        let profile = self.build_profile();

        if let Err(error) = persist::save_json(CONFIG_PATH, &cfg) {
            self.state.message = Some((
                format!("Não foi possível guardar config.json: {error}"),
                true,
            ));
            return;
        }
        if let Err(error) = persist::save_json(PROFILE_PATH, &profile) {
            self.state.message = Some((
                format!("Não foi possível guardar profile.json: {error}"),
                true,
            ));
            return;
        }
        if let Err(error) = self.state.pending.save() {
            self.state.message = Some((
                format!("Não foi possível guardar pending_questions.json: {error}"),
                true,
            ));
            return;
        }

        self.cfg = cfg;
        self.profile = profile;
        self.state.last_saved = Some(now_clock());
        self.state.message = Some(("Configuração guardada.".into(), false));
    }

    fn config_validation(&self) -> ValidationReport {
        let mut report = validation::validate_for_run(&self.build_config(), &self.build_profile());
        for error in self.pacing().errors() {
            report.error(error);
        }
        if let Ok(pages) = self.state.max_pages.trim().parse::<u32>() {
            if pages > 50 {
                report.error("O número de páginas por pesquisa deve ser no máximo 50.");
            }
        }
        if self.log.is_none() {
            report.error(
                "O CSV de registo não está disponível. Corrija log_file em config.json e reabra a app.",
            );
        }
        report
    }

    // ── Arranque da automação ────────────────────────────────────────────────

    fn start_automation(&mut self, ctx: &egui::Context) {
        if self.state.running {
            return;
        }

        let cfg = self.build_config();
        let profile = self.build_profile();
        // Inclui o pacing (pausas, intervalo, limite) na validação que bloqueia
        // o arranque — os mesmos erros aparecem inline na barra lateral.
        let report = self.config_validation();
        let pages_ok = (1..=50).contains(&cfg.max_pages_per_search);
        if !report.is_ok() || !pages_ok {
            self.state.nav = NavSection::Dados;
            self.state.show_errors = true;
            self.state.validation_open = true;
            self.state.message = Some((
                format!(
                    "Corrija {} erro(s) antes de iniciar.",
                    report.errors.len() + if pages_ok { 0 } else { 1 }
                ),
                true,
            ));
            return;
        }
        let Some(log) = self.log.clone() else {
            self.state.nav = NavSection::Dados;
            self.state.message = Some((
                "O CSV de registo não está disponível. Corrija log_file em config.json.".into(),
                true,
            ));
            return;
        };

        if let Err(error) = persist::save_json(CONFIG_PATH, &cfg) {
            self.state.nav = NavSection::Dados;
            self.state.message = Some((
                format!("Não foi possível guardar config.json: {error}"),
                true,
            ));
            return;
        }
        if let Err(error) = persist::save_json(PROFILE_PATH, &profile) {
            self.state.nav = NavSection::Dados;
            self.state.message = Some((
                format!("Não foi possível guardar profile.json: {error}"),
                true,
            ));
            return;
        }

        self.cfg = cfg.clone();
        self.profile = profile.clone();
        let sent_today = log.blocking_lock().count_today();

        self.state.running = true;
        self.state.stop_flag = Arc::new(AtomicBool::new(false));
        self.state.stop_requested = false;
        self.state.paused = false;
        self.state.pause_flag = Arc::new(AtomicBool::new(false));
        self.state.pause_flag.store(false, Ordering::Relaxed);
        self.state.started_at = Some(Instant::now());
        self.state.run_duration = None;
        self.state.progress = None;
        self.state.sent_count = sent_today;
        self.state.nav = NavSection::Fila;
        self.state.status_text = "Iniciando...".into();
        self.state.logs.clear();
        self.state.message = None;

        let stop_flag = self.state.stop_flag.clone();
        let pause_flag = self.state.pause_flag.clone();
        let pid_slot = self.pid_slot.clone();
        let tx = self.tx.clone();
        let pending_path = PENDING_PATH.to_string();
        ctx.request_repaint();

        std::thread::spawn(move || {
            let runtime = match tokio::runtime::Runtime::new() {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = tx.send(UiEvent::Status("Erro ao iniciar a automação".into()));
                    let _ = tx.send(UiEvent::Log(format!("Erro ao criar runtime: {error}")));
                    let _ = tx.send(UiEvent::Finished);
                    return;
                }
            };
            runtime.block_on(run_automation(
                cfg,
                profile,
                log,
                pending_path,
                tx,
                stop_flag,
                pause_flag,
                pid_slot,
            ));
        });
    }

    // ── Ecrã: Lobby ──────────────────────────────────────────────────────────

    /// Guarda só os interruptores do modo no `config.json`, sem despejar
    /// alterações por gravar de outros ecrãs.
    fn persist_run_mode(&mut self) {
        let mut cfg = self.cfg.clone();
        cfg.dry_run = self.state.dry_run;
        cfg.list_only = self.state.list_only;
        match persist::save_json(CONFIG_PATH, &cfg) {
            Ok(()) => {
                self.cfg = cfg;
                self.state.message = Some((l("Modo guardado.", "Mode saved.").into(), false));
            }
            Err(error) => {
                self.state.message = Some((
                    format!(
                        "{} {error}",
                        l(
                            "O modo mudou, mas não foi possível guardar config.json:",
                            "The mode changed, but config.json could not be saved:"
                        )
                    ),
                    true,
                ));
            }
        }
    }

    // ── Workspace: barra superior ────────────────────────────────────────────

    /// Pausa/retoma global da fila (afeta a thread de automação entre vagas).
    fn toggle_pause(&mut self) {
        self.state.paused = !self.state.paused;
        self.state
            .pause_flag
            .store(self.state.paused, Ordering::Relaxed);
        self.state.logs.push(if self.state.paused {
            "Fila pausada pelo utilizador.".into()
        } else {
            "Fila retomada.".into()
        });
        if self.state.paused {
            self.state.status_text = "Pausado".into();
        } else if self.state.running {
            self.state.status_text = "A processar vagas…".into();
        }
    }

    /// Valores de pacing lidos dos campos da UI.
    fn pacing(&self) -> queue::Pacing {
        queue::Pacing {
            delay_min_s: self.state.delay_min_s.trim().parse().unwrap_or(0),
            delay_max_s: self.state.delay_max_s.trim().parse().unwrap_or(0),
            interval_min: self.state.interval_min.trim().parse().unwrap_or(0),
            daily_limit: self.state.max_per_day.trim().parse().unwrap_or(0),
        }
    }

    /// Superfície única: barra superior + 3 painéis + modal de idioma.
    fn render_workspace(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("topbar")
            .frame(theme::top_bar_frame())
            .show(ctx, |ui| self.render_top_bar(ui, ctx));

        egui::SidePanel::left("sidebar")
            .frame(theme::side_frame())
            .min_width(t::SIDEBAR_W)
            .max_width(t::SIDEBAR_W)
            .resizable(false)
            .show(ctx, |ui| self.render_sidebar(ui));

        egui::SidePanel::right("inspector")
            .frame(theme::side_frame())
            .min_width(t::INSPECTOR_W)
            .max_width(t::INSPECTOR_W)
            .resizable(false)
            .show(ctx, |ui| self.render_inspector(ui));

        egui::CentralPanel::default().show(ctx, |ui| self.render_center(ui));

        if self.state.show_language_country {
            self.render_language_modal(ctx);
        }
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.set_height(t::TOPBAR_H - 12.0);
            theme::brand_mark(ui, 20.0);
            ui.add_space(8.0);
            ui.label(
                RichText::new("LinkedIn Auto Apply")
                    .size(t::FONT_DENSE)
                    .strong()
                    .color(t::TEXT),
            );
            ui.label(
                RichText::new(env!("CARGO_PKG_VERSION"))
                    .size(t::FONT_MICRO)
                    .color(t::MUTED),
            );
            ui.add_space(14.0);
            if self.state.running {
                let (label, color, spinner) = status_of(&self.state);
                theme::status_badge(ui, label, color, spinner);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(&self.state.status_text)
                        .size(t::FONT_MICRO)
                        .color(t::MUTED),
                );
                if self.state.paused {
                    theme::chip(ui, l("pausado", "paused"), Some(t::WARNING));
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if self.state.running {
                    if theme::danger_button(ui, l("Parar", "Stop"), !self.state.stop_requested)
                        .clicked()
                    {
                        self.state.stop_flag.store(true, Ordering::Relaxed);
                        self.state.stop_requested = true;
                        self.state.status_text = "A parar…".into();
                        self.state.logs.push("Parando…".into());
                    }
                    if theme::secondary_button(
                        ui,
                        if self.state.paused {
                            l("Retomar", "Resume")
                        } else {
                            l("Pausar", "Pause")
                        },
                        true,
                    )
                    .clicked()
                    {
                        self.toggle_pause();
                    }
                } else if theme::primary_button(
                    ui,
                    l("Iniciar automação", "Start automation"),
                    true,
                )
                .clicked()
                {
                    self.start_automation(ctx);
                }
                if theme::ghost_button(ui, l("Idioma e país", "Language & country"), true).clicked()
                {
                    self.state.show_language_country = true;
                }
                if theme::secondary_button(ui, l("Guardar", "Save"), true).clicked() {
                    self.save_all();
                }
                theme::kbd(ui, "Ctrl+↵");
            });
        });
    }

    // ── Workspace: barra lateral ─────────────────────────────────────────────

    /// Seletor compacto do modo de execução (Listar / Dry run / Envio real).
    fn render_mode_selector_compact(&mut self, ui: &mut egui::Ui) {
        let current = RunMode::from_state(&self.state);
        let mut chosen = current;
        for mode in [RunMode::ListOnly, RunMode::DryRun, RunMode::Live] {
            if !self.state.running && mode_row(ui, mode, mode == current) {
                chosen = mode;
            }
        }
        if chosen != current {
            chosen.apply(&mut self.state);
            self.persist_run_mode();
        }
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                theme::group_label(ui, l("Navegação", "Navigation"));
                for section in NavSection::ALL {
                    let (badge, badge_color) = match section {
                        NavSection::Fila => (Some(self.state.queue_items.len()), t::PRIMARY_HOVER),
                        NavSection::Pendentes if !self.state.pending.is_empty() => {
                            (Some(self.state.pending.len()), t::WARNING)
                        }
                        _ => (None, t::PRIMARY_HOVER),
                    };
                    if theme::nav_item(
                        ui,
                        section.label(),
                        self.state.nav == section,
                        badge,
                        badge_color,
                    )
                    .clicked()
                    {
                        self.state.nav = section;
                    }
                }

                theme::group_label(ui, l("Filtros da fila", "Queue filters"));
                let filter_counts = queue::counts(&self.state.queue_items);
                for (filter, count) in filter_counts {
                    if theme::filter_item(
                        ui,
                        filter.label(),
                        count,
                        filter.color(),
                        self.state.queue_filter == filter,
                    )
                    .clicked()
                    {
                        self.state.queue_filter = filter;
                    }
                }

                theme::group_label(ui, l("Ritmo e limites", "Pacing & limits"));
                let limit = self.state.max_per_day.trim().parse().unwrap_or(25);
                theme::rate_counter(ui, self.state.sent_count, limit);
                ui.add_space(8.0);
                self.render_mode_selector_compact(ui);

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(l("Limite/dia", "Daily limit"))
                            .size(t::FONT_MICRO)
                            .color(t::MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let _ = theme::num_input(ui, &mut self.state.max_per_day, "25", 52.0);
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(l("Intervalo (min)", "Interval (min)"))
                            .size(t::FONT_MICRO)
                            .color(t::MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let _ = theme::num_input(ui, &mut self.state.interval_min, "15", 52.0);
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(l("Pausa (s) mín–máx", "Delay (s) min–max"))
                            .size(t::FONT_MICRO)
                            .color(t::MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let _ = theme::num_input(ui, &mut self.state.delay_max_s, "120", 44.0);
                        let _ = theme::num_input(ui, &mut self.state.delay_min_s, "45", 44.0);
                    });
                });

                let errors = self.pacing().errors();
                if !errors.is_empty() {
                    ui.add_space(6.0);
                    theme::notice(ui, errors[0].clone(), t::WARNING);
                }

                ui.add_space(12.0);
                theme::divider(ui);
                ui.add_space(8.0);
                theme::caption(
                    ui,
                    l(
                        "⚠ A automação viola os Termos de Uso do LinkedIn. Usa 10–20 candidaturas por dia.",
                        "⚠ Automation violates LinkedIn's Terms of Use. Use 10–20 applications per day.",
                    ),
                );
            });
    }

    // ── Workspace: painel central ────────────────────────────────────────────

    fn render_center(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = self.state.startup_error.clone() {
            if banner(ui, &error, t::DANGER) {
                self.state.startup_error = None;
            }
            ui.add_space(8.0);
        }
        if let Some((message, is_error)) = self.state.message.clone() {
            if banner(ui, &message, if is_error { t::DANGER } else { t::SUCCESS }) {
                self.state.message = None;
            }
            ui.add_space(8.0);
        }

        match self.state.nav {
            NavSection::Fila => self.render_fila(ui),
            NavSection::Pendentes => self.render_pending_center(ui),
            _ => self.render_docs(ui),
        }

        let validation_open = self.state.validation_open;
        if validation_open {
            let report = self.config_validation();
            validation_panel(ui, &report, || self.state.validation_open = false);
        }
    }

    /// Documentos de configuração (Dados/Pesquisas/Respostas/Estatísticas/Histórico).
    fn render_docs(&mut self, ui: &mut egui::Ui) {
        let errors = FieldErrors::from_state(&self.state);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                theme::centered(ui, 760.0, |ui| {
                    ui.add_space(6.0);
                    match self.state.nav {
                        NavSection::Dados => self.tab_dados(ui, &errors),
                        NavSection::Pesquisas => self.tab_pesquisas(ui, &errors),
                        NavSection::Respostas => self.tab_respostas(ui),
                        NavSection::Estatisticas => self.tab_estatisticas(ui),
                        NavSection::Historico => self.tab_historico(ui),
                        _ => {}
                    }
                });
            });
    }

    /// Fila operacional: faixa de execução, pesquisa, cabeçalho e linhas densas.
    fn render_fila(&mut self, ui: &mut egui::Ui) {
        if self.state.running || self.state.progress.is_some() {
            self.render_run_strip(ui);
        }

        ui.horizontal(|ui| {
            theme::section_title(ui, l("Fila de candidaturas", "Application queue"));
            ui.add_space(8.0);
            theme::kbd(ui, "J");
            theme::kbd(ui, "K");
            theme::caption(ui, l("navegar", "navigate"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut query = self.state.queue_query.clone();
                let resp = theme::input_sized(
                    ui,
                    &mut query,
                    l(
                        "Procurar vaga, empresa ou local…",
                        "Search job, company or location…",
                    ),
                    None,
                    260.0,
                );
                if resp.changed() {
                    self.state.queue_query = query;
                }
            });
        });
        ui.add_space(6.0);

        theme::queue_header(ui);
        ui.add_space(2.0);

        // Reserva o espaço da consola em baixo; a lista recebe o resto e
        // ganha scroll vertical próprio.
        let log_h = (ui.available_height() * 0.32).clamp(130.0, 300.0);
        let rows_h = (ui.available_height() - log_h - 14.0).max(80.0);

        let visible: Vec<QueueItem> = queue::visible(
            &self.state.queue_items,
            self.state.queue_filter,
            &self.state.queue_query,
            QUEUE_ROWS,
        )
        .into_iter()
        .cloned()
        .collect();
        let selected_id = self.state.queue_selected.clone();

        if visible.is_empty() {
            ui.add_space(18.0);
            theme::card_ui(ui, |ui| {
                ui.vertical_centered(|ui| {
                    theme::caption(
                        ui,
                        l(
                            "Sem vagas nesta vista. Ajusta os filtros ou inicia a automação para encher a fila.",
                            "No jobs in this view. Adjust the filters or start the automation to fill the queue.",
                        ),
                    );
                });
            });
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(rows_h)
            .show(ui, |ui| {
                for item in &visible {
                    let selected = selected_id.as_deref() == Some(item.id().as_str());
                    let resp = theme::queue_row(
                        ui,
                        selected,
                        item.title(),
                        item.company(),
                        item.location(),
                        item.status.label(),
                        item.status.color(),
                        &item.duration_label(),
                    );
                    if resp.clicked() {
                        self.state.queue_selected = Some(item.id());
                    }
                    // Duplo-clique abre a vaga no LinkedIn (o URL está no inspetor).
                    if resp.double_clicked() && !item.url().is_empty() {
                        if let Err(error) = open_url(item.url()) {
                            self.state.message = Some((
                                format!(
                                    "{}{error}",
                                    l("Não foi possível abrir o URL: ", "Could not open the URL: ")
                                ),
                                true,
                            ));
                        }
                    }
                }
            });

        ui.add_space(10.0);
        self.render_log_pane(ui, log_h);
    }

    /// Faixa de progresso da execução em curso (ou do último dia).
    fn render_run_strip(&mut self, ui: &mut egui::Ui) {
        theme::card_ui(ui, |ui| {
            ui.horizontal(|ui| {
                let (label, color, spinner) = status_of(&self.state);
                theme::status_badge(ui, label, color, spinner);
                ui.add_space(8.0);
                ui.label(
                    RichText::new(&self.state.status_text)
                        .size(t::FONT_DENSE)
                        .color(t::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let time = if self.state.running {
                        self.state
                            .started_at
                            .map(|start| format_duration(start.elapsed()))
                    } else {
                        self.state.run_duration.map(format_duration)
                    };
                    if let Some(time) = time {
                        ui.label(RichText::new(time).size(t::FONT_MICRO).color(t::MUTED));
                    }
                });
            });

            if let Some(progress) = &self.state.progress {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} {} {}",
                            l("Vaga", "Job"),
                            progress.current,
                            l("de", "of")
                        ))
                        .size(t::FONT_DENSE)
                        .color(t::PRIMARY_HOVER),
                    );
                    ui.label(
                        RichText::new(&progress.label)
                            .size(t::FONT_MICRO)
                            .color(t::MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{} / {}", progress.current, progress.total))
                                .size(t::FONT_MICRO)
                                .color(t::MUTED),
                        );
                    });
                });
                ui.add_space(4.0);
                let fraction = if progress.total > 0 {
                    progress.current as f32 / progress.total as f32
                } else {
                    0.0
                };
                theme::progress_h(ui, fraction, 6.0);
            } else {
                let limit = self.state.max_per_day.trim().parse().unwrap_or(25);
                let rate = queue::RateLimit::new(self.state.sent_count, limit);
                ui.add_space(6.0);
                theme::progress_h(ui, rate.fraction(), 6.0);
            }

            if !self.state.dry_run && !self.state.list_only {
                ui.add_space(8.0);
                theme::notice(
                    ui,
                    l(
                        "Envio real ativo: as candidaturas estão a ser submetidas.",
                        "Live send active: applications are really being submitted.",
                    ),
                    t::DANGER,
                );
            }
        });
        ui.add_space(12.0);
    }

    /// Consola de atividade (log em tempo real) no fundo do painel central.
    fn render_log_pane(&mut self, ui: &mut egui::Ui, log_h: f32) {
        egui::Frame::none()
            .fill(t::CARD)
            .stroke(Stroke::new(1.0_f32, t::BORDER))
            .rounding(Rounding::same(t::RADIUS_CARD))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_min_height(log_h);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(l("Atividade", "Activity"))
                            .size(t::FONT_DENSE)
                            .strong()
                            .color(t::TEXT),
                    );
                    ui.add_space(8.0);
                    theme::chip(ui, &format!("{}", self.state.logs.len()), None);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button_small(ui, l("Limpar", "Clear"), true).clicked() {
                            self.state.logs.clear();
                        }
                        let mut follow = self.state.autoscroll;
                        theme::switch(ui, &mut follow, l("Acompanhar", "Follow"));
                        self.state.autoscroll = follow;
                    });
                });
                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .stick_to_bottom(self.state.autoscroll)
                    .auto_shrink([false, false])
                    .max_height(log_h - 46.0)
                    .show(ui, |ui| {
                        if self.state.logs.is_empty() {
                            ui.add_space(14.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(l(
                                        "Os eventos da automação aparecem aqui.",
                                        "Automation events appear here.",
                                    ))
                                    .size(t::FONT_CAPTION)
                                    .color(t::MUTED),
                                );
                            });
                        } else {
                            for line in &self.state.logs {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(line)
                                            .monospace()
                                            .size(11.0)
                                            .color(log_color(line)),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                    });
            });
    }

    /// Pendentes: lista compacta de perguntas no centro.
    fn render_pending_center(&mut self, ui: &mut egui::Ui) {
        if self.state.pending_selected.is_none() {
            self.state.pending_selected = self.state.pending.items.first().map(|q| q.key());
        }

        ui.horizontal(|ui| {
            theme::section_title(ui, l("Perguntas pendentes", "Pending questions"));
            ui.add_space(8.0);
            theme::kbd(ui, "J");
            theme::kbd(ui, "K");
            theme::caption(ui, l("navegar", "navigate"));
        });
        ui.add_space(6.0);

        let questions: Vec<PendingQuestion> = self.state.pending.items.clone();
        if questions.is_empty() {
            ui.add_space(18.0);
            theme::card_ui(ui, |ui| {
                ui.vertical_centered(|ui| {
                    theme::caption(
                        ui,
                        l(
                            "Sem perguntas pendentes. Quando uma vaga precisar de resposta humana, ela aparece aqui.",
                            "No pending questions. When a job needs a human answer, it shows up here.",
                        ),
                    );
                });
            });
        }

        let selected = self.state.pending_selected.clone();
        for question in &questions {
            let is_selected = selected.as_deref() == Some(question.key().as_str());
            let resp = theme::queue_row(
                ui,
                is_selected,
                &question.question,
                &question.title,
                &question.company,
                pending_kind_label(&question.kind),
                t::WARNING,
                &question.day_label(),
            );
            if resp.clicked() {
                self.state.pending_selected = Some(question.key());
            }
        }
    }

    // ── Workspace: inspetor (painel direito) ─────────────────────────────────

    fn render_inspector(&mut self, ui: &mut egui::Ui) {
        match self.state.nav {
            NavSection::Pendentes => self.render_inspector_pending(ui),
            NavSection::Fila => self.render_inspector_queue(ui),
            _ => {
                ui.add_space(4.0);
                theme::group_label(ui, l("Inspetor", "Inspector"));
                theme::card_ui(ui, |ui| {
                    theme::caption(
                        ui,
                        l(
                            "Abre a fila para veres os detalhes de uma vaga.",
                            "Open the queue to see the details of a job.",
                        ),
                    );
                });
            }
        }
    }

    /// Inspetor da vaga selecionada na fila.
    fn render_inspector_queue(&mut self, ui: &mut egui::Ui) {
        let selected_id = self.state.queue_selected.clone();
        let item = selected_id.as_deref().and_then(|id| {
            self.state
                .queue_items
                .iter()
                .find(|item| item.id() == id)
                .cloned()
        });

        ui.add_space(4.0);
        theme::group_label(ui, l("Inspetor", "Inspector"));

        let Some(item) = item else {
            theme::card_ui(ui, |ui| {
                ui.vertical_centered(|ui| {
                    theme::caption(
                        ui,
                        l(
                            "Seleciona uma vaga na fila para veres os detalhes.",
                            "Select a job in the queue to see its details.",
                        ),
                    );
                });
            });
            return;
        };

        theme::card_ui(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(templates::truncate(item.title(), 60))
                        .size(t::FONT_SECTION)
                        .strong()
                        .color(t::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::status_badge(ui, item.status.label(), item.status.color(), false);
                });
            });
            if !item.company().is_empty() {
                theme::caption(ui, format!("· {}", item.company()));
            }

            ui.add_space(6.0);
            theme::divider(ui);
            ui.add_space(6.0);

            meta_row(ui, l("Estado", "Status"), item.status.label());
            if !item.location().is_empty() {
                meta_row(ui, l("Local", "Location"), item.location());
            }
            if !item.record.country.is_empty() {
                meta_row(ui, l("País", "Country"), &item.record.country);
            }
            meta_row(ui, l("Data", "Date"), item.day());
            meta_row(ui, l("Duração", "Duration"), &item.duration_label());
            if !item.note().is_empty() {
                meta_row(ui, l("Nota", "Note"), item.note());
            }

            ui.add_space(6.0);
            if !item.url().is_empty() {
                ui.horizontal(|ui| {
                    if theme::secondary_button(
                        ui,
                        l("Abrir vaga no LinkedIn", "Open job on LinkedIn"),
                        true,
                    )
                    .clicked()
                    {
                        match open_url(item.url()) {
                            Ok(()) => {
                                self.state.message = Some((
                                    l("A abrir no navegador…", "Opening in the browser…").into(),
                                    false,
                                ));
                            }
                            Err(error) => {
                                self.state.message = Some((
                                    format!(
                                        "{}{error}",
                                        l(
                                            "Não foi possível abrir o URL: ",
                                            "Could not open the URL: "
                                        )
                                    ),
                                    true,
                                ));
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(templates::truncate(item.url(), 26))
                                .size(t::FONT_MICRO)
                                .color(t::MUTED),
                        );
                    });
                });
            }

            ui.add_space(10.0);
            theme::divider(ui);
            ui.add_space(10.0);
            theme::group_label(ui, l("Ações", "Actions"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                if theme::primary_button(
                    ui,
                    l("Candidatada", "Applied"),
                    item.status != QueueStatus::Sent,
                )
                .clicked()
                {
                    self.set_queue_status(&item, "SENT");
                }
                if theme::secondary_button(
                    ui,
                    l("Pendente", "Pending"),
                    item.status != QueueStatus::NeedsAnswers,
                )
                .clicked()
                {
                    self.set_queue_status(&item, "NEEDS_ANSWERS");
                }
                if theme::secondary_button(
                    ui,
                    l("Falhou", "Failed"),
                    item.status != QueueStatus::Failed,
                )
                .clicked()
                {
                    self.set_queue_status(&item, "FAILED");
                }
                if theme::danger_button(ui, l("Eliminar", "Delete"), true).clicked() {
                    self.delete_queue_item(&item);
                }
            });
            theme::caption(
                ui,
                l(
                    "As ações reescrevem o registo no CSV (applied.csv).",
                    "Actions rewrite the record in the CSV (applied.csv).",
                ),
            );
        });
    }

    /// Inspetor das perguntas pendentes: editor com contador e variáveis.
    fn render_inspector_pending(&mut self, ui: &mut egui::Ui) {
        let questions: Vec<PendingQuestion> = self.state.pending.items.clone();
        let selected_key = self.state.pending_selected.clone();
        let index = selected_key.as_deref().and_then(|key| {
            questions
                .iter()
                .position(|question| question.key() == key)
                .or_else(|| if questions.is_empty() { None } else { Some(0) })
        });

        ui.add_space(4.0);
        theme::group_label(ui, l("Editor de resposta", "Answer editor"));

        let Some(index) = index else {
            theme::card_ui(ui, |ui| {
                ui.vertical_centered(|ui| {
                    theme::caption(
                        ui,
                        l(
                            "Sem perguntas pendentes para editar.",
                            "No pending questions to edit.",
                        ),
                    );
                });
            });
            return;
        };
        let question = questions[index].clone();
        if self.state.pending_selected.as_deref() != Some(question.key().as_str()) {
            self.state.pending_selected = Some(question.key());
        }

        theme::card_ui(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(
                RichText::new(&question.question)
                    .size(t::FONT_SECTION)
                    .strong()
                    .color(t::TEXT),
            );
            if !question.title.is_empty() {
                theme::caption(ui, format!("· {} · {}", question.title, question.company));
            }
            ui.horizontal(|ui| {
                theme::chip(ui, pending_kind_label(&question.kind), Some(t::WARNING));
                theme::chip(ui, &question.day_label(), None);
            });

            ui.add_space(8.0);
            theme::divider(ui);
            ui.add_space(8.0);

            // Editor + contador de caracteres (limite do campo no LinkedIn).
            if self.state.pending_answers.len() <= index {
                self.state.pending_answers.resize(index + 1, String::new());
            }
            let answer_len = templates::char_count(&self.state.pending_answers[index]);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(l("Resposta", "Answer"))
                        .size(t::FONT_CAPTION)
                        .color(t::MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let over = answer_len > templates::CHAR_LIMIT;
                    ui.label(
                        RichText::new(format!("{} / {}", answer_len, templates::CHAR_LIMIT))
                            .monospace()
                            .size(t::FONT_CAPTION)
                            .color(if over {
                                t::DANGER
                            } else if answer_len > templates::CHAR_LIMIT * 9 / 10 {
                                t::WARNING
                            } else {
                                t::MUTED
                            }),
                    );
                });
            });
            ui.add_space(4.0);

            {
                let answer = &mut self.state.pending_answers[index];
                let _ = theme::text_area(
                    ui,
                    answer,
                    6,
                    l("Escreve a resposta…", "Write the answer…"),
                    None,
                );
            }

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for (token, _pt, _en) in templates::TEMPLATE_VARS {
                    let label = format!("{{{{{token}}}}}");
                    let value = self.template_value(token);
                    let hint = if value.is_empty() {
                        token.to_string()
                    } else {
                        format!("{token} → {value}")
                    };
                    if theme::pill(ui, &label).on_hover_text(hint).clicked() {
                        if self.state.pending_answers.len() <= index {
                            self.state.pending_answers.resize(index + 1, String::new());
                        }
                        if let Some(answer) = self.state.pending_answers.get_mut(index) {
                            if !answer.is_empty() && !answer.ends_with(' ') {
                                answer.push(' ');
                            }
                            answer.push_str(&label);
                        }
                    }
                }
            });
            theme::caption(
                ui,
                if question.kind == "choice" {
                    l(
                        "Escreve o texto exacto de uma das opções (ex.: Sim, Não, Proficiente). \
                         Fica guardado nas Escolhas e é aplicado automaticamente da próxima vez.",
                        "Write the exact text of one of the options (e.g. Yes, No, Proficient). \
                         It is saved under Choices and applied automatically next time.",
                    )
                } else {
                    l(
                        "As variáveis são preenchidas com os teus dados ao correr a automação.",
                        "Variables are filled with your data when the automation runs.",
                    )
                },
            );

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let empty = self
                    .state
                    .pending_answers
                    .get(index)
                    .map(|a| a.trim().is_empty())
                    .unwrap_or(true);
                let over = templates::is_over_limit(
                    self.state
                        .pending_answers
                        .get(index)
                        .map(String::as_str)
                        .unwrap_or(""),
                );
                if theme::primary_button(ui, l("Guardar resposta", "Save answer"), !empty && !over)
                    .clicked()
                {
                    self.save_pending_answer(index);
                }
                if theme::danger_button(ui, l("Ignorar", "Skip"), true).clicked() {
                    self.ignore_pending(index);
                }
            });
            let over = templates::is_over_limit(
                self.state
                    .pending_answers
                    .get(index)
                    .map(String::as_str)
                    .unwrap_or(""),
            );
            if over {
                ui.add_space(4.0);
                theme::notice(
                    ui,
                    l(
                        "Passaste do limite de 300 caracteres.",
                        "You are over the 300 character limit.",
                    ),
                    t::DANGER,
                );
            }
        });
    }

    /// Valor atual de uma variável de template, a partir do perfil.
    fn template_value(&self, token: &str) -> String {
        match token {
            "first_name" => self.profile.value_for(&["first name", "primeiro nome"]),
            "last_name" => {
                self.profile
                    .value_for(&["last name", "sobrenome", "ultimo nome", "último nome"])
            }
            "phone" => self
                .profile
                .value_for(&["phone", "telefone", "celular", "mobile", "whatsapp"]),
            "email" => self.profile.value_for(&["email", "e-mail"]),
            "link" => self
                .profile
                .value_for(&["linkedin", "portfolio", "github", "site"]),
            _ => None,
        }
        .unwrap_or_default()
    }

    // ── Teclado ──────────────────────────────────────────────────────────────

    /// Navegação J/K (ou setas) na fila/pendentes e atalhos globais.
    fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        if matches!(self.state.nav, NavSection::Fila | NavSection::Pendentes) {
            let down =
                ctx.input(|i| i.key_pressed(egui::Key::J) || i.key_pressed(egui::Key::ArrowDown));
            let up =
                ctx.input(|i| i.key_pressed(egui::Key::K) || i.key_pressed(egui::Key::ArrowUp));
            if down {
                self.move_selection(1);
            }
            if up {
                self.move_selection(-1);
            }
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) {
            self.start_automation(ctx);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) {
            self.save_all();
        }
    }

    /// Move a seleção na vista ativa (`delta`: 1 = seguinte, -1 = anterior).
    fn move_selection(&mut self, delta: i32) {
        match self.state.nav {
            NavSection::Fila => {
                let ids: Vec<String> = queue::visible(
                    &self.state.queue_items,
                    self.state.queue_filter,
                    &self.state.queue_query,
                    QUEUE_ROWS,
                )
                .into_iter()
                .map(|item| item.id())
                .collect();
                self.state.queue_selected =
                    pick_neighbor(&ids, self.state.queue_selected.clone(), delta);
            }
            NavSection::Pendentes => {
                let keys: Vec<String> = self.state.pending.items.iter().map(|q| q.key()).collect();
                self.state.pending_selected =
                    pick_neighbor(&keys, self.state.pending_selected.clone(), delta);
            }
            _ => {}
        }
    }

    // ── Modal: idioma e país ─────────────────────────────────────────────────

    fn render_language_modal(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut close_clicked = false;

        egui::Window::new(l("Idioma e país", "Language and country"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(400.0);
                theme::caption(
                    ui,
                    l(
                        "Estes filtros ajustam as pesquisas, o idioma do navegador e o preenchimento.",
                        "These filters adjust the searches, the browser language and the form filling.",
                    ),
                );
                ui.add_space(14.0);

                ui.label(
                    RichText::new(l("Idioma", "Language"))
                        .size(t::FONT_CAPTION)
                        .color(t::MUTED),
                );
                ui.add_space(4.0);
                let mut language = self.state.language.clone();
                egui::ComboBox::from_id_salt("language_combo")
                    .selected_text(if language.is_empty() {
                        l("Selecionar…", "Select…")
                    } else {
                        &language
                    })
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for lang in countries::LANGUAGES {
                            ui.selectable_value(&mut language, (*lang).to_string(), *lang);
                        }
                    });
                self.state.language = language;

                ui.add_space(14.0);
                ui.label(RichText::new(l("País", "Country")).size(t::FONT_CAPTION).color(t::MUTED));
                ui.add_space(4.0);
                let mut country = self.state.country.clone();
                egui::ComboBox::from_id_salt("country_combo")
                    .selected_text(if country.is_empty() {
                        l("Selecionar…", "Select…")
                    } else {
                        &country
                    })
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for info in countries::all() {
                            ui.selectable_value(&mut country, info.name.to_string(), info.name);
                        }
                    });
                if country != self.state.country {
                    self.state.country = country;
                    if !self.state.phone.trim().is_empty() {
                        self.state.phone =
                            countries::apply_dial_code(&self.state.phone, &self.state.country);
                    }
                }

                let dial = countries::dial_code(&self.state.country);
                let postal = countries::postal_hint(&self.state.country);
                if !dial.is_empty() {
                    ui.add_space(8.0);
                    theme::caption(ui, format!("{} {}  {} {}", l("Prefixo telefonico", "Phone prefix"), dial, l("e codigo postal", "& postal code"), postal));
                }

                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, l("Concluir", "Done"), true).clicked() {
                        close_clicked = true;
                    }
                    if theme::ghost_button(ui, l("Cancelar", "Cancel"), true).clicked() {
                        close_clicked = true;
                    }
                });
            });

        if !open || close_clicked {
            self.state.show_language_country = false;
        }
    }

    fn tab_dados(&mut self, ui: &mut egui::Ui, errors: &FieldErrors) {
        ui.add_space(4.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, l("Dados pessoais", "Personal data"));
            theme::caption(
                ui,
                l(
                    "Respostas usadas nos campos de contacto dos formulários.",
                    "Answers used in the contact fields of the forms.",
                ),
            );
            ui.add_space(12.0);

            let first_error = if self.state.show_errors {
                errors.first.as_deref()
            } else {
                None
            };
            let last_error = if self.state.show_errors {
                errors.last.as_deref()
            } else {
                None
            };
            let email_error = if self.state.show_errors || !self.state.email.trim().is_empty() {
                errors.email.as_deref()
            } else {
                None
            };
            let phone_error = if self.state.show_errors || !self.state.phone.trim().is_empty() {
                errors.phone.as_deref()
            } else {
                None
            };
            let phone_hint = phone_placeholder(&self.state.country);

            ui.columns(2, |cols| {
                theme::field(
                    &mut cols[0],
                    l("Primeiro nome", "First name"),
                    &mut self.state.first_name,
                    "Pedro",
                    first_error,
                    true,
                );
                theme::field(
                    &mut cols[0],
                    l("Sobrenome", "Last name"),
                    &mut self.state.last_name,
                    "Sousa",
                    last_error,
                    true,
                );
                theme::field(
                    &mut cols[0],
                    l("Telefone", "Phone"),
                    &mut self.state.phone,
                    &phone_hint,
                    phone_error,
                    true,
                );
                cols[0].label(
                    RichText::new(if self.state.country.is_empty() {
                        l(
                            "Inclui o indicativo do país (ex.: +351).",
                            "Include the country code (e.g. +351).",
                        )
                    } else {
                        l(
                            "Inclui o indicativo do país selecionado.",
                            "Include the selected country's code.",
                        )
                    })
                    .size(10.5)
                    .color(t::MUTED),
                );

                theme::field(
                    &mut cols[1],
                    "Email",
                    &mut self.state.email,
                    "nome@email.com",
                    email_error,
                    true,
                );
                theme::field(
                    &mut cols[1],
                    l(
                        "LinkedIn / GitHub / Portfólio",
                        "LinkedIn / GitHub / Portfolio",
                    ),
                    &mut self.state.link,
                    "https://…",
                    None,
                    false,
                );
            });
        });

        ui.add_space(12.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, l("Perfil profissional", "Professional profile"));
            theme::caption(
                ui,
                l(
                    "Ajuda a responder às perguntas mais comuns.",
                    "Helps answer the most common questions.",
                ),
            );
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                theme::field(
                    &mut cols[0],
                    l("Anos de experiência", "Years of experience"),
                    &mut self.state.experience,
                    "5",
                    None,
                    false,
                );
                theme::field(
                    &mut cols[0],
                    l("Pretensão salarial", "Salary expectation"),
                    &mut self.state.salary,
                    l("30.000 € / ano", "€30,000 / year"),
                    None,
                    false,
                );
                theme::field(
                    &mut cols[1],
                    l(
                        "Disponibilidade / aviso prévio",
                        "Availability / notice period",
                    ),
                    &mut self.state.notice,
                    l("Imediata", "Immediate"),
                    None,
                    false,
                );
            });
        });

        ui.add_space(12.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, l("Currículo", "Resume"));
            theme::caption(
                ui,
                l(
                    "O PDF é anexado de verdade nos formulários que exigem upload.",
                    "The PDF is really attached in forms that require an upload.",
                ),
            );
            ui.add_space(10.0);
            let error = if !self.state.resume_path.trim().is_empty() || self.state.show_errors {
                errors.resume.as_deref()
            } else {
                None
            };
            resume_picker(ui, &mut self.state.resume_path, error);
        });

        ui.add_space(12.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, l("Execução", "Run"));
            theme::caption(
                ui,
                l(
                    "Proteções para reduzir o risco de restrição da conta.",
                    "Protections to reduce the risk of account restriction.",
                ),
            );
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                theme::field(
                    &mut cols[0],
                    l(
                        "Intervalo entre candidaturas (min)",
                        "Interval between applications (min)",
                    ),
                    &mut self.state.interval_min,
                    "15",
                    errors.interval.as_deref(),
                    true,
                );
                cols[0].label(
                    RichText::new(l(
                        "Recomendado: 15 minutos ou mais.",
                        "Recommended: 15 minutes or more.",
                    ))
                    .size(10.5)
                    .color(t::MUTED),
                );
                theme::field(
                    &mut cols[1],
                    l(
                        "Limite de candidaturas por dia",
                        "Applications per day limit",
                    ),
                    &mut self.state.max_per_day,
                    "10",
                    errors.limit.as_deref(),
                    true,
                );
                cols[1].label(
                    RichText::new(l(
                        "Recomendado: 10–20 por dia (máximo 50).",
                        "Recommended: 10–20 per day (maximum 50).",
                    ))
                    .size(10.5)
                    .color(t::MUTED),
                );
            });

            ui.add_space(10.0);
            let mut dry_run = self.state.dry_run;
            theme::switch(
                ui,
                &mut dry_run,
                l("Modo de teste (dry run)", "Test mode (dry run)"),
            );
            self.state.dry_run = dry_run;
            ui.label(
                RichText::new(l(
                    "Preenche os formulários mas não clica em Submeter.",
                    "Fills the forms but does not click Submit.",
                ))
                .size(10.5)
                .color(t::MUTED),
            );
            ui.add_space(10.0);
            let mut list_only = self.state.list_only;
            theme::switch(
                ui,
                &mut list_only,
                l(
                    "Apenas listar vagas (sem candidatura)",
                    "List jobs only (no application)",
                ),
            );
            self.state.list_only = list_only;
            ui.label(
                RichText::new(l(
                    "Regista as vagas no CSV sem abrir formulários. Não consome o limite diário.",
                    "Logs jobs to the CSV without opening forms. Does not use the daily limit.",
                ))
                .size(10.5)
                .color(t::MUTED),
            );
            if !self.state.dry_run && !self.state.list_only {
                ui.add_space(10.0);
                theme::notice(
                    ui,
                    l(
                        "Envio real ativo. As candidaturas serão submetidas.",
                        "Live send active. Applications will be submitted.",
                    ),
                    t::DANGER,
                );
            } else if self
                .state
                .max_per_day
                .trim()
                .parse::<u32>()
                .map(|n| n > 20)
                .unwrap_or(false)
            {
                ui.add_space(10.0);
                theme::notice(
                    ui,
                    l(
                        "Mais de 20 candidaturas por dia aumenta muito o risco de restrição.",
                        "More than 20 applications per day greatly increases the restriction risk.",
                    ),
                    t::WARNING,
                );
            }
        });
    }

    fn tab_pesquisas(&mut self, ui: &mut egui::Ui, errors: &FieldErrors) {
        ui.add_space(4.0);
        let mut save_profile = false;
        let mut delete_profile = false;
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, l("Perfis de pesquisa", "Search profiles"));
            theme::caption(
                ui,
                l(
                    "Guarda palavras-chave e localização como presets (ex.: \"Porto backend\").",
                    "Save keywords and location as presets (e.g. \"Porto backend\").",
                ),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let mut selected = self.state.selected_profile.clone();
                egui::ComboBox::from_id_salt("search_profile_combo")
                    .selected_text(if selected.is_empty() {
                        l("Escolher perfil…", "Choose profile…")
                    } else {
                        selected.as_str()
                    })
                    .show_ui(ui, |ui| {
                        for profile in &self.state.search_profiles {
                            ui.selectable_value(
                                &mut selected,
                                profile.name.clone(),
                                profile.name.as_str(),
                            );
                        }
                    });
                if selected != self.state.selected_profile {
                    self.state.selected_profile = selected.clone();
                    if let Some(profile) = self
                        .state
                        .search_profiles
                        .iter()
                        .find(|p| p.name == selected)
                    {
                        self.state.keywords_text = profile.keywords.join("\n");
                        self.state.searches_text = profile.searches.join("\n");
                        self.state.auto_searches = profile.auto_searches;
                        self.state.remote_only = profile.remote_only;
                        self.state.city = profile.city.clone();
                        self.state.postal_code = profile.postal_code.clone();
                    }
                }
                if theme::ghost_button_small(
                    ui,
                    l("Eliminar", "Delete"),
                    !self.state.selected_profile.is_empty(),
                )
                .clicked()
                {
                    delete_profile = true;
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                theme::input(
                    ui,
                    &mut self.state.profile_name,
                    l(
                        "Nome do perfil (ex.: Porto backend)",
                        "Profile name (e.g. Porto backend)",
                    ),
                    None,
                );
                if theme::secondary_button(
                    ui,
                    l("Guardar perfil", "Save profile"),
                    !self.state.profile_name.trim().is_empty(),
                )
                .clicked()
                {
                    save_profile = true;
                }
            });
        });
        if delete_profile {
            self.state
                .search_profiles
                .retain(|p| p.name != self.state.selected_profile);
            self.state.selected_profile.clear();
            self.state.message = Some((l("Perfil eliminado.", "Profile deleted.").into(), false));
        }
        if save_profile {
            let name = self.state.profile_name.trim().to_string();
            let profile = SearchProfile {
                name: name.clone(),
                keywords: split_lines(&self.state.keywords_text),
                searches: split_lines(&self.state.searches_text),
                auto_searches: self.state.auto_searches,
                remote_only: self.state.remote_only,
                city: self.state.city.trim().to_string(),
                postal_code: self.state.postal_code.trim().to_string(),
            };
            match self
                .state
                .search_profiles
                .iter_mut()
                .find(|p| p.name == name)
            {
                Some(existing) => *existing = profile,
                None => self.state.search_profiles.push(profile),
            }
            self.state.selected_profile = name;
            self.state.profile_name.clear();
            self.state.message = Some((l("Perfil guardado.", "Profile saved.").into(), false));
        }

        ui.add_space(12.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, l("Fonte das pesquisas", "Search source"));
            theme::caption(
                ui,
                l(
                    "As pesquisas são sempre filtradas pelo país selecionado.",
                    "Searches are always filtered by the selected country.",
                ),
            );
            ui.add_space(10.0);

            let mut auto = self.state.auto_searches;
            theme::switch(
                ui,
                &mut auto,
                l(
                    "Gerar pesquisas automaticamente",
                    "Generate searches automatically",
                ),
            );
            self.state.auto_searches = auto;
            ui.label(
                RichText::new(if self.state.auto_searches {
                    l(
                        "Uma URL por combinação de palavra-chave × localização.",
                        "One URL per keyword × location combination.",
                    )
                } else {
                    l(
                        "Usa apenas as URLs manuais que pertençam ao país.",
                        "Uses only the manual URLs that belong to the country.",
                    )
                })
                .size(10.5)
                .color(t::MUTED),
            );

            ui.add_space(10.0);
            let mut remote = self.state.remote_only;
            theme::switch(
                ui,
                &mut remote,
                l("Apenas vagas remotas", "Remote jobs only"),
            );
            self.state.remote_only = remote;

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let country = if self.state.country.is_empty() {
                    l("Sem país", "No country").to_string()
                } else {
                    self.state.country.clone()
                };
                ui.label(
                    RichText::new(format!("{}: {}", l("Pais", "Country"), country))
                        .size(t::FONT_BODY)
                        .color(if self.state.country.is_empty() {
                            t::WARNING
                        } else {
                            t::TEXT
                        }),
                );
                if theme::ghost_button_small(ui, l("Alterar", "Change"), true).clicked() {
                    self.state.show_language_country = true;
                }
            });
            if self.state.country.is_empty() {
                theme::caption(
                    ui,
                    l(
                        "Escolhe um país para gerar as pesquisas automáticas.",
                        "Choose a country to generate the automatic searches.",
                    ),
                );
            }
        });

        ui.add_space(12.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(
                ui,
                l("Localização e palavras-chave", "Location and keywords"),
            );
            ui.add_space(10.0);

            if self.state.auto_searches {
                let postal_hint = countries::postal_hint(&self.state.country);
                let postal_error = if self.state.postal_code.trim().is_empty() {
                    None
                } else {
                    errors.postal.as_deref()
                };
                ui.columns(2, |cols| {
                    theme::field(
                        &mut cols[0],
                        l("Cidade", "City"),
                        &mut self.state.city,
                        "Porto",
                        None,
                        false,
                    );
                    theme::field(
                        &mut cols[1],
                        l("Código postal", "Postal code"),
                        &mut self.state.postal_code,
                        postal_hint,
                        postal_error,
                        false,
                    );
                });
                ui.label(
                    RichText::new(l(
                        "O código postal tem prioridade sobre a cidade. Sem ambos, usa o país.",
                        "The postal code takes priority over the city. Without both, the country is used.",
                    ))
                    .size(10.5)
                    .color(t::MUTED),
                );
                ui.add_space(12.0);

                ui.label(
                    RichText::new(l(
                        "Palavras-chave (uma por linha)",
                        "Keywords (one per line)",
                    ))
                    .size(t::FONT_CAPTION)
                    .color(t::MUTED),
                );
                ui.add_space(4.0);
                theme::text_area(
                    ui,
                    &mut self.state.keywords_text,
                    5,
                    "backend developer\n.NET\nrust",
                    None,
                );
                ui.label(
                    RichText::new(l(
                        "Sem palavras-chave nem localização, as URLs manuais do país são reaproveitadas.",
                        "Without keywords or location, the country's manual URLs are reused.",
                    ))
                    .size(10.5)
                    .color(t::MUTED),
                );
            } else {
                ui.label(
                    RichText::new(l(
                        "URLs do LinkedIn (uma por linha)",
                        "LinkedIn URLs (one per line)",
                    ))
                    .size(t::FONT_CAPTION)
                    .color(t::MUTED),
                );
                ui.add_space(4.0);
                theme::text_area(
                    ui,
                    &mut self.state.searches_text,
                    7,
                    "https://www.linkedin.com/jobs/search/?keywords=…&location=…&f_AL=true",
                    None,
                );
                ui.label(
                    RichText::new(l(
                        "URLs de outros países são descartadas. Sem URLs válidas, a execução não arranca.",
                        "URLs from other countries are discarded. Without valid URLs, the run does not start.",
                    ))
                    .size(10.5)
                    .color(t::MUTED),
                );
            }

            ui.add_space(12.0);
            ui.columns(2, |cols| {
                theme::field(
                    &mut cols[0],
                    l("Páginas por pesquisa", "Pages per search"),
                    &mut self.state.max_pages,
                    "3",
                    errors.max_pages.as_deref(),
                    true,
                );
                cols[0].label(
                    RichText::new(l(
                        "Máximo 50. Mais páginas = mais tempo por pesquisa.",
                        "Maximum 50. More pages = more time per search.",
                    ))
                    .size(10.5)
                    .color(t::MUTED),
                );
            });
        });

        ui.add_space(12.0);
        self.search_preview(ui);
    }

    fn search_preview(&mut self, ui: &mut egui::Ui) {
        let cfg = self.build_config();
        let plan = search::plan(&cfg);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, l("Pré-visualização das pesquisas", "Search preview"));
            ui.add_space(6.0);
            match &plan {
                Ok(selections) => {
                    theme::notice(
                        ui,
                        format!(
                            "{} {}",
                            selections.len(),
                            l(
                                "pesquisa(s) pronta(s) para executar.",
                                "search(es) ready to run."
                            )
                        ),
                        t::SUCCESS,
                    );
                    if !selections.is_empty() {
                        ui.add_space(8.0);
                        egui::CollapsingHeader::new(
                            RichText::new(l("Ver URLs geradas", "View generated URLs"))
                                .size(t::FONT_BODY)
                                .color(t::MUTED),
                        )
                        .default_open(false)
                        .show(ui, |ui| {
                            for (index, selection) in selections.iter().enumerate() {
                                ui.label(
                                    RichText::new(format!(
                                        "{}. {} — {}",
                                        index + 1,
                                        if selection.keywords.is_empty() {
                                            l("(sem palavras-chave)", "(no keywords)")
                                        } else {
                                            &selection.keywords
                                        },
                                        selection.location
                                    ))
                                    .size(11.0)
                                    .color(t::TEXT),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&selection.url)
                                            .monospace()
                                            .size(10.0)
                                            .color(t::MUTED),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                                ui.add_space(6.0);
                            }
                        });
                    }
                }
                Err(error) => {
                    theme::notice(
                        ui,
                        error.as_str(),
                        if self.state.show_errors {
                            t::DANGER
                        } else {
                            t::WARNING
                        },
                    );
                }
            }
        });
    }

    fn tab_respostas(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, "Respostas de texto");
            theme::caption(
                ui,
                "O valor é usado quando o rótulo da pergunta contém uma das palavras indicadas.",
            );
            ui.add_space(12.0);

            let mut remove: Option<usize> = None;
            let count = self.profile.answers.len();
            for (index, answer) in self.profile.answers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(answer.matches.join(" · "))
                                .size(10.5)
                                .color(t::MUTED),
                        );
                        ui.add_space(3.0);
                        let button_width = 88.0;
                        let width = (ui.available_width() - button_width - 8.0).max(120.0);
                        theme::input_sized(ui, &mut answer.value, "Resposta", None, width);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button_small(ui, "Remover", true).clicked() {
                            remove = Some(index);
                        }
                    });
                });
                if index + 1 < count {
                    theme::divider(ui);
                    ui.add_space(8.0);
                }
            }
            if self.profile.answers.is_empty() {
                theme::caption(ui, "Sem respostas de texto guardadas.");
            }
            if let Some(index) = remove {
                self.profile.answers.remove(index);
                self.state.message =
                    Some(("Resposta removida. Guarda para persistir.".into(), false));
            }
        });

        ui.add_space(12.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, "Escolhas (sim/não)");
            theme::caption(
                ui,
                "A resposta tem de coincidir com o texto de uma opção apresentada pelo LinkedIn.",
            );
            ui.add_space(12.0);

            let mut remove: Option<usize> = None;
            let count = self.profile.choices.len();
            for (index, choice) in self.profile.choices.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(choice.matches.join(" · "))
                                .size(10.5)
                                .color(t::MUTED),
                        );
                        ui.add_space(3.0);
                        let button_width = 88.0;
                        let width = (ui.available_width() - button_width - 8.0).max(120.0);
                        theme::input_sized(ui, &mut choice.answer, "Sim / Não", None, width);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button_small(ui, "Remover", true).clicked() {
                            remove = Some(index);
                        }
                    });
                });
                if index + 1 < count {
                    theme::divider(ui);
                    ui.add_space(8.0);
                }
            }
            if self.profile.choices.is_empty() {
                theme::caption(ui, "Sem escolhas guardadas.");
            }
            if let Some(index) = remove {
                self.profile.choices.remove(index);
                self.state.message =
                    Some(("Escolha removida. Guarda para persistir.".into(), false));
            }
        });

        ui.add_space(12.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, "Palavras de exclusão");
            theme::caption(
                ui,
                "Vagas cujo título ou empresa contenha uma destas palavras são ignoradas.",
            );
            ui.add_space(10.0);
            theme::text_area(
                ui,
                &mut self.state.skip_keywords_text,
                5,
                "estágio\ninternship\nvoluntariado",
                None,
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Uma palavra ou expressão por linha.")
                    .size(10.5)
                    .color(t::MUTED),
            );
        });
    }

    // ── Secções: Estatísticas e Histórico ────────────────────────────────────

    /// Estatísticas agregadas de todas as execuções no CSV.
    fn tab_estatisticas(&mut self, ui: &mut egui::Ui) {
        let Some(log) = self.log.clone() else {
            theme::card_ui(ui, |ui| {
                theme::caption(
                    ui,
                    "O CSV de registo não está disponível. Corrija log_file em config.json.",
                );
            });
            return;
        };
        let guard = log.blocking_lock();
        let stats = guard.stats();
        let counts = guard.status_counts();
        drop(guard);

        theme::section_title(ui, l("Estatísticas", "Statistics"));
        theme::caption(
            ui,
            l(
                "Agregado de todas as execuções registadas no CSV.",
                "Aggregated across all runs recorded in the CSV.",
            ),
        );
        ui.add_space(12.0);

        ui.columns(3, |cols| {
            theme::stat_card(
                &mut cols[0],
                l("Vagas registadas", "Recorded jobs"),
                &stats.total.to_string(),
                t::TEXT,
                l("decisões no CSV", "decisions in the CSV"),
            );
            theme::stat_card(
                &mut cols[1],
                l("Enviadas", "Sent"),
                &stats.sent.to_string(),
                t::SUCCESS,
                l("candidaturas reais", "real applications"),
            );
            theme::stat_card(
                &mut cols[2],
                l("Taxa de sucesso", "Success rate"),
                &format!("{:.0}%", stats.success_rate() * 100.0),
                t::PRIMARY_HOVER,
                l("enviadas ÷ tentativas", "sent ÷ attempts"),
            );
        });
        ui.add_space(10.0);
        ui.columns(3, |cols| {
            theme::stat_card(
                &mut cols[0],
                l("Dry runs", "Dry runs"),
                &stats.dry_run.to_string(),
                t::PRIMARY_HOVER,
                l("preenchidas, não enviadas", "filled, not sent"),
            );
            theme::stat_card(
                &mut cols[1],
                l("Listadas", "Listed"),
                &stats.listed.to_string(),
                t::MUTED,
                l("modo apenas listar", "list-only mode"),
            );
            theme::stat_card(
                &mut cols[2],
                l("Falhadas", "Failed"),
                &stats.failed.to_string(),
                t::DANGER,
                l("erros durante o envio", "errors while sending"),
            );
        });
        ui.add_space(10.0);
        ui.columns(2, |cols| {
            theme::stat_card(
                &mut cols[0],
                l("Precisam resposta", "Need answers"),
                &stats.needs_answers.to_string(),
                t::WARNING,
                l("perguntas sem resposta", "questions without answer"),
            );
            theme::stat_card(
                &mut cols[1],
                l("Ignoradas", "Skipped"),
                &stats.skipped_total().to_string(),
                t::MUTED,
                l(
                    "por palavra, país ou sem Easy Apply",
                    "by keyword, country or no Easy Apply",
                ),
            );
        });

        ui.add_space(16.0);
        theme::card_ui(ui, |ui| {
            theme::section_title(ui, l("Contagem por estado", "Count by status"));
            theme::caption(
                ui,
                l(
                    "Estados crus do CSV (`SENT`, `SKIPPED_KEYWORD`, …).",
                    "Raw CSV statuses (`SENT`, `SKIPPED_KEYWORD`, …).",
                ),
            );
            ui.add_space(10.0);
            for (status, count) in &counts {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(status)
                            .monospace()
                            .size(t::FONT_DENSE)
                            .color(status_color(status)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(count.to_string())
                                .size(t::FONT_DENSE)
                                .color(t::TEXT),
                        );
                    });
                });
                ui.add_space(2.0);
            }
        });
    }

    /// Histórico agrupado por dia, com exportação CSV/JSON.
    fn tab_historico(&mut self, ui: &mut egui::Ui) {
        let Some(log) = self.log.clone() else {
            theme::card_ui(ui, |ui| {
                theme::caption(ui, "O CSV de registo não está disponível.");
            });
            return;
        };
        let (records, log_path) = {
            let guard = log.blocking_lock();
            (guard.read_records(), guard.path().to_string())
        };
        let days = logging::group_by_day(records);

        theme::section_title(ui, l("Histórico", "History"));
        theme::caption(
            ui,
            l(
                "Registos do CSV agrupados por dia, mais recente primeiro.",
                "CSV records grouped by day, most recent first.",
            ),
        );
        ui.add_space(12.0);

        let mut export: Option<(String, bool)> = None;
        for (day, records) in &days {
            theme::card_ui(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(day)
                            .size(t::FONT_DENSE)
                            .strong()
                            .color(t::TEXT),
                    );
                    ui.add_space(8.0);
                    theme::chip(ui, &format!("{}", records.len()), None);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button_small(ui, "JSON", true).clicked() {
                            export = Some((day.clone(), true));
                        }
                        if theme::ghost_button_small(ui, "CSV", true).clicked() {
                            export = Some((day.clone(), false));
                        }
                    });
                });
                ui.add_space(8.0);

                for record in records {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(templates::truncate(&record.title, 46))
                                .size(t::FONT_DENSE)
                                .color(t::TEXT),
                        );
                        ui.label(
                            RichText::new(format!(
                                "· {}",
                                templates::truncate(&record.company, 26)
                            ))
                            .size(t::FONT_MICRO)
                            .color(t::MUTED),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if !record.url.is_empty() {
                                ui.hyperlink_to(l("abrir", "open"), &record.url)
                                    .on_hover_text(&record.url);
                            }
                            theme::chip(
                                ui,
                                status_label(&record.status),
                                Some(status_color(&record.status)),
                            );
                        });
                    });
                    if !record.note.is_empty() {
                        theme::caption(ui, templates::truncate(&record.note, 90));
                    }
                    ui.add_space(4.0);
                }
            });
            ui.add_space(10.0);
        }

        if let Some((day, json)) = export {
            let day_records: Vec<_> = days
                .iter()
                .find(|(d, _)| *d == day)
                .map(|(_, records)| records.clone())
                .unwrap_or_default();
            match logging::export_day(&day_records, &day, json, &log_path) {
                Ok(path) => {
                    self.state.message =
                        Some((format!("Relatório escrito: {}", path.display()), false));
                }
                Err(error) => {
                    self.state.message = Some((
                        format!("Não foi possível exportar o relatório: {error}"),
                        true,
                    ));
                }
            }
        }
    }

    fn save_pending_answer(&mut self, index: usize) {
        let question = match self.state.pending.items.get(index) {
            Some(question) => question.clone(),
            None => return,
        };
        let answer = self
            .state
            .pending_answers
            .get(index)
            .cloned()
            .unwrap_or_default()
            .trim()
            .to_string();
        if answer.is_empty() {
            return;
        }

        if question.kind == "file" {
            if let Err(error) = validation::validate_resume(&answer) {
                self.state.message = Some((error, true));
                return;
            }
            let mut cfg = self.build_config();
            cfg.resume_path = answer.clone();
            if let Err(error) = persist::save_json(CONFIG_PATH, &cfg) {
                self.state.message = Some((
                    format!("Não foi possível guardar config.json: {error}"),
                    true,
                ));
                return;
            }
            self.cfg = cfg;
            self.state.resume_path = answer;
        } else {
            let mut profile = self.profile.clone();
            // Perguntas de escolha (radio/checkbox) precisam de uma regra em
            // `choices`: o valor tem de coincidir com o texto de uma opção do
            // LinkedIn. Gravar como resposta de texto deixava a pergunta sem
            // utilização nas execuções seguintes.
            if question.kind == "choice" {
                profile.set_choice_with_matches(
                    pending::question_matches(&question.question),
                    &answer,
                );
            } else {
                profile.set_answer_with_matches(
                    pending::question_matches(&question.question),
                    &answer,
                );
            }
            if let Err(error) = persist::save_json(PROFILE_PATH, &profile) {
                self.state.message = Some((
                    format!("Não foi possível guardar profile.json: {error}"),
                    true,
                ));
                return;
            }
            self.profile = profile;
        }

        let mut store = self.state.pending.clone();
        store.remove_index(index);
        if let Err(error) = store.save() {
            self.state.message = Some((
                format!("Resposta guardada, mas não foi possível atualizar pending_questions.json: {error}"),
                true,
            ));
            return;
        }
        self.state.pending = store;
        if index < self.state.pending_answers.len() {
            self.state.pending_answers.remove(index);
        }
        self.state.message = Some((
            "Resposta guardada para as próximas execuções.".into(),
            false,
        ));
    }

    fn ignore_pending(&mut self, index: usize) {
        let mut store = self.state.pending.clone();
        if store.remove_index(index).is_none() {
            return;
        }
        if let Err(error) = store.save() {
            self.state.message = Some((
                format!("Não foi possível atualizar pending_questions.json: {error}"),
                true,
            ));
            return;
        }
        self.state.pending = store;
        if index < self.state.pending_answers.len() {
            self.state.pending_answers.remove(index);
        }
        self.state.message = Some(("Pergunta ignorada.".into(), false));
    }
}

// ── eframe::App ──────────────────────────────────────────────────────────────

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::i18n::set_english(self.state.language == "English");
        self.read_events(ctx);

        if self.state.running {
            self.refresh_queue_throttled();
        }
        self.handle_keys(ctx);
        self.render_workspace(ctx);

        if self.state.running {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let pid = self.pid_slot.lock().ok().and_then(|slot| *slot);
        if let Some(pid) = pid {
            kill_process(pid);
        }
    }
}

// ── Automação (thread separada) ──────────────────────────────────────────────

#[derive(Debug)]
enum RunOutcome {
    Completed,
    Stopped,
    LoginNotDetected,
    Error(String),
}

async fn run_automation(
    cfg: Config,
    profile: Profile,
    log: Arc<AsyncMutex<Logger>>,
    pending_path: String,
    tx: mpsc::UnboundedSender<UiEvent>,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    pid_slot: Arc<Mutex<Option<u32>>>,
) {
    let _ = tx.send(UiEvent::Log(format!(
        "A abrir o navegador (locale {})…",
        countries::locale_for(&cfg.language, &cfg.country)
    )));

    let _ = tx.send(UiEvent::Status("A abrir o navegador…".into()));
    let locale = countries::locale_for(&cfg.language, &cfg.country);
    let session = match crate::browser::start_browser(&cfg, locale).await {
        Ok(session) => session,
        Err(error) => {
            let _ = tx.send(UiEvent::Status("Erro ao abrir o navegador".into()));
            let _ = tx.send(UiEvent::Log(format!("Erro ao abrir o navegador: {error}")));
            let _ = tx.send(UiEvent::Finished);
            return;
        }
    };

    if let Some(pid) = session.pid() {
        if let Ok(mut slot) = pid_slot.lock() {
            *slot = Some(pid);
        }
    }

    let outcome = execute_run(
        &session.browser,
        session.page.clone(),
        &cfg,
        &profile,
        &log,
        &pending_path,
        &tx,
        &stop,
        &pause,
    )
    .await;

    match &outcome {
        RunOutcome::Completed => {
            let _ = tx.send(UiEvent::Status("Concluído".into()));
        }
        RunOutcome::Stopped => {
            let _ = tx.send(UiEvent::Status("Parado pelo utilizador".into()));
        }
        RunOutcome::LoginNotDetected => {
            let _ = tx.send(UiEvent::Status("Login não detetado".into()));
            let _ = tx.send(UiEvent::Log("Login não detetado no LinkedIn.".into()));
        }
        RunOutcome::Error(error) => {
            let _ = tx.send(UiEvent::Status("Erro durante a automação".into()));
            let _ = tx.send(UiEvent::Log(format!("Erro: {error}")));
        }
    }

    session.shutdown().await;
    if let Ok(mut slot) = pid_slot.lock() {
        *slot = None;
    }
    let _ = tx.send(UiEvent::Finished);
}

/// Verifica o login; se a aba morreu durante um redirecionamento, abre outra.
async fn check_login(
    browser: &chromiumoxide::Browser,
    page: &mut chromiumoxide::Page,
    feed: &str,
    tx: &mpsc::UnboundedSender<UiEvent>,
) -> anyhow::Result<bool> {
    match crate::linkedin::logged_out(page).await {
        Ok(v) => Ok(v),
        Err(_) => {
            let _ = tx.send(UiEvent::Log(
                "aba reiniciada após redirecionamento de login…".into(),
            ));
            *page = browser
                .new_page(feed)
                .await
                .map_err(|e| anyhow::anyhow!("reabrindo aba: {e}"))?;
            tokio::time::sleep(Duration::from_secs(2)).await;
            crate::linkedin::logged_out(page).await
        }
    }
}

async fn execute_run(
    browser: &chromiumoxide::Browser,
    page: chromiumoxide::Page,
    cfg: &Config,
    profile: &Profile,
    log: &Arc<AsyncMutex<Logger>>,
    pending_path: &str,
    tx: &mpsc::UnboundedSender<UiEvent>,
    stop: &Arc<AtomicBool>,
    pause: &Arc<AtomicBool>,
) -> RunOutcome {
    use crate::linkedin;

    // A aba do `start_browser` já está em about:blank; reutilizamo-la. Se morrer
    // durante um redirecionamento, `check_login` abre outra.
    let mut page = page;

    let _ = tx.send(UiEvent::Status("A verificar a sessão do LinkedIn…".into()));
    // Redirecionamentos de login (ex.: Google) cancelam a navegação no CDP.
    // Isso não é erro fatal: continuamos e verificamos o estado real da página.
    if let Err(error) = page.goto(FEED_URL).await {
        let _ = tx.send(UiEvent::Log(format!(
            "navegação inicial interrompida ({error}); a verificar sessão…"
        )));
    }
    tokio::time::sleep(Duration::from_secs(3)).await;

    match check_login(browser, &mut page, FEED_URL, tx).await {
        Ok(true) => {
            let _ = tx.send(UiEvent::Status("À espera de login no navegador…".into()));
            let _ = tx.send(UiEvent::Log(
                "Faça login no navegador. A automação continua automaticamente.".into(),
            ));
            let mut logged_in = false;
            for _ in 0..LOGIN_WAIT_STEPS {
                if stop.load(Ordering::Relaxed) {
                    return RunOutcome::Stopped;
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
                if !crate::browser::is_alive(browser).await {
                    return RunOutcome::Error(
                        "a ligação ao navegador foi perdida (a janela foi fechada?)".into(),
                    );
                }
                // Se a navegação anterior foi cancelada, a aba ficou em about:blank.
                if let Ok(href) = crate::browser::eval(&page, "location.href").await {
                    if href.as_str() == Some("about:blank") {
                        let _ = page.goto(FEED_URL).await;
                        continue;
                    }
                }
                if !check_login(browser, &mut page, FEED_URL, tx)
                    .await
                    .unwrap_or(true)
                {
                    logged_in = true;
                    break;
                }
            }
            if !logged_in {
                return if stop.load(Ordering::Relaxed) {
                    RunOutcome::Stopped
                } else {
                    RunOutcome::LoginNotDetected
                };
            }
            let _ = tx.send(UiEvent::Log("Login detetado!".into()));
        }
        Ok(false) => {}
        Err(error) => {
            return RunOutcome::Error(format!("não foi possível verificar o login: {error}"));
        }
    }

    let searches = match search::plan(cfg) {
        Ok(searches) => searches,
        Err(error) => return RunOutcome::Error(format!("pesquisas inválidas: {error}")),
    };
    if searches.is_empty() {
        return RunOutcome::Error("nenhuma pesquisa para executar".into());
    }

    let _ = tx.send(UiEvent::Status("A processar vagas…".into()));
    let _ = tx.send(UiEvent::Log(format!(
        "▶ {} pesquisa(s) · limite {} · {}",
        searches.len(),
        cfg.max_applications_per_day,
        if cfg.list_only {
            "apenas listar"
        } else if cfg.dry_run {
            "dry run"
        } else {
            "ENVIO REAL"
        }
    )));

    let (sent_today, processed) = {
        let guard = log.lock().await;
        (guard.count_today(), guard.processed_ids(cfg.dry_run))
    };
    let mut state = linkedin::RunState {
        processed,
        sent_today,
        ..Default::default()
    };
    let mut pending = PendingStore::load(pending_path);

    let result = {
        let mut logger = log.lock().await;
        linkedin::run_with(
            &page,
            cfg,
            profile,
            &searches,
            &mut state,
            &mut logger,
            &mut pending,
            Some(tx.clone()),
            stop.clone(),
            pause.clone(),
        )
        .await
    };

    let _ = tx.send(UiEvent::SentCount(state.sent_today));

    match result {
        Ok(()) => {
            if stop.load(Ordering::Relaxed) {
                RunOutcome::Stopped
            } else {
                RunOutcome::Completed
            }
        }
        Err(error) => RunOutcome::Error(error.to_string()),
    }
}

// ── Componentes locais ───────────────────────────────────────────────────────

/// Linha selecionável do seletor de modo no Lobby.
fn mode_row(ui: &mut egui::Ui, mode: RunMode, selected: bool) -> bool {
    let accent = mode.color();
    let fill = if selected {
        theme::tint(accent, 22)
    } else {
        t::CARD
    };
    let stroke = if selected {
        Stroke::new(1.5_f32, accent)
    } else {
        Stroke::new(1.0_f32, t::BORDER)
    };

    let frame = egui::Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(t::RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                ui.painter().circle_stroke(
                    rect.center(),
                    6.0,
                    Stroke::new(1.5_f32, if selected { accent } else { t::MUTED }),
                );
                if selected {
                    ui.painter().circle_filled(rect.center(), 3.0, accent);
                }
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(mode.title())
                            .size(t::FONT_BODY)
                            .strong()
                            .color(if selected { accent } else { t::TEXT }),
                    );
                    theme::caption(ui, mode.description());
                });
            });
        });

    let response = ui.interact(
        frame.response.rect,
        egui::Id::new(("lobby-run-mode", mode.label())),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// Linha "etiqueta: valor" do inspetor.
fn meta_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(t::FONT_MICRO).color(t::MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(templates::truncate(value, 42))
                    .size(t::FONT_DENSE)
                    .color(t::TEXT),
            );
        });
    });
}

/// R?tulo curto do tipo de pergunta pendente.
fn pending_kind_label(kind: &str) -> &'static str {
    match kind {
        "choice" => l("escolha", "choice"),
        "file" => l("ficheiro", "file"),
        _ => l("texto", "text"),
    }
}

/// Elemento vizinho numa lista de ids (1 = seguinte, -1 = anterior).
fn pick_neighbor(ids: &[String], current: Option<String>, delta: i32) -> Option<String> {
    if ids.is_empty() {
        return None;
    }
    let position = current
        .as_deref()
        .and_then(|sel| ids.iter().position(|id| id == sel));
    let next = match position {
        Some(pos) => (pos as i32 + delta).clamp(0, ids.len() as i32 - 1) as usize,
        None => {
            if delta >= 0 {
                0
            } else {
                ids.len() - 1
            }
        }
    };
    Some(ids[next].clone())
}
fn banner(ui: &mut egui::Ui, text: &str, color: Color32) -> bool {
    let mut dismissed = false;
    egui::Frame::none()
        .fill(theme::tint(color, 22))
        .stroke(Stroke::new(1.0_f32, theme::tint(color, 90)))
        .rounding(Rounding::same(t::RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(text).size(t::FONT_CAPTION).color(color)).wrap(),
                );
                if theme::ghost_button_small(ui, "Fechar", true).clicked() {
                    dismissed = true;
                }
            });
        });
    dismissed
}

fn validation_panel(ui: &mut egui::Ui, report: &ValidationReport, mut close: impl FnMut()) {
    theme::card_ui(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section_title(ui, "Validação");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::ghost_button_small(ui, "Fechar", true).clicked() {
                    close();
                }
            });
        });
        ui.add_space(8.0);
        if report.is_ok() && report.warnings.is_empty() {
            theme::notice(ui, "Sem erros nem avisos.", t::SUCCESS);
            return;
        }
        for error in &report.errors {
            theme::notice(ui, error.as_str(), t::DANGER);
            ui.add_space(4.0);
        }
        for warning in &report.warnings {
            theme::notice(ui, warning.as_str(), t::WARNING);
            ui.add_space(4.0);
        }
        if !report.warnings.is_empty() {
            theme::caption(ui, "Os avisos não bloqueiam o arranque.");
        }
    });
}

fn resume_picker(ui: &mut egui::Ui, path: &mut String, error: Option<&str>) {
    ui.label(
        RichText::new("PDF do currículo")
            .size(t::FONT_CAPTION)
            .color(t::MUTED),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let button_width = 120.0;
        let width = (ui.available_width() - button_width - 8.0).max(140.0);
        theme::readonly_sized(
            ui,
            if path.trim().is_empty() {
                ""
            } else {
                path.as_str()
            },
            "Nenhum PDF selecionado",
            error,
            width,
        );
        if theme::secondary_button(ui, "Anexar PDF", true).clicked() {
            let current = if path.trim().is_empty() {
                None
            } else {
                Some(Path::new(path.as_str()))
            };
            if let Some(selected) = file_picker::pick_pdf(current) {
                *path = selected.display().to_string();
            }
        }
    });
    if let Some(error) = error {
        ui.label(RichText::new(error).size(t::FONT_CAPTION).color(t::DANGER));
    }
    if path.trim().is_empty() {
        ui.label(
            RichText::new("Sem PDF, formulários com upload obrigatório ficam como NEEDS_ANSWERS.")
                .size(10.5)
                .color(t::WARNING),
        );
    }
}

/// Constrói a config a partir do formulário. Pura e testável: não toca em disco.
/// A localização das pesquisas vem apenas do estado (config), nunca do perfil.
fn config_from_state(state: &UiState, base: &Config) -> Config {
    let mut cfg = base.clone();
    cfg.keywords = split_lines(&state.keywords_text);
    cfg.searches = split_lines(&state.searches_text);
    cfg.auto_searches = state.auto_searches;
    cfg.remote_only = state.remote_only;
    cfg.max_pages_per_search = state.max_pages.trim().parse::<u32>().unwrap_or(0);
    cfg.max_applications_per_day = state.max_per_day.trim().parse::<u32>().unwrap_or(0);
    cfg.application_interval_ms = state
        .interval_min
        .trim()
        .parse::<u64>()
        .unwrap_or(0)
        .saturating_mul(60_000);
    cfg.min_delay_ms = state
        .delay_min_s
        .trim()
        .parse::<u64>()
        .unwrap_or(0)
        .saturating_mul(1000);
    cfg.max_delay_ms = state
        .delay_max_s
        .trim()
        .parse::<u64>()
        .unwrap_or(0)
        .saturating_mul(1000);
    cfg.dry_run = state.dry_run;
    cfg.list_only = state.list_only;
    cfg.resume_path = state.resume_path.trim().to_string();
    cfg.language = state.language.trim().to_string();
    cfg.country = state.country.trim().to_string();
    cfg.city = state.city.trim().to_string();
    cfg.postal_code = state.postal_code.trim().to_string();
    cfg.search_profiles = state.search_profiles.clone();
    cfg
}

/// Aplica os campos de Dados ao perfil, preservando respostas não representadas
/// no formulário (incluindo "city"/"postal code", que são conceitos de pesquisa).
fn profile_from_state(state: &UiState, base: &Profile) -> Profile {
    let mut profile = base.clone();
    let set = |profile: &mut Profile, matches: &[&str], value: &str| {
        let matches: Vec<String> = matches.iter().map(|m| (*m).to_string()).collect();
        profile.set_answer_with_matches(matches, value);
    };

    set(
        &mut profile,
        &["first name", "primeiro nome"],
        &state.first_name,
    );
    set(
        &mut profile,
        &["last name", "sobrenome", "ultimo nome", "último nome"],
        &state.last_name,
    );
    set(
        &mut profile,
        &["phone", "telefone", "celular", "mobile", "whatsapp"],
        &state.phone,
    );
    set(&mut profile, &["email", "e-mail"], &state.email);
    set(
        &mut profile,
        &[
            "years of experience",
            "anos de experiencia",
            "anos de experiência",
            "tempo de experiencia",
            "tempo de experiência",
        ],
        &state.experience,
    );
    set(
        &mut profile,
        &[
            "salary",
            "salario",
            "salário",
            "pretensao",
            "pretensão",
            "remuneracao",
            "remuneração",
        ],
        &state.salary,
    );
    set(
        &mut profile,
        &[
            "notice",
            "aviso previo",
            "aviso prévio",
            "disponibilidade",
            "start date",
            "quando pode comecar",
            "quando pode começar",
        ],
        &state.notice,
    );
    set(
        &mut profile,
        &["linkedin", "portfolio", "github", "site"],
        &state.link,
    );
    profile.skip_keywords = split_lines(&state.skip_keywords_text);
    profile
}

fn split_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn profile_text(profile: &Profile, keys: &[&str]) -> String {
    validation::profile_value(profile, keys).unwrap_or_default()
}

fn phone_placeholder(country: &str) -> String {
    let dial = countries::dial_code(country);
    if dial.is_empty() {
        "+351 912 345 678".into()
    } else {
        format!("{dial} 912 345 678")
    }
}

fn now_clock() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn status_of(state: &UiState) -> (&'static str, Color32, bool) {
    if state.running && state.stop_requested {
        ("A parar", t::WARNING, true)
    } else if state.running {
        ("Em execução", t::SUCCESS, true)
    } else if state.status_text.starts_with("Parado") {
        ("Parado", t::WARNING, false)
    } else if state.status_text.starts_with("Erro") || state.status_text.starts_with("Login não") {
        ("Erro", t::DANGER, false)
    } else if state.status_text.starts_with("Concluído") {
        ("Concluído", t::SUCCESS, false)
    } else {
        ("Pronto", t::MUTED, false)
    }
}

/// Nome legível dos estados registados no CSV.
fn status_label(status: &str) -> &str {
    match status {
        "SENT" => "Enviada",
        "DRY_RUN" => "Dry run",
        "LISTED" => "Listada",
        "NEEDS_ANSWERS" => "Sem respostas",
        "FAILED" => "Falhada",
        "SKIPPED_ALREADY_APPLIED" => "Já candidatado",
        "SKIPPED_KEYWORD" => "Palavra-chave de exclusão",
        "SKIPPED_COUNTRY" => "Fora do país selecionado",
        "NO_EASY_APPLY" => "Sem Easy Apply",
        other => other,
    }
}

fn status_color(status: &str) -> Color32 {
    match status {
        "SENT" => t::SUCCESS,
        "DRY_RUN" => t::PRIMARY_HOVER,
        "LISTED" => t::PRIMARY_HOVER,
        "FAILED" => t::DANGER,
        "NEEDS_ANSWERS" => t::WARNING,
        _ => t::MUTED,
    }
}

fn log_color(line: &str) -> Color32 {
    if line.contains('✅') {
        t::SUCCESS
    } else if line.contains('⚠') {
        t::WARNING
    } else if line.contains('❌') {
        t::DANGER
    } else if line.contains('🧪') || line.contains('▶') || line.contains('🔎') {
        t::PRIMARY_HOVER
    } else if line.contains('⏳') || line.contains('🛑') {
        t::MUTED
    } else {
        t::TEXT
    }
}

fn format_duration(duration: Duration) -> String {
    let total = duration.as_secs();
    if total >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{:02}:{:02}", total / 60, total % 60)
    }
}

/// Abre um URL no browser padrão do sistema.
fn open_url(url: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        // `start` precisa de um título vago antes do URL.
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Ok(())
    }
}

fn kill_process(pid: u32) {
    let pid = pid.to_string();
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", pid.as_str(), "/T", "/F"])
            .output();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", pid.as_str()])
            .output();
    }
}

// ── Validação de formulário (mensagens inline) ───────────────────────────────

#[derive(Default)]
struct FieldErrors {
    first: Option<String>,
    last: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    postal: Option<String>,
    resume: Option<String>,
    interval: Option<String>,
    limit: Option<String>,
    max_pages: Option<String>,
}

impl FieldErrors {
    fn from_state(state: &UiState) -> Self {
        let first = state
            .first_name
            .trim()
            .is_empty()
            .then(|| "Indica o primeiro nome.".to_string());
        let last = state
            .last_name
            .trim()
            .is_empty()
            .then(|| "Indica o sobrenome.".to_string());

        let email = if state.email.trim().is_empty() {
            Some("Indica o email.".to_string())
        } else {
            validation::validate_email(&state.email).err()
        };
        let phone = if state.phone.trim().is_empty() {
            Some("Indica o telefone.".to_string())
        } else {
            validation::validate_phone(&state.phone).err()
        };
        let postal = if state.postal_code.trim().is_empty() {
            None
        } else {
            validation::validate_postal_code(&state.postal_code, &state.country).err()
        };
        let resume = if state.resume_path.trim().is_empty() {
            None
        } else {
            validation::validate_resume(&state.resume_path).err()
        };
        let interval = match state.interval_min.trim().parse::<u64>() {
            Ok(value) if value >= 1 => None,
            _ => Some("Mínimo 1 minuto.".to_string()),
        };
        let limit = match state.max_per_day.trim().parse::<u32>() {
            Ok(value) if (1..=50).contains(&value) => None,
            Ok(_) => Some("Entre 1 e 50.".to_string()),
            Err(_) => Some("Indica um número entre 1 e 50.".to_string()),
        };
        let max_pages = match state.max_pages.trim().parse::<u32>() {
            Ok(value) if (1..=50).contains(&value) => None,
            Ok(_) => Some("Entre 1 e 50.".to_string()),
            Err(_) => Some("Indica um número entre 1 e 50.".to_string()),
        };

        Self {
            first,
            last,
            email,
            phone,
            postal,
            resume,
            interval,
            limit,
            max_pages,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::profile::{Answer, Profile};
    use crate::search;

    #[allow(clippy::field_reassign_with_default)]
    fn valid_state() -> UiState {
        let mut state = UiState::default();
        state.first_name = "Pedro".into();
        state.last_name = "Sousa".into();
        state.email = "pedro@example.com".into();
        state.phone = "+351 912 345 678".into();
        state.interval_min = "15".into();
        state.max_per_day = "10".into();
        state.max_pages = "3".into();
        state
    }

    #[test]
    fn run_modes_keep_dry_run_and_list_only_consistent() {
        let mut state = UiState::default();

        RunMode::ListOnly.apply(&mut state);
        assert!(state.list_only);
        assert!(state.dry_run);
        assert_eq!(RunMode::from_state(&state), RunMode::ListOnly);

        RunMode::DryRun.apply(&mut state);
        assert!(!state.list_only);
        assert!(state.dry_run);
        assert_eq!(RunMode::from_state(&state), RunMode::DryRun);

        RunMode::Live.apply(&mut state);
        assert!(!state.list_only);
        assert!(!state.dry_run);
        assert_eq!(RunMode::from_state(&state), RunMode::Live);
    }

    #[test]
    fn field_errors_accept_valid_form() {
        let errors = FieldErrors::from_state(&valid_state());
        assert!(errors.first.is_none());
        assert!(errors.last.is_none());
        assert!(errors.email.is_none());
        assert!(errors.phone.is_none());
        assert!(errors.interval.is_none());
        assert!(errors.limit.is_none());
        assert!(errors.max_pages.is_none());
    }

    #[test]
    fn field_errors_reject_bad_email_phone_and_limits() {
        let mut state = valid_state();
        state.email = "pedro.example.com".into();
        state.phone = "912345678".into();
        state.interval_min = "0".into();
        state.max_per_day = "51".into();
        state.max_pages = "0".into();
        let errors = FieldErrors::from_state(&state);
        assert!(errors.email.is_some());
        assert!(errors.phone.is_some());
        assert!(errors.interval.is_some());
        assert!(errors.limit.is_some());
        assert!(errors.max_pages.is_some());
    }

    #[test]
    fn lines_are_trimmed_and_empty_lines_removed() {
        assert_eq!(
            split_lines("  rust \n\n .NET  \n"),
            vec!["rust".to_string(), ".NET".to_string()]
        );
    }

    #[test]
    fn duration_formats_minutes_and_hours() {
        assert_eq!(format_duration(Duration::from_secs(65)), "01:05");
        assert_eq!(format_duration(Duration::from_secs(3665)), "01:01:05");
    }

    #[test]
    fn config_parses_interval_and_limits() {
        let mut state = valid_state();
        let cfg = config_from_state(&state, &Config::default());
        assert_eq!(cfg.application_interval_ms, 900_000);
        assert_eq!(cfg.max_applications_per_day, 10);
        assert_eq!(cfg.max_pages_per_search, 3);

        state.interval_min = "0".into();
        state.max_per_day = "abc".into();
        let cfg = config_from_state(&state, &Config::default());
        assert_eq!(cfg.application_interval_ms, 0);
        assert_eq!(cfg.max_applications_per_day, 0);
    }

    #[test]
    fn pacing_seconds_map_to_milliseconds() {
        let mut state = valid_state();
        state.delay_min_s = "45".into();
        state.delay_max_s = "120".into();
        let cfg = config_from_state(&state, &Config::default());
        assert_eq!(cfg.min_delay_ms, 45_000);
        assert_eq!(cfg.max_delay_ms, 120_000);

        state.delay_min_s = "abc".into();
        let cfg = config_from_state(&state, &Config::default());
        assert_eq!(cfg.min_delay_ms, 0);
    }

    #[test]
    fn pacing_validation_runs_inside_config_report() {
        let mut state = valid_state();
        state.delay_min_s = "120".into();
        state.delay_max_s = "45".into();
        state.interval_min = "0".into();
        state.max_per_day = "10".into();
        let pacing = queue::Pacing {
            delay_min_s: 120,
            delay_max_s: 45,
            interval_min: 0,
            daily_limit: 10,
        };
        assert_eq!(pacing.errors().len(), 2);
        let _ = state; // válido para os testes de campo
    }

    #[test]
    fn pick_neighbor_wraps_inside_the_list() {
        let ids = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(
            pick_neighbor(&ids, Some("a".to_string()), 1),
            Some("b".to_string())
        );
        assert_eq!(
            pick_neighbor(&ids, Some("a".to_string()), -1),
            Some("a".to_string())
        );
        assert_eq!(pick_neighbor(&ids, None, 1), Some("a".to_string()));
        assert_eq!(pick_neighbor(&ids, None, -1), Some("c".to_string()));
        assert!(pick_neighbor(&[], None, 1).is_none());
    }

    #[test]
    fn manual_searches_are_preserved_without_keywords_or_location() {
        let mut state = valid_state();
        state.country = "Portugal".into();
        state.auto_searches = true;
        state.keywords_text = String::new();
        state.city = String::new();
        state.postal_code = String::new();
        state.searches_text =
            "https://www.linkedin.com/jobs/search/?keywords=rust&location=Porto%2C%20Portugal&f_AL=true"
                .into();

        let cfg = config_from_state(&state, &Config::default());
        assert!(cfg.city.is_empty(), "a cidade não deve vir do perfil");
        let plan = search::plan(&cfg).expect("plano");
        assert_eq!(plan.len(), 1);
        assert!(plan[0].url.contains("Porto"));
    }

    #[test]
    fn profile_city_does_not_leak_into_search_location() {
        let mut profile = Profile::default();
        profile.set_answer("city", "São Paulo");

        let mut state = valid_state();
        state.country = "Portugal".into();
        state.auto_searches = true;
        state.keywords_text = String::new();
        state.city = String::new();
        state.postal_code = String::new();
        state.searches_text =
            "https://www.linkedin.com/jobs/search/?keywords=rust&location=Porto%2C%20Portugal&f_AL=true"
                .into();

        let cfg = config_from_state(&state, &Config::default());
        assert!(cfg.city.is_empty());
        let plan = search::plan(&cfg).expect("plano");
        assert_eq!(plan.len(), 1);
        assert!(
            !plan[0].location.contains("São Paulo"),
            "localização errada: {}",
            plan[0].location
        );

        // O perfil mantém a resposta "city" intacta.
        let built = profile_from_state(&state, &profile);
        assert_eq!(built.value_for(&["city"]).as_deref(), Some("São Paulo"));
    }

    #[test]
    fn profile_builder_preserves_unmanaged_answers_and_updates_known() {
        let mut profile = Profile::default();
        profile.answers.push(Answer {
            matches: vec!["favorite color".into()],
            value: "azul".into(),
        });
        profile.set_answer("first name", "Antigo");

        let mut state = valid_state();
        state.first_name = "Ana".into();
        state.skip_keywords_text = "estágio\ninternship".into();

        let built = profile_from_state(&state, &profile);
        assert_eq!(built.value_for(&["first name"]).as_deref(), Some("Ana"));
        assert_eq!(
            built.value_for(&["favorite color"]).as_deref(),
            Some("azul")
        );
        assert_eq!(built.skip_keywords, vec!["estágio", "internship"]);
    }
}
