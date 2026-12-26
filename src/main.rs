//! The `session-recall` command.

use std::io::{ErrorKind, Write};
use std::process::ExitCode;

use clap::Parser;
use session_recall::cli::Cli;

fn main() -> ExitCode {
    match session_recall::run(&Cli::parse()) {
        Ok(output) => match std::io::stdout().lock().write_all(output.as_bytes()) {
            Ok(()) => ExitCode::SUCCESS,
            // The reader (`head`, a pager) closed early: that is not a failure.
            Err(error) if error.kind() == ErrorKind::BrokenPipe => ExitCode::SUCCESS,
            Err(error) => fail(&error.into()),
        },
        Err(error) => fail(&error),
    }
}

fn fail(error: &anyhow::Error) -> ExitCode {
    eprintln!("session-recall: {error:#}");
    ExitCode::FAILURE
}
