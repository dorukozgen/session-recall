//! Finds the sessions that Claude Code has stored.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use unicode_normalization::UnicodeNormalization;

use crate::cli::Scope;
use crate::query::fold;
use crate::redact::clean;
use crate::text::{home_relative, short};

/// Finds the folder that has a folder for every project.
pub(crate) fn projects() -> Result<PathBuf> {
    let config = match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir()
            .context("cannot find the home folder")?
            .join(".claude"),
    };
    Ok(config.join("projects"))
}

/// The folder where Claude Code keeps its sessions.
#[derive(Debug)]
pub(crate) struct Store {
    /// The folder that has a folder for every project.
    pub projects: PathBuf,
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
        short(&self.id)
    }
}

impl Store {
    /// Lists the sessions in the folder of all projects.
    pub(crate) fn open(projects: &Path) -> Result<Self> {
        let folders = fs::read_dir(projects)
            .with_context(|| format!("cannot read sessions in {}", projects.display()))?;
        let folders = folders.collect::<Result<Vec<_>, _>>()?;
        // One half in another thread. More threads would not gain anything.
        let (some, others) = folders.split_at(folders.len() / 2);
        let mut sessions = Vec::new();
        thread::scope(|scope| {
            let some = scope.spawn(|| sessions_in(some));
            sessions = sessions_in(others);
            sessions.extend(some.join().expect("listing files does not panic"));
        });
        Ok(Self {
            projects: projects.to_owned(),
            sessions,
        })
    }

    /// Picks the sessions worth opening.
    pub(crate) fn select(&self, scope: &Scope) -> Result<Vec<&Session>> {
        let current = std::env::var("CLAUDE_CODE_SESSION_ID").ok();
        let here = match scope.project.as_deref() {
            Some(".") => Some(self.project_of(&std::env::current_dir()?)),
            _ => None,
        };
        // A folder may be spelled with or without the accents the user types.
        let project = scope.project.as_deref().map(|project| {
            let [together, apart] = spellings(&project.to_lowercase());
            [together, apart, encode_project(&fold(project))]
        });
        Ok(self
            .sessions
            .iter()
            .filter(|session| scope.include_current || current.as_deref() != Some(&session.id))
            .filter(|session| match (&here, &project) {
                (Some(here), _) => session.project == *here,
                (None, Some(project)) => {
                    let folder = session.project.to_lowercase();
                    project.iter().any(|project| folder.contains(project))
                }
                (None, None) => true,
            })
            // A file last written before the period cannot hold anything from it.
            .filter(|session| {
                scope.since.is_none_or(|since| {
                    Timestamp::try_from(session.modified).is_ok_and(|modified| modified >= since)
                })
            })
            .collect())
    }

    /// The name under which Claude Code keeps the sessions of the project in a folder.
    pub(crate) fn project_of(&self, folder: &Path) -> String {
        let folder = folder.to_string_lossy();
        let names = spellings(&folder);
        let stored = names.iter().find_map(|name| self.stored(name));
        stored.unwrap_or_else(|| encode_project(&folder))
    }

    /// The name of a project as it is on the disk, or `None` when it has no sessions.
    pub(crate) fn stored(&self, name: &str) -> Option<String> {
        let find = |ignores_case| {
            let mut projects = self.sessions.iter().map(|session| &session.project);
            projects.find(|project| is_name_of(project, name, ignores_case))
        };
        find(false).or_else(|| find(IGNORES_CASE)).cloned()
    }

    /// Finds the one session whose id begins with `prefix`.
    pub(crate) fn resolve(&self, prefix: &str) -> Result<&Session> {
        if prefix.len() < 4 {
            bail!("{prefix:?} is too short, use an id printed by search or list");
        }
        let found: Vec<&Session> = self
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
}

/// Lists the sessions in the folders of some projects.
fn sessions_in(folders: &[fs::DirEntry]) -> Vec<Session> {
    let mut sessions = Vec::new();
    for folder in folders {
        // Anything unreadable or already gone is not a session we can search.
        let Ok(files) = fs::read_dir(folder.path()) else {
            continue;
        };
        let project = folder.file_name().to_string_lossy().into_owned();
        let files = files.flatten();
        sessions.extend(files.filter_map(|file| Session::from_file(&file, &project)));
    }
    sessions
}

impl Session {
    /// Where the session ran, given the folder one of its lines names.
    pub(crate) fn label(&self, cwd: Option<&str>) -> String {
        let folder = clean(&cwd.map_or_else(|| self.project.clone(), home_relative));
        // A name can have line breaks in it, and what comes after one would look
        // like something else than a name.
        let one_line = |c: char| if c.is_whitespace() { ' ' } else { c };
        folder.chars().map(one_line).collect()
    }

    /// The transcripts of the subagents this session started.
    pub(crate) fn subagents(&self) -> Vec<Self> {
        let folder = self.path.with_extension("").join("subagents");
        // Most sessions have none.
        let Ok(files) = fs::read_dir(folder) else {
            return Vec::new();
        };
        files
            .flatten()
            .filter_map(|file| Self::from_file(&file, &self.project))
            .collect()
    }

    fn from_file(file: &fs::DirEntry, project: &str) -> Option<Self> {
        let path = file.path();
        if path.extension()? != "jsonl" {
            return None;
        }
        let info = file.metadata().ok().filter(fs::Metadata::is_file)?;
        Some(Self {
            id: path.file_stem()?.to_str()?.to_owned(),
            project: project.to_owned(),
            len: info.len(),
            modified: info.modified().ok()?,
            path,
        })
    }
}

/// Tells the user which sessions are missing from the result.
pub(crate) fn warn_unreadable(sessions: &[&Session]) {
    for session in sessions {
        eprintln!(
            "session-recall: skipped {}, it cannot be read",
            session.path.display()
        );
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

/// Whether folders that only differ in capitals are the same one. Claude Code
/// then goes on in the old one after a project was renamed that way.
const IGNORES_CASE: bool = cfg!(any(target_os = "macos", windows));
/// Claude Code cuts longer names off here, and adds a number made of all of it.
const LONGEST_NAME: usize = 200;

/// Whether a folder with sessions is the one for an encoded path.
fn is_name_of(stored: &str, name: &str, ignores_case: bool) -> bool {
    let is_same =
        |one: &str, other: &str| one == other || ignores_case && one.eq_ignore_ascii_case(other);
    if name.len() <= LONGEST_NAME {
        return is_same(stored, name);
    }
    let beginning = stored.get(..LONGEST_NAME);
    let is_cut = stored.as_bytes().get(LONGEST_NAME) == Some(&b'-');
    is_same(stored, name)
        || is_cut && beginning.is_some_and(|beginning| is_same(beginning, &name[..LONGEST_NAME]))
}

/// Encodes a path in both ways that an accent can be written: in one with its
/// letter, and as a character of its own. macOS often keeps folders in the second
/// way, whoever types their name does it in the first, and in an encoded name
/// they are not the same.
fn spellings(path: &str) -> [String; 2] {
    let (together, apart): (String, String) = (path.nfc().collect(), path.nfd().collect());
    [encode_project(&together), encode_project(&apart)]
}

/// Whether a folder is the one of a project.
pub(crate) fn is_folder_of(folder: &Path, project: &str) -> bool {
    let folder = folder.to_string_lossy();
    let names = spellings(&folder);
    names
        .iter()
        .any(|name| is_name_of(project, name, IGNORES_CASE))
        || is_name_of(project, &encode_project(&folder), IGNORES_CASE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_known_by_what_claude_code_makes_of_its_name() {
        assert!(is_name_of("-work-shop", "-work-shop", false));
        assert!(!is_name_of("-work-Shop", "-work-shop", false));
        assert!(is_name_of("-work-Shop", "-work-shop", true));
        assert!(!is_name_of("-work-shop-2", "-work-shop", true));
        // A long one is cut, and what comes after that is not known here.
        let name = format!("-work-{}", "a".repeat(300));
        assert!(is_name_of(&format!("{}-1x9k2", &name[..200]), &name, false));
        assert!(!is_name_of(&name[..200], &name, false));
        assert!(!is_name_of(
            &format!("{}-1x9k2", &name[..199]),
            &name,
            false
        ));
    }

    #[test]
    fn project_folders_are_named_like_claude_code_names_them() {
        assert_eq!(encode_project("/home/a/my_app.rs"), "-home-a-my-app-rs");
        assert_eq!(encode_project("/ş"), "--");
    }
}
