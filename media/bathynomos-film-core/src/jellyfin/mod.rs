//! What a Jellyfin server knows, in the application's own words. Nothing else
//! asks the server for it, nor reads its vocabulary.

mod answers;
mod channels;
mod copying;
mod library;
mod people;
mod pictures;
mod playing;
mod sheets;
mod viewer;

use bathynomos_kit::jellyfin::{self, Account, Application};

pub use bathynomos_kit::jellyfin::{Error, Result, Session};
pub use channels::OpenChannel;
pub use people::TITLES_PER_REQUEST;
pub use playing::{Heard, Moment};

/// A server that has films. Its calls block.
#[derive(Debug, Clone)]
pub struct Server {
    common: jellyfin::Server,
}

impl Server {
    /// As [`jellyfin::Server::new`].
    pub fn new(address: &str, device: &str) -> Self {
        Self {
            common: jellyfin::Server::new(Application::BATHYNOMOS, address, device),
        }
    }

    /// That of an account.
    pub fn of(account: &Account) -> Self {
        Self {
            common: account.server(Application::BATHYNOMOS),
        }
    }
}
