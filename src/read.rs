//! The `read` command.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::ops::Range;

use anyhow::{Context, Result, bail};

use crate::cli::ReadArgs;
use crate::index::{Index, Kinds};
use crate::lines::Line;
use crate::redact::clean;
use crate::store::Session;
use crate::text::{count, local_time, short, truncate};
use crate::transcript::{Entry, Include, Message, parse_line};

/// Characters shown of a message, unless `--full` is given.
const MESSAGE_LIMIT: usize = 1500;
/// The message that was asked for gets more room.
const TARGET_LIMIT: usize = 8000;

pub(crate) fn run(index: &mut Index<'_>, args: &ReadArgs) -> Result<String> {
    let include = Include {
        tools: args.tools,
        summaries: false,
    };
    let Some((session_id, message_id)) = args.reference.split_once(':') else {
        return show_end(index, index.store.resolve(&args.reference)?, include, args);
    };
    let session = index.store.resolve(session_id)?;
    let messages = load(index, session, include)?;
    if let Some(target) = position(&messages, message_id)? {
        return Ok(show_around(session, &messages, target, args));
    }
    // The reference may come from a search that also covered tools and summaries.
    let include = Include {
        tools: true,
        summaries: true,
    };
    let messages = load(index, session, include)?;
    match position(&messages, message_id)? {
        Some(target) => Ok(show_around(session, &messages, target, args)),
        None => bail!("no message {message_id} in session {}", session.short_id()),
    }
}

/// Shows the last messages.
fn show_end(
    index: &mut Index<'_>,
    session: &Session,
    include: Include,
    args: &ReadArgs,
) -> Result<String> {
    let wanted = args.before.saturating_add(args.after).max(1);
    let (messages, is_whole) = index
        .visit_last(
            session,
            kinds(include),
            |_, line| message(line.text, include),
            // One more than is shown tells whether there are earlier ones.
            |found| found.iter().map(|m| &m.id).collect::<HashSet<_>>().len() > wanted,
        )
        .with_context(|| format!("cannot read {}", session.path.display()))?;
    let messages = without_repeats(messages);
    if messages.is_empty() {
        bail!("session {} has no messages", session.short_id());
    }
    let end = messages.len();
    let start = end.saturating_sub(wanted);
    let place = if is_whole {
        format!("messages {}-{end} of {end}", start + 1)
    } else {
        format!("the last {}", count(end - start, "message", "messages"))
    };
    Ok(render(session, &messages, start..end, None, &place, args))
}

fn show_around(session: &Session, messages: &[Message], target: usize, args: &ReadArgs) -> String {
    let start = target.saturating_sub(args.before);
    let end = target.saturating_add(args.after).saturating_add(1);
    let end = end.min(messages.len());
    let place = format!("messages {}-{end} of {}", start + 1, messages.len());
    render(session, messages, start..end, Some(target), &place, args)
}

fn load(index: &mut Index<'_>, session: &Session, include: Include) -> Result<Vec<Message>> {
    let read = |_: &Session, line: Line<'_>| message(line.text, include);
    let (mut found, unreadable) = index.visit(&[session], kinds(include), read);
    if !unreadable.is_empty() {
        bail!("cannot read {}", session.path.display());
    }
    Ok(without_repeats(found.pop().unwrap_or_default()))
}

fn kinds(include: Include) -> Kinds {
    let mut kinds = Kinds::USER.and(Kinds::CLAUDE);
    if include.tools {
        kinds = kinds.and(Kinds::TOOL);
    }
    if include.summaries {
        kinds = kinds.and(Kinds::SUMMARY);
    }
    kinds
}

fn message(line: &[u8], include: Include) -> Option<Message> {
    match parse_line(line, include)? {
        Entry::Message(message) => Some(message),
        Entry::Title { .. } => None,
    }
}

fn without_repeats(mut messages: Vec<Message>) -> Vec<Message> {
    let mut seen = HashSet::new();
    messages.retain(|message| seen.insert(message.id.clone()));
    messages
}

fn position(messages: &[Message], prefix: &str) -> Result<Option<usize>> {
    if prefix.len() < 4 {
        bail!("{prefix:?} is too short, use a reference printed by search or files");
    }
    Ok(messages
        .iter()
        .position(|message| message.id.starts_with(prefix)))
}

fn render(
    session: &Session,
    messages: &[Message],
    shown: Range<usize>,
    target: Option<usize>,
    place: &str,
    args: &ReadArgs,
) -> String {
    let Range { start, end } = shown;
    let id = session.short_id();
    let label = session.label(messages[start].cwd.as_deref());
    let mut out = format!("{label}  session {}\n{place}\n", session.id);
    for (index, message) in messages.iter().enumerate().take(end).skip(start) {
        let is_target = target == Some(index);
        let limit = match (args.full, is_target) {
            (true, _) => usize::MAX,
            (false, true) => TARGET_LIMIT,
            (false, false) => MESSAGE_LIMIT,
        };
        let _ = writeln!(
            out,
            "\n[{}] {}{}\n{}",
            local_time(message.time.parse().ok()),
            message.speaker.label(),
            if is_target { "  <- match" } else { "" },
            truncate(clean(&message.text).trim(), limit),
        );
    }
    let _ = writeln!(out);
    if start > 0 {
        let _ = writeln!(
            out,
            "earlier: session-recall read {id}:{}",
            short(&messages[start].id)
        );
    }
    if end < messages.len() {
        let _ = writeln!(
            out,
            "later:   session-recall read {id}:{}",
            short(&messages[end - 1].id)
        );
    }
    out
}
