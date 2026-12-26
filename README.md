# session-recall

A [Claude Code](https://code.claude.com) plugin that lets Claude search and read your past sessions. What you worked out in one session is there in the next.

> **You:** We settled on a redirect rule for the shop last month. Which one was it, and why?
>
> **Claude:** You chose a 308 from `www` to the bare domain (session "Domain setup", 14 November). A 301 was ruled out because it lets browsers turn a POST into a GET.

Claude Code already stores every session on your disk, but a new session cannot see the old ones. This plugin adds a small Rust program that searches them, and a skill that tells Claude when to use it.

## Install

You need [Rust](https://rustup.rs) 1.88 or later. In Claude Code:

```
/plugin marketplace add dorukozgen/session-recall
```

```
/plugin install session-recall@dorukozgen
```

The first search builds the program, which takes about half a minute. After that, just ask about earlier work, or type `/session-recall:recall` followed by what you are looking for.

To use the command in your own terminal as well:

```bash
cargo install --git https://github.com/dorukozgen/session-recall
```

## Use

```console
$ session-recall search redirect rule --project shop
2 matches in 1 session (135 sessions, 2.9 GB, 0.6 s)

~/code/shop  "Domain setup"
  2026-11-14 18:42  claude  7c1e09ab:5d20f3aa
    …a redirect rule with status 308 keeps the method, so the checkout POST survives…
  2026-11-14 18:40  user    7c1e09ab:91be44c0
    should www be a redirect rule or a second custom domain?

$ session-recall read 7c1e09ab:5d20f3aa
```

`search` finds messages that contain every word. Case and accents are ignored, and a word also matches longer words it begins. Messages where the words are close together come first, then the newest.

| Option | |
|---|---|
| `--project <text>` | Only projects whose path contains the text, `.` for the current folder |
| `--since <when>`, `--until <date>` | Only a period: `12h`, `30d`, `2w` or `2026-12-01` |
| `--from user\|claude` | Only one side of the conversation |
| `--tools` | Also search tool calls and their output |
| `--summaries` | Also search the summaries written when a session was compacted |
| `--limit`, `--per-session` | How many messages to show |

`read` shows the conversation around a match. Give it a session id alone to see how that session ended. `session-recall help read` lists its options.

## Privacy

- Everything runs on your computer. The program makes no network requests and never writes to your sessions.
- What Claude reads from an old session becomes part of the current conversation, like any file it opens.
- Text that looks like a password, key or token is replaced with `[redacted]`, and searching for such a value finds nothing. This is a safety net that works by pattern, not a guarantee.

## Good to know

- Only sessions on this computer are searched, and only as long as Claude Code keeps them (`cleanupPeriodDays`, 30 days by default).
- Subagent transcripts are not searched.
- The transcript format is internal to Claude Code and can change. Lines the program does not recognise are skipped.
- It is developed and tested on Linux. macOS should work but has not been tested yet, and Windows is not supported.

## Speed

Searching 135 sessions (2.9 GB) takes 0.6 seconds on a laptop with an Intel Core Ultra 5 125U, with the files already in the system's cache. There is no index to build or keep up to date. [How it works](docs/design.md) explains why.

## Develop

```bash
cargo test
cargo clippy --all-targets -- -D warnings
claude --plugin-dir .
```

`bin/session-recall` builds once per version. While changing the code, run `target/release/session-recall`, or delete `~/.cache/session-recall`.

## License

[MIT](LICENSE)
