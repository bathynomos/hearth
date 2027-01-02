//! The language that the pages speak.

use bathynomos_film_core::language::Names;

// `TRANSLATIONS`, every translation of the pages by its locale, and `SOURCE`, the place
// there of the source text's.
include!(concat!(env!("OUT_DIR"), "/translations.rs"));

// `NAMES`, those of all the languages in each of those of the pages.
include!(concat!(env!("OUT_DIR"), "/names.rs"));

/// The names of the languages in that of this locale, such as `fr_FR`.
pub fn names(locale: &str) -> Names {
    let spoken = locale.split('_').next().unwrap_or(locale);
    let find = |wanted| NAMES.iter().find(|(locale, _)| *locale == wanted);
    let names = find(locale).or_else(|| find(spoken));
    Names::read(locale, names.map_or(b"{\"main\":{}}", |(_, names)| names))
}

/// Has the pages speak the language of the system, and tells its locale. Called once Qt
/// has started, before the window, by a program that has no other language to choose.
pub fn speak() -> &'static str {
    bathynomos_language::speak(TRANSLATIONS, SOURCE)
}

#[cfg(test)]
mod tests {
    use bathynomos_film_core::language::Language;

    use super::*;

    #[test]
    fn the_languages_have_names_in_each_of_those_of_the_pages() {
        let french = Language::read("fr");
        for (locale, _) in TRANSLATIONS {
            let name = french.as_ref().map(|french| names(locale).name(french));
            assert!(name.is_some_and(|name| name != "fr"), "{locale}");
        }
    }
}
