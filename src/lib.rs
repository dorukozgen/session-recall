//! Search and read the transcripts that Claude Code keeps of past sessions.
//!
//! Transcripts are only ever read. See `docs/design.md` for how it works.

mod changes;
pub mod cli;
mod files;
mod list;
mod query;
mod read;
mod redact;
mod scan;
mod search;
mod text;
mod transcript;

use anyhow::Result;

/// Runs one command and returns the text to print.
pub fn run(cli: &cli::Cli) -> Result<String> {
    let store = scan::Store::open()?;
    match &cli.command {
        cli::Command::Search(args) => search::run(&store, args),
        cli::Command::Read(args) => read::run(&store, args),
        cli::Command::List(args) => list::run(&store, args),
        cli::Command::Files(args) => files::run(&store, args),
    }
}
