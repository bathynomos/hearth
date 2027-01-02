//! The page that the phone opens: a stage of the shell, in its words and its look.

use std::borrow::Cow;
use std::fs;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;

use crate::Words;

const PAGE: &str = include_str!("page.html");
const STYLE: &str = include_str!("page.css");
const DESIGN: &str = include_str!(concat!(env!("OUT_DIR"), "/design.css"));

/// The phone may not reach the internet, and has no such typeface.
const TYPEFACE: &str = "/usr/share/fonts/manrope/Manrope.ttf";

/// The page that offers the file of this name.
pub fn page(words: &Words, file: &str) -> String {
    let typeface = fs::read(TYPEFACE)
        .inspect_err(|error| tracing::warn!(%error, "the page has no typeface"))
        .unwrap_or_default();
    PAGE.replace("{design}", DESIGN)
        .replace("{style}", STYLE)
        .replace("{font}", &BASE64_STANDARD.encode(typeface))
        .replace("{file}", file)
        .replace("{language}", &escaped(&words.language))
        .replace("{title}", &escaped(&words.title))
        .replace("{sentence}", &escaped(&words.sentence))
        .replace("{button}", &escaped(&words.button))
}

fn escaped(text: &str) -> Cow<'_, str> {
    if !text.contains(['&', '<', '>', '"']) {
        return text.into();
    }
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_has_the_words_and_every_value_of_the_design() {
        let words = Words {
            language: "fr".to_owned(),
            title: "Un <titre> & \"deux\"".to_owned(),
            sentence: "Une phrase.".to_owned(),
            button: "Télécharger".to_owned(),
        };
        let page = page(&words, "logs.zip");
        assert!(page.contains("<html lang=\"fr\">"));
        assert!(page.contains("<h1>Un &lt;titre&gt; &amp; &quot;deux&quot;</h1>"));
        assert!(page.contains("<a href=\"logs.zip\" download>Télécharger</a>"));
        for used in page.split("var(--").skip(1) {
            let name = used.split(')').next().unwrap_or_default();
            assert!(DESIGN.contains(&format!("--{name}:")), "{name}");
        }
    }
}
