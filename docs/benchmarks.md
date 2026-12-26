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

## Next to Claude Code itself

Claude Code can look into past sessions without this plugin. In a terminal it reads the transcripts with ordinary commands. In the desktop app (19.39161.7) it has tools to search, list and read sessions. Both were compared with session-recall 0.3.0, as released, on the same real history of 142 sessions and 3 GB, with the five questions from above.

### In real sessions, with and without the plugin

Claude (Sonnet) in auto mode, each question three times in a session of its own, by turns with the plugin and without. Median times.

| Question | Claude Code alone | Right | With session-recall | Right |
|---|---:|---:|---:|---:|
| Which files did we change last in a session? | 27.0 s | 3 of 3 | **6.3 s** | 3 of 3 |
| Which domain did you suggest? | 7.4 s | 0 of 3 | **5.3 s** | 3 of 3 |
| In which region did we test something, and did it work? | 7.1 s | 0 of 3 | **5.8 s** | 3 of 3 |
| Which session was a setup in, and how far did it get? | 73.3 s | 3 of 3 | **9.1 s** | 3 of 3 |
| Something that never came up | 10.8 s | 3 of 3 | 10.5 s | 3 of 3 |
| All 15, time in total | 375 s | 9 of 15 | **114 s** | 15 of 15 |
| Steps, mean | 2.9 | | 0.5 | |
| Cost of an answer, mean | $0.124 | | $0.099 | |

Where Claude Code alone was wrong, it said that it has no record and did not look any further. It never made anything up.

The questions were asked in an empty folder, not in the project they are about. In that project, Claude Code alone would probably have looked in the right place first.

### In the desktop app, with its session tools

One subagent (Claude Sonnet) for each question and each set of tools, once. Hooks do not run for subagents, so this is session-recall without its automatic part: Claude read the skill and ran the command.

| Question | The app's tools | session-recall |
|---|---:|---:|
| Which files did we change last in a session? | 16.7 s, 8 of 9 files | **9.4 s**, all 9 |
| Which domain did you suggest? | 17.3 s | **8.1 s** |
| In which region did we test something, and did it work? | 13.4 s | **8.2 s** |
| Which session was a setup in, and how far did it get? | 15.0 s | **11.3 s** |
| Something that never came up | 19.1 s | **9.2 s** |
| All five | 81.7 s | **46.1 s** |
| of which waiting for the tools | 37.2 s | 0.7 s |
| Read by Claude | 86 KB | 45 KB |

All answers were right, apart from the file that is missing in the first one. The subagent said that it was not sure about that file.

### Operation by operation

A subagent called both by turns, one call at a time, for three rounds. The times are from its log and run from the call to the result, so they are what Claude waits for. Medians, with the fastest and the slowest.

| | The app's tools | session-recall | Sessions found |
|---|---:|---:|---:|
| Search for two words, three such searches | 7.02 s (4.22-9.02) | **0.11 s** (0.09-1.83) | 9, 3, 1 and 20, 14, 13 |
| two words in Turkish | 1.77 s (1.73-1.99) | **0.09 s** (0.09-0.09) | 4 and 7 |
| a word that is in many sessions | 0.76 s (0.65-0.91) | **0.16 s** (0.15-0.26) | 20 and 56 |
| the name of a place | 1.86 s (1.79-2.96) | **0.10 s** (0.09-0.15) | 12 and 36 |
| an error message | 1.90 s (1.87-2.78) | **0.10 s** (0.10-0.13) | 14 and 29 |
| a word that is nowhere | 3.59 s (3.52-4.58) | **0.09 s** (0.09-0.10) | none |
| All 24 searches | 3.24 s (0.65-9.02) | **0.10 s** (0.09-1.83) | |
| List 5 sessions | 0.04 s (0.04-0.04) | 0.05 s (0.04-0.06) | |
| List 50 sessions | 0.09 s (0.07-0.10), 21 KB | 0.06 s (0.05-0.07), 6 KB | |
| Show how a session ended, 51 MB | 0.03 s (0.02-0.05) | 0.07 s (0.06-0.07) | |
| the same, 68 MB | 0.11 s (0.03-1.09) | 0.06 s (0.05-0.08) | |
| the same, 1.5 GB | 0.03 s (0.03-0.04) | 0.07 s (0.06-0.09) | |
| Show what was said earlier | 0.03 s (0.03-0.05) | 0.04 s (0.04-0.05) | |
| A command that does nothing | | 0.04 s (0.03-0.06) | |

Tool output was searched in both. The last row is what running any command costs Claude, and most of what session-recall takes for lists and for the end of a session. There the app is as fast or a little faster.

Not every session that the app does not find is a miss: its tools only know the sessions of the app, show 20 at most and say that a slow search can leave some out. They have no option to search one project, to find a session by its name or to show which files were changed, and a search does not say where in a session the match is.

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
- The time of an answer depends on how busy Anthropic's servers are. The runs with and without the plugin took turns, so that this affects both, but three runs of a question are few.
- Claude Code's tools do things this program cannot, such as showing which sessions are running and sending them a message.
- ARM, macOS and Windows have not been measured.
