# session-recall

A [Claude Code](https://code.claude.com) plugin that lets Claude search and read your past sessions. What you worked out in one session is there in the next.

> **You:** We settled on a redirect rule for the shop last month. Which one was it, and why?
>
> **Claude:** You chose a 308 from `www` to the bare domain (session "Domain setup", 14 November). A 301 was ruled out because it lets browsers turn a POST into a GET.

Claude Code already stores every session on your disk, but a new session cannot see the old ones. This plugin adds a small, fast program that searches them, and a skill that tells Claude when to use it.

## Install

In Claude Code:

```
/plugin marketplace add dorukozgen/session-recall
```

```
/plugin install session-recall@dorukozgen
```

Then start a new session and ask about earlier work, or type `/session-recall:recall` followed by what you are looking for.

The first use downloads a ready-made program of a few megabytes for your computer and checks it. You do not need Rust or anything else.

| System | Ready-made program | Tried on a real computer |
|---|---|---|
| Linux, Intel/AMD | yes | yes |
| Linux, ARM | yes | not yet |
| macOS, Apple Silicon and Intel | yes | not yet |
| Windows, with [Git for Windows](https://git-scm.com/downloads/win) | yes | not yet |

If the program does not run on your computer, or there is none for it (Alpine Linux, for example), it is built from source instead. That needs [Rust](https://rustup.rs) 1.88 or later. Please [open an issue](https://github.com/dorukozgen/session-recall/issues) when that happens on a system in the table.

To use the command in your own terminal as well, with Rust installed:

```bash
cargo install --git https://github.com/dorukozgen/session-recall
```

## Use

| Ask Claude | Command it runs |
|---|---|
| What did we decide about redirects? | `session-recall search redirect rule` |
| Which files did we change last in the shop, and why? | `session-recall files --project shop` |
| Which session was the domain setup in? | `session-recall list domain setup` |
| How did that session end? | `session-recall read 7c1e09ab` |

### Search and read

```console
$ session-recall search redirect rule --project shop
2 matches in 1 session (135 sessions, 2.9 GB, 0.9 s)

~/code/shop  "Domain setup"
  2026-11-14 18:42  claude  7c1e09ab:5d20f3aa
    …a redirect rule with status 308 keeps the method, so the checkout POST survives…
  2026-11-14 18:40  user    7c1e09ab:91be44c0
    should www be a redirect rule or a second custom domain?

$ session-recall read 7c1e09ab:5d20f3aa
```

`search` finds messages that contain every word. Case and accents are ignored, and a word also matches longer words it begins. Messages where the words are close together come first, then the newest. `read` shows the conversation around a match.

### Changed files

```console
$ session-recall files --project shop --limit 1
4 requests changed files (1 session, 12 MB, 0.0 s)

~/code/shop  "Coupons"
  2026-11-20 10:01  user    b2c3d4e5:0d4e8f21
    add a coupon field to the cart
      2026-11-20 10:19  edited      +42     -7  src/cart.rs
      2026-11-20 10:14  created    +118     -0  src/coupon.rs
```

Changes are grouped by the request they were made for. Edits, shell commands and subagents are covered. What you changed by hand is not.

### Options

| Option | For | |
|---|---|---|
| `--project <text>` | search, list, files | Only projects whose path contains the text, `.` for the current folder |
| `--since <when>`, `--until <date>` | search, list, files | Only a period: `12h`, `30d`, `2w` or `2026-12-01` |
| `--from user\|claude` | search | Only one side of the conversation |
| `--tools` | search, read | Also tool calls and their output |
| `--summaries` | search | Also the summaries written when a session was compacted |
| `--path <text>` | files | Only files whose path contains the text |

`session-recall help <command>` lists the rest.

## Privacy

- Everything runs on your computer. The program makes no network requests and never writes to your sessions. The one download, on first use, comes from this repository's releases and has to match [checksums.txt](checksums.txt).
- What Claude reads from an old session becomes part of the current conversation, like any file it opens.
- Text that looks like a password, key or token is replaced with `[redacted]`, and searching for such a value finds nothing. This is a safety net that works by pattern, not a guarantee.

## Good to know

- Only sessions on this computer are searched, and only as long as Claude Code keeps them (`cleanupPeriodDays`, 30 days by default).
- What subagents wrote is not searched. The files they changed are listed.
- The transcript format is internal to Claude Code and can change. Lines the program does not recognise are skipped.
- If you would rather not run a downloaded program, set `SESSION_RECALL_FROM_SOURCE=1` before starting Claude Code and it is built from source.

## Speed

On a laptop with an Intel Core Ultra 5 125U and a real history of 140 sessions (3 GB):

| | Claude Code's own session tools | session-recall |
|---|---:|---:|
| Search every session, tool output included | 4.8 s | **0.5 s** |
| List the sessions | 0.03 s | 0.06 s |
| Show how the largest session ended | 0.03 s | 0.05 s |
| Show which files were changed | not available | 0.4 s |

In four comparisons on the same day, the search was 3 to 10 times as fast. There is no index to build or keep up to date. [Benchmarks](docs/benchmarks.md) has all the numbers, how they were measured, and how to run them on your own history. [How it works](docs/design.md) explains why it is fast.

## Develop

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo bench
claude --plugin-dir .
```

`bin/session-recall` prepares the program once per version and keeps it in `~/.cache/session-recall`. While changing the code, run `target/release/session-recall` instead. `scripts/release.sh` builds the programs of a release.

## License

[MIT](LICENSE)
