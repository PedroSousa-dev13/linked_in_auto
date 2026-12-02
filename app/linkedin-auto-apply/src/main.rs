use anyhow::Result;
use eframe::egui;
use linkedin_auto_apply::config::Config;
use linkedin_auto_apply::persist;
use linkedin_auto_apply::profile::Profile;
use linkedin_auto_apply::ui::{App, CONFIG_PATH, PROFILE_PATH};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

fn main() -> Result<()> {
    let (cfg, cfg_error) = persist::load_json_report::<Config>(CONFIG_PATH);
    let (profile, profile_error) = persist::load_json_report::<Profile>(PROFILE_PATH);
    let startup_error = [cfg_error, profile_error]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
    let startup_error = if startup_error.is_empty() {
        None
    } else {
        Some(startup_error)
    };

    let (tx, rx) = mpsc::unbounded_channel();
    let pid_slot = Arc::new(Mutex::new(None));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([1040.0, 680.0]),
        ..Default::default()
    };

    eframe::run_native(
        "LinkedIn Auto Apply",
        options,
        Box::new(move |cc| {
            Ok(Box::new(App::new(
                cc,
                cfg,
                profile,
                tx,
                rx,
                pid_slot,
                startup_error,
            )))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}
