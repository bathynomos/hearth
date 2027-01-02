//! The games that the player adds, and what becomes of them: the state behind the page.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use bathynomos_prepare::Interrupt;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QMap, QMapPair_QString_QVariant,
    QModelIndex, QString, QStringList, QUrl, QVariant,
};
use tempfile::TempDir;
use tracing::{error, warn};

use crate::bridge::ffi::{Preparation, Problem, Stage, Step};
use crate::drives::{self, Drive};
use crate::home::{self, Home};
use crate::language;
use crate::work::{self, Found, Game, Missing, Source, Told, Tools, Trouble};

/// The roles of the model, `Qt::UserRole` and after.
const TITLE: i32 = 0x100;
const SYSTEM: i32 = 0x101;
const SIZE: i32 = 0x102;
const COVER: i32 = 0x103;
const CHOSEN: i32 = 0x104;
const PATCH: i32 = 0x105;
const STEP: i32 = 0x106;
const WAYS: i32 = 0x107;
const WAY: i32 = 0x108;
const SEVERAL: i32 = 0x109;
const FILES: i32 = 0x10a;

/// The program that reads CHD files, beside this one.
const DISC_READER: &str = "bathynomos-prepare-disc";

/// The folder of the lists of titles, beside this program.
const CATALOG: &str = "catalog";

/// How much of the work is done before the time left is worth telling.
const MEANINGFUL: f64 = 0.02;

pub struct PreparationRust {
    pub(crate) stage: Stage,
    pub(crate) looking: bool,
    pub(crate) problems: QList<QVariant>,
    pub(crate) drives: QList<QVariant>,
    /// That chosen among them, or -1.
    pub(crate) drive: i32,
    /// The row of the game that is worked on.
    pub(crate) current: i32,
    /// The place of this game among those to prepare, from 1.
    pub(crate) place: i32,
    /// How much of all the work is done, from 0 to 1.
    pub(crate) share: f64,
    /// Until the end of it, or -1 when that is not known yet.
    pub(crate) seconds_left: i32,
    pub(crate) prepared: i32,
    /// What plugins need before the games can be prepared.
    pub(crate) missing: QList<QVariant>,
    state: State,
}

#[derive(Default)]
struct State {
    games: Vec<Row>,
    /// What could not be added, and what could not be prepared.
    troubles: Vec<(String, Trouble)>,
    found_drives: Vec<Drive>,
    /// A folder that the player named.
    folder: Option<PathBuf>,
    /// The rows of the games that are worked on, in order.
    working: Vec<usize>,
    started: Option<Instant>,
    /// Stops the thread that works, if there is one.
    interrupt: Option<Arc<Interrupt>>,
    /// How many threads look for games.
    lookers: usize,
    /// The files that plugins need, in the order of the property.
    needed: Vec<Missing>,
    /// A thread is looking at which drives are there.
    looks_at_drives: bool,
    /// The covers, for the window to read.
    covers: Option<TempDir>,
}

/// A game in the list.
struct Row {
    game: Game,
    chosen: bool,
    /// The cover found with the game.
    own_cover: Option<PathBuf>,
}

impl Default for PreparationRust {
    fn default() -> Self {
        Self {
            stage: Stage::Empty,
            looking: false,
            problems: QList::default(),
            drives: QList::default(),
            drive: -1,
            current: -1,
            place: 0,
            share: 0.0,
            seconds_left: -1,
            prepared: 0,
            missing: QList::default(),
            state: State::default(),
        }
    }
}

impl Drop for PreparationRust {
    fn drop(&mut self) {
        self.state.stop();
    }
}

impl State {
    fn stop(&mut self) {
        if let Some(interrupt) = self.interrupt.take() {
            interrupt.stop();
        }
    }

    /// Writes the cover that was found with a game where the window can read it.
    fn keep_cover(&mut self, cover: &[u8]) -> Option<PathBuf> {
        if self.covers.is_none() {
            self.covers = tempfile::tempdir().ok();
        }
        let path = self
            .covers
            .as_ref()?
            .path()
            .join(self.games.len().to_string());
        fs::write(&path, cover).ok()?;
        Some(path)
    }

    fn output(&self, drive: i32) -> Option<PathBuf> {
        let drive = usize::try_from(drive).ok()?;
        match self.found_drives.get(drive) {
            Some(drive) => Some(drive.path.clone()),
            None => self.folder.clone(),
        }
    }

    /// The bytes of the games that are worked on, those before `place` and those of all.
    fn bytes(&self, place: usize) -> (u64, u64) {
        let sizes = self
            .working
            .iter()
            .map(|&row| self.games[row].game.source.size());
        (sizes.clone().take(place).sum(), sizes.sum())
    }
}

/// What the work uses, beside this program and in the folder of the app.
fn tools() -> Option<Tools> {
    let program = env::current_exe().ok()?;
    let beside = program.parent()?;
    let home = home::home();
    Some(Tools {
        disc_reader: beside
            .join(DISC_READER)
            .with_extension(env::consts::EXE_EXTENSION),
        catalog: beside.join(CATALOG),
        plugins: home.map(Home::used_plugins).unwrap_or_default(),
        work: home.map(Home::work).unwrap_or_default(),
        language: language::spoken(),
    })
}

pub fn path_of(url: &QUrl) -> Option<PathBuf> {
    let path = url.to_local_file()?;
    (!path.is_empty()).then(|| PathBuf::from(path.to_string()))
}

fn url_of(path: &std::path::Path) -> QUrl {
    QUrl::from_local_file(&QString::from(&*path.to_string_lossy()))
}

/// Setters that tell the window of a change; the window itself only reads these properties.
macro_rules! told_to_window {
    ($($set:ident($field:ident: $kind:ty), $changed:ident;)+) => {
        impl Preparation {
            $(fn $set(mut self: Pin<&mut Self>, $field: $kind) {
                if self.$field != $field {
                    self.as_mut().rust_mut().$field = $field;
                    self.$changed();
                }
            })+
        }
    };
}

told_to_window! {
    set_stage(stage: Stage), stage_changed;
    set_looking(looking: bool), looking_changed;
    set_problems(problems: QList<QVariant>), problems_changed;
    set_drives(drives: QList<QVariant>), drives_changed;
    set_drive(drive: i32), drive_changed;
    set_current(current: i32), current_changed;
    set_place(place: i32), place_changed;
    set_share(share: f64), share_changed;
    set_seconds_left(seconds_left: i32), seconds_left_changed;
    set_prepared(prepared: i32), prepared_changed;
    set_missing(missing: QList<QVariant>), missing_changed;
}

impl Preparation {
    pub fn count(&self) -> i32 {
        self.state.games.len() as i32
    }

    pub fn chosen(&self) -> i32 {
        let chosen = self.state.games.iter().filter(|row| row.chosen);
        chosen.count() as i32
    }

    /// The bytes of the games chosen.
    pub fn size(&self) -> f64 {
        let chosen = self.state.games.iter().filter(|row| row.chosen);
        chosen.map(|row| row.game.source.size()).sum::<u64>() as f64
    }

    pub fn add(mut self: Pin<&mut Self>, places: &QList<QUrl>) {
        let paths: Vec<_> = places.iter().filter_map(path_of).collect();
        let Some(tools) = tools().filter(|_| !paths.is_empty() && self.stage != Stage::Working)
        else {
            return;
        };
        if self.stage == Stage::Ended {
            self.as_mut().start_over();
        }
        let state = &mut self.as_mut().rust_mut().state;
        let interrupt = Arc::clone(state.interrupt.get_or_insert_default());
        let window = self.qt_thread();
        let tell = move |told| {
            // The window may be gone.
            let _ = window.queue(move |preparation| preparation.hear(told));
        };
        match work::look(paths, tools, interrupt, tell) {
            Ok(()) => {
                self.as_mut().rust_mut().state.lookers += 1;
                self.set_looking(true);
            }
            Err(error) => error!(%error, "no thread can start"),
        }
    }

    fn hear(mut self: Pin<&mut Self>, told: Told) {
        match told {
            Told::Found(found) => self.take(found),
            Told::Refused(name, trouble) => self.note(name, trouble),
            Told::Looked => {
                let mut rust = self.as_mut().rust_mut();
                rust.state.lookers = rust.state.lookers.saturating_sub(1);
                let looking = rust.state.lookers > 0;
                self.set_looking(looking);
            }
            Told::Started(place) => {
                let row = self.state.working.get(place).map_or(-1, |&row| row as i32);
                self.as_mut().set_current(row);
                self.as_mut().set_place(place as i32 + 1);
                self.as_mut().roles_changed(STEP);
                self.advance(0.0);
            }
            Told::Done(share) => self.advance(share),
            Told::Packed => {
                let prepared = self.prepared + 1;
                self.set_prepared(prepared);
            }
            Told::NotPacked(trouble) => {
                let row = usize::try_from(self.current).ok();
                let title = row
                    .and_then(|row| self.state.games.get(row))
                    .map(|row| row.title());
                self.note(title.unwrap_or_default(), trouble);
            }
            Told::Ended => {
                self.as_mut().rust_mut().state.interrupt = None;
                self.set_stage(Stage::Ended);
            }
        }
    }

    /// Tells how much is done, when `share` of the current game is.
    fn advance(mut self: Pin<&mut Self>, share: f64) {
        let place = usize::try_from(self.place - 1).unwrap_or_default();
        let row = self.state.working.get(place);
        let size = row.map_or(0, |&row| self.state.games[row].game.source.size());
        let (before, all) = self.state.bytes(place);
        let done = (before as f64 + share * size as f64) / all.max(1) as f64;
        let left = self.state.started.filter(|_| done >= MEANINGFUL);
        let left = left.map_or(-1, |started| {
            (started.elapsed().as_secs_f64() * (1.0 - done) / done) as i32
        });
        self.as_mut().set_share(done);
        self.set_seconds_left(left);
    }

    fn take(mut self: Pin<&mut Self>, found: Found) {
        let same = |row: &Row| match (&row.game.source, &found.game.source) {
            // Its files may have been joined to others.
            (Source::Raw(here), Source::Raw(new)) => {
                new.files.iter().all(|file| here.files.contains(file))
            }
            (here, new) => here == new,
        };
        if self.state.games.iter().any(same) {
            return;
        }
        let last = self.count();
        self.as_mut()
            .begin_insert_rows(&QModelIndex::default(), last, last);
        let state = &mut self.as_mut().rust_mut().state;
        let own_cover = found.cover.and_then(|cover| state.keep_cover(&cover));
        state.games.push(Row {
            game: found.game,
            chosen: found.chosen,
            own_cover,
        });
        self.as_mut().end_insert_rows();
        self.as_mut().games_changed();
        self.set_stage(Stage::Listed);
    }

    fn note(mut self: Pin<&mut Self>, name: String, trouble: Trouble) {
        let troubles = &mut self.as_mut().rust_mut().state.troubles;
        troubles.push((name, trouble));
        let problems = troubles.iter().map(|(name, trouble)| {
            map(&[
                ("name", QVariant::from(&QString::from(name))),
                ("problem", QVariant::from(&problem(trouble).0.repr)),
                ("detail", QVariant::from(&QString::from(problem(trouble).1))),
            ])
        });
        let problems = problems.collect::<Vec<_>>().into();
        self.set_problems(problems);
    }

    pub fn choose(mut self: Pin<&mut Self>, row: i32, chosen: bool) {
        self.as_mut().change(row, |row| row.chosen = chosen);
        self.games_changed();
    }

    pub fn rename(self: Pin<&mut Self>, row: i32, title: &QString) {
        let title = title.to_string().trim().to_owned();
        self.change(row, |row| {
            row.game.title = (!title.is_empty()).then_some(title);
        });
    }

    pub fn cover(self: Pin<&mut Self>, row: i32, picture: &QUrl) {
        let picture = path_of(picture);
        self.change(row, |row| row.game.cover = picture);
    }

    pub fn patch(self: Pin<&mut Self>, row: i32, patch: &QUrl) {
        let patch = path_of(patch);
        self.change(row, |row| row.game.patch = patch);
    }

    pub fn choose_way(self: Pin<&mut Self>, row: i32, way: i32) {
        self.change(row, |row| {
            if let (Source::Raw(raw), Ok(way)) = (&mut row.game.source, usize::try_from(way)) {
                raw.way = way.min(raw.ways.len().saturating_sub(1));
            }
        });
    }

    pub fn join(mut self: Pin<&mut Self>, row: i32, files: &QList<QUrl>) {
        let place = usize::try_from(row).ok();
        let (Some(tools), Some(here)) = (tools(), place.and_then(|it| self.state.games.get(it)))
        else {
            return;
        };
        let Source::Raw(raw) = &here.game.source else {
            return;
        };
        let title = here.title();
        // As the search names them, so that one is known for the same.
        let files = files.iter().filter_map(path_of);
        let files = files
            .filter_map(|file| fs::canonicalize(file).ok())
            .collect();
        let joined = match raw.with(files, &tools.plugins) {
            Ok(joined) => joined,
            Err(why) => return self.note(title, work::no_chain(why)),
        };
        // Those that were games of their own are a part of this one now.
        let is_part = |row: &Row| match &row.game.source {
            Source::Raw(raw) => raw.files.iter().all(|file| joined.files.contains(file)),
            Source::Found(_) => false,
        };
        let parts: Vec<_> = (0..self.state.games.len())
            .filter(|&other| Some(other) != place && is_part(&self.state.games[other]))
            .collect();
        self.as_mut()
            .change(row, |row| row.game.source = Source::Raw(joined));
        for part in parts.into_iter().rev() {
            let part_row = part as i32;
            self.as_mut()
                .begin_remove_rows(&QModelIndex::default(), part_row, part_row);
            self.as_mut().rust_mut().state.games.remove(part);
            self.as_mut().end_remove_rows();
        }
        self.games_changed();
    }

    fn change(mut self: Pin<&mut Self>, row: i32, change: impl FnOnce(&mut Row)) {
        let state = &mut self.as_mut().rust_mut().state;
        let game = usize::try_from(row)
            .ok()
            .and_then(|row| state.games.get_mut(row));
        if let Some(game) = game {
            change(game);
            let index = self.index(row, 0, &QModelIndex::default());
            self.data_changed(&index, &index, &QList::default());
        }
    }

    pub fn refresh_drives(mut self: Pin<&mut Self>) {
        if self.state.looks_at_drives {
            return;
        }
        let window = self.qt_thread();
        // A drive can take long to answer.
        let looking = thread::Builder::new().name("drives".into()).spawn(move || {
            let found = drives::list().unwrap_or_else(|error| {
                warn!(%error, "the drives cannot be listed");
                Vec::new()
            });
            // The window may be gone.
            let _ = window.queue(move |preparation| preparation.have_drives(found));
        });
        match looking {
            Ok(_) => self.as_mut().rust_mut().state.looks_at_drives = true,
            Err(error) => error!(%error, "no thread can start"),
        }
    }

    fn have_drives(mut self: Pin<&mut Self>, found: Vec<Drive>) {
        self.as_mut().rust_mut().state.looks_at_drives = false;
        // What is written there now changes the room left, and the choice was made.
        if found == self.state.found_drives || self.stage == Stage::Working {
            return;
        }
        let chosen = self.state.output(self.drive);
        self.as_mut().rust_mut().state.found_drives = found;
        self.show_drives(chosen);
    }

    /// Shows the drives, then the folder that the player named, and keeps `chosen`, if it is
    /// still there.
    fn show_drives(mut self: Pin<&mut Self>, chosen: Option<PathBuf>) {
        let state = &self.state;
        let mut paths: Vec<_> = state
            .found_drives
            .iter()
            .map(|it| it.path.clone())
            .collect();
        let mut drives: Vec<_> = state
            .found_drives
            .iter()
            .map(|drive| {
                map(&[
                    ("name", QVariant::from(&QString::from(&drive.name))),
                    ("free", QVariant::from(&(drive.free as f64))),
                ])
            })
            .collect();
        if let Some(folder) = &state.folder {
            let name = folder.file_name().unwrap_or(folder.as_os_str());
            drives.push(map(&[
                (
                    "name",
                    QVariant::from(&QString::from(&*name.to_string_lossy())),
                ),
                ("free", QVariant::from(&-1.0)),
            ]));
            paths.push(folder.clone());
        }
        let kept = chosen.and_then(|chosen| paths.iter().position(|path| *path == chosen));
        let drive = match kept {
            Some(kept) => kept as i32,
            None if paths.is_empty() => -1,
            None => 0,
        };
        self.as_mut().set_drives(drives.into());
        self.set_drive(drive);
    }

    pub fn choose_drive(self: Pin<&mut Self>, drive: i32) {
        self.set_drive(drive);
    }

    pub fn choose_folder(mut self: Pin<&mut Self>, folder: &QUrl) {
        let folder = path_of(folder);
        self.as_mut().rust_mut().state.folder.clone_from(&folder);
        self.show_drives(folder);
    }

    pub fn prepare(mut self: Pin<&mut Self>) {
        let (Some(tools), Some(output)) = (tools(), self.state.output(self.drive)) else {
            return;
        };
        let rows = self.state.games.iter().enumerate();
        let (working, games): (Vec<_>, Vec<_>) = rows
            .filter(|(_, row)| row.chosen)
            .map(|(place, row)| (place, row.game.clone()))
            .unzip();
        if games.is_empty() || self.stage != Stage::Listed || self.looking {
            return;
        }
        let needed = work::missing(games.iter(), &tools.plugins);
        // So that the same files are asked for again after the player closed the question.
        self.as_mut().set_missing(QList::default());
        self.as_mut().show_missing(needed);
        if !self.missing.is_empty() {
            return;
        }
        let interrupt = Arc::new(Interrupt::new());
        let window = self.qt_thread();
        let tell = move |told| {
            // The window may be gone.
            let _ = window.queue(move |preparation| preparation.hear(told));
        };
        if let Err(error) = work::prepare(games, output, tools, Arc::clone(&interrupt), tell) {
            error!(%error, "no thread can start");
            return;
        }
        let state = &mut self.as_mut().rust_mut().state;
        state.interrupt = Some(interrupt);
        state.working = working;
        state.started = Some(Instant::now());
        self.as_mut().set_current(-1);
        self.as_mut().set_place(0);
        self.as_mut().set_prepared(0);
        self.as_mut().set_share(0.0);
        self.as_mut().set_seconds_left(-1);
        self.as_mut().set_stage(Stage::Working);
        self.roles_changed(STEP);
    }

    fn show_missing(mut self: Pin<&mut Self>, needed: Vec<Missing>) {
        let language = language::spoken();
        let missing = needed.iter().map(|it| {
            let manifest = &it.plugin.manifest;
            let label = manifest.translated(&it.asked.label, &language);
            let given = it.plugin.file(&it.asked);
            let given = given.and_then(|path| path.file_name()).unwrap_or_default();
            map(&[
                ("plugin", QVariant::from(&QString::from(&manifest.name))),
                ("label", QVariant::from(&QString::from(label))),
                (
                    "file",
                    QVariant::from(&QString::from(&*given.to_string_lossy())),
                ),
                ("games", QVariant::from(&(it.games as i32))),
            ])
        });
        let missing = missing.collect::<Vec<_>>().into();
        self.as_mut().rust_mut().state.needed = needed;
        self.set_missing(missing);
    }

    pub fn give(mut self: Pin<&mut Self>, missing: i32, file: &QUrl) {
        let mut needed = self.state.needed.clone();
        let chosen = usize::try_from(missing)
            .ok()
            .and_then(|it| needed.get_mut(it));
        let (Some(missing), Some(home)) = (chosen, home::home()) else {
            return;
        };
        let asked = missing.asked.clone();
        missing.plugin.give(&asked, path_of(file));
        if let Err(error) = home.plugins().keep(&missing.plugin) {
            error!(%error, "what was given to a plugin is not kept");
            return;
        }
        // The other files of the same plugin are kept with this one.
        let plugin = missing.plugin.clone();
        for other in &mut needed {
            if other.plugin.manifest.id == plugin.manifest.id {
                other.plugin = plugin.clone();
            }
        }
        self.as_mut().show_missing(needed);
    }

    pub fn prepare_others(mut self: Pin<&mut Self>) {
        let Some(tools) = tools() else {
            return;
        };
        let games = &mut self.as_mut().rust_mut().state.games;
        for row in games {
            row.chosen &= work::lacks(&row.game, &tools.plugins).is_empty();
        }
        self.as_mut().roles_changed(CHOSEN);
        self.as_mut().games_changed();
        self.as_mut().show_missing(Vec::new());
        self.prepare();
    }

    pub fn stop(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().state.stop();
    }

    pub fn start_over(mut self: Pin<&mut Self>) {
        self.as_mut().begin_reset_model();
        let state = &mut self.as_mut().rust_mut().state;
        state.stop();
        state.games.clear();
        state.troubles.clear();
        state.covers = None;
        self.as_mut().end_reset_model();
        self.as_mut().games_changed();
        self.as_mut().set_problems(QList::default());
        self.as_mut().set_current(-1);
        self.set_stage(Stage::Empty);
    }

    pub fn row_count(&self, parent: &QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { self.count() }
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let Some(row) = row.and_then(|row| self.state.games.get(row)) else {
            return QVariant::default();
        };
        let text = |text: &str| QVariant::from(&QString::from(text));
        let raw = match &row.game.source {
            Source::Raw(raw) => Some(raw),
            Source::Found(_) => None,
        };
        match role {
            TITLE => text(&row.title()),
            SYSTEM => text(&row.game.source.system()),
            SIZE => QVariant::from(&(row.game.source.size() as f64)),
            COVER => {
                let cover = row.game.cover.as_ref().or(row.own_cover.as_ref());
                QVariant::from(&cover.map(|cover| url_of(cover)).unwrap_or_default())
            }
            CHOSEN => QVariant::from(&row.chosen),
            PATCH => {
                let name = row.game.patch.as_ref().and_then(|patch| patch.file_name());
                text(&name.unwrap_or_default().to_string_lossy())
            }
            STEP => QVariant::from(&self.step(index.row()).repr),
            WAYS => {
                let ways = raw.iter().flat_map(|raw| &raw.ways);
                QVariant::from(&QStringList::from(
                    &ways
                        .map(|way| QString::from(&way.name))
                        .collect::<QList<_>>(),
                ))
            }
            WAY => QVariant::from(&raw.map_or(-1, |raw| raw.way as i32)),
            SEVERAL => {
                let way = raw.and_then(|raw| raw.ways.get(raw.way));
                QVariant::from(&way.is_some_and(|way| way.several))
            }
            FILES => QVariant::from(&raw.map_or(1, |raw| raw.files.len() as i32)),
            _ => QVariant::default(),
        }
    }

    /// Where the game of a row is in the work.
    fn step(&self, row: i32) -> Step {
        if self.stage != Stage::Working {
            return Step::Idle;
        }
        if row == self.current {
            return Step::Current;
        }
        let waiting = self.state.working.iter().skip(self.place as usize);
        match waiting.copied().any(|waiting| waiting as i32 == row) {
            true => Step::Waiting,
            false => Step::Idle,
        }
    }

    /// Tells that a role of all the games changed.
    fn roles_changed(self: Pin<&mut Self>, role: i32) {
        let first = self.index(0, 0, &QModelIndex::default());
        let last = self.index(self.count() - 1, 0, &QModelIndex::default());
        let mut roles = QList::default();
        roles.append(role);
        self.data_changed(&first, &last, &roles);
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (role, name) in [
            (TITLE, "title"),
            (SYSTEM, "system"),
            (SIZE, "size"),
            (COVER, "cover"),
            (CHOSEN, "chosen"),
            (PATCH, "patch"),
            (STEP, "step"),
            (WAYS, "ways"),
            (WAY, "way"),
            (SEVERAL, "several"),
            (FILES, "files"),
        ] {
            names.insert(role, QByteArray::from(name));
        }
        names
    }
}

impl Row {
    fn title(&self) -> String {
        let title = self.game.title.clone();
        title.unwrap_or_else(|| self.game.source.title())
    }
}

pub fn map(entries: &[(&str, QVariant)]) -> QVariant {
    let mut map = QMap::<QMapPair_QString_QVariant>::default();
    for (key, value) in entries {
        map.insert(QString::from(*key), value.clone());
    }
    QVariant::from(&map)
}

/// The problem that the window tells, and what comes with it.
fn problem(trouble: &Trouble) -> (Problem, &str) {
    let plain = match trouble {
        Trouble::Said(sentence) => return (Problem::Said, sentence),
        Trouble::PluginFailed(plugin) => return (Problem::PluginFailed, plugin),
        Trouble::NotForThisComputer(plugin) => return (Problem::NotForThisComputer, plugin),
        Trouble::Unfinished(plugin) => return (Problem::Unfinished, plugin),
        Trouble::Damaged => Problem::Damaged,
        Trouble::Encrypted => Problem::Encrypted,
        Trouble::Unknown => Problem::Unknown,
        Trouble::Unreadable => Problem::Unreadable,
        Trouble::Changed => Problem::Changed,
        Trouble::AlreadyThere => Problem::AlreadyThere,
        Trouble::SameGame => Problem::SameGame,
        Trouble::TooManyFiles => Problem::TooManyFiles,
        Trouble::NoTitle => Problem::NoTitle,
        Trouble::Picture => Problem::WrongPicture,
        Trouble::WrongPatch => Problem::WrongPatch,
        Trouble::OutputInGame => Problem::OutputInGame,
        Trouble::NoRoom => Problem::NoRoom,
        Trouble::NotWritten => Problem::NotWritten,
        Trouble::NotTogether => Problem::NotTogether,
    };
    (plain, "")
}
