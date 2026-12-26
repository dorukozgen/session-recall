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
            .env("XDG_CACHE_HOME", self.0.path().join("cache"))
            .env("TZ", "UTC")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_PLUGIN_OPTION_AUTOMATIC");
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

/// A result line of a tool that changed files, as (path, kind) pairs.
fn changed(id: &str, time: &str, files: &[(&str, &str)]) -> String {
    let list = |kind: &str| {
        let paths: Vec<String> = files
            .iter()
            .filter(|file| kind.is_empty() || file.1 == kind)
            .map(|file| format!("{:?}", file.0))
            .collect();
        paths.join(",")
    };
    let lines = vec![r#"{"added":2,"removed":1}"#; files.len()].join(",");
    format!(
        r#"{{"type":"user","uuid":"{id}-x","timestamp":"{time}","cwd":"/work/shop","message":{{"content":[{{"type":"tool_result","content":"ok"}}]}},"toolUseResult":{{"stdout":"","bashEditDiff":{{"files":[],"moreFiles":{},"changedFiles":[{}],"changedLines":[{lines}],"createdFiles":[{}],"deletedFiles":[{}]}}}}}}"#,
        files.len(),
        list(""),
        list("created"),
        list("deleted"),
    )
}

/// Two requests: the first makes two files, the second changes one of them.
fn home_with_changes() -> Home {
    let home = Home(tempfile::tempdir().unwrap());
    let ask = |id: &str, time: &str, text: &str| message("user", id, time, "/work/shop", text);
    home.write(
        "-work-shop",
        ALPHA,
        &[
            title("Checkout work"),
            ask("a1000000", "2026-12-01T10:00:00.000Z", "build the cart"),
            changed(
                "a2000000",
                "2026-12-01T10:05:00.000Z",
                &[
                    ("/work/shop/src/cart.rs", "created"),
                    ("/work/shop/src/old.rs", "deleted"),
                    ("/work/shop/try.rs", "created"),
                    ("/tmp/scratch.txt", "created"),
                ],
            ),
            changed(
                "a3000000",
                "2026-12-01T10:06:00.000Z",
                &[("/work/shop/try.rs", "deleted")],
            ),
            ask("a4000000", "2026-12-02T10:00:00.000Z", "add a coupon field"),
            changed(
                "a5000000",
                "2026-12-02T10:01:00.000Z",
                &[("/work/shop/src/cart.rs", "edited")],
            ),
            changed(
                "a6000000",
                "2026-12-02T10:02:00.000Z",
                &[("/work/shop/src/cart.rs", "edited")],
            ),
        ],
    );
    home
}

#[test]
fn files_shows_what_each_request_changed_newest_first() {
    let out = home_with_changes().run(&["files"]);
    assert!(
        out.starts_with("2 requests changed files (1 session"),
        "{out}"
    );
    assert!(out.contains("/work/shop  \"Checkout work\""), "{out}");
    let newest = "  2026-12-02 10:00  user    aaaaaaaa:a4000000\n    add a coupon field\n      2026-12-02 10:02  edited       +4     -2  src/cart.rs\n";
    assert!(out.contains(newest), "{out}");
    assert!(
        out.find("coupon").unwrap() < out.find("build the cart").unwrap(),
        "{out}"
    );
    assert!(out.contains("created      +2     -1  src/cart.rs"), "{out}");
    assert!(out.contains("deleted      +2     -1  src/old.rs"), "{out}");
    assert!(
        !out.contains("try.rs"),
        "made and removed for one request: {out}"
    );
    assert!(
        !out.contains("scratch"),
        "temporary files are left out: {out}"
    );
}

#[test]
fn files_can_be_narrowed() {
    let home = home_with_changes();
    let first = home.run(&["files", "--limit", "1"]);
    assert!(
        first.contains("coupon") && !first.contains("build the cart"),
        "{first}"
    );
    assert!(first.contains("1 earlier request not shown"), "{first}");
    let old = home.run(&["files", "--path", "OLD"]);
    assert!(
        old.contains("build the cart") && !old.contains("coupon"),
        "{old}"
    );
    let until = home.run(&["files", "aaaaaaaa", "--until", "2026-12-01"]);
    assert!(until.starts_with("1 request changed files"), "{until}");
    assert!(
        home.run(&["files", "--project", "blog"])
            .starts_with("No changed files")
    );
}

#[test]
fn files_includes_the_work_of_subagents() {
    let home = home_with_changes();
    home.write(
        &format!("-work-shop/{ALPHA}/subagents"),
        "agent-1",
        &[changed(
            "e1000000",
            "2026-12-02T10:01:30.000Z",
            &[("/work/shop/src/coupon.rs", "created")],
        )],
    );
    let out = home.run(&["files", "aaaaaaaa", "--limit", "1"]);
    assert!(
        out.contains("src/coupon.rs") && out.contains("add a coupon field"),
        "{out}"
    );
    assert!(
        home.run(&["list"]).starts_with("1 session "),
        "a subagent is not a session"
    );
}

#[test]
fn files_counts_the_changes_of_a_fork_once() {
    let home = home_with_changes();
    let folder = home.0.path().join("projects/-work-shop");
    fs::copy(
        folder.join(format!("{ALPHA}.jsonl")),
        folder.join("ffffffff-1.jsonl"),
    )
    .unwrap();
    assert!(
        home.run(&["files"])
            .starts_with("2 requests changed files (2 sessions")
    );
}

#[test]
fn list_shows_sessions_newest_first() {
    let out = Home::new().run(&["list"]);
    assert!(out.starts_with("2 sessions ("), "{out}");
    let shop = "2026-12-01 10:03  aaaaaaaa     1 KB  /work/shop  \"Checkout work\"";
    assert!(out.contains(shop), "{out}");
    let blog = out.find("/work/blog  plan for the blog").unwrap();
    assert!(blog < out.find(shop).unwrap(), "{out}");
}

#[test]
fn list_finds_a_session_by_its_name() {
    let home = Home::new();
    assert!(
        home.run(&["list", "checkout", "work"])
            .starts_with("1 session ")
    );
    assert!(home.run(&["list", "nowhere"]).starts_with("0 sessions "));
    assert!(
        home.run(&["list", "--since", "2026-12-05"])
            .starts_with("1 session ")
    );
    assert!(
        home.run(&["list", "--limit", "1"])
            .contains("1 earlier session not shown")
    );
}

/// A session of a few megabytes: a name at the very start, many messages, and
/// at the end a long stretch of lines that hold none.
fn home_with_a_long_session() -> Home {
    let home = Home(tempfile::tempdir().unwrap());
    let mut lines = vec![title("Long haul")];
    for n in 0..3000 {
        let time = format!("2026-12-01T{:02}:{:02}:00.000Z", n / 60 % 24, n % 60);
        let time = time.replace("-01T", &format!("-{:02}T", 1 + n / 1440));
        let text = format!("message number {n} {}", "x".repeat(300));
        lines.push(message(
            "user",
            &format!("{n:08}"),
            &time,
            "/work/long",
            &text,
        ));
    }
    let filler = format!(r#"{{"type":"other","data":"{}"}}"#, "y".repeat(1000));
    lines.extend(std::iter::repeat_n(filler, 900));
    home.write("-work-long", ALPHA, &lines);
    home
}

#[test]
fn read_shows_the_end_of_a_long_session() {
    let home = home_with_a_long_session();
    let out = home.run(&["read", "aaaaaaaa", "--before", "2", "--after", "1"]);
    assert!(out.contains("\nthe last 3 messages\n"), "{out}");
    assert!(
        !out.contains("number 2996 ") && out.contains("number 2997 "),
        "{out}"
    );
    assert!(out.contains("number 2999 "), "{out}");
    assert!(
        out.contains("earlier: session-recall read aaaaaaaa:00002997"),
        "{out}"
    );
    let all = home.run(&["read", "aaaaaaaa", "--before", "5000"]);
    assert!(
        all.contains("\nmessages 1-3000 of 3000\n"),
        "{}",
        &all[..200]
    );
}

#[test]
fn list_finds_a_name_and_a_first_message_far_from_the_end() {
    let home = home_with_a_long_session();
    let out = home.run(&["list"]);
    assert!(out.contains("2026-12-03 01:59  aaaaaaaa"), "{out}");
    assert!(out.contains("/work/long  \"Long haul\""), "{out}");
    assert!(home.run(&["list", "number", "0"]).starts_with("1 session "));
    assert!(
        home.run(&["list", "number", "2999"])
            .starts_with("0 sessions ")
    );
}
