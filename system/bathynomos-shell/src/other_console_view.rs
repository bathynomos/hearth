//! The part of the view that shows the stage "Prepare another console"
//! (`docs/design/content.md`, "Another console").

use bathynomos_card::machines::{Machine, Medium};
use cxx_qt_lib::{QList, QString, QVariant};

use crate::bridge::controller::ffi;
use crate::controller::{QVariantMap, ShellController, bytes, map, maps};
use crate::installation::Disk;
use crate::state::{ConsoleRow, OtherConsoleStep, Shell};

#[derive(Clone, PartialEq)]
pub struct OtherConsoleView {
    step: ffi::OtherConsoleStep,
    percent: u8,
    /// The version offered, and whether it comes from the network.
    version: String,
    online: bool,
    rows: Vec<RowView>,
    /// The console chosen; none before.
    console: Option<&'static Machine>,
    /// Whether what starts that console is out of reach.
    lacks_hekate: bool,
    /// Whether the card that could not be prepared is as it was.
    untouched: bool,
    cards: Vec<CardView>,
    /// The card that a dialog asks to erase.
    asked: Option<CardView>,
}

#[derive(Clone, PartialEq)]
struct RowView {
    /// Of the maker, of the console, or of its model under its maker; empty for a PC.
    name: String,
    /// How many models a maker has; 0 for a console.
    models: i32,
    unfolded: bool,
    nested: bool,
    later_screen: bool,
    is_card: bool,
}

#[derive(Clone, PartialEq)]
struct CardView {
    name: String,
    size: u64,
    too_small: bool,
}

impl OtherConsoleView {
    pub fn of(shell: &Shell) -> Self {
        let (step, console, percent) = match shell.other_console_step() {
            None => (ffi::OtherConsoleStep::NoOtherConsole, None, 0),
            Some(OtherConsoleStep::Searching) => {
                (ffi::OtherConsoleStep::LookingForRelease, None, 0)
            }
            Some(OtherConsoleStep::NoRelease) => (ffi::OtherConsoleStep::NoRelease, None, 0),
            Some(OtherConsoleStep::Consoles) => (ffi::OtherConsoleStep::ChoosingConsole, None, 0),
            Some(OtherConsoleStep::Cards(machine)) => {
                (ffi::OtherConsoleStep::ChoosingCard, Some(machine), 0)
            }
            Some(OtherConsoleStep::Writing(machine, percent)) => {
                (ffi::OtherConsoleStep::WritingCard, Some(machine), percent)
            }
            Some(OtherConsoleStep::Ready(machine)) => {
                (ffi::OtherConsoleStep::CardIsReady, Some(machine), 100)
            }
            Some(OtherConsoleStep::Failed(machine)) => {
                (ffi::OtherConsoleStep::CardFailed, Some(machine), 0)
            }
        };
        let card = |disk: &Disk| CardView {
            name: disk.model.clone().unwrap_or_default(),
            size: disk.size,
            too_small: console.is_some_and(|console| disk.size < console.min_size()),
        };
        let choosing = step == ffi::OtherConsoleStep::ChoosingCard;
        Self {
            step,
            percent,
            version: shell.other_console_version().unwrap_or_default().to_owned(),
            online: shell.other_console_online(),
            rows: RowView::all(shell),
            console,
            lacks_hekate: shell.lacks_hekate(),
            untouched: shell.card_is_untouched(),
            cards: if choosing {
                shell.cards().into_iter().map(card).collect()
            } else {
                Vec::new()
            },
            asked: shell.asked_card().map(card),
        }
    }

    /// As it follows `before`: the stage and the dialog keep what they say while they fade
    /// out.
    pub fn after(mut self, before: &Self) -> Self {
        let asked = self.asked.take().or_else(|| before.asked.clone());
        if self.step == ffi::OtherConsoleStep::NoOtherConsole {
            self = before.clone();
        }
        Self { asked, ..self }
    }
}

impl RowView {
    fn all(shell: &Shell) -> Vec<Self> {
        let rows = shell.console_rows();
        let row = |row: &ConsoleRow| match *row {
            ConsoleRow::Maker(maker) => Self {
                name: maker.to_owned(),
                models: i32::try_from(shell.models_of(maker)).unwrap_or(i32::MAX),
                unfolded: shell.is_unfolded(maker),
                nested: false,
                later_screen: false,
                is_card: false,
            },
            ConsoleRow::Console(machine) => {
                let nested = machine
                    .maker
                    .is_some_and(|maker| rows.contains(&ConsoleRow::Maker(maker)));
                let model = machine.model.map(str::to_owned);
                Self {
                    name: if nested {
                        model.unwrap_or_default()
                    } else {
                        name(machine)
                    },
                    models: 0,
                    unfolded: false,
                    nested,
                    later_screen: machine.later_screen,
                    is_card: machine.medium == Medium::Card,
                }
            }
        };
        rows.iter().map(row).collect()
    }

    fn entries(&self) -> [(&'static str, QVariant); 6] {
        [
            ("name", QVariant::from(&QString::from(self.name.as_str()))),
            ("models", QVariant::from(&self.models)),
            ("unfolded", QVariant::from(&self.unfolded)),
            ("nested", QVariant::from(&self.nested)),
            ("laterScreen", QVariant::from(&self.later_screen)),
            ("isCard", QVariant::from(&self.is_card)),
        ]
    }
}

/// Empty for a PC.
fn name(machine: &Machine) -> String {
    let words: Vec<_> = machine.maker.into_iter().chain(machine.model).collect();
    words.join(" ")
}

impl CardView {
    fn entries(&self) -> [(&'static str, QVariant); 3] {
        [
            ("name", QVariant::from(&QString::from(self.name.as_str()))),
            ("size", QVariant::from(&bytes(self.size))),
            ("tooSmall", QVariant::from(&self.too_small)),
        ]
    }
}

impl ShellController {
    pub(crate) fn other_console_step(&self) -> ffi::OtherConsoleStep {
        self.other_console_view().step
    }

    pub(crate) fn other_console_percent(&self) -> i32 {
        self.other_console_view().percent.into()
    }

    pub(crate) fn other_console_version(&self) -> QString {
        QString::from(self.other_console_view().version.as_str())
    }

    pub(crate) fn other_console_online(&self) -> bool {
        self.other_console_view().online
    }

    pub(crate) fn console_rows(&self) -> QList<QVariant> {
        maps(self.other_console_view().rows.iter().map(RowView::entries))
    }

    pub(crate) fn other_console(&self) -> QVariantMap {
        let view = self.other_console_view();
        let entries = |console: &Machine| {
            map([
                ("name", QVariant::from(&QString::from(name(console)))),
                ("isCard", QVariant::from(&(console.medium == Medium::Card))),
                ("minSize", QVariant::from(&bytes(console.min_size()))),
                ("needsHekate", QVariant::from(&console.needs_hekate())),
                ("lacksHekate", QVariant::from(&view.lacks_hekate)),
                ("untouched", QVariant::from(&view.untouched)),
            ])
        };
        view.console.map(entries).unwrap_or_default()
    }

    pub(crate) fn cards(&self) -> QList<QVariant> {
        maps(
            self.other_console_view()
                .cards
                .iter()
                .map(CardView::entries),
        )
    }

    pub(crate) fn asked_card(&self) -> QVariantMap {
        let asked = self.other_console_view().asked.as_ref();
        asked.map(|card| map(card.entries())).unwrap_or_default()
    }
}
