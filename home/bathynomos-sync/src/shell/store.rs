//! Answers the calls of the program with the store and the services of the shell.

use std::fs::File;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::{io, thread};

use bathynomos_peer::{
    ASK_LIMIT, Item, SMALL_FILES_BYTES, SMALL_FILES_COUNT, Store, StoreError, StoreResult,
};
use bathynomos_save::Digest;
use rustix::fs::{OFlags, fcntl_getfl};

use super::Services;
use super::sinks::Sinks;
use crate::frame::{Frame, FrameError, Kind};
use crate::link::{Held, Load, Outbox};
use crate::message::{Ask, Call, Reply};

pub(super) struct Server {
    store: Arc<dyn Store>,
    services: Arc<dyn Services>,
    sinks: Sinks,
    /// The asks of every program so far that wait for an answer. A player may leave one there
    /// longer than the program that passed it on lasts.
    asks: Arc<Load>,
}

/// A reply, with what goes beside its JSON.
#[derive(Default)]
struct Full {
    bytes: Vec<u8>,
    file: Option<OwnedFd>,
}

impl Server {
    pub(super) fn new(store: Arc<dyn Store>, services: Arc<dyn Services>) -> Self {
        Self {
            store,
            services,
            sinks: Sinks::default(),
            asks: Arc::default(),
        }
    }

    /// Answers `question` on a thread of its own, of which `held` bounds the number.
    pub(super) fn answer(self: &Arc<Self>, question: Frame, held: Held, outbox: Outbox) {
        let id = question.id;
        let worker = {
            let (server, outbox) = (Arc::clone(self), outbox.clone());
            thread::Builder::new()
                .name("sync-store".to_owned())
                .spawn(move || {
                    let reply = server.reply(question);
                    send(&outbox, id, reply, Some(held));
                })
        };
        if let Err(error) = worker {
            send(&outbox, id, Err(error.into()), None);
        }
    }

    fn reply(&self, question: Frame) -> StoreResult<(Reply, Full)> {
        // What another device sent may be nested too deeply here, and not there: its call
        // fails, and the link stands.
        let unreadable = |error: serde_json::Error| StoreError::Other(error.to_string());
        if question.kind == Kind::Ask {
            let ask: Ask = question.said().map_err(unreadable)?;
            let Some(_held) = self.asks.hold(&question) else {
                return Ok((Reply::Told(None), Full::default()));
            };
            let told = (ask.service.len() + ask.body.len() <= ASK_LIMIT)
                .then(|| self.services.answer(&ask.from, &ask.service, &ask.body))
                .flatten();
            return Ok((Reply::Told(told), Full::default()));
        }
        let call = question.said().map_err(unreadable)?;
        self.call(call, question.bytes)
    }

    fn call(&self, call: Call, bytes: Vec<u8>) -> StoreResult<(Reply, Full)> {
        let store = &self.store;
        let done = |()| Reply::Done;
        let mut full = Full::default();
        let reply = match call {
            Call::Overview => Reply::Overview(store.overview()?),
            Call::Devices => Reply::Devices(store.devices()?),
            Call::LearnDevices(statements) => store.learn_devices(statements).map(done)?,
            Call::Players => Reply::Players(store.players()?),
            Call::LearnPlayers(players) => store.learn_players(players).map(done)?,
            Call::Marks => Reply::Marks(store.marks()?),
            Call::LearnMarks(marks) => store.learn_marks(marks).map(done)?,
            Call::Layouts => Reply::Layouts(store.layouts()?),
            Call::LearnLayouts(layouts) => store.learn_layouts(layouts).map(done)?,
            Call::Saves => Reply::Saves(store.saves()?),
            Call::Lacking { from, heads } => Reply::Lacking(store.lacking(&from, heads)?),
            Call::EarlierSaves(of) => Reply::EarlierSaves(store.earlier_saves(&of)?),
            Call::Games(device) => Reply::Games(store.games(&device)?),
            Call::LearnGames { device, list } => store.learn_games(&device, list).map(done)?,
            Call::LackingCovers(device) => Reply::LackingCovers(store.lacking_covers(&device)?),
            Call::Cover { game, size } => {
                let cover = store.cover(&game, size)?;
                let is_there = cover.is_some();
                full.bytes = cover.unwrap_or_default();
                Reply::Cover(is_there)
            }
            Call::LearnCover { game, size } => store.learn_cover(&game, size, bytes).map(done)?,
            Call::Wanted => Reply::Wanted(store.wanted()?),
            Call::LearnWanted { from, games } => store.learn_wanted(&from, games).map(done)?,
            Call::Offer(item) => Reply::Offer(store.offer(&item)?),
            Call::Source { item, digest } => {
                full.file = Some(read_only(store.source(&item, &digest)?)?.into());
                Reply::File
            }
            Call::SmallFiles { item, digests } => {
                check_small_files(&digests, &[])?;
                full.bytes = store.small_files(&item, &digests)?;
                Reply::SmallFiles
            }
            Call::Receive { from, offer } => {
                let item = offer.item();
                let receive = || store.receive(&from, *offer);
                Reply::Reception(self.sinks.offer(&item, receive)?)
            }
            Call::Sink { item, digest } => {
                let open = || store.sink(&item, &digest);
                full.file = Some(self.sinks.give(&item, &digest, open)?.into());
                Reply::File
            }
            Call::Received { item, digest } => self
                .sinks
                .check(&item, &digest, || store.received(&item, &digest))
                .map(done)?,
            Call::LearnSmallFiles { item, digests } => {
                check_small_files(&digests, &bytes)?;
                let learn = || store.learn_small_files(&item, &digests, bytes);
                self.sinks.learn(&item, &digests, learn).map(done)?
            }
            Call::Commit(item) => self.finish(&item, Store::commit)?,
            Call::Abandon(item) => self.finish(&item, Store::abandon)?,
            Call::TakeGame { from, game } => Reply::Is(store.take_game(&from, &game)?),
            Call::KeepsGame(game) => Reply::Is(store.keeps_game(&game)?),
            Call::RemoveGame(game) => Reply::Is(store.remove_game(&game)?),
            Call::Link { from, about } => {
                full.file = self.services.link(&from, &about);
                Reply::Socket(full.file.is_some())
            }
        };
        Ok((reply, full))
    }

    fn finish(
        &self,
        item: &Item,
        how: impl FnOnce(&dyn Store, &Item) -> StoreResult<()>,
    ) -> StoreResult<Reply> {
        self.sinks
            .finish(item, || how(self.store.as_ref(), item))
            .map(|()| Reply::Done)
    }
}

/// Fails for more files, or more of their bytes, than one request has.
fn check_small_files(digests: &[Digest], bytes: &[u8]) -> StoreResult<()> {
    if digests.len() > SMALL_FILES_COUNT || bytes.len() as u64 > SMALL_FILES_BYTES {
        return Err(StoreError::Other("too many small files at once".to_owned()));
    }
    Ok(())
}

/// `file`, unless whoever has it could write it: the program may read a save, not change it.
fn read_only(file: File) -> io::Result<File> {
    let access = fcntl_getfl(&file)? & OFlags::RWMODE;
    if access != OFlags::RDONLY {
        return Err(io::Error::other(
            "the store gave a source that can be written",
        ));
    }
    Ok(file)
}

fn reply_frame(id: u64, reply: StoreResult<(Reply, Full)>) -> Result<Frame, FrameError> {
    let (reply, full) = match reply {
        Ok(reply) => reply,
        Err(error) => {
            tracing::debug!(%error, "a call of bathynomos-sync failed");
            (Reply::Failed(error.into()), Full::default())
        }
    };
    Ok(Frame::new(Kind::Reply, id, &reply)?
        .with_bytes(full.bytes)?
        .with_file(full.file))
}

/// Sends the answer to the question `id`, or why there is none.
fn send(outbox: &Outbox, id: u64, reply: StoreResult<(Reply, Full)>, held: Option<Held>) {
    let frame = reply_frame(id, reply)
        .or_else(|error| reply_frame(id, Err(StoreError::Other(error.to_string()))));
    match frame {
        Ok(frame) => outbox.send_after(frame, held),
        Err(error) => tracing::error!(%error, "a call of bathynomos-sync stays without an answer"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_files_beyond_the_limits_are_refused() {
        let digests = vec![Digest::of(b""); SMALL_FILES_COUNT + 1];
        let bytes = vec![0; SMALL_FILES_BYTES as usize + 1];
        assert!(check_small_files(&digests[1..], &bytes[1..]).is_ok());
        assert!(check_small_files(&digests, &[]).is_err());
        assert!(check_small_files(&[], &bytes).is_err());
    }
}
