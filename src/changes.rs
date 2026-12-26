//! Reads which files a tool call changed.
//!
//! Claude Code stores this next to the result of a tool: the patch of an edit,
//! and for a shell command the files that differ after it ran.

use std::collections::HashMap;
use std::fmt;

use memchr::memmem;
use serde::Deserialize;
use serde::de::{Deserializer, Visitor};
use sonic_rs::LazyValue;

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Created,
    Edited,
    Deleted,
}

impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Edited => "edited",
            Self::Deleted => "deleted",
        }
    }
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    pub path: String,
    pub kind: Kind,
    pub added: u64,
    pub removed: u64,
}

/// The files one tool call changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChangeSet {
    pub id: String,
    pub time: String,
    pub cwd: Option<String>,
    pub files: Vec<Change>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row<'a> {
    uuid: String,
    timestamp: String,
    cwd: Option<String>,
    #[serde(borrow)]
    tool_use_result: LazyValue<'a>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edit<'a> {
    #[serde(rename = "type")]
    kind: Option<String>,
    file_path: String,
    structured_patch: Vec<Hunk>,
    #[serde(borrow)]
    content: Option<LazyValue<'a>>,
}

#[derive(Deserialize)]
struct NotebookEdit {
    notebook_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shell<'a> {
    #[serde(borrow)]
    bash_edit_diff: ShellDiff<'a>,
}

/// `files` holds at most a few files; the other lists are complete.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ShellDiff<'a> {
    #[serde(borrow)]
    files: Vec<ShellFile<'a>>,
    changed_files: Vec<String>,
    /// In the order of `changed_files`, and empty for a file that is not text.
    changed_lines: Vec<Option<Lines>>,
    created_files: Vec<String>,
    deleted_files: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShellFile<'a> {
    file_path: String,
    created: Option<bool>,
    deleted: Option<bool>,
    /// Only read when there are no line counts.
    #[serde(borrow)]
    hunks: Option<LazyValue<'a>>,
}

#[derive(Deserialize)]
struct Hunk {
    #[serde(default)]
    lines: Vec<Sign>,
}

/// The first character of a line in a patch, which is all that is needed of it.
#[derive(PartialEq, Eq)]
struct Sign(Option<u8>);

impl<'de> Deserialize<'de> for Sign {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FirstByte;

        impl Visitor<'_> for FirstByte {
            type Value = Sign;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a line of a patch")
            }

            fn visit_str<E>(self, line: &str) -> Result<Sign, E> {
                Ok(Sign(line.bytes().next()))
            }
        }

        deserializer.deserialize_str(FirstByte)
    }
}

#[derive(Deserialize, Clone, Copy)]
struct Lines {
    added: u64,
    removed: u64,
}

/// Reads the files changed by the tool call whose result is on this line.
pub(crate) fn parse_changes(line: &[u8]) -> Option<ChangeSet> {
    // Most results changed nothing; this tells them apart without parsing.
    let holds = |mark: &[u8]| memmem::find(line, mark).is_some();
    let read: fn(&str) -> Option<Vec<Change>> = if holds(b"\"bashEditDiff\":{") {
        |result| {
            let shell: Shell<'_> = sonic_rs::from_str(result).ok()?;
            Some(shell_changes(&shell.bash_edit_diff))
        }
    } else if holds(b"\"structuredPatch\":[") {
        |result| Some(vec![edit_change(sonic_rs::from_str(result).ok()?)])
    } else if holds(b"\"notebook_path\":") {
        |result| {
            let edit: NotebookEdit = sonic_rs::from_str(result).ok()?;
            Some(vec![Change {
                path: edit.notebook_path,
                kind: Kind::Edited,
                added: 0,
                removed: 0,
            }])
        }
    } else {
        return None;
    };
    let row: Row<'_> = sonic_rs::from_slice(line).ok()?;
    let files = read(row.tool_use_result.as_raw_str()).filter(|files| !files.is_empty())?;
    Some(ChangeSet {
        id: row.uuid,
        time: row.timestamp,
        cwd: row.cwd,
        files,
    })
}

fn edit_change(edit: Edit<'_>) -> Change {
    let is_new = edit.kind.as_deref() == Some("create");
    let lines = if is_new {
        // A new file has no patch, its lines are in the content.
        let content: Option<String> = edit
            .content
            .and_then(|content| sonic_rs::from_str(content.as_raw_str()).ok());
        Lines {
            added: content.map_or(0, |content| content.lines().count() as u64),
            removed: 0,
        }
    } else {
        count_lines(&edit.structured_patch)
    };
    Change {
        path: edit.file_path,
        kind: if is_new { Kind::Created } else { Kind::Edited },
        added: lines.added,
        removed: lines.removed,
    }
}

fn shell_changes(diff: &ShellDiff<'_>) -> Vec<Change> {
    let detailed: HashMap<&str, &ShellFile<'_>> = diff
        .files
        .iter()
        .map(|file| (file.file_path.as_str(), file))
        .collect();
    let counted: HashMap<&str, Lines> = diff
        .changed_files
        .iter()
        .map(String::as_str)
        .zip(&diff.changed_lines)
        .filter_map(|(path, lines)| Some((path, (*lines)?)))
        .collect();

    let mut changes: Vec<Change> = Vec::new();
    let paths = diff
        .changed_files
        .iter()
        .chain(diff.files.iter().map(|file| &file.file_path))
        .chain(&diff.created_files)
        .chain(&diff.deleted_files);
    for path in paths {
        if changes.iter().any(|change| change.path == *path) {
            continue;
        }
        let file = detailed.get(path.as_str());
        let is_deleted = diff.deleted_files.contains(path)
            || file.is_some_and(|file| file.deleted == Some(true));
        let is_created = diff.created_files.contains(path)
            || file.is_some_and(|file| file.created == Some(true));
        let lines = counted
            .get(path.as_str())
            .copied()
            .or_else(|| {
                let hunks = file?.hunks.as_ref()?.as_raw_str();
                Some(count_lines(&sonic_rs::from_str::<Vec<Hunk>>(hunks).ok()?))
            })
            .unwrap_or(Lines {
                added: 0,
                removed: 0,
            });
        changes.push(Change {
            path: path.clone(),
            kind: match (is_deleted, is_created) {
                (true, _) => Kind::Deleted,
                (false, true) => Kind::Created,
                (false, false) => Kind::Edited,
            },
            added: lines.added,
            removed: lines.removed,
        });
    }
    changes
}

fn count_lines(hunks: &[Hunk]) -> Lines {
    let count = |sign| {
        hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.0 == Some(sign))
            .count() as u64
    };
    Lines {
        added: count(b'+'),
        removed: count(b'-'),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use super::*;

    fn changes(result: &str) -> Vec<(String, Kind, u64, u64)> {
        let line = format!(
            r#"{{"type":"user","uuid":"u","timestamp":"t","cwd":"/w","message":{{}},"toolUseResult":{result}}}"#
        );
        parse_changes(line.as_bytes()).map_or_else(Vec::new, |set| {
            set.files
                .into_iter()
                .map(|file| (file.path, file.kind, file.added, file.removed))
                .collect()
        })
    }

    #[test]
    fn reads_edits_and_new_files() {
        assert_eq!(
            changes(
                r#"{"filePath":"/w/a.rs","oldString":"x","structuredPatch":[{"oldStart":1,"lines":[" a","-b","+c","+d"]}]}"#
            ),
            [("/w/a.rs".into(), Kind::Edited, 2, 1)]
        );
        assert_eq!(
            changes(
                r#"{"type":"create","filePath":"/w/b.rs","content":"1\n2\n3\n","structuredPatch":[]}"#
            ),
            [("/w/b.rs".into(), Kind::Created, 3, 0)]
        );
    }

    #[test]
    fn reads_every_file_a_command_changed() {
        let result = r#"{"stdout":"","bashEditDiff":{
            "files":[{"filePath":"/w/a","hunks":[]},{"filePath":"/w/b","created":true,"hunks":[]}],"moreFiles":1,
            "changedFiles":["/w/a","/w/b","/w/c"],
            "changedLines":[{"added":1,"removed":2},{"added":3,"removed":0},{"added":5,"removed":6}],
            "createdFiles":["/w/b"]}}"#
            .replace('\n', "");
        assert_eq!(
            changes(&result),
            [
                ("/w/a".into(), Kind::Edited, 1, 2),
                ("/w/b".into(), Kind::Created, 3, 0),
                ("/w/c".into(), Kind::Edited, 5, 6),
            ]
        );
    }

    #[test]
    fn a_file_without_line_counts_does_not_hide_the_others() {
        assert_eq!(
            changes(
                r#"{"bashEditDiff":{"files":[],"moreFiles":2,"changedFiles":["/w/a.pdf","/w/b"],"changedLines":[null,{"added":1,"removed":0}]}}"#
            ),
            [
                ("/w/a.pdf".into(), Kind::Edited, 0, 0),
                ("/w/b".into(), Kind::Edited, 1, 0),
            ]
        );
    }

    #[test]
    fn counts_from_the_patch_when_there_are_no_totals() {
        assert_eq!(
            changes(
                r#"{"bashEditDiff":{"files":[{"filePath":"/w/a","deleted":true,"hunks":[{"lines":["-x","-y"]}]}],"moreFiles":0}}"#
            ),
            [("/w/a".into(), Kind::Deleted, 0, 2)]
        );
    }

    #[test]
    fn other_results_are_not_changes() {
        for result in [
            r#""text""#,
            r#"{"stdout":"ok"}"#,
            r#"{"type":"text","file":{"filePath":"/w/read.rs","content":""}}"#,
            r#"{"bashEditDiff":{"files":[],"moreFiles":0,"unavailable":true}}"#,
            r#"{"bashEditDiff":null}"#,
        ] {
            assert!(changes(result).is_empty(), "{result}");
        }
    }
}
