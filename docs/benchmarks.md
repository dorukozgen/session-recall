# Benchmarks

Measured on 26 and 27 December 2026 with version 0.5.1, unless something else is said. What 0.6.0 changed was measured again with it: which messages are noticed, and what is put in front of Claude. All of it was done on a laptop with an Intel Core Ultra 5 125U (14 threads), 30 GB of memory and Linux. The history is a real one, of 142 sessions and 3 GB. How older versions did is in this file [as of 0.5.0](https://github.com/dorukozgen/session-recall/blob/v0.5.0/docs/benchmarks.md).

## In short

| | Claude Code alone | With session-recall |
|---|---:|---:|
| 36 questions about earlier work, real Claude | 1 right | **28 right** |
| Three questions about which sessions there are, three times each | 2 of 9 right, 88 s | **9 of 9 right, 56 s** |
| Five questions in the desktop app, with its session tools | 2 right, 1802 s | **5 right, 230 s** |
| Search every session, tool output included | 7.4 s | **0.2 s** |

It finds the right place for 83% to 94% of such questions. For 66% of the latest set it was in front of Claude before it started, where version 0.5.1 had 36%. Otherwise Claude has to open the skill.

## Finding what is meant

Before a question can be answered, the right place has to be found. From the real history, exchanges were picked at random: a request and what Claude answered to it. Claude (Sonnet) read each and wrote the question that the same person would ask some weeks later, from memory and in their own words. Some name a thing, some only describe it, some are short and sloppy, and some ask for a figure or a decision. Most are in Turkish. Then the question was asked in a folder that has nothing to do with it.

This was done three times, each time with exchanges that had not been used before. Every set was scored before anyone had read it:

| | First set, 0.4.0 | Second set, 0.5.1 | Third set, 0.5.1 | Third set, 0.6.0 |
|---|---:|---:|---:|---:|
| Questions | 84 | 84 | 112 | 112 |
| The right exchange is shown | 94% | 83% | 87% | 87% |
| It is among the first three | 71% | 65% | 68% | 68% |
| It is the first | 40% | 43% | 48% | 47% |
| The right session is shown | 99% | 81% | 90% | 90% |
| The right exchange is in front of Claude before it starts | 85% | 38% | 36% | **66%** |
| Something else is | | 14% | 8% | 12% |

The writers of the second and the third set were asked to speak of the past in as many ways as people do, and in one of eight not at all. Many of these questions only have a verb in the past tense: "which pull request did that break", "what limit did we pick". Version 0.5.1 stayed silent then. How 0.6.0 tells them apart from questions about the work at hand is in the [design notes](design.md#questions-in-the-past-tense). Of the 23 questions of the third set that still get nothing, 15 have nothing in them that says they are about the past.

In the middle of some other real conversation, 0.6.0 put the right exchange in front of Claude for 50% of the third set, and 0.5.1 for 35%.

After the third set had been scored, an independent review of the code found mistakes, and correcting them changed how messages are recognised. The corrected version has 68% and 51% for this set, which had been read by then.

### Questions about the work at hand

A question in the past tense is also how one asks about what happened a minute ago, and then nothing should be brought up. To test that, 167 points in real conversations were picked at random. Claude (Sonnet) read what had been said last and wrote what the same person might type next about it, with a verb in the past tense: "why did the test fail", "where did you put it". 122 of them are questions. Each was sent at its point, with everything that came later cut off, in all sessions. All short messages that were really sent were sent once more in the same way.

| Messages that get something | 0.5.1 | 0.6.0 |
|---|---:|---:|
| 167 about the work at hand | 11 | 12 |
| 1,233 real ones | 28 | 30 |

So the new rule adds 1 of the 167 and 2 of the 1,233, and none of the three had a use for it. The other 11 have words that were known before, such as "demiştim" ("I had said"), which people also use for what they said a minute ago. Of the 30 real ones, 14 ask for the list of sessions. Of the other 16 at most 8 had no use for what they got, which is 0.6% of all messages.

### Seven languages

Claude (Sonnet) also wrote messages in English, Turkish, German, French, Spanish, Portuguese and Italian without knowing how this works: questions about earlier work that show it by nothing but the tense, and messages that ask nothing about the past, half of them made to be mistaken for it. The words were chosen by a first set. Two more, each by another writer, were scored before anyone had read them. All of them are in [`tests/messages.json`](../tests/messages.json).

| | Ask about the past and are noticed | Do not and are taken for it |
|---|---:|---:|
| Second set, before the review | 102 of 112 | 5 of 140 |
| Third set, after it | 102 of 112 | 1 of 168 |
| All of these now, with what the misses taught | 488 of 504 | 3 of 446 |

The review came in between. The reviewer knew the code and wrote sentences to provoke mistakes, and 46 of them were misunderstood: "what limit should we set", "qual è lo stato del deploy", "ne yazık ki düzelmedi". Since then the place of a word in its sentence counts, and not only its ending. All of these sentences are tests now.

Being noticed only means that something is looked for. As the first message of a session in a real history, none of the 168 got anything. But 7 of 35 questions about the past of something else did, such as "when did python add the match statement".

## Answering a question

This is what counts in the end. Real Claude (Sonnet) was asked twelve questions of each set, picked at random from those with an answer that can be checked. Each was asked in a session of its own in auto mode, once with the plugin and once without, by turns, in an empty folder.

| | Claude Code alone | With session-recall |
|---|---:|---:|
| First set, 0.4.0: right answers | 1 of 12 | **11 of 12** |
| time in total | 205 s | **158 s** |
| Second set, 0.5.1: right answers | 0 of 12 | **9 of 12** |
| time in total | 119 s | **105 s** |
| Third set, 0.6.0: right answers | 0 of 12 | **8 of 12** |
| time in total | 238 s | **105 s** |

Alone, Claude nearly always said that it does not know. One such answer took 154 of the 238 seconds. With the plugin it gave a wrong answer once in each set.

The questions of the third set were also asked with 0.5.1, which had 7 of 12 right in 117 seconds. That is too close to tell the versions apart by the answers. What differs is how Claude got there. With 0.5.1 nothing had been put in front of it 8 times. Then it opened the skill 5 times and was right each time, and 3 times it did not and knew nothing. With 0.6.0 that happened 3 times, and Claude opened the skill once.

The answers to the second and the third set were judged by another Claude that was not told which way they came about.

## Which sessions there are

A message that asks for the sessions brings the list along. Three such questions, asked of Claude (Sonnet) in auto mode with version 0.5.0, each three times in a session of its own. Median times.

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

## Next to the tools of the desktop app

The desktop app (19.39161.7) has tools of its own to search, list and read sessions.

### Five questions

They are from the first set and were picked without looking at them. In a new session of the app one subagent (Claude Sonnet) at a time got one question and one of the two ways to answer it. Nothing is added to what a subagent is asked, so Claude had to open the skill first, which brings the result along.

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

### Operation by operation

Both were called by turns, one call at a time, in a session of the app. The times are from its log and run from the call to the result, so they are what Claude waits for. Medians, with the fastest and the slowest.

| | The app's tools | session-recall |
|---|---:|---:|
| Search for two words | 8.9 s (8.6-14.4) | **0.23 s** (0.10-0.31) |
| two others | 8.8 s (7.4-16.9) | **0.17 s** (0.17-0.24) |
| two words in Turkish | 6.2 s (4.2-10.2) | **0.22 s** (0.10-0.32) |
| the name of a place | 9.8 s (4.0-11.1) | **0.11 s** (0.10-0.23) |
| an error message | 2.0 s (2.0-3.3) | **0.19 s** (0.12-0.28) |
| a word that was hardly ever used | 7.4 s (4.4-11.8) | **0.74 s** (0.09-1.11) |
| a word that is in most sessions | **0.3 s** (0.2-0.8) | 0.6 s (0.4-1.4) |
| All 21 searches | 7.4 s (0.2-16.9) | **0.23 s** (0.09-1.37) |
| List 5 sessions | 39 ms (29-68), 4.3 KB | 39 ms (32-79), 0.8 KB |
| Show how a session ended, 51 MB | 42 ms (41-822) | 47 ms (39-158) |
| the same, 1.5 GB | 46 ms (37-219) | 60 ms (37-110) |
| A command that does nothing | | 33 ms (24-89) |

Each search was made three times with tool output included, and both showed five results. The list and the command that does nothing were measured thirty times with version 0.5.0. For the last four rows there is no difference that could be told from chance, and hardly anything is left to gain: nearly all of the time is what running any command costs Claude.

For a word that is nearly everywhere the app is faster, because it stops at the first five sessions. This program ranks all matches, 18,000 in this case.

Not every session that the app does not find is a miss: its tools only know the sessions of the app, and say that a slow search can leave some out. They have no option to search one project, to find a session by its name or to show which files were changed, and a search does not say where in a session the match is.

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

Every command is started as a program of its own, as Claude does it, and runs once to warm up and nine times for the table. What it prints is checked against what is known to be in the made-up history. With `--mine`, only times are printed and nothing from your sessions. The real history also has 1.6 GB of transcripts of subagents, which only `files` reads.

Median times:

| Command | Made up, 1 GB | Made up, 3 GB | Real, 3 GB |
|---|---:|---:|---:|
| The very first `search` | 210 ms | 1360 ms | 990 ms |
| `search` | 8 ms | 17 ms | 19 ms |
| `search --tools` | 113 ms | 333 ms | 127 ms |
| `search --project`, one session | 6 ms | 6 ms |  |
| `recall` | 14 ms | 19 ms | 22 ms |
| `list` | 4 ms | 3 ms | 5 ms |
| `list <name>` | 7 ms | 8 ms |  |
| `read`, end of a session | 4 ms | 6 ms | 4 ms |
| `read`, around a match in the largest | 9 ms | 13 ms |  |
| `files`, largest session | 12 ms | 28 ms |  |
| `files`, every session | 21 ms | 48 ms | 73 ms |
| A message that points to earlier work | 14 ms | 21 ms | 22 ms |
| A message that asks for the sessions | 4 ms | 4 ms | 5 ms |
| Any other message | 6 ms | 5 ms | 5 ms |

With 0.6.0 any other message takes 0.1 to 0.2 ms longer than before, one of 500 characters with all seven languages in it 0.5 ms, and the worst that could be made up 4 ms. A question in the past tense is looked up like a message that points to earlier work. With words that are nearly everywhere, as in "why did the test fail", that takes 30 to 50 ms on the real history, also when nothing comes of it. Of the 1,233 real messages 61 are such questions.

The first search looks at every line and builds the index. It was measured three times, each without an index and without a run to warm up. After that, only what is new is looked at. When there is more than 500 MB of that, a message does not wait for it: it is looked at in the background, and that message gets nothing.

These times are with the files in the system's cache. With none of them there, as after a restart, a message that points to earlier work took 350 ms on the real history, `search` 330 ms and `search --tools` 1050 ms. When other programs need all of the memory it is the same: `search --tools` then took 0.7 to 3 s.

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
- Only Turkish and English were tried on real sessions. For German, French, Spanish, Portuguese and Italian there are only made-up messages.
- What is looked for is found by its words. For 56 made-up exchanges in the seven languages, the questions were written on purpose in other words than the exchange. `recall` showed the right one for 35 of them, and 5 were in front of Claude before it started.
- Claude answered only 50 questions in full, most of them once.
- The time of an answer depends on how busy Anthropic's servers are. The runs with and without the plugin took turns, so that this affects both.
- Claude Code's tools do things this program cannot, such as showing which sessions are running and sending them a message.
- ARM, macOS and Windows have not been measured. The programs for macOS have never run on a real Mac: only their files were checked, and the script that starts them was tried with a stand-in for the system's own tools.
