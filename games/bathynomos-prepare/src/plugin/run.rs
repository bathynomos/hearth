//! Running a plugin on the files of the player, or on what the plugin before gave.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead as _, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_game_files::title;
use bathynomos_id::TITLE_LIMIT;
#[cfg(unix)]
use process_wrap::std::ProcessGroup;
use process_wrap::std::{ChildWrapper, CommandWrap, KillOnDrop};
#[cfg(windows)]
use process_wrap::std::{CreationFlags, JobObject};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use super::manifest::Value;
use super::store::Plugin;

/// How often the end of the plugin and a stop are looked for.
const POLL: Duration = Duration::from_millis(50);

/// How long a plugin that has ended may still be heard, since what it wrote is on its way,
/// and how long the end of the programs that it started is waited for.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// How long a program that was just written may be busy: until it runs, each program that
/// this one starts holds all the files that it had open.
#[cfg(unix)]
const BUSY: Duration = Duration::from_secs(1);

/// What stands for the folder of the plugin in the arguments of its program.
const PLUGIN_DIR: &str = "{plugin_dir}";

/// Longest line of a plugin that is read, in bytes.
const LINE_LIMIT: u64 = 64 * 1024;

/// Most lines that wait to be read.
const WAITING_LINES: usize = 64;

/// Longest error of a plugin that is shown, in characters.
const ERROR_LIMIT: usize = 300;

const SETTINGS: &str = "settings.json";

/// Why a plugin did not do its part.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("stopped")]
    Stopped,
    #[error("the plugin is not made for this computer")]
    NotForThisComputer,
    #[error("the plugin cannot be started")]
    Start(#[source] io::Error),
    /// The sentence of the plugin, in the language of the player.
    #[error("{0}")]
    Said(String),
    #[error("the plugin stopped without saying why")]
    Silent,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// What a plugin says of the game that it made.
#[derive(Default)]
pub(super) struct Said {
    pub title: Option<String>,
    /// The path that it gives to an image, below its output folder.
    pub cover: Option<String>,
}

/// One call of a plugin.
#[derive(Clone, Copy, Debug)]
pub(super) struct Call<'a> {
    pub plugin: &'a Plugin,
    /// Files of the player, or the folders that the plugin before gave.
    pub inputs: &'a [PathBuf],
    /// Exists and is empty.
    pub output: &'a Path,
    /// For its temporary files: exists and is empty too.
    pub work: &'a Path,
    /// That of the player, such as `fr`.
    pub language: &'a str,
}

/// What a plugin is told, beside the paths.
#[derive(Serialize)]
struct Settings<'a> {
    options: BTreeMap<&'a str, &'a Value>,
    files: BTreeMap<&'a str, &'a Path>,
}

/// A line of a plugin.
#[derive(Deserialize, PartialEq, Default)]
struct Message {
    progress: Option<f64>,
    title: Option<String>,
    cover: Option<String>,
    error: Option<String>,
}

impl Call<'_> {
    /// Runs the plugin to its end. `progress` gets how much is done, from 0 to 1. When
    /// `interrupt` is set, the plugin and the programs that it started are ended at once.
    pub(super) fn run(
        self,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(f64),
    ) -> Result<Said, RunError> {
        let settings = self.work.join(SETTINGS);
        fs::write(
            &settings,
            serde_json::to_vec(&self.settings()).map_err(io::Error::from)?,
        )?;
        let mut child = self.start(&settings)?;
        let (sender, lines) = mpsc::sync_channel(WAITING_LINES);
        if let Some(output) = child.stdout().take() {
            hear(output, move |line| sender.send(line).is_ok())?;
        }
        if let Some(errors) = child.stderr().take() {
            let id = self.plugin.manifest.id.clone();
            hear(errors, move |line| {
                info!(plugin = id, "{}", String::from_utf8_lossy(&line));
                true
            })?;
        }
        let mut listener = Listener {
            plugin: &self.plugin.manifest.id,
            said: Said::default(),
            error: None,
            progress,
        };
        let status = listener.follow(child.as_mut(), &lines, interrupt);
        end(child)?;
        let status = status?.ok_or(RunError::Stopped)?;
        listener.hear_last(&lines, interrupt);
        if interrupt.get().is_some() {
            return Err(RunError::Stopped);
        }
        if status.success() {
            return Ok(listener.said);
        }
        warn!(plugin = self.plugin.manifest.id, %status, "a plugin failed");
        Err(listener.error.map_or(RunError::Silent, RunError::Said))
    }

    fn settings(&self) -> Settings<'_> {
        let Plugin { manifest, .. } = self.plugin;
        let options = manifest.options.iter();
        let files = manifest.files.iter();
        Settings {
            options: options
                .map(|option| (option.id.as_str(), self.plugin.value(option)))
                .collect(),
            files: files
                .filter_map(|asked| Some((asked.id.as_str(), self.plugin.file(asked)?)))
                .collect(),
        }
    }

    fn start(&self, settings: &Path) -> Result<Box<dyn ChildWrapper>, RunError> {
        let exec = self.plugin.manifest.exec.as_ref();
        let mut exec = exec
            .ok_or(RunError::NotForThisComputer)?
            .iter()
            .map(|argument| in_folder(argument, &self.plugin.folder));
        let program = exec.next().ok_or(RunError::NotForThisComputer)?;
        let mut command = CommandWrap::with_new(program, |command| {
            command
                .args(exec)
                .arg(self.output)
                .args(self.inputs)
                .current_dir(self.work)
                .env("BATHYNOMOS_SETTINGS", settings)
                .env("BATHYNOMOS_LANGUAGE", self.language)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        });
        #[cfg(unix)]
        command.wrap(ProcessGroup::leader());
        #[cfg(windows)]
        command
            .wrap(CreationFlags(
                windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
            ))
            .wrap(JobObject);
        // The last one, so that it ends all of them.
        command.wrap(KillOnDrop);
        spawn(&mut command).map_err(RunError::Start)
    }
}

/// An argument of a manifest, with the folder of the plugin in its place.
fn in_folder(argument: &str, folder: &Path) -> OsString {
    let mut parts = argument.split(PLUGIN_DIR);
    let mut whole = OsString::from(parts.next().unwrap_or_default());
    for part in parts {
        whole.push(folder);
        whole.push(part);
    }
    whole
}

#[cfg(windows)]
fn spawn(command: &mut CommandWrap) -> io::Result<Box<dyn ChildWrapper>> {
    command.spawn()
}

#[cfg(unix)]
fn spawn(command: &mut CommandWrap) -> io::Result<Box<dyn ChildWrapper>> {
    let started = Instant::now();
    loop {
        match command.spawn() {
            Err(error)
                if error.kind() == io::ErrorKind::ExecutableFileBusy
                    && started.elapsed() < BUSY =>
            {
                thread::sleep(POLL);
            }
            child => return child,
        }
    }
}

/// Ends a plugin and the programs that it started, those that it left behind too, and waits
/// until none of them can write any more.
#[cfg(windows)]
fn end(mut child: Box<dyn ChildWrapper>) -> io::Result<()> {
    child.kill()
}

/// Ends a plugin and the programs that it started, those that it left behind too, and waits
/// until none of them can write any more.
#[cfg(unix)]
fn end(mut child: Box<dyn ChildWrapper>) -> io::Result<()> {
    use rustix::process::{Pid, test_kill_process_group};

    let group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
    // There may be none left.
    let _ = child.start_kill();
    child.wait()?;
    // Those left behind are the children of another process.
    let asked = Instant::now();
    while group.is_some_and(|group| test_kill_process_group(group).is_ok())
        && asked.elapsed() < LAST_WORDS
    {
        thread::sleep(POLL);
    }
    Ok(())
}

/// Makes sense of what a plugin writes.
struct Listener<'a> {
    /// The id of the plugin.
    plugin: &'a str,
    said: Said,
    error: Option<String>,
    progress: &'a mut dyn FnMut(f64),
}

impl Listener<'_> {
    /// Listens until the plugin ends, which gives its status, or until it is to be ended.
    fn follow(
        &mut self,
        child: &mut dyn ChildWrapper,
        lines: &Receiver<Vec<u8>>,
        interrupt: &Interrupt,
    ) -> io::Result<Option<ExitStatus>> {
        loop {
            if interrupt.get().is_some() {
                return Ok(None);
            }
            match lines.recv_timeout(POLL) {
                Ok(line) => self.take(&line),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    interrupt.wait(POLL);
                }
            }
            // The plugin itself, below what ends it and its group: a program that it left behind
            // is not waited for.
            if let Some(status) = child.inner_mut().inner_mut().try_wait()? {
                return Ok(Some(status));
            }
        }
    }

    /// Listens to what is on its way. A program that left the group of the plugin can keep its
    /// output open.
    fn hear_last(&mut self, lines: &Receiver<Vec<u8>>, interrupt: &Interrupt) {
        let ended = Instant::now();
        while ended.elapsed() < LAST_WORDS && interrupt.get().is_none() {
            match lines.recv_timeout(POLL) {
                Ok(line) => self.take(&line),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn take(&mut self, line: &[u8]) {
        let message: Message = serde_json::from_slice(line).unwrap_or_default();
        if message == Message::default() {
            info!(plugin = self.plugin, "{}", String::from_utf8_lossy(line));
            return;
        }
        if let Some(done) = message.progress.filter(|done| done.is_finite()) {
            (self.progress)(done.clamp(0.0, 1.0));
        }
        let text = |text: Option<String>, limit| {
            let text = title::sanitize_text(&text?, limit);
            (!text.is_empty()).then_some(text)
        };
        let Message { title, error, .. } = message;
        self.said.title = text(title, TITLE_LIMIT).or(self.said.title.take());
        self.said.cover = message.cover.or(self.said.cover.take());
        self.error = text(error, ERROR_LIMIT).or(self.error.take());
    }
}

/// Gives each line of `source` to `each` until it says that nobody listens any more, in a
/// thread of its own, which a program that keeps `source` open can hold.
fn hear(
    source: impl Read + Send + 'static,
    each: impl Fn(Vec<u8>) -> bool + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name("plugin".into())
        .spawn(move || {
            let mut source = BufReader::new(source);
            loop {
                let mut line = Vec::new();
                match source
                    .by_ref()
                    .take(LINE_LIMIT)
                    .read_until(b'\n', &mut line)
                {
                    Ok(1..) => {
                        if !each(line.trim_ascii_end().to_vec()) {
                            break;
                        }
                    }
                    Ok(0) | Err(_) => break,
                }
            }
        })?;
    Ok(())
}
