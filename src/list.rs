//! The `list` command.

use std::cmp::Reverse;
use std::fmt::{self, Write as _};
use std::time::Instant;

use anyhow::Result;
use jiff::Timestamp;

use crate::cli::ListArgs;
use crate::index::Index;
use crate::lines::Line;
use crate::query::Query;
use crate::redact::clean;
use crate::store::{Session, warn_unreadable};
use crate::text::{count, excerpt, local_time, size};
use crate::transcript::{Entry, Include, Speaker, Title, parse_line};

/// Characters of the first message that stand in for a missing title.
const TITLE_LENGTH: usize = 80;

pub(crate) struct Summary<'a> {
    pub session: &'a Session,
    label: String,
    title: String,
    last: Timestamp,
}

pub(crate) fn run(index: &mut Index<'_>, args: &ListArgs) -> Result<String> {
    let started = Instant::now();
    let sessions = index.store.select(&args.scope)?;
    let query = Query::parse(&args.words.join(" "));
    let mut summaries = summarize_all(index, &sessions, query.as_ref());
    summaries.retain(|summary| args.scope.contains(Some(summary.last)));

    let mut out = format!(
        "{} ({:.3} s)\n\n",
        count(summaries.len(), "session", "sessions"),
        started.elapsed().as_secs_f64()
    );
    for summary in summaries.iter().take(args.limit) {
        let _ = writeln!(out, "{summary}");
    }
    let hidden = summaries.len().saturating_sub(args.limit);
    if hidden > 0 {
        let hidden = count(hidden, "earlier session", "earlier sessions");
        let _ = writeln!(out, "\n{hidden} not shown (raise --limit)");
    }
    Ok(out)
}

/// Sums up the sessions that match, the one that was active last first.
pub(crate) fn summarize_all<'a>(
    index: &mut Index<'_>,
    sessions: &[&'a Session],
    query: Option<&Query>,
) -> Vec<Summary<'a>> {
    let read = |_: &Session, line: Line<'_>| parse_line(line.text, Include::default());
    let (outlines, unreadable) = index.visit_outlines(sessions, read);
    warn_unreadable(&unreadable);
    let sessions = sessions.iter().zip(outlines);
    let mut summaries: Vec<Summary<'_>> = sessions
        .filter_map(|(session, outline)| summarize(session, outline, query))
        .collect();
    summaries.sort_by_key(|summary| Reverse(summary.last));
    summaries
}

/// Sums up a session, or returns `None` when it is empty or does not match.
fn summarize<'a>(
    session: &'a Session,
    outline: Vec<Entry>,
    query: Option<&Query>,
) -> Option<Summary<'a>> {
    let mut title = Title::default();
    let mut first_request = None;
    let mut cwd = None;
    let mut last = None;
    for entry in outline {
        match entry {
            Entry::Title { text, is_custom } => title.update(text, is_custom),
            Entry::Message(message) => {
                last = last.max(message.time.parse::<Timestamp>().ok());
                cwd = message.cwd.or(cwd);
                if message.speaker == Speaker::User {
                    first_request.get_or_insert(message.text);
                }
            }
        }
    }
    let label = session.label(cwd.as_deref());
    // Cleaned before it is matched, so that nobody can guess at a hidden secret.
    let first_request = clean(&first_request.unwrap_or_default());
    if let Some(query) = query {
        query.find(&format!("{}  {label}  {first_request}", title.quoted()))?;
    }
    let title = if title.is_empty() && !first_request.is_empty() {
        format!("  {}", excerpt(&first_request, 0, TITLE_LENGTH))
    } else {
        title.quoted()
    };
    Some(Summary {
        session,
        label,
        title,
        last: last?,
    })
}

impl fmt::Display for Summary<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}  {}  {:>7}  {}{}",
            local_time(Some(self.last)),
            self.session.short_id(),
            size(self.session.len),
            self.label,
            self.title,
        )
    }
}
