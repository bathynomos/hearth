//! The servers that the reader linked, and the copies of their books: one for the
//! whole process, which may copy while it has no window.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use bathynomos_kit::covers::Covers;
use bathynomos_kit::downloads::{Progress, Underway};
use bathynomos_kit::network::{self, MobileData};
use bathynomos_kit::servers::Account as _;
use tracing::warn;

use crate::copier::{Copier, Step};
use crate::copies::{Copies, Store};
use crate::drive::Drives;
use crate::marks::Owed;
use crate::server::{Account, Guest, Tunnel};
use crate::shelf::{self, Book, Details, Key, ShelfId};
use crate::shelves::Shelves;
use crate::worker::Kept;

/// Told as [`Copier::start`] says.
type Report = Box<dyn Fn(&Copies, Step) + Send>;

/// Works for the servers of the library, from when each is linked until it is not.
pub(crate) trait Attendant: Send + Sync {
    /// It may be there already.
    fn join(&self, server: ShelfId) -> io::Result<()>;
    fn leave(&self, server: ShelfId);
    /// Forgets what it keeps of the books whose lasting names start like this.
    fn forget(&self, catalogue: &str) -> io::Result<()>;
}

pub struct Library {
    pub(crate) drives: Arc<Drives>,
    shelves: Arc<Shelves>,
    mobile_data: MobileData,
    copying: Mutex<Copying>,
    report: Arc<Mutex<Option<Report>>>,
    /// Where the reader is, until the servers know it.
    owed: Arc<Owed>,
    attendant: Mutex<Option<Weak<dyn Attendant>>>,
}

struct Copying {
    /// By their servers.
    copiers: HashMap<ShelfId, Copier>,
    is_metered: bool,
    allows_metered: bool,
}

impl Copying {
    fn is_held(&self) -> bool {
        self.is_metered && !self.allows_metered
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Library {
    /// Links the servers that are kept, and goes on with the copies.
    pub fn open(
        kept: &Kept,
        store: Store,
        covers: Option<Arc<Covers>>,
        tunnel: Option<Arc<dyn Tunnel>>,
        guest: Option<Arc<dyn Guest>>,
        drives: Arc<Drives>,
    ) -> io::Result<Arc<Self>> {
        let library = Self::new(kept, store, covers, tunnel, guest, drives)?;
        let servers = kept.servers();
        for server in servers.all() {
            library.link(&server.account)?;
        }
        if servers.are_all() {
            library.forget_others();
        }
        Ok(library)
    }

    /// Has no server until one is [linked](Self::link).
    pub fn new(
        kept: &Kept,
        store: Store,
        covers: Option<Arc<Covers>>,
        tunnel: Option<Arc<dyn Tunnel>>,
        guest: Option<Arc<dyn Guest>>,
        drives: Arc<Drives>,
    ) -> io::Result<Arc<Self>> {
        let shelves = Shelves::new(Arc::clone(&drives), store, kept.read()?);
        let shelves = Arc::new(shelves.keeping(covers).through(tunnel).with(guest));
        let mobile_data = kept.mobile_data();
        let library = Arc::new(Self {
            drives,
            shelves,
            copying: Mutex::new(Copying {
                copiers: HashMap::new(),
                is_metered: false,
                allows_metered: mobile_data.is_allowed(),
            }),
            mobile_data,
            report: Arc::default(),
            owed: Arc::new(kept.owed()?),
            attendant: Mutex::new(None),
        });
        let followed = Arc::downgrade(&library);
        network::follow(move |is_metered| {
            if let Some(library) = followed.upgrade() {
                library.meet_network(is_metered);
            }
        });
        Ok(library)
    }

    /// Adds the server of this account, as [`Shelves::link`] does, and goes on with its
    /// copies.
    pub fn link(&self, account: &Account) -> io::Result<ShelfId> {
        let before = self.shelves.of_owner(&account.owner());
        let server = self.shelves.link(account)?;
        if let Some(before) = before {
            self.leave(before);
        }
        self.join(server)?;
        if let Some(attendant) = self.attendant() {
            attendant.join(server)?;
        }
        Ok(server)
    }

    /// Forgets the server of this account, and removes what is kept of it.
    pub fn unlink(&self, account: &Account) -> io::Result<()> {
        let Some(server) = self.shelves.of_owner(&account.owner()) else {
            return Ok(());
        };
        self.remove(server)
    }

    /// The same, by its shelf.
    pub(crate) fn remove(&self, server: ShelfId) -> io::Result<()> {
        self.leave(server);
        let catalogue = self.shelves.catalogue(server);
        let unlinked = self.shelves.unlink(server);
        // The server does not know them, and their names may hold its key.
        let forgotten = catalogue.map_or(Ok(()), |catalogue| {
            let attendant = self.attendant();
            let by_it = attendant.map_or(Ok(()), |it| it.forget(&catalogue));
            self.owed.forget_all(&catalogue).and(by_it)
        });
        unlinked.and(forgotten)
    }

    /// Has the servers worked for from now on, by this one alone.
    pub(crate) fn employ(&self, attendant: &Arc<impl Attendant + 'static>) -> io::Result<()> {
        let weak = Arc::downgrade(attendant);
        *lock(&self.attendant) = Some(weak);
        for server in self.shelves.servers() {
            attendant.join(server)?;
        }
        Ok(())
    }

    fn attendant(&self) -> Option<Arc<dyn Attendant>> {
        lock(&self.attendant).as_ref()?.upgrade()
    }

    pub(crate) fn owed(&self) -> &Arc<Owed> {
        &self.owed
    }

    /// The books of a shelf that are under way, as the reader left them: its server may
    /// not know it yet.
    pub fn started(&self, shelf: ShelfId) -> shelf::Result<Vec<Book>> {
        let mut started = self.shelves.of(shelf)?.started()?;
        self.recall(&mut started);
        started.retain(|book| !book.progress.finished);
        Ok(started)
    }

    /// What a series holds, as the reader left it.
    pub fn details(&self, series: &Key) -> shelf::Result<Details> {
        let mut details = self.shelves.of(series.shelf)?.details(&series.id)?;
        self.recall(&mut details.books);
        Ok(details)
    }

    /// The server may not know yet where the reader is; and the copies are to know
    /// what it does.
    pub(crate) fn recall(&self, books: &mut [Book]) {
        self.owed.recall(&self.shelves, books);
        let shelf = books.first().map(|book| book.key.shelf);
        if let Some(copies) = shelf.and_then(|shelf| self.shelves.copies(shelf))
            && let Err(error) = copies.refresh(books)
        {
            warn!(%error, "the copies do not know where the reader is");
        }
    }

    /// Removes what is kept of the servers that are not linked.
    pub fn forget_others(&self) {
        if let Err(error) = self.shelves.forget_others() {
            warn!(%error, "books that nobody can read are left on this device");
        }
    }

    pub fn shelves(&self) -> &Arc<Shelves> {
        &self.shelves
    }

    /// Calls `report` from now on, as [`Copier::start`] says.
    pub fn watch(&self, report: impl Fn(&Copies, Step) + Send + 'static) {
        *lock(&self.report) = Some(Box::new(report));
    }

    /// Starts to copy from a server.
    fn join(&self, server: ShelfId) -> io::Result<()> {
        let mut copying = lock(&self.copying);
        if let Some((from, copies)) = self.shelves.copied(server) {
            copies.hold(copying.is_held());
            let report = Arc::clone(&self.report);
            let tell = move |copies: &Copies, step| {
                if let Some(report) = &*lock(&report) {
                    report(copies, step);
                }
            };
            let copier = Copier::start(from, copies, Box::new(tell))?;
            copying.copiers.insert(server, copier);
        }
        Ok(())
    }

    fn leave(&self, server: ShelfId) {
        lock(&self.copying).copiers.remove(&server);
        if let Some(attendant) = self.attendant() {
            attendant.leave(server);
        }
    }

    /// Other books of this server are to be copied, or fewer.
    pub fn wake(&self, server: ShelfId) {
        self.shelves.stop_idle(server);
        if let Some(copier) = lock(&self.copying).copiers.get(&server) {
            copier.wake();
        }
    }

    /// The device has a network again: the copies go on now, and not at their next try.
    pub fn reconnect(&self) {
        self.change(|_| {});
    }

    /// What is billed by the byte is left alone, unless the reader allows it.
    pub fn meet_network(&self, is_metered: bool) {
        self.change(|copying| copying.is_metered = is_metered);
    }

    pub fn allows_mobile_data(&self) -> bool {
        lock(&self.copying).allows_metered
    }

    pub fn allow_mobile_data(&self, is_allowed: bool) {
        self.mobile_data.allow(is_allowed);
        self.change(|copying| copying.allows_metered = is_allowed);
    }

    fn change(&self, change: impl FnOnce(&mut Copying)) {
        let mut copying = lock(&self.copying);
        change(&mut copying);
        for (server, copier) in &copying.copiers {
            if let Some(copies) = self.shelves.copies(*server) {
                copies.hold(copying.is_held());
                self.shelves.stop_idle(*server);
                copier.wake();
                self.tell(&copies, Step::UnderWay);
            }
        }
    }

    fn tell(&self, copies: &Copies, step: Step) {
        if let Some(report) = &*lock(&self.report) {
            report(copies, step);
        }
    }

    fn all(&self) -> impl Iterator<Item = (ShelfId, Arc<Copies>)> {
        let servers = self.shelves.servers().into_iter();
        servers.filter_map(|server| Some((server, self.shelves.copies(server)?)))
    }

    /// What is being copied, for who shows it outside the application, with the title
    /// of its series. `None` when there is nothing left to copy, or no room for it.
    pub fn underway(&self) -> Option<Underway> {
        let all: Vec<Underway> = self.all().filter_map(|(_, it)| it.underway()).collect();
        let left = all.iter().map(|it| it.left).sum();
        let mut all = all.into_iter();
        let first = all.next()?;
        let is_copied = |it: &Underway| matches!(it.progress, Progress::Copying(_));
        let shown = if is_copied(&first) {
            first
        } else {
            all.find(is_copied).unwrap_or(first)
        };
        Some(Underway { left, ..shown })
    }

    /// Gives up all the books that are not whole, but for those that are paused.
    pub fn cancel(&self) {
        for (server, copies) in self.all() {
            if let Err(error) = copies.give_up() {
                warn!(%error, "what was given up will be copied");
            }
            self.wake(server);
            self.tell(&copies, Step::Book);
        }
    }
}
