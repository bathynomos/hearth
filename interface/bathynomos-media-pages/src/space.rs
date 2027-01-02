//! What the views see of the pages of the player, and what they tell of a finger.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use bathynomos_controller::buttons::{Button, Buttons, Device};
use bathynomos_controller::labels::Labels;
use bathynomos_design::bridge::ButtonLabels;
use bathynomos_design::text_entry::{Button as Key, Input, TextEntryView};
use bathynomos_kit::worker::Worker;
use bathynomos_media::page::{About, Action, Entry, Heading, Page, Section};
use bathynomos_media::servers::Line;
use bathynomos_media::source::Source;
use bathynomos_media::space::{Ask, Outcome, Space};
use bathynomos_media::title::{Id, Medium, Number, Picture, Pictures, Title};
use bathynomos_reader_core::lectern::Lectern;
use cxx::UniquePtr;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QPoint, QQmlEngine, QString, QUrl, QVariant};
use jiff::Timestamp;

use crate::book::Flight;
use crate::bridge::{MediaSpace, ffi};
use crate::film::Room;
use crate::linking::{self, Linking};
use crate::pictures::{self, Addresses};
use crate::search::Search;
use crate::sound::Sound;
use crate::told::{List, Map, list, map, number, text};
use crate::typing::{Purpose, Typing, shown_trouble, wait};

/// How many covers tell of a medium.
const SAMPLE: usize = 3;

/// Of the sections that the views have.
type Seen = Option<Arc<[Section]>>;

pub struct MediaSpaceRust {
    pub(crate) space: Space,
    reading: Option<Reading>,
    /// What the program does of what the player asks.
    addresses: Arc<Mutex<Addresses>>,
    seen: [Seen; 4],
    /// What is new was opened once.
    is_read: bool,
    pub(crate) buttons: Buttons,
    pub(crate) started: Instant,
    /// Where podcasts are looked for, once there can be some.
    pub(crate) search: Option<Search>,
    /// Where the servers are linked, once some can be.
    pub(crate) linking: Option<Linking>,
    /// What is typed, and how many answers were waited for.
    pub(crate) typing: Option<Typing>,
    pub(crate) asked: u64,
    /// The answer that the player waits for, by its number.
    pub(crate) awaited: Option<u64>,
    pub(crate) text_entry: UniquePtr<TextEntryView>,
    /// Where the books are read, once there are some.
    pub(crate) lectern: Option<Lectern>,
    /// The series of the last book that was opened.
    pub(crate) last_read: Option<Id>,
    pub(crate) flight: Option<Flight>,
    /// Where the music plays, once there is some.
    pub(crate) stage: Option<Sound>,
    /// Where the films play, once there are some.
    pub(crate) room: Option<Room>,
    pub(crate) shown: ffi::Shown,
    pub(crate) waiting: bool,
    pub(crate) home: List,
    pub(crate) medium: List,
    pub(crate) title: List,
    pub(crate) listed: List,
    pub(crate) listing: ffi::Listing,
    pub(crate) purpose: ffi::Purpose,
    pub(crate) server: QString,
    pub(crate) home_focus: QPoint,
    pub(crate) medium_focus: QPoint,
    pub(crate) title_focus: QPoint,
    pub(crate) listed_focus: QPoint,
    pub(crate) search_trouble: ffi::Trouble,
    pub(crate) searching: bool,
    pub(crate) sought: QString,
    pub(crate) following: bool,
    pub(crate) media: List,
    pub(crate) open_medium: ffi::Medium,
    pub(crate) about: Map,
    pub(crate) columns: i32,
    pub(crate) button_labels: i32,
    pub(crate) confirms_right: bool,
    pub(crate) ticking: bool,
    pub(crate) opening: bool,
    pub(crate) trouble: ffi::Trouble,
    pub(crate) removal_focus: i32,
    pub(crate) book: Map,
    pub(crate) sound: Map,
    pub(crate) sound_entries: List,
    pub(crate) sound_place: f64,
    pub(crate) film: Map,
    pub(crate) film_entries: List,
    pub(crate) film_place: f64,
    pub(crate) film_screen: QVariant,
    pub(crate) flying: bool,
}

/// Where the titles come from, and the thread that waits for it.
struct Reading {
    source: Arc<dyn Source>,
    worker: Worker,
    /// Opens what is new, which may take long.
    opener: Worker,
}

impl Default for MediaSpaceRust {
    fn default() -> Self {
        let nowhere = || QPoint::new(-1, -1);
        Self {
            space: Space::default(),
            reading: None,
            addresses: Arc::default(),
            seen: [None, None, None, None],
            is_read: false,
            buttons: Buttons::default(),
            started: Instant::now(),
            search: None,
            linking: None,
            typing: None,
            asked: 0,
            awaited: None,
            text_entry: TextEntryView::create(),
            lectern: None,
            last_read: None,
            flight: None,
            stage: None,
            room: None,
            shown: ffi::Shown::HomeShows,
            waiting: true,
            home: List::default(),
            medium: List::default(),
            title: List::default(),
            listed: List::default(),
            listing: ffi::Listing::FoundPodcasts,
            purpose: ffi::Purpose::ForPodcast,
            server: QString::default(),
            home_focus: nowhere(),
            medium_focus: nowhere(),
            title_focus: nowhere(),
            listed_focus: nowhere(),
            search_trouble: ffi::Trouble::NoTrouble,
            searching: false,
            sought: QString::default(),
            following: false,
            media: List::default(),
            open_medium: ffi::Medium::Films,
            about: Map::default(),
            columns: 1,
            button_labels: shown_labels(Labels::Position),
            confirms_right: false,
            ticking: false,
            opening: false,
            trouble: ffi::Trouble::NoTrouble,
            removal_focus: linking::UNASKED,
            book: Map::default(),
            sound: Map::default(),
            sound_entries: List::default(),
            sound_place: 0.0,
            film: Map::default(),
            film_entries: List::default(),
            film_place: 0.0,
            film_screen: QVariant::default(),
            flying: false,
        }
    }
}

impl MediaSpace {
    /// Has the pages show what `source` has, and the views of `engine` get its covers.
    pub fn open(
        mut self: Pin<&mut Self>,
        source: Arc<dyn Source>,
        engine: Pin<&mut QQmlEngine>,
    ) -> io::Result<()> {
        let worker = Worker::new("media")?;
        let opener = Worker::new("media-inside")?;
        let mut state = self.as_mut().rust_mut();
        state.reading = Some(Reading {
            source: Arc::clone(&source),
            worker,
            opener,
        });
        pictures::provide_covers(engine, source, Arc::clone(&state.addresses))?;
        self.as_mut().read_again();
        self.read_inside();
        Ok(())
    }

    /// Has the source open what is new there.
    fn read_inside(self: Pin<&mut Self>) {
        let there = self.qt_thread();
        let Some(Reading { source, opener, .. }) = &self.rust().reading else {
            return;
        };
        let source = Arc::clone(source);
        opener.run(move || {
            let has_changed = source.read_inside();
            // The window may have closed.
            let _ = there.queue(move |mut this| {
                let was_read = std::mem::replace(&mut this.as_mut().rust_mut().is_read, true);
                if has_changed || !was_read {
                    this.as_mut().read_again();
                }
                if has_changed {
                    this.read_inside();
                }
            });
        });
    }

    /// What the player has may have changed.
    pub fn read_again(mut self: Pin<&mut Self>) {
        let there = self.qt_thread();
        let Some(Reading { source, worker, .. }) = &self.rust().reading else {
            return;
        };
        let source = Arc::clone(source);
        let pages = self.rust().space.pages().iter();
        let titles: Vec<Id> = pages
            .filter_map(|page| match &page.about {
                About::Title(title) => Some(title.id.clone()),
                _ => None,
            })
            .collect();
        worker.run(move || {
            let collection = source.collection();
            let is_empty = collection.held.is_empty();
            // The window may have closed, here and below.
            let _ = there.queue(move |mut this| {
                // What is not open yet may be all that there is.
                if !this.is_read && is_empty {
                    return;
                }
                let mut state = this.as_mut().rust_mut();
                state.space.renew(collection, Timestamp::now());
                this.as_mut().set_waiting(false);
                this.show();
            });
        });
        for id in titles {
            self.as_mut().tell(id);
        }
    }

    /// The same, once the player has left this title: where they are there may be told by a
    /// server.
    pub(crate) fn look_again_at(self: Pin<&mut Self>, title: Id) {
        let there = self.qt_thread();
        let Some(Reading { source, .. }) = &self.rust().reading else {
            return;
        };
        let source = Arc::clone(source);
        let is_asked = wait(move || {
            source.left(&title);
            // The window may have closed.
            let _ = there.queue(Self::read_again);
        });
        if !is_asked {
            self.read_again();
        }
    }

    /// A button went down. What is held repeats until [`release`](Self::release).
    pub fn press(mut self: Pin<&mut Self>, device: Device, button: Button) {
        if self.as_mut().press_film(device, button) {
            return;
        }
        let mut state = self.as_mut().rust_mut();
        let now = state.started.elapsed();
        let acts = state.buttons.press(device, button, now);
        // What is typed follows every finger.
        if self.as_mut().press_typing(button) {
            self.as_mut().rust_mut().buttons.give_away(device);
        } else if acts {
            let mut state = self.as_mut().rust_mut();
            let turns = matches!(button, Button::Previous | Button::Next);
            let moves = matches!(
                button,
                Button::Up | Button::Down | Button::Left | Button::Right
            );
            if moves || turns && state.is_reading() {
                state.buttons.repeat(device);
            }
            self.as_mut().act(button);
        }
        self.look_at_repeats();
    }

    pub fn release(mut self: Pin<&mut Self>, device: Device, button: Button) {
        let mut state = self.as_mut().rust_mut();
        let now = state.started.elapsed();
        let released = state.buttons.release(device, button, now);
        if self.as_mut().release_film(device, button) || self.as_mut().release_typing(button) {
            return;
        }
        self.as_mut().release_book(button);
        self.as_mut().release_sound(button);
        if let Some(button) = released {
            self.as_mut().act(button);
        }
        self.look_at_repeats();
    }

    pub(crate) fn key(self: Pin<&mut Self>, button: ffi::Button, pressed: bool) {
        let button = match button {
            ffi::Button::UpButton => Button::Up,
            ffi::Button::DownButton => Button::Down,
            ffi::Button::LeftButton => Button::Left,
            ffi::Button::RightButton => Button::Right,
            ffi::Button::ConfirmButton => Button::Confirm,
            ffi::Button::BackButton => Button::Back,
            ffi::Button::MenuButton => Button::Menu,
            ffi::Button::PreviousButton => Button::Previous,
            ffi::Button::NextButton => Button::Next,
            ffi::Button::ActionButton => Button::Action,
            ffi::Button::SmallerButton => Button::LeftTrigger,
            ffi::Button::LargerButton => Button::RightTrigger,
            _ => return,
        };
        if pressed {
            self.press(Device::Keyboard, button);
        } else {
            self.release(Device::Keyboard, button);
        }
    }

    pub(crate) fn tick(mut self: Pin<&mut Self>) {
        self.as_mut().tick_film();
        self.as_mut().tick_typing();
        let now = self.started.elapsed();
        while let Some(repeat) = self.as_mut().rust_mut().buttons.due(now) {
            if !self.as_mut().repeat_book(repeat) && !self.as_mut().repeat_sound(repeat) {
                self.as_mut().act(repeat.button);
            }
        }
        self.look_at_repeats();
    }

    /// The player has this controller in hand.
    pub fn take_hand(mut self: Pin<&mut Self>, labels: Labels, confirms_right: bool) {
        self.as_mut().set_button_labels(shown_labels(labels));
        self.set_confirms_right(confirms_right);
    }

    pub(crate) fn look_at_repeats(self: Pin<&mut Self>) {
        let repeats = self.buttons.repeats() || self.film_ticks() || self.typing_ticks();
        self.set_ticking(repeats);
    }

    fn act(mut self: Pin<&mut Self>, button: Button) {
        if self.trouble != ffi::Trouble::NoTrouble {
            if matches!(button, Button::Confirm | Button::Back) {
                self.forget_trouble();
            }
            return;
        }
        if self.awaited.is_some() {
            if button == Button::Back {
                self.give_up_answer();
            }
            return;
        }
        if self.as_mut().press_removal(button) {
            return;
        }
        if self.as_mut().press_book(button) || self.as_mut().press_sound(button) {
            return;
        }
        let columns = usize::try_from(self.columns).unwrap_or(1).max(1);
        let outcome = self.as_mut().rust_mut().space.press(button, columns);
        self.follow(outcome);
    }

    /// Whether a dialog is over the pages, or the player waits for an answer: a finger
    /// reaches them no more.
    fn is_asking(&self) -> bool {
        self.trouble != ffi::Trouble::NoTrouble
            || self.removal_focus != linking::UNASKED
            || self.awaited.is_some()
    }

    pub(crate) fn touch(mut self: Pin<&mut Self>, section: i32, entry: i32) {
        if self.is_asking() {
            return;
        }
        if let (Ok(section), Ok(entry)) = (section.try_into(), entry.try_into()) {
            let outcome = self.as_mut().rust_mut().space.touch(section, entry);
            self.follow(outcome);
        }
    }

    pub(crate) fn go_to(mut self: Pin<&mut Self>, medium: ffi::Medium) {
        if self.is_asking() {
            return;
        }
        let all = Medium::ALL.into_iter();
        if let Some(medium) = all.into_iter().find(|it| shown_medium(*it) == medium) {
            self.as_mut().rust_mut().space.go_to(medium);
            self.show();
        }
    }

    pub(crate) fn go_back(mut self: Pin<&mut Self>) {
        if self.is_watching() {
            self.leave_film();
        } else if self.is_typing() {
            self.as_mut().type_in(Input::Pressed(Key::Back));
            self.type_in(Input::Released(Key::Back));
        } else {
            self.act(Button::Back);
        }
    }

    pub(crate) fn follow(mut self: Pin<&mut Self>, outcome: Outcome) {
        if outcome == Outcome::Still {
            return;
        }
        self.as_mut().show();
        match outcome {
            Outcome::Asked(Ask::Leave) => {
                self.as_mut().keep_sound();
                self.left();
            }
            Outcome::Asked(Ask::Tell(Id::FoundPodcast(address))) => self.look_at_podcast(address),
            Outcome::Asked(Ask::Tell(id)) => self.tell(id),
            Outcome::Asked(Ask::Find) => self.begin_typing(Purpose::Podcast, String::new()),
            Outcome::Asked(Ask::Servers) => self.ask_servers(),
            Outcome::Asked(Ask::AddServer) => self.begin_typing(Purpose::Address, String::new()),
            Outcome::Asked(Ask::Enter(place)) => self.enter(place),
            Outcome::Asked(Ask::SignIn(line)) => self.sign_in_again(*line),
            Outcome::Asked(Ask::RemoveServer(owner)) => self.ask_removal(owner),
            Outcome::Asked(Ask::Follow(id)) => self.follow_podcast(id),
            Outcome::Asked(Ask::Unfollow(id)) => self.unfollow_podcast(id),
            Outcome::Asked(Ask::Open(title)) => {
                let is_there = self.as_mut().hear_podcast(&title)
                    || self.as_mut().read(&title)
                    || self.as_mut().listen(&title)
                    || self.as_mut().watch(&title);
                if !is_there {
                    self.read_again();
                }
            }
            Outcome::Still | Outcome::Moved => {}
        }
    }

    /// Has the source tell what this title holds.
    fn tell(self: Pin<&mut Self>, id: Id) {
        let there = self.qt_thread();
        let Some(Reading { source, .. }) = &self.rust().reading else {
            return;
        };
        let source = Arc::clone(source);
        // The page tells less until then.
        let _ = wait(move || {
            let Some(told) = source.told(&id) else {
                return;
            };
            // The window may have closed.
            let _ = there.queue(move |mut this| {
                this.as_mut().rust_mut().space.tell(&id, &told);
                this.show();
            });
        });
    }

    /// Tells the views what changed.
    pub(crate) fn show(mut self: Pin<&mut Self>) {
        let last = |is: fn(&About) -> bool, this: &Self| {
            let mut pages = this.rust().space.pages().iter();
            pages.rfind(|page| is(&page.about)).cloned()
        };
        let home = last(|about| matches!(about, About::Home), &self);
        let medium = last(|about| matches!(about, About::Medium(_)), &self);
        let is_title = |about: &About| matches!(about, About::Title(_) | About::Server(_));
        let title = last(is_title, &self);
        let is_list =
            |about: &About| matches!(about, About::Found(_) | About::Servers | About::Address(_));
        let listed = last(is_list, &self);

        if let Some(page) = &home {
            if let Some(sections) = self.as_mut().changed(0, page) {
                self.as_mut().set_home(sections);
                let media = self.rust().space.media().iter();
                let media = media.map(|medium| QVariant::from(&shown_medium(*medium).repr));
                let media = media.collect::<Vec<_>>();
                self.as_mut().set_media(QList::from(media));
            }
            self.as_mut().set_home_focus(focus(page));
        }
        if let Some(page) = &medium {
            if let About::Medium(medium) = page.about {
                self.as_mut().set_open_medium(shown_medium(medium));
            }
            if let Some(sections) = self.as_mut().changed(1, page) {
                self.as_mut().set_medium(sections);
            }
            self.as_mut().set_medium_focus(focus(page));
        }
        if let Some(page) = &title {
            if let Some(sections) = self.as_mut().changed(2, page) {
                let about = self.about_title(page);
                self.as_mut().set_about(about);
                self.as_mut().set_title(sections);
            }
            self.as_mut().set_title_focus(focus(page));
        }
        if let Some(page) = &listed {
            let (listing, sought) = match &page.about {
                About::Found(words) => (ffi::Listing::FoundPodcasts, words.as_str()),
                About::Address(address) => (ffi::Listing::FoundServers, address.as_str()),
                _ => (ffi::Listing::LinkedServers, ""),
            };
            self.as_mut().set_sought(QString::from(sought));
            self.as_mut().set_listing(listing);
            if let Some(sections) = self.as_mut().changed(3, page) {
                self.as_mut().set_listed(sections);
            }
            self.as_mut().set_listed_focus(focus(page));
        }
        let shown = match self.rust().space.page().about {
            _ if self.is_typing() => ffi::Shown::SearchShows,
            About::Home => ffi::Shown::HomeShows,
            About::Medium(_) => ffi::Shown::MediumShows,
            About::Title(_) | About::Server(_) => ffi::Shown::TitleShows,
            About::Found(_) | About::Servers | About::Address(_) => ffi::Shown::ListShows,
        };
        if !self.is_reading() && !self.is_listening() && !self.is_watching() {
            self.set_shown(shown);
        }
    }

    /// The sections of a page, if they are not those that the views have.
    fn changed(mut self: Pin<&mut Self>, place: usize, page: &Page) -> Option<List> {
        let sections = page.sections();
        let seen = self.rust().seen[place].as_ref();
        if seen.is_some_and(|seen| Arc::ptr_eq(seen, sections)) {
            return None;
        }
        let list = sections.iter().map(|section| {
            let is_season = matches!(section.heading, Heading::Season(_));
            let entries = section.entries.iter();
            let entries = entries.map(|entry| self.entry(entry, is_season));
            let mut told = map([
                (
                    "heading",
                    QVariant::from(&shown_heading(section.heading).repr),
                ),
                ("entries", list(entries)),
            ]);
            if let Heading::Season(Some(season)) = section.heading {
                told.insert("season".into(), number(season));
            }
            QVariant::from(&told)
        });
        let list = QList::from(list.collect::<Vec<_>>());
        self.as_mut().rust_mut().seen[place] = Some(Arc::clone(sections));
        Some(list)
    }

    /// An episode has the cover of its series but among those of its season.
    fn entry(&self, entry: &Entry, is_in_season: bool) -> QVariant {
        match entry {
            Entry::Title(title) => {
                let mut told = map([
                    ("name", text(&title.name)),
                    ("by", text(&title.by)),
                    ("length", QVariant::from(&length(title))),
                    (
                        "cover",
                        match title.id {
                            Id::Episode(_) if !is_in_season => {
                                self.picture(title.page(), Picture::Cover, &title.pictures.cover)
                            }
                            _ => self.cover(title),
                        },
                    ),
                    ("share", QVariant::from(&share(title))),
                    ("medium", QVariant::from(&shown_medium(title.medium).repr)),
                ]);
                if let (Id::PodcastEpisode(_), Some(published)) = (&title.id, title.added) {
                    // What QML takes as a date.
                    let published = published.as_millisecond() as f64;
                    told.insert("published".into(), QVariant::from(&published));
                }
                tell_number(&mut told, title.number.as_ref());
                self.tell_wide(&mut told, title);
                QVariant::from(&told)
            }
            Entry::Medium(medium) => {
                let sample = self.rust().space.sample(*medium, SAMPLE);
                let covers = sample.iter().map(|title| self.cover(title));
                QVariant::from(&map([
                    ("medium", QVariant::from(&shown_medium(*medium).repr)),
                    ("covers", list(covers)),
                ]))
            }
            Entry::Action(action) => {
                let action = QVariant::from(&shown_action(*action).repr);
                QVariant::from(&map([("action", action)]))
            }
            Entry::Servers => QVariant::from(&Map::default()),
            Entry::Server(line) => QVariant::from(&about_server(line)),
            Entry::Found(name) => QVariant::from(&map([("name", text(name))])),
        }
    }

    fn about_title(&self, page: &Page) -> Map {
        let title = match &page.about {
            About::Title(title) => title,
            About::Server(line) => return about_server(line),
            _ => return Map::default(),
        };
        let facts = if page.facts.is_empty() {
            title.by.clone()
        } else {
            page.facts.join(" · ")
        };
        let mut about = map([
            ("name", text(&title.name)),
            ("facts", text(&facts)),
            ("summary", text(&page.summary)),
            ("cover", self.cover(title)),
            ("length", QVariant::from(&length(title))),
            ("isUnderWay", QVariant::from(&page.is_under_way)),
            (
                "isHeard",
                QVariant::from(&matches!(title.id, Id::Audiobook(_))),
            ),
            ("medium", QVariant::from(&shown_medium(title.medium).repr)),
        ]);
        tell_number(&mut about, title.number.as_ref());
        self.tell_wide(&mut about, title);
        about
    }

    pub(crate) fn cover(&self, title: &Title) -> QVariant {
        self.picture(&title.id, Picture::Cover, &title.pictures.cover)
    }

    /// The pictures that are wide, which few titles have.
    fn tell_wide(&self, told: &mut Map, title: &Title) {
        let Pictures { scene, logo, .. } = &title.pictures;
        for (name, picture, version) in [
            ("backdrop", Picture::Scene, scene),
            ("logo", Picture::Logo, logo),
        ] {
            if let Some(version) = version {
                let picture = self.picture(title.page(), picture, version);
                told.insert(name.into(), picture);
            }
        }
    }

    pub(crate) fn picture(&self, id: &Id, picture: Picture, version: &str) -> QVariant {
        let addresses = self.rust().addresses.lock();
        let mut addresses = addresses.unwrap_or_else(PoisonError::into_inner);
        let address = addresses.of(id, picture, version);
        QVariant::from(&QUrl::from(address.as_str()))
    }
}

/// Its `trouble` is absent while it lets the player in.
fn about_server(line: &Line) -> Map {
    let person = Some(&*line.person).filter(|it| !it.is_empty());
    let facts: Vec<_> = [line.host()].into_iter().chain(person).collect();
    let mut told = map([
        ("name", text(&line.name)),
        ("facts", text(&facts.join(" · "))),
        ("isServer", QVariant::from(&true)),
    ]);
    if let Some(trouble) = line.trouble {
        let trouble = QVariant::from(&shown_trouble(trouble).repr);
        told.insert("trouble".into(), trouble);
    }
    told
}

/// In seconds, 0 when it is not known.
fn length(title: &Title) -> i32 {
    let seconds = title.length.unwrap_or_default().as_secs();
    i32::try_from(seconds).unwrap_or(i32::MAX)
}

/// How much is done; -1 where nothing is under way.
fn share(title: &Title) -> f64 {
    let reached = title.reached.filter(|reached| reached.share > 0.0);
    reached.map_or(-1.0, |reached| reached.share)
}

fn focus(page: &Page) -> QPoint {
    let place = |place: usize| i32::try_from(place).unwrap_or(-1);
    page.focus()
        .map_or(QPoint::new(-1, -1), |(section, entry)| {
            QPoint::new(place(section), place(entry))
        })
}

/// The number of a part, under the word for it.
pub(crate) fn tell_number(told: &mut Map, number: Option<&Number>) {
    let (word, number) = match number {
        Some(Number::Volume(number)) => ("volume", number),
        Some(Number::Chapter(number)) => ("chapter", number),
        Some(Number::Episode { season, number }) => {
            told.insert("episode".into(), self::number(*number));
            if let Some(season) = season {
                told.insert("season".into(), self::number(*season));
            }
            return;
        }
        None => return,
    };
    told.insert(QString::from(word), text(number));
}

fn shown_labels(labels: Labels) -> i32 {
    match labels {
        Labels::Position => ButtonLabels::Position,
        Labels::Xbox => ButtonLabels::Xbox,
        Labels::PlayStation => ButtonLabels::PlayStation,
        Labels::Nintendo => ButtonLabels::Nintendo,
        Labels::Remote => ButtonLabels::Remote,
    }
    .repr
}

fn shown_medium(medium: Medium) -> ffi::Medium {
    match medium {
        Medium::Films => ffi::Medium::Films,
        Medium::Series => ffi::Medium::Series,
        Medium::Music => ffi::Medium::Music,
        Medium::Podcasts => ffi::Medium::Podcasts,
        Medium::Books => ffi::Medium::Books,
    }
}

fn shown_heading(heading: Heading) -> ffi::Heading {
    match heading {
        Heading::Actions => ffi::Heading::Actions,
        Heading::Resumed => ffi::Heading::Resumed,
        Heading::Next => ffi::Heading::Next,
        Heading::New => ffi::Heading::New,
        Heading::Media => ffi::Heading::Media,
        Heading::All => ffi::Heading::All,
        Heading::Parts => ffi::Heading::Parts,
        Heading::Season(_) => ffi::Heading::Season,
    }
}

fn shown_action(action: Action) -> ffi::Action {
    match action {
        Action::Open => ffi::Action::Open,
        Action::Find => ffi::Action::Find,
        Action::Follow => ffi::Action::Follow,
        Action::Unfollow => ffi::Action::Unfollow,
        Action::AddServer => ffi::Action::AddServer,
        Action::SignIn => ffi::Action::SignIn,
        Action::RemoveServer => ffi::Action::RemoveServer,
    }
}
