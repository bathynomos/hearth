//! Reads the journal of the last starts of the console, the newest entries first.

use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};

use anyhow::Context as _;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::redact::Source;

const JOURNALCTL: &str = "journalctl";

/// The programs that join networks, by the name that they log under.
const OF_THE_NETWORK: [&str; 2] = ["NetworkManager", "wpa_supplicant"];

/// Our own programs log under names that begin so. Only theirs have fields of their own in
/// the file: the others repeat the message in them, or say more than it does.
const OURS: &str = "bathynomos";

/// What some of them put before the names of these fields.
const PREFIX: &str = "F_";

/// The fields that describe an entry, and not what happened.
const DESCRIPTIONS: [&str; 7] = [
    "CODE_",
    "INVOCATION_ID",
    "MESSAGE",
    "PRIORITY",
    "SYSLOG_",
    "TARGET",
    "TID",
];

/// One start of the console, until it was turned off.
#[derive(Deserialize, Debug)]
pub struct Start {
    boot_id: String,
}

#[derive(PartialEq, Eq, Debug)]
pub struct Entry {
    /// In microseconds since 1970, by a clock that may be wrong until the network sets it.
    pub at: i64,
    /// In microseconds since the start.
    pub since_start: u64,
    pub source: Source,
    pub program: String,
    /// As syslog counts: 3 is an error, 4 a warning.
    pub priority: u8,
    pub message: String,
    /// What our programs say besides their message.
    pub fields: Vec<(String, String)>,
}

/// The last `count` starts, the newest first.
pub fn last_starts(count: usize) -> anyhow::Result<Vec<Start>> {
    let output = Command::new(JOURNALCTL)
        .args(["--list-boots", "--output=json", "--quiet"])
        .stderr(Stdio::inherit())
        .output()
        .context("cannot run journalctl")?;
    anyhow::ensure!(output.status.success(), "journalctl: {}", output.status);
    let mut starts: Vec<Start> =
        serde_json::from_slice(&output.stdout).context("the list of the starts")?;
    starts.reverse();
    starts.truncate(count);
    Ok(starts)
}

/// The entries of one start, the newest first.
pub struct Entries {
    journalctl: Child,
    lines: std::io::Lines<BufReader<std::process::ChildStdout>>,
}

impl Start {
    pub fn entries(&self) -> anyhow::Result<Entries> {
        let mut journalctl = Command::new(JOURNALCTL)
            .arg(format!("--boot={}", self.boot_id))
            .args(["--reverse", "--output=json", "--quiet"])
            .stdout(Stdio::piped())
            .spawn()
            .context("cannot run journalctl")?;
        let output = journalctl.stdout.take().context("no output")?;
        Ok(Entries {
            journalctl,
            lines: BufReader::new(output).lines(),
        })
    }
}

impl Iterator for Entries {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        loop {
            let line = self.lines.next()?.ok()?;
            if let Some(entry) = Entry::read(&line) {
                return Some(entry);
            }
        }
    }
}

impl Drop for Entries {
    fn drop(&mut self) {
        // Fails when it has ended by itself.
        let _ = self.journalctl.kill();
        let _ = self.journalctl.wait();
    }
}

impl Entry {
    /// Reads an entry as journalctl writes it; `None` without a message.
    fn read(line: &str) -> Option<Self> {
        let entry: Map<String, Value> = serde_json::from_str(line).ok()?;
        let field = |name: &str| entry.get(name).and_then(text);
        let number = |name: &str| field(name)?.parse::<u64>().ok();
        let program = field("SYSLOG_IDENTIFIER").or_else(|| field("_COMM"))?;
        let is_of_the_system =
            field("_TRANSPORT")? == "kernel" || field("_PID").is_some_and(|process| process == "1");
        let source = if is_of_the_system {
            Source::System
        } else if OF_THE_NETWORK.contains(&program.as_str()) {
            Source::Network
        } else {
            Source::Program
        };
        let fields = entry
            .iter()
            .filter(|(name, _)| {
                program.starts_with(OURS)
                    && !name.starts_with('_')
                    && !DESCRIPTIONS.iter().any(|start| name.starts_with(start))
            })
            .filter_map(|(name, value)| {
                let name = name.strip_prefix(PREFIX).unwrap_or(name);
                Some((name.to_lowercase(), text(value)?))
            })
            .collect();
        Some(Self {
            at: number("__REALTIME_TIMESTAMP")?.try_into().ok()?,
            since_start: number("__MONOTONIC_TIMESTAMP")?,
            source,
            priority: number("PRIORITY")
                .and_then(|priority| priority.try_into().ok())
                .unwrap_or(6),
            message: field("MESSAGE")?,
            program,
            fields,
        })
    }

    /// Roughly what the entry takes in the file.
    pub fn size(&self) -> usize {
        let fields = self.fields.iter();
        let fields: usize = fields
            .map(|(name, value)| name.len() + value.len() + 2)
            .sum();
        let head = 48;
        head + self.program.len() + self.message.len() + fields
    }
}

/// The text of a field: journalctl writes the bytes of one that is not text, and nothing for
/// one that is very long.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(bytes) => {
            let bytes: Option<Vec<u8>> = bytes
                .iter()
                .map(|byte| byte.as_u64()?.try_into().ok())
                .collect();
            Some(String::from_utf8_lossy(&bytes?).into_owned())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_of_ours_comes_with_its_fields() {
        let line = r#"{"__REALTIME_TIMESTAMP":"1700000000000001","__MONOTONIC_TIMESTAMP":"2000000",
            "_TRANSPORT":"journal","_PID":"812","PRIORITY":"4","SYSLOG_IDENTIFIER":"bathynomos-shell",
            "MESSAGE":"cannot read","CODE_LINE":"12","TARGET":"shell","_MACHINE_ID":"0",
            "ERROR":"not found"}"#;
        assert_eq!(
            Entry::read(line),
            Some(Entry {
                at: 1_700_000_000_000_001,
                since_start: 2_000_000,
                source: Source::Program,
                program: "bathynomos-shell".to_owned(),
                priority: 4,
                message: "cannot read".to_owned(),
                fields: vec![("error".to_owned(), "not found".to_owned())],
            })
        );
    }

    #[test]
    fn an_entry_of_others_has_its_message_alone() {
        let entry = |more: &str| {
            Entry::read(&format!(
                r#"{{"__REALTIME_TIMESTAMP":"1","__MONOTONIC_TIMESTAMP":"1",{more}}}"#
            ))
        };
        let network = entry(
            r#""_TRANSPORT":"syslog","_PID":"9","SYSLOG_IDENTIFIER":"NetworkManager",
               "MESSAGE":[104,105,255],"NM_DEVICE":"wlan0""#,
        );
        assert!(network.is_some_and(|entry| entry.source == Source::Network
            && entry.message == "hi\u{fffd}"
            && entry.fields.is_empty()));
        let kernel = entry(r#""_TRANSPORT":"kernel","SYSLOG_IDENTIFIER":"kernel","MESSAGE":"up""#);
        assert!(kernel.is_some_and(|entry| entry.source == Source::System && entry.priority == 6));
        let too_long = entry(r#""_TRANSPORT":"journal","_COMM":"game","MESSAGE":null"#);
        assert_eq!(too_long, None);
        assert_eq!(Entry::read("-- No entries --"), None);
    }
}
