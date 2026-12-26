//! The `list` command.
//!
//! This looks at no more than it shows. The files that were written last are of
//! the sessions that were active last, and both ends of a file tell what the
//! session is. So neither the index nor any other session is needed, unless one
//! is looked for by its name.

use std::cmp::Reverse;
use std::fmt::Write as _;
use std::fs::File;
use std::io;
use std::thread;
use std::time::Instant;

use anyhow::Result;
use jiff::Timestamp;
use memchr::{memchr, memmem, memrchr};
use rayon::ThreadPoolBuilder;
use rayon::prelude::*;

use crate::cli::ListArgs;
use crate::index::{Index, Kinds};
use crate::lines::read_exact_at;
use crate::query::Query;
use crate::redact::clean;
use crate::store::{Session, Store, warn_unreadable};
use crate::text::{age, count, excerpt, local_time, size};
use crate::transcript::{
    Entry, Include, Speaker, TITLE, Title, may_hold_title, parse_activity, parse_line,
};

/// How much of a file is read at each end to begin with. Nearly always this has
/// the name of the session in it.
const WINDOW: u64 = 64 * 1024;
/// How much is read at a time from there on, and how far from the end a name
/// is looked for.
const STEP: u64 = 4 * WINDOW;
const FAR: u64 = 64 * STEP;
/// So many more sessions are looked at than are shown. A file can have been
/// written after the last thing that happened in its session.
const SPARE: usize = 3;
/// Fewer sessions than this are looked at one after the other. Starting threads
/// takes as long as a few of them.
const FEW: usize = 8;
const THREADS: usize = 4;
/// Characters of the first message that stand in for a missing title.
const TITLE_LENGTH: usize = 80;

struct Summary<'a> {
    session: &'a Session,
    /// The folder it was in at the end, and how that is shown.
    cwd: Option<String>,
    label: String,
    title: String,
    last: Timestamp,
    /// Claude is still at work in it, or was cut off.
    is_unfinished: bool,
}

/// Lists the sessions that were active last.
pub(crate) fn run(store: &Store, args: &ListArgs) -> Result<String> {
    let started = Instant::now();
    let sessions = store.select(&args.scope)?;
    if args.scope.since.or(args.scope.until).is_some() {
        start_threads();
        let mut summaries = summarize_all(&sessions);
        summaries.retain(|summary| args.scope.contains(Some(summary.last)));
        let total = summaries.len();
        return Ok(write(&summaries, total, args.limit, started));
    }
    let (summaries, total) = summarize_latest(sessions, args.limit, |_, _| true);
    Ok(write(&summaries, total, args.limit, started))
}

/// Writes down the sessions that were active last, for the hook. Returns the
/// lines and how many sessions there are.
pub(crate) fn latest_sessions(
    sessions: Vec<&Session>,
    limit: usize,
    is_wanted: impl Fn(&Session, Option<&str>) -> bool,
) -> (String, usize) {
    let now = Timestamp::now();
    let (summaries, total) = summarize_latest(sessions, limit, is_wanted);
    let mut lines = String::new();
    for summary in summaries.iter().take(limit) {
        write_line(&mut lines, summary, Some(now));
    }
    (lines, total)
}

/// More threads than this take longer to start than they save here.
fn start_threads() {
    let threads = thread::available_parallelism().map_or(1, |all| all.get().min(THREADS));
    let _ = ThreadPoolBuilder::new().num_threads(threads).build_global();
}

/// Lists the sessions that hold some words in their name, folder or first request.
pub(crate) fn find(index: &mut Index<'_>, args: &ListArgs) -> Result<String> {
    let started = Instant::now();
    let mut summaries = summarize_all(&index.store.select(&args.scope)?);
    if let Some(query) = Query::parse(&args.words.join(" ")) {
        retain_matching(&mut summaries, &query, index);
    }
    summaries.retain(|summary| args.scope.contains(Some(summary.last)));
    let total = summaries.len();
    Ok(write(&summaries, total, args.limit, started))
}

fn write(summaries: &[Summary<'_>], total: usize, limit: usize, started: Instant) -> String {
    let mut out = format!(
        "{} ({:.3} s)\n\n",
        count(total, "session", "sessions"),
        started.elapsed().as_secs_f64()
    );
    for summary in summaries.iter().take(limit) {
        write_line(&mut out, summary, None);
    }
    let hidden = total.saturating_sub(limit);
    if hidden > 0 {
        let hidden = count(hidden, "earlier session", "earlier sessions");
        let _ = writeln!(out, "\n{hidden} not shown (raise --limit)");
    }
    out
}

/// Sums up at least `limit` sessions, if there are as many: those that were
/// active last. Which are wanted can depend on the folder they were in at the
/// end. Returns how many there are as well.
fn summarize_latest(
    mut sessions: Vec<&Session>,
    limit: usize,
    is_wanted: impl Fn(&Session, Option<&str>) -> bool,
) -> (Vec<Summary<'_>>, usize) {
    start_threads();
    sessions.sort_unstable_by_key(|session| Reverse(session.modified));
    let mut summaries = Vec::new();
    let mut rest = &sessions[..];
    while !rest.is_empty() {
        let next;
        (next, rest) = rest.split_at(rest.len().min(limit.saturating_add(SPARE)));
        let next = summarize_all(next).into_iter();
        summaries.extend(next.filter(|one| is_wanted(one.session, one.cwd.as_deref())));
        summaries.sort_by_key(|summary| Reverse(summary.last));
        // Nothing can have happened in a session after its file was written.
        let is_earlier = |last: Timestamp| {
            let written = rest.first().map(|next| Timestamp::try_from(next.modified));
            written.is_some_and(|written| written.is_ok_and(|written| written <= last))
        };
        let is_enough = limit.checked_sub(1).is_none_or(|least| {
            let least = summaries.get(least);
            least.is_some_and(|least| is_earlier(least.last))
        });
        if is_enough {
            break;
        }
    }
    // Of the others only the files are counted. Whether anything happened in
    // them is not worth finding out.
    let total = summaries.len() + rest.len();
    (summaries, total)
}

/// Sums up sessions, the one that was active last first.
fn summarize_all<'a>(sessions: &[&'a Session]) -> Vec<Summary<'a>> {
    let look = |buffer: &mut Vec<u8>, &session: &&'a Session| (session, summarize(session, buffer));
    let results: Vec<_> = if sessions.len() < FEW {
        let mut buffer = Vec::new();
        let sessions = sessions.iter();
        sessions.map(|session| look(&mut buffer, session)).collect()
    } else {
        sessions.par_iter().map_init(Vec::new, look).collect()
    };
    let mut summaries = Vec::new();
    let mut unreadable = Vec::new();
    for (session, result) in results {
        match result {
            Ok(summary) => summaries.extend(summary),
            Err(_) => unreadable.push(session),
        }
    }
    warn_unreadable(&unreadable);
    summaries.sort_by_key(|summary| Reverse(summary.last));
    summaries
}

/// Keeps the sessions that hold the words in their name, folder or first request.
fn retain_matching(summaries: &mut Vec<Summary<'_>>, query: &Query, index: &mut Index<'_>) {
    let is_match = |text: &str| query.find(text).is_some();
    let of = |summary: &Summary<'_>, request: &str| {
        format!("{}  {}  {request}", summary.title, summary.label)
    };
    // The first request can be long, so it is only read where the rest does not match.
    let (mut found, others): (Vec<_>, Vec<_>) = std::mem::take(summaries)
        .into_iter()
        .partition(|summary| is_match(&of(summary, "")));
    let sessions: Vec<&Session> = others.iter().map(|summary| summary.session).collect();
    let (requests, unreadable) = index.visit_first(&sessions, Kinds::USER, |_, line| {
        let Entry::Message(message) = parse_line(line.text, Include::default())? else {
            return None;
        };
        (message.speaker == Speaker::User).then_some(message.text)
    });
    warn_unreadable(&unreadable);
    let others = others.into_iter().zip(requests);
    found.extend(others.filter_map(|(summary, request)| {
        let request = request.first().map_or("", String::as_str);
        // Again when it is cleaned, so that nobody can guess at a hidden secret.
        let matches = is_match(&of(&summary, request)) && is_match(&of(&summary, &clean(request)));
        matches.then_some(summary)
    }));
    found.sort_by_key(|summary| Reverse(summary.last));
    *summaries = found;
}

/// Sums up a session, or returns `None` when nothing happened in it. The buffer
/// is only passed on because a new one for each session takes longer to get
/// than to fill.
fn summarize<'a>(session: &'a Session, buffer: &mut Vec<u8>) -> io::Result<Option<Summary<'a>>> {
    let file = File::open(&session.path)?;
    // It can have grown since the files were listed.
    let length = file.metadata()?.len();
    let End {
        mut title,
        last,
        cwd,
        is_answered,
    } = look_at_end(&file, length, buffer)?;
    let Some(last) = last else {
        return Ok(None);
    };
    let mut request = String::new();
    if title.is_empty() {
        Start { title, request } = look_at_start(&file, length, buffer)?;
    }
    let title = if title.is_empty() && !request.is_empty() {
        format!(
            "  {}",
            excerpt(&clean(beginning(&request)), 0, TITLE_LENGTH)
        )
    } else {
        title.quoted()
    };
    Ok(Some(Summary {
        session,
        label: session.label(cwd.as_deref()),
        cwd,
        title,
        last,
        is_unfinished: is_answered == Some(false),
    }))
}

/// More of a text than is shown. All of it can be a whole document.
fn beginning(text: &str) -> &str {
    let Some((enough, _)) = text.char_indices().nth(10 * TITLE_LENGTH) else {
        return text;
    };
    // Up to where a word ends: half a credential does not look like one.
    let rest = text[enough..].find(char::is_whitespace);
    rest.map_or(text, |rest| &text[..enough + rest])
}

/// What the end of a session tells about it.
#[derive(Default)]
struct End {
    title: Title,
    last: Option<Timestamp>,
    cwd: Option<String>,
    is_answered: Option<bool>,
}

/// Looks for the last thing that happened and for the latest name.
///
/// Claude Code writes the name again and again, but not while Claude is at work.
/// In or after a long turn it can be megabytes back, so this looks further and
/// further.
fn look_at_end(file: &File, length: u64, buffer: &mut Vec<u8>) -> io::Result<End> {
    let mut found = End::default();
    let mut names = Names::default();
    let mut window = WINDOW;
    let mut end = length;
    loop {
        let start = end.saturating_sub(window);
        let text = read(file, start, end, buffer)?;
        // The first line has lost its beginning. It is read again with what is before it.
        let whole = if start == 0 {
            0
        } else {
            memchr(b'\n', text).map_or(text.len(), |at| at + 1)
        };
        let lines = &text[whole..];
        found.look_through(lines);
        names.look_through(lines);
        let is_far = length - start >= FAR;
        let is_known = found.is_answered.is_some() && names.are_settled;
        if start == 0 || found.last.is_some() && (is_known || is_far) {
            found.title = names.title();
            return Ok(found);
        }
        end = start + whole as u64;
        // More of it when the line is longer than all of this.
        let is_long = whole == text.len();
        window = if is_long { 4 * window } else { STEP };
    }
}

impl End {
    /// Looks through lines that come before all the others so far, from the last
    /// one on, until it is known what happened and whether Claude was done.
    fn look_through(&mut self, mut lines: &[u8]) {
        while (self.last.is_none() || self.is_answered.is_none()) && !lines.is_empty() {
            let all = lines.strip_suffix(b"\n").unwrap_or(lines);
            let start = memrchr(b'\n', all).map_or(0, |at| at + 1);
            let line = &all[start..];
            lines = &lines[..start];
            let Some(activity) = parse_activity(line, self.is_answered.is_none()) else {
                continue;
            };
            self.is_answered = self.is_answered.or(activity.is_answered);
            if self.last.is_none() {
                self.last = activity.time.parse().ok();
                self.cwd = activity.cwd;
                self.look_for_later(lines, activity.time);
            }
        }
    }

    /// Looks for something that happened later than what is stored last. Now and
    /// then a message is stored after others that came later.
    fn look_for_later(&mut self, lines: &[u8], mut latest: String) {
        const TIME: &[u8] = b"\"timestamp\":\"";
        // To the second, like "2026-12-01T10:00:00". These can be compared as text.
        const LENGTH: usize = 19;
        let mut done = 0;
        for at in memmem::find_iter(lines, TIME) {
            let time = lines[at + TIME.len()..].get(..LENGTH);
            let is_later = time > latest.as_bytes().get(..LENGTH);
            // Hardly a line is, and only those are read. What a tool printed can
            // have times as well, so one line can have many.
            if !is_later || at < done {
                continue;
            }
            let start = memrchr(b'\n', &lines[..at]).map_or(0, |at| at + 1);
            done = memchr(b'\n', &lines[at..]).map_or(lines.len(), |length| at + length);
            if let Some(activity) = parse_activity(&lines[start..done], false)
                && let Ok(time) = activity.time.parse()
                && Some(time) > self.last
            {
                self.last = Some(time);
                latest = activity.time;
            }
        }
    }
}

/// The latest name of each kind.
#[derive(Default)]
struct Names {
    chosen: Option<String>,
    generated: Option<String>,
    /// Whether nothing from before can change the name any more.
    are_settled: bool,
}

impl Names {
    /// Looks through lines that come before all the others so far.
    fn look_through(&mut self, lines: &[u8]) {
        // Both kinds are written one after the other. Where a generated name is
        // among the first lines, the one the user chose can be right before them.
        const CLOSE: usize = 4096;
        if self.are_settled {
            return;
        }
        let mut is_first = false;
        // Looking for all of them from the first on is many times as fast as from the last.
        let places: Vec<usize> = memmem::find_iter(lines, TITLE).collect();
        let mut seen = lines.len();
        for at in places.into_iter().rev() {
            // What a tool was given can have it many times in one line.
            if at >= seen {
                continue;
            }
            let start = memrchr(b'\n', &lines[..at]).map_or(0, |at| at + 1);
            let end = memchr(b'\n', &lines[at..]).map_or(lines.len(), |length| at + length);
            let line = &lines[start..end];
            seen = start;
            if !may_hold_title(line) {
                continue;
            }
            match parse_line(line, Include::default()) {
                Some(Entry::Title { text, is_custom }) if is_custom => {
                    self.chosen = Some(text);
                    self.are_settled = true;
                    return;
                }
                Some(Entry::Title { text, .. }) if self.generated.is_none() => {
                    self.generated = Some(text);
                    is_first = start < CLOSE;
                }
                _ => {}
            }
        }
        self.are_settled = self.generated.is_some() && !is_first;
    }

    fn title(self) -> Title {
        let mut title = Title::default();
        for (name, is_custom) in [(self.generated, false), (self.chosen, true)] {
            if let Some(name) = name {
                title.update(name, is_custom);
            }
        }
        title
    }
}

/// What the start of a session tells about it.
#[derive(Default)]
struct Start {
    title: Title,
    request: String,
}

/// Looks for the first request, further and further until there is one, and for
/// names on the way.
fn look_at_start(file: &File, length: u64, buffer: &mut Vec<u8>) -> io::Result<Start> {
    let mut window = WINDOW;
    loop {
        let end = window.min(length);
        let text = read(file, 0, end, buffer)?;
        // The last line here can be without its end.
        let whole = if end < length {
            memrchr(b'\n', text).unwrap_or(0)
        } else {
            text.len()
        };
        let mut found = Start::default();
        for line in text[..whole].split(|&byte| byte == b'\n') {
            if !found.request.is_empty() && !may_hold_title(line) {
                continue;
            }
            match parse_line(line, Include::default()) {
                Some(Entry::Title { text, is_custom }) => found.title.update(text, is_custom),
                Some(Entry::Message(message))
                    if message.speaker == Speaker::User && found.request.is_empty() =>
                {
                    found.request = message.text;
                }
                _ => {}
            }
        }
        if !found.request.is_empty() || end == length || window >= FAR {
            return Ok(found);
        }
        window *= 4;
    }
}

/// Reads a part of a file into a buffer that is used again and again.
fn read<'b>(file: &File, start: u64, end: u64, buffer: &'b mut Vec<u8>) -> io::Result<&'b [u8]> {
    let length = usize::try_from(end - start).map_err(|_| io::ErrorKind::OutOfMemory)?;
    if buffer.len() < length {
        buffer.resize(length, 0);
    }
    let text = &mut buffer[..length];
    read_exact_at(file, text, start)?;
    Ok(text)
}

/// Writes one line about a session. With the current time it is for Claude, who
/// gets the whole id and does not have to work out how long ago something was.
fn write_line(out: &mut String, summary: &Summary<'_>, now: Option<Timestamp>) {
    let session = summary.session;
    let time = local_time(Some(summary.last));
    let _ = match now {
        Some(now) => write!(out, "{time} ({})  {}", age(summary.last, now), session.id),
        None => write!(out, "{time}  {}", session.short_id()),
    };
    let mark = if summary.is_unfinished {
        "  (unfinished)"
    } else {
        ""
    };
    let (size, label, title) = (size(session.len), &summary.label, &summary.title);
    let _ = writeln!(out, "  {size:>7}  {label}{title}{mark}");
}
