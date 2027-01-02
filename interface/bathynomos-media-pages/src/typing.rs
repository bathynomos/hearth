//! What the player types on the keyboard of the screen, whatever it is for.

use std::pin::Pin;
use std::thread;

use bathynomos_audio_core::server::Trouble;
use bathynomos_controller::buttons::Button;
use bathynomos_design::bridge::Direction as Shown;
use bathynomos_design::navigation::Direction;
use bathynomos_design::text_entry::{
    self, Arrangement, Button as Key, Charset, HardwareKey, Input, Kind, Limit, Reply, Request,
    TextEntry, TextEntryView, TouchPhase,
};
use bathynomos_media::servers::Found;
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use tracing::warn;

use crate::book::shown_direction;
use crate::bridge::{MediaSpace, ffi};
use crate::space::MediaSpaceRust;

/// Longer than any name or address, in characters.
const LONGEST: usize = 256;

/// What the words are for.
#[derive(Debug, Clone)]
pub enum Purpose {
    /// The name or the address of a podcast.
    Podcast,
    /// That of a server.
    Address,
    /// Who the player is on this server.
    Name(Box<Found>),
    /// The same, with that name.
    Password(Box<Found>, String),
}

pub struct Typing {
    pub purpose: Purpose,
    entry: TextEntry,
    /// How many pages there were when it began: it stays under those that it opens.
    over: usize,
}

impl MediaSpace {
    /// Shows the keyboard over the page, with a text to begin with.
    pub(crate) fn begin_typing(mut self: Pin<&mut Self>, purpose: Purpose, text: String) {
        let kind = match purpose {
            Purpose::Podcast | Purpose::Name(_) => Kind::Text,
            Purpose::Address => Kind::Address,
            Purpose::Password(..) => Kind::Password,
        };
        let request = Request {
            text,
            kind,
            // Some have no password.
            min_chars: usize::from(kind != Kind::Password),
            max: Limit::Chars(LONGEST),
            charset: match kind {
                Kind::Address => Charset::VisibleAscii,
                _ => Charset::Any,
            },
        };
        let lectern = self.lectern.as_ref();
        let arrangement = lectern.map_or(Arrangement::Qwerty, |it| it.arrangement());
        let over = self.space.pages().len();
        self.as_mut().rust_mut().typing = Some(Typing {
            purpose,
            entry: TextEntry::new(request, arrangement),
            over,
        });
        self.as_mut().set_search_trouble(ffi::Trouble::NoTrouble);
        self.show_typing();
    }

    /// Gives a press to the keyboard of the screen. Tells whether it is there.
    pub(crate) fn press_typing(self: Pin<&mut Self>, button: Button) -> bool {
        let is_typing = self.is_typing();
        if is_typing {
            self.type_in(Input::Pressed(key(button)));
        }
        is_typing
    }

    pub(crate) fn release_typing(self: Pin<&mut Self>, button: Button) -> bool {
        let is_typing = self.is_typing();
        if is_typing {
            self.type_in(Input::Released(key(button)));
        }
        is_typing
    }

    pub(crate) fn tick_typing(self: Pin<&mut Self>) {
        let due = self.entry().and_then(TextEntry::next_deadline_ms);
        if due.is_some_and(|due| due <= self.now_ms()) {
            self.type_in(Input::Tick);
        }
    }

    pub(crate) fn type_key(
        mut self: Pin<&mut Self>,
        key: HardwareKey,
        text: &QString,
        pressed: bool,
    ) {
        for input in Input::of_key(key, &text.to_string(), pressed) {
            self.as_mut().type_in(input);
        }
    }

    pub(crate) fn touch_keyboard(
        self: Pin<&mut Self>,
        finger: i32,
        phase: TouchPhase,
        x: f64,
        y: f64,
    ) {
        self.type_in(Input::Touch {
            finger,
            phase: phase.into(),
            x,
            y,
        });
    }

    pub(crate) fn place_caret(self: Pin<&mut Self>, position: i32) {
        if let Some(entry) = self.entry() {
            let place = text_entry::char_index(&entry.text(), position);
            self.type_in(Input::PlaceCaret(place));
        }
    }

    pub(crate) fn type_in(mut self: Pin<&mut Self>, input: Input) {
        // A dialog is over the keyboard.
        if self.trouble != ffi::Trouble::NoTrouble && input.is_press() {
            let closes = [Input::Pressed(Key::Accept), Input::Pressed(Key::Back)];
            if closes.contains(&input) || matches!(input, Input::Done | Input::Cancel) {
                self.forget_trouble();
            }
            return;
        }
        let now = self.now_ms();
        if self.awaited.is_some() && input != Input::Tick {
            if matches!(input, Input::Pressed(Key::Back) | Input::Cancel) {
                self.give_up_answer();
            }
            return;
        }
        let Some(typing) = &mut self.as_mut().rust_mut().typing else {
            return;
        };
        let entry = &mut typing.entry;
        let before = entry.given_back();
        let reply = entry.handle(now, input);
        let has_changed = entry.given_back() != before;
        match reply {
            // A keyboard that fills its page has no other side.
            Reply::Nothing | Reply::SideChanged => {}
            Reply::Boundary(direction) => {
                let direction = direction.map_or(Shown::InPlace.repr, shown_direction);
                self.as_mut().nudged(direction);
            }
            Reply::Arranged(arrangement) => {
                if let Some(lectern) = &mut self.as_mut().rust_mut().lectern {
                    lectern.arrange(arrangement);
                }
            }
            Reply::Cancelled => {
                let typing = self.as_mut().rust_mut().typing.take();
                // The name may be what is wrong.
                if let Some(Purpose::Password(found, name)) = typing.map(|it| it.purpose) {
                    self.begin_typing(Purpose::Name(found), name);
                    return;
                }
            }
            Reply::Done(words) => {
                // It stays there until the answer, and after it when nothing is found.
                entry.handle(now, Input::ReleaseAll);
                let purpose = typing.purpose.clone();
                match purpose {
                    Purpose::Podcast => self.as_mut().find_podcast(words),
                    Purpose::Address => self.as_mut().find_servers(words),
                    Purpose::Name(found) => {
                        self.begin_typing(Purpose::Password(found, words), String::new());
                        return;
                    }
                    Purpose::Password(found, name) => {
                        self.as_mut().sign_in(*found, name, words);
                    }
                }
            }
        }
        if has_changed {
            self.as_mut().set_search_trouble(ffi::Trouble::NoTrouble);
        }
        self.show_typing();
    }

    /// The number of an answer that the player now waits for, over the keyboard or a page.
    pub(crate) fn await_answer(mut self: Pin<&mut Self>) -> u64 {
        let mut state = self.as_mut().rust_mut();
        state.asked += 1;
        let number = state.asked;
        state.awaited = Some(number);
        self.as_mut().set_search_trouble(ffi::Trouble::NoTrouble);
        self.show_typing();
        number
    }

    /// An answer came. Whether the player still waits for it: what answers the others comes
    /// too late.
    pub(crate) fn is_awaited(mut self: Pin<&mut Self>, number: u64) -> bool {
        let mut state = self.as_mut().rust_mut();
        let is_awaited = state.awaited.take_if(|it| *it == number).is_some();
        if is_awaited {
            self.set_searching(false);
        }
        is_awaited
    }

    pub(crate) fn give_up_answer(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().awaited = None;
        self.show_typing();
    }

    /// Puts the keyboard away.
    pub(crate) fn end_typing(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().typing = None;
        self.show_typing();
    }

    /// Tells the player, over the keyboard, why nothing came.
    pub(crate) fn tell_trouble(mut self: Pin<&mut Self>, trouble: Trouble) {
        self.as_mut().set_search_trouble(shown_trouble(trouble));
        self.show_typing();
    }

    pub(crate) fn text_entry(&self) -> *mut TextEntryView {
        self.text_entry.as_mut_ptr()
    }

    /// Tells the views what is typed.
    pub(crate) fn show_typing(mut self: Pin<&mut Self>) {
        let mut state = self.as_mut().rust_mut();
        let MediaSpaceRust {
            typing,
            text_entry,
            awaited,
            ..
        } = &mut *state;
        let is_waiting = awaited.is_some();
        let typing = typing.as_ref();
        if let Some(view) = text_entry.as_mut() {
            view.publish(typing.map(|it| &it.entry));
        }
        let (purpose, server) = match typing.map(|it| &it.purpose) {
            None | Some(Purpose::Podcast) => (ffi::Purpose::ForPodcast, ""),
            Some(Purpose::Address) => (ffi::Purpose::ForAddress, ""),
            Some(Purpose::Name(found)) if found.is_by_mail() => {
                (ffi::Purpose::ForMail, found.label())
            }
            Some(Purpose::Name(found)) => (ffi::Purpose::ForName, found.label()),
            Some(Purpose::Password(found, _)) => (ffi::Purpose::ForPassword, found.label()),
        };
        let server = QString::from(server);
        self.as_mut().set_purpose(purpose);
        self.as_mut().set_server(server);
        self.as_mut().set_searching(is_waiting);
        self.as_mut().look_at_repeats();
        self.show();
    }
}

impl MediaSpaceRust {
    /// Whether the keyboard of the screen is over the pages.
    pub(crate) fn is_typing(&self) -> bool {
        let over = self.typing.as_ref().map(|it| it.over);
        over == Some(self.space.pages().len())
    }

    pub(crate) fn typing_ticks(&self) -> bool {
        self.entry()
            .is_some_and(|it| it.next_deadline_ms().is_some())
    }

    fn entry(&self) -> Option<&TextEntry> {
        Some(&self.typing.as_ref()?.entry)
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// Does what waits for a server apart from all the rest: one that does not answer holds
/// nothing else, even once the player gave up.
/// Tells whether it has begun.
pub(crate) fn wait(job: impl FnOnce() + Send + 'static) -> bool {
    let started = thread::Builder::new().name("waiting".into()).spawn(job);
    started
        .inspect_err(|error| warn!(%error, "a server is not asked"))
        .is_ok()
}

/// What a button does on the keyboard of the screen.
fn key(button: Button) -> Key {
    match button {
        Button::Up => Key::Move(Direction::Up),
        Button::Down => Key::Move(Direction::Down),
        Button::Left => Key::Move(Direction::Left),
        Button::Right => Key::Move(Direction::Right),
        Button::Confirm => Key::Accept,
        Button::Back => Key::Back,
        Button::Action => Key::Action,
        Button::Context => Key::Context,
        Button::Menu => Key::Option,
        Button::Previous => Key::L1,
        Button::Next => Key::R1,
        Button::LeftTrigger => Key::L2,
        Button::RightTrigger => Key::R2,
    }
}

pub(crate) fn shown_trouble(trouble: Trouble) -> ffi::Trouble {
    match trouble {
        Trouble::Unreachable => ffi::Trouble::Unreachable,
        Trouble::Untrusted => ffi::Trouble::Untrusted,
        Trouble::Starting => ffi::Trouble::Starting,
        Trouble::NoServer => ffi::Trouble::NothingThere,
        Trouble::Refused | Trouble::Forbidden => ffi::Trouble::Refused,
        Trouble::NoTokens => ffi::Trouble::NoTokens,
        Trouble::Failed => ffi::Trouble::Failed,
    }
}
