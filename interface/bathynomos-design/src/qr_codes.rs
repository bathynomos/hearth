//! Codes that a phone scans, as drawings of whole squares.

use std::fmt::Write as _;

use qrcode::{Color, EcLevel, QrCode};

/// The light squares around a code, without which a phone may not find it (ISO/IEC 18004).
pub const MARGIN: usize = 4;

/// The drawing of a code.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Drawing {
    /// Its squares on each side, with the margin.
    pub size: usize,
    /// The SVG path data of the dark ones, each a unit wide.
    pub path: String,
}

/// The code of `text`; `None` for a text that no code can hold.
///
/// A screen is neither dirty nor torn: the lowest level of correction has the largest squares.
pub fn draw(text: &str) -> Option<Drawing> {
    let code = QrCode::with_error_correction_level(text, EcLevel::L).ok()?;
    let width = code.width();
    let mut path = String::new();
    for (y, row) in code.to_colors().chunks(width).enumerate() {
        let mut x = 0;
        for run in row.chunk_by(|one, other| one == other) {
            if run[0] == Color::Dark {
                let (left, top, length) = (x + MARGIN, y + MARGIN, run.len());
                // Writing to a string does not fail.
                let _ = write!(path, "M{left} {top}h{length}v1h-{length}z");
            }
            x += run.len();
        }
    }
    Some(Drawing {
        size: width + 2 * MARGIN,
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address of a page of the console, at its longest.
    const ADDRESS: &str = "http://192.168.100.100:65535/abcdefghijklmnopqrstuv/";

    #[test]
    fn a_code_has_its_margin_and_the_mark_of_its_corner() {
        let drawing = draw(ADDRESS).unwrap_or_default();
        assert_eq!(drawing.size, 29 + 2 * MARGIN);
        // The top of the square that a phone looks for, seven wide.
        assert!(drawing.path.starts_with("M4 4h7v1h-7z"), "{}", drawing.path);
    }

    #[test]
    fn a_text_that_is_too_long_has_no_code() {
        assert_eq!(draw(&"a".repeat(3000)), None);
    }
}
