//! Testes de integração dos módulos puros (sem UI nem navegador).

use linkedin_auto_apply::config::Config;
use linkedin_auto_apply::countries;
use linkedin_auto_apply::logging::{LogEntry, Logger};
use linkedin_auto_apply::pending::{PendingQuestion, PendingStore};
use linkedin_auto_apply::persist;
use linkedin_auto_apply::profile::{Answer, Choice, Profile};
use linkedin_auto_apply::search;
use linkedin_auto_apply::validation;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("laa-core-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn search_config() -> Config {
    Config {
        auto_searches: true,
        country: "Portugal".into(),
        city: "Porto".into(),
        postal_code: "4000-000".into(),
        keywords: vec!["rust".into()],
        ..Default::default()
    }
}

#[test]
fn postal_code_drives_location_and_url() {
    let cfg = search_config();
    let plan = search::plan(&cfg).expect("plano");

    assert_eq!(plan.len(), 1);
    let selection = &plan[0];
    assert_eq!(selection.keywords, "rust");
    assert_eq!(selection.location, "4000-000, Portugal");
    assert!(
        selection.url.contains("location=4000-000%2C%20Portugal"),
        "url sem localização esperada: {}",
        selection.url
    );
    assert!(selection.url.contains("keywords=rust"));
    assert!(selection.url.contains("f_AL=true"));
    assert!(selection.url.contains("f_TPR=r86400"));
    assert!(search::url_matches_country(&selection.url, "Portugal"));
}

#[test]
fn plan_never_falls_back_to_another_country() {
    let mut cfg = search_config();
    cfg.city.clear();
    cfg.postal_code.clear();
    cfg.searches =
        vec!["https://www.linkedin.com/jobs/search/?keywords=rust&location=Spain&f_AL=true".into()];

    let plan = search::plan(&cfg).expect("plano");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].location, "Portugal");
    assert!(!plan[0].url.contains("Spain"));
}

#[test]
fn manual_searches_are_filtered_by_selected_country() {
    let mut cfg = search_config();
    cfg.auto_searches = false;
    cfg.searches = vec![
        "https://www.linkedin.com/jobs/search/?keywords=rust&location=Porto%2C%20Portugal&f_AL=true"
            .into(),
        "https://www.linkedin.com/jobs/search/?keywords=rust&location=Madrid%2C%20Spain&f_AL=true"
            .into(),
    ];

    let plan = search::plan(&cfg).expect("plano");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].location, "Porto, Portugal");

    cfg.searches = vec![
        "https://www.linkedin.com/jobs/search/?keywords=rust&location=Madrid%2C%20Spain&f_AL=true"
            .into(),
    ];
    assert!(
        search::plan(&cfg).is_err(),
        "sem pesquisas do país escolhido deve dar erro, não fallback"
    );
}

#[test]
fn country_change_replaces_dial_code() {
    assert_eq!(
        countries::apply_dial_code("+34 600111222", "Portugal"),
        "+351 600111222"
    );
    assert_eq!(
        countries::apply_dial_code("600111222", "Spain"),
        "+34 600111222"
    );
    assert_eq!(
        countries::apply_dial_code("+351 912345678", "Portugal"),
        "+351 912345678"
    );
}

#[test]
fn run_validation_accepts_consistent_config_and_profile() {
    let cfg = Config {
        country: "Portugal".into(),
        postal_code: "4000-000".into(),
        city: "Porto".into(),
        keywords: vec!["rust".into()],
        resume_path: String::new(),
        ..Default::default()
    };
    let profile = Profile {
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
                matches: vec!["email".into()],
                value: "ana.silva@mail.pt".into(),
            },
            Answer {
                matches: vec!["phone".into(), "telefone".into()],
                value: "+351 912345678".into(),
            },
        ],
        choices: vec![Choice {
            matches: vec!["sponsorship".into()],
            answer: "No".into(),
        }],
        skip_keywords: vec!["estágio".into()],
    };

    let report = validation::validate_for_run(&cfg, &profile);
    assert!(
        report.is_ok(),
        "erros inesperados: {}",
        report.errors_text()
    );
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("Nenhum currículo")),
        "deve avisar que falta o CV"
    );
}

#[test]
fn validation_blocks_bad_postal_and_missing_country() {
    let cfg = Config {
        auto_searches: true,
        country: String::new(),
        postal_code: "abc".into(),
        keywords: vec!["rust".into()],
        ..Default::default()
    };
    let report = validation::validate_for_run(&cfg, &Profile::default());
    assert!(!report.is_ok());
    let text = report.errors_text();
    assert!(text.contains("país"), "faltou erro de país: {text}");
}

#[test]
fn profile_aliases_merge_and_resolve_by_words() {
    let mut profile = Profile::default();
    profile.set_answer_with_matches(vec!["salario".into()], "1000");
    profile.set_answer_with_matches(vec!["salario pretendido".into()], "2000");

    assert_eq!(profile.answers.len(), 1);
    assert_eq!(profile.answers[0].value, "2000");
    assert!(profile.answers[0].matches.len() >= 2);
    assert_eq!(
        profile.value_for(&["salário pretendido"]).as_deref(),
        Some("2000")
    );
}

fn log_entry<'a>(timestamp: &'a str, id: &'a str, status: &'a str) -> LogEntry<'a> {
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
        duration_ms: 50,
    }
}

#[test]
fn logger_v2_roundtrip_and_dedupe() {
    let dir = temp_dir("log");
    let path = dir.join("applied.csv").to_string_lossy().to_string();
    let mut logger = Logger::open(&path).unwrap();
    let today = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

    logger.write(&log_entry(&today, "1", "SENT")).unwrap();
    logger.write(&log_entry(&today, "2", "DRY_RUN")).unwrap();

    let records = logger.read_records();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].country, "Portugal");

    let real = logger.processed_ids(false);
    assert!(real.contains("1"));
    assert!(!real.contains("2"), "dry-run não deve bloquear reais");

    let all = logger.processed_ids(true);
    assert!(all.contains("2"));

    let counts = logger.status_counts();
    assert_eq!(counts.get("SENT"), Some(&1));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pending_store_persists_and_dedupes() {
    let dir = temp_dir("pending");
    let path = dir.join("pending_questions.json");
    let path = path.to_string_lossy().to_string();

    let mut store = PendingStore::load(&path);
    let question = PendingQuestion {
        question: "Salário pretendido?".into(),
        kind: "text".into(),
        job_id: "1".into(),
        title: "Dev".into(),
        company: "ACME".into(),
        url: "https://linkedin.com/jobs/view/1".into(),
        created_at: "2026-01-01 00:00:00".into(),
    };
    assert!(store.add(question.clone()));
    assert!(!store.add(question));
    store.save().unwrap();

    let mut reloaded = PendingStore::load(&path);
    assert_eq!(reloaded.len(), 1);
    assert!(reloaded.remove_question("salario pretendido"));
    reloaded.save().unwrap();

    assert!(PendingStore::load(&path).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn invalid_config_is_preserved_and_reported() {
    let dir = temp_dir("invalid-json");
    let path = dir.join("config.json");
    std::fs::write(&path, "{ isto não é json }").unwrap();

    let (cfg, report) = persist::load_json_report::<Config>(&path.to_string_lossy());
    assert_eq!(cfg.country, "");
    assert!(report.is_some());
    assert!(!path.exists());

    let backups: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .contains("config.json.invalid-")
        })
        .collect();
    assert_eq!(backups.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
