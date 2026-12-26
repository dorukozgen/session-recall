//! The `list` command.

use std::cmp::Reverse;
use std::fmt::Write as _;
use std::time::Instant;

use anyhow::Result;
use jiff::Timestamp;

use crate::cli::ListArgs;
use crate::query::Query;
use crate::redact::clean;
use crate::scan::{Session, Store, scan, warn_unreadable};
use crate::text::{count, excerpt, local_time, size};
use crate::transcript::{Entry, Include, Speaker, Title, parse_line};

/// Characters of the first message that stand in for a missing title.
const TITLE_LENGTH: usize = 80;

enum Found {
    Title {
        text: String,
        is_custom: bool,
    },
    Message {
        time: String,
        cwd: Option<String>,
        asked: Option<String>,
    },
}

struct Summary<'a> {
    session: &'a Session,
    label: String,
    title: String,
    last: Option<Timestamp>,
    asked: usize,
}

pub(crate) fn run(store: &Store, args: &ListArgs) -> Result<String> {
    let started = Instant::now();
    let sessions = store.select(&args.scope)?;
    let (found, unreadable) = scan(&sessions, |_, line| {
        match parse_line(line, Include::default())? {
            Entry::Title { text, is_custom } => Some(Found::Title { text, is_custom }),
            Entry::Message(message) => Some(Found::Message {
                time: message.time,
                cwd: message.cwd,
                asked: (message.speaker == Speaker::User).then_some(message.text),
            }),
        }
    });
    warn_unreadable(&unreadable);

    let query = Query::parse(&args.words.join(" "));
    let mut summaries: Vec<Summary<'_>> = sessions
        .iter()
        .zip(found)
        .filter_map(|(session, found)| summarize(session, found, query.as_ref()))
        .filter(|summary| args.scope.contains(summary.last))
        .collect();
    summaries.sort_by_key(|summary| Reverse(summary.last));

    let bytes: u64 = sessions.iter().map(|session| session.len).sum();
    let seconds = started.elapsed().as_secs_f64();
    let mut out = format!(
        "{} ({}, {seconds:.1} s)\n\n",
        count(summaries.len(), "session", "sessions"),
        size(bytes)
    );
    for summary in summaries.iter().take(args.limit) {
        let _ = writeln!(
            out,
            "{}  {}  {:>12}  {:>7}  {}{}",
            local_time(summary.last),
            summary.session.short_id(),
            count(summary.asked, "request", "requests"),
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
fn summarize<'a>(
    session: &'a Session,
    found: Vec<Found>,
    query: Option<&Query>,
) -> Option<Summary<'a>> {
    let mut title = Title::default();
    let mut first_asked = None;
    let mut last_cwd = None;
    let mut last = None;
    let mut count = 0;
    for found in found {
        match found {
            Found::Title { text, is_custom } => title.update(text, is_custom),
            Found::Message { time, cwd, asked } => {
                last = last.max(time.parse().ok());
                last_cwd = cwd.or(last_cwd);
                if let Some(asked) = asked {
                    count += 1;
                    first_asked.get_or_insert(asked);
                }
            }
        }
    }
    last?;
    let label = session.label(last_cwd.as_deref());
    let first_asked = first_asked.unwrap_or_default();
    if let Some(query) = query {
        query.find(&format!("{} {label} {first_asked}", title.quoted()))?;
    }
    let title = if title.is_empty() && !first_asked.is_empty() {
        format!("  {}", excerpt(&clean(&first_asked), 0, TITLE_LENGTH))
    } else {
        title.quoted()
    };
    Some(Summary {
        session,
        label,
        title,
        last,
        asked: count,
    })
}
