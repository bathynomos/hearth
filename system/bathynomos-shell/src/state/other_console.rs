//! The stage "Prepare another console" of Settings: the console to prepare, the card or the
//! drive that installs it, then the writing, which goes on while the stage is closed
//! (`docs/design/content.md`, "Another console").

use bathynomos_card::machines::{MACHINES, Machine};
use bathynomos_card::release::Source;
use bathynomos_card::write::Request;
use bathynomos_design::sounds::Sound;

use super::settings::Place;
use super::{
    Act, Confirm, Direction, Disk, Effect, NoticeKind, SPINNER_MINIMUM_MS, Shell, Subject, step_in,
};
use crate::cards::{Command, Found, LookId, Places, Report};
use crate::drives::RemovableDisk;

/// A row of the list of consoles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleRow {
    /// One who made several, which show under it while it is unfolded.
    Maker(&'static str),
    Console(&'static Machine),
}

/// What the stage shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtherConsoleStep {
    /// It looks for a release.
    Searching,
    /// Neither the drives nor the network have one.
    NoRelease,
    Consoles,
    /// The cards and the drives that the player can have erased for this console.
    Cards(&'static Machine),
    /// This much is written, in percent.
    Writing(&'static Machine, u8),
    Ready(&'static Machine),
    Failed(&'static Machine),
}

/// The buttons of a card that is ready, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReadyButton {
    Done,
    Another,
}

impl ReadyButton {
    pub const ALL: [Self; 2] = [Self::Done, Self::Another];
}

/// What A does on the stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OtherConsoleAccept {
    Look,
    Console(ConsoleRow),
    /// That at this place among the cards.
    Card(usize),
    Ready(ReadyButton),
    TryAgain,
}

#[derive(Debug, Clone, Default)]
pub(super) struct OtherConsole {
    /// While the stage is open and nothing is written.
    stage: Option<Stage>,
    work: Option<Work>,
    /// Tells the answer of one look from that of the one before.
    last: LookId,
    /// The disk that a dialog asks to erase.
    asked: Option<Disk>,
}

/// The choice of what to write.
#[derive(Debug, Clone)]
struct Stage {
    /// Where the release was looked for.
    places: Places,
    /// None while it is looked for.
    found: Option<Option<Found>>,
    since_ms: u64,
    /// Held while the spinner has not shown long enough.
    answer: Option<Option<Found>>,
    /// The maker whose consoles show.
    unfolded: Option<&'static str>,
    row: Option<ConsoleRow>,
    /// Once it is chosen.
    machine: Option<&'static Machine>,
    /// The drive of the focused card, which keeps the focus when others come.
    card: Option<String>,
}

impl Stage {
    fn found(&self) -> Option<&Found> {
        self.found.as_ref()?.as_ref()
    }

    /// Those that the release can prepare.
    fn machines(&self) -> impl Iterator<Item = &'static Machine> {
        let offered = self.found().map(|found| &*found.release.machines);
        let offered = offered.unwrap_or_default();
        MACHINES
            .iter()
            .filter(|machine| offered.contains(&machine.id))
    }

    /// A maker of one console shows it at once.
    fn rows(&self) -> Vec<ConsoleRow> {
        let mut rows = Vec::new();
        for machine in self.machines() {
            let folds = machine.maker.filter(|_| self.models(machine.maker) > 1);
            if let Some(maker) = folds {
                if !rows.contains(&ConsoleRow::Maker(maker)) {
                    rows.push(ConsoleRow::Maker(maker));
                }
                if self.unfolded != Some(maker) {
                    continue;
                }
            }
            rows.push(ConsoleRow::Console(machine));
        }
        rows
    }

    /// How many consoles of `maker` the release can prepare, whatever their screens.
    fn models(&self, maker: Option<&str>) -> usize {
        self.machines()
            .filter(|machine| machine.maker == maker && !machine.later_screen)
            .count()
    }

    fn focused_row(&self) -> Option<ConsoleRow> {
        self.row.or_else(|| self.rows().first().copied())
    }

    /// Whether what it offers is still there.
    fn is_current(&self, places: &Places) -> bool {
        match self.found().map(|found| &found.source) {
            None => self.places == *places,
            Some(Source::Online) => places.online,
            Some(Source::Directory(directory)) => places.mounts.contains(directory),
        }
    }
}

#[derive(Debug, Clone)]
struct Work {
    machine: &'static Machine,
    online: bool,
    state: WorkState,
    /// Whether the stage has shown how it ended.
    seen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkState {
    Writing(u8),
    Ready(ReadyButton),
    Failed { untouched: bool },
}

impl OtherConsole {
    pub(super) fn is_writing(&self) -> bool {
        let state = self.work.as_ref().map(|work| work.state);
        matches!(state, Some(WorkState::Writing(_)))
    }

    /// The next step begins without what came of the last card.
    fn start_again(&mut self) {
        self.work = None;
        self.stage = None;
    }
}

impl Shell {
    /// What the stage shows while it is open.
    pub fn other_console_step(&self) -> Option<OtherConsoleStep> {
        if self.settings_screen.place() != Place::OtherConsole || !self.settings_open() {
            return None;
        }
        if let Some(work) = &self.other_console.work {
            return Some(match work.state {
                WorkState::Writing(percent) => OtherConsoleStep::Writing(work.machine, percent),
                WorkState::Ready(_) => OtherConsoleStep::Ready(work.machine),
                WorkState::Failed { .. } => OtherConsoleStep::Failed(work.machine),
            });
        }
        let stage = self.other_console.stage.as_ref();
        Some(match stage.and_then(|stage| stage.found.as_ref()) {
            None => OtherConsoleStep::Searching,
            Some(None) => OtherConsoleStep::NoRelease,
            Some(Some(_)) => match stage.and_then(|stage| stage.machine) {
                None => OtherConsoleStep::Consoles,
                Some(machine) => OtherConsoleStep::Cards(machine),
            },
        })
    }

    /// The version that the stage offers.
    pub fn other_console_version(&self) -> Option<&str> {
        let found = self.other_console.stage.as_ref()?.found()?;
        Some(&found.release.version)
    }

    /// Whether what is offered, or was written last, comes from the network.
    pub fn other_console_online(&self) -> bool {
        if let Some(work) = &self.other_console.work {
            return work.online;
        }
        let stage = self.other_console.stage.as_ref();
        let found = stage.and_then(Stage::found);
        found.is_some_and(|found| found.source == Source::Online)
    }

    pub fn console_rows(&self) -> Vec<ConsoleRow> {
        let stage = self.other_console.stage.as_ref();
        stage.map(Stage::rows).unwrap_or_default()
    }

    /// How many models the row of a maker holds.
    pub fn models_of(&self, maker: &str) -> usize {
        let stage = self.other_console.stage.as_ref();
        stage.map_or(0, |stage| stage.models(Some(maker)))
    }

    pub fn is_unfolded(&self, maker: &str) -> bool {
        let stage = self.other_console.stage.as_ref();
        stage.and_then(|stage| stage.unfolded) == Some(maker)
    }

    /// Whether the console chosen starts by hekate, and neither the network nor the drive of
    /// the release has it.
    pub fn lacks_hekate(&self) -> bool {
        let stage = self.other_console.stage.as_ref();
        let needs = stage
            .and_then(|stage| stage.machine)
            .is_some_and(Machine::needs_hekate);
        let found = stage.and_then(Stage::found);
        needs && !self.connected() && !found.is_some_and(|found| found.release.brings_hekate)
    }

    /// Whether the card that could not be prepared is as it was.
    pub fn card_is_untouched(&self) -> bool {
        let work = self.other_console.work.as_ref();
        work.is_some_and(|work| work.state == WorkState::Failed { untouched: true })
    }

    /// The disks that the player can take away, but for the one that holds the release and
    /// those that keep games of this console. None while something to write on them lacks.
    pub fn cards(&self) -> Vec<&Disk> {
        if self.lacks_hekate() {
            return Vec::new();
        }
        let stage = self.other_console.stage.as_ref();
        let source = stage
            .and_then(Stage::found)
            .and_then(|found| match &found.source {
                Source::Online => None,
                Source::Directory(directory) => Some(directory),
            });
        let erasable = self.preparable_disks();
        let holds_release =
            |card: &RemovableDisk| source.is_some_and(|source| card.mounts.contains(source));
        self.removable_disks()
            .iter()
            .filter(|card| !holds_release(card) && erasable.contains(&&card.disk))
            .map(|card| &card.disk)
            .collect()
    }

    /// The focused row of the step: a console, a card or a button.
    pub fn other_console_focus(&self) -> Option<usize> {
        let stage = self.other_console.stage.as_ref();
        match self.other_console_step()? {
            OtherConsoleStep::Searching | OtherConsoleStep::Writing(..) => None,
            OtherConsoleStep::NoRelease => self.connected().then_some(0),
            OtherConsoleStep::Consoles => {
                let focused = stage?.focused_row()?;
                stage?.rows().iter().position(|&row| row == focused)
            }
            OtherConsoleStep::Cards(_) => self.focused_card().map(|(index, _)| index),
            OtherConsoleStep::Ready(_) => match self.other_console.work.as_ref()?.state {
                WorkState::Ready(button) => ReadyButton::ALL.iter().position(|&b| b == button),
                _ => None,
            },
            OtherConsoleStep::Failed(_) => Some(0),
        }
    }

    fn focused_card(&self) -> Option<(usize, &Disk)> {
        let cards = self.cards();
        let drive = self.other_console.stage.as_ref()?.card.as_ref();
        let index = cards
            .iter()
            .position(|card| Some(&card.drive) == drive)
            .unwrap_or(0);
        Some((index, cards.get(index).copied()?))
    }

    /// The disk that a dialog asks to erase, whether a menu is over it or not.
    pub fn asked_card(&self) -> Option<&Disk> {
        self.settings_dialog()
            .filter(|&confirm| confirm == Confirm::PrepareCard)?;
        self.other_console.asked.as_ref()
    }

    pub(super) fn other_console_accepts(&self) -> Option<OtherConsoleAccept> {
        let stage = self.other_console.stage.as_ref();
        Some(match self.other_console_step()? {
            OtherConsoleStep::Searching | OtherConsoleStep::Writing(..) => return None,
            OtherConsoleStep::NoRelease => {
                self.other_console_focus()?;
                OtherConsoleAccept::Look
            }
            OtherConsoleStep::Consoles => OtherConsoleAccept::Console(stage?.focused_row()?),
            OtherConsoleStep::Cards(machine) => {
                let (index, card) = self.focused_card()?;
                if card.size < machine.min_size() {
                    return None;
                }
                OtherConsoleAccept::Card(index)
            }
            OtherConsoleStep::Ready(_) => match self.other_console.work.as_ref()?.state {
                WorkState::Ready(button) => OtherConsoleAccept::Ready(button),
                _ => return None,
            },
            OtherConsoleStep::Failed(_) => OtherConsoleAccept::TryAgain,
        })
    }

    pub(super) fn act_other_console(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        match action {
            Act::Back => {
                self.stop_repeat();
                self.leave_other_console_step();
                Vec::new()
            }
            Act::Move(direction) => {
                if self.move_on_other_console(direction) {
                    Vec::new()
                } else {
                    self.boundary(Some(direction), repeat)
                }
            }
            Act::Accept => match self.other_console_accepts() {
                Some(accept) => {
                    self.stop_repeat();
                    self.accept_other_console(accept)
                }
                None => Vec::new(),
            },
        }
    }

    /// From the cards to the consoles, else out of the stage.
    fn leave_other_console_step(&mut self) {
        if let Some(stage) = &mut self.other_console.stage
            && self.other_console.work.is_none()
            && stage.machine.take().is_some()
        {
            return;
        }
        self.settings_screen.place = Place::Rows;
    }

    /// False at an edge.
    fn move_on_other_console(&mut self, direction: Direction) -> bool {
        if matches!(direction, Direction::Left | Direction::Right) {
            return false;
        }
        match self.other_console_step() {
            Some(OtherConsoleStep::Consoles) => {
                let Some(stage) = &mut self.other_console.stage else {
                    return false;
                };
                let next = step_in(&stage.rows(), stage.focused_row(), direction);
                stage.row = next.or(stage.row);
                next.is_some()
            }
            Some(OtherConsoleStep::Cards(_)) => {
                let cards: Vec<_> = (0..self.cards().len()).collect();
                let focused = self.focused_card().map(|(index, _)| index);
                let next = step_in(&cards, focused, direction);
                let drive = next.and_then(|index| Some(self.cards().get(index)?.drive.clone()));
                if let (Some(stage), Some(drive)) = (&mut self.other_console.stage, drive) {
                    stage.card = Some(drive);
                    return true;
                }
                false
            }
            Some(OtherConsoleStep::Ready(_)) => {
                let Some(Work {
                    state: WorkState::Ready(button),
                    ..
                }) = &mut self.other_console.work
                else {
                    return false;
                };
                step_in(&ReadyButton::ALL, Some(*button), direction)
                    .inspect(|&next| *button = next)
                    .is_some()
            }
            _ => false,
        }
    }

    fn accept_other_console(&mut self, accept: OtherConsoleAccept) -> Vec<Effect> {
        match accept {
            // The stage looks for a release as it opens.
            OtherConsoleAccept::Look
            | OtherConsoleAccept::TryAgain
            | OtherConsoleAccept::Ready(ReadyButton::Another) => self.other_console.start_again(),
            OtherConsoleAccept::Ready(ReadyButton::Done) => self.leave_other_console_step(),
            OtherConsoleAccept::Console(row) => {
                if let Some(stage) = &mut self.other_console.stage {
                    stage.row = Some(row);
                    match row {
                        ConsoleRow::Maker(maker) => {
                            let folds = stage.unfolded == Some(maker);
                            stage.unfolded = (!folds).then_some(maker);
                        }
                        ConsoleRow::Console(machine) => {
                            stage.machine = Some(machine);
                            stage.card = None;
                        }
                    }
                }
            }
            OtherConsoleAccept::Card(_) if self.writing() => return self.ask_to_wait(),
            OtherConsoleAccept::Card(card) => {
                self.other_console.asked = self.cards().get(card).copied().cloned();
                self.show_settings_dialog(Some(Confirm::PrepareCard));
            }
        }
        Vec::new()
    }

    /// The player confirmed that the card is erased.
    pub(super) fn prepare_card(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        let Some(disk) = self.other_console.asked.take() else {
            return Vec::new();
        };
        if self.writing() {
            return self.ask_to_wait();
        }
        let stage = self.other_console.stage.as_ref();
        let Some((machine, found)) = stage.and_then(|stage| Some((stage.machine?, stage.found()?)))
        else {
            return Vec::new();
        };
        let request = Request {
            source: found.source.clone(),
            version: found.release.version.clone(),
            machine: machine.id.to_owned(),
        };
        self.other_console.work = Work::start(&request);
        self.other_console.stage = None;
        vec![Effect::Card(Command::Write(disk, request))]
    }

    pub(super) fn card_reported(&mut self, report: Report) {
        let other = &mut self.other_console;
        match report {
            Report::Looked(look, answer) => {
                if let Some(stage) = &mut other.stage
                    && look == other.last
                    && stage.found.is_none()
                {
                    stage.answer = Some(answer);
                }
            }
            Report::UnderWay(request) => other.work = Work::start(&request),
            Report::Progress(percent) => {
                if let Some(work) = &mut other.work {
                    work.state = WorkState::Writing(percent);
                }
            }
            Report::Written => {
                self.card_ended(WorkState::Ready(ReadyButton::Done), NoticeKind::CardReady);
            }
            Report::NotWritten { untouched } => {
                self.card_ended(WorkState::Failed { untouched }, NoticeKind::CardNotReady);
            }
        }
    }

    /// The end shows in place of the progress, or in a notice when the stage is closed.
    fn card_ended(&mut self, state: WorkState, notice: NoticeKind) {
        let is_open = self.other_console_step().is_some();
        if let Some(work) = &mut self.other_console.work {
            work.state = state;
        }
        if !is_open {
            self.notify(notice, Subject::Card);
        } else if matches!(state, WorkState::Failed { .. }) {
            self.sound = Some(Sound::Error);
        }
    }

    pub(super) fn other_console_deadline_ms(&self) -> Option<u64> {
        let stage = self.other_console.stage.as_ref()?;
        stage.answer.as_ref()?;
        Some(stage.since_ms + SPINNER_MINIMUM_MS)
    }

    /// Looks for a release as the stage opens, and again when what it offers went or when
    /// one may have come.
    pub(super) fn follow_other_console(&mut self) -> Option<Effect> {
        let asked = self.other_console.asked.as_ref();
        if asked.is_some_and(|asked| !self.cards().contains(&asked)) {
            self.other_console.asked = None;
            if self.settings_dialog() == Some(Confirm::PrepareCard) {
                self.show_settings_dialog(None);
            }
        }
        let is_open = self.other_console_step().is_some();
        let writes = self.other_console.is_writing();
        let other = &mut self.other_console;
        other.work = other.work.take().filter(|work| is_open || !work.seen);
        if let Some(work) = &mut other.work {
            work.seen = is_open && !writes;
        }
        if !is_open || self.other_console.work.is_some() {
            self.other_console.stage = None;
            return None;
        }
        let places = Places {
            mounts: self
                .removable_disks()
                .iter()
                .flat_map(|card| card.mounts.clone())
                .collect(),
            online: self.connected(),
        };
        let now_ms = self.now_ms;
        let current = self.other_console.stage.as_mut();
        let Some(stage) = current.filter(|stage| stage.is_current(&places)) else {
            return self.look_for_release(places);
        };
        if stage.answer.is_some() && now_ms >= stage.since_ms + SPINNER_MINIMUM_MS {
            stage.found = stage.answer.take();
        }
        let card = self.focused_card().map(|(_, card)| card.drive.clone());
        if let Some(stage) = &mut self.other_console.stage {
            stage.card = card;
        }
        None
    }

    fn look_for_release(&mut self, places: Places) -> Option<Effect> {
        if self.settings_dialog() == Some(Confirm::PrepareCard) {
            self.show_settings_dialog(None);
        }
        let looks = places.online || !places.mounts.is_empty();
        let other = &mut self.other_console;
        other.asked = None;
        other.stage = Some(Stage {
            places: places.clone(),
            found: (!looks).then_some(None),
            since_ms: self.now_ms,
            answer: None,
            unfolded: None,
            row: None,
            machine: None,
            card: None,
        });
        looks.then(|| {
            other.last = other.last.next();
            Effect::Card(Command::Look(other.last, places))
        })
    }
}

impl Work {
    fn start(request: &Request) -> Option<Self> {
        Some(Self {
            machine: Machine::find(&request.machine)?,
            online: request.source == Source::Online,
            state: WorkState::Writing(0),
            seen: false,
        })
    }
}
