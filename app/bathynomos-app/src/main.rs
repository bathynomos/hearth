//! bathynomos-app: the multimedia of BathynomOS in a window of its own, for a computer or a
//! phone, driven with a controller, a finger or a keyboard.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::Context;
use bathynomos_audio_core::server::feeds::{self, Feeds};
use bathynomos_controller::buttons::Button;
use bathynomos_controller::{Change, Heard};
use bathynomos_film_reader::PROGRAM;
use bathynomos_media::source::Together;
use bathynomos_media::{Bookmarks, Books, FilmReader, Films, Podcasts, Servers, Songs};
use bathynomos_media_pages::{Equipment, MediaSpace, Sounds};
use bathynomos_player::process;
use bathynomos_reader_core::copies::Store;
use bathynomos_reader_core::drive::Drives;
use bathynomos_reader_core::files;
use bathynomos_reader_core::library::Library;
use bathynomos_reader_core::state::DRIVES;
use bathynomos_reader_core::worker::Kept;
use clap::Parser;
use cxx_qt::Threading;
use tracing::error;
use tracing_subscriber::EnvFilter;

mod window;

const BUTTONS: &[Button] = &[
    Button::Up,
    Button::Down,
    Button::Left,
    Button::Right,
    Button::Confirm,
    Button::Back,
    Button::Menu,
    Button::Previous,
    Button::Next,
    Button::Action,
    Button::Context,
    Button::LeftTrigger,
    Button::RightTrigger,
];

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// What holds the films, the series, the music, the books and the comics.
    #[arg(value_name = "DIRECTORY", required = true)]
    directories: Vec<PathBuf>,
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    match run(&Cli::parse()) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => {
            error!(code, "the event loop failed");
            ExitCode::FAILURE
        }
        Err(error) => {
            error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn kept() -> anyhow::Result<Kept> {
    let directory = files::state().context("there is no home directory")?;
    Ok(Kept::new(directory))
}

/// What is in these directories.
fn drives(directories: &[PathBuf]) -> anyhow::Result<Arc<Drives>> {
    let kept = kept()?;
    let places = kept
        .places()
        .context("cannot read where the books were left")?;
    let insides = kept.insides().context("cannot read what the books tell")?;
    let covers =
        files::cache().and_then(|cache| files::covers_of_drives(cache.join("covers-of-drives")));
    let drives = Drives::new(DRIVES, places)
        .keeping(covers)
        .reading_inside(insides);
    drives.show(directories);
    Ok(Arc::new(drives))
}

/// The books of the drives, and of the servers that are linked to it.
fn library(drives: Arc<Drives>) -> anyhow::Result<Arc<Library>> {
    let kept = kept()?;
    let data = files::data().context("there is no home directory")?;
    let covers = files::cache().and_then(|cache| files::covers(cache.join("covers")));
    let store = Store::new(data.join("books"));
    Library::new(&kept, store, covers, None, None, drives).context("cannot read what was kept")
}

fn run(cli: &Cli) -> anyhow::Result<i32> {
    let drives = drives(&cli.directories)?;
    let library = library(Arc::clone(&drives))?;
    let books = Arc::new(Books::new(Arc::clone(&library), drives));
    let places = files::state().context("there is no home directory")?;
    let bookmarks = Bookmarks::open(&places.join("heard.json"))
        .context("cannot read where the books that are heard were left")?;
    let bookmarks = Arc::new(bookmarks);
    let songs = Arc::new(Songs::new(
        cli.directories.clone(),
        Arc::clone(&bookmarks),
        places.join("keys"),
        files::cache().and_then(|cache| files::covers(cache.join("covers-of-music"))),
    ));
    let data = files::data().context("there is no home directory")?;
    let covers = files::cache().and_then(|cache| files::covers(cache.join("covers-of-podcasts")));
    let podcasts = Podcasts::new(
        Arc::new(Feeds::open(data.join("podcasts"))),
        Arc::clone(&bookmarks),
        covers.map(|covers| covers.of(feeds::OWNER)),
    );
    let podcasts = Arc::new(podcasts);
    let program = std::env::current_exe().context("the application is nowhere")?;
    let reader = Arc::new(FilmReader::new(program.with_file_name(PROGRAM)));
    let films = Films::new(
        cli.directories.clone(),
        Arc::clone(&reader) as _,
        &places,
        files::cache().map(|cache| cache.join("pictures-of-films")),
    )
    .context("cannot read where the films were left")?;
    let films = Arc::new(films);
    let source = Together(vec![
        Arc::clone(&books) as _,
        Arc::clone(&songs) as _,
        Arc::clone(&films) as _,
        Arc::clone(&podcasts) as _,
    ]);
    let servers = Servers::open(
        places.join("linked.json"),
        vec![books, Arc::clone(&songs) as _],
    );
    let sounds = Sounds { songs, podcasts };
    let equipment = Equipment {
        films,
        reader,
        program: program.with_file_name(process::PROGRAM),
    };
    window::run(
        Arc::new(source),
        Arc::new(servers),
        library,
        sounds,
        equipment,
        kept()?,
        listen,
    )
}

/// Hears the controllers for these pages.
fn listen(space: &MediaSpace) -> anyhow::Result<()> {
    let there = space.qt_thread();
    bathynomos_controller::listen(BUTTONS, true, move |heard| {
        there
            .queue(move |space| match heard {
                Heard::Button(device, Change::Pressed(button)) => space.press(device, button),
                Heard::Button(device, Change::Released(button)) => space.release(device, button),
                Heard::Hand(hand) => space.take_hand(hand.labels, hand.confirms_right),
            })
            .is_ok()
    })
    .context("cannot listen to the controllers")?;
    Ok(())
}
