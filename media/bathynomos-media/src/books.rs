//! Books and comics, on the drives and on the servers of the reader.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::{io, iter};

use bathynomos_audio_core::server::Trouble;
use bathynomos_kit::servers::Account as _;
use bathynomos_reader_core::drive::Drives;
use bathynomos_reader_core::library::Library;
use bathynomos_reader_core::shelf::{Cover, Error, Key, Result, Series, Shelf, ShelfId};
use bathynomos_reader_core::shelves::Shelves;
use bathynomos_reader_core::state::DRIVES;
use tracing::warn;

use crate::page::Section;
use crate::servers::{self, Account, Served};
use crate::source::Source;
use crate::space::{Collection, Told};
use crate::title::{Id, Picture, Title};

pub struct Books {
    library: Arc<Library>,
    drives: Arc<Drives>,
    /// What each server told at last, by its account.
    served: Mutex<BTreeMap<String, Collection>>,
}

impl Books {
    /// The `drives` are in the library too.
    pub fn new(library: Arc<Library>, drives: Arc<Drives>) -> Self {
        Self {
            library,
            drives,
            served: Mutex::default(),
        }
    }

    fn shelves(&self) -> &Shelves {
        self.library.shelves()
    }

    fn served(&self) -> MutexGuard<'_, BTreeMap<String, Collection>> {
        self.served.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn of(&self, shelf: ShelfId) -> Result<Collection> {
        let held = all(&*self.shelves().of(shelf)?)?;
        // Last: the reader may leave a book meanwhile.
        let started = self.library.started(shelf)?;
        Ok(Collection {
            started: started.iter().map(Title::from).collect(),
            held: held.iter().map(Title::from).collect(),
        })
    }

    fn told(&self, series: &Key) -> Result<Told> {
        let details = self.library.details(series)?;
        let year = details.series.year.map(|year| year.to_string());
        let facts = iter::once(details.authors.join(", "))
            .chain(year)
            .chain(details.genres.first().cloned());
        Ok(Told {
            facts: facts.filter(|fact| !fact.is_empty()).collect(),
            summary: details.summary.clone(),
            is_under_way: details.books.iter().any(|it| it.progress.is_started()),
            // One that is alone is the title itself.
            sections: match details.books.len() {
                0 | 1 => Vec::new(),
                _ => vec![Section::from(&details)],
            },
        })
    }
}

fn all(shelf: &dyn Shelf) -> Result<Vec<Series>> {
    let mut series = Vec::new();
    for place in 0.. {
        let part = shelf.all(None, place)?;
        series.extend(part.series);
        if !part.more {
            break;
        }
    }
    Ok(series)
}

/// What was given, unless it failed, which is only written down.
fn given<T>(result: Result<T>) -> Option<T> {
    result
        .inspect_err(|error: &Error| warn!(%error, "a shelf did not answer"))
        .ok()
}

impl Source for Books {
    fn collection(&self) -> Collection {
        let mut whole = given(self.of(DRIVES)).unwrap_or_default();
        for of_server in self.served().values() {
            whole.started.extend_from_slice(&of_server.started);
            whole.held.extend_from_slice(&of_server.held);
        }
        whole
    }

    fn read_inside(&self) -> bool {
        self.drives.read_inside()
    }

    fn told(&self, id: &Id) -> Option<Told> {
        match id {
            Id::BookSeries(series) => given(self.told(series)),
            _ => None,
        }
    }

    fn left(&self, id: &Id) {
        let Id::BookSeries(series) = id else {
            return;
        };
        let Some(owner) = self.shelves().owner(series.shelf) else {
            return;
        };
        let started = self.library.started(series.shelf);
        if let (Some(started), Some(served)) = (given(started), self.served().get_mut(&owner)) {
            served.started = started.iter().map(Title::from).collect();
        }
    }

    fn picture(&self, id: &Id, picture: Picture) -> Option<Vec<u8>> {
        let (shelf, cover) = match id {
            _ if picture != Picture::Cover => return None,
            Id::BookSeries(key) => (key.shelf, Cover::Series(key.id.clone())),
            Id::Book(key) => (key.shelf, Cover::Book(key.id.clone())),
            _ => return None,
        };
        // Those of the drives are kept by what shows them, if it is worth it.
        given(self.shelves().cover(shelf, &cover, |_| None))
    }
}

impl Served for Books {
    fn link(&self, account: &Account) -> io::Result<()> {
        match account.books() {
            Some(account) => {
                // Another shelf has its books now.
                self.served().remove(&account.owner());
                self.library.link(&account).map(drop)
            }
            None => Ok(()),
        }
    }

    fn unlink(&self, account: &Account) -> io::Result<()> {
        let Some(account) = account.books() else {
            return Ok(());
        };
        self.served().remove(&account.owner());
        self.library.unlink(&account)
    }

    fn forget_others(&self) {
        self.library.forget_others();
    }

    fn ask(&self, account: &Account) -> std::result::Result<bool, Trouble> {
        let owner = account.books().map(|account| account.owner());
        let shelf = owner.and_then(|owner| Some((self.shelves().of_owner(&owner)?, owner)));
        let Some((shelf, owner)) = shelf else {
            return Ok(false);
        };
        let told = self.of(shelf).map_err(|error| match &error {
            Error::Server(error) => servers::trouble(error),
            _ => Trouble::Failed,
        })?;
        let mut served = self.served();
        // The player may have left it meanwhile.
        if self.shelves().of_owner(&owner) != Some(shelf) || served.get(&owner) == Some(&told) {
            return Ok(false);
        }
        served.insert(owner, told);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::io::Write;

    use bathynomos_reader_core::copies::Store;
    use bathynomos_reader_core::worker::Kept;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::title::Medium;

    #[test]
    fn a_directory_of_comics_is_told_as_titles() -> std::result::Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let comics = directory.path().join("comics/Blake");
        fs::create_dir_all(&comics)?;
        for number in 1..=2 {
            let file = fs::File::create(comics.join(format!("Blake 0{number}.cbz")))?;
            let mut comic = ZipWriter::new(file);
            comic.start_file("1.png", SimpleFileOptions::default())?;
            comic.write_all(&[number; 4])?;
            comic.finish()?;
        }
        let kept = Kept::new(directory.path().join("state"));
        let drives = Arc::new(Drives::new(DRIVES, kept.places()?));
        drives.show(&[directory.path().join("comics")]);
        let store = Store::new(directory.path().join("copies"));
        let library = Library::new(&kept, store, None, None, None, Arc::clone(&drives))?;
        let books = Books::new(library, drives);

        let collection = books.collection();
        let [blake] = &collection.held[..] else {
            panic!("{collection:?}");
        };
        assert_eq!((&blake.name[..], blake.medium), ("Blake", Medium::Books));
        assert!(collection.started.is_empty());
        assert!(books.picture(&blake.id, Picture::Cover).is_some());
        let told = Source::told(&books, &blake.id);
        let volumes = told.iter().flat_map(|told| &told.sections[0].entries);
        let volumes: Vec<_> = volumes.filter_map(|entry| entry.title()).collect();
        assert_eq!(volumes.len(), 2);
        assert_eq!(told.as_ref().map(|told| told.is_under_way), Some(false));
        assert_eq!(
            books.picture(&volumes[1].id, Picture::Cover),
            Some(vec![2; 4])
        );
        Ok(())
    }
}
