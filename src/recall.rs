//! The `recall` command: what fits a question best, in whatever words it is asked.
//!
//! `search` finds messages that have every word, which is right for a name or
//! an error message. This one is for questions. It shows what is usually
//! needed to answer: the best messages with what came of them, how a session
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
use crate::lines::Line;
use crate::query::{fold, may_hold, original_offset, word_starts};
use crate::question::{Spot, Topic, Weights, number};
use crate::redact::clean;
use crate::store::{Session, warn_unreadable};
use crate::text::{count, excerpt, local_time, short, size, surroundings};
use crate::transcript::{Entry, Include, Message, Speaker, Title, may_hold_title, parse_line};

/// Words this close together, in bytes, count as being about the same thing.
const WINDOW: usize = 400;
/// How many messages are shown. Words alone do not tell which one is meant, but
/// whoever reads the first lines of a few usually sees it.
const SHOWN: usize = 10;
/// How many characters are shown of all of them together, and of a single one.
const ROOM: f64 = 5500.0;
const LEAST_ROOM: f64 = 160.0;
const MOST_ROOM: f64 = 3000.0;
/// A match with less room than this is shown without what came of it.
const ROOM_FOR_OUTCOME: usize = 400;
/// How much a word counts that is not in an answer but in its request.
const FROM_REQUEST: f64 = 0.6;
/// A message is shown when it fits at least this well, compared to the best one.
const WORTH_SHOWING: f64 = 0.55;
/// When all others are below this, the best one is nearly always what is meant.
const FAR_BEHIND: f64 = 0.8;
/// A session has a fitting name when it holds this much of the topic.
const FITTING_NAME: f64 = 0.3;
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
    /// Whether somebody looks for it. What comes unasked has to be short.
    pub is_asked_for: bool,
}

/// What was found for a question.
pub(crate) struct Recall {
    pub text: String,
    /// How much of the topic the best message has close together, from 0 to 1.
    pub fit: f64,
    /// What the whole topic weighs by itself. Close to 0 when all of its words
    /// are in many messages, so that finding them says nothing.
    pub weight: f64,
    /// The same for what Claude still knows from the session itself.
    pub known: f64,
    /// What the words weigh that the best exchange has and that Claude has not
    /// used yet in the session itself.
    pub news: f64,
    /// How many sessions could be read.
    pub read: usize,
    /// How many other matches are not shown because one is far ahead of them.
    pub left_out: usize,
}

/// A message that holds some of the topic.
struct Candidate {
    session: usize,
    /// Where in the session it is.
    offset: u64,
    /// The request it belongs to: how many requests there are up to here.
    turn: usize,
    message: Message,
    spots: Vec<Spot>,
    fit: f64,
    score: f64,
}

pub(crate) fn run(index: &mut Index<'_>, args: &RecallArgs) -> Result<String> {
    let started = Instant::now();
    let current = std::env::var("CLAUDE_CODE_SESSION_ID").ok();
    // What this session has forgotten can be worth recalling, so it is not left out.
    let mut scope = args.scope.clone();
    scope.include_current = true;
    let sessions = index.store.select(&scope)?;
    let here = std::env::current_dir().ok();
    let question = Question {
        text: &args.question.join(" "),
        sessions: &sessions,
        here: here.map(|here| index.store.project_of(&here)),
        asked_in: current.as_deref().filter(|_| !args.scope.include_current),
        scope: &args.scope,
        is_asked_for: true,
    };
    let Some(found) = recall(index, &question) else {
        let latest = latest(index, &question);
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
    let (titles, mut candidates, total, read) = collect(index, sessions, &topic);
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
    find_turns(index, sessions, &mut candidates);
    let now = Timestamp::now();
    let fits = fits(&weights, &candidates);
    for (candidate, fit) in candidates.iter_mut().zip(fits) {
        candidate.fit = fit;
        let is_here = question.here.as_ref() == Some(&sessions[candidate.session].project);
        candidate.score = fit
            * brevity(&candidate.message)
            * (1.0 + names[candidate.session])
            * (1.0 + 0.2 * freshness(&candidate.message, now))
            * if is_here { 1.2 } else { 1.0 };
    }
    let (known, said) = current.map_or_else(Default::default, |current| {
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
    let mut shown = pick(&candidates);
    let left_out = if question.is_asked_for {
        0
    } else {
        leave_the_best(&mut shown)
    };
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
    let best = shown.iter().max_by(|a, b| a.fit.total_cmp(&b.fit));
    // An answer is shown with its request, which often names what it is about.
    let exchange = |best: &&Candidate| -> Vec<Spot> {
        let of_it = candidates
            .iter()
            .filter(|one| (one.session, one.turn) == (best.session, best.turn));
        let request = of_it.filter(|one| one.message.speaker == Speaker::User);
        let request = request.flat_map(|request| &request.spots);
        best.spots.iter().chain(request).copied().collect()
    };
    let found = best.map_or_else(Vec::new, exchange);
    Some(Recall {
        text: out,
        fit: best.map_or(0.0, |best| best.fit),
        weight: weights.sum(),
        known,
        news: topic.news(&weights, &found, &said),
        read,
        left_out,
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
        let said = |session: &Session, line: Line<'_>| {
            read_message(session, line).filter(|message| message.speaker == Speaker::Claude)
        };
        let index = &mut *report.index;
        let said = index.visit_last(session, Kinds::CLAUDE, said, |said| !said.is_empty());
        said.is_ok_and(|(said, _)| !said.is_empty())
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

/// Reads all names, and the messages that hold any of the topic. Also counts
/// all messages, and the sessions that could be read.
fn collect(
    index: &mut Index<'_>,
    sessions: &[&Session],
    topic: &Topic,
) -> (Vec<Title>, Vec<Candidate>, usize, usize) {
    enum Found {
        Title { text: String, is_custom: bool },
        Message(u64, Message, Vec<Spot>),
    }
    let total = AtomicUsize::new(0);
    let wanted = Kinds::TITLE.and(SAID);
    let (found, unreadable) = index.visit(sessions, wanted, |_, line| {
        let Line {
            offset, text: line, ..
        } = line;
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
                (!spots.is_empty()).then_some(Found::Message(offset, message, spots))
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
                Found::Message(offset, message, spots) => candidates.push(Candidate {
                    session,
                    offset,
                    turn: 0,
                    message,
                    spots,
                    fit: 0.0,
                    score: 0.0,
                }),
            }
        }
        titles.push(title);
    }
    let read = sessions.len() - unreadable.len();
    (titles, candidates, total.into_inner(), read)
}

/// Finds out which candidates belong to the same request.
fn find_turns(index: &mut Index<'_>, sessions: &[&Session], candidates: &mut [Candidate]) {
    for of_session in candidates.chunk_by_mut(|a, b| a.session == b.session) {
        let requests = index.offsets(sessions[of_session[0].session], Kinds::USER);
        for candidate in of_session {
            candidate.turn = requests.partition_point(|&offset| offset <= candidate.offset);
        }
    }
}

/// Says how well each candidate fits, from 0 to 1.
///
/// Words close together count most. A question often has words from both sides:
/// some that the user wrote back then, and some that Claude answered. So what
/// an answer lacks counts as well when it is in the request it belongs to.
fn fits(weights: &Weights, candidates: &[Candidate]) -> Vec<f64> {
    let turns = candidates.chunk_by(|a, b| (a.session, a.turn) == (b.session, b.turn));
    let fits = turns.flat_map(|turn| {
        let first = &turn[0];
        let request = (first.message.speaker == Speaker::User).then_some(&first.spots);
        turn.iter().map(move |candidate| {
            let close = weights.heaviest(&candidate.spots, WINDOW).0;
            let alone = weights.share(&candidate.spots);
            let request = request.into_iter().flatten();
            let together = weights.share(candidate.spots.iter().chain(request));
            0.7 * close + 0.3 * alone + FROM_REQUEST * (together - alone)
        })
    });
    fits.collect()
}

/// 1 for a short message, and less for a long one, which has many words by chance.
fn brevity(message: &Message) -> f64 {
    let length = number(message.text.len());
    1.0 / (1.0 + 0.1 * (length / 600.0).log2().max(0.0))
}

/// Takes out what Claude still knows from the session itself.
///
/// Returns how well the best of what Claude said there fits, and all words of
/// the topic in it. What the user said does not count, because that can be the
/// same question.
fn split_off_known(
    index: &mut Index<'_>,
    session: &Session,
    current: usize,
    candidates: &mut Vec<Candidate>,
) -> (f64, Vec<Spot>) {
    let summaries = Include {
        tools: false,
        summaries: true,
    };
    let (compacted, _) = index.visit(&[session], Kinds::SUMMARY, |_, line| {
        let Entry::Message(message) = parse_line(line.text, summaries)? else {
            return None;
        };
        (message.speaker == Speaker::Summary).then_some(message.time)
    });
    let compacted = compacted.into_iter().flatten().max().unwrap_or_default();
    let mut fit = 0.0_f64;
    let mut said = Vec::new();
    candidates.retain(|candidate| {
        let message = &candidate.message;
        let is_known = candidate.session == current && message.time > compacted;
        if is_known && message.speaker == Speaker::Claude {
            fit = fit.max(candidate.fit);
            said.extend(&candidate.spots);
        }
        !is_known
    });
    (fit, said)
}

/// Picks the messages to show from the sorted candidates. Of a request and its
/// answers, which are shown together, the best one is enough.
///
/// The one that fits best is always among them, even where others are ahead of
/// it for being newer or in a session with a fitting name.
fn pick(candidates: &[Candidate]) -> Vec<&Candidate> {
    // The first of several that fit as well, as copies in forked sessions do.
    let best = candidates.iter().rev();
    let best = best.max_by(|a, b| a.fit.total_cmp(&b.fit));
    let mut seen = HashSet::new();
    let mut turns = HashSet::new();
    let mut picked: Vec<&Candidate> = Vec::new();
    for candidate in candidates {
        if picked.len() == SHOWN || candidate.score < WORTH_SHOWING * candidates[0].score {
            break;
        }
        // Resumed and forked sessions repeat messages.
        let is_new = seen.insert(&candidate.message.id) & seen.insert(&candidate.message.text);
        if is_new && turns.insert((candidate.session, candidate.turn)) {
            picked.push(candidate);
        }
    }
    if let Some(best) = best
        && picked.iter().all(|other| other.fit < best.fit)
    {
        let is_same = |other: &&Candidate| (other.session, other.turn) == (best.session, best.turn);
        if let Some(same) = picked.iter().position(is_same) {
            picked[same] = best;
        } else {
            picked.truncate(SHOWN - 1);
            picked.push(best);
        }
    }
    picked
}

/// Takes the others out when the first match is far ahead of all of them, and says
/// how many that were.
fn leave_the_best(shown: &mut Vec<&Candidate>) -> usize {
    let [first, others @ ..] = shown.as_slice() else {
        return 0;
    };
    let is_behind =
        |other: &&Candidate| other.score < FAR_BEHIND * first.score && other.fit < first.fit;
    if !others.iter().all(is_behind) {
        return 0;
    }
    let left_out = others.len();
    shown.truncate(1);
    left_out
}

/// Shares the room between matches. When one is far ahead it gets more than half
/// of it, and when many are alike there is a little of each.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is between two small positive numbers"
)]
fn share_room(shown: &[&Candidate]) -> Vec<usize> {
    let best = shown.first().map_or(1.0, |best| best.score);
    let claims = shown.iter().map(|one| (one.score / best).powi(6));
    let all: f64 = claims.clone().sum();
    let left = ROOM - LEAST_ROOM * number(shown.len());
    let rooms = claims.map(|claim| LEAST_ROOM + left * claim / all);
    rooms.map(|room| room.min(MOST_ROOM) as usize).collect()
}

/// Whether a question is about files or changes, in a few languages.
fn asks_for_files(question: &str) -> bool {
    let stems = "file chang edit modif dosya degis duzenle datei geander fichier archivo cambi \
                 arquivo mudan";
    let question = fold(question);
    let mut stems = stems.split_whitespace();
    stems.any(|stem| word_starts(&question, stem).next().is_some())
}

/// What the user and Claude said.
const SAID: Kinds = Kinds::USER.and(Kinds::CLAUDE);

fn read_message(_: &Session, line: Line<'_>) -> Option<Message> {
    match parse_line(line.text, Include::default())? {
        Entry::Message(message) => Some(message),
        Entry::Title { .. } => None,
    }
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
    /// The end of a session in the period asked for, from the last request on or earlier.
    fn end(&mut self, session: &Session) -> Vec<Message> {
        let scope = self.scope;
        let is_request =
            |message: &Message| message.speaker == Speaker::User && is_in(scope, message);
        let end = self
            .index
            .visit_last(session, SAID, read_message, |messages| {
                messages.iter().any(is_request)
            });
        let mut messages = end.map_or_else(|_| Vec::new(), |(messages, _)| messages);
        messages.retain(|message| is_in(scope, message));
        messages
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
            let conversation = self.end(session);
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
                let text = excerpt(&clean(&message.text), 0, 500);
                self.write_message(session, message, &text);
            }
        }
        if listed > 0 {
            self.out.push('\n');
        }
        first
    }

    /// What came of a message: the last answer to its request, then the next
    /// request and the last answer to that. The first two of these are enough.
    ///
    /// Most of what Claude says is about what it does next, and passed over.
    fn outcome(&mut self, session: &Session, offset: u64) -> Vec<Message> {
        let requests = self.index.offsets(session, Kinds::USER);
        let answers = self.index.offsets(session, Kinds::CLAUDE);
        let mut next = requests.iter().skip_while(|&&request| request <= offset);
        let (request, end) = (next.next().copied(), next.next().copied());
        let last_answer = |from: u64, end: Option<u64>| {
            let mut answers = answers.iter().rev().copied();
            let answer = answers.find(|&answer| end.is_none_or(|end| answer < end));
            answer.filter(|&answer| answer > from)
        };
        let outcome = [
            last_answer(offset, request),
            request,
            request.and_then(|request| last_answer(request, end)),
        ];
        let outcome = outcome.into_iter().flatten().take(2);
        let messages =
            outcome.filter_map(|at| self.index.at_or_before(session, SAID, at, read_message));
        messages
            .filter(|message| is_in(self.scope, message))
            .collect()
    }

    /// Shows messages by session, the best ones with what came of them.
    ///
    /// `middle` finds where a text is about the topic. Returns the session and
    /// the request that the best message belongs to.
    fn write_matches(
        &mut self,
        shown: &[&Candidate],
        middle: impl Fn(&str) -> usize,
    ) -> Option<(usize, String)> {
        let mut request = None;
        let rooms = share_room(shown);
        let mut done = HashSet::new();
        for first in shown {
            if !done.insert(first.session) {
                continue;
            }
            let session = self.sessions[first.session];
            let label = session.label(first.message.cwd.as_deref());
            let _ = writeln!(self.out, "{label}{}", self.titles[first.session].quoted());
            let here = shown.iter().enumerate();
            for (rank, candidate) in here.filter(|(_, other)| other.session == first.session) {
                let message = &candidate.message;
                let at = original_offset(&message.text, middle(&message.text));
                let room = rooms[rank];
                let has_outcome = room >= ROOM_FOR_OUTCOME;
                let length = if has_outcome { room * 3 / 5 } else { room };
                let text = surroundings(&message.text, at, length);
                let offset = candidate.offset;
                let asked = self
                    .index
                    .at_or_before(session, Kinds::USER, offset, read_message);
                let asked = asked.filter(|asked| asked.id != message.id);
                let text = match &asked {
                    Some(asked) if is_in(self.scope, asked) => {
                        format!(
                            "(asked: {})\n    {text}",
                            excerpt(&clean(&asked.text), 0, 150)
                        )
                    }
                    _ => text,
                };
                self.write_message(session, message, &text);

                // What was changed in a period can have been asked for before it.
                if rank == 0 {
                    let asked = asked.as_ref().unwrap_or(message);
                    request = Some((candidate.session, asked.id.clone()));
                }
                if has_outcome {
                    for next in self.outcome(session, offset) {
                        let text = excerpt(&clean(&next.text), 0, room / 5);
                        let _ = writeln!(self.out, "      then {}: {text}", next.speaker.label());
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(turn: usize, score: f64, fit: f64) -> Candidate {
        let message = Message {
            id: format!("turn {turn}, score {score}, fit {fit}"),
            time: String::new(),
            cwd: None,
            speaker: Speaker::Claude,
            text: format!("{turn} {score} {fit}"),
        };
        Candidate {
            session: 0,
            offset: 0,
            turn,
            message,
            spots: Vec::new(),
            fit,
            score,
        }
    }

    #[test]
    fn there_is_never_more_room_than_there_should_be() {
        let share = |scores: &[f64]| {
            let candidates = scores.iter().map(|&score| candidate(0, score, score));
            let candidates: Vec<Candidate> = candidates.collect();
            share_room(&candidates.iter().collect::<Vec<_>>())
        };
        assert_eq!(share(&[]), [0; 0]);
        assert_eq!(share(&[0.7]), [3000]);
        assert_eq!(share(&[0.7; 10]), [550; 10]);
        let two_ahead = share(&[1.0, 1.0, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5]);
        assert!(two_ahead.iter().sum::<usize>() <= 5500, "{two_ahead:?}");
        assert!(two_ahead[1] > 1800 && two_ahead[2] >= 160, "{two_ahead:?}");
    }

    #[test]
    fn an_exchange_is_shown_once_by_the_message_that_fits_best() {
        let ids = |picked: &[&Candidate]| -> Vec<String> {
            let ids = picked.iter().map(|one| one.message.id.clone());
            ids.collect()
        };
        // Its request is ahead for some other reason.
        let candidates = [
            candidate(1, 1.0, 0.5),
            candidate(1, 0.9, 0.8),
            candidate(2, 0.8, 0.6),
        ];
        let expected = ["turn 1, score 0.9, fit 0.8", "turn 2, score 0.8, fit 0.6"];
        assert_eq!(ids(&pick(&candidates)), expected);
        // The one that fits best is shown even when ten others are ahead of it.
        let mut candidates: Vec<Candidate> = (0..12).map(|n| candidate(n, 1.0, 0.5)).collect();
        candidates.push(candidate(12, 0.1, 0.9));
        let picked = pick(&candidates);
        assert_eq!(picked.len(), SHOWN);
        assert_eq!(picked[SHOWN - 1].turn, 12);
    }
}
