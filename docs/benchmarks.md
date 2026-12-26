# Benchmarks

Measured on 26 December 2026 with session-recall 0.2.1, on a laptop with an Intel Core Ultra 5 125U (14 threads), 30 GB of memory and Linux. Other programs were running at the time, so expect small differences to mean nothing.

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

Median times.

| Command | Made up, 1 GB | Made up, 3 GB | Real, 3 GB |
|---|---:|---:|---:|
| `search` | 268 ms | 1142 ms | 882 ms |
| `search --tools` | 407 ms | 1549 ms | 1088 ms |
| `search --project`, one session | 30 ms | 48 ms | |
| `list` | 53 ms | 59 ms | 30 ms |
| `list <name>` | 52 ms | 60 ms | |
| `read`, end of a session | 28 ms | 29 ms | 21 ms |
| `read`, around a match in the largest session | 117 ms | 373 ms | |
| `files`, largest session | 148 ms | 425 ms | |
| `files`, every session | 304 ms | 1081 ms | 2049 ms |

`search` and `files` read everything, so their time grows with the history. `list` and the end of a session do not. The real history also has the transcripts of subagents, 1.6 GB of them, which only `files` reads.

These times are with the files in the system's cache. The first search after a restart has to get them from the disk: on the real history that took 1.3 seconds, where the next one took 0.5 to 0.7.

## Next to the session tools of the Claude desktop app

The Claude desktop app (19.39161.7) gives Claude tools of its own to search, list and read sessions. This compares them on the same real history of 140 sessions and 3 GB. It was done by hand from inside a session, so `cargo bench` cannot repeat it.

Three searches for two words each, in two rounds: round 1 with session-recall 0.2.0, round 2 with 0.2.1. The app also searches tool output, so `--tools` was used.

| | App, round 1 | App, round 2 | session-recall, round 1 | session-recall, round 2 |
|---|---:|---:|---:|---:|
| Search A | 1.8 s | 3.0 s | 1.5 s | 1.4 s |
| Search B | 5.4 s | 7.8 s | 1.5 s | 1.5 s |
| Search C | 4.8 s | 6.9 s | 1.5 s | 1.5 s |
| Average | 4.0 s | 5.9 s | 1.5 s | 1.5 s |

The app found 3, 3 and 1 sessions, session-recall 7, 14 and 13. Not all of that is a miss: the app only knows the sessions started in it, and says that a slow search can leave some out.

Listing sessions and reading the end of one take about 0.05 seconds in both.

### Answering a question

Two subagents with the same model (Claude Sonnet) and the same question got one set of tools each: which files did we change last in a certain session, and what for? The right answer was nine files, known from the disk.

| | App, round 1 | App, round 2 | session-recall, round 1 | session-recall, round 2 |
|---|---:|---:|---:|---:|
| Time to the answer | 23.1 s | 27.5 s | 15.0 s | 15.7 s |
| of which waiting for tools | 5.4 s | 7.4 s | 1.3 s | 0.6 s |
| Tokens | 75,700 | 74,200 | 60,200 | 64,000 |
| Files found | 8 of 9 | 8 of 9 | 9 of 9 | 9 of 9 |

Both times the subagent with the app's tools said which file it was unsure of. The app does not show what a command did, so the names came from a summary in the session.

The faster `list` of 0.2.1 cut the waiting in half and left the total as it was: by now nearly all of it is the model thinking and writing.

## What this does not show

- It was measured by the author of session-recall, on one computer.
- The question was asked twice, and it is one that `files` was made for. Other questions will come out differently.
- The app's tools do things this program cannot, such as showing which sessions are running and sending them a message.
- ARM, macOS and Windows have not been measured.
