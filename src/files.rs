//! The `files` command.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use jiff::Timestamp;

use crate::changes::{Change, ChangeSet, Kind, parse_changes};
use crate::cli::{FilesArgs, Scope};
use crate::index::{Index, Kinds};
use crate::query::fold;
use crate::redact::clean;
use crate::store::{Session, warn_unreadable};
use crate::text::{count, excerpt, home_relative, local_time, short, size};
use crate::transcript::{Entry, Include, Message, Speaker, Title, parse_line};

/// Files shown of one request, unless `--full` is given.
const FILE_LIMIT: usize = 30;
/// Characters shown of a request.
const REQUEST_LENGTH: usize = 120;

enum Found {
    Title { text: String, is_custom: bool },
    Asked(Message),
    Changed(ChangeSet),
}

/// Something the user asked for, and the files that were changed for it.
struct Request {
    message: Option<Message>,
    cwd: Option<String>,
    files: Vec<ChangedFile>,
    last: Option<Timestamp>,
}

struct ChangedFile {
    change: Change,
    time: Option<Timestamp>,
}

struct Group<'a> {
    session: &'a Session,
    title: Title,
    requests: Vec<Request>,
}

pub(crate) fn run(index: &mut Index<'_>, args: &FilesArgs) -> Result<String> {
    let started = Instant::now();
    let mut sessions = match &args.session {
        Some(id) => vec![index.store.resolve(id)?],
        None => index.store.select(&args.scope)?,
    };
    // A fork repeats what came before it; the session that is older keeps it.
    sessions.sort_by_key(|session| session.modified);
    let (found, bytes) = load(index, &sessions);

    let mut seen = HashSet::new();
    let mut groups: Vec<Group<'_>> = sessions
        .iter()
        .zip(found)
        .map(|(session, found)| group(session, found, &args.scope, args.path.as_deref(), &mut seen))
        .filter(|group| !group.requests.is_empty())
        .collect();
    groups.sort_by_key(|group| Reverse(group.requests[0].last));

    let seconds = started.elapsed().as_secs_f64();
    let sessions = count(sessions.len(), "session", "sessions");
    let scope = format!("{sessions}, {}, {seconds:.1} s", size(bytes));
    Ok(render(&groups, args, &scope))
}

/// Shows the files that were changed for one request, or for the latest one that changed any.
pub(crate) fn changed_for(
    index: &mut Index<'_>,
    session: &Session,
    request: Option<&str>,
    scope: &Scope,
) -> Option<String> {
    let found = load(index, &[session]).0.pop()?;
    let group = group(session, found, scope, None, &mut HashSet::new());
    let request = group.requests.iter().find(|changed| {
        let message = changed.message.as_ref().map(|message| &message.id);
        request.is_none_or(|id| message.is_some_and(|message| message == id))
    })?;
    let mut out = String::new();
    render_request(&mut out, session, request, 12);
    Some(out)
}

/// Reads requests and changes, those by subagents included, and says how much there was.
fn load(index: &mut Index<'_>, sessions: &[&Session]) -> (Vec<Vec<Found>>, u64) {
    let subagents: Vec<(usize, Session)> = sessions
        .iter()
        .enumerate()
        .flat_map(|(index, session)| {
            let subagents = session.subagents().into_iter();
            subagents.map(move |subagent| (index, subagent))
        })
        .collect();
    let subagent_sessions: Vec<&Session> = subagents.iter().map(|(_, session)| session).collect();

    let wanted = Kinds::TITLE.and(Kinds::USER).and(Kinds::CHANGE);
    let (mut found, unreadable) = index.visit(sessions, wanted, |_, line| read_line(line.text));
    warn_unreadable(&unreadable);
    let (changed, unreadable) = index.visit(&subagent_sessions, Kinds::CHANGE, |_, line| {
        parse_changes(line.text).map(Found::Changed)
    });
    warn_unreadable(&unreadable);
    for ((index, _), changed) in subagents.iter().zip(changed) {
        found[*index].extend(changed);
    }
    let bytes = sessions.iter().chain(&subagent_sessions);
    (found, bytes.map(|session| session.len).sum())
}

fn read_line(line: &[u8]) -> Option<Found> {
    if let Some(changes) = parse_changes(line) {
        return Some(Found::Changed(changes));
    }
    match parse_line(line, Include::default())? {
        Entry::Title { text, is_custom } => Some(Found::Title { text, is_custom }),
        Entry::Message(message) => {
            (message.speaker == Speaker::User).then_some(Found::Asked(message))
        }
    }
}

/// Puts every change under the last thing the user had asked for, newest request first.
fn group<'a>(
    session: &'a Session,
    found: Vec<Found>,
    scope: &Scope,
    path: Option<&str>,
    seen: &mut HashSet<String>,
) -> Group<'a> {
    let mut title = Title::default();
    let mut asked = Vec::new();
    let mut changed = Vec::new();
    for found in found {
        match found {
            Found::Title { text, is_custom } => title.update(text, is_custom),
            Found::Asked(message) => asked.push(message),
            Found::Changed(set) => changed.push(set),
        }
    }
    // Subagents write to files of their own, so the order comes from the times.
    asked.sort_by(|a, b| a.time.cmp(&b.time));
    changed.sort_by(|a, b| a.time.cmp(&b.time));

    let path = path.map(fold);
    let mut requests: Vec<Request> = Vec::new();
    let mut current = None;
    for changes in changed {
        let time: Option<Timestamp> = changes.time.parse().ok();
        if !scope.contains(time) || !seen.insert(changes.id) {
            continue;
        }
        let position = asked.partition_point(|message| message.time <= changes.time);
        if current != Some(position) {
            current = Some(position);
            requests.push(Request {
                message: position.checked_sub(1).map(|index| asked[index].clone()),
                cwd: changes.cwd.clone(),
                files: Vec::new(),
                last: None,
            });
        }
        let Some(request) = requests.last_mut() else {
            continue;
        };
        for change in changes.files {
            let is_wanted = path
                .as_deref()
                .is_none_or(|path| fold(&change.path).contains(path));
            if is_wanted && !is_temporary(&change.path, changes.cwd.as_deref()) {
                request.record(change, time);
            }
        }
    }
    for request in &mut requests {
        request.files.sort_by_key(|file| Reverse(file.time));
        request.last = request.files.first().and_then(|file| file.time);
    }
    requests.retain(|request| !request.files.is_empty());
    requests.reverse();
    Group {
        session,
        title,
        requests,
    }
}

impl Request {
    /// Adds a change, joining it with an earlier one of the same file.
    fn record(&mut self, change: Change, time: Option<Timestamp>) {
        let known = self
            .files
            .iter()
            .position(|file| file.change.path == change.path);
        let Some(index) = known else {
            self.files.push(ChangedFile { change, time });
            return;
        };
        let file = &mut self.files[index];
        match (file.change.kind, change.kind) {
            // Made and removed again for the same request: nothing is left of it.
            (Kind::Created, Kind::Deleted) => {
                self.files.remove(index);
                return;
            }
            (Kind::Created, _) => {}
            (Kind::Deleted, Kind::Created) => file.change.kind = Kind::Edited,
            (_, kind) => file.change.kind = kind,
        }
        file.change.added += change.added;
        file.change.removed += change.removed;
        file.time = time;
    }
}

/// Scratch files are not what someone means by "the files we changed".
fn is_temporary(path: &str, cwd: Option<&str>) -> bool {
    let is_in_temp = |path: &str| {
        path.contains(r"\AppData\Local\Temp\")
            || [
                "/tmp/",
                "/private/tmp/",
                "/var/folders/",
                "/private/var/folders/",
            ]
            .iter()
            .any(|folder| path.starts_with(folder))
    };
    is_in_temp(path) && !cwd.is_some_and(|cwd| is_in_temp(&format!("{cwd}/")))
}

fn render(groups: &[Group<'_>], args: &FilesArgs, scope: &str) -> String {
    let total: usize = groups.iter().map(|group| group.requests.len()).sum();
    if total == 0 {
        return format!("No changed files ({scope}).\n");
    }
    // The newest requests, whichever session they belong to.
    let mut times: Vec<Option<Timestamp>> = groups
        .iter()
        .flat_map(|group| group.requests.iter().map(|request| request.last))
        .collect();
    times.sort_by_key(|&time| Reverse(time));
    let oldest_shown = times.get(args.limit.saturating_sub(1)).copied().flatten();

    let mut out = format!(
        "{} changed files ({scope})\n",
        count(total, "request", "requests")
    );
    let limit = if args.full { usize::MAX } else { FILE_LIMIT };
    let mut left = args.limit;
    for group in groups {
        let shown: Vec<&Request> = group
            .requests
            .iter()
            .filter(|request| request.last >= oldest_shown)
            .take(left)
            .collect();
        if shown.is_empty() {
            continue;
        }
        left -= shown.len();
        let label = group.session.label(shown[0].cwd.as_deref());
        let _ = writeln!(out, "\n{label}{}", group.title.quoted());
        for request in shown {
            render_request(&mut out, group.session, request, limit);
        }
    }
    if total > args.limit {
        let hidden = count(total - args.limit, "earlier request", "earlier requests");
        let _ = writeln!(out, "\n{hidden} not shown (raise --limit)");
    }
    out
}

fn render_request(out: &mut String, session: &Session, request: &Request, limit: usize) {
    let id = session.short_id();
    let _ = match &request.message {
        Some(message) => writeln!(
            out,
            "  {}  user    {id}:{}\n    {}",
            local_time(message.time.parse().ok()),
            short(&message.id),
            excerpt(&clean(&message.text), 0, REQUEST_LENGTH),
        ),
        None => writeln!(out, "  before the first message  {id}"),
    };
    for file in request.files.iter().take(limit) {
        let change = &file.change;
        let path = match request.cwd.as_deref() {
            Some(cwd) => Path::new(&change.path).strip_prefix(cwd).map_or_else(
                |_| home_relative(&change.path),
                |path| path.display().to_string(),
            ),
            None => home_relative(&change.path),
        };
        let _ = writeln!(
            out,
            "      {}  {:<7}  {:>6} {:>6}  {}",
            local_time(file.time),
            change.kind.label(),
            format!("+{}", change.added),
            format!("-{}", change.removed),
            clean(&path),
        );
    }
    let hidden = request.files.len().saturating_sub(limit);
    if hidden > 0 {
        let _ = writeln!(
            out,
            "      {} (--full shows all)",
            count(hidden, "more file", "more files")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_files_are_temporary_unless_the_project_is_too() {
        assert!(is_temporary("/tmp/x/try.py", Some("/home/u/shop")));
        assert!(is_temporary(
            r"C:\Users\u\AppData\Local\Temp\claude\try.py",
            Some(r"C:\shop")
        ));
        assert!(!is_temporary("/tmp/shop/src/a.rs", Some("/tmp/shop")));
        assert!(!is_temporary("/home/u/tmp/a.rs", Some("/home/u")));
        assert!(!is_temporary("/tmpfiles/a.rs", None));
    }
}
