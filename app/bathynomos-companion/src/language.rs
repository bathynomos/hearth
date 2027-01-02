//! The language that the app speaks.

use std::sync::OnceLock;

// `TRANSLATIONS`, every translation by its locale, and `SOURCE`, the place there of the source
// text's.
include!(concat!(env!("OUT_DIR"), "/translations.rs"));

static SPOKEN: OnceLock<&str> = OnceLock::new();

/// Has the app speak the language of the system, once Qt has started and before the window.
pub fn speak() {
    // Only the start of the app does it.
    let _ = SPOKEN.set(bathynomos_language::speak(TRANSLATIONS, SOURCE));
}

/// That language as plugins are told it: `fr`, or `pt-BR` for one whose countries write it
/// differently.
pub fn spoken() -> String {
    let locale = SPOKEN.get().copied().unwrap_or(TRANSLATIONS[SOURCE].0);
    match locale.split_once('_') {
        Some((language @ ("pt" | "zh"), country)) => format!("{language}-{country}"),
        Some((language, _)) => language.to_owned(),
        None => locale.to_owned(),
    }
}
