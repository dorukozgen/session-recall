//! Runs the real command against made-up transcripts.

#![allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]

use std::fs;
use std::process::Command;

use tempfile::TempDir;

const ALPHA: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const BETA: &str = "bbbbbbbb-0000-4000-8000-000000000002";

struct Home(TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        home.write(
            "-work-shop",
            ALPHA,
            &[
                title("Checkout work"),
                message(
                    "user",
                    "a1000000",
                    "2026-12-01T10:00:00.000Z",
                    "/work/shop",
                    "Ödeme planı nasıl olmalı?",
                ),
                message(
                    "assistant",
                    "a2000000",
                    "2026-12-01T10:01:00.000Z",
                    "/work/shop",
                    "Önce kartı doğrularız, plan üç aşamalı.",
                ),
                tool_result(
                    "a3000000",
                    "2026-12-01T10:02:00.000Z",
                    "ledger.rs: plan table",
                ),
                message(
                    "user",
                    "a4000000",
                    "2026-12-01T10:03:00.000Z",
                    "/work/shop",
                    "tamam",
                ),
            ],
        );
        home.write(
            "-work-blog",
            BETA,
            &[
                message(
                    "user",
                    "b1000000",
                    "2026-12-10T10:00:00.000Z",
                    "/work/blog",
                    "plan for the blog",
                ),
                message(
                    "assistant",
                    "b2000000",
                    "2026-12-10T10:01:00.000Z",
                    "/work/blog",
                    "Set API_KEY=a1B2c3D4e5F6g7H8 first",
                ),
            ],
        );
        home
    }

    fn write(&self, project: &str, session: &str, lines: &[String]) {
        let folder = self.0.path().join("projects").join(project);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join(format!("{session}.jsonl")),
            lines.join("\n") + "\n",
        )
        .unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_session-recall"));
        command
            .args(args)
            .env("CLAUDE_CONFIG_DIR", self.0.path())
            .env("TZ", "UTC")
            .env_remove("CLAUDE_CODE_SESSION_ID");
        command
    }

    fn run(&self, args: &[&str]) -> String {
        let output = self.command(args).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn fail(&self, args: &[&str]) -> String {
        let output = self.command(args).output().unwrap();
        assert!(!output.status.success(), "{args:?} should fail");
        String::from_utf8(output.stderr).unwrap()
    }
}

fn message(kind: &str, id: &str, time: &str, cwd: &str, text: &str) -> String {
    format!(
        r#"{{"type":"{kind}","uuid":"{id}-x","timestamp":"{time}","cwd":"{cwd}","message":{{"content":[{{"type":"text","text":"{text}"}}]}}}}"#
    )
}

fn tool_result(id: &str, time: &str, text: &str) -> String {
    format!(
        r#"{{"type":"user","uuid":"{id}-x","timestamp":"{time}","cwd":"/work/shop","message":{{"content":[{{"type":"tool_result","content":"{text}"}}]}}}}"#
    )
}

fn title(text: &str) -> String {
    format!(r#"{{"type":"custom-title","customTitle":"{text}","sessionId":"x"}}"#)
}

#[test]
fn search_finds_messages_across_projects() {
    let out = Home::new().run(&["search", "plan"]);
    assert!(out.starts_with("3 matches in 2 sessions"), "{out}");
    assert!(out.contains("/work/shop  \"Checkout work\""), "{out}");
    assert!(
        out.contains("2026-12-01 10:00  user    aaaaaaaa:a1000000\n    Ödeme planı nasıl olmalı?"),
        "{out}"
    );
    let (blog, shop) = (
        out.find("/work/blog").unwrap(),
        out.find("/work/shop").unwrap(),
    );
    assert!(blog < shop, "the newest session comes first: {out}");
}

#[test]
fn search_puts_exact_phrases_before_newer_matches() {
    let home = Home::new();
    home.write(
        "-work-late",
        "cccccccc-1",
        &[message(
            "user",
            "c1000000",
            "2026-12-20T10:00:00.000Z",
            "/work/late",
            "plan the odeme page",
        )],
    );
    let out = home.run(&["search", "odeme plani"]);
    assert!(!out.contains("/work/late"), "\"plani\" is not in it: {out}");
    let out = home.run(&["search", "odeme plan"]);
    assert!(
        out.find("/work/shop").unwrap() < out.find("/work/late").unwrap(),
        "{out}"
    );
}

#[test]
fn search_filters_narrow_the_result() {
    let home = Home::new();
    let first_line = |args: &[&str]| home.run(args).lines().next().unwrap().to_owned();
    assert!(
        first_line(&["search", "plan", "--project", "work/shop"])
            .starts_with("2 matches in 1 session ")
    );
    assert!(
        first_line(&["search", "plan", "--from", "claude"]).starts_with("1 match in 1 session ")
    );
    assert!(
        first_line(&["search", "plan", "--since", "2026-12-05"])
            .starts_with("1 match in 1 session ")
    );
    assert!(
        first_line(&["search", "plan", "--until", "2026-12-01"])
            .starts_with("2 matches in 1 session ")
    );
    assert!(first_line(&["search", "plan", "--tools"]).starts_with("4 matches in 2 sessions "));
}

#[test]
fn the_project_filter_works_with_and_without_accents() {
    let home = Home::new();
    for (folder, session) in [
        ("-work-dukkan", "eeeeeeee-1"),
        ("-work-d-kkan", "eeeeeeee-2"),
    ] {
        let id = format!("e{}000000", &session[9..]);
        home.write(
            folder,
            session,
            &[message(
                "user",
                &id,
                "2026-12-01T10:00:00.000Z",
                "/work/d",
                "vitrin",
            )],
        );
    }
    assert!(
        home.run(&["search", "vitrin", "--project", "Dükkan"])
            .starts_with("2 matches")
    );
    assert!(
        home.run(&["search", "vitrin", "--project", "dukkan"])
            .starts_with("1 match ")
    );
}

#[test]
fn the_plugin_and_the_program_have_the_same_version() {
    let manifest = include_str!("../.claude-plugin/plugin.json");
    let version = format!("\"version\": \"{}\"", env!("CARGO_PKG_VERSION"));
    assert!(
        manifest.contains(&version),
        "plugin.json should have {version}"
    );
}

#[test]
fn search_leaves_out_the_running_session_unless_asked() {
    let home = Home::new();
    let run = |args: &[&str]| {
        let output = home
            .command(args)
            .env("CLAUDE_CODE_SESSION_ID", BETA)
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    assert!(!run(&["search", "plan"]).contains("/work/blog"));
    assert!(run(&["search", "plan", "--include-current"]).contains("/work/blog"));
}

#[test]
fn search_shows_a_forked_message_once() {
    let home = Home::new();
    home.write(
        "-work-fork",
        "dddddddd-1",
        &[message(
            "user",
            "a1000000",
            "2026-12-01T10:00:00.000Z",
            "/work/shop",
            "Ödeme planı nasıl olmalı?",
        )],
    );
    assert!(
        home.run(&["search", "ödeme"])
            .starts_with("1 match in 1 session ")
    );
}

#[test]
fn search_says_what_it_does_not_show() {
    let home = Home::new();
    let out = home.run(&["search", "plan", "--per-session", "1"]);
    assert!(out.contains("+1 more in this session"), "{out}");
    let out = home.run(&["search", "plan", "--limit", "1"]);
    assert!(out.contains("1 more session not shown"), "{out}");
    let out = home.run(&["search", "nowhere"]);
    assert!(out.starts_with("No matches (2 sessions"), "{out}");
}

#[test]
fn secrets_are_neither_shown_nor_findable() {
    let home = Home::new();
    let out = home.run(&["search", "API_KEY"]);
    assert!(out.contains("API_KEY=[redacted]"), "{out}");
    assert!(
        home.run(&["search", "a1B2c3D4e5F6g7H8"])
            .starts_with("No matches")
    );
    assert!(!home.run(&["read", "bbbbbbbb", "--full"]).contains("a1B2"));
}

#[test]
fn read_shows_the_conversation_around_a_match() {
    let home = Home::new();
    let out = home.run(&["read", "aaaaaaaa:a2000000", "--before", "1", "--after", "0"]);
    assert!(out.contains("messages 1-2 of 3"), "{out}");
    assert!(out.contains("claude  <- match\nÖnce kartı"), "{out}");
    assert!(
        !out.contains("tamam") && !out.contains("ledger.rs"),
        "{out}"
    );
    assert!(
        out.contains("later:   session-recall read aaaaaaaa:a2000000"),
        "{out}"
    );
    assert!(!out.contains("earlier:"), "{out}");
}

#[test]
fn read_accepts_a_session_and_tool_references() {
    let home = Home::new();
    assert!(
        home.run(&["read", "aaaaaaaa", "--before", "1", "--after", "0"])
            .contains("tamam")
    );
    assert!(
        home.run(&["read", "aaaaaaaa:a3000000"])
            .contains("ledger.rs: plan table")
    );
}

#[test]
fn mistakes_get_a_clear_error() {
    let home = Home::new();
    assert!(
        home.fail(&["read", "ffffffff"])
            .contains("no session begins with")
    );
    assert!(
        home.fail(&["read", "aaaaaaaa:ffffffff"])
            .contains("no message ffffffff")
    );
    assert!(home.fail(&["read", "a"]).contains("too short"));
    assert!(home.fail(&["search", "??"]).contains("no words"));
    home.write("-work-twin", "aaaaaaaa-9", &[]);
    assert!(
        home.fail(&["read", "aaaaaaaa"])
            .contains("several sessions")
    );
}

#[test]
fn a_half_written_last_line_does_not_get_in_the_way() {
    let home = Home::new();
    let path = home
        .0
        .path()
        .join("projects/-work-shop")
        .join(format!("{ALPHA}.jsonl"));
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str(r#"{"type":"user","uuid":"a5"#);
    fs::write(&path, text).unwrap();
    assert!(home.run(&["search", "ödeme"]).starts_with("1 match"));
}
