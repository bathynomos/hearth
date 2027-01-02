//! `plugin.toml`: what a plugin takes, what it gives, and what it asks the player for.

use std::collections::{BTreeMap, HashSet};
use std::env::consts;
use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;

use bathynomos_game_files::format::extension_of;
use bathynomos_id::{is_bidi_format, is_storable};
use bathynomos_toml::read_toml;
use serde::Deserialize;

use crate::names::is_device;

/// The name of the manifest, at the root of a plugin.
pub const MANIFEST: &str = "plugin.toml";

/// Largest format of manifest that this version reads.
const FORMAT: i64 = 1;

/// The kind of folder that ends a chain.
const GAME: &str = "game";

/// What the other kinds start with.
const KIND_PREFIX: &str = "x-";

/// Longest id, and longest name of a kind without its prefix.
const ID_LIMIT: usize = 32;

/// Longest text shown to the player, in characters.
const TEXT_LIMIT: usize = 60;

/// Most bytes that a mark compares.
const MARK_LIMIT: usize = 32;

/// What `{plugin_dir}` stands for, the folder of the plugin.
const PLUGIN_DIR: &str = "{plugin_dir}/";

/// Why a plugin cannot be used. The sentences are for the player, and for whoever writes one.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("the plugin needs a newer version of this program")]
    NeedsNewer,
    #[error("its plugin.toml cannot be read: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("its plugin.toml is wrong: {0}")]
    Wrong(&'static str),
}

/// A plugin, as its manifest describes it.
#[derive(Clone, PartialEq, Debug)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub gives: Kind,
    pub takes: Takes,
    pub options: Vec<PluginOption>,
    pub files: Vec<Asked>,
    /// The program for this computer and its first arguments; `None` when there is none.
    /// The program is a path below the folder of the plugin.
    pub exec: Option<Vec<String>>,
    translations: BTreeMap<String, BTreeMap<String, String>>,
}

/// A kind of folder that a plugin gives.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    /// One that holds a game, which ends a chain.
    Game,
    /// One that only the plugins that use it know.
    Other(String),
}

/// What a plugin is given.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Takes {
    pub input: Input,
    /// Whether it takes several for one game.
    pub several: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Input {
    /// Files of the player with one of these extensions and, if there are marks, one of them.
    Files {
        extensions: Vec<String>,
        marks: Vec<Mark>,
    },
    /// What the plugin before gave.
    Folder(Shape),
}

/// Bytes that tell a file from others of the same extension.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Mark {
    at: u64,
    bytes: Vec<u8>,
}

/// A kind of folder, as the plugin that takes it describes it: the paths that it has to hold,
/// and those that it may. `*` stands for any part of one name, and a path that ends with `/`
/// for all that is below it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Shape {
    pub kind: String,
    required: Vec<String>,
    optional: Vec<String>,
}

/// A setting of a plugin.
#[derive(Clone, PartialEq, Debug)]
pub struct PluginOption {
    pub id: String,
    pub label: String,
    pub default: Value,
    /// Those of a [`Value::Text`] that is chosen; empty for one that is typed.
    pub choices: Vec<String>,
}

impl PluginOption {
    /// Whether the option can have this value.
    pub fn takes(&self, value: &Value) -> bool {
        match (value, &self.default) {
            (Value::Switch(_), Value::Switch(_)) => true,
            (Value::Number(number), Value::Number(_)) => number.is_finite(),
            (Value::Text(text), Value::Text(_)) => {
                self.choices.is_empty() || self.choices.contains(text)
            }
            _ => false,
        }
    }
}

/// The value of an option.
#[derive(Clone, PartialEq, Debug, Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum Value {
    Switch(bool),
    Number(f64),
    Text(String),
}

/// A file that the player has and the plugin needs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Asked {
    pub id: String,
    pub label: String,
    pub required: bool,
}

/// The manifest as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    id: String,
    name: String,
    version: String,
    gives: String,
    takes: WrittenTakes,
    exec: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    options: Vec<WrittenOption>,
    #[serde(default)]
    files: Vec<WrittenFile>,
    #[serde(default)]
    translations: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenTakes {
    files: Option<Vec<String>>,
    #[serde(default)]
    marks: Vec<WrittenMark>,
    folder: Option<String>,
    required: Option<Vec<String>>,
    optional: Option<Vec<String>>,
    #[serde(default)]
    several: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenMark {
    at: u64,
    hex: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenOption {
    id: String,
    r#type: OptionType,
    label: String,
    default: toml::Value,
    #[serde(default)]
    choices: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum OptionType {
    Switch,
    Choice,
    Text,
    Number,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenFile {
    id: String,
    label: String,
    required: bool,
}

impl Manifest {
    /// Reads the text of a manifest and checks it.
    pub fn read(text: &str) -> Result<Self, ManifestError> {
        let mut table = read_toml(text)?;
        match table.remove("format").and_then(|it| it.as_integer()) {
            Some(format) if format > FORMAT => return Err(ManifestError::NeedsNewer),
            Some(FORMAT) => {}
            _ => return Err(ManifestError::Wrong("`format` is not 1")),
        }
        let written: Written = table.try_into()?;
        require(
            is_id(&written.id, '-') && !is_device(&written.id),
            "`id` is not made of a-z, 0-9 and -, or is a name of Windows",
        )?;
        for text in [&written.name, &written.version] {
            require(is_text(text), "`name` or `version` cannot be shown")?;
        }
        let gives = match written.gives.as_str() {
            GAME => Kind::Game,
            kind if is_kind(kind) => Kind::Other(kind.to_owned()),
            _ => return Err(ManifestError::Wrong("`gives` is not a kind of folder")),
        };
        require(!written.exec.is_empty(), "`exec` names no system")?;
        for command in written.exec.values() {
            let program = command.first().and_then(|it| it.strip_prefix(PLUGIN_DIR));
            require(
                program.is_some_and(is_storable),
                "a program of `exec` is not in the plugin",
            )?;
        }
        for (original, text) in written.translations.values().flatten() {
            require(
                !original.is_empty() && is_text(text),
                "a translation cannot be shown",
            )?;
        }
        let takes = takes(written.takes)?;
        let options = written
            .options
            .into_iter()
            .map(option)
            .collect::<Result<Vec<_>, _>>()?;
        let files: Vec<_> = written
            .files
            .into_iter()
            .map(|file| Asked {
                id: file.id,
                label: file.label,
                required: file.required,
            })
            .collect();
        check_asked(options.iter().map(|it| (&it.id, &it.label)))?;
        check_asked(files.iter().map(|it| (&it.id, &it.label)))?;
        let mut exec = written.exec;
        Ok(Self {
            id: written.id,
            name: written.name,
            version: written.version,
            gives,
            takes,
            options,
            files,
            exec: exec.remove(&format!("{}-{}", consts::OS, consts::ARCH)),
            translations: written.translations,
        })
    }

    /// A text of the manifest in a `language`, such as `fr` or `pt-BR`: that of the
    /// language itself when its region has none, or else the text as it is.
    pub fn translated<'a>(&'a self, text: &'a str, language: &str) -> &'a str {
        let general = language.split('-').next().unwrap_or(language);
        [language, general]
            .iter()
            .find_map(|language| self.translations.get(*language)?.get(text))
            .map_or(text, String::as_str)
    }

    /// The extensions of the player's files that it takes, in lower case.
    pub fn extensions(&self) -> &[String] {
        match &self.takes.input {
            Input::Files { extensions, .. } => extensions,
            Input::Folder(_) => &[],
        }
    }

    /// Whether the plugin is made for the file of the player at `path`.
    pub fn takes_file(&self, path: &Path) -> io::Result<bool> {
        let Input::Files { extensions, marks } = &self.takes.input else {
            return Ok(false);
        };
        let extension = path
            .file_name()
            .and_then(|name| extension_of(&name.to_string_lossy()));
        if !extension.is_some_and(|extension| extensions.contains(&extension)) {
            return Ok(false);
        }
        if marks.is_empty() {
            return Ok(true);
        }
        let mut file = File::open(path)?;
        for mark in marks {
            if mark.is_in(&mut file)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Mark {
    fn is_in(&self, file: &mut File) -> io::Result<bool> {
        let mut found = vec![0; self.bytes.len()];
        file.seek(SeekFrom::Start(self.at))?;
        match file.read_exact(&mut found) {
            Ok(()) => Ok(found == self.bytes),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(error) => Err(error),
        }
    }
}

impl Shape {
    /// What `files`, the paths of all the files of a folder, lack or have too many of, or
    /// `None` when they fit.
    pub fn misfit<'a>(&'a self, files: &[&'a str]) -> Option<Misfit<'a>> {
        let lacks = |pattern: &&String| !files.iter().any(|file| matches(pattern, file));
        if let Some(pattern) = self.required.iter().find(lacks) {
            return Some(Misfit::Lacks(pattern));
        }
        let is_known = |file: &str| {
            let mut patterns = self.required.iter().chain(&self.optional);
            patterns.any(|pattern| matches(pattern, file))
        };
        files
            .iter()
            .find(|file| !is_known(file))
            .map(|file| Misfit::Unknown(file))
    }
}

/// How a folder is not of its kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Misfit<'a> {
    Lacks(&'a str),
    Unknown(&'a str),
}

fn takes(written: WrittenTakes) -> Result<Takes, ManifestError> {
    let input = match (written.files, written.folder) {
        (Some(extensions), None) => {
            require(
                written.required.is_none() && written.optional.is_none(),
                "`required` and `optional` describe a folder",
            )?;
            let is_extension = |text: &String| {
                !text.is_empty() && extension_of(&format!("a.{text}")).as_ref() == Some(text)
            };
            require(
                !extensions.is_empty() && extensions.iter().all(is_extension),
                "`files` is not a list of extensions in lower case, without the dot",
            )?;
            let marks = written.marks.iter().map(mark).collect::<Option<_>>();
            Input::Files {
                extensions,
                marks: marks.ok_or(ManifestError::Wrong("`hex` is not 1 to 32 bytes"))?,
            }
        }
        (None, Some(kind)) => {
            require(is_kind(&kind), "`folder` is not a kind that starts with x-")?;
            require(written.marks.is_empty(), "`marks` are those of files")?;
            let required = written.required.unwrap_or_default();
            let optional = written.optional.unwrap_or_default();
            let is_pattern = |text: &String| is_storable(text.strip_suffix('/').unwrap_or(text));
            require(
                required.iter().chain(&optional).all(is_pattern),
                "a path of `required` or `optional` is not one",
            )?;
            Input::Folder(Shape {
                kind,
                required,
                optional,
            })
        }
        _ => {
            return Err(ManifestError::Wrong(
                "`takes` has neither `files` nor `folder`, or both",
            ));
        }
    };
    Ok(Takes {
        input,
        several: written.several,
    })
}

fn mark(written: &WrittenMark) -> Option<Mark> {
    let (pairs, rest) = written.hex.as_bytes().as_chunks::<2>();
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let bytes = pairs
        .iter()
        .map(|[high, low]| u8::try_from(digit(*high)? << 4 | digit(*low)?).ok())
        .collect::<Option<Vec<_>>>()?;
    (rest.is_empty() && (1..=MARK_LIMIT).contains(&bytes.len())).then_some(Mark {
        at: written.at,
        bytes,
    })
}

fn option(written: WrittenOption) -> Result<PluginOption, ManifestError> {
    let default = match (written.r#type, written.default) {
        (OptionType::Switch, toml::Value::Boolean(on)) => Value::Switch(on),
        (OptionType::Choice | OptionType::Text, toml::Value::String(text)) => Value::Text(text),
        (OptionType::Number, toml::Value::Float(number)) => Value::Number(number),
        (OptionType::Number, toml::Value::Integer(number)) => Value::Number(number as f64),
        _ => return Err(ManifestError::Wrong("a `default` is not of its type")),
    };
    require(
        (written.r#type == OptionType::Choice) != written.choices.is_empty(),
        "`choices` are those of a choice, which needs some",
    )?;
    require(
        written.choices.iter().all(|choice| is_text(choice)),
        "one of the `choices` cannot be shown",
    )?;
    let option = PluginOption {
        id: written.id,
        label: written.label,
        default,
        choices: written.choices,
    };
    require(
        option.takes(&option.default),
        "a `default` is not a value of its option",
    )?;
    Ok(option)
}

/// Checks the ids and the labels of the options, or of the files.
fn check_asked<'a>(
    asked: impl Iterator<Item = (&'a String, &'a String)>,
) -> Result<(), ManifestError> {
    let mut ids = HashSet::new();
    for (id, label) in asked {
        require(
            is_id(id, '_') && ids.insert(id),
            "the `id` of an option or a file is used twice, or not made of a-z, 0-9 and _",
        )?;
        require(is_text(label), "a `label` cannot be shown")?;
    }
    Ok(())
}

fn require(holds: bool, otherwise: &'static str) -> Result<(), ManifestError> {
    holds.then_some(()).ok_or(ManifestError::Wrong(otherwise))
}

fn is_id(text: &str, separator: char) -> bool {
    (1..=ID_LIMIT).contains(&text.len())
        && text
            .chars()
            .all(|c| matches!(c, 'a'..='z' | '0'..='9') || c == separator)
}

fn is_kind(text: &str) -> bool {
    text.strip_prefix(KIND_PREFIX)
        .is_some_and(|name| is_id(name, '-'))
}

fn is_text(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= TEXT_LIMIT
        && !text.contains(|c: char| c.is_control() || is_bidi_format(c))
}

/// Whether the path `file` is one of those that `pattern` stands for.
fn matches(pattern: &str, file: &str) -> bool {
    let mut names = file.split('/');
    let (pattern, holds_all) = match pattern.strip_suffix('/') {
        Some(folder) => (folder, true),
        None => (pattern, false),
    };
    pattern
        .split('/')
        .all(|pattern| names.next().is_some_and(|name| is_like(pattern, name)))
        && names.next().is_some() == holds_all
}

/// Whether a name is like a pattern where `*` stands for any part of it.
fn is_like(pattern: &str, name: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(mut name) = name.strip_prefix(start) else {
        return false;
    };
    let mut parts: Vec<_> = rest.split('*').collect();
    let end = parts.pop().unwrap_or_default();
    for part in parts {
        let Some(at) = name.find(part) else {
            return false;
        };
        name = &name[at + part.len()..];
    }
    name.ends_with(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: &str = r#"
        format = 1
        id = "zip-game"
        name = "Zip archives"
        version = "1.0.0"
        gives = "x-example"

        [takes]
        files = ["zip", "iso"]
        several = true

        [[takes.marks]]
        at = 2
        hex = "504b"

        [[options]]
        id = "size"
        type = "choice"
        label = "Size of the pictures"
        choices = ["small", "large"]
        default = "small"

        [[options]]
        id = "count"
        type = "number"
        label = "How many"
        default = 3

        [[files]]
        id = "left_out"
        label = "List of the names to leave out"
        required = false

        [exec]
        linux-x86_64 = ["{plugin_dir}/bin/plugin", "--fast"]

        [translations.fr]
        "Zip archives" = "Archives Zip"
    "#;

    #[test]
    fn a_whole_manifest_is_read() -> Result<(), ManifestError> {
        let manifest = Manifest::read(WHOLE)?;
        assert_eq!(manifest.gives, Kind::Other("x-example".into()));
        assert!(manifest.takes.several);
        assert_eq!(manifest.options[0].default, Value::Text("small".into()));
        assert_eq!(manifest.options[1].default, Value::Number(3.0));
        assert!(!manifest.options[0].takes(&Value::Text("huge".into())));
        assert!(!manifest.options[1].takes(&Value::Switch(true)));
        for (language, name) in [
            ("fr", "Archives Zip"),
            ("fr-CA", "Archives Zip"),
            ("de", "Zip archives"),
        ] {
            assert_eq!(manifest.translated(&manifest.name, language), name);
        }
        Ok(())
    }

    #[test]
    fn a_wrong_manifest_is_refused() {
        for (right, wrong) in [
            ("format = 1", "format = 0"),
            ("id = \"zip-game\"", "id = \"Zip\""),
            ("several = true", "severall = true"),
            ("\"x-example\"", "\"example\""),
            ("[\"zip\", \"iso\"]", "[\".zip\"]"),
            ("[\"zip\", \"iso\"]", "[\"ZIP\"]"),
            ("[\"zip\", \"iso\"]", "[]"),
            ("files = [", "folder = \"x-a\"\nfiles = ["),
            ("\"504b\"", "\"504\""),
            ("\"504b\"", "\"\""),
            ("\"504b\"", "\"xy\""),
            ("default = \"small\"", "default = \"huge\""),
            ("default = 3", "default = \"3\""),
            ("default = 3", "default = nan"),
            ("type = \"number\"", "type = \"choice\""),
            ("id = \"count\"", "id = \"size\""),
            ("{plugin_dir}/bin/plugin", "/bin/sh"),
            ("{plugin_dir}/bin/plugin", "{plugin_dir}/../sh"),
            ("\"Archives Zip\"", "\"\""),
            ("required = false", ""),
        ] {
            let text = WHOLE.replacen(right, wrong, 1);
            assert_ne!(text, WHOLE, "{right}");
            assert!(Manifest::read(&text).is_err(), "{wrong}");
        }
        let newer = WHOLE.replace("format = 1", "format = 2\nmore = 1");
        assert!(matches!(
            Manifest::read(&newer),
            Err(ManifestError::NeedsNewer)
        ));
    }

    #[test]
    fn a_mark_tells_files_of_one_extension_apart() -> Result<(), Box<dyn std::error::Error>> {
        let manifest = Manifest::read(WHOLE)?;
        let folder = tempfile::tempdir()?;
        for (name, content, is_taken) in [
            ("a.zip", &b"..PK"[..], true),
            ("a.ISO", b"..PK..", true),
            ("b.iso", b"PK..", false),
            ("c.iso", b"..P", false),
            ("a.bin", b"..PK", false),
        ] {
            let path = folder.path().join(name);
            std::fs::write(&path, content)?;
            assert_eq!(manifest.takes_file(&path)?, is_taken, "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_folder_has_what_its_shape_says_and_nothing_else() {
        let paths = |paths: &[&str]| paths.iter().map(|&path| path.to_owned()).collect();
        let shape = Shape {
            kind: "x-example".into(),
            required: paths(&["program/main", "*.bin"]),
            optional: paths(&["program/extra*", "languages/*/text.bin", "extras/"]),
        };
        let whole = ["program/main", "data.bin"];
        assert_eq!(shape.misfit(&whole), None);
        assert_eq!(shape.misfit(&whole[..1]), Some(Misfit::Lacks("*.bin")));
        for (file, is_known) in [
            ("program/extra", true),
            ("program/extra1", true),
            ("program/other", false),
            ("languages/fr/text.bin", true),
            ("languages/text.bin", false),
            ("languages/fr/more/text.bin", false),
            ("extras/a", true),
            ("extras/a/b", true),
            ("extras", false),
            ("more.bin", true),
            ("readme", false),
        ] {
            let misfit = shape.misfit(&[whole[0], whole[1], file]);
            let expected = (!is_known).then_some(Misfit::Unknown(file));
            assert_eq!(misfit, expected, "{file}");
        }
    }

    #[test]
    fn a_star_stands_for_any_part_of_a_name() {
        for (pattern, name, is_like_it) in [
            ("a*c*e", "abcde", true),
            ("a*c*e", "ace", true),
            ("a*c*e", "ae", false),
            ("a*a", "a", false),
            ("*", "", true),
            ("*.bin", "a.bin.bak", false),
            ("**b", "ab", true),
        ] {
            assert_eq!(is_like(pattern, name), is_like_it, "{pattern} {name}");
        }
    }
}
