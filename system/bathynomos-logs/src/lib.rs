//! bathynomos-logs: hands the logs of the console to a phone on the same network
//! ([ADR 0112](../../../docs/adr/0112-the-logs-by-a-phone.md)), and what the shell and the
//! program say to each other.
//!
//! The shell connects to [`SOCKET`] and writes one [`Request`]. The program answers with one
//! [`Answer`]: once the page can be opened, which is there for as long as the connection, or
//! when no phone could open it. A connection that ends before the answer is a failure, which the journal
//! explains.

mod archive;
mod http;
mod journal;
mod network;
mod page;
pub mod program;
mod redact;

use serde::{Deserialize, Serialize};

/// Where the service manager listens for the shell, and starts the program.
pub const SOCKET: &str = "/run/bathynomos-logs";

/// The unit of the program.
pub const UNIT: &str = "bathynomos-logs.service";

/// What the page says, in the language of the console.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Words {
    /// As a web page names it, such as `pt-BR`.
    pub language: String,
    pub title: String,
    pub sentence: String,
    pub button: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Request {
    pub words: Words,
    /// The names that people gave, which the logs must not tell.
    pub names: Vec<String>,
}

impl Request {
    pub fn to_line(&self) -> serde_json::Result<Vec<u8>> {
        let mut line = serde_json::to_vec(self)?;
        line.push(b'\n');
        Ok(line)
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Answer {
    /// The address of the page, which the code holds.
    Opened(String),
    /// The console has no address on a home network.
    NoNetwork,
}
