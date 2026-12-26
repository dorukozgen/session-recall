//! Command-line arguments.

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use jiff::civil::Date;
use jiff::{Span, Timestamp, ToSpan, ZonedDateTime};

use crate::text::time_zone;

/// Recall what was said and done in your past Claude Code sessions.
#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    /// What to do.
    #[command(subcommand)]
    pub command: Command,
}

/// The available commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Find messages that contain every word of a query
    Search(SearchArgs),
    /// Show the conversation around a message, or the end of a session
    Read(ReadArgs),
    /// List sessions, the most recent first
    List(ListArgs),
    /// Show which files were changed, and what the user had asked for
    Files(FilesArgs),
    /// Find what fits a question best, in whatever words it is asked
    Recall(RecallArgs),
    /// Answer an event of Claude Code. The plugin runs this
    #[command(hide = true)]
    Hook,
    /// Look at everything once, so that the next command is fast. The plugin runs this
    #[command(hide = true)]
    Warm,
}

/// Which sessions and which period to look at.
#[derive(Debug, Default, Clone, Args)]
pub struct Scope {
    /// Only projects whose path contains this text ("." is the current folder)
    #[arg(short, long)]
    pub project: Option<String>,
    /// Only since a date (2026-12-01) or an age (12h, 30d, 2w)
    #[arg(long, value_parser = parse_since)]
    pub since: Option<Timestamp>,
    /// Only up to and including a date (2026-12-31)
    #[arg(long, value_parser = parse_until)]
    pub until: Option<Timestamp>,
    /// Also look at the session this command runs in
    #[arg(long)]
    pub include_current: bool,
}

impl Scope {
    /// Whether a time falls in the period. An unknown time only fits when there is no period.
    pub(crate) fn contains(&self, time: Option<Timestamp>) -> bool {
        self.since
            .is_none_or(|since| time.is_some_and(|time| time >= since))
            && self
                .until
                .is_none_or(|until| time.is_some_and(|time| time < until))
    }
}

/// Arguments of `search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
    /// Words to find. Case and accents are ignored, and a word also matches longer words it begins
    #[arg(required = true)]
    pub query: Vec<String>,
    /// Which sessions to search.
    #[command(flatten)]
    pub scope: Scope,
    /// Only messages written by one side
    #[arg(long, value_enum)]
    pub from: Option<Side>,
    /// Also search tool calls and their output
    #[arg(long)]
    pub tools: bool,
    /// Also search the summaries written when a session was compacted
    #[arg(long)]
    pub summaries: bool,
    /// Most messages to show in total
    #[arg(short, long, default_value_t = 20)]
    pub limit: usize,
    /// Most messages to show from one session (0 for no limit)
    #[arg(long, default_value_t = 3)]
    pub per_session: usize,
}

/// Arguments of `read`.
#[derive(Debug, Args)]
pub struct ReadArgs {
    /// A reference from `search` (session:message), or a session id for its last messages
    pub reference: String,
    /// Messages to show before it
    #[arg(short, long, default_value_t = 6)]
    pub before: usize,
    /// Messages to show after it
    #[arg(short, long, default_value_t = 10)]
    pub after: usize,
    /// Also show tool calls and their output
    #[arg(long)]
    pub tools: bool,
    /// Show long messages in full
    #[arg(long)]
    pub full: bool,
}

/// Arguments of `recall`.
#[derive(Debug, Args)]
pub struct RecallArgs {
    /// The question, or just what it is about. Not every word has to be found
    #[arg(required = true)]
    pub question: Vec<String>,
    /// Which sessions to look at.
    #[command(flatten)]
    pub scope: Scope,
}

/// Arguments of `list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// Only sessions whose title, project or first message contains these words
    pub words: Vec<String>,
    /// Which sessions to list.
    #[command(flatten)]
    pub scope: Scope,
    /// Most sessions to show
    #[arg(short, long, default_value_t = 20)]
    pub limit: usize,
}

/// Arguments of `files`.
#[derive(Debug, Args)]
pub struct FilesArgs {
    /// A session id, to look at that session alone
    pub session: Option<String>,
    /// Which sessions to look at.
    #[command(flatten)]
    pub scope: Scope,
    /// Only files whose path contains this text
    #[arg(long)]
    pub path: Option<String>,
    /// Most requests to show, the most recent first
    #[arg(short, long, default_value_t = 5)]
    pub limit: usize,
    /// Show every file of a request that changed many
    #[arg(long)]
    pub full: bool,
}

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Side {
    /// The person using Claude Code
    User,
    /// Claude
    Claude,
}

fn parse_since(value: &str) -> Result<Timestamp> {
    since(value, &Timestamp::now().to_zoned_datetime(time_zone()))
}

fn parse_until(value: &str) -> Result<Timestamp> {
    let next_day = parse_date(value)?.checked_add(1.day())?;
    Ok(next_day.to_zoned_datetime(time_zone())?.timestamp())
}

fn since(value: &str, now: &ZonedDateTime) -> Result<Timestamp> {
    let unit = value.chars().last().unwrap_or_default();
    if let Some(count) = value.strip_suffix(['h', 'd', 'w']) {
        let count: i64 = count
            .parse()
            .with_context(|| format!("{value:?} is not an age such as 12h, 30d or 2w"))?;
        let age = match unit {
            'h' => Span::new().try_hours(count),
            'd' => Span::new().try_days(count),
            _ => Span::new().try_weeks(count),
        }?;
        return Ok(now.checked_sub(age)?.timestamp());
    }
    Ok(parse_date(value)?
        .to_zoned_datetime(now.time_zone().clone())?
        .timestamp())
}

fn parse_date(value: &str) -> Result<Date> {
    match value.parse() {
        Ok(date) => Ok(date),
        Err(_) => bail!("{value:?} is not a date such as 2026-12-01"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use super::*;

    fn now() -> ZonedDateTime {
        "2026-12-26T12:00:00+03:00[Europe/Istanbul]"
            .parse()
            .unwrap()
    }

    #[test]
    fn since_accepts_ages_and_dates() {
        let at = |value| since(value, &now()).unwrap().to_string();
        assert_eq!(at("12h"), "2026-12-25T21:00:00Z");
        assert_eq!(at("30d"), "2026-11-26T09:00:00Z");
        assert_eq!(at("2w"), "2026-12-12T09:00:00Z");
        assert_eq!(at("2026-12-01"), "2026-11-30T21:00:00Z");
    }

    #[test]
    fn since_rejects_anything_else() {
        for value in ["", "d", "yesterday", "ş", "30", "99999999999999d"] {
            assert!(since(value, &now()).is_err(), "{value:?} was accepted");
        }
    }
}
