//! The servers that the listener linked, and who they are there.

use std::fmt;
use std::panic::resume_unwind;
use std::sync::Arc;
use std::thread;

use bathynomos_kit::address::first;
use bathynomos_kit::http;
use bathynomos_kit::jellyfin::{self as kit, Application};
use bathynomos_kit::servers;
use serde::{Deserialize, Serialize};
use tracing::warn;
use ureq::Agent;
use uuid::Uuid;

use super::keys::Keyring;
use super::scoped::Scoped;
use super::{Result, Server, audiobookshelf, jellyfin, subsonic};

/// Never shown, not even in a journal.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(pub String);

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password")
    }
}

/// A server that answered, before anyone signs in.
#[derive(Debug, Clone)]
pub enum Found {
    Jellyfin(kit::Server),
    Subsonic(subsonic::Found),
    Audiobookshelf(audiobookshelf::Found),
}

impl Found {
    /// As its listeners know it.
    pub fn name(&self) -> &str {
        match self {
            Self::Jellyfin(_) => jellyfin::NAME,
            Self::Subsonic(found) => &found.name,
            Self::Audiobookshelf(_) => audiobookshelf::NAME,
        }
    }
}

/// Looks for the servers at an address as the listener types it: a machine often has several.
/// `agent` asks.
pub fn find(typed: &str, agent: &Agent) -> http::Result<Vec<Found>> {
    let device = Uuid::new_v4().to_string();
    // Each takes its time when nothing answers.
    let asked = thread::scope(|scope| {
        let each = [
            scope.spawn(|| {
                let found = kit::Server::at(Application::BATHYNOMOS, typed, &device, agent);
                found.map(Found::Jellyfin)
            }),
            scope.spawn(|| subsonic::at(typed, agent).map(Found::Subsonic)),
            scope.spawn(|| audiobookshelf::at(typed, agent).map(Found::Audiobookshelf)),
        ];
        each.map(|it| it.join().unwrap_or_else(|panic| resume_unwind(panic)))
    });
    let (found, troubles): (Vec<_>, Vec<_>) = asked.into_iter().partition(Result::is_ok);
    if found.is_empty() {
        return first(troubles.into_iter()).map(|found| vec![found]);
    }
    Ok(found.into_iter().flatten().collect())
}

/// A listener who is signed in, to be kept from one run to the next.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// As [`Found::name`].
    pub server: String,
    /// The one that the listener typed.
    pub name: String,
    pub address: String,
    access: Access,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Access {
    Jellyfin(kit::Account),
    Subsonic(subsonic::Account),
    Audiobookshelf(audiobookshelf::Account),
}

impl fmt::Debug for Account {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never what lets them in: this may end up in a journal.
        write!(formatter, "Account({})", self.server)
    }
}

/// The file of who the listener is on their servers.
pub const KEPT: &str = "servers.json";

impl Account {
    /// What it names is in the scope of the [owner](servers::Account::owner). `keys` has
    /// the keys that change.
    pub fn open(&self, keys: &Keyring) -> Arc<dyn Server> {
        let scope = servers::Account::owner(self);
        let agent = keys.agent(&self.address);
        match self.access.clone() {
            Access::Jellyfin(account) => {
                let server = account.server(Application::BATHYNOMOS).through(agent);
                let server = jellyfin::Server::new(server, account.session);
                Arc::new(Scoped::new(server, scope))
            }
            Access::Subsonic(account) => {
                Arc::new(Scoped::new(subsonic::Server::new(account, agent), scope))
            }
            Access::Audiobookshelf(account) => {
                let key = keys.key(&scope, &account.grant);
                let server = audiobookshelf::Server::new(account.address, key, agent);
                Arc::new(Scoped::new(server, scope))
            }
        }
    }

    /// The listener has just signed in: from now on, the keys of this account are those
    /// of its owner.
    pub fn adopt(&self, keys: &Keyring) {
        if let Access::Audiobookshelf(account) = &self.access {
            keys.adopt(&servers::Account::owner(self), &account.grant);
        }
    }

    /// Forgets the keys of this account, which is of no use any more. The server is told by
    /// what this gives.
    pub fn sign_out(self, keys: &Keyring) -> impl FnOnce() -> Result<()> + Send + 'static {
        let agent = keys.agent(&self.address);
        let mut key = None;
        if let Access::Audiobookshelf(account) = &self.access {
            let owner = servers::Account::owner(&self);
            key = Some(keys.key(&owner, &account.grant));
            if let Err(error) = keys.remove(&owner, &account.grant) {
                warn!(%error, "the key of a server is left on this device");
            }
        }
        move || {
            match (self.access, key) {
                (Access::Jellyfin(account), _) => {
                    let server = account.server(Application::BATHYNOMOS).through(agent);
                    server.sign_out(&account.session)?;
                }
                (Access::Audiobookshelf(account), Some(key)) => {
                    audiobookshelf::Server::new(account.address, key, agent).sign_out()?;
                }
                (Access::Subsonic(_) | Access::Audiobookshelf(_), _) => {}
            }
            Ok(())
        }
    }
}

impl From<kit::Account> for Account {
    /// One who signed in for something else than music is known there too.
    fn from(account: kit::Account) -> Self {
        Self {
            server: jellyfin::NAME.to_owned(),
            name: account.session.name.clone(),
            address: account.address().to_owned(),
            access: Access::Jellyfin(account),
        }
    }
}

impl servers::Account for Account {
    fn owner(&self) -> String {
        let listener = match &self.access {
            // It does not change with the address of the server.
            Access::Jellyfin(account) => account.session.viewer.clone(),
            Access::Audiobookshelf(account) => account.listener.clone(),
            // No server tells two listeners apart by their capitals.
            Access::Subsonic(account) => {
                format!("{}/{}", account.address, account.name.to_lowercase())
            }
        };
        Uuid::new_v5(&Uuid::NAMESPACE_URL, listener.as_bytes()).to_string()
    }

    fn kind(&self) -> &str {
        &self.server
    }

    fn site(&self) -> &str {
        &self.address
    }

    fn person(&self) -> &str {
        &self.name
    }
}

pub fn sign_in(found: &Found, name: &str, password: &Password, agent: &Agent) -> Result<Account> {
    let (address, access) = match found {
        Found::Jellyfin(server) => {
            let server = server.clone().through(agent.clone());
            let session = server.sign_in(name, &password.0)?;
            let account = kit::Account::new(&server, session);
            (server.address().to_owned(), Access::Jellyfin(account))
        }
        Found::Subsonic(found) => {
            let account = subsonic::Account::new(&found.address, name, &password.0);
            subsonic::Server::new(account.clone(), agent.clone()).greet()?;
            (found.address.clone(), Access::Subsonic(account))
        }
        Found::Audiobookshelf(found) => {
            let account = audiobookshelf::sign_in(found, name, &password.0, agent)?;
            (found.address.clone(), Access::Audiobookshelf(account))
        }
    };
    Ok(Account {
        address,
        server: found.name().to_owned(),
        name: name.to_owned(),
        access,
    })
}

#[cfg(test)]
mod tests {
    use bathynomos_kit::servers::Account as _;

    use super::*;

    fn account(address: &str, name: &str, password: &str) -> Account {
        Account {
            server: "Navidrome".to_owned(),
            name: name.to_owned(),
            address: address.to_owned(),
            access: Access::Subsonic(subsonic::Account::new(address, name, password)),
        }
    }

    #[test]
    fn a_listener_who_signs_in_again_is_the_same() {
        let ada = account("http://nas", "Ada", "secret");
        let owner = |address, name| account(address, name, "another").owner();
        assert_eq!(owner("http://nas", "ada"), ada.owner());
        assert_ne!(owner("http://nas", "Bo"), ada.owner());
        assert_ne!(owner("http://other", "Ada"), ada.owner());
    }
}
