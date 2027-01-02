//! Where the listener is in the books and the episodes that are read to them.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bathynomos_audio_core::book::{Book, Bookmark};
use bathynomos_audio_core::listening::Listening;
use bathynomos_kit::files;
use serde::{Deserialize, Serialize};

use crate::places::Met;

#[derive(Serialize, Deserialize)]
struct Kept {
    #[serde(flatten)]
    bookmark: Bookmark,
    /// What its server knew of it at last, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    met: Option<Met>,
}

pub struct Bookmarks {
    file: PathBuf,
    /// By what [`Listening::id`] tells.
    all: Mutex<BTreeMap<String, Kept>>,
}

impl Bookmarks {
    /// They are kept in `file`.
    pub fn open(file: &Path) -> io::Result<Self> {
        Ok(Self {
            file: file.to_owned(),
            all: Mutex::new(files::read_undamaged(file)?.unwrap_or_default()),
        })
    }

    pub fn of(&self, id: &str) -> Option<Bookmark> {
        Some(self.lock().get(id)?.bookmark.clone())
    }

    /// A book to read, from where it was left.
    pub(crate) fn listening(&self, id: &str, book: Book) -> Listening {
        let bookmark = self.of(id);
        let speed = bookmark.as_ref().map_or(1.0, |it| it.speed);
        let start = bookmark.map(|it| book.resume(&it.place));
        Listening::new(id.to_owned(), book, speed, start.unwrap_or_default())
    }

    pub fn keep(&self, id: String, bookmark: Bookmark) -> io::Result<()> {
        let mut all = self.lock();
        let met = all.get(&id).and_then(|before| before.met);
        all.insert(id, Kept { bookmark, met });
        files::keep(&self.file, &*all)
    }

    pub(crate) fn met(&self, id: &str) -> Option<Met> {
        self.lock().get(id)?.met
    }

    /// The server of this book and this device know the same place. `bookmark` is that of
    /// the server, when it is the one that is taken.
    pub(crate) fn meet(&self, id: &str, bookmark: Option<Bookmark>, met: Met) -> io::Result<()> {
        let mut all = self.lock();
        let before = all.get(id).map(|before| before.bookmark.clone());
        let Some(bookmark) = bookmark.or(before) else {
            return Ok(());
        };
        let met = Some(met);
        all.insert(id.to_owned(), Kept { bookmark, met });
        files::keep(&self.file, &*all)
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Kept>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
