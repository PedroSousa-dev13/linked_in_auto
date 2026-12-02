use anyhow::{Context, Result};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// Cabeçalho atual do CSV. A v1 tinha 7 colunas; a v2 acrescenta localização,
/// país e duração. Ficheiros antigos são copiados para `.v1-<timestamp>.bak`
/// antes de começar um ficheiro novo (nunca se misturam esquemas).
pub const CSV_HEADER: [&str; 10] = [
    "timestamp",
    "job_id",
    "titulo",
    "empresa",
    "localizacao",
    "pais",
    "url",
    "status",
    "observacao",
    "duracao_ms",
];

const OLD_HEADER: &str = "timestamp,job_id,titulo,empresa,url,status,observacao";

#[derive(Debug, Clone)]
pub struct LogEntry<'a> {
    pub timestamp: &'a str,
    pub job_id: &'a str,
    pub title: &'a str,
    pub company: &'a str,
    pub location: &'a str,
    pub country: &'a str,
    pub url: &'a str,
    pub status: &'a str,
    pub note: &'a str,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LogRecord {
    pub timestamp: String,
    pub job_id: String,
    pub title: String,
    pub company: String,
    pub location: String,
    pub country: String,
    pub url: String,
    pub status: String,
    pub note: String,
    pub duration_ms: u64,
}

/// Totais agregados do CSV para o ecrã de estatísticas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub total: u32,
    pub sent: u32,
    pub dry_run: u32,
    pub listed: u32,
    pub needs_answers: u32,
    pub failed: u32,
    /// Exclusões por motivo (`SKIPPED_*`, `NO_EASY_APPLY`).
    pub skipped: std::collections::BTreeMap<String, u32>,
}

impl Stats {
    /// Agrega registos já lidos (ex.: os registos de um dia no histórico).
    pub fn from_records(records: &[LogRecord]) -> Stats {
        let mut stats = Stats::default();
        for record in records {
            stats.total += 1;
            match record.status.as_str() {
                "SENT" => stats.sent += 1,
                "DRY_RUN" => stats.dry_run += 1,
                "LISTED" => stats.listed += 1,
                "NEEDS_ANSWERS" => stats.needs_answers += 1,
                "FAILED" => stats.failed += 1,
                // Os restantes estados são exclusões (SKIPPED_* e NO_EASY_APPLY).
                _ => *stats.skipped.entry(record.status.clone()).or_insert(0) += 1,
            }
        }
        stats
    }

    /// Enviadas ÷ tentativas (SENT + FAILED + NEEDS_ANSWERS).
    /// Dry runs e exclusões não contam como tentativas.
    pub fn success_rate(&self) -> f32 {
        let attempted = self.sent + self.failed + self.needs_answers;
        if attempted == 0 {
            0.0
        } else {
            self.sent as f32 / attempted as f32
        }
    }

    pub fn skipped_total(&self) -> u32 {
        self.skipped.values().sum()
    }
}

/// CSV append-only com uma linha por decisão do script.
///
/// `file` é `Option` porque reescrever o CSV (eliminar/alterar um registo na
/// UI) obriga a fechar o handle de append antes de substituir o ficheiro.
pub struct Logger {
    path: String,
    file: Option<std::fs::File>,
}

impl Logger {
    pub fn open(path: &str) -> Result<Logger> {
        ensure_schema(path)?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("abrindo {path}"))?;
        Ok(Logger {
            path: path.to_string(),
            file: Some(file),
        })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn write(&mut self, entry: &LogEntry<'_>) -> Result<()> {
        let duration = entry.duration_ms.to_string();
        let mut writer = csv::Writer::from_writer(Vec::new());
        writer.write_record([
            entry.timestamp,
            entry.job_id,
            entry.title,
            entry.company,
            entry.location,
            entry.country,
            entry.url,
            entry.status,
            entry.note,
            duration.as_str(),
        ])?;
        let bytes = writer.into_inner().context("gerando linha CSV")?;
        if let Some(file) = self.file.as_mut() {
            file.write_all(&bytes)?;
            file.flush()?;
        }
        Ok(())
    }

    /// Serializa os registos para o conteúdo completo do CSV (com cabeçalho).
    fn csv_bytes(records: &[LogRecord]) -> Result<Vec<u8>> {
        let mut writer = csv::Writer::from_writer(Vec::new());
        writer.write_record(CSV_HEADER)?;
        for r in records {
            let duration = r.duration_ms.to_string();
            writer.write_record([
                r.timestamp.as_str(),
                r.job_id.as_str(),
                r.title.as_str(),
                r.company.as_str(),
                r.location.as_str(),
                r.country.as_str(),
                r.url.as_str(),
                r.status.as_str(),
                r.note.as_str(),
                duration.as_str(),
            ])?;
        }
        writer.into_inner().context("gerando CSV completo")
    }

    /// Substitui o ficheiro inteiro pelo conteúdo dado (fecha e reabre o
    /// handle de append, para a escrita atómica funcionar no Windows).
    fn replace_records(&mut self, records: &[LogRecord]) -> Result<()> {
        let bytes = Self::csv_bytes(records)?;
        self.file = None;
        let result = crate::persist::write_atomic(&self.path, &bytes);
        let reopened = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path);
        match (result, reopened) {
            (Ok(()), Ok(file)) => {
                self.file = Some(file);
                Ok(())
            }
            (Err(error), _) => Err(error),
            (Ok(()), Err(error)) => Err(error).context("reabrindo o CSV após reescrita"),
        }
    }

    /// Altera o estado de um registo (chave: timestamp + job_id).
    /// Devolve `true` se o registo existia e foi alterado.
    pub fn set_status(&mut self, timestamp: &str, job_id: &str, status: &str) -> Result<bool> {
        let mut records = self.read_records();
        let mut changed = false;
        for record in records.iter_mut() {
            if record.timestamp == timestamp && record.job_id == job_id {
                record.status = status.to_string();
                changed = true;
            }
        }
        if !changed {
            return Ok(false);
        }
        self.replace_records(&records)?;
        Ok(true)
    }

    /// Elimina um registo do CSV (chave: timestamp + job_id).
    /// Devolve `true` se o registo existia e foi removido.
    pub fn remove_record(&mut self, timestamp: &str, job_id: &str) -> Result<bool> {
        let records = self.read_records();
        let kept: Vec<LogRecord> = records
            .iter()
            .filter(|r| !(r.timestamp == timestamp && r.job_id == job_id))
            .cloned()
            .collect();
        if kept.len() == records.len() {
            return Ok(false);
        }
        self.replace_records(&kept)?;
        Ok(true)
    }

    pub fn read_records(&self) -> Vec<LogRecord> {
        let Ok(content) = std::fs::read_to_string(&self.path) else {
            return Vec::new();
        };
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(content.as_bytes());
        let mut out = Vec::new();
        for record in reader.records().flatten() {
            let fields: Vec<&str> = record.iter().collect();
            if fields.len() < CSV_HEADER.len() || fields[0] == CSV_HEADER[0] {
                continue;
            }
            out.push(LogRecord {
                timestamp: fields[0].to_string(),
                job_id: fields[1].to_string(),
                title: fields[2].to_string(),
                company: fields[3].to_string(),
                location: fields[4].to_string(),
                country: fields[5].to_string(),
                url: fields[6].to_string(),
                status: fields[7].to_string(),
                note: fields[8].to_string(),
                duration_ms: fields[9].parse().unwrap_or(0),
            });
        }
        out
    }

    /// Quantas candidaturas reais (SENT) já foram feitas hoje.
    pub fn count_today(&self) -> u32 {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        self.read_records()
            .iter()
            .filter(|r| r.timestamp.starts_with(&today) && r.status == "SENT")
            .count() as u32
    }

    /// IDs que não devem ser processados outra vez.
    ///
    /// `dry_run` ativo também deduplica DRY_RUN; numa execução real, vagas que
    /// só foram vistas em dry run voltam a ser tentadas.
    pub fn processed_ids(&self, include_dry_run: bool) -> std::collections::HashSet<String> {
        self.read_records()
            .into_iter()
            .filter(|r| {
                r.status == "SENT"
                    || r.status == "SKIPPED_ALREADY_APPLIED"
                    || (include_dry_run && r.status == "DRY_RUN")
            })
            .filter(|r| !r.job_id.trim().is_empty())
            .map(|r| r.job_id)
            .collect()
    }

    pub fn status_counts(&self) -> std::collections::BTreeMap<String, u32> {
        let mut counts = std::collections::BTreeMap::new();
        for record in self.read_records() {
            *counts.entry(record.status).or_insert(0) += 1;
        }
        counts
    }

    /// Estatísticas de todas as execuções registadas no CSV.
    pub fn stats(&self) -> Stats {
        Stats::from_records(&self.read_records())
    }
}

/// Agrupa registos por dia, mais recente primeiro; dentro de cada dia,
/// também mais recente primeiro. Base do histórico de execuções na UI.
pub fn group_by_day(records: Vec<LogRecord>) -> Vec<(String, Vec<LogRecord>)> {
    let mut days: std::collections::BTreeMap<String, Vec<LogRecord>> =
        std::collections::BTreeMap::new();
    for record in records {
        let day = record.timestamp.get(..10).unwrap_or("").to_string();
        days.entry(day).or_default().push(record);
    }
    days.into_iter()
        .rev()
        .map(|(day, mut records)| {
            records.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
            (day, records)
        })
        .collect()
}

/// Exporta os registos de um dia para `report-<dia>.csv` ou `.json`, na
/// mesma pasta do CSV de registo. Devolve o caminho do ficheiro escrito.
pub fn export_day(records: &[LogRecord], day: &str, json: bool, log_path: &str) -> Result<PathBuf> {
    let day = if day.is_empty() { "sem-data" } else { day };
    let dir = Path::new(log_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let ext = if json { "json" } else { "csv" };
    let path = dir.join(format!("report-{day}.{ext}"));

    let bytes = if json {
        serde_json::to_vec_pretty(records).context("serializando relatório JSON")?
    } else {
        let mut writer = csv::Writer::from_writer(Vec::new());
        writer.write_record(CSV_HEADER)?;
        for r in records {
            let duration = r.duration_ms.to_string();
            writer.write_record([
                r.timestamp.as_str(),
                r.job_id.as_str(),
                r.title.as_str(),
                r.company.as_str(),
                r.location.as_str(),
                r.country.as_str(),
                r.url.as_str(),
                r.status.as_str(),
                r.note.as_str(),
                duration.as_str(),
            ])?;
        }
        writer.into_inner().context("gerando relatório CSV")?
    };
    crate::persist::write_atomic(&path.to_string_lossy(), &bytes)?;
    Ok(path)
}

fn expected_header_line() -> String {
    CSV_HEADER.join(",")
}

fn ensure_schema(path: &str) -> Result<()> {
    let p = Path::new(path);
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("criando diretório {}", parent.display()))?;
        }
    }

    if p.exists() {
        let mut first_line = String::new();
        if let Ok(file) = std::fs::File::open(p) {
            let mut reader = BufReader::new(file);
            let _ = reader.read_line(&mut first_line);
        }
        let cleaned = first_line.trim_start_matches('\u{feff}').trim();
        if !cleaned.is_empty() && cleaned != expected_header_line() {
            let backup = backup_v1_path(p);
            std::fs::rename(p, &backup).with_context(|| {
                format!(
                    "migrando CSV antigo para {} (feche o ficheiro se estiver aberto)",
                    backup.display()
                )
            })?;
            write_header(p)?;
            return Ok(());
        }
        if cleaned.is_empty() {
            write_header(p)?;
            return Ok(());
        }
        if cleaned == OLD_HEADER {
            // Redundante com a comparação acima, mantido por clareza histórica.
            let backup = backup_v1_path(p);
            std::fs::rename(p, &backup)?;
            write_header(p)?;
        }
        Ok(())
    } else {
        write_header(p)
    }
}

fn backup_v1_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("applied.csv");
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    path.with_file_name(format!("{file_name}.v1-{stamp}.bak"))
}

fn write_header(path: &Path) -> Result<()> {
    let mut file =
        std::fs::File::create(path).with_context(|| format!("criando {}", path.display()))?;
    file.write_all(CSV_HEADER.join(",").as_bytes())?;
    file.write_all(b"\n")?;
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_csv(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("laa-log-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("applied.csv").to_string_lossy().to_string()
    }

    fn entry<'a>(id: &'a str, status: &'a str, timestamp: &'a str) -> LogEntry<'a> {
        LogEntry {
            timestamp,
            job_id: id,
            title: "Dev",
            company: "ACME",
            location: "Porto, Portugal",
            country: "Portugal",
            url: "https://linkedin.com/jobs/view/1",
            status,
            note: "",
            duration_ms: 123,
        }
    }

    #[test]
    fn set_status_rewrites_only_the_target_record() {
        let path = temp_csv("set_status");
        let mut logger = Logger::open(&path).unwrap();
        let ts = "2026-01-02 09:00:00";
        logger.write(&entry("1", "FAILED", ts)).unwrap();
        logger.write(&entry("2", "DRY_RUN", ts)).unwrap();

        assert!(logger.set_status(ts, "1", "SENT").unwrap());
        assert!(!logger.set_status(ts, "99", "SENT").unwrap());

        let records = logger.read_records();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].status, "SENT");
        assert_eq!(records[1].status, "DRY_RUN");

        // Continua a registar normalmente depois de reescrever.
        logger.write(&entry("3", "LISTED", ts)).unwrap();
        assert_eq!(logger.read_records().len(), 3);

        let _ = std::fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[test]
    fn remove_record_drops_the_row_and_keeps_the_rest() {
        let path = temp_csv("remove");
        let mut logger = Logger::open(&path).unwrap();
        let ts = "2026-01-03 08:30:00";
        logger.write(&entry("1", "SENT", ts)).unwrap();
        logger.write(&entry("2", "SKIPPED_KEYWORD", ts)).unwrap();

        assert!(logger.remove_record(ts, "1").unwrap());
        assert!(!logger.remove_record(ts, "1").unwrap());

        let records = logger.read_records();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].job_id, "2");

        let _ = std::fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[test]
    fn writes_v2_and_reads_back() {
        let path = temp_csv("write");
        let mut logger = Logger::open(&path).unwrap();
        let today = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        logger.write(&entry("1", "SENT", &today)).unwrap();
        logger.write(&entry("2", "DRY_RUN", &today)).unwrap();

        let records = logger.read_records();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].location, "Porto, Portugal");
        assert_eq!(records[0].duration_ms, 123);
        assert_eq!(logger.count_today(), 1);

        let processed_dry = logger.processed_ids(true);
        assert!(processed_dry.contains("1"));
        assert!(processed_dry.contains("2"));
        let processed_real = logger.processed_ids(false);
        assert!(processed_real.contains("1"));
        assert!(!processed_real.contains("2"));

        let _ = std::fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[test]
    fn stats_aggregates_by_status_and_success_rate() {
        let path = temp_csv("stats");
        let mut logger = Logger::open(&path).unwrap();
        let ts = "2026-01-01 10:00:00";
        for (id, status) in [
            ("1", "SENT"),
            ("2", "SENT"),
            ("3", "FAILED"),
            ("4", "NEEDS_ANSWERS"),
            ("5", "DRY_RUN"),
            ("6", "SKIPPED_KEYWORD"),
            ("7", "SKIPPED_COUNTRY"),
            ("8", "NO_EASY_APPLY"),
            ("9", "SKIPPED_ALREADY_APPLIED"),
            ("10", "LISTED"),
        ] {
            logger.write(&entry(id, status, ts)).unwrap();
        }

        let stats = logger.stats();
        assert_eq!(stats.total, 10);
        assert_eq!(stats.sent, 2);
        assert_eq!(stats.dry_run, 1);
        assert_eq!(stats.listed, 1);
        assert_eq!(stats.failed, 1);
        assert_eq!(stats.needs_answers, 1);
        assert_eq!(stats.skipped_total(), 4);
        assert_eq!(stats.skipped.get("SKIPPED_KEYWORD"), Some(&1));
        // 2 enviadas em 4 tentativas (2 SENT + 1 FAILED + 1 NEEDS_ANSWERS).
        assert!((stats.success_rate() - 0.5).abs() < f32::EPSILON);
        // LISTED nunca deduplica: a vaga pode ser candidatada mais tarde.
        assert!(!logger.processed_ids(true).contains("10"));
        assert!(!logger.processed_ids(false).contains("10"));

        let _ = std::fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[test]
    fn stats_empty_csv_has_zero_rate() {
        let path = temp_csv("stats-empty");
        let logger = Logger::open(&path).unwrap();
        let stats = logger.stats();
        assert_eq!(stats, Stats::default());
        assert_eq!(stats.success_rate(), 0.0);
        let _ = std::fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[test]
    fn group_by_day_orders_recent_first() {
        let path = temp_csv("history");
        let mut logger = Logger::open(&path).unwrap();
        logger
            .write(&entry("1", "SENT", "2026-01-01 10:00:00"))
            .unwrap();
        logger
            .write(&entry("2", "DRY_RUN", "2026-01-02 09:00:00"))
            .unwrap();
        logger
            .write(&entry("3", "FAILED", "2026-01-02 11:00:00"))
            .unwrap();

        let days = group_by_day(logger.read_records());
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].0, "2026-01-02");
        assert_eq!(days[0].1.len(), 2);
        assert_eq!(days[0].1[0].job_id, "3"); // mais recente primeiro
        assert_eq!(days[1].0, "2026-01-01");

        let day_stats = Stats::from_records(&days[0].1);
        assert_eq!(day_stats.total, 2);
        assert_eq!(day_stats.dry_run, 1);
        assert_eq!(day_stats.failed, 1);

        let _ = std::fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[test]
    fn export_day_writes_csv_and_json() {
        let path = temp_csv("export");
        let mut logger = Logger::open(&path).unwrap();
        logger
            .write(&entry("1", "SENT", "2026-01-02 09:00:00"))
            .unwrap();
        logger
            .write(&entry("2", "DRY_RUN", "2026-01-02 10:00:00"))
            .unwrap();
        let records = logger.read_records();

        let csv_path = export_day(&records, "2026-01-02", false, &path).unwrap();
        assert_eq!(csv_path.file_name().unwrap(), "report-2026-01-02.csv");
        let mut reader = csv::Reader::from_path(&csv_path).unwrap();
        assert_eq!(reader.headers().unwrap().len(), CSV_HEADER.len());
        let rows: Vec<_> = reader.records().flatten().collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(&rows[0][1], "1");
        assert_eq!(&rows[0][7], "SENT");

        let json_path = export_day(&records, "2026-01-02", true, &path).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
        assert_eq!(value.as_array().unwrap().len(), 2);
        assert_eq!(value[0]["job_id"], "1");
        assert_eq!(value[0]["status"], "SENT");

        let _ = std::fs::remove_dir_all(Path::new(&path).parent().unwrap());
    }

    #[test]
    fn migrates_old_header_with_backup() {
        let path = temp_csv("migrate");
        std::fs::write(
            &path,
            "timestamp,job_id,titulo,empresa,url,status,observacao\n\
             2026-01-01 10:00:00,99,Dev,ACME,https://x,SENT,\n",
        )
        .unwrap();

        let _logger = Logger::open(&path).unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.starts_with("timestamp,job_id,titulo,empresa,localizacao"));

        let parent = Path::new(&path).parent().unwrap();
        let backup = std::fs::read_dir(parent)
            .unwrap()
            .filter_map(|e| e.ok())
            .find(|e| e.file_name().to_string_lossy().contains(".v1-"));
        assert!(backup.is_some(), "backup do CSV antigo deve existir");

        let _ = std::fs::remove_dir_all(parent);
    }
}
