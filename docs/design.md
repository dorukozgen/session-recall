# How it works

## The problem

Claude Code writes each session to `~/.claude/projects/<project>/<session>.jsonl`. A new session does not read them. Plain text search over the files is of little use: a line can be a megabyte of JSON, and most of it is tool output.

In a real history of 3 GB, less than 1% was written by the user or Claude. The rest was file contents, command output, pictures and bookkeeping. So the work is less in searching fast than in searching the right 1%.

## Where the time goes

A question about earlier work took Claude about 13 seconds with version 0.2.1. The program ran for less than one of them. This is where the rest went, and what was done about it:

| | Before | Now |
|---|---:|---:|
| Claude opens the skill, runs a command, reads the result, looks further: 2 to 3 seconds each | 3 to 4 steps | none, when the message points to earlier work |
| In auto mode Claude Code checks each command before it runs | 0.5 to 1.6 s each | does not apply without a command |
| The launcher starts other programs | 18 ms | 1 ms |
| The program reads the whole history | 0.4 to 1.5 s | 0.01 to 0.1 s |

What remains is Claude reading and writing.

## Decisions

**What is known comes to Claude, not the other way round.** A hook runs when a message is sent. If the message points to earlier work, it adds what fits to the context before Claude starts. If not, nothing happens, and that takes 4 milliseconds. When Claude or the user opens the skill, another hook looks the question up at that moment, so that the result is there together with the skill.

**Better silent than wrong.** Whatever is added stays in the conversation and costs attention. So the hook only speaks when the message clearly points back, when at least half of its topic is found together in one message, when that half has a word that is not everywhere, and when Claude has not talked about it in this conversation already. Long messages are left alone, because they bring their context along. The skill covers everything else.

**What a session has forgotten is past as well.** After a long session is compacted, Claude only has a summary. What was said before that is recalled like any other session.

**A skill and a command, no MCP server.** Tools of an MCP server are checked in auto mode just like commands, even when they are marked as read-only: 0.4 to 0.9 seconds for each call. A server would also have to run all the time, once for every session.

**An index of places, not of text.** Of 3 GB, 65 MB are conversation. The program looks at every line once and remembers where the useful ones are and what kind they are. From then on it reads only those. This keeps no second copy of your conversations, and with it no second copy of anything secret in them. For 4.5 GB the index has 0.7 MB. What a line means is decided anew each time, by the same code as before, so the index makes a command faster and is not meant to change what it says. The tests hold it to that.

**The index is not trusted.** Transcripts only grow, so one that has changed is looked at from where it ended before, if samples from 17 places before that are the same. They cover all of a small transcript and 68 KB of a large one. Anything put in or taken out moves what comes after it, so that shows. What does not show is one line of a large transcript that is replaced by another of exactly the same length. Claude Code does not do that. If the samples differ, the transcript is looked at from the start. A line is only used if it still begins and ends where the index says, and otherwise the transcript is read in full. A damaged index is thrown away. A test makes hundreds of random changes to transcripts and compares each answer with reading everything.

**No setup.** The repository has no binaries, because every install would then download those of all platforms and versions. On first use `bin/session-recall` downloads the one for this computer from the release, and only runs it when it matches `checksums.txt` and reports the right version. In every other case it builds the program from the locked dependencies. The result is kept in the user's cache folder, once per version. The hook does this in the background, so that no message has to wait for it. Only one process does it at a time, others wait or leave it alone. When it does not work, the user is told once, and it is not tried again before the next day or until someone runs the command. Building happens in the folder of the plugin, because Cargo obeys the settings of the folder it is started in, and a hook is started in whatever project is open.

The checksums are part of the repository, so replacing a file of a release is not enough to get it run.

**The conversation by default.** These are left out:

- tool calls and results, unless `--tools` is given
- compaction summaries, unless `--summaries` is given, because they repeat the conversation
- text Claude Code adds to user messages, such as reminders and notifications
- the session the command runs in

Messages typed while Claude was working are stored differently, as attachments. They are included.

**Tolerant reading.** The format is not documented. A line that does not parse or has an unknown type is skipped, and so is a last line that is still being written.

## Recalling

`search` needs every word. A question has words nobody used back then, so `recall` works differently:

1. Common words are dropped, and so are those that only point to the past, like "decide" or "remember". When nothing is left, the question is about the last session of the project.
2. Each word is weighed by how rare it is in the history. A word nobody ever used weighs most, so a question about something that never came up fits nothing.
3. Other forms count for less: "planned" for "planning".
4. A message fits as well as the weight that is found within 400 bytes of it, and a little for what is elsewhere in it. Messages from a session with a fitting name, from the same project and from recent days come first.
5. The best ones are shown with what was said next, because that is often the decision. If the question names a session, the way it ended is shown as well, and if it is about files, those that were changed.

## Searching

1. Sessions are picked by project and by the time they were last written.
2. The index says where their messages are. What is new since it was written is looked at first, in pieces of 16 MB and in parallel.
3. A line that has none of the words is passed over without being parsed. This looks at the raw JSON, with letters written as numbers as the one exception.
4. `sonic-rs` parses the few fields that matter and passes over the rest without building it.
5. Text and query are lowercased and stripped of accents. Every query word has to begin a word of the message.
6. Matches rank by how close together the words are (a phrase, near, anywhere in the message), then by date.
7. Copies of a message in resumed or forked sessions are shown once.

## Listing sessions, and how one ended

The name of a session and its last message are near the end of its file, because Claude Code repeats the name as a session goes on. So `list`, and `read` with a session id alone, begin with the last 32 KB and go four times further back until they have what they need, if necessary to the start of the file. The first message, which stands in for a missing name, is looked for from the start in the same way.

The price is that a long session does not show how many messages it has.

## Changed files

Claude Code stores what a tool changed next to the tool's result: the patch of an edit, and for a shell command the files that differ after it ran. `files` reads those records. It does not guess from the text of commands.

A change belongs to the last message the user had sent before it. Changes by subagents are in transcripts of their own and are put in their place by time. A file that was made and removed again for the same request is left out, and so are files in the system's temporary folders.

## Credentials

People paste keys into chats, often glued to a label. Output is masked in three ways: by known formats, by assignments such as `password=...`, and by long words that mix digits with both letter cases. A match only counts if it is still there after masking, in `search`, `recall` and `list` alike, so nobody can use them to confirm or guess a value.

Masking works by pattern and can miss things. It reduces what is repeated into new conversations. It does not make a transcript safe to share.

## Left out for now

- searching what subagents wrote
- Windows without Git for Windows, where Claude Code runs hooks with PowerShell
- sessions on other machines
