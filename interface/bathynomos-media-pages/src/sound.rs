//! What the views see of what is heard, and what they tell of a finger on it.

use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bathynomos_audio_core::book::{Place, SPEEDS};
use bathynomos_audio_core::library::Kind;
use bathynomos_audio_core::listening::Listening;
use bathynomos_audio_core::lyrics::Lyrics;
use bathynomos_audio_core::stage::{Choice, Control, Errand, Face, Sign, Stage};
use bathynomos_audio_core::timer::{self, Until};
use bathynomos_audio_core::track::Track;
use bathynomos_controller::buttons::{Button, Repeat};
use bathynomos_kit::worker::Worker;
use bathynomos_media::title::{Id, Picture, Title};
use bathynomos_media::{Heard, Podcasts, Songs};
use bathynomos_player::playback::Report;
use bathynomos_player::player::Player;
use bathynomos_player::queue::{self, Queue};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QVariant};
use jiff::{SignedDuration, Timestamp};
use tracing::warn;

use crate::book::{place, shown_direction};
use crate::bridge::{MediaSpace, ffi};
use crate::told::{List, Map, list, map, number, text};
use crate::typing::wait;

/// A book that is paused for longer may go on from another device.
const RESTED: SignedDuration = SignedDuration::from_mins(5);

/// What is listened to.
pub struct Sounds {
    pub songs: Arc<Songs>,
    pub podcasts: Arc<Podcasts>,
}

/// Where the music plays.
pub struct Sound {
    stage: Stage,
    sounds: Sounds,
    /// Only its thread waits for it.
    player: Arc<Mutex<Player<Track>>>,
    /// Gives the orders, in order.
    worker: Worker,
    /// Looks for the words, which may take longer.
    reader: Worker,
    /// It is over the pages.
    is_shown: bool,
    /// Where the book that is paused was left, if it may have gone on elsewhere since: its
    /// server is asked before it plays.
    behind: Option<Place>,
}

impl Sound {
    /// The book that is paused for long enough that the player may have gone on with it
    /// elsewhere, and where it is.
    fn rested(&self) -> Option<(String, (usize, Duration))> {
        let listening = self
            .stage
            .listening()
            .filter(|_| !self.stage.is_playing())?;
        let last = listening.bookmark()?.place.heard;
        let is_long = Timestamp::now().duration_since(last) > RESTED;
        (self.behind.is_some() || is_long).then(|| (listening.id().to_owned(), listening.heard()))
    }

    fn has_paused(&self, book: &str) -> bool {
        let listening = self.stage.listening();
        !self.stage.is_playing() && listening.is_some_and(|it| it.id() == book)
    }
}

impl MediaSpace {
    /// Has the songs and the episodes play in the pages, with the program that is there. The
    /// podcasts are kept up to date.
    pub fn open_sound(mut self: Pin<&mut Self>, sounds: Sounds, program: &Path) -> io::Result<()> {
        let (there, pages) = (self.qt_thread(), self.qt_thread());
        sounds.podcasts.keep_up(move || {
            // The window may have closed, here and below.
            let _ = pages.queue(MediaSpace::read_again);
        })?;
        let report = move |report| {
            let _ = there.queue(move |space| space.take_report(report));
        };
        let player = Player::new(program, |track: Track| track.open(), report);
        self.as_mut().open_search(Arc::clone(&sounds.podcasts))?;
        self.as_mut().rust_mut().stage = Some(Sound {
            stage: Stage::default(),
            sounds,
            player: Arc::new(Mutex::new(player)),
            worker: Worker::new("sound")?,
            reader: Worker::new("words")?,
            is_shown: false,
            behind: None,
        });
        Ok(())
    }

    /// Plays a title, and shows it. Tells whether it is one that is heard.
    pub(crate) fn listen(mut self: Pin<&mut Self>, title: &Title) -> bool {
        let Some(sound) = &mut self.as_mut().rust_mut().stage else {
            return false;
        };
        let stage = &sound.stage;
        let listening = stage.listening();
        if listening.is_some_and(|it| is_read(it, stage, title)) {
            self.as_mut().with_stage(|stage| {
                if !stage.is_playing() {
                    stage.toggle();
                }
            });
        } else {
            let songs = Arc::clone(&sound.sounds.songs);
            if let Id::Audiobook(book) = title.page()
                && songs.has_server(book)
            {
                let book = book.clone();
                self.catch_up(book);
                return true;
            }
            let Some(heard) = songs.heard(title) else {
                return false;
            };
            self.hear(heard);
            return true;
        }
        self.show_sound();
        true
    }

    /// Plays a book of a server once it is known whether the player went on with it
    /// elsewhere.
    fn catch_up(mut self: Pin<&mut Self>, book: String) {
        let there = self.qt_thread();
        let number = self.as_mut().await_answer();
        let Some(sound) = &self.stage else {
            return;
        };
        let songs = Arc::clone(&sound.sounds.songs);
        let play = {
            let (songs, book) = (Arc::clone(&songs), book.clone());
            move || {
                // The window may have closed.
                let _ = there.queue(move |mut space| {
                    if !space.as_mut().is_awaited(number) {
                        return space.stay(&book);
                    }
                    match songs.book(&book) {
                        Some(heard) => space.hear(heard),
                        None => space.go_on(&book),
                    }
                });
            }
        };
        // After the last place that was heard here. The music does not wait for a server.
        sound.worker.run(move || {
            let later = play.clone();
            let is_asked = wait(move || {
                songs.catch_up(&book);
                later();
            });
            if !is_asked {
                play();
            }
        });
    }

    /// The player did not wait for the server of this book: it stays where it is paused,
    /// unless its place is another one by now.
    fn stay(mut self: Pin<&mut Self>, book: &str) {
        if self.awaited.is_some() {
            return;
        }
        let Some(sound) = &mut self.as_mut().rust_mut().stage else {
            return;
        };
        let is_same = |left| sound.sounds.songs.follow_from(book, left);
        if sound.has_paused(book) && sound.behind.as_ref().is_some_and(is_same) {
            sound.behind = None;
            // The listener may have moved in it meanwhile.
            sound.stage.keep_place();
            self.tell_sound(false);
        }
    }

    /// Plays a book that its server does not have any more, as far as the player can.
    fn go_on(mut self: Pin<&mut Self>, book: &str) {
        if let Some(sound) = &mut self.as_mut().rust_mut().stage
            && sound.has_paused(book)
        {
            sound.behind = None;
            sound.sounds.songs.follow(book);
            sound.stage.toggle();
            self.as_mut().tell_sound(true);
        }
        self.read_again();
    }

    /// Plays this, and shows it.
    pub(crate) fn hear(mut self: Pin<&mut Self>, heard: Heard) {
        if let Some(sound) = &mut self.as_mut().rust_mut().stage {
            sound.behind = None;
            match heard {
                Heard::Album(tracks, first) => sound.stage.play(Queue::new(tracks, first)),
                Heard::Book(listening, tracks) => sound.stage.listen(*listening, tracks),
            }
        }
        self.as_mut().tell_sound(true);
        if let Some(sound) = &self.stage {
            let songs = Arc::clone(&sound.sounds.songs);
            let book = sound.stage.listening().map(|it| it.id().to_owned());
            // After the last place in the one before.
            sound.worker.run(move || songs.follow_only(book.as_deref()));
        }
        self.show_sound();
    }

    /// Whether this title is what is read to the player.
    pub(crate) fn is_heard(&self, title: &Title) -> bool {
        let stage = self.stage.as_ref().map(|it| &it.stage);
        stage.is_some_and(|stage| {
            let listening = stage.listening();
            listening.is_some_and(|it| is_read(it, stage, title))
        })
    }

    pub(crate) fn is_listening(&self) -> bool {
        self.stage.as_ref().is_some_and(|sound| sound.is_shown)
    }

    /// Gives a press to what is heard, or to what leads there. Tells whether it took it.
    pub(crate) fn press_sound(self: Pin<&mut Self>, button: Button) -> bool {
        if self.is_listening() {
            self.with_stage(|stage| stage.press(button));
            return true;
        }
        let is_there = self
            .stage
            .as_ref()
            .is_some_and(|it| it.stage.song().is_some());
        if button == Button::Action && is_there {
            self.show_sound();
            return true;
        }
        false
    }

    pub(crate) fn repeat_sound(self: Pin<&mut Self>, repeat: Repeat) -> bool {
        let is_listening = self.is_listening();
        if is_listening {
            self.with_stage(|stage| stage.repeat(repeat));
        }
        is_listening
    }

    pub(crate) fn release_sound(self: Pin<&mut Self>, button: Button) {
        if self.is_listening() {
            self.with_stage(|stage| stage.release(button));
        }
    }

    /// The music stops for a film.
    pub(crate) fn hush(self: Pin<&mut Self>) {
        self.with_stage(|stage| {
            if stage.is_playing() {
                stage.toggle();
            }
        });
    }

    /// Stops what plays if it is of this podcast, which is no longer followed.
    pub(crate) fn close_podcast(self: Pin<&mut Self>, shelf: &str) {
        self.with_stage(|stage| {
            if stage.song().is_some_and(|it| it.song().shelf == *shelf) {
                stage.play(Queue::default());
            }
        });
    }

    pub(crate) fn show_sound(mut self: Pin<&mut Self>) {
        if let Some(sound) = &mut self.as_mut().rust_mut().stage {
            sound.is_shown = true;
            self.tell_sound(true);
        }
    }

    pub(crate) fn touch_sound(self: Pin<&mut Self>, button: i32) {
        self.with_stage(|stage| stage.touch(place(button)));
    }

    pub(crate) fn touch_sound_entry(self: Pin<&mut Self>, entry: i32) {
        self.with_stage(|stage| stage.touch_entry(place(entry)));
    }

    pub(crate) fn take_out(self: Pin<&mut Self>, upcoming: i32) {
        self.with_stage(|stage| stage.take_out(place(upcoming)));
    }

    pub(crate) fn seek_sound(self: Pin<&mut Self>, part: f64) {
        self.with_stage(|stage| {
            stage.slide(part);
            stage.arrive();
        });
    }

    /// The player leaves: where they are in a book is kept.
    pub(crate) fn keep_sound(self: Pin<&mut Self>) {
        self.with_stage(Stage::keep_place);
    }

    fn take_report(mut self: Pin<&mut Self>, report: Report) {
        let Some(sound) = &mut self.as_mut().rust_mut().stage else {
            return;
        };
        let before = sound.stage.song().cloned();
        let only_goes_on = matches!(report, Report::Reached(..));
        sound.stage.take(report, Instant::now());
        let is_same = only_goes_on && sound.stage.song() == before.as_ref();
        self.tell_sound(!is_same);
    }

    fn with_stage(mut self: Pin<&mut Self>, act: impl FnOnce(&mut Stage)) {
        let Some(sound) = &mut self.as_mut().rust_mut().stage else {
            return;
        };
        let rested = sound.rested();
        act(&mut sound.stage);
        let goes_on = |(book, heard): &(String, _)| {
            let listening = sound.stage.listening();
            let is_same = |it: &Listening| {
                it.id() == *book && (sound.behind.is_some() || it.heard() == *heard)
            };
            sound.stage.is_playing() && listening.is_some_and(is_same)
        };
        let rested = rested.filter(goes_on).map(|(book, _)| book);
        let of_server = rested.filter(|book| sound.sounds.songs.has_server(book));
        if of_server.is_some() {
            sound.stage.toggle();
            if sound.behind.is_none() {
                let bookmark = sound.stage.listening().and_then(Listening::bookmark);
                sound.behind = bookmark.map(|it| it.place);
            }
        }
        self.as_mut().tell_sound(true);
        if let Some(book) = of_server {
            self.catch_up(book);
        }
    }

    /// Does what is asked of the threads, and tells the views what changed, maybe in what
    /// is listed too.
    fn tell_sound(mut self: Pin<&mut Self>, with_entries: bool) {
        let there = self.qt_thread();
        let Some(sound) = &mut self.as_mut().rust_mut().stage else {
            return;
        };
        let mut is_kept = false;
        for errand in sound.stage.take_errands() {
            match errand {
                Errand::Play(order) => {
                    let player = Arc::clone(&sound.player);
                    sound.worker.run(move || {
                        let mut player = player.lock().unwrap_or_else(PoisonError::into_inner);
                        player.obey(order);
                    });
                }
                Errand::Keep(book, bookmark) => {
                    let songs = Arc::clone(&sound.sounds.songs);
                    is_kept = true;
                    sound.worker.run(move || {
                        if let Err(error) = songs.keep_place(&book, bookmark) {
                            warn!(%error, "the place in a book is not kept");
                        }
                        // The music waits for no server, which takes the last place whatever
                        // comes first.
                        if songs.has_server(&book) {
                            let _ = wait(move || songs.tell_place(&book));
                        }
                    });
                }
                Errand::FindMarks(track) => {
                    let there = there.clone();
                    sound.reader.run(move || match track.marks() {
                        Ok(Some(marks)) => {
                            // The window may have closed.
                            let _ = there.queue(move |space| {
                                space.with_stage(|stage| stage.learn_marks(&track, marks));
                            });
                        }
                        Ok(None) => {}
                        Err(error) => warn!(%error, "the chapters of an episode are not read"),
                    });
                }
                Errand::FindWords(track) => {
                    let there = there.clone();
                    sound.reader.run(move || {
                        let words = track.lyrics().unwrap_or_else(|error| {
                            warn!(%error, "the words of a song are not read");
                            None
                        });
                        // The window may have closed.
                        let _ = there.queue(move |space| {
                            space.with_stage(|stage| stage.learn(&track, words));
                        });
                    });
                }
            }
        }
        let signs = sound.stage.take_signs();
        let leaves = signs.contains(&Sign::Leave);
        sound.is_shown &= !leaves;
        let is_shown = sound.is_shown;
        let stage = &sound.stage;
        let (place, entries) = (stage.position(), with_entries.then(|| told_entries(stage)));
        let mut told = told_stage(stage);
        if let Some(track) = self.stage.as_ref().and_then(|it| it.stage.song()) {
            told.insert(
                "cover".into(),
                self.picture(&Id::Song(track.song().id.clone()), Picture::Cover, ""),
            );
        }
        self.as_mut().set_sound(told);
        if let Some(entries) = entries {
            self.as_mut().set_sound_entries(entries);
        }
        self.as_mut().set_sound_place(place);
        if is_shown {
            self.as_mut().set_shown(ffi::Shown::SoundShows);
        } else if leaves {
            self.as_mut().show();
        }
        if leaves && is_kept {
            self.as_mut().read_again();
        }
        for sign in signs {
            if let Sign::Nudge(Some(direction)) = sign {
                self.as_mut().nudged(shown_direction(direction));
            }
        }
    }
}

/// Whether this title is what is read to the listener, or has it.
fn is_read(listening: &Listening, stage: &Stage, title: &Title) -> bool {
    match &title.id {
        Id::PodcastEpisode(id) => listening.id() == id,
        Id::Podcast(shelf) => stage.song().is_some_and(|it| it.song().shelf == *shelf),
        _ => *title.page() == Id::Audiobook(listening.id().to_owned()),
    }
}

/// What plays, and the controls over it. `focus` is the place of a button, or of an entry of
/// what is listed; -1 for the bar.
fn told_stage(stage: &Stage) -> Map {
    let Some(track) = stage.song() else {
        return Map::default();
    };
    let song = track.song();
    let buttons = stage.buttons();
    let button = buttons.iter().position(|it| *it == stage.control());
    let (upcoming, is_on_removal) = stage.queue_focus();
    let (face, focus) = match (stage.choice(), stage.face()) {
        (Some((Choice::Speed, focus)), _) => (ffi::SoundFace::SpeedFace, Some(focus)),
        (Some((Choice::Timer, focus)), _) => (ffi::SoundFace::TimerFace, Some(focus)),
        (None, Face::Cover) => (ffi::SoundFace::CoverFace, button),
        (None, Face::Words) => (ffi::SoundFace::WordsFace, stage.line()),
        (None, Face::Queue) => (ffi::SoundFace::QueueFace, Some(upcoming)),
        (None, Face::Chapters) => (ffi::SoundFace::ChaptersFace, Some(stage.chapter_focus())),
    };
    let buttons = buttons.into_iter();
    let buttons = buttons.map(|button| QVariant::from(&shown_control(button).repr));
    let album = song.album.as_ref();
    // A book goes by its own name, and an episode is told with its podcast.
    let (name, by) = match song.kind {
        Kind::Music => (Some(&song.title), song.artist.as_ref()),
        Kind::Book => (album.or(Some(&song.title)), song.artist.as_ref()),
        Kind::Episode => (Some(&song.title), album),
    };
    let told_text = |it: Option<&String>| text(it.map_or("", String::as_str));
    let mut told = map([
        ("name", told_text(name)),
        ("by", told_text(by)),
        ("album", told_text(album)),
        ("isEpisode", QVariant::from(&(song.kind == Kind::Episode))),
        ("isBook", QVariant::from(&stage.listening().is_some())),
        ("playing", QVariant::from(&stage.is_playing())),
        ("length", QVariant::from(&stage.length())),
        ("face", QVariant::from(&face.repr)),
        ("focus", focus.map_or(QVariant::from(&-1), number)),
        ("onRemoval", QVariant::from(&is_on_removal)),
        ("onLine", QVariant::from(&stage.is_on_line())),
        (
            "timed",
            QVariant::from(&stage.words().is_some_and(Lyrics::is_timed)),
        ),
        ("buttons", list(buttons)),
        ("shuffled", QVariant::from(&stage.queue().is_shuffled())),
        (
            "repeats",
            QVariant::from(&(stage.queue().repeat != queue::Repeat::Off)),
        ),
        (
            "repeatsOne",
            QVariant::from(&(stage.queue().repeat == queue::Repeat::One)),
        ),
    ]);
    if let Some(listening) = stage.listening() {
        told.insert("speed".into(), QVariant::from(&listening.speed()));
        told.insert("chapter".into(), number(listening.chapter()));
        told.insert("chapters".into(), number(listening.book().chapters().len()));
        // One that is alone is the whole.
        if listening.book().chapters().len() > 1 {
            let title = listening.current().and_then(|it| it.title.as_deref());
            told.insert("chapterName".into(), text(title.unwrap_or_default()));
            told.insert("left".into(), minutes(listening.left().as_secs()));
        }
        if let Some(wait) = listening.wait() {
            told.insert("wait".into(), minutes(wait.as_secs()));
        }
    } else if let Some(line) = stage.sung() {
        told.insert("sung".into(), number(line));
    }
    told
}

/// Those that are begun count.
fn minutes(seconds: u64) -> QVariant {
    number(usize::try_from(seconds.div_ceil(60)).unwrap_or(usize::MAX))
}

/// What is chosen among, or the words, or what comes next: the songs, or all the chapters of
/// a book.
fn told_entries(stage: &Stage) -> List {
    let entries: Vec<QVariant> = match (stage.choice(), stage.face(), stage.listening()) {
        (Some((Choice::Speed, _)), ..) => {
            let speeds = SPEEDS.iter();
            speeds
                .map(|speed| QVariant::from(&map([("speed", QVariant::from(speed))])))
                .collect()
        }
        (Some((Choice::Timer, _)), ..) => {
            let timers = timer::CHOICES.iter().map(|until| match until {
                Until::After(wait) => map([("minutes", minutes(wait.as_secs()))]),
                Until::Chapter => map([("atChapter", QVariant::from(&true))]),
            });
            timers
                .chain([Map::default()])
                .map(|it| QVariant::from(&it))
                .collect()
        }
        (None, Face::Words, _) => {
            let lines = stage.words().map_or(&[][..], Lyrics::lines);
            lines.iter().map(|line| text(&line.text)).collect()
        }
        (None, _, Some(listening)) => {
            let chapters = listening.book().chapters().iter();
            let chapters = chapters.map(|chapter| {
                map([
                    ("name", text(chapter.title.as_deref().unwrap_or_default())),
                    ("length", QVariant::from(&chapter.length.as_secs_f64())),
                ])
            });
            chapters.map(|it| QVariant::from(&it)).collect()
        }
        (None, _, None) => {
            let songs = stage.queue().upcoming().map(|track| {
                let song = track.song();
                map([
                    ("name", text(&song.title)),
                    ("by", text(song.artist.as_deref().unwrap_or_default())),
                    ("length", QVariant::from(&song.length.as_secs_f64())),
                ])
            });
            songs.map(|it| QVariant::from(&it)).collect()
        }
    };
    QList::from(entries)
}

fn shown_control(control: Control) -> ffi::SoundControl {
    match control {
        Control::Shuffle => ffi::SoundControl::Shuffle,
        Control::Previous => ffi::SoundControl::PreviousPart,
        // The bar is over the buttons.
        Control::Play | Control::Position | Control::Show(Face::Cover) => {
            ffi::SoundControl::PlayOrPause
        }
        Control::Next => ffi::SoundControl::NextPart,
        Control::Repeat => ffi::SoundControl::Repeat,
        Control::Show(Face::Words) => ffi::SoundControl::ShowWords,
        Control::Show(Face::Queue) => ffi::SoundControl::ShowQueue,
        Control::Show(Face::Chapters) => ffi::SoundControl::ShowChapters,
        Control::Choose(Choice::Speed) => ffi::SoundControl::ChooseSpeed,
        Control::Choose(Choice::Timer) => ffi::SoundControl::ChooseTimer,
    }
}
