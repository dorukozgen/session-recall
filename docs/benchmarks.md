# Benchmarks

Measured on 26 December 2026 with session-recall 0.2.1, on a laptop with an Intel Core Ultra 5 125U (14 threads), 30 GB of memory and Linux. Other programs were running at the time, so small differences mean nothing.

## Run it yourself

```bash
cargo bench                           # a made-up history of 1 GB
cargo bench -- --size 3000            # a made-up history of 3000 MB
cargo bench -- --mine redirect rule   # your own history, searched for these words
```

Every command is started as a program of its own, as Claude does it, and runs once to warm up and nine times for the table. What it prints is checked against what is known to be in the made-up history. With `--mine`, only times are printed and nothing from your sessions.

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

## Commands

Median times of nine runs. The real history has 140 sessions.

| Command | Made up, 1 GB | Made up, 3 GB | Real, 3 GB |
|---|---:|---:|---:|
| `search` | 125 ms | 777 ms | 449 ms |
| `search --tools` | 435 ms | 1194 ms | 863 ms |
| `search --project`, one session | 26 ms | 43 ms | 29 ms |
| `list` | 47 ms | 47 ms | 31 ms |
| `list <name>` | 50 ms | 50 ms | 40 ms |
| `read`, end of the largest session | 23 ms | 22 ms | 22 ms |
| `read`, around a match in it | 123 ms | 331 ms | 263 ms |
| `files`, largest session | 147 ms | 390 ms | 366 ms |
| `files`, every session | 301 ms | 866 ms | 1503 ms |

`search` and `files` read everything, so their time grows with the history. `list` and the end of a session do not. The real history also has the transcripts of subagents, 1.6 GB of them, which only `files` reads.

These times are with the files in the system's cache. The first search after a restart has to get them from the disk: on the real history that took 1.3 seconds, where the next one took 0.5 to 0.7. The runs follow each other without a pause, which slows a laptop down; a single search is often faster than the table says.

## Next to Claude Code's own session tools

In the Claude desktop app (19.39161.7), Claude Code has tools of its own to search, list and read sessions. Here both do the same work on the same real history.

A subagent (Claude Sonnet) called them in turn, one call at a time, for nine rounds. The times are from its log and run from the call to the result, so they are what Claude waits for. This needs a running session, so `cargo bench` cannot repeat it.

| | Claude Code | session-recall |
|---|---:|---:|
| Search every session, tool output included | 4.78 s (3.72-8.49) | **0.49 s** (0.47-2.55) |
| List the sessions | **0.03 s** (0.03-0.04) | 0.06 s (0.05-0.06) |
| Show how the largest session ended, 1.5 GB | **0.03 s** (0.03-0.42) | 0.05 s (0.05-0.08) |
| Search in one project | no such option | 0.03 s * |
| Find a session by its name | no such option, Claude reads the list | 0.04 s * |
| Read the conversation around a match | a search does not say where the match is | 0.26 s * |
| Show which files were changed | not available | 0.37 s * |

\* From the table above, without the call.

Running any command costs Claude about 0.05 seconds: that is what `session-recall --version` took, which does nothing. For listing and reading the end of a session it is nearly all of the time.

The searches were for three pairs of words. Claude Code found 9, 3 and 1 sessions, session-recall 20, 14 and 13. Not all of that is a miss: Claude Code's tools only know the sessions of the app, and say that a slow search can leave some out.

### How much the searches vary

The same comparison was made four times on the same day. These are the medians of each.

| | Searches each | Claude Code | session-recall | |
|---|---:|---:|---:|---:|
| By hand, 0.2.0, timed without the call | 3 | 4.8 s | 1.5 s | 3 times as fast |
| By hand, 0.2.1, timed without the call | 3 | 6.9 s | 1.5 s | 5 times |
| Subagent with Claude Haiku, 0.2.1 | 9 | 7.5 s | 1.8 s | 4 times |
| Subagent with Claude Sonnet, 0.2.1, the table above | 9 | 4.8 s | 0.5 s | 10 times |

Other programs were running each time, and how much they took part in this was not measured. So "3 to 10 times as fast" is as precise as it gets.

With Haiku, every call of a command also took 0.2 to 1.2 seconds longer than the program ran, for a reason that was not found. That made `list` slower there than Claude Code's own list: 0.74 seconds, where the program itself took 0.01, against 0.04.

### Answering a question

Two subagents (Claude Sonnet) with the same question got one set of tools each: which files did we change last in a certain session, and what for? The right answer was nine files, known from the disk.

| | Claude Code, round 1 | Claude Code, round 2 | session-recall 0.2.0 | session-recall 0.2.1 |
|---|---:|---:|---:|---:|
| Time to the answer | 23.1 s | 27.5 s | 15.0 s | 15.7 s |
| of which waiting for tools | 5.4 s | 7.4 s | 1.3 s | 0.6 s |
| Tokens | 75,700 | 74,200 | 60,200 | 64,000 |
| Files found | 8 of 9 | 8 of 9 | 9 of 9 | 9 of 9 |

Both times the subagent with Claude Code's tools said which file it was unsure of. Those tools do not show what a command did, so the names came from a summary in the session.

The faster `list` of 0.2.1 cut the waiting in half and left the total as it was: by now nearly all of it is the model thinking and writing.

## What this does not show

- It was measured by the author of session-recall, on one computer.
- The question was asked twice, and it is one that `files` was made for. Other questions will come out differently.
- Claude Code's tools do things this program cannot, such as showing which sessions are running and sending them a message.
- ARM, macOS and Windows have not been measured.
