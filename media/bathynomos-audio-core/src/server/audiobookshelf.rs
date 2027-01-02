//! The books of an Audiobookshelf server.

mod answers;

use std::sync::Arc;

use bathynomos_kit::address::{addresses, first};
use bathynomos_kit::copying::Part;
use bathynomos_kit::http;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use ureq::http::Response;
use ureq::http::header::AUTHORIZATION;
use ureq::{Agent, Body, ResponseExt};
use uuid::Uuid;

use super::keys::{Grant, Key, Tokens};
use super::{Error, Moment, Playlist, Result, Row, Stop, is_picture, is_said, picture};
use crate::library::{ALBUMS_PER_ROW, Clue, Song};
use crate::lyrics::Lyrics;
use answers::{Items, Libraries, Page, Progress, Signed, Status, Stops, Summary};

pub const NAME: &str = "Audiobookshelf";
/// The port of its guide to install it.
const USUAL_PORT: u16 = 13378;
const STATUS: &str = "/status";
/// Each comes with all that is known of it.
const BOOKS_PER_REQUEST: usize = 50;
const SUMMARIES_PER_REQUEST: usize = 500;

/// A server that answered, before anyone signs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub address: String,
    takes_passwords: bool,
}

/// The server at an address as someone types it.
pub fn at(typed: &str, agent: &Agent) -> http::Result<Found> {
    first(addresses(typed, USUAL_PORT).iter().map(|address| {
        let answer = agent.get(format!("{address}{STATUS}")).call()?;
        // The address may have led to another one.
        let whole = answer.get_uri().to_string();
        let (address, _) = whole.split_once(STATUS).ok_or(http::Error::AnotherServer)?;
        let status: Status = http::read(answer).map_err(|_| http::Error::AnotherServer)?;
        if status.app != "audiobookshelf" {
            return Err(http::Error::AnotherServer);
        }
        if !status.is_init {
            return Err(http::Error::Starting);
        }
        Ok(Found {
            address: address.to_owned(),
            takes_passwords: status.takes_passwords(),
        })
    }))
}

/// A listener who is signed in.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub address: String,
    /// What the server calls the listener.
    pub listener: String,
    pub grant: Grant,
}

pub fn sign_in(found: &Found, name: &str, password: &str, agent: &Agent) -> Result<Account> {
    if !found.takes_passwords {
        return Err(Error::NoTokens);
    }
    let answer = agent
        .post(format!("{}/login", found.address))
        .header("x-return-tokens", "true")
        .send_json(json!({ "username": name, "password": password }))
        .map_err(http::Error::from)?;
    let signed: Signed = http::read(answer)?;
    Ok(Account {
        address: found.address.clone(),
        listener: signed.user.id.clone(),
        grant: Grant {
            id: Uuid::new_v4(),
            tokens: signed.into(),
        },
    })
}

pub struct Server {
    agent: Agent,
    address: String,
    key: Arc<Key>,
}

impl Server {
    pub fn new(address: String, key: Arc<Key>, agent: Agent) -> Self {
        Self {
            agent,
            address,
            key,
        }
    }

    /// Tells the server that the key is of no use any more.
    pub fn sign_out(&self) -> Result<()> {
        self.agent
            .post(self.url("logout"))
            .header("x-refresh-token", self.key.tokens().refresh)
            .send_empty()
            .map_err(http::Error::from)?;
        Ok(())
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.address)
    }

    fn renew(&self, refresh: &str) -> Result<Tokens> {
        let answer = self
            .agent
            .post(self.url("auth/refresh"))
            .header("x-refresh-token", refresh)
            .send_empty()
            .map_err(http::Error::from)?;
        Ok(http::read::<Signed>(answer)?.into())
    }

    /// Asks with what lets the listener in, which may have to be renewed.
    fn call(
        &self,
        ask: impl Fn(&str) -> Result<Response<Body>, ureq::Error>,
    ) -> Result<Response<Body>> {
        let ask = |access: &str| ask(&format!("Bearer {access}")).map_err(http::Error::from);
        let access = self.key.tokens().access;
        match ask(&access) {
            Err(http::Error::Refused) => {
                let access = self.key.renew(&access, |refresh| self.renew(refresh))?;
                Ok(ask(&access)?)
            }
            answer => Ok(answer?),
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T> {
        let answer = self.call(|bearer| {
            let request = self.agent.get(self.url(path));
            let request = request.query_pairs(query.iter().copied());
            request.header(AUTHORIZATION, bearer).call()
        })?;
        Ok(http::read(answer)?)
    }

    /// The libraries of books: the podcasts have their own.
    fn libraries(&self) -> Result<Vec<String>> {
        let libraries: Libraries = self.get("api/libraries", &[])?;
        Ok(libraries.of_books())
    }

    fn summaries(&self, library: &str, query: &[(&str, &str)]) -> Result<Vec<Summary>> {
        let mut all = vec![("minified", "1")];
        all.extend(query);
        let page: Page = self.get(&format!("api/libraries/{library}/items"), &all)?;
        Ok(page.results)
    }

    fn books(&self, ids: &[String]) -> Result<Vec<Song>> {
        let answer = self.call(|bearer| {
            self.agent
                .post(self.url("api/items/batch/get"))
                .header(AUTHORIZATION, bearer)
                .send_json(json!({ "libraryItemIds": ids }))
        })?;
        let books: Items = http::read(answer)?;
        Ok(books.into())
    }
}

/// The book and the file that a song is.
fn parts_of(song: &str) -> (&str, &str) {
    song.split_once('/').unwrap_or((song, ""))
}

fn progress_of(book: &str) -> String {
    format!("api/me/progress/{book}")
}

impl super::Server for Server {
    fn songs(&self) -> Result<Vec<Song>> {
        let mut songs = Vec::new();
        for library in self.libraries()? {
            for page in 0.. {
                let (page, limit) = (page.to_string(), SUMMARIES_PER_REQUEST.to_string());
                let books = self.summaries(&library, &[("limit", &limit), ("page", &page)])?;
                let ids: Vec<_> = books.into_iter().map(|it| it.id).collect();
                for ids in ids.chunks(BOOKS_PER_REQUEST) {
                    songs.extend(self.books(ids)?);
                }
                if ids.len() < SUMMARIES_PER_REQUEST {
                    break;
                }
            }
        }
        Ok(songs)
    }

    fn row(&self, row: Row) -> Result<Vec<Clue>> {
        // What was played is known by where the listener stopped.
        if row == Row::PlayedLately {
            return Ok(Vec::new());
        }
        let limit = ALBUMS_PER_ROW.to_string();
        let query = [("sort", "addedAt"), ("desc", "1"), ("limit", &*limit)];
        let mut added = Vec::new();
        for library in self.libraries()? {
            added.extend(self.summaries(&library, &query)?);
        }
        added.sort_by_key(|it| std::cmp::Reverse(it.added_at));
        Ok(added.into_iter().map(|it| Clue::Shelf(it.id)).collect())
    }

    fn playlists(&self) -> Result<Vec<Playlist>> {
        Ok(Vec::new())
    }

    fn playlist(&self, _: &str) -> Result<Vec<Song>> {
        Err(http::Error::Missing.into())
    }

    fn list(&self) -> Result<Vec<Song>> {
        Ok(Vec::new())
    }

    fn put_in_list(&self, _: &str, _: bool) -> Result<()> {
        Ok(())
    }

    fn lyrics(&self, _: &str) -> Result<Option<Lyrics>> {
        Ok(None)
    }

    fn cover(&self, name: &str, width: u32) -> Result<Option<Vec<u8>>> {
        let (book, _) = parts_of(name);
        let answer = self.call(|bearer| {
            self.agent
                .get(self.url(&format!("api/items/{book}/cover")))
                .query_pairs([("width", &*width.to_string()), ("format", "jpeg")])
                .header(AUTHORIZATION, bearer)
                .call()
        });
        match answer {
            Err(Error::Http(http::Error::Missing)) => Ok(None),
            answer => {
                let answer = answer?;
                // What stands before the server may answer in its place.
                if is_said(&answer) {
                    return Err(http::Error::Starting.into());
                }
                Ok(if is_picture(&answer) {
                    Some(picture(answer)?)
                } else {
                    None
                })
            }
        }
    }

    /// It is told where the listener stops, and not of each file.
    fn tell_of(&self, _: &str, _: Moment) -> Result<()> {
        Ok(())
    }

    fn stops(&self) -> Result<Vec<Stop>> {
        let stops: Stops = self.get("api/me/progress", &[])?;
        Ok(stops.into())
    }

    fn stop_of(&self, shelf: &str) -> Result<Option<Stop>> {
        match self.get::<Progress>(&progress_of(shelf), &[]) {
            Err(Error::Http(http::Error::Missing)) => Ok(None),
            known => Ok(known?.into()),
        }
    }

    fn stop_at(&self, stop: &Stop) -> Result<()> {
        // They went on from another device.
        let heard = stop.heard.as_millisecond();
        let known = self.stop_of(&stop.shelf)?;
        if known.is_some_and(|it| it.heard.as_millisecond() > heard) {
            return Ok(());
        }
        self.call(|bearer| {
            self.agent
                .patch(self.url(&progress_of(&stop.shelf)))
                .header(AUTHORIZATION, bearer)
                .send_json(answers::told(stop))
        })?;
        Ok(())
    }

    /// Its key does not last as long as a book.
    fn address_of(&self, _: &str) -> Option<String> {
        None
    }

    fn part(&self, song: &str, start: u64, length: u64, version: Option<&str>) -> Result<Part> {
        let (book, file) = parts_of(song);
        let url = self.url(&format!("api/items/{book}/file/{file}"));
        let answer = self.call(|bearer| {
            let request = self.agent.get(&url).header(AUTHORIZATION, bearer);
            Part::request(request, start, length, version).call()
        });
        let answer = match answer {
            // It may be a proxy that says so, while the server is off.
            Err(Error::Http(http::Error::Missing)) => {
                let _: Status = self.get("status", &[])?;
                return Err(http::Error::Missing.into());
            }
            answer => answer?,
        };
        if is_said(&answer) {
            return Err(http::Error::AnotherServer.into());
        }
        Ok(answer.try_into()?)
    }
}
