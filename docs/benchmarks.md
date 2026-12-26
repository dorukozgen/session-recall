# Benchmarks

Measured on 26 December 2026, on a laptop with an Intel Core Ultra 5 125U (14 threads), 30 GB of memory and Linux. Other programs were running at the time, so small differences mean nothing.

## Finding what is meant

Before a question can be answered, the right place has to be found, and that is what version 0.4.0 was made for. From a real history of 138 sessions, exchanges were picked at random: a request and what Claude answered to it. Claude (Sonnet) read each and wrote the question that the same person would ask some weeks later, from memory and in their own words. Some name a thing, some only describe it, some are short and sloppy, and some ask for a figure or a decision. Most are in Turkish. Then the question was asked in a folder that has nothing to do with it:

| 84 questions | 0.3.0 | 0.4.0 |
|---|---:|---:|
| The right exchange is shown | 70% | **94%** |
| It is among the first three | 57% | **71%** |
| It is the first | 29% | **40%** |
| The right session is shown | 85% | **99%** |
| The right exchange is in front of Claude before it starts | 37% | **85%** |

These questions were written after the rules had been chosen, and nothing was changed because of them. Another 158 were used to choose the rules, 80 of them at first and the rest to check. They were harder: with 0.3.0 the right exchange was shown for 50% of them and was in front of Claude for 15%, with 0.4.0 it was 72% and 62%.

The real Claude (Sonnet) was then asked twelve of the 84, those with an answer that can be checked, once in a session of its own with the plugin and once without:

| 12 questions | Claude Code alone | With session-recall 0.4.0 |
|---|---:|---:|
| Right answers | 1 | **11** |
| Time in total | 205 s | **158 s** |
| Steps, mean | 1.8 | 0.5 |

Alone, Claude mostly said that it does not know, and once it found the wrong thing. With the plugin it went wrong once, with the figures of an earlier count of the same things.

A question made of words from the message it is about finds it more often as well. Four words each, from messages picked at random, with a question around them. The numbers say how often the right message was the first one, and how often it was shown at all:

| | 0.3.0 | | 0.4.0 | |
|---|---:|---:|---:|---:|
| **Messages in any language**, mostly Turkish, 120 of each kind | first | shown | first | shown |
| words as they are in the message | 85% | 96% | **91%** | 96% |
| without their endings | 74% | 96% | **83%** | 96% |
| two from the request and two from the answer | 38% | 74% | **61%** | **86%** |
| two of them with other endings | 70% | 83% | 72% | **88%** |
| **English messages**, 100 of each kind | | | | |
| words as they are in the message | 89% | 97% | 91% | 96% |
| without their endings | 91% | 100% | **98%** | 99% |
| two from the request and two from the answer | 60% | 90% | **84%** | 91% |
| two of them with other endings | 80% | 95% | **89%** | 98% |

## Answering a question

This is what counts in the end, and what version 0.3.0 was made for. Claude (Sonnet) was asked five questions about earlier work, each three times in a session of its own, in auto mode and with a real history of 142 sessions. The two versions were measured an hour and a half apart. No session could see the answer of another.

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

Claude Code can look into past sessions without this plugin. In a terminal it reads the transcripts with ordinary commands. In the desktop app (19.39161.7) it has tools to search, list and read sessions. Both were compared with session-recall, as released, on the same real history of 142 sessions and 3 GB.

### In the desktop app, with its session tools

Five of the 84 questions from above, picked without looking at them. In a new session of the app one subagent (Claude Sonnet) at a time got one question and one of the two ways to answer it. Nothing is added to what a subagent is asked, so Claude had to open the skill first, which brings the result along.

| What was asked for | The app's tools | session-recall 0.4.0 |
|---|---:|---:|
| A warning before a video was shared | 137 s | **31 s** |
| What came of a slogan | 410 s, not found | **66 s** |
| What a document was about | 922 s, not found | **36 s** |
| How far something had got when the network failed | 220 s | **51 s** |
| What a short report said | 113 s, not found | **46 s** |
| Right answers | 2 of 5 | **5 of 5** |
| All five | 1802 s | **230 s** |
| Calls for a question, mean | 47 | 9 |
| Read by Claude | 647 KB | 170 KB |

The app's search needs every word, so Claude has to guess the words that were used back then, and it says which session has them but not where. The third question was stopped after 117 calls. From then on both ways were limited to 25.

A first round with other questions was thrown away. The app's tools also search the session in which a test is prepared, and found the right answers there.

### In real sessions, with and without the plugin

[Above](#finding-what-is-meant) are twelve questions that were asked with and without version 0.4.0. These are the five that name what they are about, with version 0.3.0. Claude (Sonnet) in auto mode, each question three times in a session of its own, by turns with the plugin and without. Median times.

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

The same questions in the desktop app, one subagent for each question and each set of tools, once. The automatic part of session-recall was not at work here: Claude read the skill and then ran the command.

| Question | The app's tools | session-recall 0.3.0 |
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

Both were called by turns, one call at a time. The times are from the log and run from the call to the result, so they are what Claude waits for. Medians, with the fastest and the slowest.

| In a session of the app | The app's tools | session-recall |
|---|---:|---:|
| Search for two words, three such searches | 6.72 s (1.54-8.68) | **0.36 s** (0.08-0.40) |
| List 5 sessions | 39 ms (29-68), 4.3 KB | 39 ms (32-79), 0.8 KB |
| Show how a session ended, 51 MB | 115 ms (26-224) | 39 ms (39-82) |
| the same, 1.5 GB | 39 ms (29-46) | 37 ms (36-41) |
| A command that does nothing | | 33 ms (24-89) |

Thirty rounds with 0.5.0 for the list and the command that does nothing, three with 0.4.0 for the rest. The app was a little faster at listing a few sessions before, 42 ms and not 45. Now there is no difference that could be measured, and hardly anything is left to gain: nearly all of the time is what running any command costs Claude. The [next section](#which-sessions-there-are) is about doing without one.

More kinds of searches, with 0.3.0:

| | The app's tools | session-recall | Sessions found |
|---|---:|---:|---:|
| Search for two words, three such searches | 7.02 s (4.22-9.02) | **0.11 s** (0.09-1.83) | 9, 3, 1 and 20, 14, 13 |
| two words in Turkish | 1.77 s (1.73-1.99) | **0.09 s** (0.09-0.09) | 4 and 7 |
| a word that is in many sessions | 0.76 s (0.65-0.91) | **0.16 s** (0.15-0.26) | 20 and 56 |
| the name of a place | 1.86 s (1.79-2.96) | **0.10 s** (0.09-0.15) | 12 and 36 |
| an error message | 1.90 s (1.87-2.78) | **0.10 s** (0.10-0.13) | 14 and 29 |
| a word that is nowhere | 3.59 s (3.52-4.58) | **0.09 s** (0.09-0.10) | none |
| All 24 searches | 3.24 s (0.65-9.02) | **0.10 s** (0.09-1.83) | |
| List 50 sessions | 0.09 s (0.07-0.10), 21 KB | 0.06 s (0.05-0.07), 6 KB | |
| Show what was said earlier | 0.03 s (0.03-0.05) | 0.04 s (0.04-0.05) | |

Tool output was searched in both.

Not every session that the app does not find is a miss: its tools only know the sessions of the app, show 20 at most and say that a slow search can leave some out. They have no option to search one project, to find a session by its name or to show which files were changed, and a search does not say where in a session the match is.

### Which sessions there are

Since version 0.5.0 a message that asks for the sessions brings the list along. Three such questions, asked of Claude (Sonnet) in auto mode, each three times in a session of its own. Median times.

| Question | Claude Code alone | Right | 0.4.0 | Right | 0.5.0 | Right |
|---|---:|---:|---:|---:|---:|---:|
| Which sessions were active today, and in which folders? | 7.1 s | 0 of 3 | 9.6 s | 2 of 3 | **5.7 s** | 3 of 3 |
| In which of those of the last 12 hours is something unfinished? | 9.5 s | 0 of 3 | 16.2 s | 3 of 3 | **7.2 s** | 3 of 3 |
| Which sessions were open last in this project? | 11.8 s | 2 of 3 | 7.7 s | 3 of 3 | **5.7 s** | 3 of 3 |
| All nine, time in total | 87.5 s | 2 of 9 | 99.2 s | 8 of 9 | **56.0 s** | 9 of 9 |
| Commands and other steps, mean | 1.4 | | 1.9 | | 0 | |

Claude Code alone went by when files were written, counted 18 sessions where there were 16, and did not know their names. What is unfinished it guessed from the names of those that are running. With 0.4.0 Claude read how each session ended, so it could also say what was left to do. With 0.5.0 it can only say which ones Claude was not done with, and offers to look.

An earlier build of 0.5.0 only gave the time of each session. Then Claude took one from 23 hours ago for one of the last 12 in two of three answers. Now each line also says how long ago it was.

Which messages ask for the list is decided by the words of a sentence that speaks of sessions, chats or conversations, in seven languages. Many programs have those as well, and a message about them should not bring up a list of yours. Claude (Sonnet) wrote three sets of short messages for this without knowing how it works. Two were scored before anyone had looked at them. All of them are in [`tests/messages.json`](../tests/messages.json).

| | Want the list and get it | Do not want it and get it |
|---|---:|---:|
| First set, with patterns for whole phrases | 27 of 70 | 1 of 110 |
| Second set, when single words decided | 58 of 80 | 2 of 140 |
| A reviewer's 62 messages, made to be mistaken for it, when single words decided | | 53 of 62 |
| Third set, when several had to come together. At least 60 of the others name nothing that belongs to a program | 63 of 80 | 0 of 160 |
| All of these now, with what the misses taught | 208 of 230 | 1 of 472 |

So the fourth row is what to expect. Of the 22 that are still missing, 13 have no word for a session in them at all ("what's running right now") or misspell it. Of 850 short messages in a real history 14 get the list, and it is of use for all of them.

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

Median times with version 0.4.0, and with 0.5.0 for the lists. The real history has 141 sessions, and 1.6 GB of transcripts of subagents on top of its 3 GB, which only `files` reads. In brackets is what the version before took for it: 0.3.0, measured on the same day while the computer was busier, and 0.4.0 for the lists.

| Command | Made up, 1 GB | Made up, 3 GB | Real, 3 GB |
|---|---:|---:|---:|
| The very first `search` | 240 ms | 2030 ms | 1300 ms (1585) |
| `search` | 8 ms | 13 ms | 18 ms (24) |
| `search --tools` | 106 ms | 343 ms | 112 ms (154) |
| `search --project`, one session | 5 ms | 8 ms |  |
| `recall` | 10 ms | 19 ms | 20 ms (45) |
| `list` | 3 ms | 4 ms | 4 ms (12) |
| `list <name>` | 6 ms | 9 ms | 9 ms (12) |
| `read`, end of a session | 4 ms | 5 ms | 4 ms (29) |
| `read`, around a match in the largest | 7 ms | 13 ms |  |
| `files`, largest session | 12 ms | 26 ms |  |
| `files`, every session | 19 ms | 50 ms | 78 ms (82) |
| A message that points to earlier work | 13 ms | 23 ms | 21 ms (25) |
| A message that asks for the sessions | 4 ms | 4 ms | 5 ms |
| Any other message | 5 ms | 5 ms | 5 ms (5) |

By turns with 0.3.0, so that both had the same conditions, the end of a session of 1.5 GB took 6.6 ms and not 47, that of one of 51 MB 6.2 ms and not 36, and `recall` 21 ms and not 29. `search` was as fast as before. By turns with 0.4.0, version 0.5.0 lists 5 sessions in 3.1 ms and not 11.0, 20 in 3.5 ms and not 11.6, and those of one project in 2.5 ms and not 3.8. The other commands take as long as before.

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

- It was measured by the author of session-recall, on one computer and with one person's history.
- The questions for finding something were written by Claude, who had the exchange in front of it. People remember less, and mix things up.
- Only Turkish and English were tried on real sessions. For German, French, Spanish, Portuguese and Italian there are only small tests.
- Claude answered only 22 questions in full, most of them once, and nearly all clearly point to earlier work. When a message does not, Claude has to open the skill first, which takes it 2 to 3 seconds more.
- The time of an answer depends on how busy Anthropic's servers are. The runs with and without the plugin took turns, so that this affects both, but three runs of a question are few.
- Claude Code's tools do things this program cannot, such as showing which sessions are running and sending them a message.
- ARM, macOS and Windows have not been measured.
