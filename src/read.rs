//! The `read` command.

use std::collections::HashSet;
use std::fmt::Write as _;

use anyhow::{Result, bail};

use crate::cli::ReadArgs;
use crate::redact::clean;
use crate::scan::{Session, Store, scan};
use crate::search::short;
use crate::text::{home_relative, local_time, truncate};
use crate::transcript::{Entry, Include, Message, parse_line};

/// Characters shown of a message, unless `--full` is given.
const MESSAGE_LIMIT: usize = 1500;
/// The message that was asked for gets more room.
const TARGET_LIMIT: usize = 8000;

pub(crate) fn run(store: &Store, args: &ReadArgs) -> Result<String> {
    let (session_id, message_id) = match args.reference.split_once(':') {
        Some((session, message)) => (session, Some(message)),
        None => (args.reference.as_str(), None),
    };
    let session = resolve(store, session_id)?;
    let messages = load(
        session,
        Include {
            tools: args.tools,
            summaries: false,
        },
    )?;
    let Some(message_id) = message_id else {
        return render(session, &messages, None, args);
    };
    if let Some(target) = position(&messages, message_id)? {
        return render(session, &messages, Some(target), args);
    }
    // The reference may come from a search that also covered tools and summaries.
    let messages = load(
        session,
        Include {
            tools: true,
            summaries: true,
        },
    )?;
    match position(&messages, message_id)? {
        Some(target) => render(session, &messages, Some(target), args),
        None => bail!("no message {message_id} in session {}", session.short_id()),
    }
}

fn resolve<'a>(store: &'a Store, prefix: &str) -> Result<&'a Session> {
    if prefix.len() < 4 {
        bail!("{prefix:?} is too short, use a reference printed by search");
    }
    let found: Vec<&Session> = store
        .sessions
        .iter()
        .filter(|session| session.id.starts_with(prefix))
        .collect();
    match found.as_slice() {
        [] => bail!("no session begins with {prefix:?}"),
        [session] => Ok(session),
        several => {
            let ids: Vec<&str> = several.iter().map(|session| session.id.as_str()).collect();
            bail!("several sessions begin with {prefix:?}: {}", ids.join(", "))
        }
    }
}

fn load(session: &Session, include: Include) -> Result<Vec<Message>> {
    let (mut found, unreadable) = scan(&[session], |_, line| match parse_line(line, include)? {
        Entry::Message(message) => Some(message),
        Entry::Title { .. } => None,
    });
    if !unreadable.is_empty() {
        bail!("cannot read {}", session.path.display());
    }
    let mut messages = found.pop().unwrap_or_default();
    let mut seen = HashSet::new();
    messages.retain(|message| seen.insert(message.id.clone()));
    Ok(messages)
}

fn position(messages: &[Message], prefix: &str) -> Result<Option<usize>> {
    if prefix.len() < 4 {
        bail!("{prefix:?} is too short, use a reference printed by search");
    }
    Ok(messages
        .iter()
        .position(|message| message.id.starts_with(prefix)))
}

fn render(
    session: &Session,
    messages: &[Message],
    target: Option<usize>,
    args: &ReadArgs,
) -> Result<String> {
    if messages.is_empty() {
        bail!("session {} has no messages", session.short_id());
    }
    let (start, end) = if let Some(target) = target {
        let end = target.saturating_add(args.after).saturating_add(1);
        (target.saturating_sub(args.before), end.min(messages.len()))
    } else {
        let wanted = args.before.saturating_add(args.after).max(1);
        (messages.len().saturating_sub(wanted), messages.len())
    };

    let id = session.short_id();
    let project = messages[start]
        .cwd
        .as_deref()
        .map_or_else(|| session.project.clone(), home_relative);
    let mut out = format!(
        "{}  session {}\nmessages {}-{end} of {}\n",
        clean(&project),
        session.id,
        start + 1,
        messages.len()
    );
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
    Ok(out)
}
