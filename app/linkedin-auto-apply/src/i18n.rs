//! i18n da UI: português (omissão) e inglês.
//!
//! O idioma segue `config.language` ("English" → EN; qualquer outro → PT).
//! Os logs da automação (`linkedin.rs`) permanecem em português — ver README.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Chamado no início de cada frame com o idioma escolhido na UI.
pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Texto bilingue: inglês quando a UI está em inglês, português caso contrário.
pub fn l(pt: &'static str, en: &'static str) -> &'static str {
    if english() {
        en
    } else {
        pt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_switch() {
        set_english(false);
        assert_eq!(l("Olá", "Hello"), "Olá");
        set_english(true);
        assert_eq!(l("Olá", "Hello"), "Hello");
        set_english(false);
    }
}
