# session-recall

A [Claude Code](https://code.claude.com) plugin that gives every new session the memory of the old ones.

> **You:** What did we decide about the www redirect, and why?
>
> **Claude:** You chose a 308 from `www` to the bare domain (session "Checkout bug", 20 November). The 301 from the week before was dropped because browsers turned the checkout POST into a GET.

Claude Code already stores every session on your disk, but a new session knows nothing of them. This plugin does three things about that:

- **When your message points to earlier work, the answer is already there.** "What did we decide", "do you remember", "geçen konuşmuştuk", or simply a question in the past tense such as "why did you drop the cache": the plugin looks up what fits and puts it in front of Claude before it starts. That takes about 0.03 seconds, and Claude does not have to run anything.
- **When you ask for your sessions, the list is already there as well.** "Which sessions did I have open?", "reopen the chats that were active in the last 5 hours", "hangi oturumlar yarıda kaldı": Claude starts with the latest ones in front of it, and sees which of them were cut off before it was done.
- **In all other cases Claude can look for itself**, with a skill and a small, fast program that searches your sessions, lists them and shows which files were changed and why.

It also brings back what the current session has forgotten: what was said before a long session was compacted counts as past.

## Install

In Claude Code:

```
/plugin marketplace add dorukozgen/session-recall
```

```
/plugin install session-recall@dorukozgen
```

Then start a new session. That makes the plugin download a ready-made program of a few megabytes for your computer and check it, in the background. A few seconds later it works. You do not need Rust or anything else.

| System | Ready-made program | Tried |
|---|---|---|
| Linux, Intel/AMD | yes | in daily use |
| Linux, ARM | yes | in the checks on GitHub |
| macOS 11 or later, Apple Silicon and Intel | yes | in the checks on GitHub |
| Windows, only with [Git for Windows](https://git-scm.com/downloads/win) | yes | in the checks on GitHub |

If the program does not run on your computer, or there is none for it (Alpine Linux, for example), it is built from source instead. That needs [Rust](https://rustup.rs) 1.88 or later, on a Mac also Apple's command line tools (`xcode-select --install`), and takes a minute or two. If that does not work either, the plugin says so once and stays out of the way. Please [open an issue](https://github.com/dorukozgen/session-recall/issues) when that happens on a system in the table.

To use the command in your own terminal as well, with Rust installed:

```bash
cargo install --git https://github.com/dorukozgen/session-recall
```

## Use

Just ask. Claude gets what fits when your message points to earlier work, and otherwise opens the skill. You can open it yourself with `/session-recall:recall` followed by what you are looking for.

These are the commands behind it. They work in your terminal as well.

| Question | Command |
|---|---|
| Anything, in your own words | `session-recall recall 'what did we decide about redirects?'` |
| Which files did we change last in the shop, and why? | `session-recall files --project shop` |
| Which sessions did I work in last, and which are unfinished? | `session-recall list` |
| Which session was the domain setup in? | `session-recall list 'domain setup'` |
| How did that session end? | `session-recall read 7c1e09ab` |
| Every message with these words | `session-recall search 'redirect rule'` |

### Recall

The examples are from a small, made-up history.

```console
$ session-recall recall 'which redirect did we choose for www?'
3 sessions, 2 KB, 0.00 s, the best match holds 100% of the question

~/code/shop  "Checkout bug"
  2026-11-20 10:01  claude  c1e09ab7:20f3aa5d
    (asked: the POST from the checkout form gets lost on www)
    The 301 redirect turns it into a GET. A 308 redirect for www keeps the method.
      then user: yes, make it 308
      then claude: Done, www answers with 308 now.
  2026-11-20 10:03  claude  c1e09ab7:a1b2c3d6
    (asked: yes, make it 308)
    Done, www answers with 308 now.

~/code/shop  "Domain setup"
  2026-11-13 18:40  user    7c1e09ab:91be44c0
    should www be a redirect rule or a second custom domain?
      then claude: A redirect rule. One with status 301 is the usual choice.
```

`recall` does not need every word to be there, and finds other forms of a word as well. A word counts for as much as it is rare in your history. What holds the most of them comes first, with the request it belongs to and what came of it. Up to ten such exchanges are shown, more of the best ones and less of the others.

### Sessions

```console
$ session-recall list
3 sessions (0.002 s)

2026-11-20 11:19  b2c3d4e5     1 KB  ~/code/shop  "Coupons"  (unfinished)
2026-11-20 10:03  c1e09ab7     1 KB  ~/code/shop  "Checkout bug"
2026-11-13 18:42  7c1e09ab     1 KB  ~/code/shop  "Domain setup"
```

The session in which something happened last comes first. "unfinished" means that Claude had not completed its answer: it is still at work, or an error, a limit or a restart got in its way. `read` with the id shows how a session ended. It also shows the whole id, and `claude --resume <whole id>` goes on with that session.

### Search and read

```console
$ session-recall search 'redirect rule' --project shop
2 matches in 1 session (3 sessions, 3 KB, 0.0 s)

~/code/shop  "Domain setup"
  2026-11-13 18:42  claude  7c1e09ab:5d20f3aa
    A redirect rule. One with status 301 is the usual choice.
  2026-11-13 18:40  user    7c1e09ab:91be44c0
    should www be a redirect rule or a second custom domain?

$ session-recall read 7c1e09ab:5d20f3aa
```

`search` finds messages that contain every word. Case and accents are ignored, and a word also matches longer words it begins. Messages where the words are close together come first, then the newest. `read` shows the conversation around a match.

### Changed files

```console
$ session-recall files --project shop --limit 1
3 requests changed files (3 sessions, 3 KB, 0.0 s)

~/code/shop  "Coupons"
  2026-11-20 11:01  user    b2c3d4e5:0d4e8f21
    add a coupon field to the cart
      2026-11-20 11:19  edited      +42     -7  src/cart.rs
      2026-11-20 11:14  created    +118     -0  src/coupon.rs

2 earlier requests not shown (raise --limit)
```

Changes are grouped by the request they were made for. Edits, shell commands and subagents are covered. What you changed by hand is not.

### Options

| Option | For | |
|---|---|---|
| `--project <text>` | all but read | Only projects whose path contains the text, `.` for the current folder |
| `--since <when>`, `--until <date>` | all but read | Only a period: `12h`, `30d`, `2w` or `2026-12-01` |
| `--from user\|claude` | search | Only one side of the conversation |
| `--tools` | search, read | Also tool calls and their output |
| `--summaries` | search | Also the summaries written when a session was compacted |
| `--path <text>` | files | Only files whose path contains the text |

`session-recall help <command>` lists the rest.

## Privacy

- Everything runs on your computer. The program makes no network requests and never writes to your sessions. Only the script that starts it goes online, to download the program once per version. That comes from this repository's releases and has to match [checksums.txt](checksums.txt).
- What is recalled becomes part of the current conversation, like any file Claude opens. That can be from another project.
- To be fast, the program remembers where in your sessions the messages are. That index holds positions, the names of the folders and sessions they are in, and nothing of what was said. Only your user can read it. It is in `~/.cache/session-recall` and can be deleted at any time. With `SESSION_RECALL_NO_INDEX` set to `1` it is not kept ([how to set it](#good-to-know)).
- Text that looks like a password, key or token is replaced with `[redacted]` before anything is looked for in it, so searching for such a value finds nothing. This is a safety net that works by pattern, not a guarantee.

### Turning the automatic part off

Run `/plugin configure session-recall@dorukozgen` and set "Recall automatically" to off. Claude then only looks when it opens the skill.

## Good to know

- Messages are recognised as pointing to earlier work in English, Turkish, German, French, Spanish, Portuguese and Italian. In other languages Claude opens the skill.
- "Why did the test fail" is a question in the past tense as well, but about the work at hand. So in a conversation that is under way such a question only brings something up when it is about something that Claude has not spoken of there, and "did you run the tests" never does. At the start of a session a question like that can only mean earlier work.
- Programs have sessions and chats as well. "The chats are not sorted" or "list the user's sessions on this page" does not bring up the list of yours. When you do want it and it does not come, "my sessions" or "Claude sessions" helps.
- What is looked for is found in any language. For these seven the plugin also knows which words say nothing about a topic, and which endings make another form of the same word.
- When you clearly speak of an earlier conversation and nothing fits well, Claude gets what comes closest and is told that it may not be what you mean. When one exchange fits far better than all others, it only gets that one.
- Nothing is added when your message only might point back and little fits, when all that fits are words that are everywhere ("did we commit?"), when the message is long, or when Claude has said something about it since the current conversation began or was last compacted.
- In auto mode Claude Code checks every command before it runs, which takes 0.5 to 1.6 seconds each time. That does not apply to what the plugin adds by itself. If Claude often looks further, you can allow the command for good with the permission rule `Bash(session-recall *)`. All it can do is read your sessions.
- Only sessions on this computer are looked at, and only as long as Claude Code keeps them (`cleanupPeriodDays`, 30 days by default).
- What subagents wrote is not searched. The files they changed are listed.
- The transcript format is internal to Claude Code and can change. Lines the program does not recognise are skipped.
- If you would rather not run a downloaded program, put `{"env": {"SESSION_RECALL_FROM_SOURCE": "1"}}` into `~/.claude/settings.json` before you install the plugin, and it is built from source. Setting it in a terminal only works for what is started there, not for an app that is started from the Dock or a menu.

## Speed

Next to Claude Code without this plugin, on a laptop with an Intel Core Ultra 5 125U and a real history of 142 sessions (3 GB):

| | Claude Code alone | With session-recall |
|---|---:|---:|
| 48 questions about earlier work | 1 right, 669 s | **37 right, 453 s** |
| Five more in the desktop app, with its session tools | 2 right, 1802 s | **5 right, 230 s** |
| Three about which sessions there are, three times each | 3 of 9 right, 84 s | **9 of 9 right, 51 s** |
| Search every session, tool output included | 7.4 s | **0.2 s** |
| List the sessions with a command | 39 ms | 39 ms |

Claude wrote the questions about earlier work, from conversations picked at random, the way the same person would ask weeks later. The 48 are twelve from each of four sets, picked from those with an answer that can be checked. The first were asked with version 0.4.0 and the latest with 0.6.0. For the latest 112 questions, the right place was found for 92%. For 80% it was in front of Claude before it started, and otherwise Claude had to look for itself. Questions about the work at hand are asked in the same way: of 167 such messages 12 brought something up that was not needed.

[Benchmarks](docs/benchmarks.md) has all the numbers, how they were measured, and how to run them on your own history. [How it works](docs/design.md) explains why it is fast.

## Contribute

Reports and changes are welcome, above all from a Mac, Windows or Linux with ARM, and from people who speak German, French, Spanish, Portuguese or Italian. [CONTRIBUTING.md](CONTRIBUTING.md) says how to report something, how to try a change and what to check before a pull request.

## License

[MIT](LICENSE)
