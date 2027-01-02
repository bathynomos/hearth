//! A plugin of the preparation tool: it takes the text files that hold the name of a game and
//! its content, `name=content`, and gives the game. The tests run it, and have it do wrong what
//! their option `fault` names.

use std::error::Error;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;
use std::{env, fs, io, thread};

use serde_json::{Value, json};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut paths = env::args_os().skip(1).map(PathBuf::from);
    let output = paths.next().ok_or("no output folder")?;
    let settings = fs::read(env::var_os("BATHYNOMOS_SETTINGS").ok_or("no settings")?)?;
    let settings: Value = serde_json::from_slice(&settings)?;
    let language = env::var("BATHYNOMOS_LANGUAGE")?;
    let inputs: Vec<_> = paths.collect();
    for (index, input) in inputs.iter().enumerate() {
        tell(&json!({ "progress": index as f64 / inputs.len() as f64 }))?;
        convert(input, &output)?;
    }
    if let Some(list) = settings["files"]["extra"].as_str() {
        fs::copy(list, output.join("extra.txt"))?;
    }
    misbehave(
        settings["options"]["fault"].as_str(),
        &inputs,
        &output,
        &language,
    )
}

/// Turns one file, or all those of a folder that another plugin gave, into files of a game.
fn convert(input: &Path, output: &Path) -> Result<(), Box<dyn Error>> {
    if input.is_dir() {
        for entry in fs::read_dir(input)? {
            convert(&entry?.path(), output)?;
        }
        return Ok(());
    }
    let text = fs::read_to_string(input)?;
    let (name, content) = text.split_once('=').ok_or("no name in the file")?;
    fs::write(output.join(name), content)?;
    Ok(())
}

fn tell(message: &Value) -> io::Result<()> {
    writeln!(io::stdout(), "{message}")
}

fn misbehave(
    fault: Option<&str>,
    inputs: &[PathBuf],
    output: &Path,
    language: &str,
) -> Result<(), Box<dyn Error>> {
    match fault {
        Some("says why") => {
            tell(&json!({ "error": format!("Damaged, in {language}.") }))?;
            Err("the file is damaged".into())
        }
        Some("says nothing") => Err("a reason for the log".into()),
        Some("changes a file") => Ok(fs::write(&inputs[0], "changed by the plugin")?),
        Some("gives too much") => Ok(fs::write(output.join("more.txt"), "")?),
        Some("proposes nothing") => Ok(tell(&json!({ "title": " ", "cover": "../a.quest" }))?),
        Some("never ends") => {
            // So does a program that it starts, which holds its output.
            if env::var_os("STARTED_BY_A_PLUGIN").is_none() {
                Command::new(env::current_exe()?)
                    .args(env::args_os().skip(1))
                    .env("STARTED_BY_A_PLUGIN", "")
                    .spawn()?;
            }
            loop {
                fs::write(
                    inputs[0].with_extension(format!("{}-alive", std::process::id())),
                    "",
                )?;
                tell(&json!({ "progress": 0.5 }))?;
                thread::sleep(Duration::from_millis(10));
            }
        }
        _ => Ok(tell(&json!({
            "title": format!("Made in {language}"),
            "cover": "cover.png",
        }))?),
    }
}
