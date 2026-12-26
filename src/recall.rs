//! The `recall` command: what fits a question best, in whatever words it is asked.
//!
//! `search` finds messages that have every word, which is right for a name or
//! an error message. This one is for questions. It shows what is usually
//! needed to answer: the best messages with what was said next, how a session
//! with a fitting name ended, and the files that were changed.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use anyhow::{Context, Result};
use jiff::Timestamp;

use crate::cli::{RecallArgs, Scope};
use crate::files::changed_for;
use crate::index::{Index, Kinds};
use crate::query::{fold, may_hold, original_offset, word_starts};
use crate::question::{Spot, Topic};
use crate::redact::clean;
use crate::store::{Session, Store, encode_project, warn_unreadable};
use crate::text::{count, excerpt, local_time, short, size};
use crate::transcript::{Entry, Include, Message, Speaker, Title, may_hold_title, parse_line};

/// Words this close together, in bytes, count as being about the same thing.
const WINDOW: usize = 400;
/// How many messages the command shows, and how many of them from one session.
const SHOWN: usize = 6;
const SHOWN_PER_SESSION: usize = 3;
/// Characters shown on each side of a match: the best one, the second, the others.
const RADIUS: [usize; 3] = [420, 220, 150];
/// How many matches are shown with what was said next.
const CONTINUED: usize = 2;
/// A message is shown when it fits at least this well, compared to the best one.
const WORTH_SHOWING: f64 = 0.45;
/// A session has a fitting name when it holds this much of the topic.
const FITTING_NAME: f64 = 0.25;
/// How many sessions with a fitting name are listed.
const NAMED: usize = 3;

/// What to look at for a question.
pub(crate) struct Question<'a> {
    pub text: &'a str,
    pub sessions: &'a [&'a Session],
    /// The folder name of the project it is asked in. What was said there is
    /// more likely to be meant.
    pub here: Option<String>,
    /// The session it is asked in. Claude still knows what was said there
    /// since it was last compacted, so that is not shown.
    pub asked_in: Option<&'a str>,
    /// Only what was said in this period is shown.
    pub scope: &'a Scope,
    /// How many messages to show.
    pub shown: usize,
}

/// What was found for a question.
pub(crate) struct Recall {
    pub text: String,
    /// How much of the topic the best message has close together, from 0 to 1.
    pub fit: f64,
    /// What that part of the topic weighs by itself. Close to 0 when all of its
    /// words are in many messages, so that finding them says nothing.
    pub weight: f64,
    /// The same for what Claude still knows from the session itself.
    pub known: f64,
}

/// A message that holds some of the topic.
struct Candidate {
    session: usize,
    message: Message,
    spots: Vec<Spot>,
    fit: f64,
    score: f64,
}

pub(crate) fn run(store: &Store, args: &RecallArgs) -> Result<String> {
    let started = Instant::now();
    let current = std::env::var("CLAUDE_CODE_SESSION_ID").ok();
    // What this session has forgotten can be worth recalling, so it is not left out.
    let mut scope = args.scope.clone();
    scope.include_current = true;
    let sessions = store.select(&scope)?;
    let here = std::env::current_dir().ok();
    let question = Question {
        text: &args.question.join(" "),
        sessions: &sessions,
        here: here.map(|here| encode_project(&here.to_string_lossy())),
        asked_in: current.as_deref().filter(|_| !args.scope.include_current),
        scope: &args.scope,
        shown: SHOWN,
    };
    let mut index = Index::open(store);
    let Some(found) = recall(&mut index, &question) else {
        let latest = latest(&mut index, &question);
        let latest = latest.context("the question has no words that say what it is about")?;
        return Ok(format!(
            "The question names no topic. This is the last session of this project:\n\n{latest}"
        ));
    };
    let bytes: u64 = sessions.iter().map(|session| session.len).sum();
    Ok(format!(
        "{}, {}, {:.2} s, the best match holds {:.0}% of the question\n\n{}",
        count(sessions.len(), "session", "sessions"),
        size(bytes),
        started.elapsed().as_secs_f64(),
        found.fit * 100.0,
        found.text
    ))
}

/// Finds what fits a question, or returns `None` when it names no topic.
pub(crate) fn recall(index: &mut Index<'_>, question: &Question<'_>) -> Option<Recall> {
    let sessions = question.sessions;
    let topic = Topic::of(question.text)?;
    let (titles, mut candidates, total) = collect(index, sessions, &topic);
    let is_current = |session: &&Session| question.asked_in == Some(&session.id);
    let current = sessions.iter().position(is_current);
    // The question itself is in there as well, and says nothing.
    candidates.retain(|candidate| {
        let is_question = question.text.contains(candidate.message.text.trim());
        !(is_question && current == Some(candidate.session))
    });

    let weights = topic.weights(spots_of(&candidates), total);
    let names: Vec<f64> = sessions
        .iter()
        .zip(&titles)
        .map(|(session, title)| {
            let name = fold(&format!("{} {}", session.project, title.quoted()));
            weights.share(&topic.spots(&name))
        })
        .collect();
    let now = Timestamp::now();
    for candidate in &mut candidates {
        let close = weights.heaviest(&candidate.spots, WINDOW).0;
        candidate.fit = 0.7 * close + 0.3 * weights.share(&candidate.spots);
        let is_here = question.here.as_ref() == Some(&sessions[candidate.session].project);
        candidate.score = candidate.fit
            * (1.0 + names[candidate.session])
            * (1.0 + 0.2 * freshness(&candidate.message, now))
            * if is_here { 1.2 } else { 1.0 };
    }
    let known = current.map_or(0.0, |current| {
        split_off_known(index, sessions[current], current, &mut candidates)
    });
    let missing = topic.missing(spots_of(&candidates));
    candidates.retain(|candidate| is_in(question.scope, &candidate.message));
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));

    let mut fitting: Vec<usize> = (0..sessions.len())
        .filter(|&n| names[n] >= FITTING_NAME && current != Some(n))
        .collect();
    fitting.sort_by(|&a, &b| {
        let by_name = names[b].total_cmp(&names[a]);
        by_name.then_with(|| sessions[b].modified.cmp(&sessions[a].modified))
    });

    let mut report = Report {
        out: String::new(),
        index,
        sessions,
        titles: &titles,
        scope: question.scope,
    };
    let asked_for = report.write_sessions(&fitting);
    let shown = pick(&candidates, question.shown);
    let request = report.write_matches(&shown, |text| {
        weights.heaviest(&topic.spots(&fold(text)), WINDOW).1
    });
    if asks_for_files(question.text) {
        // A session that is asked for by its name stands for its latest work.
        match (asked_for, request) {
            (Some(n), _) => report.write_files(n, None),
            (None, Some((n, id))) => report.write_files(n, Some(&id)),
            (None, None) => {}
        }
    }
    let mut out = report.out;
    if !missing.is_empty() {
        let _ = writeln!(out, "In no past conversation: {}", missing.join(", "));
    }
    let fit = shown.iter().map(|best| best.fit).fold(0.0, f64::max);
    Some(Recall {
        text: out,
        fit,
        weight: fit * weights.sum(),
        known,
    })
}

/// Shows how the last session of the same project ended, for a question that names no topic.
pub(crate) fn latest(index: &mut Index<'_>, question: &Question<'_>) -> Option<String> {
    let is_wanted = |session: &&Session| {
        question.here.as_ref() == Some(&session.project) && question.asked_in != Some(&session.id)
    };
    let sessions = question.sessions.iter().copied();
    let mut sessions: Vec<&Session> = sessions.filter(is_wanted).collect();
    sessions.sort_by_key(|session| Reverse(session.modified));
    let mut report = Report {
        out: String::new(),
        index,
        sessions: &[],
        titles: &[Title::default()],
        scope: question.scope,
    };
    // One in which Claude said nothing was opened and closed again.
    let session = sessions.into_iter().take(5).find(|session| {
        let conversation = report.conversation(session);
        let mut speakers = conversation.iter().map(|message| message.speaker);
        speakers.any(|speaker| speaker == Speaker::Claude)
    });
    let sessions = [session?];
    report.sessions = &sessions;
    report.write_sessions(&[0]);
    report.write_files(0, None);
    Some(report.out)
}

fn spots_of(candidates: &[Candidate]) -> impl Iterator<Item = &[Spot]> {
    candidates
        .iter()
        .map(|candidate| candidate.spots.as_slice())
}

/// Reads all names, and the messages that hold any of the topic. Also counts all messages.
fn collect(
    index: &mut Index<'_>,
    sessions: &[&Session],
    topic: &Topic,
) -> (Vec<Title>, Vec<Candidate>, usize) {
    enum Found {
        Title { text: String, is_custom: bool },
        Message(Message, Vec<Spot>),
    }
    let total = AtomicUsize::new(0);
    let wanted = Kinds::TITLE.and(Kinds::USER).and(Kinds::CLAUDE);
    let (found, unreadable) = index.visit(sessions, wanted, |_, line| {
        if !may_hold_title(line) {
            total.fetch_add(1, Ordering::Relaxed);
            if !may_hold(line, |folded| topic.may_be_in(folded)) {
                return None;
            }
        }
        match parse_line(line, Include::default())? {
            Entry::Title { text, is_custom } => Some(Found::Title { text, is_custom }),
            Entry::Message(mut message) => {
                if topic.spots(&fold(&message.text)).is_empty() {
                    return None;
                }
                // Cleaned before the words are looked for, so that nobody can
                // guess at a hidden secret.
                message.text = clean(&message.text);
                let spots = topic.spots(&fold(&message.text));
                (!spots.is_empty()).then_some(Found::Message(message, spots))
            }
        }
    });
    warn_unreadable(&unreadable);

    let mut titles = Vec::new();
    let mut candidates = Vec::new();
    for (session, found) in found.into_iter().enumerate() {
        let mut title = Title::default();
        for found in found {
            match found {
                Found::Title { text, is_custom } => title.update(text, is_custom),
                Found::Message(message, spots) => candidates.push(Candidate {
                    session,
                    message,
                    spots,
                    fit: 0.0,
                    score: 0.0,
                }),
            }
        }
        titles.push(title);
    }
    (titles, candidates, total.into_inner())
}

/// Takes out what Claude still knows from the session itself.
///
/// Returns how well the best of what Claude said there fits. What the user
/// said does not count, because that can be the same question.
fn split_off_known(
    index: &mut Index<'_>,
    session: &Session,
    current: usize,
    candidates: &mut Vec<Candidate>,
) -> f64 {
    let summaries = Include {
        tools: false,
        summaries: true,
    };
    let (compacted, _) = index.visit(&[session], Kinds::SUMMARY, |_, line| {
        let Entry::Message(message) = parse_line(line, summaries)? else {
            return None;
        };
        (message.speaker == Speaker::Summary).then_some(message.time)
    });
    let compacted = compacted.into_iter().flatten().max().unwrap_or_default();
    let mut fit = 0.0_f64;
    candidates.retain(|candidate| {
        let message = &candidate.message;
        let is_known = candidate.session == current && message.time > compacted;
        if is_known && message.speaker == Speaker::Claude {
            fit = fit.max(candidate.fit);
        }
        !is_known
    });
    fit
}

/// Picks the messages to show from the sorted candidates.
///
/// The one that fits best is always among them, even where others are ahead of
/// it for being newer or in a session with a fitting name.
fn pick(candidates: &[Candidate], limit: usize) -> Vec<&Candidate> {
    let best = candidates.iter().max_by(|a, b| a.fit.total_cmp(&b.fit));
    let mut seen = HashSet::new();
    let mut picked: Vec<&Candidate> = Vec::new();
    for candidate in candidates {
        if picked.len() == limit || candidate.score < WORTH_SHOWING * candidates[0].score {
            break;
        }
        let same = picked
            .iter()
            .filter(|other| other.session == candidate.session);
        // Resumed and forked sessions repeat messages.
        let is_new = seen.insert(&candidate.message.id) & seen.insert(&candidate.message.text);
        if is_new && same.count() < SHOWN_PER_SESSION {
            picked.push(candidate);
        }
    }
    if let Some(best) = best
        && picked.iter().all(|other| other.fit < best.fit)
    {
        picked.truncate(limit - 1);
        picked.push(best);
    }
    picked
}

/// Whether a question is about files or changes, in a few languages.
fn asks_for_files(question: &str) -> bool {
    let stems = "file chang edit modif dosya degis duzenle datei geander fichier archivo cambi \
                 arquivo mudan";
    let question = fold(question);
    let mut stems = stems.split_whitespace();
    stems.any(|stem| word_starts(&question, stem).next().is_some())
}

fn is_in(scope: &Scope, message: &Message) -> bool {
    scope.contains(message.time.parse().ok())
}

/// 1 for a message of today, and half of that for each two weeks before.
fn freshness(message: &Message, now: Timestamp) -> f64 {
    let time = message.time.parse::<Timestamp>().unwrap_or(Timestamp::MIN);
    let days = now.duration_since(time).as_secs_f64() / 86_400.0;
    0.5_f64.powf(days.max(0.0) / 14.0)
}

/// Writes down what was found.
struct Report<'a, 's> {
    out: String,
    index: &'a mut Index<'s>,
    sessions: &'a [&'a Session],
    titles: &'a [Title],
    scope: &'a Scope,
}

impl Report<'_, '_> {
    /// Everything the user and Claude said in a session.
    fn conversation(&mut self, session: &Session) -> Vec<Message> {
        let wanted = Kinds::USER.and(Kinds::CLAUDE);
        let (mut found, _) = self.index.visit(&[session], wanted, |_, line| {
            match parse_line(line, Include::default())? {
                Entry::Message(message) => Some(message),
                Entry::Title { .. } => None,
            }
        });
        found.pop().unwrap_or_default()
    }

    /// Lists sessions with a fitting name, and the end of the first one.
    ///
    /// Returns that one. Sessions in which nothing was said are passed over.
    fn write_sessions(&mut self, fitting: &[usize]) -> Option<usize> {
        let mut first = None;
        let mut listed = 0;
        for &n in fitting {
            if listed == NAMED {
                break;
            }
            let session = self.sessions[n];
            let mut conversation = self.conversation(session);
            conversation.retain(|message| is_in(self.scope, message));
            let Some(latest) = conversation.last() else {
                continue;
            };
            listed += 1;
            let mut folders = conversation.iter().rev();
            let cwd = folders.find_map(|message| message.cwd.as_deref());
            let _ = writeln!(
                self.out,
                "{}{}  session {}, last active {}",
                session.label(cwd),
                self.titles[n].quoted(),
                session.short_id(),
                local_time(latest.time.parse().ok()),
            );
            if first.is_some() {
                continue;
            }
            first = Some(n);
            let _ = writeln!(self.out, "  The last request and answer:");
            let is_from = |speaker| move |message: &Message| message.speaker == speaker;
            let asked = conversation.iter().rposition(is_from(Speaker::User));
            let end = &conversation[asked.unwrap_or_default()..];
            let answer = end
                .iter()
                .rfind(|&message| is_from(Speaker::Claude)(message));
            let asked = asked.map(|asked| &conversation[asked]);
            for message in asked.into_iter().chain(answer) {
                let text = excerpt(&clean(&message.text), 0, 700);
                self.write_message(session, message, &text);
            }
        }
        if listed > 0 {
            self.out.push('\n');
        }
        first
    }

    /// Shows messages by session, the best ones with what was said next.
    ///
    /// `middle` finds where a text is about the topic. Returns the session and
    /// the request that the best message belongs to.
    fn write_matches(
        &mut self,
        shown: &[&Candidate],
        middle: impl Fn(&str) -> usize,
    ) -> Option<(usize, String)> {
        let mut request = None;
        let mut done = HashSet::new();
        for first in shown {
            if !done.insert(first.session) {
                continue;
            }
            let session = self.sessions[first.session];
            let label = session.label(first.message.cwd.as_deref());
            let _ = writeln!(self.out, "{label}{}", self.titles[first.session].quoted());
            let conversation = self.conversation(session);
            let here = shown.iter().enumerate();
            for (rank, candidate) in here.filter(|(_, other)| other.session == first.session) {
                let message = &candidate.message;
                let at = original_offset(&message.text, middle(&message.text));
                let radius = RADIUS[rank.min(RADIUS.len() - 1)];
                self.write_message(session, message, &excerpt(&message.text, at, radius));

                let mut messages = conversation.iter();
                let Some(position) = messages.position(|other| other.id == message.id) else {
                    continue;
                };
                if rank < CONTINUED {
                    let next = messages.filter(|message| is_in(self.scope, message));
                    for next in next.take(2) {
                        let text = excerpt(&clean(&next.text), 0, 200);
                        let _ = writeln!(self.out, "      then {}: {text}", next.speaker.label());
                    }
                }
                // Looked for in all of it: what was changed in a period can have been
                // asked for before.
                if rank == 0 {
                    let mut before = conversation[..=position].iter().rev();
                    let asked = before.find(|message| message.speaker == Speaker::User);
                    request = asked.map(|asked| (candidate.session, asked.id.clone()));
                }
            }
            self.out.push('\n');
        }
        request
    }

    fn write_message(&mut self, session: &Session, message: &Message, text: &str) {
        let _ = writeln!(
            self.out,
            "  {}  {:<6}  {}:{}\n    {text}",
            local_time(message.time.parse().ok()),
            message.speaker.label(),
            session.short_id(),
            short(&message.id),
        );
    }

    /// Shows the files changed for a request, or for the latest one.
    fn write_files(&mut self, n: usize, request: Option<&str>) {
        if let Some(changed) = changed_for(self.index, self.sessions[n], request, self.scope) {
            let _ = writeln!(self.out, "Files that were changed:\n{changed}");
        }
    }
}
