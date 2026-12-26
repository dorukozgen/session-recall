//! The `list` command.

use std::cmp::Reverse;
use std::fmt::Write as _;
use std::io;
use std::time::Instant;

use anyhow::Result;
use jiff::Timestamp;
use rayon::prelude::*;

use crate::cli::ListArgs;
use crate::lines::{read_end, read_start};
use crate::query::Query;
use crate::redact::clean;
use crate::store::{Session, Store, warn_unreadable};
use crate::text::{count, excerpt, local_time, size};
use crate::transcript::{Entry, Include, Speaker, Title, parse_line};

/// Characters of the first message that stand in for a missing title.
const TITLE_LENGTH: usize = 80;

struct Summary<'a> {
    session: &'a Session,
    label: String,
    title: String,
    last: Timestamp,
}

pub(crate) fn run(store: &Store, args: &ListArgs) -> Result<String> {
    let started = Instant::now();
    let query = Query::parse(&args.words.join(" "));
    let results: Vec<(&Session, io::Result<Option<Summary<'_>>>)> = store
        .select(&args.scope)?
        .into_par_iter()
        .map(|session| (session, summarize(session, query.as_ref())))
        .collect();

    let mut summaries = Vec::new();
    let mut unreadable = Vec::new();
    for (session, result) in results {
        match result {
            Ok(summary) => summaries.extend(summary),
            Err(_) => unreadable.push(session),
        }
    }
    warn_unreadable(&unreadable);
    summaries.retain(|summary| args.scope.contains(Some(summary.last)));
    summaries.sort_by_key(|summary| Reverse(summary.last));

    let mut out = format!(
        "{} ({:.2} s)\n\n",
        count(summaries.len(), "session", "sessions"),
        started.elapsed().as_secs_f64()
    );
    for summary in summaries.iter().take(args.limit) {
        let _ = writeln!(
            out,
            "{}  {}  {:>7}  {}{}",
            local_time(Some(summary.last)),
            summary.session.short_id(),
            size(summary.session.len),
            summary.label,
            summary.title,
        );
    }
    let hidden = summaries.len().saturating_sub(args.limit);
    if hidden > 0 {
        let hidden = count(hidden, "earlier session", "earlier sessions");
        let _ = writeln!(out, "\n{hidden} not shown (raise --limit)");
    }
    Ok(out)
}

/// Sums up a session, or returns `None` when it is empty or does not match.
///
/// Only the ends of the file are read. Claude Code keeps repeating the title as
/// a session goes on, so the latest one is near the end, as is the last message.
fn summarize<'a>(session: &'a Session, query: Option<&Query>) -> io::Result<Option<Summary<'a>>> {
    let (entries, _) = read_end(
        session,
        |line| parse_line(line, Include::default()),
        |entries| {
            let has = |test: fn(&Entry) -> bool| entries.iter().any(test);
            has(|entry| matches!(entry, Entry::Title { .. })) && has(|entry| time(entry).is_some())
        },
    )?;
    let Some(last) = entries.iter().filter_map(time).max() else {
        return Ok(None);
    };
    let mut title = Title::default();
    let mut cwd = None;
    for entry in entries {
        match entry {
            Entry::Title { text, is_custom } => title.update(text, is_custom),
            Entry::Message(message) => cwd = message.cwd.or(cwd),
        }
    }
    let label = session.label(cwd.as_deref());

    let is_match = |text: &str| query.is_none_or(|query| query.find(text).is_some());
    let named = format!("{}  {label}", title.quoted());
    let title = if !title.is_empty() && is_match(&named) {
        title.quoted()
    } else {
        // Cleaned before it is matched, so that nobody can guess at a hidden secret.
        let first = clean(&read_start(session, first_request)?.unwrap_or_default());
        if !is_match(&format!("{named}  {first}")) {
            return Ok(None);
        }
        if title.is_empty() && !first.is_empty() {
            format!("  {}", excerpt(&first, 0, TITLE_LENGTH))
        } else {
            title.quoted()
        }
    };
    Ok(Some(Summary {
        session,
        label,
        title,
        last,
    }))
}

fn time(entry: &Entry) -> Option<Timestamp> {
    match entry {
        Entry::Message(message) => message.time.parse().ok(),
        Entry::Title { .. } => None,
    }
}

fn first_request(line: &[u8]) -> Option<String> {
    match parse_line(line, Include::default())? {
        Entry::Message(message) if message.speaker == Speaker::User => Some(message.text),
        _ => None,
    }
}
