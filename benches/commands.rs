//! Times every command from start to finish, the way Claude runs it.
//!
//! ```text
//! cargo bench                          a made-up history of 1 GB
//! cargo bench -- --size 3000           a made-up history of 3000 MB
//! cargo bench -- --mine redirect rule  your own history, searched for these words
//! ```
//!
//! The made-up history is the same on every run and is shaped like a real one:
//! a few huge sessions among many small ones, and very little conversation
//! among pictures, tool output and bookkeeping. What a command prints is
//! checked, so a fast wrong answer does not count. With `--mine` nothing from
//! your sessions is printed, only times.

#![allow(
    clippy::unwrap_used,
    reason = "a failed setup should stop the benchmark"
)]

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufWriter, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use jiff::Timestamp;

/// Each command runs once to warm up, and then this often.
const RUNS: usize = 9;
const SESSIONS: usize = 100;
/// With less, the sessions are too short for what is checked.
const LEAST_MEGABYTES: usize = 20;
/// Tool calls for each request, and lines that hold neither messages nor tools.
const TOOL_CALLS: usize = 25;
const OTHER_LINES: usize = 28;
/// Two words that appear in the made-up history only where they are planted.
const NEEDLE: &str = "copper lantern";
/// The sessions whose conversation holds the needle, and those whose tool output does.
const SAID_IN: [usize; 3] = [0, 10, 60];
const PRINTED_IN: [usize; 5] = [0, 1, 5, 20, 80];

const ASKS_FOR_SESSIONS: (&str, &str) = (
    "hook, a message that asks for sessions",
    "Which sessions did I have open yesterday?",
);

fn main() {
    // Cargo adds `--bench` itself.
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| arg != "--bench")
        .collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => bench_made_up(1000),
        ["--size", size] => match size.parse() {
            Ok(megabytes) if megabytes >= LEAST_MEGABYTES => bench_made_up(megabytes),
            _ => stop(&format!(
                "--size takes megabytes, at least {LEAST_MEGABYTES}"
            )),
        },
        ["--mine", words @ ..] if !words.is_empty() => bench_mine(words),
        _ => stop("usage: cargo bench [-- --size <megabytes> | -- --mine <words>...]"),
    }
}

fn stop(message: &str) {
    eprintln!("{message}");
    std::process::exit(1);
}

fn bench_made_up(megabytes: usize) {
    let home = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    eprintln!("writing {SESSIONS} sessions, {megabytes} MB in total...");
    write_history(home.path(), megabytes * 1_000_000);

    let largest = session_id(0);
    let largest = &largest[..8];
    let around = format!("{largest}:{}", &needle_id(0)[..8]);
    let bench = Bench::new(Some(home.path()));
    println!(
        "{SESSIONS} sessions, {megabytes} MB, {} threads\n",
        threads()
    );
    print_header();
    bench.time_first(&["search", NEEDLE], "3 matches in 3 sessions");
    bench.time("search", &["search", NEEDLE], "3 matches in 3 sessions");
    bench.time(
        "search --tools",
        &["search", NEEDLE, "--tools"],
        "8 matches in 7 sessions",
    );
    bench.time(
        "search --project (1 session)",
        &["search", NEEDLE, "--project", "project-10"],
        "1 match in 1 session",
    );
    bench.time(
        "recall",
        &["recall", "where is the copper lantern?"],
        NEEDLE,
    );
    bench.time("list", &["list"], "100 sessions");
    bench.time(
        "list <name>",
        &["list", "session", "number", "42"],
        "1 session ",
    );
    bench.time(
        "read, end of the largest session",
        &["read", largest],
        "the last 16 messages",
    );
    bench.time("read, around a match in it", &["read", &around], NEEDLE);
    bench.time(
        "files, largest session",
        &["files", largest],
        "requests changed files (1 session",
    );
    bench.time(
        "files, every session",
        &["files"],
        "requests changed files (100 sessions",
    );
    bench.time_hook(
        "hook, a message that points back",
        "Where did we put the copper lantern?",
        NEEDLE,
    );
    bench.time_hook(
        ASKS_FOR_SESSIONS.0,
        ASKS_FOR_SESSIONS.1,
        "20 of 100 sessions",
    );
    bench.time_hook("hook, any other message", "Fix the failing test.", "");
}

fn bench_mine(words: &[&str]) {
    let bench = Bench::new(None);
    let list = bench.run(&["list", "--limit", "1"], "").0;
    println!(
        "{}, {} threads\n",
        list.split(" (").next().unwrap(),
        threads()
    );
    let newest = list.lines().nth(2).and_then(|line| line.split("  ").nth(1));
    let newest = newest.unwrap_or_default();
    let search: Vec<&str> = [&["search"], words].concat();
    let search_tools: Vec<&str> = [&["search", "--tools"], words].concat();
    let recall: Vec<&str> = [&["recall"], words].concat();
    print_header();
    bench.time_first(&search, "");
    bench.time("search", &search, "");
    bench.time("search --tools", &search_tools, "");
    bench.time("recall", &recall, "");
    bench.time("list", &["list"], "session");
    bench.time("read, end of the newest session", &["read", newest], newest);
    bench.time("files, every session", &["files"], "");
    let question = format!("Do you remember {}?", words.join(" "));
    bench.time_hook("hook, a message that points back", &question, "");
    bench.time_hook(ASKS_FOR_SESSIONS.0, ASKS_FOR_SESSIONS.1, "active last");
    bench.time_hook("hook, any other message", "Fix the failing test.", "");
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

fn print_header() {
    println!("| Command | Median | Fastest | Slowest |\n|---|---:|---:|---:|");
}

struct Bench<'a> {
    /// The folder to use in place of `~/.claude`.
    home: Option<&'a Path>,
    /// Where the index goes. The one in everyday use is left alone.
    cache: tempfile::TempDir,
}

impl<'a> Bench<'a> {
    fn new(home: Option<&'a Path>) -> Self {
        let cache = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        Self { home, cache }
    }

    /// Times a command and prints a row of the table.
    fn time(&self, name: &str, args: &[&str], expected: &str) {
        self.time_with_input(name, args, "", expected);
    }

    /// Times what happens when a message is sent.
    fn time_hook(&self, name: &str, message: &str, expected: &str) {
        let message = sonic_rs::to_string(message).unwrap();
        let event = format!(r#"{{"hook_event_name":"UserPromptSubmit","prompt":{message}}}"#);
        self.time_with_input(name, &["hook"], &event, expected);
    }

    fn time_with_input(&self, name: &str, args: &[&str], input: &str, expected: &str) {
        let (output, _) = self.run(args, input);
        assert!(
            output.contains(expected),
            "{args:?} should print {expected:?}, not:\n{output}"
        );
        print_row(name, (0..RUNS).map(|_| self.run(args, input).1).collect());
    }

    /// Times a search that has to look at everything, because nothing is known yet.
    fn time_first(&self, args: &[&str], expected: &str) {
        let first = || {
            for file in fs::read_dir(self.cache.path()).unwrap() {
                fs::remove_dir_all(file.unwrap().path()).unwrap();
            }
            let (output, time) = self.run(args, "");
            assert!(output.contains(expected), "{output}");
            time
        };
        print_row("the very first search", (0..3).map(|_| first()).collect());
    }

    fn run(&self, args: &[&str], input: &str) -> (String, Duration) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_session-recall"));
        command
            .args(args)
            .env("XDG_CACHE_HOME", self.cache.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(home) = self.home {
            command.env("CLAUDE_CONFIG_DIR", home);
        }
        let started = Instant::now();
        let mut process = command.spawn().unwrap();
        // A command that does not read its input may be gone already.
        let _ = process.stdin.take().unwrap().write_all(input.as_bytes());
        let output = process.wait_with_output().unwrap();
        let time = started.elapsed();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        (String::from_utf8(output.stdout).unwrap(), time)
    }
}

fn print_row(name: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let [median, fastest, slowest] = [times.len() / 2, 0, times.len() - 1]
        .map(|index| format!("{} ms", times[index].as_millis()));
    println!("| {name} | {median} | {fastest} | {slowest} |");
}

/// Numbers that look random but are the same on every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % limit as u64).unwrap()
    }

    /// Returns something the size of a screenshot.
    fn picture(&mut self) -> String {
        let length = 40_000 + self.below(90_000);
        let mut picture = String::with_capacity(length + 16);
        while picture.len() < length {
            let _ = write!(picture, "{:016x}", self.next());
        }
        picture
    }

    /// Appends words, escaped as they are inside a JSON string.
    fn write_text(&mut self, text: &mut String, length: usize) {
        const WORDS: [&str; 16] = [
            "session",
            "file",
            "the",
            "function",
            "returns",
            "value",
            "error:",
            "src/main.rs",
            "ölçüm",
            "değişiklik",
            "çalıştır",
            "güncelle",
            "\\n",
            "\\\"quoted\\\"",
            "index",
            "let",
        ];
        let end = text.len() + length;
        while text.len() < end {
            text.push_str(WORDS[self.below(WORDS.len())]);
            text.push(' ');
        }
    }
}

fn session_id(session: usize) -> String {
    format!("{session:08x}-0000-4000-8000-000000000000")
}

fn needle_id(session: usize) -> String {
    format!("{:08x}-aaaa-4000-8000-000000000000", 0xfeed_0000 + session)
}

fn write_history(home: &Path, bytes: usize) {
    // The largest session holds almost half of everything and the median one a
    // thousandth, as in the history this program was written for.
    let weight = |session: usize| 1.0 / f64::from(u32::try_from(session + 1).unwrap()).powf(1.6);
    let total: f64 = (0..SESSIONS).map(weight).sum();
    for session in 0..SESSIONS {
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the size only has to be about right"
        )]
        let size = (bytes as f64 * weight(session) / total) as usize;
        let folder = home.join(format!("projects/-home-user-project-{session}"));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(session_id(session)).with_extension("jsonl");
        write_session(&path, session, size);
    }
}

fn write_session(path: &Path, session: usize, size: usize) {
    let mut file = BufWriter::new(File::create(path).unwrap());
    let mut random = Random(0x9e37_79b9_7f4a_7c15 ^ (session as u64 + 1));
    let mut lines = Lines {
        session,
        count: 0,
        second: 1_767_225_600 + i64::try_from(session).unwrap() * 200_000,
    };
    let (mut written, mut is_said, mut is_printed) = (0, false, false);
    let mut out = String::new();
    while written < size || !is_said {
        out.clear();
        // The needle goes into the middle, where neither end of the file gives it away.
        let is_past_middle = written >= size / 2;
        let needle = (is_past_middle && !is_said).then(|| {
            is_said = true;
            SAID_IN.contains(&session)
        });
        lines.request(&mut out, &mut random, needle == Some(true));
        for step in 0..TOOL_CALLS {
            let needle = is_past_middle && !is_printed;
            is_printed |= needle;
            lines.tool_call(
                &mut out,
                &mut random,
                step,
                needle && PRINTED_IN.contains(&session),
            );
        }
        for _ in 0..OTHER_LINES {
            lines.other(&mut out, &mut random);
        }
        lines.answer(&mut out, &mut random);
        lines.name(&mut out);
        file.write_all(out.as_bytes()).unwrap();
        written += out.len();
    }
    // As if it had been written when it happened, because `list` goes by that.
    let end = Duration::from_secs(u64::try_from(lines.second).unwrap());
    let file = file.into_inner().unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + end).unwrap();
}

/// Writes the lines of one session, each a second after the one before.
struct Lines {
    session: usize,
    count: usize,
    second: i64,
}

impl Lines {
    fn begin(&mut self, out: &mut String, kind: &str, id: Option<String>) {
        self.count += 1;
        self.second += 1;
        let id = id.unwrap_or_else(|| {
            format!(
                "{:08x}-{:04x}-4000-8000-000000000000",
                self.count, self.session
            )
        });
        let time = Timestamp::from_second(self.second).unwrap();
        let session = self.session;
        let _ = write!(
            out,
            r#"{{"type":"{kind}","uuid":"{id}","timestamp":"{time}","cwd":"/home/user/project-{session}","version":"2.1.0","message":{{"role":"{kind}","content":["#
        );
    }

    /// Claude Code writes the name of a session before and after each answer.
    fn name(&self, out: &mut String) {
        let session = self.session;
        let _ = writeln!(
            out,
            r#"{{"type":"custom-title","customTitle":"session number {session}","sessionId":"{}"}}"#,
            session_id(session)
        );
    }

    fn request(&mut self, out: &mut String, random: &mut Random, has_needle: bool) {
        let session = self.session;
        self.name(out);
        self.begin(out, "user", has_needle.then(|| needle_id(session)));
        out.push_str(r#"{"type":"text","text":""#);
        let length = 40 + random.below(400);
        random.write_text(out, length);
        if has_needle {
            out.push_str(NEEDLE);
        }
        out.push_str("\"}]}}\n");
    }

    fn tool_call(&mut self, out: &mut String, random: &mut Random, step: usize, has_needle: bool) {
        self.begin(out, "assistant", None);
        out.push_str(r#"{"type":"tool_use","name":"Bash","input":{"command":""#);
        let length = 50 + random.below(500);
        random.write_text(out, length);
        out.push_str("\"}}]}}\n");

        // What a tool returned is stored twice: for Claude, and for the screen.
        self.begin(out, "user", None);
        if step == TOOL_CALLS / 2 {
            let picture = random.picture();
            let _ = writeln!(
                out,
                r#"{{"type":"tool_result","content":[{{"type":"image","source":{{"type":"base64","data":"{picture}"}}}}]}}]}},"toolUseResult":{{"type":"image","file":{{"base64":"{picture}"}}}}}}"#
            );
            return;
        }
        out.push_str(r#"{"type":"tool_result","content":""#);
        // Most results are short, and a few hold a whole file.
        let length = if random.below(20) == 0 { 16_000 } else { 800 };
        let length = 100 + random.below(length);
        random.write_text(out, length);
        if has_needle {
            out.push_str(NEEDLE);
        }
        out.push_str(r#""}]},"toolUseResult":{"stdout":""#);
        let length = length + random.below(6_000);
        random.write_text(out, length);
        out.push_str("\",\"stderr\":\"\"");
        if step.is_multiple_of(16) {
            let path = format!(
                "/home/user/project-{}/src/{}.rs",
                self.session,
                random.below(60)
            );
            let _ = write!(
                out,
                r#","bashEditDiff":{{"files":[],"moreFiles":1,"changedFiles":["{path}"],"changedLines":[{{"added":3,"removed":1}}]}}"#
            );
        }
        out.push_str("}}\n");
    }

    fn other(&mut self, out: &mut String, random: &mut Random) {
        self.count += 1;
        let _ = write!(
            out,
            r#"{{"type":"attachment","uuid":"{:08x}-ffff","attachment":{{"type":"edited_text_file","snippet":""#,
            self.count
        );
        let length = random.below(14_000);
        random.write_text(out, length);
        out.push_str("\"}}\n");
    }

    fn answer(&mut self, out: &mut String, random: &mut Random) {
        self.begin(out, "assistant", None);
        out.push_str(r#"{"type":"text","text":""#);
        let length = 200 + random.below(1500);
        random.write_text(out, length);
        out.push_str("\"}]}}\n");
    }
}
