//! Finds transcripts and reads them in parallel.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use rayon::prelude::*;

/// Large files are split so that one of them cannot keep a single thread busy.
const CHUNK: u64 = 16 * 1024 * 1024;

/// The folder where Claude Code keeps its sessions.
#[derive(Debug)]
pub(crate) struct Store {
    /// Every session, in no particular order.
    pub sessions: Vec<Session>,
}

/// One transcript file.
#[derive(Debug)]
pub(crate) struct Session {
    pub id: String,
    pub path: PathBuf,
    /// The project path as Claude Code encodes it in a folder name.
    pub project: String,
    pub len: u64,
    pub modified: SystemTime,
}

impl Session {
    /// The part of the id used in references.
    pub(crate) fn short_id(&self) -> &str {
        self.id.get(..8).unwrap_or(&self.id)
    }
}

impl Store {
    pub(crate) fn open() -> Result<Self> {
        let config = match std::env::var_os("CLAUDE_CONFIG_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => std::env::home_dir()
                .context("cannot find the home folder")?
                .join(".claude"),
        };
        Self::open_at(&config.join("projects"))
    }

    fn open_at(projects: &Path) -> Result<Self> {
        let folders = fs::read_dir(projects)
            .with_context(|| format!("cannot read sessions in {}", projects.display()))?;
        let mut sessions = Vec::new();
        for folder in folders {
            let folder = folder?;
            // Anything unreadable or already gone is not a session we can search.
            let Ok(files) = fs::read_dir(folder.path()) else {
                continue;
            };
            let project = folder.file_name().to_string_lossy().into_owned();
            sessions.extend(files.flatten().filter_map(|file| {
                let path = file.path();
                if path.extension()? != "jsonl" {
                    return None;
                }
                let info = file.metadata().ok().filter(fs::Metadata::is_file)?;
                Some(Session {
                    id: path.file_stem()?.to_str()?.to_owned(),
                    project: project.clone(),
                    len: info.len(),
                    modified: info.modified().ok()?,
                    path,
                })
            }));
        }
        Ok(Self { sessions })
    }
}

/// Encodes a path the way Claude Code names its project folders.
pub(crate) fn encode_project(path: &str) -> String {
    path.encode_utf16()
        .map(|unit| match u8::try_from(unit) {
            Ok(byte) if byte.is_ascii_alphanumeric() => char::from(byte),
            _ => '-',
        })
        .collect()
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
                found.extend(visit(session, line));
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

/// Visits the lines that begin in `start..end`, following the last one past `end`.
fn for_each_line(
    path: &Path,
    start: u64,
    end: u64,
    mut visit: impl FnMut(&[u8]),
) -> io::Result<()> {
    let mut reader = BufReader::with_capacity(256 * 1024, File::open(path)?);
    let mut line = Vec::new();
    let mut at = start;
    if start > 0 {
        // Starting one byte early tells a line that begins at `start` from the tail of another.
        reader.seek(SeekFrom::Start(start - 1))?;
        at = start - 1 + reader.read_until(b'\n', &mut line)? as u64;
    }
    while at < end {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)?;
        if read == 0 {
            break;
        }
        at += read as u64;
        visit(line.trim_ascii_end());
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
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
                    seen.push(String::from_utf8(line.to_vec()).unwrap());
                })
                .unwrap();
            }
            assert_eq!(seen, lines, "chunks of {size} bytes");
        }
    }

    #[test]
    fn project_folders_are_named_like_claude_code_names_them() {
        assert_eq!(encode_project("/home/a/my_app.rs"), "-home-a-my-app-rs");
        assert_eq!(encode_project("/ş"), "--");
    }
}
