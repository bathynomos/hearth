//! The servers of comics and novels. Each kind has a module of its own, and nothing else
//! speaks to a server, nor reads its vocabulary.

mod file;
mod guest;
pub mod jellyfin;
pub mod kavita;
pub mod komga;
pub mod opds;
mod route;
mod router;

use std::fmt;
use std::io::{self, Read as _};
use std::panic::resume_unwind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use bathynomos_kit::http::{self, ANSWER_WITHIN};
use bathynomos_kit::notes::Notes;
use bathynomos_kit::servers;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ureq::config::ConfigBuilder;
use ureq::http::Response;
use ureq::http::header::CONTENT_TYPE;
use ureq::typestate::{AgentScope, WithoutBody};
use ureq::{Agent, Body, RequestBuilder, ResponseExt};
use url::form_urlencoded::byte_serialize;

pub use self::guest::Guest;
pub use self::route::{Hold, Passage, Route, Side, Tunnel};
pub(crate) use self::route::{Path, agent_of};
use crate::shelf::{self, Shelf, ShelfId};

/// How the application names itself to a server.
const NAME: &str = "BathynomOS";
/// How many times the address that the reader typed may lead to another one.
const MOST_REDIRECTS: u32 = 5;
/// Larger than any page of a book, in bytes.
const LARGEST_ANSWER: u64 = 128 * 1024 * 1024;
/// How long a picture may stop on its way. A server also makes some of them before it
/// answers.
const SILENT_FOR: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// It is off, or on another network.
    #[error("the server cannot be reached: {0}")]
    Unreachable(#[source] ureq::Error),
    /// Its certificate is not one that the system accepts.
    #[error("the server cannot be trusted: {0}")]
    Untrusted(#[source] ureq::Error),
    /// The password is wrong, or the reader was signed out.
    #[error("the server does not let this reader in")]
    Refused,
    /// It does not have what the application asks for.
    #[error("the server is too old")]
    TooOld,
    #[error("no known server answers at this address")]
    Unknown,
    /// It is not the one that this reader is signed in to, or not any more.
    #[error("the server at this address does not know this reader")]
    Another,
    #[error("the server failed: {0}")]
    Failed(#[source] ureq::Error),
}

impl From<http::Error> for Error {
    fn from(error: http::Error) -> Self {
        match error {
            http::Error::Unreachable(error) => Self::Unreachable(error),
            http::Error::Untrusted(error) => Self::Untrusted(error),
            http::Error::Refused | http::Error::Forbidden => Self::Refused,
            http::Error::Starting => Self::Failed(ureq::Error::StatusCode(503)),
            http::Error::Missing => Self::Failed(ureq::Error::StatusCode(404)),
            http::Error::AnotherServer => Self::Unknown,
            http::Error::Failed(error) => Self::Failed(error),
        }
    }
}

impl From<ureq::Error> for Error {
    fn from(error: ureq::Error) -> Self {
        http::Error::from(error).into()
    }
}

/// Never shown, not even in a journal.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(pub String);

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password")
    }
}

impl Error {
    /// Whether this says nothing of what was asked, but only of the server, or of
    /// what stands before it.
    pub fn is_passing(&self) -> bool {
        match self {
            Self::Unreachable(_) | Self::Untrusted(_) => true,
            Self::Refused | Self::Unknown | Self::Another | Self::TooOld => false,
            Self::Failed(error) => {
                matches!(error, ureq::Error::StatusCode(429 | 502..=504))
            }
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Komga,
    Kavita,
    Jellyfin,
    /// Has no books, but what is listened to: only an application that brings what speaks
    /// to it links one.
    Audiobookshelf,
    /// Any server that has a catalogue.
    Opds,
}

impl Kind {
    /// The most able first: some have a catalogue too.
    const ALL: [Self; 5] = [
        Self::Komga,
        Self::Kavita,
        Self::Jellyfin,
        Self::Audiobookshelf,
        Self::Opds,
    ];

    /// Those that can be linked, with a guest or without.
    fn all(guest: Option<&dyn Guest>) -> impl Iterator<Item = Self> {
        let all = Self::ALL.into_iter();
        all.filter(move |it| it.has_books() || guest.is_some())
    }

    /// As its readers know it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Komga => "Komga",
            Self::Kavita => "Kavita",
            Self::Jellyfin => "Jellyfin",
            Self::Audiobookshelf => "Audiobookshelf",
            Self::Opds => "OPDS",
        }
    }

    /// Whether its readers sign in with their email address.
    pub fn is_by_mail(self) -> bool {
        self == Self::Komga
    }

    pub fn has_books(self) -> bool {
        self != Self::Audiobookshelf
    }

    /// Whether it can be told where the reader is.
    pub fn is_told_places(self) -> bool {
        self != Self::Opds
    }

    /// Whether it can have a second address. A catalogue is full of its own, which
    /// only lead somewhere where it is.
    pub fn has_two_sides(self) -> bool {
        self != Self::Opds
    }

    /// Whether it tells the last series that changed, or only lists them.
    pub fn tells_what_is_new(self) -> bool {
        self != Self::Opds
    }

    /// The port that it listens to unless its owner changed it, if it has one.
    fn port(self) -> Option<u16> {
        match self {
            Self::Komga => Some(25600),
            Self::Kavita => Some(5000),
            Self::Jellyfin => Some(8096),
            Self::Audiobookshelf => Some(13378),
            Self::Opds => None,
        }
    }

    /// The server of this kind that answers there, if any does.
    fn answers(self, site: &Site, guest: Option<&dyn Guest>) -> Result<Option<Found>> {
        let address = match self {
            Self::Komga => komga::answers(site)?,
            Self::Kavita => kavita::answers(site)?,
            Self::Jellyfin => jellyfin::answers(site)?,
            Self::Audiobookshelf => match guest {
                Some(guest) => guest.answers(&site.address, &site.agent)?,
                None => None,
            },
            Self::Opds => return opds::answers(&site.address),
        };
        Ok(address.map(|address| Found {
            kind: self,
            address,
            side: Side::Home,
            other: None,
            router: None,
            is_open: false,
        }))
    }
}

/// A server that was found, before anyone signs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    /// Without a slash at its end, but for that of a catalogue.
    pub address: String,
    /// Where the reader is when it is at this address.
    pub side: Side,
    /// Its address on the other side, when it is known already.
    pub other: Option<String>,
    /// The router of home, when the server was found there and it is known.
    pub router: Option<String>,
    /// Whether anyone can read there, without a name nor a password.
    pub is_open: bool,
}

impl Found {
    /// Its address on this side, if it has one there.
    pub fn at(&self, side: Side) -> Option<&str> {
        address_at(side, (self.side, &self.address), self.other.as_deref())
    }
}

/// Which of the two addresses of a server is on this side, from the first and its side.
fn address_at<'a>(side: Side, first: (Side, &'a str), other: Option<&'a str>) -> Option<&'a str> {
    if side == first.0 {
        Some(first.1)
    } else {
        other
    }
}

impl From<&Account> for Found {
    fn from(account: &Account) -> Self {
        Self {
            kind: account.kind,
            address: account.address.clone(),
            side: account.side,
            other: account.other.clone(),
            router: account.router.clone(),
            is_open: false,
        }
    }
}

/// A reader who is signed in, to be kept from one run to the next.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub kind: Kind,
    /// The one where the reader first signed in, whatever other it has since.
    pub address: String,
    /// Where the reader is when the server is at this address.
    pub side: Side,
    /// Where the same server is on the other side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other: Option<String>,
    /// The router of home, by the address of its hardware: with an address elsewhere
    /// too, the server is not asked at that of home behind another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub router: Option<String>,
    pub name: String,
    key: Secret,
}

/// Stands for the password, which is not kept where the server has something
/// else to give.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum Secret {
    Key(String),
    Jellyfin(bathynomos_kit::jellyfin::Account),
    /// What a [`Guest`] gave.
    Other(Value),
}

impl Account {
    /// The address of the server on this side, if it has one there.
    pub fn at(&self, side: Side) -> Option<&str> {
        address_at(side, (self.side, &self.address), self.other.as_deref())
    }

    /// What lets the reader in a Jellyfin server, which has more than books.
    pub fn jellyfin(&self) -> Option<&bathynomos_kit::jellyfin::Account> {
        match &self.key {
            Secret::Jellyfin(account) => Some(account),
            Secret::Key(_) | Secret::Other(_) => None,
        }
    }

    /// What the [`Guest`] gave for a server that has no books.
    pub fn key_of_guest(&self) -> Option<&Value> {
        match &self.key {
            Secret::Other(key) => Some(key),
            Secret::Key(_) | Secret::Jellyfin(_) => None,
        }
    }
}

impl From<bathynomos_kit::jellyfin::Account> for Account {
    /// One who signed in for something else than books is known there too.
    fn from(account: bathynomos_kit::jellyfin::Account) -> Self {
        Self {
            kind: Kind::Jellyfin,
            address: account.address().to_owned(),
            side: Side::Home,
            other: None,
            router: None,
            name: account.session.name.clone(),
            key: Secret::Jellyfin(account),
        }
    }
}

impl servers::Account for Account {
    /// What belongs to this reader is kept under it, and not for another: two
    /// words, whatever the name holds.
    fn owner(&self) -> String {
        let name: String = byte_serialize(self.name.as_bytes()).collect();
        format!("{} {name}", self.address)
    }

    fn kind(&self) -> &str {
        self.kind.name()
    }

    /// Where the server is, for the reader to see. The rest of the address of a
    /// catalogue may hold a key, when there is no name to open it.
    fn site(&self) -> &str {
        let rest = self.address.split_once("://").map_or("", |(_, rest)| rest);
        match rest.split_once('/') {
            Some((_, path)) if self.name.is_empty() => {
                &self.address[..self.address.len() - path.len() - 1]
            }
            _ => &self.address,
        }
    }

    fn person(&self) -> &str {
        &self.name
    }
}

impl fmt::Debug for Account {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the key, which may be in the address too: this may end up in a
        // journal.
        write!(formatter, "{:?}", self.kind)
    }
}

/// Looks for a server at the address that the reader typed, which may lack what
/// people leave out: "http://", and the port. What it finds is where the server
/// itself is, and no address that only leads there; but for a catalogue behind a
/// password, which is found by [`sign_in`].
///
/// One that the tunnel leads to is only reached away from home.
pub fn find(typed: &str, tunnel: Option<&dyn Tunnel>, guest: Option<&dyn Guest>) -> Result<Found> {
    let typed = without_name(typed.trim().trim_end_matches('/'));
    let Some(passage) = route::open(tunnel, &typed).map_err(closed)? else {
        let found = find_one(
            &typed,
            &Kind::all(guest).collect::<Vec<_>>(),
            guest,
            &agent(MOST_REDIRECTS),
        )?;
        let router = router::here();
        return Ok(Found { router, ..found });
    };
    let _hold = passage.hold();
    let looker = route::looker(MOST_REDIRECTS, None, Some(&*passage))?;
    let kinds = Kind::all(guest).filter(|kind| kind.has_two_sides());
    let found = find_one(&typed, &kinds.collect::<Vec<_>>(), guest, &looker)?;
    let is_away = route::open(tunnel, &found.address)
        .map_err(closed)?
        .is_some();
    let (side, router) = if is_away {
        (Side::Away, None)
    } else {
        (Side::Home, router::here())
    };
    Ok(Found {
        side,
        router,
        ..found
    })
}

/// Every server that answers there, as [`find`] does for one: a machine often has several.
/// A catalogue is only looked for when there is nothing else, as some have one too.
/// Those of Jellyfin have more than books: they are looked for elsewhere.
pub fn find_all(typed: &str) -> Result<Vec<Found>> {
    let typed = without_name(typed.trim().trim_end_matches('/'));
    let agent = agent(MOST_REDIRECTS);
    let find = |kind| find_one(&typed, &[kind], None, &agent);
    let (komga, kavita) = thread::scope(|scope| {
        let komga = scope.spawn(|| find(Kind::Komga));
        let kavita = find(Kind::Kavita);
        let komga = komga.join().unwrap_or_else(|panic| resume_unwind(panic));
        (komga, kavita)
    });
    let found: Vec<_> = [komga, kavita].into_iter().flatten().collect();
    if found.is_empty() {
        return Ok(vec![find(Kind::Opds)?]);
    }
    Ok(found)
}

/// Nothing leads to the server.
fn closed(error: io::Error) -> Error {
    Error::Unreachable(ureq::Error::Io(error))
}

/// The same, for a server of these kinds only.
fn find_one(typed: &str, of: &[Kind], guest: Option<&dyn Guest>, agent: &Agent) -> Result<Found> {
    let mut failure = None;
    let mut is_something_there = false;
    for (kinds, address) in candidates(typed, of) {
        let site = Site::asked_by(agent.clone(), &address);
        for kind in kinds {
            match kind.answers(&site, guest) {
                Ok(Some(found)) => return Ok(found),
                Ok(None) => is_something_there = true,
                // The addresses that are left are less safe.
                Err(error @ Error::Untrusted(_)) => return Err(error),
                Err(error) => {
                    failure.get_or_insert(error);
                    // Nor would another kind be reached there.
                    break;
                }
            }
        }
    }
    Err(failure
        .filter(|_| !is_something_there)
        .unwrap_or(Error::Unknown))
}

/// Gives an account its address on the other side, where the server has to be the same:
/// it knows the key that it gave. The password is not asked for again.
pub(crate) fn find_other(
    account: &Account,
    typed: &str,
    tunnel: Option<Arc<dyn Tunnel>>,
    guest: Option<&Arc<dyn Guest>>,
    places: &Places,
) -> Result<Account> {
    let side = account.side.other();
    // At home, nothing stands between.
    let leads = tunnel.as_deref().filter(|_| side == Side::Away);
    let typed = without_name(typed.trim().trim_end_matches('/'));
    let passage = route::open(leads, &typed).map_err(closed)?;
    let _hold = passage.as_ref().map(|it| it.hold());
    let looker = route::looker(MOST_REDIRECTS, None, passage.as_deref())?;
    let found = find_one(&typed, &[account.kind], guest.map(|it| &**it), &looker)?;
    let passage = route::open(leads, &found.address).map_err(closed)?;
    let account = Account {
        router: match side {
            Side::Home => router::here(),
            Side::Away => account.router.clone(),
        },
        other: Some(found.address),
        ..account.clone()
    };
    let route = Route::only(&Found::from(&account), side, passage);
    let shelf = open(&account, 0, places, guest, Some(&route)).map_err(closed)?;
    match shelf.libraries() {
        Ok(_) => Ok(account),
        Err(shelf::Error::Server(Error::Refused)) => Err(Error::Another),
        Err(shelf::Error::Server(error)) => Err(error),
        Err(_) => Err(Error::Unknown),
    }
}

/// Leaves out the name and the password that an address may hold: they are asked
/// for, and an address is shown.
fn without_name(typed: &str) -> String {
    let (scheme, rest) = match typed.find("://") {
        Some(at) => typed.split_at(at + 3),
        None => ("", typed),
    };
    let host = rest.split('/').next().unwrap_or(rest);
    let name = host.rfind('@').map_or(0, |at| at + 1);
    format!("{scheme}{}", &rest[name..])
}

/// The addresses to try, and which of these kinds to look for at each.
fn candidates(typed: &str, of: &[Kind]) -> Vec<(Vec<Kind>, String)> {
    let all = || of.to_vec();
    if typed.contains("://") {
        return vec![(all(), typed.to_owned())];
    }
    let host = typed.split('/').next().unwrap_or(typed);
    // An IPv6 address is between brackets.
    let has_port = host
        .rsplit_once(':')
        .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()));
    if has_port {
        return vec![
            (all(), format!("http://{typed}")),
            (all(), format!("https://{typed}")),
        ];
    }
    let path = &typed[host.len()..];
    of.iter()
        .filter_map(|kind| Some((vec![*kind], format!("http://{host}:{}{path}", kind.port()?))))
        .chain([
            (all(), format!("https://{typed}")),
            (all(), format!("http://{typed}")),
        ])
        .collect()
}

/// Signs a reader in, wherever the server is.
pub fn sign_in(
    found: &Found,
    name: &str,
    password: &str,
    tunnel: Option<Arc<dyn Tunnel>>,
    guest: Option<Arc<dyn Guest>>,
) -> Result<Account> {
    let route = Route::to(found, tunnel, guest.clone());
    let site = &Site::asked_by(asker(route.as_ref()), &found.address);
    let address = found.address.clone();
    let (address, key) = match found.kind {
        Kind::Komga => (address, Secret::Key(komga::sign_in(site, name, password)?)),
        Kind::Kavita => (address, Secret::Key(kavita::sign_in(site, name, password)?)),
        Kind::Jellyfin => {
            let account = jellyfin::sign_in(site, name, password)?;
            (address, Secret::Jellyfin(account))
        }
        Kind::Audiobookshelf => {
            let guest = guest.ok_or(Error::Unknown)?;
            let key = guest.sign_in(&address, name, password, &site.agent)?;
            (address, Secret::Other(key))
        }
        Kind::Opds => {
            let (address, key) = opds::sign_in(found, name, password)?;
            (address, Secret::Key(key))
        }
    };
    Ok(Account {
        kind: found.kind,
        address,
        side: found.side,
        other: found.other.clone(),
        router: found.router.clone(),
        name: name.to_owned(),
        key,
    })
}

/// Where the readers of all the catalogues are in their books: these servers cannot
/// be told.
#[derive(Clone)]
pub struct Places(Arc<Mutex<Notes<opds::Place>>>);

impl Places {
    /// They are kept in this file.
    pub fn open(file: PathBuf) -> io::Result<Self> {
        Ok(Self(Arc::new(Mutex::new(Notes::open(file)?))))
    }

    /// Forgets those of an account.
    pub fn forget(&self, owner: &str) -> io::Result<()> {
        self.lock().forget_all(&format!("{owner} "))
    }

    fn lock(&self) -> MutexGuard<'_, Notes<opds::Place>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the reader of this account can read. Where they are in each book is kept
/// among the `places` when the server cannot be told, which is asked by its `route`
/// if it has one.
pub fn open(
    account: &Account,
    shelf: ShelfId,
    places: &Places,
    guest: Option<&Arc<dyn Guest>>,
    route: Option<&Arc<Route>>,
) -> io::Result<Arc<dyn Shelf>> {
    let agent = asker(route);
    let site = |key: &str| Site {
        key: Some(key.to_owned()),
        ..Site::asked_by(agent.clone(), &account.address)
    };
    Ok(match (account.kind, &account.key) {
        (Kind::Komga, Secret::Key(key)) => Arc::new(komga::Komga::new(site(key), key, shelf)),
        (Kind::Kavita, Secret::Key(key)) => Arc::new(kavita::Kavita::new(site(key), key, shelf)),
        (Kind::Jellyfin, Secret::Jellyfin(account)) => {
            Arc::new(jellyfin::Jellyfin::new(account, agent, shelf))
        }
        (Kind::Audiobookshelf, Secret::Other(key)) => Arc::new(guest::Bare {
            guest: Arc::clone(guest.ok_or(io::ErrorKind::Unsupported)?),
            key: key.clone(),
            agent,
        }),
        (Kind::Opds, Secret::Key(key)) => {
            let catalogue = opds::Opds::new(account, key, shelf, places.clone());
            Arc::new(catalogue.map_err(io::Error::other)?)
        }
        _ => return Err(io::ErrorKind::InvalidData.into()),
    })
}

fn config(redirects: u32) -> ConfigBuilder<AgentScope> {
    http::config().max_redirects(redirects).user_agent(NAME)
}

fn agent(redirects: u32) -> Agent {
    config(redirects).build().into()
}

/// What asks a server that is known. What is told to it goes nowhere else.
fn asker(route: Option<&Arc<Route>>) -> Agent {
    route.map_or_else(|| agent(0), Route::agent)
}

/// Where a server is, and the key that opens it. Its calls block.
#[derive(Clone)]
struct Site {
    agent: Agent,
    address: String,
    key: Option<String>,
}

impl Site {
    fn asked_by(agent: Agent, address: &str) -> Self {
        Self {
            agent,
            address: address.to_owned(),
            key: None,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.address)
    }

    /// Both kinds of servers read the key in this header.
    fn signed<B>(&self, request: RequestBuilder<B>) -> RequestBuilder<B> {
        match &self.key {
            Some(key) => request.header("X-API-Key", key),
            None => request,
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T> {
        read(self.ask(path, query)?)
    }

    fn picture(
        &self,
        path: &str,
        query: &[(&str, &str)],
        is_wanted: &dyn Fn() -> bool,
    ) -> shelf::Result<Vec<u8>> {
        picture(self.asked(path, query), is_wanted)
    }

    /// How the file of a book is asked for.
    fn file(&self, path: String) -> file::Ask {
        let site = self.clone();
        Box::new(move |within, headers| {
            let mut request = site.signed(site.agent.get(site.url(&path)));
            for (name, value) in headers {
                request = request.header(name, value);
            }
            let request = request.config().timeout_global(Some(within)).build();
            answered(request.call())
        })
    }

    fn ask(&self, path: &str, query: &[(&str, &str)]) -> Result<Response<Body>> {
        answered(self.asked(path, query).call())
    }

    fn asked(&self, path: &str, query: &[(&str, &str)]) -> RequestBuilder<WithoutBody> {
        let request = self.signed(self.agent.get(self.url(path)));
        // Servers convert to these what the application could not show.
        let accepted =
            "application/json, application/*+json, image/jpeg, image/png, image/webp, image/gif";
        request
            .header("Accept", accepted)
            .query_pairs(query.iter().copied())
    }

    fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: &impl Serialize,
    ) -> Result<T> {
        read(self.send(path, query, body)?)
    }

    fn send(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: &impl Serialize,
    ) -> Result<Response<Body>> {
        let request = self.signed(self.agent.post(self.url(path)));
        answered(request.query_pairs(query.iter().copied()).send_json(body))
    }
}

fn leads_elsewhere(answer: &Response<Body>) -> bool {
    answer.status().is_redirection()
}

/// Whether this is a page of the web.
fn is_page(answer: &Response<Body>) -> bool {
    let kind = answer.headers().get(CONTENT_TYPE);
    kind.is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"))
}

/// An address that leads to another one does not do what it was asked, and a page
/// of the web is not the server: it may be where one signs in to a network.
fn answered(answer: std::result::Result<Response<Body>, ureq::Error>) -> Result<Response<Body>> {
    let answer = answer?;
    if leads_elsewhere(&answer) {
        return Err(Error::Failed(ureq::Error::TooManyRedirects));
    }
    if is_page(&answer) {
        return Err(Error::Unknown);
    }
    Ok(answer)
}

fn bytes(mut answer: Response<Body>, most: u64) -> Result<Vec<u8>> {
    let body = answer.body_mut().with_config().limit(most);
    Ok(body.read_to_vec()?)
}

/// The file of a picture, for as long as it comes and is wanted: a page may take
/// minutes on a slow network.
fn picture(
    request: RequestBuilder<WithoutBody>,
    is_wanted: &dyn Fn() -> bool,
) -> shelf::Result<Vec<u8>> {
    let request = request.config();
    let request = request
        .timeout_global(None)
        .timeout_per_read(Some(SILENT_FOR))
        .build();
    let mut answer = answered(request.call())?;
    let body = answer.body_mut().with_config().limit(LARGEST_ANSWER);
    let mut body = body.reader();
    let (mut file, mut part) = (Vec::new(), [0; 16 << 10]);
    while is_wanted() {
        let read = body.read(&mut part).map_err(ureq::Error::from);
        match read.map_err(Error::from)? {
            0 => return Ok(file),
            length => file.extend_from_slice(&part[..length]),
        }
    }
    Err(shelf::Error::Unwanted)
}

fn read<T: DeserializeOwned>(answer: Response<Body>) -> Result<T> {
    Ok(serde_json::from_slice(&bytes(answer, LARGEST_ANSWER)?).map_err(ureq::Error::Json)?)
}

/// What a site answers without a key at a path that only one kind has, and the
/// address of the site that answered; `None` if it does not have the path either.
fn probe(site: &Site, path: &str) -> Result<Option<(String, Vec<u8>)>> {
    let answer = match site.ask(path, &[]) {
        Ok(answer) => answer,
        Err(error @ (Error::Unreachable(_) | Error::Untrusted(_))) => return Err(error),
        Err(_) => return Ok(None),
    };
    let end = answer.get_uri().to_string();
    let address = end.strip_suffix(path).map(|it| it.trim_end_matches('/'));
    // The password must not leave a safe address for one that is not.
    let is_less_safe = |it: &str| site.address.starts_with("https:") && !it.starts_with("https:");
    match address.filter(|it| !is_less_safe(it)) {
        Some(address) => Ok(Some((address.to_owned(), bytes(answer, LARGEST_ANSWER)?))),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_does_not_stay_in_an_address() {
        let kept = without_name("https://me:secret@comics.home/a@b");
        assert_eq!(kept, "https://comics.home/a@b");
        assert_eq!(without_name("me@nas:8080"), "nas:8080");
        assert_eq!(without_name("nas/a@b"), "nas/a@b");
    }

    #[test]
    fn an_address_may_lack_what_people_leave_out() {
        let addresses = |typed| {
            let candidates = candidates(typed, &Kind::ALL).into_iter();
            candidates.map(|(_, address)| address).collect::<Vec<_>>()
        };
        assert_eq!(
            addresses("https://comics.home/k"),
            ["https://comics.home/k"]
        );
        assert_eq!(
            addresses("nas:8080/komga"),
            ["http://nas:8080/komga", "https://nas:8080/komga"]
        );
        assert_eq!(
            addresses("[fe80::1]"),
            [
                "http://[fe80::1]:25600",
                "http://[fe80::1]:5000",
                "http://[fe80::1]:8096",
                "http://[fe80::1]:13378",
                "https://[fe80::1]",
                "http://[fe80::1]"
            ]
        );
    }
}
