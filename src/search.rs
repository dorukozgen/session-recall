//! The `search` command.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::time::Instant;

use anyhow::{Context, Result};
use jiff::Timestamp;

use crate::cli::{SearchArgs, Side};
use crate::index::{Index, Kinds};
use crate::query::{Closeness, Query};
use crate::redact::clean;
use crate::store::{Session, warn_unreadable};
use crate::text::{count, excerpt, local_time, short, size};
use crate::transcript::{Entry, Include, Message, Speaker, Title, may_hold_title, parse_line};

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
    title: Title,
    hits: Vec<Hit>,
}

enum Found {
    Title { text: String, is_custom: bool },
    Hit(Hit),
}

pub(crate) fn run(index: &mut Index<'_>, args: &SearchArgs) -> Result<String> {
    let started = Instant::now();
    let query = Query::parse(&args.query.join(" ")).context("the query has no words in it")?;
    let include = Include {
        tools: args.tools,
        summaries: args.summaries,
    };
    let sessions = index.store.select(&args.scope)?;

    let wanted = Kinds::TITLE.and(wanted_messages(args));
    let (found, unreadable) = index.visit(&sessions, wanted, |_, line| {
        let line = line.text;
        if !may_hold_title(line) && !query.may_match(line) {
            return None;
        }
        match parse_line(line, include)? {
            Entry::Title { text, is_custom } => Some(Found::Title { text, is_custom }),
            Entry::Message(message) => find(&query, args, message).map(Found::Hit),
        }
    });
    warn_unreadable(&unreadable);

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

fn wanted_messages(args: &SearchArgs) -> Kinds {
    match args.from {
        Some(Side::User) => Kinds::USER,
        Some(Side::Claude) => Kinds::CLAUDE,
        None => {
            let mut wanted = Kinds::USER.and(Kinds::CLAUDE);
            if args.tools {
                wanted = wanted.and(Kinds::TOOL);
            }
            if args.summaries {
                wanted = wanted.and(Kinds::SUMMARY);
            }
            wanted
        }
    }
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
    if !args.scope.contains(time) {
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
                title: Title::default(),
                hits: Vec::new(),
            };
            for found in found {
                match found {
                    Found::Hit(hit) => group.hits.push(hit),
                    Found::Title { text, is_custom } => group.title.update(text, is_custom),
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
    let label = group.session.label(group.hits[0].message.cwd.as_deref());
    let _ = writeln!(out, "\n{label}{}", group.title.quoted());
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
