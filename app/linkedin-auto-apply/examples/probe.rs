//! Sonda: corre `linkedin::run_with` real (dry run) e mostra o log completo,
//! incluindo o diagnóstico dos passos do formulário.

use linkedin_auto_apply::config::Config;
use linkedin_auto_apply::{browser, search};
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut cfg = Config::load("config.json")?;
    if let Ok(udd) = std::env::var("PROBE_UDD") {
        cfg.user_data_dir = udd;
    }
    let profile = linkedin_auto_apply::profile::Profile::load("profile.json").unwrap_or_default();
    let searches = search::plan(&cfg).map_err(|e| anyhow::anyhow!(e))?;

    cfg.dry_run = true;
    cfg.list_only = false;

    let session = browser::start_browser(&cfg, "pt-PT").await?;
    let page = session.page.clone();
    let _ = page.goto("https://www.linkedin.com/feed/").await;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let printer = tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            match ev {
                linkedin_auto_apply::ui::UiEvent::Log(t) => println!("LOG: {t}"),
                linkedin_auto_apply::ui::UiEvent::Status(t) => println!("STATUS: {t}"),
                _ => {}
            }
        }
    });

    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pause = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut state = linkedin_auto_apply::linkedin::RunState::default();
    let mut logger = linkedin_auto_apply::logging::Logger::open("probe-applied.csv")?;
    let mut pending = linkedin_auto_apply::pending::PendingStore::load("probe-pending.json");

    let outcome = linkedin_auto_apply::linkedin::run_with(
        &page,
        &cfg,
        &profile,
        &searches,
        &mut state,
        &mut logger,
        &mut pending,
        Some(tx),
        stop,
        pause,
    )
    .await;

    tokio::time::sleep(Duration::from_secs(1)).await;
    printer.abort();
    println!("resultado: {outcome:?}");
    println!(
        "processadas={} sent={} skipped={} failed={}",
        state.processed_cards, state.sent_today, state.skipped_cards, state.failed_cards
    );
    session.shutdown().await;
    Ok(())
}
