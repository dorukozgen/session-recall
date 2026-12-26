# Benchmarks

Measured on 26 December 2026 with session-recall 0.3.0, on a laptop with an Intel Core Ultra 5 125U (14 threads), 30 GB of memory and Linux. Other programs were running at the time, so small differences mean nothing.

## Answering a question

This is what counts, and what version 0.3.0 was made for. Claude (Sonnet) was asked five questions about earlier work, each three times in a session of its own, in auto mode and with a real history of 142 sessions. The two versions were measured an hour and a half apart. No session could see the answer of another.

| Question | 0.2.1 | | 0.3.0 | |
|---|---:|---:|---:|---:|
| Which files did we change last in a session? | 10.9 s | 2.3 steps | **5.7 s** | 0 steps |
| Which domain did you suggest? | 12.6 s | 3.3 steps | **5.7 s** | 0 steps |
| In which region did we test something, and did it work? | 14.5 s | 3.7 steps | **6.6 s** | 0 steps |
| Which session was a setup in, and how far did it get? | 13.7 s | 3.0 steps | **11.0 s** | 0.3 steps |
| Something that never came up | 12.7 s | 3.0 steps | **8.8 s** | 2.0 steps |
| All, median time and mean steps | 12.9 s | 3.1 steps | **6.6 s** | 0.5 steps |

A step is a skill opened or a command run. All 30 answers were right, and the ones to the last question said that there is nothing.

With 0.3.0 what fits is in front of Claude before it starts. The time that is left is Claude reading and writing, and does not depend on this program any more.

## Next to Claude Code's own session tools

In the Claude desktop app (19.39161.7), Claude Code has tools of its own to search, list and read sessions. Here both do the same work on the same real history of 3 GB.

A subagent (Claude Sonnet) called them in turn, one call at a time, for nine rounds. The times are from its log and run from the call to the result, so they are what Claude waits for.

| | Claude Code | session-recall 0.2.1 | session-recall 0.3.0 |
|---|---:|---:|---:|
| Search every session, tool output included | 6.03 s (3.84-10.59) | 0.49 s (0.47-2.55) | **0.11 s** (0.09-0.84) |
| List the sessions | 0.03 s (0.03-0.07) | 0.06 s (0.05-0.06) | 0.04 s (0.04-0.13) |
| Show how the largest session ended, 1.5 GB | 0.03 s (0.03-0.05) | 0.05 s (0.05-0.08) | 0.06 s (0.05-0.09) |
| A command that does nothing | | 0.05 s (0.04-0.06) | 0.04 s (0.03-0.05) |

The last row is what running any command costs Claude. It is most of what listing sessions and reading the end of one take. The numbers for 0.2.1 are from a round of its own, three hours earlier.

The searches were for three pairs of words. Claude Code found 9, 3 and 1 sessions, session-recall 20, 14 and 13. Not all of that is a miss: Claude Code's tools only know the sessions of the app, and say that a slow search can leave some out. Those tools have no option to search one project, to find a session by its name or to show which files were changed, and a search does not say where in a session the match is.

Claude Code took between 1.8 and 10.6 seconds for these searches over the day, and session-recall 0.2.1 between 0.5 and 2.6. So how many times as fast one is as the other depends on when you look. The order of magnitude does not.

### Auto mode

In auto mode Claude Code checks a command before it runs. In a session of its own, `session-recall list` then took this long, from the call to the result:

| | Claude Haiku | Claude Sonnet |
|---|---:|---:|
| Default mode | 0.07 to 0.17 s | 0.06 to 0.16 s |
| Auto mode | 0.81 to 0.97 s | 0.52 to 1.59 s |
| Auto mode, with the permission rule `Bash(session-recall *)` | 0.04 to 0.13 s | 0.04 to 0.13 s |
| Auto mode, a tool of an MCP server that is marked as read-only | 0.58 to 0.59 s | 0.48 to 0.57 s |

Subagents in the desktop app did not have to wait for this with Sonnet, which is why the table above does not show it. What the plugin adds by itself is not a command, so it is never held up.

## Commands

```bash
cargo bench                           # a made-up history of 1 GB
cargo bench -- --size 3000            # a made-up history of 3000 MB
cargo bench -- --mine redirect rule   # your own history, searched for these words
```

Every command is started as a program of its own, as Claude does it, and runs once to warm up and nine times for the table. What it prints is checked against what is known to be in the made-up history. With `--mine`, only times are printed and nothing from your sessions.

Median times. The real history has 141 sessions, and 1.6 GB of transcripts of subagents on top of its 3 GB, which only `files` reads.

| Command | Made up, 1 GB | Made up, 3 GB | Real, 3 GB |
|---|---:|---:|---:|
| The very first `search` | 406 ms | 1370 ms | 1585 ms |
| `search` | 17 ms | 31 ms | 24 ms |
| `search --tools` | 158 ms | 476 ms | 154 ms |
| `search --project`, one session | 11 ms | 14 ms |  |
| `recall` | 20 ms | 46 ms | 45 ms |
| `list` | 52 ms | 90 ms | 28 ms |
| `list <name>` | 54 ms | 74 ms |  |
| `read`, end of a session | 33 ms | 35 ms | 29 ms |
| `read`, around a match in the largest | 15 ms | 25 ms |  |
| `files`, largest session | 19 ms | 44 ms |  |
| `files`, every session | 30 ms | 65 ms | 82 ms |
| A message that points to earlier work | 22 ms | 41 ms | 25 ms |
| Any other message | 6 ms | 7 ms | 5 ms |

The first search looks at every line and builds the index. It was measured three times, each without an index and without a run to warm up. After that, only what is new is looked at. When there is more than 500 MB of that, a message does not wait for it: it is looked at in the background, and that message gets nothing.

These times are with the files in the system's cache. With none of them there, as after a restart, a message that points to earlier work took 350 ms on the real history, `search` 330 ms and `search --tools` 1050 ms.

[`benches/commands.rs`](../benches/commands.rs) writes the made-up history, the same one on every run. It is shaped like the real one that this program was developed on:

| | Real | Made up |
|---|---:|---:|
| Bytes per line | 6,216 | 6,234 |
| Messages per MB | 4.0 | 4.0 |
| Conversation | 0.28% | 0.23% |
| Tool calls and output, as text | 6.7% | 5.6% |
| Pictures | 17.2% | 16.8% |
| Lines that are neither messages nor tool results | 39.0% | 39.5% |
| Share of the largest session | 51% | 44% |

## What this does not show

- It was measured by the author of session-recall, on one computer.
- There are only five questions, and all of them clearly point to earlier work. When a message does not, Claude has to open the skill first, which takes it 2 to 3 seconds more.
- Claude Code's tools do things this program cannot, such as showing which sessions are running and sending them a message.
- ARM, macOS and Windows have not been measured.
