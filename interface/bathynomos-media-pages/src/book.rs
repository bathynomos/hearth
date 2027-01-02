//! What the views see of the book that is read, and what they tell of a finger on it.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bathynomos_controller::buttons::{Button, Repeat};
use bathynomos_design::bridge::Direction as Shown;
use bathynomos_design::navigation::Direction;
use bathynomos_kit::fling::Fling;
use bathynomos_media::title::{Id, Title};
use bathynomos_reader_core::gallery::{self, Limits, Subject};
use bathynomos_reader_core::lectern::{Lectern, Sign};
use bathynomos_reader_core::library::Library;
use bathynomos_reader_core::novel::reading::{Control as TextControl, Novel, Over};
use bathynomos_reader_core::novel::text::{Setting, Step, Theme};
use bathynomos_reader_core::reading::{Beside, Control, Display, Paged, Reading};
use bathynomos_reader_core::shelf::{Book, Cover};
use bathynomos_reader_core::spread::{Placed, USUAL};
use bathynomos_reader_core::state::{Preferences, Unreadable};
use bathynomos_reader_core::worker::Kept;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QPoint, QQmlEngine, QVariant};

use crate::bridge::{MediaSpace, ffi};
use crate::pictures;
use crate::space::MediaSpaceRust;
use crate::told::{Map, list, map, number, text};

/// An enlarged page that goes on alone once the finger has left it.
pub struct Flight {
    fling: Fling,
    started: Instant,
    /// Which way, for a length of one.
    way: (f64, f64),
    gone: f64,
}

impl Flight {
    fn new((x, y): (f64, f64)) -> Option<Self> {
        let speed = x.hypot(y);
        Some(Self {
            fling: Fling::new(speed)?,
            started: Instant::now(),
            way: (x / speed, y / speed),
            gone: 0.0,
        })
    }

    /// How far it went since the last time.
    fn advance(&mut self, after: Duration) -> (f64, f64) {
        let gone = self.fling.place(after);
        let step = gone - self.gone;
        self.gone = gone;
        (self.way.0 * step, self.way.1 * step)
    }
}

impl MediaSpace {
    /// Has the books of `library` open in the pages, and the views of `engine` get what
    /// they show. The preferences are those of a reader who chose nothing yet.
    pub fn open_books(
        mut self: Pin<&mut Self>,
        library: Arc<Library>,
        kept: Kept,
        preferences: Preferences,
        engine: Pin<&mut QQmlEngine>,
    ) -> io::Result<()> {
        let there = self.qt_thread();
        let tell = move |news| {
            there
                .queue(move |mut space| {
                    if let Some(lectern) = &mut space.as_mut().rust_mut().lectern {
                        lectern.learn(news);
                    }
                    space.show_book();
                })
                .is_ok()
        };
        let limits = Limits::default();
        let lectern = Lectern::new(library, kept, preferences, limits, Arc::new(tell))?;
        pictures::provide_pages(engine, Arc::clone(lectern.gallery()));
        self.as_mut().rust_mut().lectern = Some(lectern);
        Ok(())
    }

    /// Opens a book, or the one to go on with in a series. Tells whether it is one.
    pub(crate) fn read(mut self: Pin<&mut Self>, title: &Title) -> bool {
        let (series, book) = match (&title.id, &title.part_of) {
            (Id::BookSeries(series), _) => (series.clone(), None),
            (Id::Book(book), Some(Id::BookSeries(series))) => (series.clone(), Some(book.clone())),
            _ => return false,
        };
        self.as_mut().rust_mut().last_read = Some(Id::BookSeries(series.clone()));
        self.with_lectern(|lectern| lectern.open(series, book));
        true
    }

    /// Where the reader is in the last book is written.
    fn leave_book(self: Pin<&mut Self>) {
        match self.last_read.clone() {
            Some(series) => self.look_again_at(series),
            None => self.read_again(),
        }
    }

    /// Gives a press to the book that is read or on its way. Tells whether there is one.
    pub(crate) fn press_book(self: Pin<&mut Self>, button: Button) -> bool {
        let Some(lectern) = self.lectern.as_ref().filter(|it| it.is_busy()) else {
            return false;
        };
        if !lectern.is_opening() {
            self.with_pages(|pages| pages.press(button));
        } else if button == Button::Back {
            self.with_lectern(Lectern::give_up);
        }
        true
    }

    pub(crate) fn repeat_book(self: Pin<&mut Self>, repeat: Repeat) -> bool {
        if !self.lectern.as_ref().is_some_and(Lectern::is_busy) {
            return false;
        }
        self.with_pages(|pages| pages.repeat(repeat));
        true
    }

    pub(crate) fn release_book(self: Pin<&mut Self>, button: Button) {
        if self.lectern.as_ref().is_some_and(Lectern::is_busy) {
            self.with_pages(|pages| pages.release(button));
        }
    }

    fn with_lectern(mut self: Pin<&mut Self>, act: impl FnOnce(&mut Lectern)) {
        if let Some(lectern) = &mut self.as_mut().rust_mut().lectern {
            act(lectern);
            self.show_book();
        }
    }

    fn with_pages(self: Pin<&mut Self>, act: impl FnOnce(&mut dyn Paged)) {
        self.with_lectern(|lectern| lectern.with_pages(act));
    }

    fn with_pictures(self: Pin<&mut Self>, act: impl FnOnce(&mut Reading)) {
        self.with_lectern(|lectern| lectern.with_pictures(act));
    }

    pub(crate) fn resize(self: Pin<&mut Self>, width: f64, height: f64, density: f64) {
        self.with_lectern(|lectern| lectern.resize((width, height), density));
    }

    pub(crate) fn choose(self: Pin<&mut Self>, button: i32) {
        self.with_pages(|pages| pages.choose(0, place(button)));
    }

    pub(crate) fn change_text(self: Pin<&mut Self>, setting: i32, forward: bool) {
        self.with_lectern(|lectern| {
            lectern.with_novel(|novel| novel.choose(usize::from(!forward), place(setting)));
        });
    }

    pub(crate) fn toggle_controls(self: Pin<&mut Self>) {
        self.with_pages(|pages| pages.toggle_controls());
    }

    pub(crate) fn go_aside(self: Pin<&mut Self>, right: bool) {
        self.with_pages(|pages| pages.go_aside(right));
    }

    pub(crate) fn turn_page(self: Pin<&mut Self>, forward: bool) {
        self.with_pages(|pages| pages.turn(forward));
    }

    pub(crate) fn zoom_at(self: Pin<&mut Self>, zoom: f64, x: f64, y: f64) {
        self.with_pictures(|reading| reading.zoom_at(zoom, (x, y)));
    }

    pub(crate) fn drag(self: Pin<&mut Self>, x: f64, y: f64) {
        self.with_pictures(|reading| reading.drag(x, y));
    }

    pub(crate) fn throw_page(mut self: Pin<&mut Self>, x: f64, y: f64) {
        // The page goes the other way than what is seen of it.
        let flight = Flight::new((-x, -y));
        self.as_mut().set_flying(flight.is_some());
        self.rust_mut().flight = flight;
    }

    pub(crate) fn catch_page(mut self: Pin<&mut Self>) -> bool {
        self.as_mut().set_flying(false);
        self.rust_mut().flight.take().is_some()
    }

    pub(crate) fn fly(mut self: Pin<&mut Self>) {
        let Some(flight) = &mut self.as_mut().rust_mut().flight else {
            return;
        };
        let after = flight.started.elapsed();
        let (x, y) = flight.advance(after);
        if flight.fling.is_over(after) {
            self.as_mut().catch_page();
        }
        self.drag(x, y);
    }

    pub(crate) fn seek_to(self: Pin<&mut Self>, to: i32) {
        self.with_pages(|pages| pages.seek_to(place(to)));
    }

    pub(crate) fn come_back(self: Pin<&mut Self>) {
        self.with_pages(|pages| pages.come_back());
    }

    pub(crate) fn see(self: Pin<&mut Self>, page: i32) {
        self.with_pictures(|reading| reading.see(place(page)));
    }

    pub(crate) fn end(self: Pin<&mut Self>) {
        self.with_pictures(Reading::end);
    }

    pub(crate) fn forget_trouble(self: Pin<&mut Self>) {
        self.set_trouble(ffi::Trouble::NoTrouble);
    }

    pub(crate) fn spread_at(&self, spread: i32) -> Map {
        let Some(lectern) = &self.lectern else {
            return Map::default();
        };
        match (lectern.reading(), lectern.novel()) {
            (Some(reading), _) => told_spread(reading, place(spread)),
            (_, Some(novel)) => told_sheets(novel, place(spread)),
            _ => Map::default(),
        }
    }

    pub(crate) fn pages_at(&self, at: i32) -> QPoint {
        let lectern = self.lectern.as_ref();
        let pages = lectern.and_then(|lectern| match (lectern.reading(), lectern.novel()) {
            (Some(reading), _) => {
                let pages = reading.placed(place(at)).into_iter().map(|it| it.page);
                let pages: Vec<usize> = pages.collect();
                Some((*pages.iter().min()?, *pages.iter().max()?))
            }
            (_, Some(novel)) => {
                let page = novel.number_of_spread(place(at))?.checked_sub(1)?;
                Some((page, page))
            }
            _ => None,
        });
        let (first, last) = pages.unwrap_or_default();
        let shown = |page| i32::try_from(page).unwrap_or(i32::MAX);
        QPoint::new(shown(first), shown(last))
    }

    pub(crate) fn entry_at(&self, entry: i32) -> Map {
        let novel = self.lectern.as_ref().and_then(Lectern::novel);
        novel.map_or_else(Map::default, |it| told_entry(it, place(entry)))
    }

    pub(crate) fn strip_page_at(&self, page: i32) -> Map {
        let reading = self.lectern.as_ref().and_then(Lectern::reading);
        reading.map_or_else(Map::default, |it| told_strip_page(it, place(page)))
    }

    /// Tells the views what changed.
    fn show_book(mut self: Pin<&mut Self>) {
        let mut state = self.as_mut().rust_mut();
        let Some(lectern) = &mut state.lectern else {
            return;
        };
        let signs = lectern.take_signs();
        let is_opening = lectern.is_opening();
        let book = match (lectern.reading(), lectern.novel()) {
            (Some(reading), _) => Some(told_reading(reading)),
            (_, Some(novel)) => Some(told_novel(novel)),
            _ => None,
        };
        let book = book.map(|mut book| {
            if let Some(next) = lectern.beside(Beside::Next) {
                book.insert("next".into(), QVariant::from(&told_book(next)));
            }
            book
        });
        let is_read = book.is_some();
        self.as_mut().set_opening(is_opening);
        self.as_mut().set_book(book.unwrap_or_default());
        if is_read {
            self.as_mut().set_shown(ffi::Shown::BookShows);
        } else if self.shown == ffi::Shown::BookShows {
            self.as_mut().catch_page();
            self.as_mut().show();
        }
        // Once the pages are there.
        for sign in signs {
            match sign {
                Sign::Nudge(direction) => self.as_mut().nudged(shown_direction(direction)),
                Sign::Place(page) => {
                    let page = i32::try_from(page).unwrap_or(i32::MAX);
                    self.as_mut().placed(page);
                }
                Sign::Leap(down) => self.as_mut().leapt(down),
                Sign::Unreadable(why) => self.as_mut().set_trouble(shown_trouble(why)),
                Sign::Kept => self.as_mut().leave_book(),
            }
        }
    }
}

impl MediaSpaceRust {
    /// Whether a book is over the pages.
    pub(crate) fn is_reading(&self) -> bool {
        let lectern = self.lectern.as_ref();
        lectern.is_some_and(|it| it.reading().is_some() || it.novel().is_some())
    }
}

/// A place that a view tells; the first for what it does not know.
pub(crate) fn place(place: i32) -> usize {
    usize::try_from(place).unwrap_or_default()
}

/// Where the reader is, how the pages are shown and the controls over them. `page` stays the same when the pages are only put side by side
/// otherwise, the corner of the screen is at `x` and `y` of the enlarged spread,
/// and a jump left `backPage`, which is at `backPlace` of the bar.
fn told_reading(reading: &Reading) -> Map {
    let seen = reading.seen();
    let first = seen.first().copied().unwrap_or(reading.page());
    let last = seen.last().copied().unwrap_or(first);
    let (x, y) = reading.corner();
    let (goes_on_left, goes_on_right) = reading.goes_on();
    let buttons = reading.buttons();
    // -1 over the buttons, on where the reader is in the book.
    let focus = reading
        .control()
        .and_then(|control| buttons.iter().position(|it| *it == control));
    let focus = focus
        .and_then(|focus| i32::try_from(focus).ok())
        .unwrap_or(-1);
    let heading = reading
        .heading()
        .map_or(0, |down| if down { 1 } else { -1 });
    let buttons = buttons.into_iter();
    let buttons = buttons.map(|button| QVariant::from(&shown_control(button).repr));
    let mut told = map([
        ("book", QVariant::from(&told_book(&reading.book))),
        ("page", number(reading.page())),
        ("first", number(first)),
        ("last", number(last)),
        ("pages", number(reading.page_count())),
        ("spread", number(reading.spread())),
        ("spreads", number(reading.spread_count())),
        ("place", number(reading.spread())),
        ("places", number(reading.spread_count())),
        ("small", QVariant::from(&reading.shows_small_pages())),
        (
            "display",
            QVariant::from(&shown_display(reading.display()).repr),
        ),
        ("rightToLeft", QVariant::from(&reading.is_right_to_left())),
        ("goesLeft", QVariant::from(&reading.goes_left())),
        ("zoom", QVariant::from(&reading.zoom())),
        ("large", QVariant::from(&reading.is_enlarged())),
        ("stripWidth", QVariant::from(&reading.strip_width())),
        ("edition", QVariant::from(&reading.edition())),
        ("x", QVariant::from(&x)),
        ("y", QVariant::from(&y)),
        ("goesOnLeft", QVariant::from(&goes_on_left)),
        ("goesOnRight", QVariant::from(&goes_on_right)),
        ("controls", QVariant::from(&reading.control().is_some())),
        ("focus", QVariant::from(&focus)),
        ("buttons", list(buttons)),
        ("ended", QVariant::from(&reading.has_ended())),
        ("heading", QVariant::from(&heading)),
    ]);
    if let (Some(page), Some(spread)) = (reading.page_before_jump(), reading.spread_before_jump()) {
        told.insert("backPage".into(), number(page));
        told.insert("backPlace".into(), number(spread));
    }
    told
}

/// The same for a novel, whose spreads are counted from where it was opened. `over` its
/// pages may be the `contents` or the `settings` of its text, beside it or not; the
/// numbers of its pages are not there until it is counted.
fn told_novel(novel: &Novel) -> Map {
    let over = novel.over();
    let buttons = novel.buttons();
    let focus = match over {
        None | Some(Over::End) => None,
        Some(Over::Controls(control)) => buttons.iter().position(|it| *it == control),
        Some(Over::Contents(entry)) => Some(entry),
        Some(Over::Text(setting)) => Setting::ALL.iter().position(|it| *it == setting),
    };
    let focus = focus.and_then(|focus| i32::try_from(focus).ok());
    let buttons = buttons.into_iter();
    let buttons = buttons.map(|button| QVariant::from(&shown_text_control(button).repr));
    let look = novel.text();
    let mut told = map([
        ("book", QVariant::from(&told_book(&novel.book))),
        ("isText", QVariant::from(&true)),
        ("page", number(novel.turned())),
        ("spread", number(novel.turned())),
        ("spreads", number(usize::MAX)),
        ("display", QVariant::from(&shown_display(Display::One).repr)),
        ("zoom", QVariant::from(&1.0)),
        ("edition", QVariant::from(&novel.edition())),
        ("x", QVariant::from(&0.0)),
        ("y", QVariant::from(&0.0)),
        (
            "waiting",
            QVariant::from(&novel.seen(novel.turned()).is_empty()),
        ),
        (
            "controls",
            QVariant::from(&matches!(over, Some(Over::Controls(_)))),
        ),
        (
            "contents",
            QVariant::from(&matches!(over, Some(Over::Contents(_)))),
        ),
        (
            "settings",
            QVariant::from(&matches!(over, Some(Over::Text(_)))),
        ),
        ("ended", QVariant::from(&(over == Some(Over::End)))),
        ("beside", QVariant::from(&novel.is_text_beside())),
        // -1 over the buttons, on where the reader is in the book.
        ("focus", QVariant::from(&focus.unwrap_or(-1))),
        ("buttons", list(buttons)),
        ("entries", number(novel.contents().len())),
        ("size", QVariant::from(&look.size())),
        ("margins", number(shown_step(look.margins))),
        ("spacing", number(shown_step(look.spacing))),
        ("paper", QVariant::from(&shown_theme(look.theme).repr)),
        ("isNumbered", QVariant::from(&look.is_counted)),
    ]);
    if let Some((first, last, pages)) = novel.numbers() {
        told.insert("first".into(), number(first.saturating_sub(1)));
        told.insert("last".into(), number(last.saturating_sub(1)));
        told.insert("pages".into(), number(pages));
    }
    if let Some((place, places)) = novel.spreads() {
        told.insert("place".into(), number(place));
        told.insert("places".into(), number(places));
    }
    if let (Some(page), Some(place)) = (novel.page_before_jump(), novel.spread_before_jump()) {
        told.insert("backPage".into(), number(page.saturating_sub(1)));
        told.insert("backPlace".into(), number(place));
    }
    let chapter = novel.chapter();
    if let Some(chapter) = chapter.and_then(|chapter| novel.contents().get(chapter)) {
        told.insert("chapter".into(), text(&chapter.title));
    }
    if let Some(left) = novel.pages_left() {
        told.insert("left".into(), number(left));
    }
    told
}

/// The pages of a novel that are seen together, whose pictures are drawn in the ink that
/// the view adds to their address.
fn told_sheets(novel: &Novel, turned: usize) -> Map {
    let pages = novel.seen(turned).into_iter().map(|it| {
        let picture = gallery::address(&Subject::Text(novel.book.key.clone(), it.sight));
        QVariant::from(&map([
            ("x", QVariant::from(&it.x)),
            ("y", QVariant::from(&0.0)),
            ("width", QVariant::from(&it.width)),
            ("height", QVariant::from(&it.height)),
            ("picture", text(&picture)),
        ]))
    });
    map([("pages", list(pages))])
}

/// Its `name`, how `deep` it is among the others, and its `page` once it is known.
fn told_entry(novel: &Novel, index: usize) -> Map {
    let Some(entry) = novel.contents().get(index) else {
        return Map::default();
    };
    let mut told = map([("name", text(&entry.title)), ("deep", number(entry.depth))]);
    if let Some(page) = novel.page_of_entry(index) {
        told.insert("page".into(), number(page.saturating_sub(1)));
    }
    told
}

/// The `pages` of a spread: where each of them is on the screen before it is enlarged,
/// and the addresses of its picture and of a `small` one, without their width. The
/// corner of the screen is at `x` and `y` when the spread comes to be read.
fn told_spread(reading: &Reading, spread: usize) -> Map {
    let pages = reading.placed(spread).into_iter();
    let pages = pages.map(|Placed { page, at }| {
        let key = &reading.book.key;
        let picture = gallery::address(&Subject::Page(key.clone(), page));
        let small = gallery::address(&Subject::SmallPage(key.clone(), page));
        QVariant::from(&map([
            ("page", number(page)),
            ("x", QVariant::from(&at.x)),
            ("y", QVariant::from(&at.y)),
            ("width", QVariant::from(&at.width)),
            ("height", QVariant::from(&at.height)),
            ("picture", text(&picture)),
            ("small", text(&small)),
        ]))
    });
    let (x, y) = reading.start(spread);
    map([
        ("pages", list(pages)),
        ("x", QVariant::from(&x)),
        ("y", QVariant::from(&y)),
    ])
}

/// The address of the picture, without its width, its height over its width, and how many
/// pixels `wide` it is, 0 when it is not known.
fn told_strip_page(reading: &Reading, page: usize) -> Map {
    let picture = Subject::Page(reading.book.key.clone(), page);
    let size = reading.sizes().get(page).copied().flatten();
    map([
        ("picture", text(&gallery::address(&picture))),
        ("ratio", QVariant::from(&size.unwrap_or(USUAL).ratio())),
        ("wide", number(size.map_or(0, |size| size.width as usize))),
    ])
}

/// What it is called and what it is a part of, and the address of its cover without the
/// width.
fn told_book(book: &Book) -> Map {
    let title = Title::from(book);
    let cover = Subject::Cover(book.key.shelf, Cover::Book(book.key.id.clone()));
    let mut told = map([
        ("name", text(&title.name)),
        ("by", text(&title.by)),
        ("cover", text(&gallery::address(&cover))),
    ]);
    crate::space::tell_number(&mut told, title.number.as_ref());
    told
}

pub(crate) fn shown_direction(direction: Direction) -> i32 {
    match direction {
        Direction::Up => Shown::Up,
        Direction::Down => Shown::Down,
        Direction::Left => Shown::Left,
        Direction::Right => Shown::Right,
    }
    .repr
}

fn shown_display(display: Display) -> ffi::PageLayout {
    match display {
        Display::One => ffi::PageLayout::OnePage,
        Display::Two => ffi::PageLayout::TwoPages,
        Display::Across => ffi::PageLayout::FullWidth,
        Display::Strip => ffi::PageLayout::Strip,
    }
}

fn shown_control(control: Control) -> ffi::Control {
    match control {
        Control::Position => ffi::Control::Position,
        Control::Previous => ffi::Control::PreviousBook,
        Control::Next => ffi::Control::NextBook,
        Control::Return => ffi::Control::Return,
        Control::Display => ffi::Control::DisplayOfPages,
        Control::RightToLeft => ffi::Control::Direction,
        Control::Shift => ffi::Control::Shift,
    }
}

fn shown_text_control(control: TextControl) -> ffi::Control {
    match control {
        TextControl::Position => ffi::Control::Position,
        TextControl::Previous => ffi::Control::PreviousBook,
        TextControl::Next => ffi::Control::NextBook,
        TextControl::Return => ffi::Control::Return,
        TextControl::Contents => ffi::Control::Contents,
        TextControl::Text => ffi::Control::LookOfText,
    }
}

fn shown_step(step: Step) -> usize {
    match step {
        Step::Less => 0,
        Step::Usual => 1,
        Step::More => 2,
    }
}

fn shown_theme(theme: Theme) -> ffi::Paper {
    match theme {
        Theme::Dark => ffi::Paper::DarkPaper,
        Theme::Sepia => ffi::Paper::SepiaPaper,
        Theme::Light => ffi::Paper::LightPaper,
    }
}

fn shown_trouble(why: Unreadable) -> ffi::Trouble {
    match why {
        Unreadable::Damaged => ffi::Trouble::Damaged,
        Unreadable::Unsupported => ffi::Trouble::Unsupported,
        Unreadable::Refused => ffi::Trouble::Refused,
        Unreadable::Unreachable => ffi::Trouble::Unreachable,
        Unreadable::Failed => ffi::Trouble::Failed,
    }
}
