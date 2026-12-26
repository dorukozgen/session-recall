//! Reads transcripts line by line, in parallel or from either end.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use memchr::memchr;
use rayon::prelude::*;

use crate::store::Session;

/// Large files are split so that one of them cannot keep a single thread busy.
pub(crate) const CHUNK: u64 = 16 * 1024 * 1024;
/// How much is read at a time. The buffer only grows for a line that is longer.
const BLOCK: usize = 512 * 1024;
/// How much of a file's end or start is tried first, before four times as much.
const FIRST_TRY: u64 = 32 * 1024;

/// A line of a transcript and where it is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Line<'a> {
    pub offset: u64,
    /// The length in the file, without the line end.
    pub length: u64,
    /// Whether a line end follows. The last line of a file can still be in the making.
    pub is_finished: bool,
    /// The content, without white space at the end.
    pub text: &'a [u8],
}

/// Calls `visit` on every line of the given sessions.
///
/// Returns what it collected for each session, in file order, and the
/// sessions that could not be read.
pub(crate) fn scan<'a, T, F>(sessions: &[&'a Session], visit: F) -> (Vec<Vec<T>>, Vec<&'a Session>)
where
    T: Send,
    F: Fn(&Session, &[u8]) -> Option<T> + Sync,
{
    let chunks: Vec<(usize, u64, u64)> = sessions
        .iter()
        .enumerate()
        .flat_map(|(index, session)| {
            (0..session.len.div_ceil(CHUNK))
                .map(move |n| (index, n * CHUNK, ((n + 1) * CHUNK).min(session.len)))
        })
        .collect();
    let results: Vec<(usize, io::Result<Vec<T>>)> = chunks
        .into_par_iter()
        .map(|(index, start, end)| {
            let session = sessions[index];
            let mut found = Vec::new();
            let read = for_each_line(&session.path, start, end, |line| {
                found.extend(visit(session, line.text));
            });
            (index, read.map(|()| found))
        })
        .collect();

    let mut collected: Vec<Vec<T>> = sessions.iter().map(|_| Vec::new()).collect();
    let mut unreadable: Vec<&Session> = Vec::new();
    for (index, result) in results {
        match result {
            Ok(found) => collected[index].extend(found),
            Err(_)
                if unreadable
                    .last()
                    .is_some_and(|last| last.id == sessions[index].id) => {}
            Err(_) => unreadable.push(sessions[index]),
        }
    }
    (collected, unreadable)
}

/// Collects from the end of a transcript, reading further back until it is enough.
///
/// Returns what was collected, in file order, and whether that is from the whole file.
pub(crate) fn read_end<T>(
    session: &Session,
    visit: impl Fn(&[u8]) -> Option<T>,
    is_enough: impl Fn(&[T]) -> bool,
) -> io::Result<(Vec<T>, bool)> {
    let mut length = FIRST_TRY;
    loop {
        let start = session.len.saturating_sub(length);
        let mut found = Vec::new();
        for_each_line(&session.path, start, session.len, |line| {
            found.extend(visit(line.text));
        })?;
        if start == 0 || is_enough(&found) {
            return Ok((found, start == 0));
        }
        length = length.saturating_mul(4);
    }
}

/// Finds the first line that `visit` takes, reading no more of the file than needed.
pub(crate) fn read_start<T>(
    session: &Session,
    visit: impl Fn(&[u8]) -> Option<T>,
) -> io::Result<Option<T>> {
    let mut end = FIRST_TRY;
    loop {
        let mut found = None;
        for_each_line(&session.path, 0, end.min(session.len), |line| {
            if found.is_none() {
                found = visit(line.text);
            }
        })?;
        if found.is_some() || end >= session.len {
            return Ok(found);
        }
        end = end.saturating_mul(4);
    }
}

/// Visits the lines that begin in `start..end`, following the last one past `end`.
pub(crate) fn for_each_line(
    path: &Path,
    start: u64,
    end: u64,
    mut visit: impl FnMut(Line<'_>),
) -> io::Result<()> {
    let mut file = File::open(path)?;
    // Starting one byte early tells a line that begins at `start` from the tail of another.
    let mut is_tail = start > 0;
    let mut line_offset = start.saturating_sub(1);
    file.seek(SeekFrom::Start(line_offset))?;

    // A small piece does not need a large buffer.
    let piece = usize::try_from(end - start).unwrap_or(BLOCK);
    let mut buffer = vec![0; piece.clamp(64 * 1024, BLOCK)];
    let mut filled = 0;
    // Up to here the buffer is known to hold no line end.
    let mut searched = 0;
    loop {
        let read = match file.read(&mut buffer[filled..]) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        filled += read;

        let mut line = 0;
        while let Some(length) = memchr(b'\n', &buffer[searched..filled]) {
            let line_end = searched + length;
            if !is_tail {
                if line_offset >= end {
                    return Ok(());
                }
                visit(Line {
                    offset: line_offset,
                    length: length_between(line, line_end),
                    is_finished: true,
                    text: buffer[line..line_end].trim_ascii_end(),
                });
            }
            is_tail = false;
            line_offset += length_between(line, line_end) + 1;
            line = line_end + 1;
            searched = line;
        }
        if !is_tail && line_offset >= end {
            return Ok(());
        }
        if read == 0 {
            if !is_tail && line < filled {
                visit(Line {
                    offset: line_offset,
                    length: length_between(line, filled),
                    is_finished: false,
                    text: buffer[line..filled].trim_ascii_end(),
                });
            }
            return Ok(());
        }

        // Keep the unfinished line, and make room when it fills the buffer.
        buffer.copy_within(line..filled, 0);
        filled -= line;
        searched = filled;
        if filled == buffer.len() {
            buffer.resize(filled * 2, 0);
        }
    }
}

fn length_between(start: usize, end: usize) -> u64 {
    (end - start) as u64
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use std::fs;
    use std::time::SystemTime;

    use super::*;

    #[test]
    fn every_line_is_visited_once_wherever_chunks_fall() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let lines = ["one", "", "three", "ş", "a longer fifth line", "last"];
        fs::write(&path, lines.join("\n")).unwrap();
        let len = fs::metadata(&path).unwrap().len();
        for size in 1..=len + 1 {
            let mut seen = Vec::new();
            for n in 0..len.div_ceil(size) {
                let (start, end) = (n * size, ((n + 1) * size).min(len));
                for_each_line(&path, start, end, |line| {
                    seen.push(String::from_utf8(line.text.to_vec()).unwrap());
                })
                .unwrap();
            }
            assert_eq!(seen, lines, "chunks of {size} bytes");
        }
    }

    #[test]
    fn lines_longer_than_a_block_arrive_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let lengths = [3, BLOCK - 1, BLOCK, BLOCK + 1, 5 * BLOCK, 0, 7];
        let lines: Vec<String> = lengths.iter().map(|&length| "x".repeat(length)).collect();
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        let mut seen = Vec::new();
        for_each_line(&path, 0, u64::MAX, |line| seen.push(line.text.len())).unwrap();
        assert_eq!(seen, lengths);
    }

    #[test]
    fn the_ends_of_a_file_are_read_only_as_far_as_needed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let lines: Vec<String> = (0..20_000).map(|n| format!("{n:0>60}")).collect();
        fs::write(&path, lines.join("\n")).unwrap();
        let session = Session {
            id: "a".into(),
            project: "p".into(),
            len: fs::metadata(&path).unwrap().len(),
            modified: SystemTime::now(),
            path,
        };
        let number = |line: &[u8]| std::str::from_utf8(line).ok()?.parse::<usize>().ok();

        let (found, is_whole) = read_end(&session, number, |found| found.len() >= 5000).unwrap();
        assert!(!is_whole && (5000..20_000).contains(&found.len()));
        assert_eq!(found, (20_000 - found.len()..20_000).collect::<Vec<_>>());
        let (found, is_whole) = read_end(&session, number, |_| false).unwrap();
        assert!(is_whole && found.len() == 20_000);

        let at_least = |least| move |line: &[u8]| number(line).filter(|&n| n >= least);
        assert_eq!(read_start(&session, at_least(3)).unwrap(), Some(3));
        assert_eq!(
            read_start(&session, at_least(19_999)).unwrap(),
            Some(19_999)
        );
        assert_eq!(read_start(&session, at_least(20_000)).unwrap(), None);
    }
}
