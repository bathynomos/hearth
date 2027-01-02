//! Writes the style of the page with the values of the design system, whose files stay the
//! only place that has them.

use std::error::Error;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::{env, fs};

const TOKENS: &str = "../../interface/bathynomos-design/qml/Tokens.qml";
const METRICS: &str = "../../interface/bathynomos-design/qml/Metrics.qml";

const COLOURS: [(&str, &str); 3] = [
    ("ground", "bgBase"),
    ("text", "textPrimary"),
    ("secondary", "textSecondary"),
];

const SIZES: [(&str, &str); 9] = [
    ("title-size", "titleSize"),
    ("title-line", "titleLine"),
    ("body-size", "bodySize"),
    ("body-line", "bodyLine"),
    ("gap", "space4"),
    ("margin", "space6"),
    ("radius", "radiusMedium"),
    ("touch", "touchTarget"),
    ("button", "buttonStackWidth"),
];

/// A phone in the hand shows the 32 units of a text in 16 pixels of the web.
const PIXELS_PER_UNIT: f64 = 0.5;

fn main() -> Result<(), Box<dyn Error>> {
    for file in [TOKENS, METRICS] {
        println!("cargo::rerun-if-changed={file}");
    }
    let tokens = fs::read_to_string(TOKENS)?;
    let metrics = fs::read_to_string(METRICS)?;

    let mut style = String::from(":root{color-scheme:light dark;");
    write!(
        style,
        "--press:{};--fast:{}ms;",
        value(&tokens, "pressScale")?,
        value(&tokens, "durationFast")?
    )?;
    for (variable, name) in SIZES {
        let size = value(&metrics, name)?;
        let size = size
            .trim_start_matches("Math.round(")
            .split_once(" * unit")
            .ok_or_else(|| format!("{name} is not a number of units"))?;
        let pixels = size.0.parse::<f64>()? * PIXELS_PER_UNIT;
        write!(style, "--{variable}:{pixels}px;")?;
    }
    style += &colours(&tokens, "lightPalette")?;
    style += "}@media (prefers-color-scheme:dark){:root{";
    style += &colours(&tokens, "darkPalette")?;
    style += "}}";

    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("no OUT_DIR")?);
    fs::write(out.join("design.css"), style)?;
    Ok(())
}

fn colours(tokens: &str, palette: &str) -> Result<String, Box<dyn Error>> {
    let (_, palette) = tokens
        .split_once(&format!("Palette {palette}: Palette {{"))
        .ok_or_else(|| format!("no {palette}"))?;
    let mut style = String::new();
    for (variable, name) in COLOURS {
        let colour = palette
            .lines()
            .find_map(|line| line.trim().strip_prefix(name)?.strip_prefix(": "))
            .ok_or_else(|| format!("no {name}"))?;
        write!(style, "--{variable}:{};", colour.trim_matches('"'))?;
    }
    Ok(style)
}

fn value<'a>(file: &'a str, name: &str) -> Result<&'a str, String> {
    let end = format!(" {name}");
    file.lines()
        .filter_map(|line| line.split_once(": "))
        .find(|(property, _)| property.ends_with(&end))
        .map(|(_, value)| value)
        .ok_or_else(|| format!("no {name}"))
}
