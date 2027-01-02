//! The names that Windows gives to devices, which no file can have.

/// Whether `name` is one of them, whatever its extension.
pub(crate) fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let stem = stem.trim_end().to_lowercase();
    let is_port = ["com", "lpt"].iter().any(|port| {
        stem.strip_prefix(port)
            .is_some_and(|number| number.chars().count() == 1)
    });
    is_port || matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
}
