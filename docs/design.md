# How it works

## The problem

Claude Code writes each session to `~/.claude/projects/<project>/<session>.jsonl`. A new session does not read them. Plain text search over the files is of little use: a line can be a megabyte of JSON, and most of it is tool output.

In a sample of 40 sessions, only about 2% of the content was written by the user or Claude. The rest was file contents, command output and bookkeeping. So the work is less in searching fast than in searching the right 2%.

## Decisions

**A skill and a command, no MCP server.** The skill's description is all that stays in Claude's context. The command also works in a terminal.

**No index.** Reading everything takes well under a second, so an index would add state that can go stale and save nothing you would notice. This is worth another look if histories grow about ten times.

**Built on first use.** The repository has no binaries. `bin/session-recall` builds the program from the locked dependencies once per version and keeps it in the user's cache folder.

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

## Credentials

People paste keys into chats, often glued to a label. Output is masked in three ways: by known formats, by assignments such as `password=...`, and by long words that mix digits with both letter cases. Text is masked before it is matched a second time, so a search cannot confirm that a value exists.

Masking works by pattern and can miss things. It reduces what is repeated into new conversations. It does not make a transcript safe to share.

## Left out for now

- subagent transcripts
- Windows
- sessions on other machines
