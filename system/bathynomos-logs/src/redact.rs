//! Takes what tells of a person or of one console out of the logs
//! ([ADR 0112](../../../docs/adr/0112-the-logs-by-a-phone.md)).
//!
//! What is taken out leaves a placeholder, the same one everywhere, so that a reader can
//! follow one network or one file without knowing it. In doubt, a text is taken out: a name
//! that a program quotes looks like any other quoted word.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::ops::Range;

use aho_corasick::{AhoCorasick, MatchKind};
use anyhow::Context as _;
use regex::{Captures, Regex};

/// A shorter name would be found in what is not it.
const SHORTEST_NAME: usize = 3;

/// With an IPv4 address at its end.
const LONGEST_IPV6: usize = 45;

/// How BlueZ ends the name of the buttons of headphones, after that of the headphones.
const AVRCP: &str = " (AVRCP)";

/// The places that hold what the player brought, or that are named after it. `/content` and
/// those of `/run/bathynomos` are how a program in its sandbox sees them. Any other path is
/// one of the system, of the kernel's devices or of the service manager.
const PLAYER_PLACES: &str = r"/(?:home|root|mnt|media|games|content|run/media|run/bathynomos-installer|run/bathynomos/(?:drives|files|home|program)|tmp|var/tmp|etc/NetworkManager/system-connections|var/lib/bathynomos)(?:/|$)|/dev/disk/by-|/usr/share/zoneinfo/";

/// What a program says after the path of a file, when it says what is wrong with it. Anything
/// else there may be the rest of its name.
const REASONS: &str = r"(?i): (?:no such |not found|permission denied|operation not permitted|input/output error|is a directory|not a directory|directory not empty|file exists|file name too long|no space left|disk quota exceeded|read-only file system|invalid (?:argument|data|input)|unsupported (?:file|format)|structure needs cleaning|stale file handle|timed out|too many open files|unexpected end of file|failed to fill whole buffer|failed to |corrupt|truncated)";

/// The states and the settings that programs quote. A quoted text made of anything else may
/// be a name.
const PLAIN_WORDS: [&str; 62] = [
    "0",
    "1",
    "2",
    "CCMP",
    "FT-EAP",
    "FT-PSK",
    "FT-SAE",
    "GCMP-256",
    "NONE",
    "OPEN",
    "RSN",
    "SAE",
    "TKIP",
    "WPA",
    "WPA-EAP",
    "WPA-EAP-SHA256",
    "WPA-NONE",
    "WPA-PSK",
    "WPA-PSK-SHA256",
    "WPA2",
    "activated",
    "activating",
    "assume",
    "auth_alg",
    "auto",
    "carrier-changed",
    "config",
    "deactivating",
    "dependency-failed",
    "device-removed",
    "disconnected",
    "eth0",
    "external",
    "failed",
    "false",
    "full",
    "ieee80211w",
    "ip-check",
    "ip-config",
    "key_mgmt",
    "managed",
    "need-auth",
    "new-activation",
    "no",
    "no-secrets",
    "none",
    "now-managed",
    "prepare",
    "psk",
    "removed",
    "scan_ssid",
    "ssid",
    "ssid-not-found",
    "supplicant-disconnect",
    "supplicant-failed",
    "supplicant-timeout",
    "true",
    "unavailable",
    "unmanaged",
    "user-requested",
    "wlan0",
    "yes",
];

/// The kinds of what is taken out, as the placeholders name them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Name,
    Path,
    Server,
    Email,
    Secret,
    Serial,
    HardwareAddress,
    IpAddress,
    Id,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Path => "path",
            Self::Server => "server",
            Self::Email => "email",
            Self::Secret => "secret",
            Self::Serial => "serial",
            Self::HardwareAddress => "hardware-address",
            Self::IpAddress => "ip-address",
            Self::Id => "id",
        }
    }
}

/// What has been taken out so far, by its kind and its text.
#[derive(Default)]
struct Placeholders {
    numbers: HashMap<(Kind, String), usize>,
    counts: HashMap<Kind, usize>,
}

impl Placeholders {
    fn of(&mut self, kind: Kind, text: &str) -> String {
        let count = self.counts.entry(kind).or_default();
        let number = self
            .numbers
            .entry((kind, text.to_owned()))
            .or_insert_with(|| {
                *count += 1;
                *count
            });
        format!("<{}-{number}>", kind.label())
    }
}

/// Where a text comes from, which says what its quotes hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// The kernel and the service manager, which quote nothing that a person wrote.
    System,
    /// The services that join networks: what they quote is looked for everywhere else.
    Network,
    Program,
}

pub struct Redactor {
    url: Regex,
    email: Regex,
    path: Regex,
    player_places: Regex,
    reason: Regex,
    windows_path: Regex,
    unit_of_path: Regex,
    secret: Regex,
    serial: Regex,
    hardware_address: Regex,
    bare_hardware_address: Regex,
    interface: Regex,
    /// Where an IPv6 address may be, with what touches it.
    ipv6: Regex,
    ipv4: Regex,
    uuid: Regex,
    long_id: Regex,
    /// The model of a device, as the kernel looks for its driver.
    model: Regex,
    local_host: Regex,
    bluetooth: Regex,
    virtual_input: Regex,
    buttons: Regex,
    names: Vec<String>,
    any_name: Option<AhoCorasick>,
    placeholders: Placeholders,
}

impl Redactor {
    /// Takes out `names` wherever they are, with all that looks like something to take out.
    pub fn new(names: &[String]) -> anyhow::Result<Self> {
        let mut redactor = Self {
            url: Regex::new(r#"\b([A-Za-z][A-Za-z0-9+.-]*)://[^\s'"`<>)\]]+"#)?,
            email: Regex::new(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+")?,
            path: Regex::new(r#"(?:^|[\s'"`=(\[:,;<>{|@~])(/[^\s/'"`:,()\[\]][^\s'"`]*)"#)?,
            player_places: Regex::new(PLAYER_PLACES)?,
            reason: Regex::new(REASONS)?,
            windows_path: Regex::new(r#"\b[A-Za-z]:\\[^"\n]*"#)?,
            // The service manager names the unit of a mount after its path.
            unit_of_path: Regex::new(
                r"\b(?:run-media|run-bathynomos-drives|var-lib-bathynomos|home|dev-disk-by)-[^\s']+",
            )?,
            secret: Regex::new(
                r#"(?i)\b(token|password|passphrase|psk|secret|passkey|cookie|authorization|api[_-]?key)(["']?\s*[=:]\s*["']?)((?:(?:bearer|basic)\s+)?[^\s"',;]+)"#,
            )?,
            // It may have spaces: one that is not quoted takes the rest of its line.
            serial: Regex::new(
                r#"(?i)\b(serial(?:[ _-]?(?:number|no))?["']?[ \t]*[=:][ \t]*)(?:(")([^"\n]+)|(')([^'\n]+)|()([^\s"'][^\n]*))"#,
            )?,
            hardware_address: Regex::new(
                r"[0-9A-Fa-f]{2}(?:(?::[0-9A-Fa-f]{2}){5,}|(?:-[0-9A-Fa-f]{2}){5,}|(?:_[0-9A-Fa-f]{2}){5,})",
            )?,
            bare_hardware_address: Regex::new(
                r"(?i)\b((?:mac|hwaddr|bssid|addr|address)[=: ]+)?([0-9a-f]{12})\b",
            )?,
            interface: Regex::new(r"\b(enx|wlx|wwx)([0-9a-f]{12})\b")?,
            ipv6: Regex::new(r"[0-9A-Fa-f]*:[0-9A-Fa-f]*:[0-9A-Fa-f:.]*")?,
            ipv4: Regex::new(r"\d{1,3}(?:\.\d{1,3}){3}")?,
            uuid: Regex::new(r"[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}")?,
            long_id: Regex::new(r"[0-9A-Za-z_-]{32,}")?,
            model: Regex::new("^v(?:[0-9A-F]{4}){1,2}[dp][0-9A-F]{4}")?,
            local_host: Regex::new(
                r"\b[\w-]+(?:\.[\w-]+)*\.(?:local|lan|home|internal|box|arpa)\b",
            )?,
            // What a Bluetooth device calls itself, which its owner may have chosen.
            bluetooth: Regex::new(
                r"(?m)(input: )(.+?)( as /devices/(?:virtual/misc/uhid/|\S*/bluetooth/))|(input: )(.+?)( \(AVRCP\) as /devices/)|(BLUETOOTH HID [^\[\n]+\[)(.+)(\] on )",
            )?,
            // One that a program makes, for another device whose name it may have.
            virtual_input: Regex::new(r"(?m)(input: )(.+)( as /devices/virtual/)")?,
            // logind says only the name of the device. That of one with a cable is also in
            // what the kernel says of it.
            buttons: Regex::new(r"(?m)(Watching system buttons on \S+ \()(.+)(\))")?,
            names: Vec::new(),
            any_name: None,
            placeholders: Placeholders::default(),
        };
        redactor.learn(names.iter().map(String::as_str))?;
        Ok(redactor)
    }

    /// Learns the names that the devices of Bluetooth gave the kernel in `texts`.
    pub fn learn_devices<'a>(
        &mut self,
        texts: impl IntoIterator<Item = &'a str>,
    ) -> anyhow::Result<()> {
        let mut names = Vec::new();
        for text in texts {
            for found in self.bluetooth.captures_iter(text) {
                let name = [2, 5, 8].into_iter().find_map(|group| found.get(group));
                names.extend(name.map(|name| name.as_str().to_owned()));
            }
        }
        self.learn(names.iter().map(String::as_str))
    }

    /// Learns the names that the services of the network quote in `texts`.
    pub fn learn_quoted<'a>(
        &mut self,
        texts: impl IntoIterator<Item = &'a str>,
    ) -> anyhow::Result<()> {
        let mut names = Vec::new();
        for text in texts {
            in_quotes(text, |quoted| {
                if !is_plain(quoted) {
                    names.push(quoted.to_owned());
                }
                None
            });
        }
        self.learn(names.iter().map(String::as_str))
    }

    fn learn<'a>(&mut self, names: impl Iterator<Item = &'a str>) -> anyhow::Result<()> {
        self.names.extend(
            names
                .map(str::trim)
                .filter(|name| name.chars().count() >= SHORTEST_NAME)
                .map(str::to_owned),
        );
        self.names.sort();
        self.names.dedup();
        let any = AhoCorasick::builder()
            .match_kind(MatchKind::Standard)
            .build(&self.names)
            .context("too many names")?;
        self.any_name = Some(any);
        Ok(())
    }

    /// The whole of `name`, which a program gives as the name of something.
    pub fn name(&mut self, name: &str) -> String {
        self.placeholders.of(Kind::Name, name)
    }

    /// Where `text` has addresses and identifiers, of which a name may be a part: the year in
    /// a title is also four digits of an address.
    fn addresses(&self, text: &str) -> Vec<Range<usize>> {
        let patterns = [&self.uuid, &self.hardware_address, &self.ipv4];
        let found = patterns
            .into_iter()
            .flat_map(|pattern| pattern.find_iter(text));
        let ids = self.long_id.find_iter(text);
        let found = found.chain(ids.filter(|id| is_id(id.as_str())));
        let ipv6 = find_ipv6(&self.ipv6, text).into_iter();
        found
            .map(|found| found.range())
            .chain(ipv6.map(|(range, _)| range))
            .collect()
    }

    /// `text` without what tells of a person or of one console.
    pub fn clean(&mut self, text: &str, source: Source) -> String {
        let addresses = self.addresses(text);
        let known = &mut self.placeholders;
        let mut text = text.to_owned();
        if let Some(names) = &self.any_name {
            let found = find_names(names, &text, &addresses);
            text = replace_words(found.into_iter(), &text, |name| {
                Some(known.of(Kind::Name, name))
            });
        }
        let cleaned = self.bluetooth.replace_all(&text, |found: &Captures<'_>| {
            let part = |number: usize| {
                let mut parts = [number, number + 3, number + 6].into_iter();
                let part = parts.find_map(|group| found.get(group));
                part.map_or("", |part| part.as_str())
            };
            let name = name_in(known, part(2));
            format!("{}{name}{}", part(1), part(3))
        });
        let mut text = cleaned.into_owned();
        for named in [&self.virtual_input, &self.buttons] {
            let cleaned = named.replace_all(&text, |found: &Captures<'_>| {
                format!("{}{}{}", &found[1], name_in(known, &found[2]), &found[3])
            });
            text = cleaned.into_owned();
        }
        let cleaned = self.url.replace_all(&text, |found: &Captures<'_>| {
            let address = known.of(Kind::Server, &found[0]);
            format!("{}://{address}", &found[1])
        });
        let cleaned = self.secret.replace_all(&cleaned, |found: &Captures<'_>| {
            format!(
                "{}{}{}",
                &found[1],
                &found[2],
                known.of(Kind::Secret, &found[3])
            )
        });
        let cleaned = self.serial.replace_all(&cleaned, |found: &Captures<'_>| {
            let (all, [what, quote, serial]) = found.extract();
            // The kernel names its drivers of serial ports so.
            if what == "Serial: " && is_driver(serial) {
                return all.to_owned();
            }
            format!("{what}{quote}{}", known.of(Kind::Serial, serial.trim_end()))
        });
        text = replace_paths(
            &self.path,
            |path| self.player_places.is_match(path),
            |path| match source {
                // They name few files of the player, and always say something after a path.
                Source::System => path.find(": "),
                _ => self.reason.find(path).map(|found| found.start()),
            },
            &cleaned,
            |path| known.of(Kind::Path, path),
        );
        for (pattern, kind) in [
            (&self.windows_path, Kind::Path),
            (&self.unit_of_path, Kind::Path),
            (&self.email, Kind::Email),
        ] {
            let cleaned =
                pattern.replace_all(&text, |found: &Captures<'_>| known.of(kind, &found[0]));
            text = cleaned.into_owned();
        }
        text = replace_found(&self.hardware_address, &text, |address| {
            let digits = address.replace([':', '-', '_'], "").to_ascii_lowercase();
            Some(known.of(Kind::HardwareAddress, &digits))
        });
        let cleaned = self.interface.replace_all(&text, |found: &Captures<'_>| {
            format!(
                "{}{}",
                &found[1],
                known.of(Kind::HardwareAddress, &found[2])
            )
        });
        text = replace_ipv6(&self.ipv6, &cleaned, |address| {
            known.of(Kind::IpAddress, &address.to_string())
        });
        text = replace_found(&self.ipv4, &text, |found| {
            let address: Ipv4Addr = found.parse().ok()?;
            (!address.is_unspecified() && !address.is_loopback() && !address.is_broadcast())
                .then(|| known.of(Kind::IpAddress, found))
        });
        text = replace_found(&self.uuid, &text, |found| Some(known.of(Kind::Id, found)));
        text = replace_found(&self.long_id, &text, |found| {
            (is_id(found) && !self.model.is_match(found)).then(|| known.of(Kind::Id, found))
        });
        let cleaned = self
            .bare_hardware_address
            .replace_all(&text, |found: &Captures<'_>| {
                let (what, address) = (found.get(1), found[2].to_ascii_lowercase());
                let is_number = address.bytes().all(|digit| digit.is_ascii_digit());
                match what {
                    None if is_number => found[0].to_owned(),
                    what => format!(
                        "{}{}",
                        what.map_or("", |what| what.as_str()),
                        known.of(Kind::HardwareAddress, &address)
                    ),
                }
            });
        text = cleaned.into_owned();
        text = replace_found(&self.local_host, &text, |found| {
            Some(known.of(Kind::Server, found))
        });
        if source == Source::System {
            return text;
        }
        in_quotes(&text, |quoted| {
            (!is_plain(quoted) && !is_placeholder(quoted)).then(|| known.of(Kind::Name, quoted))
        })
    }
}

/// Whether `text` names a driver, as in "8250/16550 driver, 32 ports".
fn is_driver(text: &str) -> bool {
    let words = text.split_whitespace();
    words
        .map(|word| word.trim_end_matches(','))
        .any(|word| word == "driver")
}

fn is_plain(quoted: &str) -> bool {
    quoted
        .split_whitespace()
        .all(|word| PLAIN_WORDS.contains(&word))
}

fn is_placeholder(text: &str) -> bool {
    text.strip_prefix('<')
        .and_then(|text| text.strip_suffix('>'))
        .is_some_and(|inside| !inside.contains(['<', '>']))
}

/// Whether a long word looks drawn or computed, unlike the name of a function or of a unit.
fn is_id(word: &str) -> bool {
    let digits = word.bytes().filter(u8::is_ascii_digit).count();
    let letters = word.bytes().filter(u8::is_ascii_alphabetic).count();
    !word.starts_with('_') && letters > 0 && digits * 10 >= word.len()
}

/// `name` with a placeholder, unless it was looked for and found before. What BlueZ adds to
/// it stays.
fn name_in(known: &mut Placeholders, name: &str) -> String {
    let (name, added) = match name.strip_suffix(AVRCP) {
        Some(name) => (name, AVRCP),
        None => (name, ""),
    };
    if is_placeholder(name) {
        format!("{name}{added}")
    } else {
        format!("{}{added}", known.of(Kind::Name, name))
    }
}

/// Where `text` has the `names` that are whole and not a part of `addresses`, the longest
/// one where several begin.
fn find_names(names: &AhoCorasick, text: &str, addresses: &[Range<usize>]) -> Vec<Range<usize>> {
    let is_part = |found: &Range<usize>| {
        addresses.iter().any(|address| {
            address.start <= found.start && found.end <= address.end && address != found
        })
    };
    let mut found: Vec<_> = names
        .find_overlapping_iter(text)
        .map(|found| found.range())
        .filter(|found| is_whole(text, found) && !is_part(found))
        .collect();
    found.sort_by_key(|found| (found.start, Reverse(found.end)));
    let mut end = 0;
    found.retain(|found| {
        let is_free = found.start >= end;
        if is_free {
            end = found.end;
        }
        is_free
    });
    found
}

fn replace_found(
    pattern: &Regex,
    text: &str,
    replacement: impl FnMut(&str) -> Option<String>,
) -> String {
    let found = pattern.find_iter(text).map(|found| found.range());
    replace_words(found, text, replacement)
}

/// Replaces the parts of `text` that are `found`, except in the middle of a word.
fn replace_words(
    found: impl Iterator<Item = Range<usize>>,
    text: &str,
    mut replacement: impl FnMut(&str) -> Option<String>,
) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut copied = 0;
    for found in found {
        if !is_whole(text, &found) {
            continue;
        }
        if let Some(new) = replacement(&text[found.clone()]) {
            replaced.push_str(&text[copied..found.start]);
            replaced.push_str(&new);
            copied = found.end;
        }
    }
    replaced.push_str(&text[copied..]);
    replaced
}

/// Whether no letter or digit touches `part` of `text`.
fn is_whole(text: &str, part: &Range<usize>) -> bool {
    let before = text[..part.start].chars().next_back();
    let after = text[part.end..].chars().next();
    ![before, after]
        .into_iter()
        .flatten()
        .any(char::is_alphanumeric)
}

/// Finds the IPv6 addresses in the digits, colons and dots that `pattern` finds: a program
/// may put a colon before an address, or after it.
fn find_ipv6(pattern: &Regex, text: &str) -> Vec<(Range<usize>, Ipv6Addr)> {
    let mut addresses = Vec::new();
    for found in pattern.find_iter(text) {
        let mut start = found.start();
        while start < found.end() {
            let longest = found.end().min(start + LONGEST_IPV6);
            let address = (start + 2..=longest).rev().find_map(|end| {
                let address: Ipv6Addr = text[start..end].parse().ok()?;
                is_whole(text, &(start..end)).then_some((end, address))
            });
            let Some((end, address)) = address else {
                start += 1;
                continue;
            };
            if !address.is_unspecified() && !address.is_loopback() {
                addresses.push((start..end, address));
            }
            start = end;
        }
    }
    addresses
}

fn replace_ipv6(
    pattern: &Regex,
    text: &str,
    mut replacement: impl FnMut(Ipv6Addr) -> String,
) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut copied = 0;
    for (found, address) in find_ipv6(pattern, text) {
        replaced.push_str(&text[copied..found.start]);
        replaced.push_str(&replacement(address));
        copied = found.end;
    }
    replaced.push_str(&text[copied..]);
    replaced
}

/// Replaces the paths that `start` finds the first word of and that are `of_the_player`. The
/// name of a file may have spaces, quotes and colons: a path goes up to the quote that it is
/// in, or else to the `reason` that follows it on its line, or to the end of that line.
fn replace_paths(
    start: &Regex,
    of_the_player: impl Fn(&str) -> bool,
    reason: impl Fn(&str) -> Option<usize>,
    text: &str,
    mut replacement: impl FnMut(&str) -> String,
) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(word) = start.captures(rest).and_then(|found| found.get(1)) {
        let (before, path) = rest.split_at(word.start());
        replaced.push_str(before);
        if !of_the_player(word.as_str()) {
            replaced.push_str(word.as_str());
            rest = &rest[word.end()..];
            continue;
        }
        let end = match before.chars().next_back() {
            Some(quote @ ('"' | '\'' | '`')) => end_of_quote(path, quote),
            _ => {
                let line = path.find('\n').unwrap_or(path.len());
                reason(&path[..line]).unwrap_or(line)
            }
        };
        let (path, after) = path.split_at(end);
        replaced.push_str(&replacement(path));
        rest = after;
    }
    replaced.push_str(rest);
    replaced
}

/// Replaces what is in quotes. An apostrophe in a word opens and closes nothing, and a quote
/// that nothing closes goes on to the end of its line.
fn in_quotes(text: &str, mut replacement: impl FnMut(&str) -> Option<String>) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    while let Some(start) = rest.find(['"', '\'']) {
        let quote = if rest[start..].starts_with('"') {
            '"'
        } else {
            '\''
        };
        let opens = rest[..start]
            .chars()
            .next_back()
            .or(before)
            .is_none_or(|before| !before.is_alphanumeric());
        let (outside, inside) = rest.split_at(start + 1);
        replaced.push_str(outside);
        before = Some(quote);
        rest = inside;
        if opens {
            let end = end_of_quote(inside, quote);
            match replacement(&inside[..end]) {
                Some(new) => replaced.push_str(&new),
                None => replaced.push_str(&inside[..end]),
            }
            rest = &inside[end..];
            if rest.starts_with(quote) {
                replaced.push(quote);
                rest = &rest[1..];
            }
        }
    }
    replaced.push_str(rest);
    replaced
}

fn end_of_quote(inside: &str, quote: char) -> usize {
    let line = inside.find('\n').unwrap_or(inside.len());
    let mut escaped = false;
    for (at, character) in inside[..line].char_indices() {
        let closes =
            character == quote && !escaped && !inside[at + 1..].starts_with(char::is_alphanumeric);
        if closes {
            return at;
        }
        escaped = character == '\\' && !escaped;
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = anyhow::Result<()>;

    fn clean(source: Source, text: &str) -> anyhow::Result<String> {
        Ok(Redactor::new(&[])?.clean(text, source))
    }

    #[test]
    fn a_network_has_one_placeholder_everywhere() -> TestResult {
        let joins = "device (wlan0): Activation: starting connection 'Bob's \"Wi-Fi\" 5G' \
                     (0a1b2c3d-1111-2222-3333-444455556666)";
        let associates = "wlan0: SME: Trying to authenticate with 12:34:56:78:9a:bc \
                          (SSID='Bob's \"Wi-Fi\" 5G' freq=2412 MHz)";
        let mut redactor = Redactor::new(&[])?;
        redactor.learn_quoted([joins, associates])?;
        assert_eq!(
            redactor.clean(joins, Source::Network),
            "device (wlan0): Activation: starting connection '<name-1>' (<id-1>)"
        );
        assert_eq!(
            redactor.clean(associates, Source::Network),
            "wlan0: SME: Trying to authenticate with <hardware-address-1> \
             (SSID='<name-1>' freq=2412 MHz)"
        );
        assert_eq!(
            redactor.clean("joined Bob's \"Wi-Fi\" 5G.", Source::Program),
            "joined <name-1>."
        );
        Ok(())
    }

    #[test]
    fn what_a_service_says_of_its_state_stays() -> TestResult {
        for text in [
            "device (wlan0): state change: config -> need-auth (reason 'none', \
             managed-type: 'full')",
            "Config: added 'key_mgmt' value 'WPA-PSK WPA-PSK-SHA256 FT-PSK SAE'",
            "the game's unit can't start: it isn't there",
        ] {
            assert_eq!(clean(Source::Network, text)?, text);
        }
        Ok(())
    }

    #[test]
    fn the_names_that_the_shell_knows_are_found_without_quotes() -> TestResult {
        let names = ["Al", "Alice", "Alice B"].map(str::to_owned);
        let mut redactor = Redactor::new(&names)?;
        assert_eq!(
            redactor.clean("Alice and Alice B play Alices Al", Source::System),
            "<name-1> and <name-2> play Alices Al"
        );
        Ok(())
    }

    #[test]
    fn files_of_the_player_go_and_those_of_the_system_stay() -> TestResult {
        for (text, cleaned) in [
            (
                "cannot read /run/media/KEY/My Game (Europe).gba: not found",
                "cannot read <path-1>: not found",
            ),
            (
                "opened /tmp/Zelda/My Game.iso: permission denied",
                "opened <path-1>: permission denied",
            ),
            (
                "cannot open \"/var/lib/bathynomos/games/A: B.iso\"",
                "cannot open \"<path-1>\"",
            ),
            (
                "/usr/bin/engine loads /content/My Game, The.gba",
                "/usr/bin/engine loads <path-1>",
            ),
            ("opening Z:\\games\\My Game.exe", "opening <path-1>"),
            ("Mounted run-media-MY\\x20KEY.mount", "Mounted <path-1>"),
            (
                "found /dev/disk/by-id/ata-DISK_S1234 there",
                "found <path-1>",
            ),
            (
                "file:///run/media/KEY/a.zip is gone",
                "file://<server-1> is gone",
            ),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        for text in [
            "cannot read /usr/lib/bathynomos/engines/one.toml: not found",
            "input: Gamepad as /devices/pci0000:00/0000:00:14.0/usb1/input/input3",
            "60/120 frames and/or 30 / 40",
        ] {
            let cleaned = clean(Source::System, text)?;
            assert_eq!(cleaned, text);
        }
        Ok(())
    }

    #[test]
    fn addresses_go_and_what_looks_like_them_stays() -> TestResult {
        for (text, cleaned) in [
            (
                "wlxa0b1c2d3e4f5: link to A0-B1-C2-D3-E4-F5",
                "wlx<hardware-address-1>: link to <hardware-address-1>",
            ),
            (
                "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF: gone",
                "/org/bluez/hci0/dev_<hardware-address-1>: gone",
            ),
            (
                "address 192.168.1.20/24 from 192.168.1.1, fe80::1ff:fe23:4567:890a.",
                "address <ip-address-2>/24 from <ip-address-3>, <ip-address-1>.",
            ),
            (
                "asks https://user:word@example.org/a?key=1 and nas.local",
                "asks https://<server-1> and <server-2>",
            ),
            ("told bob@example.org", "told <email-1>"),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        for text in [
            "usb 0000:00:14.0: at 12:34:56, listens on 127.0.0.1 and ::1",
            "hid 0005:054C:0CE6.0003: version 1.2.3",
            "core::ptr::drop_in_place",
            "alias = \"pci:v00001002d0000163Fsv00001028sd00000123bc03sc00i00\"",
            "alias = \"usb:v1D6Bp0002d0606dc09dsc00dp01ic09isc00ip00in00\"",
        ] {
            assert_eq!(clean(Source::System, text)?, text);
        }
        Ok(())
    }

    #[test]
    fn identities_and_secrets_go() -> TestResult {
        for (text, cleaned) in [
            (
                "usb 1-1: SerialNumber: 4C53-0001",
                "usb 1-1: SerialNumber: <serial-1>",
            ),
            (
                "token=abc, psk: \"word\"",
                "token=<secret-1>, psk: \"<secret-2>\"",
            ),
            ("Authorization: Bearer abc.def", "Authorization: <secret-1>"),
            ("machine 0123456789abcdef0123456789abcdef", "machine <id-1>"),
            (
                "input: Zoe's headphones as /devices/virtual/misc/uhid/0005:054C:0CE6.0003/input",
                "input: <name-1> as /devices/virtual/misc/uhid/0005:054C:0CE6.0003/input",
            ),
            (
                "hid-generic 0005:054C:0CE6.0003: input,hidraw0: BLUETOOTH HID v1.00 Gamepad \
                 [Zoe's pad] on a0:b1:c2:d3:e4:f5",
                "hid-generic 0005:054C:0CE6.0003: input,hidraw0: BLUETOOTH HID v1.00 Gamepad \
                 [<name-1>] on <hardware-address-1>",
            ),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        let symbol = "#3 0x00 _ZN4core3ptr42drop_in_place17h0123456789abcdefE (bathynomos-shell)";
        assert_eq!(clean(Source::System, symbol)?, symbol);
        Ok(())
    }

    #[test]
    fn what_a_device_of_bluetooth_is_called_goes() -> TestResult {
        let pad = "input: Zoe's Pad as /devices/pci0000:00/0000:00:14.0/usb3/3-5/3-5:1.0/\
                   bluetooth/hci0/hci0:11/0005:054C:0CE6.0003/input/input24";
        let sound = "input: Zoe's WH-1000XM4 (AVRCP) as /devices/virtual/input/input23";
        let buttons = "Watching system buttons on /dev/input/event22 (Zoe's WH-1000XM4 (AVRCP))";
        assert_eq!(
            clean(Source::System, pad)?,
            pad.replace("Zoe's Pad", "<name-1>")
        );
        assert_eq!(
            clean(Source::System, sound)?,
            sound.replace("Zoe's WH-1000XM4", "<name-1>")
        );
        assert_eq!(
            clean(Source::Program, buttons)?,
            "Watching system buttons on /dev/input/event22 (<name-1> (AVRCP))"
        );
        assert_eq!(
            clean(
                Source::System,
                "input: Zoe's Pad (virtual) as /devices/virtual/input/input7"
            )?,
            "input: <name-1> as /devices/virtual/input/input7"
        );
        let mut redactor = Redactor::new(&[])?;
        redactor.learn_devices([pad, sound])?;
        assert_eq!(
            redactor.clean("Zoe's Pad and Zoe's WH-1000XM4", Source::Program),
            "<name-1> and <name-2>"
        );
        assert_eq!(
            redactor.clean(sound, Source::System),
            sound.replace("Zoe's WH-1000XM4", "<name-2>")
        );
        assert_eq!(
            clean(
                Source::System,
                "input,hidraw1: BLUETOOTH HID v0.15 Multi-Axis Controller [Zoe Mouse] on hci0"
            )?,
            "input,hidraw1: BLUETOOTH HID v0.15 Multi-Axis Controller [<name-1>] on hci0"
        );
        let wired = "input: Sony DualSense as /devices/pci0000:00/0000:00:14.0/usb1/1-2/input9";
        assert_eq!(redactor.clean(wired, Source::System), wired);
        Ok(())
    }

    #[test]
    fn an_ipv6_address_goes_beside_a_colon() -> TestResult {
        for (text, cleaned) in [
            ("fe80::1: unreachable", "<ip-address-1>: unreachable"),
            ("addr:fe80::1", "addr:<ip-address-1>"),
            (
                "server:2a01:cb00:12:3400::5, [2a01:cb00:12:3400::5]:443",
                "server:<ip-address-1>, [<ip-address-1>]:443",
            ),
            (
                "to 2a01:cb00:1:2:3:4:5:6: no route",
                "to <ip-address-1>: no route",
            ),
            ("via ::ffff:192.168.1.20.", "via <ip-address-1>."),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        Ok(())
    }

    #[test]
    fn a_serial_number_goes_whole() -> TestResult {
        for (text, cleaned) in [
            (
                "usb 1-1: SerialNumber: 4C53 0001 99",
                "usb 1-1: SerialNumber: <serial-1>",
            ),
            (
                "serial=\"4C53 0001\" vendor=one",
                "serial=\"<serial-1>\" vendor=one",
            ),
            ("Serial: AB 12\nnext", "Serial: <serial-1>\nnext"),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        Ok(())
    }

    #[test]
    fn a_path_goes_whole_wherever_it_is() -> TestResult {
        for (text, cleaned) in [
            ("copies </home/zoe/a b>", "copies <<path-1>"),
            ("link->/run/media/KEY/a.iso", "link-><path-1>"),
            (
                "opens /run/media/KEY/Game: The Sequel.iso",
                "opens <path-1>",
            ),
            (
                "/run/media/KEY/Game: The Sequel.iso: No such file or directory (os error 2)",
                "<path-1>: No such file or directory (os error 2)",
            ),
            (
                "opens /run/media/KEY/Zoe's Game.iso\nthen",
                "opens <path-1>\nthen",
            ),
            (
                "opens '/run/media/KEY/Zoe's Game.iso' now",
                "opens '<path-1>' now",
            ),
            ("opens Z:\\games\\Zoe's Game.exe", "opens <path-1>"),
        ] {
            assert_eq!(clean(Source::Program, text)?, cleaned);
        }
        Ok(())
    }

    #[test]
    fn what_the_system_says_of_its_own_paths_stays() -> TestResult {
        for text in [
            "OF: /soc/gpu@1: #cooling-cells missing, error -2",
            "cgroup: /system.slice/inputplumber.service: killed 1 process",
            "/user.slice/user-1000.slice/session.slice failed",
            "cannot read /opt/vc/lib: not found",
            "Serial: 8250/16550 driver, 32 ports",
            "Serial: AMBA PL011 UART driver",
        ] {
            assert_eq!(clean(Source::System, text)?, text);
        }
        for source in [Source::System, Source::Program] {
            assert_eq!(
                clean(source, "/run/media/KEY/My Game.chd: corrupt header")?,
                "<path-1>: corrupt header"
            );
        }
        assert_eq!(
            clean(Source::System, "EXT4-fs: /home/zoe: 3 orphan inodes")?,
            "EXT4-fs: <path-1>: 3 orphan inodes"
        );
        Ok(())
    }

    #[test]
    fn a_name_of_digits_breaks_no_address_and_no_measure() -> TestResult {
        let names = ["1942", "2048", "444455556666"].map(str::to_owned);
        let mut redactor = Redactor::new(&names)?;
        for (text, cleaned) in [
            ("to 2a01:cb00:1942:1::5", "to <ip-address-1>"),
            ("uuid 0a1b2c3d-1942-2048-3333-444455556666", "uuid <id-1>"),
            (
                "policy0=2048/2400 temperatures=cpu=50",
                "policy0=<name-1>/2400 temperatures=cpu=50",
            ),
        ] {
            assert_eq!(redactor.clean(text, Source::Program), cleaned);
        }
        Ok(())
    }

    #[test]
    fn a_shorter_name_is_found_where_a_longer_one_goes_on() -> TestResult {
        let mut redactor = Redactor::new(&["Zoe", "Zoe's Pad"].map(str::to_owned))?;
        assert_eq!(
            redactor.clean("Zoe's Pad2, Zoe's Pad", Source::System),
            "<name-1>'s Pad2, <name-2>"
        );
        Ok(())
    }

    #[test]
    fn a_hardware_address_goes_without_separators() -> TestResult {
        for (text, cleaned) in [
            ("mac=a0b1c2d3e4f5", "mac=<hardware-address-1>"),
            ("mac=001122334455", "mac=<hardware-address-1>"),
            (
                "A0B1C2D3E4F5 is a0:b1:c2:d3:e4:f5",
                "<hardware-address-1> is <hardware-address-1>",
            ),
            (
                "0a1b2c3d-1111-2222-3333-44445555666a at 170000000000",
                "<id-1> at 170000000000",
            ),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        Ok(())
    }

    #[test]
    fn a_large_library_of_titles_is_looked_for() -> TestResult {
        let titles: Vec<_> = (0..20_000)
            .map(|number| format!("The adventures of hero {number}"))
            .collect();
        let mut redactor = Redactor::new(&titles)?;
        assert_eq!(
            redactor.clean("plays The adventures of hero 19999.", Source::System),
            "plays <name-1>."
        );
        Ok(())
    }

    #[test]
    fn a_quote_that_nothing_closes_hides_the_rest_of_its_line() -> TestResult {
        assert_eq!(
            clean(Source::Program, "opens \"My Ga\nand goes on")?,
            "opens \"<name-1>\nand goes on"
        );
        assert_eq!(
            clean(Source::Program, r#"Save("a \" quote", 3)"#)?,
            r#"Save("<name-1>", 3)"#
        );
        Ok(())
    }
}
