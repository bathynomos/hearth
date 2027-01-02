//! `cargo xtask translations`: keeps the translation files of the programs that
//! draw the interface (ADR 0030).

use anyhow::{Result, ensure};
use clap::Subcommand;

use crate::repo_root;

const SHELL: &str = "bathynomos-shell";
/// Those that take the shell's place, the pages that it shares with the application, and the
/// app for a computer.
const OTHERS: [(&str, &str); 4] = [
    ("system", "bathynomos-recovery"),
    ("system", "bathynomos-self-test"),
    ("interface", "bathynomos-media-pages"),
    ("app", "bathynomos-companion"),
];

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Add the new strings to the translation files, to translate by hand,
    /// and drop those the interface no longer has.
    Update,
    /// Check that the files hold the strings of the interface, all translated,
    /// and that every program is in the same languages.
    Check,
}

pub fn run(args: &Args) -> Result<()> {
    let root = repo_root();
    let crates = || std::iter::once(("system", SHELL)).chain(OTHERS);
    match args.task {
        Task::Update => crates().try_for_each(|(layer, name)| {
            bathynomos_linguist::update(&root.join(layer).join(name), name)
        }),
        Task::Check => {
            for (layer, name) in crates() {
                bathynomos_linguist::check(&root.join(layer).join(name), name)?;
            }
            let shell = bathynomos_linguist::locales(&root.join("system").join(SHELL))?;
            for (layer, name) in OTHERS {
                let other = bathynomos_linguist::locales(&root.join(layer).join(name))?;
                ensure!(
                    shell == other,
                    "{SHELL} is in {shell:?}, and {name} in {other:?}"
                );
            }
            Ok(())
        }
    }
}
