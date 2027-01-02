//! What keeps the titles of some media: a drive, a server, or several together.

use std::sync::Arc;

use crate::space::{Collection, Told};
use crate::title::{Id, Picture};

/// Its calls block, and may be made from several threads.
pub trait Source: Send + Sync {
    /// All that can be read now: what does not answer is left out.
    fn collection(&self) -> Collection;
    /// Opens some of what is new there, for what it tells itself, which may take long.
    /// Whether the collection changed: there may be more to open then.
    fn read_inside(&self) -> bool;
    /// What the page of a title tells; `None` when it is not one of its titles, or is gone.
    fn told(&self, id: &Id) -> Option<Told>;
    /// The player has just left this title: where they are there changed, maybe on a server.
    fn left(&self, _: &Id) {}
    /// The file of a picture.
    fn picture(&self, id: &Id, picture: Picture) -> Option<Vec<u8>>;
}

/// Several as one.
pub struct Together(pub Vec<Arc<dyn Source>>);

impl Source for Together {
    fn collection(&self) -> Collection {
        let mut whole = Collection::default();
        for part in self.0.iter().map(|source| source.collection()) {
            whole.started.extend(part.started);
            whole.held.extend(part.held);
        }
        whole
    }

    fn read_inside(&self) -> bool {
        // Each of them reads, whatever the others had.
        let changed = self.0.iter().filter(|source| source.read_inside());
        changed.count() > 0
    }

    fn told(&self, id: &Id) -> Option<Told> {
        self.0.iter().find_map(|source| source.told(id))
    }

    fn left(&self, id: &Id) {
        for source in &self.0 {
            source.left(id);
        }
    }

    fn picture(&self, id: &Id, picture: Picture) -> Option<Vec<u8>> {
        self.0.iter().find_map(|source| source.picture(id, picture))
    }
}
