# Contributing

Reports, words for a language and code are all welcome. Three things help most at the moment:

- **Using it on a Mac, on Windows or on Linux with ARM.** It passes the checks on GitHub there, but nobody has said yet how it does in real work. "It works" is a useful report as well.
- **Sentences that are misread**, above all in German, French, Spanish, Portuguese and Italian. These were only tried with made-up messages.
- **Questions that brought up nothing, or the wrong thing.**

## Report something

Open an [issue](https://github.com/dorukozgen/session-recall/issues) and say what you typed, what happened and what you expected. Add your system and what `session-recall --version` prints. In Claude Code you can ask Claude to run it.

**Please do not paste transcripts.** They hold everything that was said in a session, and sometimes keys. Make up a short example that shows the same.

If you found a way to make it leak something or run something, please do not describe it in public. Open an issue that only says so, and you will get a private way to send the rest.

## Set up

You need [Rust](https://rustup.rs) 1.88 or later. On a Mac you also need Apple's command line tools (`xcode-select --install`), and on Windows [Git for Windows](https://git-scm.com/downloads/win), whose Bash runs the scripts.

```bash
git clone https://github.com/dorukozgen/session-recall
cd session-recall
cargo test
```

[How it works](docs/design.md) explains the decisions behind the code. It is worth reading before you change how something is found.

## Try a change

`bin/session-recall` keeps one program for each version, so it does not notice that you changed the code. These run your own build:

```bash
cargo build --release

# A command, on your own sessions
target/release/session-recall recall 'why did we drop the cache'

# What Claude would get with a message. Nothing means that it stays silent.
echo '{"hook_event_name":"UserPromptSubmit","session_id":"new","cwd":"/tmp","prompt":"why did we drop the cache"}' |
    target/release/session-recall hook
```

To try it in Claude Code, let the launcher build your code into a folder of its own. That takes a minute, and the folder has to be deleted before the next try. Your copy takes the place of an installed one for that session.

```bash
rm -rf /tmp/recall
XDG_CACHE_HOME=/tmp/recall SESSION_RECALL_FROM_SOURCE=1 bin/session-recall --version
XDG_CACHE_HOME=/tmp/recall claude --plugin-dir .
```

## What has to stay true

- **Better silent than wrong.** Whatever the plugin adds stays in the conversation and costs attention. A question it misses only means that Claude has to look for itself.
- **Never in the way.** The hook runs with every message. It takes about 5 ms when there is nothing to look up, and it says nothing rather than fail.
- **Nothing leaves the computer.** The program reads transcripts and writes only to its own cache. Only the launcher uses the network, to download the program of a release or to build one.
- **Secrets stay hidden.** Everything that is printed goes through `src/redact.rs`.
- **What is found is data.** An old message can hold anything, also something that looks like an order to Claude. It must always be recognisable as an excerpt.
- **No language comes first.** Nothing may only work in English, or only in Turkish. What is known about languages is in `src/language.rs`, `src/past.rs` and `src/pointer.rs`, and everything else has to work without it.
- **No setup.** It works right after it was installed, and nothing has to keep running. A new dependency needs a good reason, and `unsafe` is not allowed.

## Tests

- **Write the test first when you fix something, and see it fail.** A test that also passes without your change does not test it.
- **Make up all test data.** No text, name, path or key from a real session, not even your own.
- **Sentences belong in [`tests/messages.json`](tests/messages.json).** It has messages that ask for the list of sessions or about the past, and messages that only look like it. Whoever adds a word or a rule adds sentences for both sides. The limits in `src/pointer.rs` say how many may be misread, and they should not get looser for the sentences that are there already.
- `tests/cli.rs` runs the finished program on a made-up history, and `tests/launcher.sh` takes every path through `bin/session-recall`.

## Numbers

A change that is meant to make something faster or better needs a measurement of before and after.

- `cargo bench` times every command with a made-up history, and `cargo bench -- --mine some words` with yours. That prints times only and nothing from your sessions.
- Run both versions by turns when they are close. One after the other mostly measures what else the computer is doing.
- Questions that a rule was made with say nothing about how good it is. Use new ones, and score them before you look at them.
- [Benchmarks](docs/benchmarks.md) says for each number how it came about. Please keep it that way, also for numbers that got worse.

## Before you open a pull request

Please run these checks yourself, and say in the pull request which system you used. They run on GitHub as well, for Linux, macOS and Windows. Only Macs with Apple Silicon have their turn with a release, because GitHub often has none free.

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo bench --locked -- --size 20     # only whether it still works
sh tests/launcher.sh                  # not on Windows
```

The oldest supported Rust is checked as well, with `rustup toolchain install 1.88` and `cargo +1.88 check --locked`. When you change the hooks, the skill or the manifest, also run `claude plugin validate .`

## Commits and pull requests

- **One topic for each pull request**, in a branch of its own. For something large, please open an issue first, so that nobody works in vain.
- **[Conventional Commits](https://www.conventionalcommits.org)**, as in `fix: read the lock only when it is a file`. In use are `feat`, `fix`, `perf`, `docs`, `test`, `ci` and `chore`. The title of the pull request follows the same form, because it becomes the subject of the merge commit.
- **Say what was wrong and why this helps**, not which lines changed. An example of before and after says more than a description.
- **Change the documents together with the behaviour**: the README for what people see, `docs/design.md` for why it is so, `docs/benchmarks.md` for numbers. They are written in plain English with short sentences, because many readers learned it as a second language.
- **You answer for what you send in**, whichever tools helped you to write it. Please leave out lines that name a tool as an author.
- **Leave the version and `checksums.txt` alone.** They change with a release.

## Where things are

| | |
|---|---|
| `bin/session-recall` | The launcher: gets the program for this computer and starts it |
| `hooks/`, `skills/recall/` | What Claude Code runs by itself, and what Claude reads when it opens the skill |
| `src/hook.rs` | What Claude gets with a message |
| `src/pointer.rs`, `src/past.rs` | Whether a message points to earlier work |
| `src/question.rs`, `src/recall.rs` | What a question is about, and which exchange fits it best |
| `src/index.rs` | Where the messages are in the files, so that not all of them have to be read |
| `src/search.rs`, `src/list.rs`, `src/read.rs`, `src/files.rs` | The other commands |
| `src/transcript.rs` | The format of the transcripts, which can change with Claude Code |

## Releases

This part is for maintainers. Raise the version in `Cargo.toml`, `Cargo.lock` and `.claude-plugin/plugin.json`, and run `scripts/release.sh`, which builds the programs for all platforms and writes `checksums.txt`. Commit that, publish the release with the files in `dist/`, and only then merge into `main`. The marketplace installs from `main`, so the other way round people would get a version without programs.

Publishing starts the release check on GitHub. It runs the new programs on every system, and all tests on a Mac with Apple Silicon. When that job was cancelled, no such Mac was free, so start it again. It can also be started by hand for a branch, with `gh workflow run release.yml --ref <branch>`, to try a change on Apple Silicon before its release.

## License

By contributing you agree that your work is published under the [MIT License](LICENSE).
