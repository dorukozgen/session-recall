//! The `search` command.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::time::Instant;

use anyhow::{Context, Result};
use jiff::Timestamp;

use crate::cli::{SearchArgs, Side};
use crate::query::{Closeness, Query, fold};
use crate::redact::clean;
use crate::scan::{Session, Store, encode_project, scan};
use crate::text::{excerpt, home_relative, local_time};
use crate::transcript::{Entry, Include, Message, Speaker, parse_line};

/// Characters shown on each side of a match.
const EXCERPT_RADIUS: usize = 160;

struct Hit {
    message: Message,
    time: Option<Timestamp>,
    closeness: Closeness,
    excerpt: String,
}

struct Group<'a> {
    session: &'a Session,
    title: Option<String>,
    hits: Vec<Hit>,
}

enum Found {
    Title { text: String, is_custom: bool },
    Hit(Hit),
}

pub(crate) fn run(store: &Store, args: &SearchArgs) -> Result<String> {
    let started = Instant::now();
    let query = Query::parse(&args.query.join(" ")).context("the query has no words in it")?;
    let include = Include {
        tools: args.tools,
        summaries: args.summaries,
    };
    let sessions = select(store, args)?;

    let (found, unreadable) = scan(&sessions, |_, line| match parse_line(line, include)? {
        Entry::Title { text, is_custom } => Some(Found::Title { text, is_custom }),
        Entry::Message(message) => find(&query, args, message).map(Found::Hit),
    });
    for session in unreadable {
        eprintln!(
            "session-recall: skipped {}, it cannot be read",
            session.path.display()
        );
    }

    let groups = group(&sessions, found);
    let bytes: u64 = sessions.iter().map(|session| session.len).sum();
    let seconds = started.elapsed().as_secs_f64();
    let scope = format!(
        "{} sessions, {}, {seconds:.1} s",
        sessions.len(),
        size(bytes)
    );
    Ok(render(&groups, args, &scope))
}

/// Picks the sessions worth opening.
fn select<'a>(store: &'a Store, args: &SearchArgs) -> Result<Vec<&'a Session>> {
    let current = std::env::var("CLAUDE_CODE_SESSION_ID").ok();
    let here = match args.project.as_deref() {
        Some(".") => Some(encode_project(&std::env::current_dir()?.to_string_lossy())),
        _ => None,
    };
    // A folder may be spelled with or without the accents the user types.
    let project = args.project.as_deref().map(|project| {
        [project.to_lowercase(), fold(project)].map(|project| encode_project(&project))
    });
    Ok(store
        .sessions
        .iter()
        .filter(|session| args.include_current || current.as_deref() != Some(&session.id))
        .filter(|session| match (&here, &project) {
            (Some(here), _) => session.project == *here,
            (None, Some(project)) => {
                let folder = session.project.to_lowercase();
                project.iter().any(|project| folder.contains(project))
            }
            (None, None) => true,
        })
        // A file last written before the period cannot hold a message from it.
        .filter(|session| {
            args.since.is_none_or(|since| {
                Timestamp::try_from(session.modified).is_ok_and(|modified| modified >= since)
            })
        })
        .collect())
}

fn find(query: &Query, args: &SearchArgs, message: Message) -> Option<Hit> {
    let is_wanted = match args.from {
        Some(Side::User) => message.speaker == Speaker::User,
        Some(Side::Claude) => message.speaker == Speaker::Claude,
        None => true,
    };
    if !is_wanted {
        return None;
    }
    query.find(&message.text)?;
    let time: Option<Timestamp> = message.time.parse().ok();
    let is_in_period = args
        .since
        .is_none_or(|since| time.is_some_and(|time| time >= since))
        && args
            .until
            .is_none_or(|until| time.is_some_and(|time| time < until));
    if !is_in_period {
        return None;
    }
    // Matching the cleaned text again keeps a query from confirming a hidden secret.
    let text = clean(&message.text);
    let found = query.find(&text)?;
    Some(Hit {
        excerpt: excerpt(&text, found.at, EXCERPT_RADIUS),
        closeness: found.closeness,
        message,
        time,
    })
}

/// Groups hits by session, best first: the closest words, then the newest.
fn group<'a>(sessions: &[&'a Session], found: Vec<Vec<Found>>) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = sessions
        .iter()
        .zip(found)
        .map(|(session, found)| {
            let mut group = Group {
                session,
                title: None,
                hits: Vec::new(),
            };
            let mut has_custom_title = false;
            for found in found {
                match found {
                    Found::Hit(hit) => group.hits.push(hit),
                    Found::Title { text, is_custom } => {
                        if is_custom || !has_custom_title {
                            group.title = Some(text);
                            has_custom_title = is_custom;
                        }
                    }
                }
            }
            group
                .hits
                .sort_by_key(|hit| Reverse((hit.closeness, hit.time)));
            group
        })
        .collect();
    groups.sort_by_key(|group| Reverse(group.hits.first().map(|hit| (hit.closeness, hit.time))));

    // Resumed and forked sessions repeat messages; one copy of each is enough.
    let mut seen = HashSet::new();
    for group in &mut groups {
        group.hits.retain(|hit| {
            let is_new_id = seen.insert(hit.message.id.clone());
            let is_new_text = seen.insert(format!("{}\n{}", group.session.id, hit.message.text));
            is_new_id && is_new_text
        });
    }
    groups.retain(|group| !group.hits.is_empty());
    groups
}

fn render(groups: &[Group<'_>], args: &SearchArgs, scope: &str) -> String {
    let total: usize = groups.iter().map(|group| group.hits.len()).sum();
    if total == 0 {
        let hint = if args.tools {
            "Try fewer or different words."
        } else {
            "Try fewer or different words, or --tools to search tool output as well."
        };
        return format!("No matches ({scope}).\n{hint}\n");
    }

    let mut out = format!(
        "{} in {} ({scope})\n",
        count(total, "match", "matches"),
        count(groups.len(), "session", "sessions")
    );
    let per_session = if args.per_session == 0 {
        usize::MAX
    } else {
        args.per_session
    };
    let mut left = args.limit;
    let mut shown_groups = 0;
    for group in groups {
        if left == 0 {
            break;
        }
        let shown = group.hits.len().min(per_session).min(left);
        left -= shown;
        shown_groups += 1;
        render_group(&mut out, group, shown);
    }
    let hidden = groups.len() - shown_groups;
    if hidden > 0 {
        let _ = writeln!(
            out,
            "\n{} not shown (raise --limit)",
            count(hidden, "more session", "more sessions")
        );
    }
    out
}

fn render_group(out: &mut String, group: &Group<'_>, shown: usize) {
    let id = group.session.short_id();
    let project = group.hits[0]
        .message
        .cwd
        .as_deref()
        .map_or_else(|| group.session.project.clone(), home_relative);
    let title = group
        .title
        .as_deref()
        .map(|title| format!("  \"{}\"", excerpt(&clean(title), 0, 80)));
    let _ = writeln!(out, "\n{}{}", clean(&project), title.unwrap_or_default());
    for hit in &group.hits[..shown] {
        let _ = writeln!(
            out,
            "  {}  {:<7} {id}:{}\n    {}",
            local_time(hit.time),
            hit.message.speaker.label(),
            short(&hit.message.id),
            hit.excerpt,
        );
    }
    let hidden = group.hits.len() - shown;
    if hidden > 0 {
        let _ = writeln!(
            out,
            "  +{hidden} more in this session (--per-session 0 shows all)"
        );
    }
}

/// The part of a message id used in references.
pub(crate) fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[expect(clippy::cast_precision_loss, reason = "shown with one decimal")]
fn size(bytes: u64) -> String {
    match bytes {
        1_000_000_000.. => format!("{:.1} GB", bytes as f64 / 1e9),
        1_000_000.. => format!("{:.0} MB", bytes as f64 / 1e6),
        _ => format!("{:.0} KB", bytes as f64 / 1e3),
    }
}
