//! What is heard, and what is seen of it: the cover, the words, what comes next and the
//! chapters. It decides what each button does, and leaves the rest to the threads and the
//! views.

use std::time::{Duration, Instant};

use bathynomos_controller::buttons::{Button, Repeat as Held};
use bathynomos_design::navigation::Direction;
use bathynomos_player::playback::{Order, Playback, Report, Ticket};
use bathynomos_player::queue::{Queue, Repeat};

use crate::book::{Bookmark, File, Mark, SPEEDS};
use crate::library::Kind;
use crate::listening::Listening;
use crate::lyrics::Lyrics;
use crate::timer::{self, Step, Until};
use crate::track::Track;

/// How far a press goes in the song, in seconds, and one of a button that is held
/// for long.
const STEP: f64 = 5.0;
const LONG_STEP: f64 = 15.0;
/// The listener who looks for a place never ends the song, in seconds.
const END: f64 = 1.0;
/// How far back and forward a book goes at a press, in seconds.
const BACK: f64 = 15.0;
const FORWARD: f64 = 30.0;
/// An application that ends all at once forgets no more of a book than this.
const KEPT_EVERY: Duration = Duration::from_secs(10);
/// Past this much of a chapter, in seconds, going back starts it again.
const STARTED: f64 = 3.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Face {
    #[default]
    Cover,
    Words,
    Queue,
    /// Those of a book.
    Chapters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Where the song is, over the others.
    Position,
    Shuffle,
    /// The song before, or the chapter.
    Previous,
    Play,
    Next,
    Repeat,
    Show(Face),
    Choose(Choice),
}

/// What the listener chooses among a few values for a book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Speed,
    /// When it stops by itself: one of [`timer::CHOICES`], or never.
    Timer,
}

impl Choice {
    pub fn count(self) -> usize {
        match self {
            Self::Speed => SPEEDS.len(),
            Self::Timer => timer::CHOICES.len() + 1,
        }
    }
}

/// What the threads have to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Errand {
    Play(Order<Track>),
    FindWords(Track),
    /// The chapters that are told beside an episode.
    FindMarks(Track),
    /// Remembers where the listener is in this book.
    Keep(String, Bookmark),
}

/// What the view shows once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// There is nothing in this direction; `None` for a button that does nothing.
    Nudge(Option<Direction>),
    /// The listener leaves what plays for the pages.
    Leave,
}

/// Where what is heard plays.
pub struct Stage {
    playback: Playback<Track>,
    /// The book that the songs are, if they are one.
    listening: Option<Listening>,
    face: Face,
    /// What is being chosen, and the place of the value that has the focus.
    choice: Option<(Choice, usize)>,
    /// The chapter that has the focus.
    chapter: usize,
    control: Control,
    /// Those of the current song, once they are found.
    words: Option<Lyrics>,
    /// They are still looked for.
    awaits_words: bool,
    /// The cover leads to them. While they are looked for, as it did for the song
    /// before: the buttons do not move at each song.
    leads_to_words: bool,
    /// The line that the listener looks at, in place of the one that is sung.
    line: Option<usize>,
    /// The upcoming song that has the focus.
    upcoming: usize,
    /// The focus is on the button that takes it out of the queue.
    is_on_removal: bool,
    /// The place that the listener looks for in the song, in seconds.
    sought: Option<f64>,
    loudness: f64,
    /// When the place in the book was last remembered.
    kept_at: Option<Instant>,
    errands: Vec<Errand>,
    signs: Vec<Sign>,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            playback: Playback::default(),
            listening: None,
            face: Face::Cover,
            choice: None,
            chapter: 0,
            control: Control::Play,
            words: None,
            awaits_words: false,
            leads_to_words: false,
            line: None,
            upcoming: 0,
            is_on_removal: false,
            sought: None,
            loudness: 1.0,
            kept_at: None,
            errands: Vec::new(),
            signs: Vec::new(),
        }
    }
}

impl Stage {
    pub fn song(&self) -> Option<&Track> {
        self.queue().current()
    }

    pub fn queue(&self) -> &Queue<Track> {
        self.playback.queue()
    }

    pub fn is_playing(&self) -> bool {
        self.playback.is_playing()
    }

    /// Whether this ticket is that of the song that plays.
    pub fn is_at(&self, ticket: Ticket) -> bool {
        self.playback.is_at(ticket)
    }

    /// Whether there is nothing left to play.
    pub fn has_ended(&self) -> bool {
        self.playback.has_ended()
    }

    /// Where the song or the chapter is, or the place that the listener looks for in it,
    /// in seconds.
    pub fn position(&self) -> f64 {
        let position = self.sought.unwrap_or(self.playback.position());
        (position - self.span().0).max(0.0)
    }

    /// That of the song or of the chapter, in seconds; zero when it is not known.
    pub fn length(&self) -> f64 {
        self.span().1
    }

    /// Where what the bar shows starts in its file, and how long it is, in seconds: the
    /// song, or the chapter of a book.
    fn span(&self) -> (f64, f64) {
        if let Some(chapter) = self.listening.as_ref().and_then(Listening::current) {
            return (chapter.start.as_secs_f64(), chapter.length.as_secs_f64());
        }
        let song = self.song().map(Track::song);
        (0.0, song.map_or(0.0, |song| song.length.as_secs_f64()))
    }

    pub fn listening(&self) -> Option<&Listening> {
        self.listening.as_ref()
    }

    /// What is being chosen, and the place of the value that has the focus.
    pub fn choice(&self) -> Option<(Choice, usize)> {
        self.choice
    }

    /// The place of the value that there is now.
    pub fn chosen(&self, choice: Choice) -> Option<usize> {
        let listening = self.listening.as_ref()?;
        match choice {
            Choice::Speed => SPEEDS.iter().position(|&it| it == listening.speed()),
            Choice::Timer => match listening.timer() {
                Some(timer) => timer::CHOICES.iter().position(|&it| it == timer.until()),
                None => Some(timer::CHOICES.len()),
            },
        }
    }

    /// The chapter that has the focus.
    pub fn chapter_focus(&self) -> usize {
        self.chapter
    }

    /// Those under the bar.
    pub fn buttons(&self) -> Vec<Control> {
        let words = [Control::Show(Face::Words)];
        let chapters = [Control::Show(Face::Chapters)];
        let moving = [Control::Previous, Control::Play, Control::Next];
        if let Some(listening) = &self.listening {
            let has_chapters = listening.book().chapters().len() > 1;
            let choices = [Choice::Speed, Choice::Timer].map(Control::Choose);
            [
                &moving[..],
                &chapters[..usize::from(has_chapters)],
                &choices[..],
            ]
            .concat()
        } else {
            [
                &[Control::Shuffle][..],
                &moving[..],
                &[Control::Repeat],
                &words[..usize::from(self.leads_to_words)],
                &[Control::Show(Face::Queue)],
            ]
            .concat()
        }
    }

    pub fn face(&self) -> Face {
        self.face
    }

    pub fn control(&self) -> Control {
        self.control
    }

    pub fn words(&self) -> Option<&Lyrics> {
        self.words.as_ref()
    }

    /// Whether they are still looked for.
    pub fn awaits_words(&self) -> bool {
        self.awaits_words
    }

    /// The line to show in the middle of the words.
    pub fn line(&self) -> Option<usize> {
        self.line.or_else(|| self.sung())
    }

    /// The line that is sung.
    pub fn sung(&self) -> Option<usize> {
        let time = Duration::try_from_secs_f64(self.playback.position()).ok()?;
        self.words.as_ref()?.sung_at(time)
    }

    /// Whether the listener looks at a line that A would sing.
    pub fn is_on_line(&self) -> bool {
        self.line.is_some() && self.words.as_ref().is_some_and(Lyrics::is_timed)
    }

    /// The upcoming song that has the focus, and whether it is on the button that
    /// takes it out.
    pub fn queue_focus(&self) -> (usize, bool) {
        (self.upcoming, self.is_on_removal)
    }

    pub fn take_errands(&mut self) -> Vec<Errand> {
        std::mem::take(&mut self.errands)
    }

    pub fn take_signs(&mut self) -> Vec<Sign> {
        std::mem::take(&mut self.signs)
    }

    /// Plays these songs, from the cover.
    pub fn play(&mut self, queue: Queue<Track>) {
        self.close_book();
        self.show_cover();
        self.change(|playback| playback.play(queue));
    }

    /// Reads a book to the listener, whose files are these.
    pub fn listen(&mut self, listening: Listening, files: Vec<Track>) {
        let is_same = |it: &Listening| it.id() == listening.id();
        if self.listening.as_ref().is_some_and(is_same) {
            // It goes on from a place that was found since.
            self.leave_book();
        } else {
            self.close_book();
        }
        self.show_cover();
        let (file, at) = listening.heard();
        let speed = listening.speed();
        self.listening = Some(listening);
        self.order(Order::Speed(speed));
        let is_unmarked = |it: &&Track| {
            let song = it.song();
            song.kind == Kind::Episode && song.in_book.is_none()
        };
        let unmarked = files.get(file).filter(is_unmarked).cloned();
        self.change(|playback| playback.play_from(Queue::new(files, file), at.as_secs_f64()));
        self.errands.extend(unmarked.map(Errand::FindMarks));
    }

    /// What plays from now on is not a book any more.
    fn close_book(&mut self) {
        self.keep_place();
        self.leave_book();
    }

    fn leave_book(&mut self) {
        if self.listening.take().is_some() {
            self.choice = None;
            self.show_cover();
            self.order(Order::Speed(1.0));
            self.be_as_loud(1.0);
        }
    }

    /// What is to be remembered of the book that is read, after its identifier.
    pub fn bookmark(&self) -> Option<(String, Bookmark)> {
        let listening = self.listening.as_ref()?;
        let bookmark = listening.bookmark()?;
        Some((listening.id().to_owned(), bookmark))
    }

    /// The listener may be about to leave.
    pub fn keep_place(&mut self) {
        let bookmark = self.bookmark();
        let errand = bookmark.map(|(id, bookmark)| Errand::Keep(id, bookmark));
        self.errands.extend(errand);
    }

    fn show_cover(&mut self) {
        self.face = Face::Cover;
        self.control = Control::Play;
    }

    fn order(&mut self, order: Order<Track>) {
        self.errands.push(Errand::Play(order));
    }

    /// The words of a song were looked for.
    pub fn learn(&mut self, track: &Track, words: Option<Lyrics>) {
        if self.song() == Some(track) {
            let is_said = |words: &Lyrics| words.lines().iter().any(|it| !it.text.is_empty());
            self.words = words.filter(is_said);
            self.awaits_words = false;
            self.leads_to_words = self.words.is_some();
            if !self.leads_to_words && self.control == Control::Show(Face::Words) {
                self.control = Control::Show(Face::Queue);
            }
        }
    }

    pub fn take(&mut self, report: Report, now: Instant) {
        match report {
            // What was told beside a file stays when there is nothing in it: a chapter that is
            // alone is the whole.
            Report::Marked(_, marks) if marks.len() < 2 => {}
            Report::Marked(ticket, marks) if self.is_at(ticket) => self.learn_chapters(marks),
            Report::Reached(ticket, _) => {
                self.change(|playback| playback.take(report));
                if self.is_at(ticket) {
                    self.reach(now);
                }
            }
            _ => self.change(|playback| playback.take(report)),
        }
    }

    /// The chapters that are told beside an episode were found.
    pub fn learn_marks(&mut self, track: &Track, marks: Vec<Mark>) {
        if self.song() == Some(track) {
            self.learn_chapters(marks);
        }
    }

    fn learn_chapters(&mut self, marks: Vec<Mark>) {
        if let Some(listening) = &mut self.listening {
            // The focus stays on the chapter that is heard.
            let is_on_current = self.chapter == listening.chapter();
            listening.learn(marks);
            if is_on_current {
                self.chapter = listening.chapter();
            }
        }
    }

    /// A finger touches one of the [buttons](Self::buttons).
    pub fn touch(&mut self, button: usize) {
        let control = self.buttons().get(button).copied();
        if let Some(control) = control.filter(|_| self.song().is_some()) {
            self.show(Face::Cover);
            self.choice = None;
            self.control = control;
            self.act(control);
        }
    }

    /// A finger touches one of the entries of the face, or of the choice that is open.
    pub fn touch_entry(&mut self, place: usize) {
        match (self.choice, self.face) {
            (Some((choice, _)), _) if place < choice.count() => {
                self.choice = Some((choice, place));
            }
            (Some(_), _) => return,
            (None, Face::Chapters) if place < self.chapters() => self.chapter = place,
            (None, Face::Words) => {
                let lines = self.words.as_ref().map_or(&[][..], Lyrics::lines);
                if !self.is_timed() || lines.get(place).is_none_or(|it| it.text.is_empty()) {
                    return;
                }
                self.line = Some(place);
            }
            (None, Face::Queue) if place < self.queue().upcoming().len() => {
                self.upcoming = place;
                self.is_on_removal = false;
            }
            _ => return,
        }
        self.press(Button::Confirm);
    }

    /// A finger takes one of the songs to come out of the queue.
    pub fn take_out(&mut self, upcoming: usize) {
        if upcoming < self.queue().upcoming().len() {
            let (focus, count) = (self.upcoming, self.queue().upcoming().len());
            self.change(|playback| playback.remove(upcoming));
            self.upcoming = focus.min(count.saturating_sub(2));
        }
    }

    /// A finger is on this part of the bar, from 0 to 1. The song goes on from there
    /// once it leaves.
    pub fn slide(&mut self, part: f64) {
        let (start, length) = self.span();
        self.seek_to(start + part * length);
    }

    /// Looks for this place in the file, in seconds.
    fn seek_to(&mut self, position: f64) {
        let file = self.queue().place();
        let file = |it: &Listening| it.book().files().get(file).map(|file| file.length);
        let length = match &self.listening {
            Some(listening) => file(listening),
            None => self.song().map(|track| track.song().length),
        };
        let last = (length.unwrap_or_default().as_secs_f64() - END).max(0.0);
        if !self.playback.has_ended() && last > 0.0 {
            self.sought = Some(position.clamp(0.0, last));
        }
    }

    /// Goes on from the place that was looked for.
    pub fn arrive(&mut self) {
        if let Some(position) = self.sought.take() {
            self.change(|playback| playback.seek(position));
            self.follow_listener();
        }
    }

    /// The listener went somewhere else in the book.
    fn follow_listener(&mut self) {
        let at = Duration::try_from_secs_f64(self.playback.position()).unwrap_or_default();
        let file = self.queue().place();
        if let Some(listening) = &mut self.listening {
            listening.go_to(file, at);
            self.keep_place();
        }
    }

    /// The sound of a book goes on.
    fn reach(&mut self, now: Instant) {
        let at = Duration::try_from_secs_f64(self.playback.position()).unwrap_or_default();
        let file = self.queue().place();
        let Some(listening) = &mut self.listening else {
            return;
        };
        listening.reach(file, at);
        // A seek is told even while the book stands still.
        if !self.playback.is_playing() {
            return;
        }
        let step = listening.time(now);
        if self.kept_at.is_none_or(|kept| now >= kept + KEPT_EVERY) {
            self.kept_at = Some(now);
            self.keep_place();
        }
        match step {
            None => {}
            Some(Step::GoesOn(loudness)) => self.be_as_loud(loudness),
            Some(Step::Stops) => {
                let mut until = None;
                if let Some(listening) = &mut self.listening {
                    until = listening.timer().map(timer::Timer::until);
                    listening.stop_at(None);
                }
                self.toggle();
                self.be_as_loud(1.0);
                // What faded was not heard.
                if matches!(until, Some(Until::After(_))) {
                    self.step(-timer::FADE.as_secs_f64());
                }
            }
        }
    }

    fn be_as_loud(&mut self, loudness: f64) {
        if self.loudness != loudness {
            self.loudness = loudness;
            self.order(Order::Loudness(loudness));
        }
    }

    /// Goes this far in the book, in seconds, from file to file.
    fn step(&mut self, distance: f64) {
        let Some(listening) = &self.listening else {
            return;
        };
        let (file, at) = listening.heard();
        let (to, place) = listening.book().away_from(file, at, distance);
        self.go_to(to, place);
    }

    fn go_to(&mut self, file: usize, at: Duration) {
        self.change(|playback| playback.go_to(file, at.as_secs_f64()));
        self.follow_listener();
    }

    /// Goes to the start of a chapter. False when there is none.
    fn go_to_chapter(&mut self, chapter: Option<usize>) -> bool {
        let listening = self.listening.as_ref();
        let chapter = listening
            .zip(chapter)
            .and_then(|(it, chapter)| it.book().chapters().get(chapter));
        let Some((file, start)) = chapter.map(|it| (it.file, it.start)) else {
            return false;
        };
        self.go_to(file, start);
        true
    }

    fn chapters(&self) -> usize {
        let listening = self.listening.as_ref();
        listening.map_or(0, |it| it.book().chapters().len())
    }

    pub fn press(&mut self, button: Button) {
        match (button, self.face) {
            (Button::Back, Face::Cover) if self.choice.is_none() => self.leave(),
            _ if self.song().is_none() => self.nudge(None),
            (Button::Action, _) => self.toggle(),
            (Button::Previous, _) if self.listening.is_some() => self.step(-BACK),
            (Button::Next, _) if self.listening.is_some() => self.step(FORWARD),
            (Button::Previous, _) => self.act(Control::Previous),
            (Button::Next, _) => self.act(Control::Next),
            _ if self.choice.is_some() => self.press_in_choice(button),
            (_, Face::Cover) => self.press_beside_cover(button),
            (_, Face::Words) => self.press_in_words(button),
            (_, Face::Queue) => self.press_in_queue(button),
            (_, Face::Chapters) => self.press_in_chapters(button),
        }
    }

    /// The pages show what plays from then on, and where the listener is in the book.
    fn leave(&mut self) {
        self.keep_place();
        self.signs.push(Sign::Leave);
    }

    pub fn repeat(&mut self, held: Held) {
        match (held.button, self.control) {
            (Button::Left, Control::Position) if held.long => self.look_for(-LONG_STEP),
            (Button::Right, Control::Position) if held.long => self.look_for(LONG_STEP),
            _ => self.press(held.button),
        }
    }

    /// The song goes on from the place that was looked for once the button is up:
    /// a server is not asked for all those on the way.
    pub fn release(&mut self, button: Button) {
        if matches!(button, Button::Left | Button::Right) {
            self.arrive();
        }
    }

    fn press_beside_cover(&mut self, button: Button) {
        let buttons = self.buttons();
        match (button, self.control) {
            (Button::Left, Control::Position) => self.look_for(-STEP),
            (Button::Right, Control::Position) => self.look_for(STEP),
            (Button::Down, Control::Position) => self.control = Control::Play,
            (Button::Up, control) if control != Control::Position => {
                self.control = Control::Position;
            }
            (Button::Left | Button::Right, control) => {
                match beside(&buttons, &control, button == Button::Right) {
                    Some(control) => self.control = control,
                    None => self.nudge(direction_of(button)),
                }
            }
            (Button::Confirm, control) => self.act(control),
            _ => self.nudge(direction_of(button)),
        }
    }

    fn act(&mut self, control: Control) {
        match control {
            Control::Position => self.toggle(),
            Control::Show(face) => self.show(face),
            Control::Choose(choice) => {
                self.choice = Some((choice, self.chosen(choice).unwrap_or(0)));
            }
            Control::Shuffle => {
                let is_shuffled = !self.queue().is_shuffled();
                self.change(|playback| playback.shuffle(is_shuffled, &mut rand::rng()));
            }
            Control::Previous if self.listening.is_some() => self.go_back_in_book(),
            Control::Next if self.listening.is_some() => {
                let next = self.listening.as_ref().map(|it| it.chapter() + 1);
                if !self.go_to_chapter(next) {
                    self.nudge(None);
                }
            }
            Control::Previous => self.change(Playback::go_back),
            Control::Play => self.toggle(),
            Control::Next if self.can_skip() => self.change(Playback::skip),
            Control::Next => self.nudge(None),
            Control::Repeat => {
                let repeat = match self.queue().repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                };
                self.change(|playback| playback.repeat(repeat));
            }
        }
    }

    /// Whether another song or chapter comes after this one, when the listener asks for
    /// it.
    pub fn can_skip(&self) -> bool {
        if let Some(listening) = &self.listening {
            return listening.chapter() + 1 < self.chapters();
        }
        let queue = self.queue();
        queue.upcoming().len() > 0 || (queue.repeat == Repeat::All && !queue.is_empty())
    }

    pub fn toggle(&mut self) {
        let ended = self.listening.as_ref().filter(|_| self.has_ended());
        if let Some(listening) = ended {
            // A book that was heard to its end starts over. One that failed goes on from
            // the last place that was heard.
            let (file, at) = if self.playback.is_over() && listening.book().ends_here() {
                (0, Duration::ZERO)
            } else {
                listening.heard()
            };
            self.go_to(file, at);
            if self.is_playing() {
                return;
            }
        }
        self.change(Playback::toggle);
    }

    fn go_back_in_book(&mut self) {
        let is_started = self.position() > STARTED;
        let chapter = self.listening.as_ref().map_or(0, Listening::chapter);
        self.go_to_chapter(Some(chapter.saturating_sub(usize::from(!is_started))));
    }

    fn press_in_choice(&mut self, button: Button) {
        let Some((choice, focus)) = self.choice else {
            return;
        };
        match button {
            Button::Up if focus > 0 => self.choice = Some((choice, focus - 1)),
            Button::Down if focus + 1 < choice.count() => {
                self.choice = Some((choice, focus + 1));
            }
            Button::Confirm => {
                self.choice = None;
                self.choose(choice, focus);
            }
            Button::Back => self.choice = None,
            _ => self.nudge(direction_of(button)),
        }
    }

    fn choose(&mut self, choice: Choice, value: usize) {
        let Some(listening) = &mut self.listening else {
            return;
        };
        match choice {
            Choice::Speed => {
                if let Some(&speed) = SPEEDS.get(value) {
                    listening.hasten(speed);
                    self.order(Order::Speed(speed));
                    self.keep_place();
                }
            }
            Choice::Timer => {
                listening.stop_at(timer::CHOICES.get(value).copied());
                self.be_as_loud(1.0);
            }
        }
    }

    fn press_in_chapters(&mut self, button: Button) {
        match button {
            Button::Up if self.chapter > 0 => self.chapter -= 1,
            Button::Down if self.chapter + 1 < self.chapters() => self.chapter += 1,
            Button::Confirm => {
                self.go_to_chapter(Some(self.chapter));
                if !self.is_playing() {
                    self.toggle();
                }
                self.show(Face::Cover);
            }
            Button::Back => self.show(Face::Cover),
            _ => self.nudge(direction_of(button)),
        }
    }

    fn look_for(&mut self, distance: f64) {
        let last = self.length() - END;
        let from = self.position();
        let to = (from + distance).clamp(0.0, last.max(0.0));
        if self.playback.has_ended() || last <= 0.0 || to == from {
            let is_right = distance > 0.0;
            self.nudge(Some(if is_right {
                Direction::Right
            } else {
                Direction::Left
            }));
        } else {
            self.sought = Some(self.span().0 + to);
        }
    }

    fn press_in_words(&mut self, button: Button) {
        match button {
            Button::Up => self.look_at_line(Direction::Up),
            Button::Down => self.look_at_line(Direction::Down),
            Button::Confirm => match self.line.filter(|_| self.is_on_line()) {
                Some(line) => self.sing(line),
                None => self.toggle(),
            },
            Button::Back if self.is_on_line() => self.line = None,
            Button::Back => self.show(Face::Cover),
            Button::Left => self.nudge(Some(Direction::Left)),
            Button::Right => self.nudge(Some(Direction::Right)),
            _ => self.nudge(None),
        }
    }

    /// Goes to the closest line that has words.
    fn look_at_line(&mut self, direction: Direction) {
        let lines = self.words.as_ref().map_or(&[][..], Lyrics::lines);
        let is_said = |line: &usize| !lines[*line].text.is_empty();
        let line = if direction == Direction::Down {
            let next = self.line().map_or(0, |line| line + 1);
            // Words without times show their first line.
            let next = next.max(usize::from(!self.is_timed()));
            (next..lines.len()).find(is_said)
        } else {
            (0..self.line().unwrap_or(0)).rev().find(is_said)
        };
        match line {
            Some(_) => self.line = line,
            None => self.nudge(Some(direction)),
        }
    }

    fn is_timed(&self) -> bool {
        self.words.as_ref().is_some_and(Lyrics::is_timed)
    }

    fn sing(&mut self, line: usize) {
        self.line = None;
        let lines = self.words.as_ref().map_or(&[][..], Lyrics::lines);
        if let Some(line) = lines.get(line) {
            let at = line.at.as_secs_f64();
            if !self.is_playing() {
                self.toggle();
            }
            self.change(|playback| playback.seek(at));
        }
    }

    fn press_in_queue(&mut self, button: Button) {
        let count = self.queue().upcoming().len();
        let upcoming = self.upcoming;
        match button {
            Button::Up if upcoming > 0 => self.upcoming -= 1,
            Button::Down if upcoming + 1 < count => self.upcoming += 1,
            Button::Right if count > 0 && !self.is_on_removal => self.is_on_removal = true,
            Button::Left if self.is_on_removal => self.is_on_removal = false,
            Button::Confirm if self.is_on_removal => {
                self.change(|playback| playback.remove(upcoming));
                self.upcoming = upcoming.min(count.saturating_sub(2));
                self.is_on_removal = count > 1;
            }
            Button::Confirm if count > 0 => {
                self.change(|playback| playback.jump(upcoming));
                self.upcoming = 0;
            }
            Button::Back => self.show(Face::Cover),
            _ => self.nudge(direction_of(button)),
        }
    }

    fn show(&mut self, face: Face) {
        self.face = face;
        self.line = None;
        self.upcoming = 0;
        self.is_on_removal = false;
        self.chapter = self.listening.as_ref().map_or(0, Listening::chapter);
    }

    fn nudge(&mut self, direction: Option<Direction>) {
        self.signs.push(Sign::Nudge(direction));
    }

    /// Does something with the songs, and follows them.
    fn change(&mut self, act: impl FnOnce(&mut Playback<Track>) -> Vec<Order<Track>>) {
        let before = self.song().cloned();
        let was_upcoming = self.queue().upcoming().len();
        let was_playing = self.is_playing();
        let orders = act(&mut self.playback);
        // The focus stays on the same song of the queue, unless it is the one that starts.
        let upcoming = self.queue().upcoming().len();
        let gone = was_upcoming.saturating_sub(upcoming);
        self.is_on_removal &= gone <= self.upcoming && upcoming > 0;
        self.upcoming = self.upcoming.saturating_sub(gone);
        self.errands.extend(orders.into_iter().map(Errand::Play));
        let song = self.song().cloned();
        if was_playing
            && !self.is_playing()
            && let Some(listening) = &mut self.listening
        {
            listening.rest();
            if self.playback.is_over() {
                listening.finish();
            }
            self.keep_place();
        }
        if song == before {
            return;
        }
        let files = self.listening.as_ref().map(|it| it.book().files());
        let is_of_book = |files: &[File]| {
            let id = song.as_ref().map(|track| &track.song().id);
            files.iter().any(|file| Some(&file.id) == id)
        };
        if files.is_some_and(|files| !is_of_book(files)) {
            self.close_book();
        }
        self.sought = None;
        self.line = None;
        self.words = None;
        // Nobody sings a book.
        let sung = song.filter(|_| self.listening.is_none());
        self.awaits_words = sung.is_some();
        self.errands.extend(sung.map(Errand::FindWords));
    }
}

/// What is on the left or on the right of this.
fn beside<T: Copy + PartialEq>(all: &[T], it: &T, is_right: bool) -> Option<T> {
    let place = all.iter().position(|one| one == it)?;
    let place = if is_right {
        place + 1
    } else {
        place.checked_sub(1)?
    };
    all.get(place).copied()
}

fn direction_of(button: Button) -> Option<Direction> {
    match button {
        Button::Up => Some(Direction::Up),
        Button::Down => Some(Direction::Down),
        Button::Left => Some(Direction::Left),
        Button::Right => Some(Direction::Right),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{Book, Mark};
    use crate::drive::Found;
    use crate::library::Song;

    const TIMED: &str = "[00:10]One\n[00:20]\n[00:30]Three";

    fn track(title: &str) -> Track {
        let song = Song {
            id: title.to_owned(),
            title: title.to_owned(),
            length: Duration::from_secs(100),
            ..Song::default()
        };
        Track::new(song, Found::default())
    }

    /// Plays these songs, the first of which has started.
    fn playing(titles: &[&str]) -> Stage {
        let mut playing = Stage::default();
        let tracks = titles.iter().map(|title| track(title)).collect();
        playing.play(Queue::new(tracks, 0));
        playing.take(Report::Started(1), Instant::now());
        playing.take_errands();
        playing
    }

    fn with_words(words: &str) -> Stage {
        let mut playing = playing(&["a", "b"]);
        let song = playing.song().cloned();
        if let Some(song) = song {
            playing.learn(&song, Some(Lyrics::parse(words)));
        }
        assert!(!playing.awaits_words());
        playing.act(Control::Show(Face::Words));
        assert_eq!(playing.face(), Face::Words);
        playing.take(Report::Reached(1, 0.0), Instant::now());
        playing
    }

    fn press(playing: &mut Stage, buttons: &[Button]) {
        for button in buttons {
            playing.press(*button);
            playing.release(*button);
        }
    }

    fn titles(playing: &Stage) -> Vec<&str> {
        let queue = playing.queue();
        let songs = queue.current().into_iter().chain(queue.upcoming());
        songs.map(|track| &*track.song().title).collect()
    }

    fn sought(playing: &mut Stage) -> Vec<f64> {
        let errands = playing.take_errands().into_iter();
        let places = errands.filter_map(|errand| match errand {
            Errand::Play(Order::Seek(position)) => Some(position),
            _ => None,
        });
        places.collect()
    }

    #[test]
    fn a_song_that_starts_has_its_words_looked_for() {
        let mut playing = Stage::default();
        let (first, second) = (track("a"), track("b"));
        playing.play(Queue::new(vec![first.clone(), second.clone()], 0));
        let errands = playing.take_errands();
        assert_eq!(errands.last(), Some(&Errand::FindWords(first.clone())));
        playing.learn(&first, Some(Lyrics::parse(TIMED)));
        press(&mut playing, &[Button::Right; 3]);
        assert_eq!(playing.control(), Control::Show(Face::Words));
        playing.take(Report::Started(2), Instant::now());
        assert_eq!(playing.control(), Control::Show(Face::Words));
        assert_eq!(playing.words(), None);
        // They came too late.
        playing.learn(&first, Some(Lyrics::parse(TIMED)));
        assert_eq!(playing.words(), None);
        // Nobody sings in this one.
        playing.learn(&second, Some(Lyrics::parse("[00:00]")));
        assert_eq!(playing.control(), Control::Show(Face::Queue));
        assert!(!playing.buttons().contains(&Control::Show(Face::Words)));
        let errands = playing.take_errands();
        assert_eq!(errands.last(), Some(&Errand::FindWords(second)));
    }

    #[test]
    fn without_a_song_the_listener_can_only_leave() {
        let mut playing = Stage::default();
        press(&mut playing, &[Button::Down, Button::Confirm]);
        assert_eq!(playing.face(), Face::Cover);
        assert!(!playing.take_signs().contains(&Sign::Leave));
        press(&mut playing, &[Button::Back]);
        assert_eq!(playing.take_signs(), [Sign::Leave]);
    }

    #[test]
    fn a_song_goes_to_the_place_that_was_looked_for_once_the_button_is_up() {
        let mut playing = playing(&["a", "b"]);
        playing.take(Report::Reached(1, 50.0), Instant::now());
        playing.press(Button::Up);
        assert_eq!(playing.control(), Control::Position);
        playing.press(Button::Right);
        for _ in 0..2 {
            playing.repeat(Held {
                button: Button::Right,
                long: true,
            });
        }
        playing.take(Report::Reached(1, 51.0), Instant::now());
        assert_eq!(playing.position(), 50.0 + STEP + 2.0 * LONG_STEP);
        assert!(sought(&mut playing).is_empty());
        playing.release(Button::Right);
        assert_eq!(sought(&mut playing), [85.0]);
        press(&mut playing, &[Button::Right; 5]);
        assert_eq!(playing.position(), 99.0);
        assert_eq!(
            playing.take_signs().last(),
            Some(&Sign::Nudge(Some(Direction::Right)))
        );
        // The place was in the song that has just ended.
        playing.press(Button::Left);
        playing.take(Report::Started(2), Instant::now());
        playing.release(Button::Left);
        assert_eq!(playing.position(), 0.0);
    }

    #[test]
    fn the_words_follow_the_song_until_a_line_is_chosen() {
        let mut playing = with_words(TIMED);
        assert_eq!(playing.line(), None);
        assert!(playing.words().is_some());
        playing.take(Report::Reached(1, 12.0), Instant::now());
        assert_eq!((playing.line(), playing.is_on_line()), (Some(0), false));
        press(&mut playing, &[Button::Down]);
        assert_eq!((playing.line(), playing.sung()), (Some(2), Some(0)));
        press(&mut playing, &[Button::Back]);
        assert_eq!((playing.face(), playing.line()), (Face::Words, Some(0)));
        press(&mut playing, &[Button::Down, Button::Confirm]);
        assert_eq!(sought(&mut playing), [30.0]);
        assert_eq!((playing.line(), playing.is_on_line()), (Some(2), false));
        press(&mut playing, &[Button::Confirm]);
        assert!(!playing.is_playing());
        press(&mut playing, &[Button::Up, Button::Confirm]);
        assert!(playing.is_playing());
        press(&mut playing, &[Button::Back]);
        assert_eq!(playing.face(), Face::Cover);
    }

    #[test]
    fn words_without_times_are_read_line_by_line() {
        let mut playing = with_words("One\n\nThree");
        press(&mut playing, &[Button::Down]);
        assert_eq!((playing.line(), playing.is_on_line()), (Some(2), false));
        press(&mut playing, &[Button::Up, Button::Up]);
        assert_eq!(playing.line(), Some(0));
        press(&mut playing, &[Button::Confirm]);
        assert!(!playing.is_playing());
        press(&mut playing, &[Button::Back]);
        assert_eq!(playing.face(), Face::Cover);
    }

    #[test]
    fn a_song_of_the_queue_is_chosen_or_taken_out() {
        let mut playing = playing(&["a", "b", "c", "d"]);
        playing.act(Control::Show(Face::Queue));
        assert_eq!(playing.face(), Face::Queue);
        press(
            &mut playing,
            &[Button::Down, Button::Right, Button::Confirm],
        );
        assert_eq!(titles(&playing), ["a", "b", "d"]);
        assert_eq!(playing.queue_focus(), (1, true));
        press(&mut playing, &[Button::Confirm]);
        assert_eq!(playing.queue_focus(), (0, true));
        press(&mut playing, &[Button::Left, Button::Confirm]);
        assert_eq!(titles(&playing), ["b"]);
        press(&mut playing, &[Button::Right, Button::Confirm]);
        assert_eq!(titles(&playing), ["b"]);
    }

    #[test]
    fn the_focus_stays_on_a_song_of_the_queue_that_moves_up() {
        let mut playing = playing(&["a", "b", "c", "d"]);
        playing.act(Control::Show(Face::Queue));
        press(&mut playing, &[Button::Down, Button::Right]);
        playing.take(Report::Started(2), Instant::now());
        assert_eq!(playing.queue_focus(), (0, true));
        // The button would take out another song.
        playing.take(Report::Started(3), Instant::now());
        assert_eq!(playing.queue_focus(), (0, false));
    }

    #[test]
    fn no_button_leads_out_of_what_is_there() {
        let buttons = [
            Button::Up,
            Button::Down,
            Button::Left,
            Button::Right,
            Button::Confirm,
            Button::Back,
            Button::Action,
            Button::Menu,
            Button::Previous,
            Button::Next,
        ];
        let mut playing = with_words(TIMED);
        for _ in 0..20_000 {
            press(
                &mut playing,
                &[buttons[rand::random_range(0..buttons.len())]],
            );
            let count = playing.queue().upcoming().len();
            assert!(playing.queue_focus().0 < count.max(1));
            assert!(count > 0 || !playing.queue_focus().1);
            let lines = playing.words().map_or(0, |words| words.lines().len());
            assert!(playing.line().is_none_or(|line| line < lines));
            let control = playing.control();
            assert!(control == Control::Position || playing.buttons().contains(&control));
            assert!((0.0..100.0).contains(&playing.position()));
        }
    }

    #[test]
    fn the_song_goes_on_from_where_a_finger_leaves_the_bar() {
        let mut playing = playing(&["a", "b"]);
        playing.take(Report::Reached(1, 10.0), Instant::now());
        playing.slide(0.5);
        assert_eq!(playing.position(), 50.0);
        playing.slide(0.7);
        playing.arrive();
        assert_eq!(playing.position(), 70.0);
        // Not the very end, where there is nothing to hear.
        playing.slide(2.0);
        assert!(playing.position() < playing.length());
    }

    #[test]
    fn a_finger_chooses_what_the_face_has() {
        let mut playing = playing(&["a", "b", "c", "d"]);
        let queue = playing.buttons().len() - 1;
        playing.touch(queue);
        assert_eq!(playing.face(), Face::Queue);
        playing.take_out(3);
        playing.take_out(1);
        assert_eq!(titles(&playing), ["a", "b", "d"]);
        playing.touch_entry(2);
        assert_eq!(titles(&playing), ["a", "b", "d"]);
        playing.touch_entry(1);
        assert_eq!(titles(&playing), ["d"]);
        playing.take_out(0);
        playing.touch(2);
        assert_eq!((playing.face(), playing.is_playing()), (Face::Cover, false));
    }

    /// Reads a book of two files, the first of which has two chapters of fifty seconds.
    fn reading() -> Stage {
        let mark = |start| Mark {
            title: None,
            start: Duration::from_secs(start),
        };
        let files = [("a", vec![mark(0), mark(50)]), ("b", vec![])];
        let files = files.map(|(id, marks)| File {
            id: id.to_owned(),
            title: id.to_owned(),
            length: Duration::from_secs(100),
            marks,
        });
        let book = Book::new(files.into());
        let listening = Listening::new("a".into(), book, 1.5, (0, Duration::from_secs(20)));
        let mut playing = Stage::default();
        playing.listen(listening, vec![track("a"), track("b")]);
        let errands = playing.take_errands();
        assert!(errands.contains(&Errand::Play(Order::Speed(1.5))));
        assert!(matches!(errands[1], Errand::Play(Order::Open(_, 1, 20.0))));
        assert!(!playing.awaits_words());
        hear(&mut playing, 1, 20.0);
        playing
    }

    fn hear(playing: &mut Stage, ticket: Ticket, position: f64) {
        playing.take(Report::Started(ticket), Instant::now());
        playing.take(Report::Reached(ticket, position), Instant::now());
    }

    fn heard(playing: &Stage) -> Option<(usize, u64)> {
        let (file, at) = playing.listening()?.heard();
        Some((file, at.as_secs()))
    }

    #[test]
    fn a_book_shows_its_chapters_and_goes_through_them() {
        let mut playing = reading();
        assert_eq!((playing.position(), playing.length()), (20.0, 50.0));
        playing.act(Control::Next);
        assert_eq!((playing.position(), playing.length()), (0.0, 50.0));
        assert_eq!(heard(&playing), Some((0, 50)));
        playing.act(Control::Previous);
        assert_eq!(heard(&playing), Some((0, 0)));
        playing.act(Control::Show(Face::Chapters));
        assert_eq!(
            (playing.face(), playing.chapter_focus()),
            (Face::Chapters, 0)
        );
        press(&mut playing, &[Button::Down, Button::Down, Button::Confirm]);
        assert_eq!(
            (playing.face(), heard(&playing)),
            (Face::Cover, Some((1, 0)))
        );
        assert_eq!(playing.length(), 100.0);
    }

    #[test]
    fn the_place_in_a_book_is_kept_as_the_listener_leaves_the_player() {
        let mut playing = reading();
        playing.take_errands();
        hear(&mut playing, 1, 21.0);
        assert!(playing.take_errands().is_empty());
        press(&mut playing, &[Button::Back]);
        let errands = playing.take_errands();
        let Some(Errand::Keep(_, bookmark)) = errands.first() else {
            panic!("the place is not kept");
        };
        assert_eq!(bookmark.place.at, Duration::from_secs(21));
    }

    #[test]
    fn a_book_whose_end_is_not_there_does_not_start_over() {
        let file = File {
            id: "a".to_owned(),
            title: "a".to_owned(),
            length: Duration::from_secs(100),
            marks: Vec::new(),
        };
        let length = Duration::from_secs(300);
        let book = Book::within(vec![(Duration::ZERO, file)], length);
        let mut playing = Stage::default();
        let listening = Listening::new("a".into(), book, 1.0, (0, Duration::ZERO));
        playing.listen(listening, vec![track("a")]);
        hear(&mut playing, 1, 99.0);
        playing.take(Report::Ended(1), Instant::now());
        assert!(playing.has_ended());
        playing.toggle();
        assert!(heard(&playing) >= Some((0, 99)));
    }

    #[test]
    fn a_step_leaves_a_file_for_the_other_and_a_pause_lasts() {
        let mut playing = reading();
        playing.toggle();
        playing.press(Button::Next);
        playing.press(Button::Next);
        playing.press(Button::Next);
        assert_eq!(heard(&playing), Some((1, 10)));
        assert!(!playing.is_playing());
        playing.press(Button::Previous);
        assert_eq!(heard(&playing), Some((0, 95)));
    }

    #[test]
    fn the_bar_goes_through_the_chapter_by_small_steps_and_faster_when_held() {
        let mut playing = reading();
        press(&mut playing, &[Button::Up, Button::Left]);
        assert_eq!(heard(&playing), Some((0, 15)));
        playing.press(Button::Right);
        playing.repeat(Held {
            button: Button::Right,
            long: true,
        });
        playing.release(Button::Right);
        assert_eq!(heard(&playing), Some((0, 35)));
    }

    #[test]
    fn a_finger_on_the_bar_stays_in_the_chapter() {
        let mut playing = reading();
        playing.act(Control::Next);
        playing.slide(0.5);
        assert_eq!(playing.position(), 25.0);
        playing.arrive();
        assert_eq!(heard(&playing), Some((0, 75)));
    }

    #[test]
    fn the_timer_stops_the_book_a_little_before_what_faded() {
        let mut playing = reading();
        press(&mut playing, &[Button::Right; 4]);
        press(&mut playing, &[Button::Confirm]);
        assert_eq!(
            playing.choice(),
            Some((Choice::Timer, timer::CHOICES.len()))
        );
        for _ in &timer::CHOICES {
            playing.press(Button::Up);
        }
        playing.press(Button::Confirm);
        assert_eq!(
            (playing.choice(), playing.chosen(Choice::Timer)),
            (None, Some(0))
        );
        let start = Instant::now();
        let mut at = |minutes: u64, position| {
            let now = start + Duration::from_secs(60 * minutes);
            playing.take(Report::Reached(1, position), now);
            playing.is_playing()
        };
        assert!(at(0, 30.0));
        assert!(at(14, 40.0));
        assert!(!at(15, 45.0));
        assert_eq!(heard(&playing), Some((0, 35)));
        assert_eq!(playing.chosen(Choice::Timer), Some(timer::CHOICES.len()));
    }

    #[test]
    fn a_seek_in_a_pause_neither_counts_for_the_timer_nor_starts_the_book() {
        let mut playing = reading();
        playing.choose(Choice::Timer, 0);
        let start = Instant::now();
        let after = |minutes: u64| start + Duration::from_secs(60 * minutes);
        playing.take(Report::Reached(1, 30.0), after(0));
        playing.toggle();
        for minutes in [1, 60, 120] {
            playing.press(Button::Previous);
            playing.take(Report::Reached(1, 15.0), after(minutes));
            assert!(!playing.is_playing());
        }
        playing.toggle();
        playing.take(Report::Reached(1, 16.0), after(180));
        assert!(playing.is_playing());
        let wait = playing.listening().and_then(Listening::wait);
        assert_eq!(wait, Some(Duration::from_secs(15 * 60)));
    }

    #[test]
    fn a_step_out_of_a_chapter_is_not_its_end() {
        let mut playing = reading();
        playing.choose(Choice::Timer, timer::CHOICES.len() - 1);
        playing.take(Report::Reached(1, 49.0), Instant::now());
        playing.toggle();
        playing.press(Button::Next);
        playing.take(Report::Reached(1, 79.0), Instant::now());
        assert!(!playing.is_playing());
        playing.toggle();
        playing.take(Report::Reached(1, 79.5), Instant::now());
        assert!(playing.is_playing());
        hear(&mut playing, 2, 0.0);
        assert!(!playing.is_playing());
    }

    #[test]
    fn a_book_that_fails_goes_on_from_the_last_place_that_was_heard() {
        let mut playing = reading();
        playing.take(Report::Reached(1, 99.0), Instant::now());
        // The second file cannot be read.
        playing.take(Report::Started(2), Instant::now());
        playing.take(Report::Failed(2), Instant::now());
        playing.take(Report::Ended(2), Instant::now());
        assert!(!playing.is_playing());
        assert_eq!(heard(&playing), Some((0, 99)));
        playing.toggle();
        assert_eq!(
            (heard(&playing), playing.is_playing()),
            (Some((0, 99)), true)
        );
        // Then the drive is taken away, twice.
        for _ in 0..2 {
            let ticket = (1..20).find(|&it| playing.is_at(it)).unwrap_or_default();
            hear(&mut playing, ticket, 60.0);
            playing.take(Report::Failed(ticket), Instant::now());
            playing.take(Report::Started(ticket + 1), Instant::now());
            playing.take(Report::Failed(ticket + 1), Instant::now());
            playing.take(Report::Ended(ticket + 1), Instant::now());
            assert!(!playing.is_playing());
            playing.toggle();
            assert_eq!(heard(&playing), Some((0, 60)));
        }
    }

    #[test]
    fn the_chapters_that_the_player_reads_are_those_of_the_file_that_is_heard() {
        let mut playing = reading();
        hear(&mut playing, 2, 60.0);
        let marks = [0, 30, 70].map(|start| Mark {
            title: None,
            start: Duration::from_secs(start),
        });
        playing.take(Report::Marked(1, Vec::new()), Instant::now());
        playing.take(Report::Marked(2, marks.to_vec()), Instant::now());
        assert_eq!(playing.chapters(), 5);
        assert_eq!((playing.position(), playing.length()), (30.0, 40.0));
    }

    #[test]
    fn a_book_is_remembered_and_gives_way_to_the_music() {
        let mut playing = reading();
        playing.take_errands();
        playing.take(Report::Reached(1, 30.0), Instant::now());
        playing.play(Queue::new(vec![track("song")], 0));
        let errands = playing.take_errands();
        let Some(Errand::Keep(id, bookmark)) = errands.first() else {
            panic!("the place is lost");
        };
        assert_eq!((&**id, bookmark.speed), ("a", 1.5));
        assert_eq!(bookmark.place.at, Duration::from_secs(30));
        assert!(errands.contains(&Errand::Play(Order::Speed(1.0))));
        assert!(playing.listening().is_none());
    }

    #[test]
    fn a_book_that_ended_is_finished_and_starts_over() {
        let mut playing = reading();
        playing.go_to(1, Duration::from_secs(99));
        let ticket = (1..10).find(|&it| playing.is_at(it)).unwrap_or_default();
        playing.take(Report::Reached(ticket, 99.0), Instant::now());
        playing.take_errands();
        playing.take(Report::Ended(ticket), Instant::now());
        let errands = playing.take_errands();
        let is_finished = |it: &Errand| matches!(it, Errand::Keep(_, it) if it.place.is_finished);
        assert!(errands.iter().any(is_finished));
        playing.toggle();
        assert_eq!(heard(&playing), Some((0, 0)));
        assert!(playing.is_playing());
    }
}
