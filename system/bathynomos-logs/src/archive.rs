//! The file that the phone takes: what the machine is, and the journal of its last starts.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::path::Path;

use anyhow::Context as _;
use bathynomos_report::facts::Facts;
use jiff::Timestamp;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::journal::{self, Entry};
use crate::redact::{Redactor, Source};

/// The starts that are in the file: a player may restart the console a few times before
/// asking for help.
const STARTS: usize = 5;

/// The room of the text before it is compressed, which a service for messages still takes.
const MAX_TEXT: usize = 8 << 20;

/// The fields of our programs that hold the name of something, which may be the player's.
const NAMES: [&str; 11] = [
    "address", "content", "file", "folder", "from", "label", "name", "path", "title", "url", "zone",
];

/// The field of our programs that tells a game, by the digest of its file. It is the same on
/// every console, and tells the game to whoever has it too.
const GAME: &str = "game";

const LEVELS: [&str; 8] = [
    "emergency",
    "alert",
    "critical",
    "error",
    "warning",
    "notice",
    "info",
    "debug",
];

pub struct Archive {
    pub name: String,
    pub content: Vec<u8>,
}

/// One start, the newest entry first.
struct Start {
    entries: Vec<Entry>,
    /// Whether the oldest entries have no room.
    is_cut: bool,
}

impl Archive {
    /// Reads the console at `root`, and takes `names` out of all that it says.
    pub fn of_the_console(root: &Path, names: &[String]) -> anyhow::Result<Self> {
        let facts = Facts::read(root).without_identities();
        let starts = read_starts()?;
        let version = facts.system.version.as_deref().unwrap_or("unknown");
        Ok(Self {
            name: file_name(version, Timestamp::now()),
            content: pack(&toml::to_string(&facts)?, &starts, names)?,
        })
    }
}

fn read_starts() -> anyhow::Result<Vec<Start>> {
    let mut room = MAX_TEXT;
    let mut starts = Vec::new();
    for start in journal::last_starts(STARTS)? {
        starts.push(Start::take(start.entries()?, &mut room));
    }
    Ok(starts)
}

impl Start {
    /// Takes the entries that have room, the newest first.
    fn take(entries: impl Iterator<Item = Entry>, room: &mut usize) -> Self {
        let mut start = Self {
            entries: Vec::new(),
            is_cut: false,
        };
        for entry in entries {
            let Some(left) = room.checked_sub(entry.size()) else {
                *room = 0;
                start.is_cut = true;
                break;
            };
            *room = left;
            start.entries.push(entry);
        }
        start
    }
}

/// The name of the file, of plain characters.
fn file_name(version: &str, now: Timestamp) -> String {
    let version: String = version
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || ".-_".contains(*character))
        .collect();
    format!("bathynomos-logs-{version}-{}.zip", now.strftime("%Y-%m-%d"))
}

fn pack(machine: &str, starts: &[Start], names: &[String]) -> anyhow::Result<Vec<u8>> {
    let mut redactor = Redactor::new(names)?;
    let messages = |source| {
        let entries = starts.iter().flat_map(|start| &start.entries);
        let entries = entries.filter(move |entry| entry.source == source);
        entries.map(|entry| entry.message.as_str())
    };
    redactor.learn_devices(messages(Source::System))?;
    redactor.learn_quoted(messages(Source::Network))?;
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |name: &str, text: &str| {
        archive.start_file(name, SimpleFileOptions::default())?;
        archive.write_all(text.as_bytes())?;
        anyhow::Ok(())
    };
    add("machine.toml", &redactor.clean(machine, Source::System))?;
    for (number, start) in starts.iter().enumerate() {
        let name = match number {
            0 => "this-start.log".to_owned(),
            1 => "1-start-ago.log".to_owned(),
            number => format!("{number}-starts-ago.log"),
        };
        add(&name, &write(start, &mut redactor)?)?;
    }
    Ok(archive
        .finish()
        .context("cannot end the file")?
        .into_inner())
}

fn is_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|digit| digit.is_ascii_hexdigit())
}

/// The text of a start, in the order in which it happened.
fn write(start: &Start, redactor: &mut Redactor) -> anyhow::Result<String> {
    let mut text = String::new();
    if start.is_cut {
        text.push_str("(what came before is left out)\n");
    }
    for entry in start.entries.iter().rev() {
        let at = Timestamp::from_microsecond(entry.at)?;
        write!(
            text,
            "{at:.3} {:>10}.{:03} {} {}: ",
            entry.since_start / 1_000_000,
            entry.since_start / 1000 % 1000,
            redactor.clean(&entry.program, Source::System),
            LEVELS.get(usize::from(entry.priority)).unwrap_or(&"info"),
        )?;
        let message = redactor.clean(&entry.message, entry.source);
        text.push_str(&message.trim_end().replace('\n', "\n    "));
        for (name, value) in &entry.fields {
            let value = if NAMES.contains(&name.as_str()) {
                redactor.name(value)
            } else if name == GAME && is_digest(value) {
                value.clone()
            } else {
                redactor.clean(value, entry.source)
            };
            write!(text, " {name}={}", value.replace('\n', " "))?;
        }
        text.push('\n');
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use zip::ZipArchive;

    use super::*;

    fn entry(program: &str, source: Source, message: &str) -> Entry {
        Entry {
            at: 1_700_000_000_123_456,
            since_start: 12_345_678,
            source,
            program: program.to_owned(),
            priority: 4,
            message: message.to_owned(),
            fields: Vec::new(),
        }
    }

    fn start(entries: Vec<Entry>) -> Start {
        Start {
            entries,
            is_cut: false,
        }
    }

    #[test]
    fn a_name_is_found_in_every_part_of_the_file() -> anyhow::Result<()> {
        let mut saves = entry(
            "bathynomos-shell",
            Source::Program,
            "cannot save\nat Our home 5G",
        );
        saves.fields = vec![
            ("error".to_owned(), "no room for Zoe".to_owned()),
            ("name".to_owned(), "A game".to_owned()),
        ];
        let joins = entry("NetworkManager", Source::Network, "joins 'Our home 5G'");
        let starts = [start(vec![saves]), start(vec![joins])];
        let content = pack("name = \"Our home 5G\"", &starts, &["Zoe".to_owned()])?;
        let mut archive = ZipArchive::new(Cursor::new(content))?;
        let mut text = |name: &str| {
            let mut text = String::new();
            archive.by_name(name)?.read_to_string(&mut text)?;
            anyhow::Ok(text)
        };
        assert_eq!(text("machine.toml")?, "name = \"<name-1>\"");
        assert_eq!(
            text("this-start.log")?,
            "2023-11-14T22:13:20.123Z         12.345 bathynomos-shell warning: cannot save\n    \
             at <name-1> error=no room for <name-2> name=<name-3>\n"
        );
        assert_eq!(
            text("1-start-ago.log")?,
            "2023-11-14T22:13:20.123Z         12.345 NetworkManager warning: joins '<name-1>'\n"
        );
        Ok(())
    }

    #[test]
    fn a_game_is_told_by_its_digest_and_not_by_its_file() -> anyhow::Result<()> {
        let digest = "0123456789abcdef".repeat(4);
        let mut launched = entry("bathynomos-shell", Source::Program, "game launched");
        launched.fields = vec![("game".to_owned(), digest.clone())];
        let mut starting = entry("bathynomos-emu", Source::Program, "starting");
        starting.fields = vec![
            (
                "content".to_owned(),
                "/content/Game: The Sequel.iso".to_owned(),
            ),
            ("game".to_owned(), "Game: The Sequel".to_owned()),
        ];
        let text = write(
            &start(vec![starting, launched]),
            &mut Redactor::new(&["Game: The Sequel".to_owned()])?,
        )?;
        assert!(text.contains(&format!("game launched game={digest}\n")));
        assert!(text.ends_with("starting content=<name-1> game=<name-2>\n"));
        Ok(())
    }

    #[test]
    fn a_device_of_bluetooth_is_found_where_only_its_name_is() -> anyhow::Result<()> {
        let kernel = entry(
            "kernel",
            Source::System,
            "input: Zoe's Pad as /devices/pci0000:00/usb3/3-5/bluetooth/hci0/hci0:11/input9",
        );
        let other = entry("inputplumber", Source::Program, "Zoe's Pad is there");
        let content = pack("", &[start(vec![other]), start(vec![kernel])], &[])?;
        let mut text = String::new();
        ZipArchive::new(Cursor::new(content))?
            .by_name("this-start.log")?
            .read_to_string(&mut text)?;
        assert!(text.ends_with("<name-1> is there\n"), "{text}");
        Ok(())
    }

    #[test]
    fn the_oldest_entries_are_left_out_first() -> anyhow::Result<()> {
        let entries = || (0..3).map(|number| entry("kernel", Source::System, &number.to_string()));
        let size = entry("kernel", Source::System, "0").size();
        let mut room = 2 * size;
        let cut = Start::take(entries(), &mut room);
        assert_eq!(cut.entries.len(), 2);
        let text = write(&cut, &mut Redactor::new(&[])?)?;
        assert!(text.starts_with("(what came before is left out)\n"));
        assert!(text.ends_with("kernel warning: 0\n"));
        let nothing = Start::take(entries(), &mut room);
        assert!(nothing.is_cut && nothing.entries.is_empty());
        Ok(())
    }

    #[test]
    fn the_name_of_the_file_has_the_version_and_the_day() -> anyhow::Result<()> {
        let now: Timestamp = "2026-12-31T23:59:00Z".parse()?;
        assert_eq!(
            file_name("0.4.1/\"", now),
            "bathynomos-logs-0.4.1-2026-12-31.zip"
        );
        Ok(())
    }
}
