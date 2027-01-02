//! Performs the orders of the state, on threads: servers and drives are slow.

use std::collections::HashMap;
use std::io;
use std::iter;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use bathynomos_kit::files;
use bathynomos_kit::network::MobileData;
use bathynomos_kit::notes::Notes;
use bathynomos_kit::servers::{Account as _, Servers};
use jiff::Zoned;
use jiff::civil::Date;
use tracing::warn;
use uuid::Uuid;

use crate::copier::Step;
use crate::copies::Copies;
use crate::drive::{self, Place};
use crate::library::{Attendant, Library};
use crate::marks::{Choice, Marks, Owed};
use crate::novel::Novels;
use crate::novel::text::Sheets;
use crate::reading::Habit;
use crate::server::{self, Account, Places};
use crate::shelf::{self, Book, Category, Inside, Key, Part, Progress, Shelf, ShelfId};
use crate::shelves::Shelves;
use crate::state::{DRIVES, HomeRows, News, Opened, Order, Preferences, Request};

/// How many orders are performed at once for each shelf: one that does not answer keeps
/// none of the others waiting.
const WORKERS: usize = 3;

/// How many genres have a row on the home screen, and how many are asked for: one
/// with fewer series is not worth its place.
const MOST_GENRES: usize = 5;
const MOST_GENRES_ASKED: usize = 12;
const FEWEST_OF_GENRE: usize = 4;

const SERVERS: &str = "servers.json";
const PREFERENCES: &str = "preferences.json";
const PLACES: &str = "places.json";
/// Of the books of the catalogues.
const READ: &str = "read.json";
const INSIDES: &str = "insides.json";
const HABITS: &str = "habits.json";
const MARKS: &str = "marks.json";
const NOVELS: &str = "novels.json";
const COUNTS: &str = "counts";
const ACTIVITY: &str = "activity";

/// Passes the news to the window; false once it has closed.
pub type Tell = Arc<dyn Fn(News) -> bool + Send + Sync>;

/// The directory where the application keeps things, and what is there.
pub struct Kept(PathBuf);

impl Kept {
    pub fn new(directory: PathBuf) -> Self {
        Self(directory)
    }

    /// The servers that are linked.
    pub fn servers(&self) -> Servers<Account> {
        Servers::open(self.0.join(SERVERS))
    }

    /// Whether the copies may use it.
    pub fn mobile_data(&self) -> MobileData {
        MobileData::new(&self.0)
    }

    pub fn preferences(&self) -> io::Result<Option<Preferences>> {
        files::read(&self.0.join(PREFERENCES))
    }

    /// Where the books of the drives were left.
    pub fn places(&self) -> io::Result<Notes<Place>> {
        Notes::open(self.0.join(PLACES))
    }

    /// What the books of the drives tell.
    pub fn insides(&self) -> io::Result<Notes<drive::Inside>> {
        Notes::open(self.0.join(INSIDES))
    }

    pub fn habits(&self) -> io::Result<Notes<Habit>> {
        Notes::open(self.0.join(HABITS))
    }

    /// Where the books were left of the servers that cannot be told.
    pub fn read(&self) -> io::Result<Places> {
        Places::open(self.0.join(READ))
    }

    /// What was counted of the novels.
    pub fn counts(&self) -> PathBuf {
        self.0.join(COUNTS)
    }

    /// What was read, day by day.
    pub(crate) fn activity(&self) -> PathBuf {
        self.0.join(ACTIVITY)
    }

    /// What the servers have not heard yet, and the last places in their novels.
    pub(crate) fn owed(&self) -> io::Result<Owed> {
        let marks = Notes::open(self.0.join(MARKS))?;
        Ok(Owed::new(marks, Notes::open(self.0.join(NOVELS))?))
    }
}

/// How long the application waits for the last marks before it closes.
const CLOSE_WITHIN: Duration = Duration::from_secs(3);

/// The threads end with it.
pub struct Workers {
    desks: Desks,
    /// What is written, in its order; `None` once it closes.
    writer: Option<Sender<Order>>,
    /// Closed once all is written, and told to the servers.
    written: Receiver<()>,
}

struct Desk {
    library: Arc<Library>,
    shelves: Arc<Shelves>,
    novels: Arc<Novels>,
    kept: Kept,
    habits: Mutex<Notes<Habit>>,
    servers: Mutex<Servers<Account>>,
    /// The genres of each server that have a row, which are others each day.
    genres: Mutex<HashMap<ShelfId, (Date, Vec<Category>)>>,
    tell: Tell,
}

/// Where the orders about each shelf go, whose threads end with it.
type Desks = Arc<Mutex<HashMap<ShelfId, Sender<Order>>>>;

fn desks(desks: &Desks) -> MutexGuard<'_, HashMap<ShelfId, Sender<Order>>> {
    desks.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What works for the servers beside that, each on its own.
struct Attendants {
    desk: Arc<Desk>,
    desks: Desks,
    marks: Mutex<HashMap<ShelfId, Marks>>,
    /// Dropped by the last of those that tell the servers.
    done: Sender<()>,
}

/// Has the orders about a shelf performed, on threads of their own.
fn attend(desk: &Arc<Desk>) -> io::Result<Sender<Order>> {
    let (slow, orders) = mpsc::channel();
    let orders = Arc::new(Mutex::new(orders));
    for _ in 0..WORKERS {
        let (desk, orders) = (Arc::clone(desk), Arc::clone(&orders));
        thread::Builder::new()
            .name("worker".to_owned())
            .spawn(move || {
                while let Some(order) = next(&orders) {
                    if desk.perform(order).is_some_and(|news| !(desk.tell)(news)) {
                        return;
                    }
                }
            })?;
    }
    Ok(slow)
}

impl Attendants {
    fn marks(&self) -> MutexGuard<'_, HashMap<ShelfId, Marks>> {
        self.marks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Attendant for Attendants {
    fn join(&self, server: ShelfId) -> io::Result<()> {
        let mut marks = self.marks();
        if marks.contains_key(&server) {
            return Ok(());
        }
        let desk = &self.desk;
        let heard = Arc::clone(&desk.tell);
        let of_server = Marks::open(
            Arc::clone(desk.library.owed()),
            Arc::clone(&desk.shelves),
            server,
            Box::new(move || {
                heard(News::Heard(server));
            }),
            self.done.clone(),
        )?;
        desks(&self.desks).insert(server, attend(desk)?);
        marks.insert(server, of_server);
        Ok(())
    }

    fn leave(&self, server: ShelfId) {
        desks(&self.desks).remove(&server);
        self.marks().remove(&server);
        self.desk.chosen().remove(&server);
    }

    fn forget(&self, catalogue: &str) -> io::Result<()> {
        self.desk.habits().forget_all(catalogue)
    }
}

impl Workers {
    pub fn start(
        library: Arc<Library>,
        novels: Arc<Novels>,
        kept: Kept,
        servers: Servers<Account>,
        habits: Notes<Habit>,
        tell: Tell,
    ) -> io::Result<Self> {
        let (done, written) = mpsc::channel();
        let desk = Arc::new(Desk {
            servers: Mutex::new(servers),
            genres: Mutex::default(),
            shelves: Arc::clone(library.shelves()),
            library,
            novels,
            kept,
            habits: Mutex::new(habits),
            tell,
        });
        let desks = Desks::default();
        self::desks(&desks).insert(DRIVES, attend(&desk)?);
        let attendants = Arc::new(Attendants {
            desk: Arc::clone(&desk),
            desks: Arc::clone(&desks),
            marks: Mutex::default(),
            done,
        });
        let (owed, shelves) = (Arc::clone(desk.library.owed()), Arc::clone(&desk.shelves));
        let tell = Arc::clone(&desk.tell);
        desk.library.watch(move |copies, step| {
            tell(match step {
                Step::UnderWay => News::Copying(copies.shelf(), copies.states()),
                Step::Book => copied(copies, &owed, &shelves),
            });
        });
        desk.library.employ(&attendants)?;
        let (writer, orders) = mpsc::channel();
        thread::Builder::new()
            .name("writer".to_owned())
            .spawn(move || desk.write(&orders, &attendants))?;
        Ok(Self {
            desks,
            writer: Some(writer),
            written,
        })
    }

    pub fn send(&self, order: Order) {
        // The threads last as long as this.
        match order.is_about() {
            Some(shelf) => {
                let desks = desks(&self.desks);
                // Any other tells that a server is gone.
                if let Some(desk) = desks.get(&shelf).or_else(|| desks.get(&DRIVES)) {
                    let _ = desk.send(order);
                }
            }
            None => {
                if let Some(writer) = &self.writer {
                    let _ = writer.send(order);
                }
            }
        }
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.writer = None;
        if self.written.recv_timeout(CLOSE_WITHIN) == Err(RecvTimeoutError::Timeout) {
            warn!("the servers will be told at the next start where the reader is");
        }
    }
}

/// The last series of each of these categories, and the last failure of the shelf,
/// which may leave some out.
fn latest(
    shelf: &dyn Shelf,
    categories: Vec<Category>,
    most: usize,
    fewest: usize,
) -> (Vec<(Category, Part)>, Option<shelf::Error>) {
    let mut rows = Vec::new();
    let mut failure = None;
    for category in categories {
        if rows.len() == most {
            break;
        }
        match shelf.latest(Some(&category)) {
            Ok(part) if part.series.len() < fewest => {}
            Ok(part) => rows.push((category, part)),
            Err(error) => {
                warn!(%error, "some series of the server are not shown");
                let is_away = matches!(error, shelf::Error::Server(server::Error::Unreachable(_)));
                failure = Some(error);
                // Each of the others would be waited for in vain.
                if is_away {
                    break;
                }
            }
        }
    }
    (rows, failure)
}

/// What there is on this device, with where the reader left it there.
fn copied(copies: &Copies, owed: &Owed, shelves: &Shelves) -> News {
    let mut copied = copies.copied();
    owed.recall(shelves, &mut copied.started);
    News::Copies(copies.shelf(), copied)
}

fn next(orders: &Mutex<Receiver<Order>>) -> Option<Order> {
    let orders = orders.lock().unwrap_or_else(PoisonError::into_inner);
    orders.recv().ok()
}

impl Desk {
    fn habits(&self) -> MutexGuard<'_, Notes<Habit>> {
        self.habits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn perform(&self, order: Order) -> Option<News> {
        let shelf = |id: ShelfId| self.shelves.of(id);
        Some(match order {
            Order::Home(request, id) => {
                // Here before the server answers, if it does.
                self.tell_copies(id);
                News::Home(request, id, self.home(id))
            }
            Order::Started(request, id) => {
                self.tell_copies(id);
                let started = self.library.started(id).map(|started| HomeRows {
                    started,
                    ..HomeRows::default()
                });
                News::Home(request, id, started)
            }
            Order::Part {
                request,
                shelf: id,
                category,
                part,
            } => {
                let result = shelf(id).and_then(|it| it.all(category.as_ref(), part));
                News::Part(request, part, result)
            }
            Order::Genres(request, id) => match self.genres(id) {
                Ok(genres) => News::Genres(request, genres),
                Err(error) => {
                    warn!(%error, "the genres of the server are not shown");
                    return None;
                }
            },
            Order::About(key) => match shelf(key.shelf).and_then(|it| it.open(&key.id)) {
                Ok(Inside::Books(details)) => News::About(key, (*details).into()),
                Ok(Inside::Series(_)) => return None,
                Err(error) => {
                    warn!(%error, "nothing more is told about a series");
                    return None;
                }
            },
            Order::Search {
                request,
                shelf,
                words,
            } => {
                let (found, failure) = self.shelves.search(shelf, &words);
                News::Search(request, shelf, found, failure)
            }
            Order::Details(request, key) => {
                let mut inside = shelf(key.shelf).and_then(|it| it.open(&key.id));
                if let Ok(Inside::Books(details)) = &mut inside {
                    self.library.recall(&mut details.books);
                }
                News::Details(request, inside)
            }
            Order::Find { request, address } => News::Found(request, self.shelves.find(&address)),
            Order::FindOther {
                request,
                account,
                address,
            } => {
                let found = self.shelves.find_other(&account, &address);
                News::SignedIn(request, found)
            }
            Order::SignIn {
                request,
                found,
                name,
                password,
            } => News::SignedIn(request, self.shelves.sign_in(&found, &name, &password.0)),
            _ => return None,
        })
    }

    /// Has a book opened on a thread of its own: it may take long to come, and the
    /// reader may give it up for another.
    fn open(self: &Arc<Self>, request: Request, book: Book) {
        let key = book.key.clone();
        if let Ok(shelf) = self.shelves.of(key.shelf) {
            shelf.hold(&key.id);
        }
        self.novels.hold(&key);
        let desk = Arc::clone(self);
        let opening = thread::Builder::new().name("opening".to_owned());
        let opening = opening.spawn(move || {
            let opened = desk.opened(&book);
            (desk.tell)(News::Pages(request, book.key, opened))
        });
        if let Err(error) = opening {
            (self.tell)(News::Pages(request, key, Err(error.into())));
        }
    }

    /// Has a server that is not linked yet asked, on a thread of its own: another
    /// address may be tried before this one answers.
    fn look_for(self: &Arc<Self>, order: Order) -> io::Result<()> {
        let desk = Arc::clone(self);
        let looking = thread::Builder::new().name("looking".to_owned());
        looking.spawn(move || desk.perform(order).map(|news| (desk.tell)(news)))?;
        Ok(())
    }

    fn opened(&self, book: &Book) -> shelf::Result<Opened> {
        let Key { shelf, id } = &book.key;
        let shelf = self.shelves.of(*shelf)?;
        if book.is_novel {
            let outline = self.novels.open(&book.key, shelf.novel(id)?)?;
            let is_exact = book.progress.spot.is_some() || !book.progress.is_started();
            let spot = if is_exact { Ok(None) } else { shelf.spot(id) };
            return Ok(Opened::Novel(
                outline,
                spot.unwrap_or_else(|error| {
                    warn!(%error, "it is only known about where the reader is");
                    None
                }),
            ));
        }
        let pages = shelf.pages(id)?;
        let name = self.shelves.lasting_name(&book.series);
        let habit = name.and_then(|name| self.habits().of(&name));
        Ok(Opened::Pictures(pages, habit.unwrap_or_default()))
    }

    fn lay(
        &self,
        request: Request,
        book: shelf::Key,
        sheets: Sheets,
        parts: Vec<usize>,
    ) -> shelf::Result<()> {
        let tell = Arc::clone(&self.tell);
        let tell = move |told| tell(News::Laid(request, told));
        self.novels
            .lay(request, book, sheets.layout(), parts, Box::new(tell))
    }

    fn servers(&self) -> MutexGuard<'_, Servers<Account>> {
        self.servers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Links the server of this account, in the place of the one `before`, if any.
    fn link(&self, account: Account, before: Option<ShelfId>) -> shelf::Result<()> {
        let owner = account.owner();
        let is_other = |id: &ShelfId| self.shelves.owner(*id).as_ref() != Some(&owner);
        let moved = before.filter(is_other);
        let before = before.and_then(|id| self.shelves.owner(id));
        let replaced: Vec<ShelfId> = moved
            .into_iter()
            .chain(self.shelves.of_owner(&owner))
            .collect();
        let id = self.library.link(&account)?;
        let kept = self.servers().link(account.clone(), before.as_deref());
        if let Err(error) = kept {
            warn!(%error, "this server will have to be linked again");
        }
        (self.tell)(News::Linked {
            shelf: id,
            replaced,
            account,
        });
        // The reader does not wait for that.
        Ok(moved.map_or(Ok(()), |moved| self.library.remove(moved))?)
    }

    fn tell_copies(&self, id: ShelfId) {
        if let Some(copies) = self.shelves.copies(id) {
            (self.tell)(copied(&copies, self.library.owed(), &self.shelves));
        }
    }

    /// Changes what is kept of a server on this device.
    fn change_copies(
        &self,
        id: ShelfId,
        change: impl FnOnce(&Copies) -> shelf::Result<()>,
    ) -> shelf::Result<()> {
        let copies = self.shelves.copies(id).ok_or(shelf::Error::Gone)?;
        let changed = change(&copies);
        self.tell_copies(id);
        self.library.wake(id);
        changed
    }

    fn home(&self, id: ShelfId) -> shelf::Result<HomeRows> {
        let started = self.library.started(id)?;
        let shelf = self.shelves.of(id)?;
        if id == DRIVES {
            let latest = vec![(None, shelf.latest(None)?)];
            return Ok(HomeRows { started, latest });
        }
        let (latest, failure) = latest(&*shelf, shelf.libraries()?, usize::MAX, 0);
        let latest = latest
            .into_iter()
            .map(|(library, part)| (Some(library), part));
        match failure {
            Some(error) if latest.len() == 0 => Err(error),
            _ => Ok(HomeRows {
                started,
                latest: latest.collect(),
            }),
        }
    }

    /// The series of some genres. Once they are chosen, the others are not asked
    /// for again that day.
    fn genres(&self, id: ShelfId) -> shelf::Result<Vec<(Category, Part)>> {
        let shelf = self.shelves.of(id)?;
        let day = Zoned::now().date();
        let chosen = self.chosen().get(&id).cloned();
        let chosen = chosen
            .filter(|(on, _)| *on == day)
            .map(|(_, chosen)| chosen);
        if let Some(chosen) = chosen {
            return match latest(&*shelf, chosen, MOST_GENRES, 1) {
                (rows, Some(error)) if rows.is_empty() => Err(error),
                (rows, _) => Ok(rows),
            };
        }
        let mut genres = shelf.genres()?;
        genres.sort_by_cached_key(|genre| {
            Uuid::new_v5(
                &Uuid::NAMESPACE_OID,
                format!("{day} {}", genre.id).as_bytes(),
            )
        });
        genres.truncate(MOST_GENRES_ASKED);
        let (rows, failure) = latest(&*shelf, genres, MOST_GENRES, FEWEST_OF_GENRE);
        match failure {
            Some(error) if rows.is_empty() => Err(error),
            // Others may do the next time.
            Some(_) => Ok(rows),
            None => {
                // A server that is still reading its books may have more soon.
                if !rows.is_empty() {
                    let chosen = rows.iter().map(|(genre, _)| genre.clone()).collect();
                    self.chosen().insert(id, (day, chosen));
                }
                Ok(rows)
            }
        }
    }

    fn chosen(&self) -> MutexGuard<'_, HashMap<ShelfId, (Date, Vec<Category>)>> {
        self.genres.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sign_out(&self, id: ShelfId) -> shelf::Result<()> {
        let owner = self.shelves.owner(id).ok_or(shelf::Error::Gone)?;
        let unlinked = self.servers().unlink(&owner);
        Ok(self.library.remove(id).and(unlinked)?)
    }

    fn keep(&self, file: &str, content: &impl serde::Serialize) {
        if let Err(error) = files::keep(&self.kept.0.join(file), content) {
            warn!(%error, file, "this will have to be chosen again");
        }
    }

    fn rename(&self, id: ShelfId, name: Option<String>) -> shelf::Result<()> {
        let owner = self.shelves.owner(id).ok_or(shelf::Error::Gone)?;
        Ok(self.servers().rename(&owner, name)?)
    }

    /// Notes a place in a book, with `note` for a server.
    fn mark(
        &self,
        book: &shelf::Key,
        progress: Progress,
        attendants: &Attendants,
        note: impl FnOnce(&Marks, &str) -> io::Result<()>,
    ) -> shelf::Result<()> {
        if book.shelf == DRIVES {
            return self.shelves.of(DRIVES)?.mark(&book.id, progress);
        }
        let name = self.shelves.lasting_name(book).ok_or(shelf::Error::Gone)?;
        {
            let marks = attendants.marks();
            note(marks.get(&book.shelf).ok_or(shelf::Error::Gone)?, &name)?;
        }
        match self.shelves.copies(book.shelf) {
            Some(copies) => copies.mark(&book.id, progress),
            None => Ok(()),
        }
    }

    /// Writes where the reader is, and what they chose. The books are opened and
    /// closed there too, in the order that the reader does it.
    fn write(self: &Arc<Self>, orders: &Receiver<Order>, attendants: &Attendants) {
        for order in without_passed(orders) {
            let written = match order {
                Order::Mark {
                    book,
                    progress,
                    seen,
                } => self.mark(&book, progress, attendants, |marks, name| {
                    marks.keep(name, progress, seen)
                }),
                Order::Choose { book, choice, seen } => {
                    let (Choice::Here(progress) | Choice::Elsewhere(progress)) = choice;
                    self.mark(&book, progress, attendants, |marks, name| {
                        marks.choose(name, choice, seen)
                    })
                }
                Order::Copy(details, books) => {
                    self.change_copies(details.series.key.shelf, |it| it.want(&details, &books))
                }
                Order::Uncopy(series, books) => {
                    self.change_copies(series.shelf, |it| it.drop_books(&series.id, &books))
                }
                Order::Arrange(server, order) => {
                    self.change_copies(server, |it| it.arrange(&order))
                }
                Order::Pause(server, books, is_paused) => {
                    self.change_copies(server, |it| it.pause(&books, is_paused))
                }
                Order::UncopySeries(series) => {
                    self.change_copies(series.shelf, |it| it.drop_series(&series.id))
                }
                Order::Link { account, before } => self.link(account, before).inspect_err(|_| {
                    (self.tell)(News::NotLinked);
                }),
                Order::SignOut(server) => self.sign_out(server),
                Order::Rename(server, name) => self.rename(server, name),
                Order::Habit(series, habit) => self
                    .shelves
                    .lasting_name(&series)
                    .ok_or(shelf::Error::Gone)
                    .and_then(|name| Ok(self.habits().keep(&name, habit)?)),
                Order::AllowMobileData(is_allowed) => {
                    self.library.allow_mobile_data(is_allowed);
                    Ok(())
                }
                Order::Keep(preferences) => {
                    self.keep(PREFERENCES, &preferences);
                    Ok(())
                }
                Order::Find { .. } | Order::FindOther { .. } | Order::SignIn { .. } => {
                    self.look_for(order).map_err(shelf::Error::from)
                }
                Order::Pages { request, book } => {
                    self.open(request, book);
                    Ok(())
                }
                Order::Close(book) => {
                    // A server that was signed out of has closed its own.
                    if let Ok(shelf) = self.shelves.of(book.shelf) {
                        shelf.close(&book.id);
                    }
                    self.novels.close(&book);
                    Ok(())
                }
                Order::Lay {
                    request,
                    book,
                    sheets,
                    parts,
                } => self.lay(request, book, sheets, parts),
                Order::Settle(shelf) => {
                    (self.tell)(News::Settled(shelf));
                    Ok(())
                }
                _ => Ok(()),
            };
            if let Err(error) = written {
                warn!(%error, "what the reader did last is not kept");
            }
        }
    }
}

/// The orders, without the places that the reader has left by now: many pages may be
/// turned while one is written.
fn without_passed(orders: &Receiver<Order>) -> impl Iterator<Item = Order> {
    let mut next = None;
    iter::from_fn(move || {
        loop {
            let order = next.take().or_else(|| orders.recv().ok())?;
            next = orders.try_recv().ok();
            let is_passed = match (&order, &next) {
                (Order::Mark { book, .. }, Some(Order::Mark { book: next, .. })) => book == next,
                _ => false,
            };
            if !is_passed {
                return Some(order);
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_of_the_places_that_wait_is_written() {
        let (orders, waiting) = mpsc::channel();
        let mark = |book: &str, page| Order::Mark {
            book: Key {
                shelf: DRIVES,
                id: book.to_owned(),
            },
            progress: Progress {
                page,
                ..Progress::default()
            },
            seen: None,
        };
        for order in [
            mark("a", 1),
            mark("a", 2),
            mark("b", 3),
            mark("a", 4),
            Order::Settle(DRIVES),
            mark("a", 5),
            mark("a", 6),
        ] {
            assert!(orders.send(order).is_ok());
        }
        drop(orders);
        let written = without_passed(&waiting).map(|order| match order {
            Order::Mark { progress, .. } => Some(progress.page),
            _ => None,
        });
        let written: Vec<_> = written.collect();
        assert_eq!(written, [Some(2), Some(3), Some(4), None, Some(6)]);
    }
}
