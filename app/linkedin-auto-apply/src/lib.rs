//! Núcleo do `linkedin-auto-apply`.
//!
//! Os módulos `countries`, `search`, `validation`, `persist`, `logging`,
//! `pending`, `config` e `profile` são independentes da UI e da automação,
//! o que permite testá-los sem abrir um navegador.

pub mod browser;
pub mod config;
pub mod countries;
pub mod file_picker;
pub mod i18n;
pub mod linkedin;
pub mod logging;
pub mod pending;
pub mod persist;
pub mod profile;
pub mod queue;
pub mod search;
pub mod templates;
pub mod theme;
pub mod ui;
pub mod validation;
