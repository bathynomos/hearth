//! Has a program of Qt speak the language of its system, among those it is translated to.

#![allow(unsafe_code)]

#[cxx::bridge(namespace = "bathynomos::language")]
mod ffi {
    // SAFETY: declared with the header that defines them; the last one gives the
    // application a translator, whose data lasts as long as the program.
    unsafe extern "C++" {
        include!("bathynomos-language/language.h");

        fn languages() -> Vec<String>;
        #[rust_name = "written_language"]
        fn writtenLanguage(locale: &str) -> String;
        #[rust_name = "install_translation"]
        fn installTranslation(translation: &'static [u8]);
    }
}

/// Which of the languages `offered` is the first of those `preferred`, whatever the
/// country: one written in the same script, if a language has several.
fn choose(preferred: &[String], offered: &[&str]) -> Option<usize> {
    let written = offered.iter().map(|locale| ffi::written_language(locale));
    let written: Vec<_> = written.collect();
    preferred.iter().find_map(|locale| {
        let wanted = ffi::written_language(locale);
        written.iter().position(|language| *language == wanted)
    })
}

/// Has the program speak the language of the system among its `translations`, by their
/// locale, or else the one at the place `source`, and tells its locale. Called once Qt has
/// started, before the window, by a program that has no other language to choose.
pub fn speak(
    translations: &'static [(&'static str, &'static [u8])],
    source: usize,
) -> &'static str {
    let offered: Vec<_> = translations.iter().map(|(locale, _)| *locale).collect();
    let chosen = choose(&ffi::languages(), &offered).unwrap_or(source);
    let (locale, translation) = translations[chosen];
    ffi::install_translation(translation);
    locale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_language_offered_is_chosen_whatever_its_country() {
        const OFFERED: [&str; 5] = ["en_GB", "fr_FR", "pt_BR", "zh_CN", "zh_TW"];
        for (preferred, chosen) in [
            (&["fr-CA", "en-US"][..], Some("fr_FR")),
            (&["tlh", "fr"], Some("fr_FR")),
            (&["tlh"], None),
            (&[], None),
            (&["pt-PT"], Some("pt_BR")),
            (&["zh-Hans-HK"], Some("zh_CN")),
            (&["zh-HK"], Some("zh_TW")),
        ] {
            let tags: Vec<_> = preferred.iter().map(ToString::to_string).collect();
            let found = choose(&tags, &OFFERED).map(|place| OFFERED[place]);
            assert_eq!(found, chosen, "{preferred:?}");
        }
    }
}
