//! What two devices of a home say to each other once connected.
//!
//! Each request has a stream of its own: its size on four bytes, big-endian, then JSON; the
//! answer in the same form, then the end of the stream. [`Answer::Bytes`] is followed by the
//! bytes themselves. A device pulls what it lacks, so what enters is always checked by the one
//! that keeps it.
//! Unknown fields are ignored; an unknown request is answered by [`Answer::Unsupported`].

use bathynomos_save::Digest;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::books::{BookDetails, BookId, BookList, BookPart, Moved, PlaceList, PlaceMove};
use crate::devices::{Statement, Statements};
use crate::key::PublicKey;
use crate::shared::{CoverSize, GameKey, Layout, Marks, Player, SaveHead, SaveKey, SaveOffer};
use crate::store::{Item, Offer, Overview};

/// Bytes of a request at most, whose largest is a list of devices.
pub const REQUEST_LIMIT: usize = 4 << 20;

/// Bytes of the JSON of an answer at most.
pub const ANSWER_LIMIT: usize = 32 << 20;

/// Bytes of what [`Request::Ask`] carries at most, each way.
pub const ASK_LIMIT: usize = 64 << 10;

/// Bytes of the name of a service at most.
pub(crate) const SERVICE_LIMIT: usize = 128;

/// Bytes of a cover at most.
pub const COVER_LIMIT: u64 = 16 << 20;

/// Bytes of the small cover of a book at most.
pub const BOOK_COVER_LIMIT: u64 = 1 << 20;

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    Overview,
    /// Something changed: the other end looks at the overview again when it can.
    Changed,
    /// Gives a list of devices, and asks for that of the other end.
    Devices(Statements),
    Players,
    Marks,
    Layouts,
    Saves,
    EarlierSaves(SaveKey),
    Games(PublicKey),
    Wanted,
    Offer(Item),
    File {
        item: Item,
        digest: Digest,
        offset: u64,
    },
    /// Files of [`SMALL_FILE`](crate::SMALL_FILE) bytes at most, whose bytes come one
    /// after the other in this order: a game can have tens of thousands, and a request for each
    /// would wait more than it transfers.
    SmallFiles {
        item: Item,
        digests: Vec<Digest>,
    },
    Cover {
        game: GameKey,
        size: CoverSize,
    },
    /// Sends a game: the other end fetches it from this one.
    TakeGame(GameKey),
    KeepsGame(GameKey),
    RemoveGame(GameKey),
    /// The books that the other end keeps, from this place in the list. Nothing of it comes at
    /// its beginning when it is still the one `known`.
    Books {
        known: Option<Digest>,
        from: usize,
    },
    Book(BookId),
    BookPart(BookPart),
    /// A small JPEG of the cover of the book whose file has this digest: whoever keeps it never
    /// asks for it again. No bytes come for a book without one.
    BookCover(Digest),
    /// The places in the books of whoever reads on the device that asks. None of them comes when
    /// they are still those of the version `known`.
    Places {
        known: Option<Digest>,
    },
    /// Asked when the reader rests or leaves the book, not at each page: the other end writes it
    /// on its disk each time.
    MovePlace(PlaceMove),
    /// A request of another program of the console, for whichever serves `service` there.
    Ask {
        service: String,
        body: String,
    },
    /// Links the game of the device that asks to one of this device, as the players agreed;
    /// `about` is for the shell there. After [`Answer::Done`], packets go both ways in the
    /// stream.
    Link {
        about: String,
    },
}

impl Request {
    /// Reads a request; `None` for one that this version does not know, or whose content a
    /// newer one changed.
    pub(crate) fn read(text: &[u8]) -> serde_json::Result<Option<Self>> {
        // `serde(other)` only stands for names without a content.
        serde_json::from_slice(text)
            .map(Some)
            .or_else(|_| serde_json::from_slice(text).map(|IgnoredAny| None))
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    Overview(Overview),
    Done,
    Devices(Statements),
    Players(Vec<Player>),
    Marks(Vec<Marks>),
    Layouts(Vec<Layout>),
    Saves(Vec<SaveHead>),
    EarlierSaves(Vec<SaveOffer>),
    Games(Option<Statement>),
    Wanted(Vec<GameKey>),
    Offer(Option<Offer>),
    /// `None` until the device has looked at what it has.
    Books(Option<BookList>),
    Book(BookDetails),
    Places(PlaceList),
    PlaceMoved(Moved),
    /// Nobody was chosen as the reader of the device that asks, or another one was since: it
    /// asks for the places again.
    NoReader,
    /// The bytes that follow, from the offset that was asked.
    Bytes(u64),
    Yes,
    No,
    /// What another program of the console answers.
    Told(String),
    /// Not here any more, or not known yet for a book whose file just changed.
    Gone,
    /// Not now: it may be asked for again in a while.
    Later,
    /// The other end has no right to ask this.
    Refused,
    /// This version does not know the request, or the device has nothing of the kind.
    Unsupported,
    /// It failed here, whatever was asked.
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_of_a_newer_version_is_told_from_noise() -> serde_json::Result<()> {
        assert_eq!(Request::read(b"\"overview\"")?, Some(Request::Overview));
        for newer in [
            &b"\"later\""[..],
            b"{\"later\":{\"a\":[1,2]}}",
            b"{\"offer\":{\"later\":1}}",
        ] {
            assert_eq!(Request::read(newer)?, None);
        }
        for noise in [&b""[..], b"{", b"\"overview", b"\xff"] {
            assert!(Request::read(noise).is_err());
        }
        Ok(())
    }
}
