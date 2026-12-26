//! Recalls what was said and done in past sessions, from the transcripts that
//! Claude Code keeps.
//!
//! Transcripts are only ever read. See `docs/design.md` for how it works.

mod changes;
pub mod cli;
mod files;
mod hook;
mod index;
mod lines;
mod list;
mod query;
mod question;
mod read;
mod recall;
mod redact;
mod search;
mod store;
mod text;
mod transcript;

use anyhow::Result;

/// Runs one command and returns the text to print.
pub fn run(cli: &cli::Cli) -> Result<String> {
    if matches!(cli.command, cli::Command::Hook) {
        return Ok(hook::run(
            &std::io::read_to_string(std::io::stdin()).unwrap_or_default(),
        ));
    }
    let store = store::Store::open()?;
    match &cli.command {
        cli::Command::Search(args) => search::run(&store, args),
        cli::Command::Read(args) => read::run(&store, args),
        cli::Command::List(args) => list::run(&store, args),
        cli::Command::Files(args) => files::run(&store, args),
        cli::Command::Recall(args) => recall::run(&store, args),
        cli::Command::Hook => Ok(String::new()),
        cli::Command::Warm => Ok(index::warm(&store)),
    }
}
