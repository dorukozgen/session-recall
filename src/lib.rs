//! Recalls what was said and done in past sessions, from the transcripts that
//! Claude Code keeps.
//!
//! Transcripts are only ever read. See `docs/design.md` for how it works.

mod changes;
pub mod cli;
mod files;
mod hook;
mod index;
mod language;
mod lines;
mod list;
mod past;
mod pointer;
mod query;
mod question;
mod read;
mod recall;
mod redact;
mod search;
mod store;
mod text;
mod transcript;

use std::thread;

use anyhow::Result;

use index::{Index, Saved};
use store::Store;

/// Runs one command and returns the text to print.
pub fn run(cli: &cli::Cli) -> Result<String> {
    if matches!(cli.command, cli::Command::Hook) {
        let event = std::io::read_to_string(std::io::stdin()).unwrap_or_default();
        return Ok(hook::run(&event));
    }
    if let cli::Command::List(args) = &cli.command
        && args.words.is_empty()
    {
        thread::spawn(text::prepare);
        return list::run(&Store::open(&store::projects()?)?, args);
    }
    let (store, saved) = open()?;
    let index = &mut Index::new(&store, saved);
    match &cli.command {
        cli::Command::Search(args) => search::run(index, args),
        cli::Command::Read(args) => read::run(index, args),
        cli::Command::Files(args) => files::run(index, args),
        cli::Command::Recall(args) => recall::run(index, args),
        cli::Command::List(args) => list::find(index, args),
        cli::Command::Hook => Ok(String::new()),
        cli::Command::Warm => Ok(index::warm(index)),
    }
}

/// Lists the sessions and loads the index.
///
/// Claude waits for every command, and what each of them needs first takes
/// longer than most of them do. So all of it happens at the same time.
fn open() -> Result<(Store, Saved)> {
    let projects = store::projects()?;
    redact::prepare();
    thread::spawn(text::prepare);
    thread::scope(|scope| {
        let saved = scope.spawn(|| Saved::load(&projects));
        let store = Store::open(&projects);
        Ok((
            store?,
            saved.join().expect("reading the index does not panic"),
        ))
    })
}
