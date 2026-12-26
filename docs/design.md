# How it works

## The problem

Claude Code writes each session to `~/.claude/projects/<project>/<session>.jsonl`. A new session does not read them. Plain text search over the files is of little use: a line can be a megabyte of JSON, and most of it is tool output.

In a real history of 3 GB, less than 1% was written by the user or Claude. The rest was file contents, command output, pictures and bookkeeping. So the work is less in searching fast than in searching the right 1%.

## Decisions

**A skill and a command, no MCP server.** The skill's description is all that stays in Claude's context. The command also works in a terminal.

**No index.** Reading everything takes about a second for a history of 3 GB ([benchmarks](benchmarks.md)), so an index would add state that can go stale and save little. This is worth another look if histories grow about ten times.

**No setup.** The repository has no binaries, because every install would then download those of all platforms and versions. On first use `bin/session-recall` downloads the one for this computer from the release, and only runs it when it matches `checksums.txt` and reports the right version. In every other case it builds the program from the locked dependencies. The result is kept in the user's cache folder, once per version.

The checksums are part of the repository, so replacing a file of a release is not enough to get it run.

**The conversation by default.** These are left out:

- tool calls and results, unless `--tools` is given
- compaction summaries, unless `--summaries` is given, because they repeat the conversation
- text Claude Code adds to user messages, such as reminders and notifications
- the session the command runs in

Messages typed while Claude was working are stored differently, as attachments. They are included.

**Tolerant reading.** The format is not documented. A line that does not parse or has an unknown type is skipped, and so is a last line that is still being written.

## Searching

1. Sessions are picked by project and by the time they were last written.
2. Each file is split into 16 MB pieces that are read in parallel. A line belongs to the piece it begins in.
3. `sonic-rs` parses the few fields that matter and passes over the rest without building it.
4. Text and query are lowercased and stripped of accents. Every query word has to begin a word of the message.
5. Matches rank by how close together the words are (a phrase, near, anywhere in the message), then by date.
6. Copies of a message in resumed or forked sessions are shown once.

## Listing sessions, and how one ended

The name of a session and its last message are near the end of its file, because Claude Code repeats the name as a session goes on. So `list`, and `read` with a session id alone, begin with the last 128 KB and go four times further back until they have what they need, if necessary to the start of the file. The first message, which stands in for a missing name, is looked for from the start in the same way.

The price is that a long session does not show how many messages it has.

## Changed files

Claude Code stores what a tool changed next to the tool's result: the patch of an edit, and for a shell command the files that differ after it ran. `files` reads those records. It does not guess from the text of commands.

A change belongs to the last message the user had sent before it. Changes by subagents are in transcripts of their own and are put in their place by time. A file that was made and removed again for the same request is left out, and so are files in the system's temporary folders.

## Credentials

People paste keys into chats, often glued to a label. Output is masked in three ways: by known formats, by assignments such as `password=...`, and by long words that mix digits with both letter cases. Text is masked before it is matched a second time, so a search cannot confirm that a value exists.

Masking works by pattern and can miss things. It reduces what is repeated into new conversations. It does not make a transcript safe to share.

## Left out for now

- searching what subagents wrote
- Windows
- sessions on other machines
