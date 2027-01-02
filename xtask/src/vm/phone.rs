//! A phone in the home network of the guest, which takes the logs as the page "Problem report"
//! offers them (docs/adr/0112-the-logs-by-a-phone.md).

use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::json;
use zip::ZipArchive;

use super::qemu::CABLE;
use super::qmp::Qmp;

const PATIENCE: Duration = Duration::from_secs(30);

/// Takes the file that `address`, read off the code, leads to, writes it to `logs`, and checks
/// that it holds the journal without the address of the console. Another word in its place must
/// lead nowhere.
pub fn take_the_logs(qmp: &mut Qmp, address: &str, logs: &Path) -> Result<()> {
    let (host, path) = address
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('/'))
        .with_context(|| format!("the code leads to {address}"))?;
    let console = reach(qmp, host)?;

    let refused = get(console, host, "/AAAAAAAAAAAAAAAAAAAAAA/")?;
    ensure!(
        refused.status == "404" && refused.body.is_empty(),
        "another word gets {} and {} bytes",
        refused.status,
        refused.body.len()
    );
    let page = get(console, host, &format!("/{path}"))?;
    let text = String::from_utf8(page.body).context("the page is not text")?;
    let (_, link) = text.split_once("href=\"").context("the page has no link")?;
    let (name, _) = link.split_once('"').context("its link does not end")?;
    let file = get(console, host, &format!("/{path}{name}"))?;
    for answer in [&page.status, &file.status] {
        ensure!(answer == "200", "the console answers {answer}");
    }
    fs::write(logs, &file.body).with_context(|| format!("failed to write {}", logs.display()))?;
    let (address, _) = host.split_once(':').context("the console has no port")?;
    check(logs, address)
}

/// Opens a port of this machine that leads to `host` in the network of the guest.
fn reach(qmp: &mut Qmp, host: &str) -> Result<u16> {
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port();
    let command = format!("hostfwd_add {CABLE} tcp:127.0.0.1:{port}-{host}");
    let arguments = json!({ "command-line": command });
    let said = qmp.execute("human-monitor-command", Some(arguments))?;
    ensure!(
        said.as_str().is_some_and(str::is_empty),
        "QEMU does not lead to {host}: {said}"
    );
    Ok(port)
}

struct Answer {
    status: String,
    body: Vec<u8>,
}

fn get(port: u16, host: &str, path: &str) -> Result<Answer> {
    let mut link = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    link.set_read_timeout(Some(PATIENCE))?;
    write!(link, "GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n")?;
    let mut answer = Vec::new();
    link.read_to_end(&mut answer)
        .with_context(|| format!("no whole answer for {path}"))?;
    let end = b"\r\n\r\n";
    let head = answer
        .windows(end.len())
        .position(|bytes| bytes == end)
        .context("an answer without a head")?;
    let status = std::str::from_utf8(&answer[..head])?
        .split(' ')
        .nth(1)
        .context("an answer without a status")?
        .to_owned();
    Ok(Answer {
        status,
        body: answer.split_off(head + end.len()),
    })
}

fn check(logs: &Path, address: &str) -> Result<()> {
    let mut archive = ZipArchive::new(File::open(logs)?)?;
    let mut journal = String::new();
    archive
        .by_name("this-start.log")?
        .read_to_string(&mut journal)?;
    for program in [" kernel ", " bathynomos-shell "] {
        ensure!(journal.contains(program), "the logs lack those of{program}");
    }
    for index in 0..archive.len() {
        let mut text = String::new();
        archive.by_index(index)?.read_to_string(&mut text)?;
        ensure!(
            !text.contains(address),
            "the logs hold the address of the console"
        );
    }
    ensure!(
        hides_the_lease(&journal),
        "the logs do not tell that the console was given an address"
    );
    Ok(())
}

/// Whether `journal` has the line by which NetworkManager tells the address that the console
/// was given, without that address.
fn hides_the_lease(journal: &str) -> bool {
    journal.contains("state changed new lease, address=<ip-address-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_address_of_the_console_is_one_that_was_taken_out() {
        let lease = "NetworkManager info: dhcp4 (eth0): state changed new lease, address=";
        assert!(hides_the_lease(&format!("{lease}<ip-address-3>")));
        assert!(!hides_the_lease(&format!("{lease}10.0.2.15")));
        assert!(!hides_the_lease("asks the name server <ip-address-1>"));
    }
}
