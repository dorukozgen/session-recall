//! Remembers where the useful lines of a transcript are.
//!
//! Of a history of gigabytes only a few megabytes are conversation, and
//! transcripts only grow. So each line is looked at once, and from then on the
//! ones that matter are read straight from their place. The index holds those
//! places, which are numbers, and no text from any session.
//!
//! It is never trusted blindly. A transcript that is not the one that was
//! looked at is looked at again, and a line is only used when it still begins
//! and ends where the index says.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::Deserialize;
use sonic_rs::LazyValue;

use crate::changes::parse_changes;
use crate::lines::{CHUNK, Line, for_each_line, scan};
use crate::store::{Session, Store};
use crate::transcript::{Entry, Include, Speaker, parse_line};

/// Begins every index file.
const MAGIC: &[u8; 8] = b"srindex1";
/// The index is written again once this much more has been looked at. Looking
/// at less than this again takes no longer than writing would.
const WORTH_SAVING: u64 = 1024 * 1024;
/// How many of the last messages are in an outline. More than one, because what
/// was typed while Claude was working is stored later than it was said.
const OUTLINED: usize = 4;
/// A part of a line is left out from this size on.
const WORTH_SKIPPING: usize = 4096;
/// Transcripts are told apart by samples of this many bytes: some spread over all
/// of it, which are the whole text of a small one, and one at the end.
const SAMPLE: usize = 4096;
const SAMPLES: u64 = 16;
/// With more than this to look at, a hook does not wait for it. A slow disk
/// needs seconds for as much.
const WORTH_WAITING: u64 = 500_000_000;
/// The ending of a file that is there while the index is made in the background,
/// and how long that is believed.
const WARMING: &str = "warming";
const LONGEST_WARMING: Duration = Duration::from_secs(600);
/// Fewer tasks than this are done one after the other. Starting the threads for
/// more takes longer than reading a few lines.
const FEW: usize = 4;
/// How much one task reads.
const BATCH: u64 = 1024 * 1024;

/// What a line holds. It can be more than one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kinds(u8);

impl Kinds {
    const NONE: Self = Self(0);
    pub(crate) const USER: Self = Self(1);
    pub(crate) const CLAUDE: Self = Self(1 << 1);
    pub(crate) const SUMMARY: Self = Self(1 << 2);
    pub(crate) const TOOL: Self = Self(1 << 3);
    pub(crate) const CHANGE: Self = Self(1 << 4);
    const CHOSEN_TITLE: Self = Self(1 << 5);
    const GENERATED_TITLE: Self = Self(1 << 6);
    pub(crate) const TITLE: Self = Self::CHOSEN_TITLE.and(Self::GENERATED_TITLE);

    pub(crate) const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    const fn overlaps(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

/// Where a line is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    offset: u64,
    length: u64,
    kinds: Kinds,
    /// A long part of the line that is only needed to see what changed.
    spare: Range<u64>,
    is_finished: bool,
}

/// Places in the order of the file, each written as the distance from the one before.
#[derive(Debug, Default)]
struct Track {
    bytes: Bytes,
    end: u64,
}

/// The bytes of a track. Most stay as they were saved, so they are not copied.
#[derive(Debug)]
enum Bytes {
    Saved(Arc<Vec<u8>>, Range<usize>),
    New(Vec<u8>),
}

impl Default for Bytes {
    fn default() -> Self {
        Self::New(Vec::new())
    }
}

impl Bytes {
    fn get(&self) -> &[u8] {
        match self {
            Self::Saved(all, range) => &all[range.clone()],
            Self::New(bytes) => bytes,
        }
    }

    fn to_mut(&mut self) -> &mut Vec<u8> {
        if let Self::Saved(..) = self {
            *self = Self::New(self.get().to_vec());
        }
        match self {
            Self::New(bytes) => bytes,
            Self::Saved(..) => unreachable!("it was just replaced"),
        }
    }
}

/// What is known about one transcript.
#[derive(Debug, Default)]
struct Record {
    length: u64,
    modified: u64,
    /// Up to here every line has been looked at.
    looked_at: u64,
    fingerprint: u64,
    /// The latest title the user chose, and the latest generated one.
    titles: [Track; 2],
    messages: Track,
    /// Apart from the rest, because these are many and seldom needed.
    tools: Track,
    /// A last line that may still be in the making. It is not kept.
    unfinished: Option<Place>,
}

/// An index as it was saved, before it is known which sessions there are now.
pub(crate) struct Saved {
    file: Option<PathBuf>,
    records: HashMap<String, Record>,
}

impl Saved {
    pub(crate) fn load(projects: &Path) -> Self {
        Self::load_from(default_file(projects))
    }

    fn load_from(file: Option<PathBuf>) -> Self {
        // An index that is missing, damaged or unreadable is simply made again.
        let records = file
            .as_deref()
            .and_then(|file| decode(fs::read(file).ok()?))
            .unwrap_or_default();
        Self { file, records }
    }
}

/// The places of all transcripts that have been looked at.
#[derive(Debug)]
pub(crate) struct Index<'a> {
    pub store: &'a Store,
    /// Where the index is kept. Without a file it is made anew every time.
    file: Option<PathBuf>,
    records: HashMap<String, Record>,
    /// Transcripts are looked at in pieces of this many bytes, several at a time.
    piece: u64,
    /// Whether there are records of sessions that have been deleted.
    is_outdated: bool,
    /// How many bytes were looked at by this process, and how many when it last saved.
    looked_at: u64,
    saved: u64,
}

impl<'a> Index<'a> {
    pub(crate) fn new(store: &'a Store, saved: Saved) -> Self {
        let Saved { file, records } = saved;
        let sessions = keys_of(store);
        let is_outdated = records
            .keys()
            .any(|key| !sessions.contains(session_of(key)));
        Self {
            store,
            file,
            records,
            is_outdated,
            piece: CHUNK,
            looked_at: 0,
            saved: 0,
        }
    }

    /// Calls `visit` on the lines of the given sessions that hold something wanted.
    ///
    /// Returns what it collected for each session, in file order, and the
    /// sessions that could not be read. Lines that hold something else can be
    /// among them, so `visit` has to check. Of the titles only the latest of
    /// each kind are visited.
    pub(crate) fn visit<'s, T, F>(
        &mut self,
        sessions: &[&'s Session],
        wanted: Kinds,
        visit: F,
    ) -> (Vec<Vec<T>>, Vec<&'s Session>)
    where
        T: Send,
        F: Fn(&Session, Line<'_>) -> Option<T> + Sync,
    {
        self.visit_places(sessions, |record| record.places(wanted), visit)
    }

    /// Calls `visit` on the few lines that tell what a session is: its titles,
    /// the first request, the last answer and the last messages. Otherwise like
    /// [`Self::visit`].
    pub(crate) fn visit_outlines<'s, T, F>(
        &mut self,
        sessions: &[&'s Session],
        visit: F,
    ) -> (Vec<Vec<T>>, Vec<&'s Session>)
    where
        T: Send,
        F: Fn(&Session, Line<'_>) -> Option<T> + Sync,
    {
        self.visit_places(sessions, Record::outline, visit)
    }

    /// Calls `visit` on the last lines of a session that hold something wanted,
    /// on more and more of them until it is enough.
    ///
    /// Returns what it collected, in file order, and whether there is no more.
    pub(crate) fn visit_last<T: Send>(
        &mut self,
        session: &Session,
        wanted: Kinds,
        visit: impl Fn(&Session, Line<'_>) -> Option<T> + Sync,
        is_enough: impl Fn(&[T]) -> bool,
    ) -> io::Result<(Vec<T>, bool)> {
        if let Some(places) = self.places(session, wanted) {
            let mut number = 32;
            loop {
                let start = places.len().saturating_sub(number);
                let Some(found) = read_places(session, &places[start..], &visit) else {
                    break;
                };
                if start == 0 || is_enough(&found) {
                    return Ok((found, start == 0));
                }
                number *= 4;
            }
        }
        // Where a line was not where it should be, the transcript is read in full.
        self.records.remove(&self.key(session));
        let (mut found, unreadable) = scan(&[session], visit);
        match (found.pop(), unreadable.is_empty()) {
            (Some(found), true) => Ok((found, true)),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// Where the lines of a session are that hold something wanted.
    pub(crate) fn offsets(&mut self, session: &Session, wanted: Kinds) -> Vec<u64> {
        let places = self.places(session, wanted).unwrap_or_default();
        places.into_iter().map(|place| place.offset).collect()
    }

    /// Reads the last line up to and including the one at `offset` that holds
    /// something wanted. Nothing else of the session is read, however long it is.
    pub(crate) fn at_or_before<T: Send>(
        &mut self,
        session: &Session,
        wanted: Kinds,
        offset: u64,
        visit: impl Fn(&Session, Line<'_>) -> Option<T> + Sync,
    ) -> Option<T> {
        let places = self.places(session, wanted)?;
        let next = places.partition_point(|place| place.offset <= offset);
        read_places(session, &places[next.saturating_sub(1)..next], visit)?.pop()
    }

    fn places(&mut self, session: &Session, wanted: Kinds) -> Option<Vec<Place>> {
        let record = self.look_at_what_is_new(&[session]).pop().flatten();
        let places = record.as_ref().and_then(|record| record.places(wanted));
        self.keep(&[session], vec![record]);
        places
    }

    fn visit_places<'s, T, F>(
        &mut self,
        sessions: &[&'s Session],
        choose: impl Fn(&Record) -> Option<Vec<Place>> + Sync,
        visit: F,
    ) -> (Vec<Vec<T>>, Vec<&'s Session>)
    where
        T: Send,
        F: Fn(&Session, Line<'_>) -> Option<T> + Sync,
    {
        let mut records = self.look_at_what_is_new(sessions);

        let places = map(&records, records.len() < FEW, |record| {
            record.as_ref().and_then(&choose)
        });
        // A batch without places stands for a session the index cannot help with.
        let batches: Vec<(usize, Option<Vec<Place>>)> = places
            .into_iter()
            .enumerate()
            .flat_map(|(index, places)| {
                let batches = match places {
                    Some(places) => in_batches(places).into_iter().map(Some).collect(),
                    None => vec![None],
                };
                batches.into_iter().map(move |batch| (index, batch))
            })
            .collect();
        let is_little = batches.len() < FEW;
        let read: Vec<(usize, Option<Vec<T>>)> = map(batches, is_little, |(index, places)| {
            let read = places.and_then(|places| read_places(sessions[index], &places, &visit));
            (index, read)
        });

        let mut found: Vec<Option<Vec<T>>> = sessions.iter().map(|_| Some(Vec::new())).collect();
        for (index, read) in read {
            match (&mut found[index], read) {
                (Some(found), Some(read)) => found.extend(read),
                (found, _) => *found = None,
            }
        }

        // Where a line was not where it should be, the transcript is read in full.
        let missing: Vec<usize> = (0..found.len())
            .filter(|&index| found[index].is_none())
            .collect();
        let again: Vec<&Session> = missing.iter().map(|&index| sessions[index]).collect();
        let (again, unreadable) = scan(&again, visit);
        for (index, again) in missing.into_iter().zip(again) {
            found[index] = Some(again);
            records[index] = None;
        }
        self.keep(sessions, records);
        (found.into_iter().flatten().collect(), unreadable)
    }

    /// Brings the records of the given sessions up to date and takes them out.
    ///
    /// There is none for a session that cannot be read.
    fn look_at_what_is_new(&mut self, sessions: &[&Session]) -> Vec<Option<Record>> {
        let known: Vec<Record> = sessions
            .iter()
            .map(|session| self.records.remove(&self.key(session)).unwrap_or_default())
            .collect();
        let is_little = sessions.len() < FEW;
        let known: Vec<_> = sessions.iter().zip(known).collect();
        let mut records: Vec<Option<(Record, Range<u64>)>> =
            map(known, is_little, |(session, record)| {
                record.resume(session).ok()
            });

        let pieces: Vec<(usize, Range<u64>)> = records
            .iter()
            .enumerate()
            .flat_map(|(index, record)| {
                let new = record.as_ref().map_or(0..0, |(_, new)| new.clone());
                let piece = self.piece;
                self.looked_at += new.end - new.start;
                (0..(new.end - new.start).div_ceil(piece)).map(move |n| {
                    let start = new.start + n * piece;
                    (index, start..(start + piece).min(new.end))
                })
            })
            .collect();
        let bytes: u64 = pieces
            .iter()
            .map(|(_, range)| range.end - range.start)
            .sum();
        let pieces: Vec<(usize, io::Result<Piece>)> =
            map(pieces, bytes < BATCH, |(index, range)| {
                (index, look_at_lines(&sessions[index].path, range))
            });
        for (index, piece) in pieces {
            match (&mut records[index], piece) {
                (Some((record, _)), Ok(piece)) => record.add(piece),
                (record, _) => *record = None,
            }
        }
        let records: Vec<_> = sessions.iter().zip(records).collect();
        map(records, is_little, |(session, record)| {
            let (mut record, new) = record?;
            if !new.is_empty() {
                record.fingerprint = fingerprint(&session.path, record.looked_at).ok()?;
            }
            Some(record)
        })
    }

    /// Tells whether so much is new that looking at it would keep someone waiting.
    /// If so, that begins in the background.
    pub(crate) fn is_behind(&self, sessions: &[&Session]) -> bool {
        // Without a file, nothing would be gained by it.
        let is_behind = self.file.is_some() && self.new_bytes(sessions) > WORTH_WAITING;
        if is_behind {
            self.catch_up(sessions);
        }
        is_behind
    }

    /// Has what is new looked at in the background, when that is worth it.
    pub(crate) fn catch_up(&self, sessions: &[&Session]) {
        if let Some(file) = &self.file
            && self.new_bytes(sessions) >= WORTH_SAVING
        {
            // If this does not work, the next command does the same and takes longer.
            let _ = warm_in_background(file);
        }
    }

    /// About how much of the given sessions has not been looked at yet.
    fn new_bytes(&self, sessions: &[&Session]) -> u64 {
        let new = sessions.iter().map(|session| {
            let known = self.records.get(&self.key(session));
            session
                .len
                .saturating_sub(known.map_or(0, |record| record.looked_at))
        });
        new.sum()
    }

    /// Puts records back, and writes the index when that is worth it.
    fn keep(&mut self, sessions: &[&Session], records: Vec<Option<Record>>) {
        for (session, record) in sessions.iter().zip(records) {
            if let Some(record) = record {
                self.records.insert(self.key(session), record);
            }
        }
        if self.is_outdated || self.looked_at - self.saved >= WORTH_SAVING {
            self.is_outdated = false;
            self.saved = self.looked_at;
            // Without a saved index the next command is slower, and just as right.
            let _ = self.save();
        }
    }

    fn save(&mut self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        // Sessions that Claude Code has deleted are forgotten here as well.
        let sessions = keys_of(self.store);
        self.records
            .retain(|key, _| sessions.contains(session_of(key)));

        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // Moved into place in one step: whoever reads it meanwhile sees the old one.
        let draft = file.with_extension(format!("{}.tmp", std::process::id()));
        let written = private_file()
            .create(true)
            .truncate(true)
            .open(&draft)
            .and_then(|mut file| file.write_all(&encode(&self.records)))
            .and_then(|()| fs::rename(&draft, file));
        if written.is_err() {
            let _ = fs::remove_file(&draft);
        }
        written
    }

    /// The path of a transcript below the folder of all projects.
    fn key(&self, session: &Session) -> String {
        let path = session.path.strip_prefix(&self.store.projects);
        let parts: Vec<_> = path
            .unwrap_or(&session.path)
            .iter()
            .map(|part| part.to_string_lossy())
            .collect();
        parts.join("/")
    }
}

/// Runs `warm` in a process of its own, unless one is at it already.
fn warm_in_background(file: &Path) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mark = file.with_extension(WARMING);
    let begun = fs::metadata(&mark).and_then(|mark| mark.modified());
    let is_old = |begun: SystemTime| begun.elapsed().is_ok_and(|age| age >= LONGEST_WARMING);
    if begun.is_ok_and(is_old) {
        fs::remove_file(&mark)?;
    }
    // Of several processes only one can make it.
    if let Err(error) = private_file().create_new(true).open(&mark) {
        let is_begun = error.kind() == io::ErrorKind::AlreadyExists;
        return if is_begun { Ok(()) } else { Err(error) };
    }
    let warm = Command::new(std::env::current_exe()?)
        .arg("warm")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if warm.is_err() {
        fs::remove_file(&mark)?;
    }
    warm.map(drop)
}

/// Looks at every transcript, so that the next command finds the index ready.
pub(crate) fn warm(index: &mut Index<'_>) -> String {
    let store = index.store;
    let subagents: Vec<Session> = store.sessions.iter().flat_map(Session::subagents).collect();
    let all: Vec<&Session> = store.sessions.iter().chain(&subagents).collect();
    let (_, unreadable) = index.visit(&all, Kinds::NONE, |_, _| None::<()>);
    if let Some(file) = &index.file {
        let _ = fs::remove_file(file.with_extension(WARMING));
    }
    format!("{} transcripts are ready\n", all.len() - unreadable.len())
}

/// Does something with every item, at the same time unless it is little to do.
fn map<I, R>(
    items: I,
    is_little: bool,
    work: impl Fn(<I as IntoIterator>::Item) -> R + Sync + Send,
) -> Vec<R>
where
    I: IntoIterator + IntoParallelIterator<Item = <I as IntoIterator>::Item>,
    R: Send,
{
    if is_little {
        items.into_iter().map(work).collect()
    } else {
        items.into_par_iter().map(work).collect()
    }
}

/// How the records name the sessions there are.
fn keys_of(store: &Store) -> HashSet<String> {
    let sessions = store.sessions.iter();
    sessions
        .map(|session| format!("{}/{}", session.project, session.id))
        .collect()
}

/// The session a transcript belongs to, which for a subagent is the one that started it.
fn session_of(key: &str) -> &str {
    match key.match_indices('/').nth(1) {
        Some((end, _)) => &key[..end],
        None => key.strip_suffix(".jsonl").unwrap_or(key),
    }
}

fn default_file(projects: &Path) -> Option<PathBuf> {
    let is_set = |value: &std::ffi::OsString| !value.is_empty();
    if std::env::var_os("SESSION_RECALL_NO_INDEX").is_some_and(|value| is_set(&value)) {
        return None;
    }
    // The launcher keeps the program in the same place.
    let cache = match std::env::var_os("XDG_CACHE_HOME").filter(is_set) {
        Some(cache) => PathBuf::from(cache),
        None => std::env::home_dir()?.join(".cache"),
    };
    // What a line holds is decided by the program, so each version has an index of its own.
    let folder = cache.join("session-recall").join(env!("CARGO_PKG_VERSION"));
    let projects = checksum(projects.as_os_str().as_encoded_bytes());
    Some(folder.join(format!("index-{projects:016x}")))
}

impl Record {
    /// Finds out what has to be looked at: nothing, what was added, or everything.
    fn resume(mut self, session: &Session) -> io::Result<(Self, Range<u64>)> {
        let modified = session.modified.duration_since(UNIX_EPOCH);
        let modified = modified.map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(0));
        let is_unchanged = self.length == session.len && self.modified == modified;
        if !(is_unchanged && self.looked_at == session.len) {
            let is_same_text = (1..=session.len).contains(&self.looked_at)
                && fingerprint(&session.path, self.looked_at)? == self.fingerprint;
            if !is_same_text {
                self = Self::default();
            }
            self.length = session.len;
            self.modified = modified;
        }
        let new = self.looked_at..session.len.max(self.looked_at);
        Ok((self, new))
    }

    fn add(&mut self, piece: Piece) {
        for place in piece.places {
            if place.kinds.overlaps(Kinds::CHOSEN_TITLE) {
                self.titles[0] = Track::with(&place);
            } else if place.kinds.overlaps(Kinds::GENERATED_TITLE) {
                self.titles[1] = Track::with(&place);
            }
            if place.kinds.overlaps(Kinds::TOOL) {
                self.tools.push(&Place {
                    kinds: Kinds::TOOL,
                    ..place.clone()
                });
            }
            let kinds = place.kinds.without(Kinds::TOOL.and(Kinds::TITLE));
            if kinds != Kinds::NONE {
                self.messages.push(&Place {
                    kinds,
                    spare: 0..0,
                    ..place
                });
            }
        }
        self.looked_at = self.looked_at.max(piece.end);
        // It begins in one piece and can go on through others, which then have none.
        self.unfinished = piece.unfinished.or(self.unfinished.take());
    }

    /// Returns the places that tell what a session is, or `None` when the record is damaged.
    fn outline(&self) -> Option<Vec<Place>> {
        let mut places = self.places(Kinds::TITLE.and(Kinds::USER).and(Kinds::CLAUDE))?;
        let is_title = |place: &Place| place.kinds.overlaps(Kinds::TITLE);
        let mut left = places.iter().filter(|place| !is_title(place)).count();
        // More messages than that can have been typed while Claude was working.
        let is_answer = |place: &&Place| place.kinds.overlaps(Kinds::CLAUDE);
        let last_answer = places.iter().rfind(is_answer).map(|place| place.offset);
        let mut has_request = false;
        places.retain(|place| {
            if is_title(place) {
                return true;
            }
            left -= 1;
            let is_first_request = !has_request && place.kinds.overlaps(Kinds::USER);
            has_request |= is_first_request;
            is_first_request || left < OUTLINED || Some(place.offset) == last_answer
        });
        Some(places)
    }

    /// Returns the places that hold something wanted, or `None` when the record is damaged.
    fn places(&self, wanted: Kinds) -> Option<Vec<Place>> {
        let mut places: Vec<Place> = self.unfinished.iter().cloned().collect();
        if wanted.overlaps(Kinds::TITLE) {
            places.extend(self.titles[0].places()?);
            places.extend(self.titles[1].places()?);
        }
        if wanted.without(Kinds::TITLE.and(Kinds::TOOL)) != Kinds::NONE {
            places.extend(self.messages.places()?);
        }
        if wanted.overlaps(Kinds::TOOL) {
            places.extend(self.tools.places()?);
        }
        places.retain(|place| place.kinds.overlaps(wanted));
        places.sort_by_key(|place| place.offset);
        // A line that is in two tracks is read once, and in full if either needs that.
        places.dedup_by(|later, earlier| {
            let is_same = later.offset == earlier.offset;
            if is_same && later.spare.is_empty() {
                earlier.spare = 0..0;
            }
            is_same
        });
        Some(places)
    }
}

/// What looking at a piece of a transcript gave.
struct Piece {
    places: Vec<Place>,
    /// Where the last finished line ends.
    end: u64,
    unfinished: Option<Place>,
}

fn look_at_lines(path: &Path, range: Range<u64>) -> io::Result<Piece> {
    let mut piece = Piece {
        places: Vec::new(),
        end: 0,
        unfinished: None,
    };
    for_each_line(path, range.start, range.end, |line| {
        let place = look_at(&line);
        if line.is_finished {
            piece.places.extend(place);
            piece.end = line.offset + line.length + 1;
        } else {
            piece.unfinished = place.map(|place| Place {
                spare: 0..0,
                ..place
            });
        }
    })?;
    Ok(piece)
}

const EVERYTHING: Include = Include {
    tools: true,
    summaries: true,
};

/// Decides what a line holds, with the same code that later reads it.
fn look_at(line: &Line<'_>) -> Option<Place> {
    let entry = parse_line(line.text, EVERYTHING);
    let mut kinds = match &entry {
        Some(Entry::Title {
            is_custom: true, ..
        }) => Kinds::CHOSEN_TITLE,
        Some(Entry::Title { .. }) => Kinds::GENERATED_TITLE,
        Some(Entry::Message(message)) => match message.speaker {
            Speaker::User => Kinds::USER,
            Speaker::Claude => Kinds::CLAUDE,
            Speaker::Tool => Kinds::TOOL,
            Speaker::Summary => Kinds::SUMMARY,
        },
        None => Kinds::NONE,
    };
    if parse_changes(line.text).is_some() {
        kinds = kinds.and(Kinds::CHANGE);
    }
    if kinds == Kinds::NONE {
        return None;
    }
    let spare = if kinds.overlaps(Kinds::TOOL) {
        spare_part(line.text, entry.as_ref()).unwrap_or_default()
    } else {
        0..0
    };
    Some(Place {
        offset: line.offset,
        length: line.length,
        kinds,
        spare: spare.start as u64..spare.end as u64,
        is_finished: line.is_finished,
    })
}

/// Finds the stored result of a tool, which repeats the message and is often far longer.
fn spare_part(line: &[u8], entry: Option<&Entry>) -> Option<Range<usize>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Row<'a> {
        #[serde(borrow)]
        tool_use_result: LazyValue<'a>,
    }
    let row: Row<'_> = sonic_rs::from_slice(line).ok()?;
    let value = row.tool_use_result.as_raw_str();
    let start = value.as_ptr().addr().checked_sub(line.as_ptr().addr())?;
    let end = start.checked_add(value.len())?;
    let start = line
        .get(..start)?
        .strip_suffix(b",\"toolUseResult\":")?
        .len();
    if end - start < WORTH_SKIPPING {
        return None;
    }
    // Only when the line says exactly the same without it.
    let rest = [&line[..start], line.get(end..)?].concat();
    (parse_line(&rest, EVERYTHING).as_ref() == entry).then_some(start..end)
}

fn in_batches(places: Vec<Place>) -> Vec<Vec<Place>> {
    let mut batches: Vec<Vec<Place>> = Vec::new();
    let mut size = BATCH;
    for place in places {
        if size >= BATCH {
            batches.push(Vec::new());
            size = 0;
        }
        // Getting to a line takes about as long as reading a page.
        size += 4096 + place.length - (place.spare.end - place.spare.start);
        if let Some(batch) = batches.last_mut() {
            batch.push(place);
        }
    }
    batches
}

/// Visits the lines at the given places, or returns `None` when one is not there.
fn read_places<T>(
    session: &Session,
    places: &[Place],
    visit: impl Fn(&Session, Line<'_>) -> Option<T>,
) -> Option<Vec<T>> {
    let file = File::open(&session.path).ok()?;
    let length = file.metadata().ok()?.len();
    let mut buffer = Vec::new();
    let mut found = Vec::new();
    for place in places {
        let line = Line {
            offset: place.offset,
            length: place.length,
            is_finished: place.is_finished,
            text: read_place(&file, length, place, &mut buffer)?,
        };
        found.extend(visit(session, line));
    }
    Some(found)
}

fn read_place<'b>(
    file: &File,
    file_length: u64,
    place: &Place,
    buffer: &'b mut Vec<u8>,
) -> Option<&'b [u8]> {
    // The line ends on both sides are read as well, to see that they are there.
    let is_first = place.offset == 0;
    let start = place.offset - u64::from(!is_first);
    let end = place.offset + place.length + u64::from(place.is_finished);
    let parts = if place.spare.is_empty() {
        [start..end, end..end]
    } else {
        let spare = place.offset + place.spare.start..place.offset + place.spare.end;
        [start..spare.start, spare.end..end]
    };
    if end > file_length {
        return None;
    }
    let first = usize::try_from(parts[0].end - parts[0].start).ok()?;
    let total = first + usize::try_from(parts[1].end - parts[1].start).ok()?;
    if buffer.len() < total {
        buffer.resize(total, 0);
    }
    let line = &mut buffer[..total];
    read_exact_at(file, &mut line[..first], parts[0].start).ok()?;
    read_exact_at(file, &mut line[first..], parts[1].start).ok()?;

    let mut line = &*line;
    if !is_first {
        line = line.strip_prefix(b"\n")?;
    }
    if place.is_finished {
        line = line.strip_suffix(b"\n")?;
    }
    Some(line.trim_ascii_end())
}

#[cfg(unix)]
fn read_exact_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buffer, offset)
}

#[cfg(windows)]
fn read_exact_at(file: &File, mut buffer: &mut [u8], mut offset: u64) -> io::Result<()> {
    while !buffer.is_empty() {
        let read = std::os::windows::fs::FileExt::seek_read(file, buffer, offset)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buffer = &mut buffer[read..];
        offset += read as u64;
    }
    Ok(())
}

/// A number that stands for the text before `end`.
fn fingerprint(path: &Path, end: u64) -> io::Result<u64> {
    let file = File::open(path)?;
    let spread = (0..SAMPLES).map(|n| end / SAMPLES * n);
    let mut samples = Vec::new();
    let mut buffer = [0; SAMPLE];
    for start in spread.chain([end.saturating_sub(SAMPLE as u64)]) {
        let length =
            usize::try_from(end - start).map_or(buffer.len(), |left| left.min(buffer.len()));
        read_exact_at(&file, &mut buffer[..length], start)?;
        samples.extend_from_slice(&buffer[..length]);
    }
    Ok(checksum(&samples))
}

/// Only has to notice accidents, not attacks.
fn checksum(bytes: &[u8]) -> u64 {
    let mix =
        |hash: u64, word: u64| (hash.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    let (words, rest) = bytes.as_chunks::<8>();
    let hash = words.iter().fold(bytes.len() as u64, |hash, word| {
        mix(hash, u64::from_le_bytes(*word))
    });
    rest.iter().fold(hash, |hash, &byte| mix(hash, byte.into()))
}

/// The index names projects, which are nobody else's business.
fn private_file() -> fs::OpenOptions {
    let mut options = File::options();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

impl Track {
    /// Marks places with a spare part. No kind of line uses this bit.
    const HAS_SPARE: u8 = 1 << 7;

    fn with(place: &Place) -> Self {
        let mut track = Self::default();
        track.push(place);
        track
    }

    fn push(&mut self, place: &Place) {
        let bytes = self.bytes.to_mut();
        write_number(bytes, place.offset - self.end);
        write_number(bytes, place.length);
        if place.spare.is_empty() {
            bytes.push(place.kinds.0);
        } else {
            bytes.push(place.kinds.0 | Self::HAS_SPARE);
            write_number(bytes, place.spare.start);
            write_number(bytes, place.spare.end - place.spare.start);
        }
        self.end = place.offset + place.length;
    }

    fn places(&self) -> Option<Vec<Place>> {
        let mut reader = Reader(self.bytes.get());
        let mut places = Vec::new();
        let mut end = 0_u64;
        while !reader.0.is_empty() {
            let offset = end.checked_add(reader.number()?)?;
            let length = reader.number()?;
            end = offset.checked_add(length)?;
            let kinds = reader.bytes(1)?[0];
            let spare = if kinds & Self::HAS_SPARE == 0 {
                0..0
            } else {
                let start = reader.number()?;
                start..start.checked_add(reader.number()?)?
            };
            if spare.end > length {
                return None;
            }
            places.push(Place {
                offset,
                length,
                kinds: Kinds(kinds & !Self::HAS_SPARE),
                spare,
                is_finished: true,
            });
        }
        Some(places)
    }
}

fn encode(records: &HashMap<String, Record>) -> Vec<u8> {
    let mut body = Vec::new();
    write_number(&mut body, records.len() as u64);
    for (key, record) in records {
        write_bytes(&mut body, key.as_bytes());
        write_number(&mut body, record.length);
        write_number(&mut body, record.modified);
        write_number(&mut body, record.looked_at);
        write_number(&mut body, record.fingerprint);
        for track in record
            .titles
            .iter()
            .chain([&record.messages, &record.tools])
        {
            write_number(&mut body, track.end);
            write_bytes(&mut body, track.bytes.get());
        }
    }
    [MAGIC.as_slice(), &checksum(&body).to_le_bytes(), &body].concat()
}

fn decode(bytes: Vec<u8>) -> Option<HashMap<String, Record>> {
    let (sum, body) = bytes.strip_prefix(MAGIC)?.split_first_chunk::<8>()?;
    if checksum(body) != u64::from_le_bytes(*sum) {
        return None;
    }
    let start = bytes.len() - body.len();
    let bytes = Arc::new(bytes);
    let mut reader = Reader(&bytes[start..]);
    let track = |reader: &mut Reader<'_>| {
        let end = reader.number()?;
        let length = reader.counted_bytes()?.len();
        let after = bytes.len() - reader.0.len();
        let bytes = Bytes::Saved(Arc::clone(&bytes), after - length..after);
        Some(Track { bytes, end })
    };
    let mut records = HashMap::new();
    for _ in 0..reader.number()? {
        let key = String::from_utf8(reader.counted_bytes()?.to_vec()).ok()?;
        let record = Record {
            length: reader.number()?,
            modified: reader.number()?,
            looked_at: reader.number()?,
            fingerprint: reader.number()?,
            titles: [track(&mut reader)?, track(&mut reader)?],
            messages: track(&mut reader)?,
            tools: track(&mut reader)?,
            unfinished: None,
        };
        records.insert(key, record);
    }
    Some(records)
}

/// Writes a number in as few bytes as it needs, seven bits in each.
fn write_number(bytes: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        bytes.push(number.to_le_bytes()[0] | 0x80);
        number >>= 7;
    }
    bytes.push(number.to_le_bytes()[0]);
}

fn write_bytes(bytes: &mut Vec<u8>, value: &[u8]) {
    write_number(bytes, value.len() as u64);
    bytes.extend_from_slice(value);
}

/// Reads what the functions above wrote, and returns `None` for anything else.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn number(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.bytes(1)?[0];
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    fn bytes(&mut self, length: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(bytes)
    }

    fn counted_bytes(&mut self) -> Option<&'a [u8]> {
        let length = usize::try_from(self.number()?).ok()?;
        self.bytes(length)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use std::io::{Seek, SeekFrom};

    use tempfile::TempDir;

    use super::*;
    use crate::changes::ChangeSet;
    use crate::transcript::Title;

    /// A folder of projects, an index file next to it, and the size of the pieces
    /// that transcripts are looked at in.
    struct Home(TempDir, u64);

    /// Everything that can be learned from a session.
    type Everything = (String, Vec<Entry>, Vec<ChangeSet>);

    impl Home {
        fn new() -> Self {
            Self::with_pieces(CHUNK)
        }

        fn with_pieces(bytes: u64) -> Self {
            let home = Self(tempfile::tempdir().unwrap(), bytes);
            fs::create_dir_all(home.0.path().join("projects/-work")).unwrap();
            home
        }

        fn transcript(&self, name: &str) -> PathBuf {
            self.0
                .path()
                .join("projects/-work")
                .join(format!("{name}.jsonl"))
        }

        fn index_file(&self) -> PathBuf {
            self.0.path().join("cache/index")
        }

        fn store(&self) -> Store {
            Store::open(&self.0.path().join("projects")).unwrap()
        }

        /// Reads all sessions through an index opened anew, and line by line,
        /// and checks that both say the same. Returns how much was looked at.
        fn check(&self) -> u64 {
            let store = self.store();
            let sessions: Vec<&Session> = store.sessions.iter().collect();
            let mut index = Index::new(&store, Saved::load_from(Some(self.index_file())));
            index.piece = self.1;
            let (entries, unreadable) = index.visit(&sessions, all_messages(), read_entry);
            assert!(unreadable.is_empty());
            let (changes, _) = index.visit(&sessions, Kinds::CHANGE, read_changes);
            let with = everything(entries, changes);
            let without = everything(
                scan(&sessions, read_entry).0,
                scan(&sessions, read_changes).0,
            );
            assert_eq!(with, without);
            index.save().unwrap();
            index.looked_at
        }
    }

    fn all_messages() -> Kinds {
        let kinds = [
            Kinds::USER,
            Kinds::CLAUDE,
            Kinds::SUMMARY,
            Kinds::TOOL,
            Kinds::TITLE,
        ];
        kinds.into_iter().fold(Kinds::NONE, Kinds::and)
    }

    fn read_entry(_: &Session, line: Line<'_>) -> Option<Entry> {
        parse_line(line.text, EVERYTHING)
    }

    fn read_changes(_: &Session, line: Line<'_>) -> Option<ChangeSet> {
        parse_changes(line.text)
    }

    /// Of titles only the outcome counts, because the index visits just the latest ones.
    fn everything(entries: Vec<Vec<Entry>>, changes: Vec<Vec<ChangeSet>>) -> Vec<Everything> {
        let sessions = entries.into_iter().zip(changes);
        sessions
            .map(|(entries, changes)| {
                let mut title = Title::default();
                let messages = entries.into_iter().filter_map(|entry| match entry {
                    Entry::Title { text, is_custom } => {
                        title.update(text, is_custom);
                        None
                    }
                    message @ Entry::Message(_) => Some(message),
                });
                let messages = messages.collect();
                (title.quoted(), messages, changes)
            })
            .collect()
    }

    /// One line of each kind, and some that hold nothing. `n` makes them differ.
    fn lines(n: usize) -> Vec<String> {
        let row = |kind: &str, extra: &str, content: &str, after: &str| {
            format!(
                r#"{{"type":"{kind}","uuid":"{n:04}-{}","timestamp":"2026-12-01T10:00:00.000Z","cwd":"/w"{extra},"message":{{"role":"x","content":{content}}}{after},"version":"2"}}"#,
                kind.len() + extra.len() + after.len()
            )
        };
        let long = "çok uzun ".repeat(1000);
        let result = format!(r#"[{{"type":"tool_result","content":"result {n}"}}]"#);
        let edit = format!(
            r#","toolUseResult":{{"filePath":"/w/{n}.rs","originalFile":"{long}","structuredPatch":[{{"lines":["+a"]}}]}}"#
        );
        vec![
            format!(r#"{{"type":"custom-title","customTitle":"chosen {n}","sessionId":"s"}}"#),
            format!(r#"{{"type":"ai-title","aiTitle":"generated {n}","sessionId":"s"}}"#),
            row("user", "", &format!(r#""question {n}""#), ""),
            row(
                "assistant",
                "",
                &format!(r#"[{{"type":"text","text":"answer {n} ş"}}]"#),
                "",
            ),
            row(
                "assistant",
                "",
                r#"[{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]"#,
                "",
            ),
            row(
                "user",
                "",
                &result,
                r#","toolUseResult":{"stdout":"short"}"#,
            ),
            row(
                "user",
                "",
                &result,
                &format!(r#","toolUseResult":{{"stdout":"{long}"}}"#),
            ),
            row("user", "", &result, &edit),
            row(
                "user",
                r#","isCompactSummary":true"#,
                &format!(r#""summary {n}""#),
                "",
            ),
            row("user", r#","isMeta":true"#, r#""not typed""#, ""),
            format!(r#"{{"type":"other","data":"{long}"}}"#),
            String::new(),
            "{ broken".to_owned(),
        ]
    }

    fn append(path: &Path, text: &str) {
        let mut file = File::options()
            .append(true)
            .create(true)
            .open(path)
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    #[test]
    fn unchanged_transcripts_are_not_looked_at_again() {
        let home = Home::new();
        let text = lines(1).join("\n") + "\n";
        append(&home.transcript("a"), &text);
        append(&home.transcript("b"), "");
        assert_eq!(home.check(), text.len() as u64);
        assert_eq!(home.check(), 0);
    }

    #[test]
    fn only_what_was_added_is_looked_at() {
        let home = Home::new();
        let path = home.transcript("a");
        append(&path, &(lines(1).join("\n") + "\n"));
        home.check();
        for n in 2..6 {
            let text = lines(n).join("\r\n") + "\n";
            append(&path, &text);
            assert_eq!(home.check(), text.len() as u64);
        }
    }

    #[test]
    fn a_line_in_the_making_is_seen_once_it_is_whole() {
        for bytes in [CHUNK, 5000, 64] {
            let home = Home::with_pieces(bytes);
            let path = home.transcript("a");
            let text = lines(1).join("\n") + "\n";
            for piece in text.as_bytes().chunks(4001) {
                append(
                    &path,
                    &String::from_utf8_lossy(piece).replace('\u{fffd}', "x"),
                );
                home.check();
            }
            // The very last line has no line end, and is there all the same.
            append(&path, &lines(2)[2]);
            // It is looked at again every time, here by two visits.
            let twice = 2 * lines(2)[2].len() as u64;
            assert_eq!(home.check(), twice);
            assert_eq!(home.check(), twice);
            append(&path, "\n");
            home.check();
            assert_eq!(home.check(), 0);
        }
    }

    #[test]
    fn a_transcript_written_again_with_the_same_length_is_looked_at_again() {
        let home = Home::new();
        let path = home.transcript("a");
        let filler = format!("{}\n", lines(1)[10]);
        append(&path, &format!("{}\n{filler}", lines(1)[9]));
        home.check();
        // Only one word in the middle: a line that did not count now does.
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace(r#""isMeta":true"#, r#""isMeta":null"#)).unwrap();
        let later = SystemTime::now() + Duration::from_secs(5);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert_eq!(home.check(), text.len() as u64);
    }

    #[test]
    fn a_rewritten_transcript_is_looked_at_from_the_start() {
        let home = Home::new();
        let path = home.transcript("a");
        let write = |lines: &[String]| fs::write(&path, lines.join("\n") + "\n").unwrap();
        let all: Vec<String> = (1..5).flat_map(lines).collect();
        write(&all);
        home.check();
        // A line taken out in the middle, and more added than was lost.
        let mut changed = all.clone();
        changed.remove(16);
        changed.extend(lines(9));
        write(&changed);
        assert_eq!(home.check(), fs::metadata(&path).unwrap().len());
        // Cut short, and then replaced by something else.
        write(&all[..15]);
        home.check();
        write(&lines(7));
        home.check();
        fs::write(&path, "").unwrap();
        home.check();
    }

    #[test]
    fn places_that_no_longer_hold_a_line_are_noticed() {
        let home = Home::new();
        let path = home.transcript("a");
        append(&path, &(lines(1).join("\n") + "\n"));
        home.check();
        // Different content that looks unchanged from outside: same length, same time.
        let before = fs::metadata(&path).unwrap();
        let mut shifted = fs::read(&path).unwrap();
        shifted.rotate_right(10);
        fs::write(&path, &shifted).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(before.modified().unwrap()).unwrap();
        home.check();
    }

    #[test]
    fn a_damaged_index_is_made_again() {
        let home = Home::new();
        append(&home.transcript("a"), &(lines(1).join("\n") + "\n"));
        home.check();
        let good = fs::read(home.index_file()).unwrap();
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0x55;
            assert!(decode(bad).is_none(), "byte {at}");
            assert!(decode(good[..at].to_vec()).is_none(), "cut at {at}");
        }
        let mut file = File::options().write(true).open(home.index_file()).unwrap();
        file.seek(SeekFrom::Start(40)).unwrap();
        file.write_all(b"damage").unwrap();
        assert!(home.check() > 0);
        assert_eq!(home.check(), 0);
    }

    #[test]
    fn deleted_sessions_are_forgotten_and_subagents_belong_to_theirs() {
        let home = Home::new();
        append(&home.transcript("a"), &(lines(1).join("\n") + "\n"));
        append(&home.transcript("b"), &(lines(2).join("\n") + "\n"));
        fs::create_dir_all(home.0.path().join("projects/-work/a/subagents")).unwrap();
        append(
            &home.transcript("a/subagents/agent-1"),
            &(lines(3).join("\n") + "\n"),
        );
        let known = |home: &Home| {
            let store = home.store();
            let mut index = Index::new(&store, Saved::load_from(Some(home.index_file())));
            let subagents: Vec<Session> =
                store.sessions.iter().flat_map(Session::subagents).collect();
            let all: Vec<&Session> = store.sessions.iter().chain(&subagents).collect();
            index.visit(&all, Kinds::NONE, |_, _| None::<()>);
            index.save().unwrap();
            let mut keys: Vec<String> = index.records.into_keys().collect();
            keys.sort();
            keys
        };
        assert_eq!(
            known(&home),
            [
                "-work/a.jsonl",
                "-work/a/subagents/agent-1.jsonl",
                "-work/b.jsonl"
            ]
        );
        fs::remove_file(home.transcript("a")).unwrap();
        assert_eq!(known(&home), ["-work/b.jsonl"]);
    }

    #[test]
    fn the_last_lines_and_the_outline_are_what_reading_everything_gives() {
        let home = Home::new();
        let path = home.transcript("a");
        append(
            &path,
            &((0..200).flat_map(lines).collect::<Vec<_>>().join("\n") + "\n"),
        );
        let store = home.store();
        let session = &store.sessions[0];
        let wanted = Kinds::USER.and(Kinds::CLAUDE);
        let all = scan(&[session], read_entry).0.pop().unwrap();
        let is_from = |entry: &Entry, speaker| matches!(entry, Entry::Message(message) if message.speaker == speaker);
        let said = |entry: &Entry| is_from(entry, Speaker::User) || is_from(entry, Speaker::Claude);
        let messages: Vec<&Entry> = all.iter().filter(|entry| said(entry)).collect();

        let mut index = Index::new(&store, Saved::load_from(Some(home.index_file())));
        for number in [1, 40, 399, 400, 5000] {
            let read = index.visit_last(session, wanted, read_entry, |found| found.len() >= number);
            let (found, is_whole) = read.unwrap();
            assert!(found.len() >= number.min(messages.len()));
            assert_eq!(is_whole, found.len() == messages.len());
            let last = &messages[messages.len() - found.len()..];
            assert!(found.iter().eq(last.iter().copied()));
        }

        let is_said =
            |line: Line<'_>| parse_line(line.text, EVERYTHING).is_some_and(|entry| said(&entry));
        let offsets = scan(&[session], |_, line| is_said(line).then_some(line.offset));
        let offsets = offsets.0.concat();
        assert_eq!(index.offsets(session, wanted), offsets);
        for at in [0, 1, 57, 398, 399] {
            let this = index.at_or_before(session, wanted, offsets[at] + 1, read_entry);
            assert_eq!(this.as_ref(), Some(messages[at]));
        }

        let outline = index
            .visit_outlines(&[session], read_entry)
            .0
            .pop()
            .unwrap();
        let outlined: Vec<&Entry> = outline.iter().filter(|entry| said(entry)).collect();
        assert_eq!(outlined[0], messages[0]);
        assert_eq!(outlined[1..], messages[messages.len() - OUTLINED..]);
        assert_eq!(outline.len(), outlined.len() + 2, "and both titles");
        // The last answer is among them, whatever was typed while Claude was working.
        let typed = r#"{"type":"user","uuid":"q","timestamp":"2026-01-01T00:00:00Z","message":{"content":"and this"}}"#;
        append(&path, &format!("{typed}\n").repeat(OUTLINED + 2));
        let store = home.store();
        let mut index = Index::new(&store, Saved::load_from(None));
        let outline = index.visit_outlines(&[&store.sessions[0]], read_entry).0;
        let last_answer = messages
            .iter()
            .rfind(|entry| is_from(entry, Speaker::Claude));
        assert!(outline[0].contains(last_answer.unwrap()));
        // Changed behind the back of the index, it is read in full.
        let text = fs::read(&path).unwrap();
        fs::write(&path, [b"{}\n", &text[..text.len() - 3]].concat()).unwrap();
        let read = index
            .visit_last(session, wanted, read_entry, |_| false)
            .unwrap();
        assert!(read.1 && !read.0.is_empty());
        fs::remove_file(&path).unwrap();
        assert!(
            index
                .visit_last(session, wanted, read_entry, |_| false)
                .is_err()
        );
    }

    #[test]
    fn the_next_command_forgets_a_deleted_session() {
        let home = Home::new();
        for name in ["kept", "deleted"] {
            append(&home.transcript(name), &(lines(1).join("\n") + "\n"));
        }
        home.check();
        let names = |name: &str| {
            let index = fs::read(home.index_file()).unwrap();
            String::from_utf8_lossy(&index).contains(name)
        };
        assert!(names("kept") && names("deleted"));
        fs::remove_file(home.transcript("deleted")).unwrap();
        let store = home.store();
        let sessions: Vec<&Session> = store.sessions.iter().collect();
        let mut index = Index::new(&store, Saved::load_from(Some(home.index_file())));
        index.visit(&sessions, Kinds::USER, read_entry);
        assert!(names("kept") && !names("deleted"));
    }

    #[test]
    fn the_index_holds_no_text() {
        let home = Home::new();
        append(&home.transcript("a"), &(lines(1).join("\n") + "\n"));
        home.check();
        let index = String::from_utf8_lossy(&fs::read(home.index_file()).unwrap()).into_owned();
        for word in [
            "question",
            "answer",
            "chosen",
            "generated",
            "result",
            "uuid",
        ] {
            assert!(!index.contains(word), "{word}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(home.index_file())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn numbers_survive_being_written() {
        for number in [0, 1, 127, 128, 300, 1 << 35, u64::MAX - 1, u64::MAX] {
            let mut bytes = Vec::new();
            write_number(&mut bytes, number);
            assert_eq!(Reader(&bytes).number(), Some(number));
        }
        assert_eq!(Reader(&[0x80; 12]).number(), None);
    }

    /// Many small random steps, each checked against reading in full.
    #[test]
    fn random_changes_never_lead_to_a_different_answer() {
        let mut state = 0x9e37_79b9_u64;
        let mut random = |limit: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % limit as u64).unwrap()
        };
        for bytes in [CHUNK, 3000, 100] {
            let home = Home::with_pieces(bytes);
            let mut time = SystemTime::now() - Duration::from_secs(100_000);
            for step in 0..150 {
                let path = home.transcript(["a", "b", "c"][random(3)]);
                let mut text = fs::read(&path).unwrap_or_default();
                let new = lines(step);
                let line = &new[random(new.len())];
                match random(10) {
                    0 => text.truncate(random(text.len() + 1)),
                    1 => drop(text.drain(..random(text.len() + 1))),
                    2 if !text.is_empty() => {
                        let at = random(text.len());
                        text.splice(at..at, format!("\n{line}\n").into_bytes());
                    }
                    3 => text.extend(&line.as_bytes()[..random(line.len() + 1)]),
                    4 => text.extend(line.as_bytes()),
                    _ => text.extend(format!("{line}\n").as_bytes()),
                }
                fs::write(&path, &text).unwrap();
                time += Duration::from_secs(1);
                let file = File::options().write(true).open(&path).unwrap();
                file.set_modified(time).unwrap();
                home.check();
            }
        }
    }
}
