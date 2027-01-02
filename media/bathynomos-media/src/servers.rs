//! The servers that the player linked: one list for all the media, whatever each has.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io;
use std::panic::resume_unwind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, ScopedJoinHandle};

use bathynomos_audio_core::server::Trouble;
use bathynomos_audio_core::server::account as sound;
use bathynomos_kit::http;
use bathynomos_kit::jellyfin;
use bathynomos_kit::servers::{self, Account as _, Linked};
use bathynomos_reader_core::server as books;
use serde::{Deserialize, Serialize};
use tracing::warn;

/// A player who is signed in, to be kept from one run to the next.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Account {
    /// Has every medium.
    Jellyfin(jellyfin::Account),
    Sound(sound::Account),
    Books(books::Account),
}

impl fmt::Debug for Account {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never what lets them in: this may end up in a journal.
        write!(formatter, "Account({})", self.kind())
    }
}

impl Account {
    /// The same for the music and what is read aloud, if it may have some.
    pub fn sound(&self) -> Option<sound::Account> {
        match self {
            Self::Jellyfin(account) => Some(account.clone().into()),
            Self::Sound(account) => Some(account.clone()),
            Self::Books(_) => None,
        }
    }

    /// The same for the books and the comics, if it may have some.
    pub fn books(&self) -> Option<books::Account> {
        match self {
            Self::Jellyfin(account) => Some(account.clone().into()),
            Self::Books(account) => Some(account.clone()),
            Self::Sound(_) => None,
        }
    }
}

impl servers::Account for Account {
    fn owner(&self) -> String {
        match self {
            // It does not change with the address of the server.
            Self::Jellyfin(account) => account.session.viewer.clone(),
            Self::Sound(account) => account.owner(),
            Self::Books(account) => account.owner(),
        }
    }

    fn kind(&self) -> &str {
        match self {
            Self::Jellyfin(_) => books::Kind::Jellyfin.name(),
            Self::Sound(account) => account.kind(),
            Self::Books(account) => account.kind(),
        }
    }

    fn site(&self) -> &str {
        match self {
            Self::Jellyfin(account) => account.address(),
            Self::Sound(account) => account.site(),
            Self::Books(account) => account.site(),
        }
    }

    fn person(&self) -> &str {
        match self {
            Self::Jellyfin(account) => &account.session.name,
            Self::Sound(account) => account.person(),
            Self::Books(account) => account.person(),
        }
    }
}

/// A server that answered, before anyone signs in.
#[derive(Debug, Clone)]
pub enum Found {
    /// Those of Jellyfin too.
    Sound(sound::Found),
    Books(books::Found),
}

impl Found {
    /// As its users know it.
    pub fn name(&self) -> &str {
        match self {
            Self::Sound(found) => found.name(),
            Self::Books(found) => found.kind.name(),
        }
    }

    /// The same, for who signs in there. A catalogue has no name that says anything to them,
    /// only an address.
    pub fn label(&self) -> &str {
        match self {
            Self::Books(found) if found.kind == books::Kind::Opds => host(&found.address),
            _ => self.name(),
        }
    }

    /// Whether this account is one of its own.
    pub fn is_of(&self, line: &Line) -> bool {
        self.name() == line.kind && host(self.address()) == line.host()
    }

    pub fn address(&self) -> &str {
        match self {
            Self::Sound(sound::Found::Jellyfin(server)) => server.address(),
            Self::Sound(sound::Found::Subsonic(found)) => &found.address,
            Self::Sound(sound::Found::Audiobookshelf(found)) => &found.address,
            Self::Books(found) => &found.address,
        }
    }

    /// Whether its users sign in with their email address.
    pub fn is_by_mail(&self) -> bool {
        matches!(self, Self::Books(found) if found.kind.is_by_mail())
    }

    /// Whether anyone may enter, without a name nor a password.
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Books(found) if found.is_open)
    }

    pub fn sign_in(&self, name: &str, password: &str) -> Result<Account, Trouble> {
        match self {
            Self::Sound(sound::Found::Jellyfin(server)) => {
                let session = server.sign_in(name, password);
                let session = session.map_err(|error| Trouble::from(&error))?;
                Ok(Account::Jellyfin(jellyfin::Account::new(server, session)))
            }
            Self::Sound(found) => {
                let password = sound::Password(password.to_owned());
                let account = sound::sign_in(found, name, &password, &http::agent());
                let account = account.map_err(|error| Trouble::from(&error))?;
                Ok(Account::Sound(account))
            }
            Self::Books(found) => {
                let account = books::sign_in(found, name, password, None, None);
                Ok(Account::Books(account.map_err(|error| trouble(&error))?))
            }
        }
    }
}

fn host(address: &str) -> &str {
    let address = address.trim_end_matches('/');
    address.split_once("://").map_or(address, |(_, host)| host)
}

/// What the servers of books tell, as the others do.
pub(crate) fn trouble(error: &books::Error) -> Trouble {
    match error {
        books::Error::Unreachable(_) => Trouble::Unreachable,
        books::Error::Untrusted(_) => Trouble::Untrusted,
        books::Error::Unknown => Trouble::NoServer,
        books::Error::Refused | books::Error::Another => Trouble::Refused,
        books::Error::TooOld | books::Error::Failed(_) => Trouble::Failed,
    }
}

/// Looks for the servers at an address as the player types it: a machine often has several.
pub fn find(typed: &str) -> Result<Vec<Found>, Trouble> {
    let (sound, books) = thread::scope(|scope| {
        let sound = scope.spawn(|| sound::find(typed, &http::agent()));
        let books = books::find_all(typed);
        let sound = sound.join().unwrap_or_else(|panic| resume_unwind(panic));
        (sound, books)
    });
    match (sound, books) {
        (Err(sound), Err(books)) => Err(match (Trouble::from(&sound), trouble(&books)) {
            // What answered says more.
            (Trouble::Unreachable | Trouble::NoServer, told) => told,
            (told, _) => told,
        }),
        (sound, books) => {
            let sound = sound.into_iter().flatten().map(Found::Sound);
            // A server of music or films may have a catalogue beside it.
            let books = books.into_iter().flatten().map(Found::Books);
            Ok(sound.chain(books).collect())
        }
    }
}

/// What shows the titles of a medium that the servers have. Its calls block.
pub trait Served: Send + Sync {
    /// Has the titles of this account too, if it may have some: they come when they are
    /// [asked for](Self::ask). It may be there already.
    fn link(&self, account: &Account) -> io::Result<()>;
    /// Forgets this account, and removes what is kept of it.
    fn unlink(&self, account: &Account) -> io::Result<()>;
    /// Removes what is kept of the accounts that are not linked.
    fn forget_others(&self) {}
    /// Asks the server for what this account has there. Whether that changed.
    fn ask(&self, account: &Account) -> Result<bool, Trouble>;
}

/// A server as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Tells this account from any other.
    pub owner: String,
    /// As [`Found::name`].
    pub kind: String,
    pub name: String,
    pub address: String,
    /// Empty where anyone may enter.
    pub person: String,
    /// What keeps the player out of it, since it was last asked.
    pub trouble: Option<Trouble>,
}

impl Line {
    /// Where it is, without how it is reached, which tells the player nothing.
    pub fn host(&self) -> &str {
        host(&self.address)
    }
}

type Told = Box<dyn Fn() + Send + Sync>;

pub struct Servers {
    kept: Mutex<servers::Servers<Account>>,
    /// Those that are kept, for who does not wait for the disk.
    linked: Mutex<Vec<Linked<Account>>>,
    media: Vec<Arc<dyn Served>>,
    troubles: Mutex<HashMap<String, Trouble>>,
    /// Held while the server of this owner is asked: what it tells last is what stays.
    asked: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// The owners whose server is about to be asked, for whoever wants it then.
    waiting: Mutex<HashSet<String>>,
    told: OnceLock<Told>,
}

impl Servers {
    /// Links those that are kept in `file` to what shows each medium.
    pub fn open(file: PathBuf, media: Vec<Arc<dyn Served>>) -> Self {
        let kept = servers::Servers::<Account>::open(file);
        for medium in &media {
            for server in kept.all() {
                if let Err(error) = medium.link(&server.account) {
                    warn!(%error, "a server is not there for one of the media");
                }
            }
            if kept.are_all() {
                medium.forget_others();
            }
        }
        Self {
            linked: Mutex::new(kept.all().to_vec()),
            kept: Mutex::new(kept),
            media,
            troubles: Mutex::default(),
            asked: Mutex::default(),
            waiting: Mutex::default(),
            told: OnceLock::new(),
        }
    }

    /// Calls this each time that what the servers have changes, or that one fails.
    pub fn follow(&self, told: impl Fn() + Send + Sync + 'static) {
        if self.told.set(Box::new(told)).is_err() {
            warn!("the servers are followed already");
        }
    }

    pub fn lines(&self) -> Vec<Line> {
        let linked = lock(&self.linked);
        let all: Vec<_> = linked.iter().collect();
        let troubles = lock(&self.troubles);
        let named = all.iter().zip(servers::names(&all));
        let lines = named.map(|(server, name)| {
            let account = &server.account;
            let owner = account.owner();
            Line {
                trouble: troubles.get(&owner).copied(),
                owner,
                kind: account.kind().to_owned(),
                name,
                address: account.site().to_owned(),
                person: account.person().to_owned(),
            }
        });
        lines.collect()
    }

    /// Adds the server of this account, or signs in again there. It is there until the next
    /// run even when it is not kept.
    pub fn link(&self, account: &Account) -> io::Result<()> {
        let kept = self.change(|kept| kept.link(account.clone(), None));
        let linked = self.media.iter().map(|medium| medium.link(account));
        linked.fold(kept, io::Result::and)
    }

    /// It is gone until the next run at least.
    pub fn unlink(&self, owner: &str) -> io::Result<()> {
        let Some(account) = self.account(owner) else {
            return Ok(());
        };
        let kept = self.change(|kept| kept.unlink(owner));
        lock(&self.troubles).remove(owner);
        let unlinked = self.media.iter().map(|medium| medium.unlink(&account));
        unlinked.fold(kept, io::Result::and)
    }

    fn change(
        &self,
        change: impl FnOnce(&mut servers::Servers<Account>) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut kept = lock(&self.kept);
        let changed = change(&mut kept);
        *lock(&self.linked) = kept.all().to_vec();
        changed
    }

    fn account(&self, owner: &str) -> Option<Account> {
        let linked = lock(&self.linked);
        let mut all = linked.iter().map(|server| &server.account);
        all.find(|account| account.owner() == owner).cloned()
    }

    /// Asks every server for what it has. Those who follow are told as each answers.
    pub fn ask_all(&self) {
        let all = lock(&self.linked).clone();
        thread::scope(|scope| {
            for server in &all {
                scope.spawn(|| self.ask(&server.account.owner()));
            }
        });
    }

    /// The same for the one of this owner.
    pub fn ask(&self, owner: &str) {
        if !lock(&self.waiting).insert(owner.to_owned()) {
            return;
        }
        let turn = Arc::clone(lock(&self.asked).entry(owner.to_owned()).or_default());
        let _turn = lock(&turn);
        lock(&self.waiting).remove(owner);
        let Some(account) = self.account(owner) else {
            return;
        };
        // One medium may take longer than the others, or fail alone.
        let answers: Vec<_> = thread::scope(|scope| {
            let media = self.media.iter();
            let asked = media.map(|medium| {
                scope.spawn(|| {
                    let answer = medium.ask(&account);
                    if answer == Ok(true) {
                        self.tell();
                    }
                    answer
                })
            });
            let asked: Vec<_> = asked.collect();
            let answers = asked.into_iter().map(ScopedJoinHandle::join);
            answers
                .map(|answer| answer.unwrap_or_else(|panic| resume_unwind(panic)))
                .collect()
        });
        let trouble = answers.into_iter().find_map(Result::err);
        if let Some(error) = trouble {
            warn!(?error, ?account, "a server does not tell what it has");
        }
        let before = {
            let linked = lock(&self.linked);
            if !linked.iter().any(|server| server.account == account) {
                // The player has left it meanwhile, or signed in again.
                return;
            }
            let mut troubles = lock(&self.troubles);
            match trouble {
                Some(trouble) => troubles.insert(owner.to_owned(), trouble),
                None => troubles.remove(owner),
            }
        };
        if before != trouble {
            self.tell();
        }
    }

    fn tell(&self) {
        if let Some(told) = self.told.get() {
            told();
        }
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
