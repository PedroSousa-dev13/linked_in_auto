//! Modelo da fila operacional: itens, filtros, limite diário e pacing.
//!
//! Módulo puro (sem egui além das cores do tema) para poder ser testado sem
//! abrir janela. Converte os registos do CSV (`LogRecord`) em itens de fila
//! com estado semântico, e concentra as regras de filtro, contagem do limite
//! diário e validação do pacing.

use crate::i18n::l;
use crate::logging::LogRecord;
use crate::theme::tokens as t;
use eframe::egui::Color32;

/// Estado semântico de um item da fila (mais curto que os estados do CSV).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueStatus {
    /// `SENT` — candidatura realmente enviada.
    Sent,
    /// `DRY_RUN` — preenchida mas não submetida.
    DryRun,
    /// `LISTED` — apenas registada.
    Listed,
    /// `NEEDS_ANSWERS` — precisa de resposta humana.
    NeedsAnswers,
    /// `SKIPPED_*` / `NO_EASY_APPLY` — excluída por um motivo.
    Skipped,
    /// `FAILED` — falhou.
    Failed,
}

impl QueueStatus {
    /// Mapeia o estado do CSV (`linkedin::Status::as_str`) para o estado da fila.
    pub fn from_csv(status: &str) -> Self {
        match status {
            "SENT" => Self::Sent,
            "DRY_RUN" => Self::DryRun,
            "LISTED" => Self::Listed,
            "NEEDS_ANSWERS" => Self::NeedsAnswers,
            "FAILED" => Self::Failed,
            _ => Self::Skipped,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sent => l("Enviada", "Sent"),
            Self::DryRun => l("Dry run", "Dry run"),
            Self::Listed => l("Listada", "Listed"),
            Self::NeedsAnswers => l("Revisão", "Needs review"),
            Self::Skipped => l("Ignorada", "Skipped"),
            Self::Failed => l("Falhou", "Failed"),
        }
    }

    /// Cor semântica do badge (o tema é mono, o acento é funcional).
    pub fn color(self) -> Color32 {
        match self {
            Self::Sent => t::SUCCESS,
            Self::DryRun => t::PRIMARY_HOVER,
            Self::Listed => t::MUTED,
            Self::NeedsAnswers => t::WARNING,
            Self::Skipped => t::MUTED,
            Self::Failed => t::DANGER,
        }
    }
}

/// Um item da fila: o registo do CSV mais o estado derivado.
#[derive(Debug, Clone)]
pub struct QueueItem {
    pub record: LogRecord,
    pub status: QueueStatus,
}

impl QueueItem {
    pub fn from_record(record: LogRecord) -> Self {
        let status = QueueStatus::from_csv(&record.status);
        Self { record, status }
    }

    pub fn title(&self) -> &str {
        &self.record.title
    }

    pub fn company(&self) -> &str {
        &self.record.company
    }

    pub fn location(&self) -> &str {
        &self.record.location
    }

    pub fn url(&self) -> &str {
        &self.record.url
    }

    pub fn note(&self) -> &str {
        &self.record.note
    }

    /// Duração formatada como `1m 05s` (ou `—` quando não houve medição).
    pub fn duration_label(&self) -> String {
        let secs = self.record.duration_ms / 1000;
        if secs == 0 {
            return "—".into();
        }
        if secs < 60 {
            format!("{secs}s")
        } else {
            format!("{}m {:02}s", secs / 60, secs % 60)
        }
    }

    /// Dia (prefixo do timestamp ISO) — usado no inspetor.
    pub fn day(&self) -> &str {
        self.record.timestamp.get(..10).unwrap_or("")
    }

    /// Id estável para seleção na UI (sobrevive a refrescos da fila).
    pub fn id(&self) -> String {
        format!("{}:{}", self.record.timestamp, self.record.job_id)
    }
}

/// Filtros da barra lateral. «Todas» mostra tudo; os restantes são exclusivos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueFilter {
    All,
    NeedsReview,
    Sent,
    Listed,
    Skipped,
    Failed,
}

impl QueueFilter {
    pub const ALL: [QueueFilter; 6] = [
        Self::All,
        Self::NeedsReview,
        Self::Sent,
        Self::Listed,
        Self::Skipped,
        Self::Failed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => l("Todas", "All"),
            Self::NeedsReview => l("Revisão", "Needs review"),
            Self::Sent => l("Enviadas", "Sent"),
            Self::Listed => l("Listadas", "Listed"),
            Self::Skipped => l("Ignoradas", "Skipped"),
            Self::Failed => l("Falhadas", "Failed"),
        }
    }

    /// Cor do ponto indicador (cinzento em «Todas»).
    pub fn color(self) -> Color32 {
        match self {
            Self::All => t::MUTED,
            Self::NeedsReview => t::WARNING,
            Self::Sent => t::SUCCESS,
            Self::Listed => t::MUTED,
            Self::Skipped => t::MUTED,
            Self::Failed => t::DANGER,
        }
    }

    pub fn matches(self, status: QueueStatus) -> bool {
        match self {
            Self::All => true,
            Self::NeedsReview => status == QueueStatus::NeedsAnswers,
            Self::Sent => status == QueueStatus::Sent,
            Self::Listed => status == QueueStatus::Listed,
            Self::Skipped => status == QueueStatus::Skipped,
            Self::Failed => status == QueueStatus::Failed,
        }
    }
}

/// Itens visíveis: mais recentes primeiro, filtrados por estado e por texto
/// (título/empresa/localização). `limit` capa o número de linhas desenhadas.
pub fn visible<'a>(
    items: &'a [QueueItem],
    filter: QueueFilter,
    query: &str,
    limit: usize,
) -> Vec<&'a QueueItem> {
    let query = query.trim().to_lowercase();
    items
        .iter()
        .rev()
        .filter(|item| filter.matches(item.status))
        .filter(|item| {
            query.is_empty()
                || item.title().to_lowercase().contains(&query)
                || item.company().to_lowercase().contains(&query)
                || item.location().to_lowercase().contains(&query)
        })
        .take(limit)
        .collect()
}

/// Contagens por filtro (para as badges da barra lateral).
pub fn counts(items: &[QueueItem]) -> Vec<(QueueFilter, usize)> {
    QueueFilter::ALL
        .into_iter()
        .map(|filter| {
            let count = items
                .iter()
                .filter(|item| filter.matches(item.status))
                .count();
            (filter, count)
        })
        .collect()
}

/// Limite diário: usados hoje face ao teto configurado.
#[derive(Debug, Clone, Copy)]
pub struct RateLimit {
    pub used: u32,
    pub limit: u32,
}

impl RateLimit {
    pub fn new(used: u32, limit: u32) -> Self {
        Self {
            used,
            limit: limit.max(1),
        }
    }

    pub fn remaining(&self) -> u32 {
        self.limit.saturating_sub(self.used)
    }

    pub fn fraction(&self) -> f32 {
        (self.used as f32 / self.limit as f32).clamp(0.0, 1.0)
    }

    pub fn is_full(&self) -> bool {
        self.used >= self.limit
    }

    /// Amarelo a partir de 80%, verde quando o teto foi atingido.
    pub fn color(&self) -> Color32 {
        if self.is_full() {
            t::SUCCESS
        } else if self.fraction() >= 0.8 {
            t::WARNING
        } else {
            t::PRIMARY_HOVER
        }
    }

    pub fn label(&self) -> String {
        format!("{} / {}", self.used, self.limit)
    }
}

/// Controlos de pacing: pausa aleatória entre ações, intervalo entre envios e
/// limite diário. Unidades em segundos/minutos como na UI.
#[derive(Debug, Clone, Copy)]
pub struct Pacing {
    pub delay_min_s: u64,
    pub delay_max_s: u64,
    pub interval_min: u64,
    pub daily_limit: u32,
}

impl Pacing {
    /// Validação em português/ingrês para as mensagens inline da UI.
    pub fn errors(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.delay_min_s < 1 {
            errors.push(
                l(
                    "A pausa mínima tem de ser de pelo menos 1 segundo.",
                    "The minimum delay must be at least 1 second.",
                )
                .to_string(),
            );
        }
        if self.delay_max_s < self.delay_min_s {
            errors.push(
                l(
                    "A pausa máxima não pode ser inferior à mínima.",
                    "The maximum delay cannot be lower than the minimum.",
                )
                .to_string(),
            );
        }
        if self.interval_min < 1 {
            errors.push(
                l(
                    "O intervalo entre envios tem de ser de pelo menos 1 minuto.",
                    "The interval between sends must be at least 1 minute.",
                )
                .to_string(),
            );
        }
        if !(1..=50).contains(&self.daily_limit) {
            errors.push(
                l(
                    "O limite diário tem de estar entre 1 e 50.",
                    "The daily limit must be between 1 and 50.",
                )
                .to_string(),
            );
        }
        errors
    }

    pub fn is_valid(&self) -> bool {
        self.errors().is_empty()
    }

    /// Pausa aleatória dentro do intervalo configurado.
    pub fn delay_range(&self) -> (u64, u64) {
        (self.delay_min_s, self.delay_max_s.max(self.delay_min_s))
    }
}

/// Pausa aleatória em milissegundos, dentro de `[min_s, max_s]`.
/// Função pura (recebe o gerador) para ser testável.
pub fn random_delay_ms(rng: &mut impl rand::Rng, min_s: u64, max_s: u64) -> u64 {
    let (min, max) = (min_s.min(max_s), min_s.max(max_s));
    rng.gen_range((min * 1000)..=(max * 1000))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(status: &str, title: &str, company: &str) -> LogRecord {
        LogRecord {
            timestamp: "2026-11-30T10:00:00".into(),
            job_id: "1".into(),
            title: title.into(),
            company: company.into(),
            location: "Porto".into(),
            country: "Portugal".into(),
            url: "https://example.com".into(),
            status: status.into(),
            note: String::new(),
            duration_ms: 65_000,
        }
    }

    fn items() -> Vec<QueueItem> {
        vec![
            QueueItem::from_record(record("SENT", "Rust Dev", "Acme")),
            QueueItem::from_record(record("FAILED", "Java Dev", "Beta")),
            QueueItem::from_record(record("NEEDS_ANSWERS", "QA", "Gamma")),
        ]
    }

    #[test]
    fn status_maps_from_csv() {
        assert_eq!(QueueStatus::from_csv("SENT"), QueueStatus::Sent);
        assert_eq!(QueueStatus::from_csv("FAILED"), QueueStatus::Failed);
        assert_eq!(
            QueueStatus::from_csv("SKIPPED_KEYWORD"),
            QueueStatus::Skipped
        );
        assert_eq!(QueueStatus::from_csv("NO_EASY_APPLY"), QueueStatus::Skipped);
    }

    #[test]
    fn filter_selects_status() {
        let list = items();
        let all = visible(&list, QueueFilter::All, "", 10);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].title(), "QA", "o mais recente vem primeiro");

        let failed = visible(&list, QueueFilter::Failed, "", 10);
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].title(), "Java Dev");
    }

    #[test]
    fn query_matches_title_company_or_location() {
        let list = items();
        assert_eq!(visible(&list, QueueFilter::All, "acme", 10).len(), 1);
        assert_eq!(visible(&list, QueueFilter::All, "porto", 10).len(), 3);
        assert_eq!(visible(&list, QueueFilter::All, "nada", 10).len(), 0);
    }

    #[test]
    fn counts_cover_every_filter() {
        let list = items();
        let counts = counts(&list);
        let total = counts
            .iter()
            .find(|(f, _)| *f == QueueFilter::All)
            .unwrap()
            .1;
        let sent = counts
            .iter()
            .find(|(f, _)| *f == QueueFilter::Sent)
            .unwrap()
            .1;
        assert_eq!(total, 3);
        assert_eq!(sent, 1);
    }

    #[test]
    fn rate_limit_reports_remaining_and_color() {
        let limit = RateLimit::new(18, 25);
        assert_eq!(limit.remaining(), 7);
        assert!(!limit.is_full());
        assert_eq!(limit.label(), "18 / 25");

        let full = RateLimit::new(25, 25);
        assert!(full.is_full());
        assert_eq!(full.remaining(), 0);
    }

    #[test]
    fn pacing_validation_rejects_bad_ranges() {
        let ok = Pacing {
            delay_min_s: 45,
            delay_max_s: 120,
            interval_min: 15,
            daily_limit: 25,
        };
        assert!(ok.is_valid());

        let bad = Pacing {
            delay_min_s: 120,
            delay_max_s: 45,
            interval_min: 0,
            daily_limit: 99,
        };
        assert!(bad.errors().len() >= 3);
    }

    #[test]
    fn random_delay_stays_inside_range() {
        use rand::SeedableRng;
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        for _ in 0..50 {
            let ms = random_delay_ms(&mut rng, 45, 120);
            assert!((45_000..=120_000).contains(&ms));
        }
    }
}
