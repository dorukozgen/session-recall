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

**What is known comes to Claude, not the other way round.** A hook runs when a message is sent. If the message points to earlier work, it adds what fits to the context before Claude starts. If not, nothing happens, and that takes 5 milliseconds. When Claude or the user opens the skill, another hook looks the question up at that moment, so that the result is there together with the skill. A third one runs when a session starts and has everything new looked at in the background, so that the first message does not wait for it.

**Better silent than wrong.** Whatever is added stays in the conversation and costs attention. So it depends on how a message points back:

- It speaks of an earlier conversation, or of what was said or agreed in one ("what did we decide", "konuşmuştuk"). Then what comes closest is always added. When it holds less than half of the topic, Claude is told so and how to look further, which spares it a search for the same words.
- It only has words that may mean that ("did we", "yesterday", "hani"). Then something is added when it holds at least half of the topic, or 40% of it at the start of a session.
- It asks about something that has happened, and only the tense tells ("which pull request broke that", "kupon alanından neden vazgeçtik"). Then the same holds, and what is found has to be something that Claude has not spoken of in this conversation ([more on this](#questions-in-the-past-tense)).
- It wants to go on where something stopped. In a new session that means an earlier one, otherwise the one it is in, and nothing is added.
- It asks which sessions there are, or wants something done with those of some time or state ("reopen the chats from this morning"). Then the 20 that were active last are added, or those of the project if the message says so. When it also says what they were about, that is looked up first, and the list is only added when nothing fits.

  Programs have sessions and chats as well, so the word alone says nothing. The words of the sentence are weighed: a question for which ones, "my", a recent time, a state such as "running", and what one does with sessions. One of these is not enough, and anything that belongs to a program ("page", "endpoint", "user") rules it out (`src/pointer.rs`).

In all of these the topic needs words that are not everywhere, and Claude must not have talked about it in this conversation already. Long messages are left alone, because they bring their context along. Of 1,236 short messages in a real history, 16 get excerpts and 14 the list of sessions. The skill covers everything else.

**What a session has forgotten is past as well.** After a long session is compacted, Claude only has a summary. What was said before that is recalled like any other session.

**A skill and a command, no MCP server.** Tools of an MCP server are checked in auto mode just like commands, even when they are marked as read-only: 0.4 to 0.9 seconds for each call. A server would also have to run all the time, once for every session.

**An index of places, not of text.** Of 3 GB, 65 MB are conversation. The program looks at every line once and remembers where the useful ones are and what kind they are. From then on it reads only those: the end of a session, or the request that an answer belongs to, is a few lines from a known place, however long the session is. This keeps no second copy of your conversations, and with it no second copy of anything secret in them. For 4.5 GB the index has 0.7 MB. What a line means is decided anew each time, by the same code as before, so the index makes a command faster and is not meant to change what it says. The tests hold it to that.

**The index is not trusted.** Transcripts only grow, so one that has changed is looked at from where it ended before, if samples from 17 places before that are the same. They cover all of a small transcript and 68 KB of a large one. Anything put in or taken out moves what comes after it, so that shows. What does not show is one line of a large transcript that is replaced by another of exactly the same length. Claude Code does not do that. If the samples differ, the transcript is looked at from the start. A line is only used if it still begins and ends where the index says, and otherwise the transcript is read in full. A damaged index is thrown away. A test makes hundreds of random changes to transcripts and compares each answer with reading everything.

**No setup.** The repository has no binaries, because every install would then download those of all platforms and versions. On first use `bin/session-recall` downloads the one for this computer from the release, and only runs it when it matches `checksums.txt` and reports the right version. In every other case it builds the program from the locked dependencies. The result is kept in the user's cache folder, once per version. The hooks do this in the background when a session starts, so that no message has to wait for it. Only one process does it at a time, others wait or leave it alone. One that has been at it for more than an hour is taken for gone. When it does not work, the user is told once, and it is not tried again before the next day or until someone runs the command. Building happens in the folder of the plugin, because Cargo obeys the settings of the folder it is started in, and a hook is started in whatever project is open.

The checksums are part of the repository, so replacing a file of a release is not enough to get it run.

**The conversation by default.** These are left out:

- tool calls and results, unless `--tools` is given
- compaction summaries, unless `--summaries` is given, because they repeat the conversation
- text Claude Code adds to user messages, such as reminders and notifications, and what it says in Claude's place, such as "API Error"
- the session the command runs in

Messages typed while Claude was working are stored differently, as attachments. They are included.

**Tolerant reading.** The format is not documented. A line that does not parse or has an unknown type is skipped, and so is a last line that is still being written.

## Recalling

`search` needs every word. A question has words nobody used back then, and says little about which of many similar conversations is meant. So `recall` works differently. It looks for the exchange that is meant, a request with everything Claude answered to it, and shows several, because Claude sees from a few lines which one it is.

1. Common words are dropped, and so are those that only point to the past, like "decide" or "remember". Which ones these are depends on the language, and the words themselves tell which one that is. When nothing is left, the question is about the last session of the project.
2. Each word is weighed by how rare it is in the history. A word nobody ever used weighs most, so a question about something that never came up fits nothing.
3. Endings are taken off, but only those of the language the question is in. In Turkish hardly any word comes without one, so "oturumlarını" has to find "oturum" and "oturumdaki". In English "-in" is no ending, so "login" does not find "log". The same word with another ending counts for a little less, and one that only begins the same for much less.
4. A message fits as well as the weight that is found within 400 bytes of it, and a little for what is elsewhere in it. What an answer lacks counts as well when it is in its request, because a question often has words from both.
5. Long messages have many words by chance, so they count for less. Messages from a session with a fitting name, from the same project and from recent days count for more.
6. Up to ten exchanges are shown, each with its request, as long as they fit at least 55% as well as the best one. They share a fixed amount of room: when one is far ahead it gets more than half of it, with what came of it: the last answer to the request, and what the user said to that. Most of what Claude says on the way is about what it does next, and passed over.
7. What comes along with a message has to be shorter, because nobody asked for it. When no other exchange comes within 80% of the best one, and none of them has more of the topic, only the best one is shown, and Claude is told how to see the others. It is nearly always the right one then. When others are closer, the right one is further down in every second case, so all of them are shown.
8. If the question names a session, the way it ended is shown as well, and if it is about files, those that were changed.

English, Turkish, German, French, Spanish, Portuguese and Italian are known this way (`src/language.rs`). A single short word does not decide on the language, because "mit", "os" and "man" are words here and names there, and a word in capitals is always a name. Any other language works as well, only less precisely: words that are in every message count for little anyway, and the beginning of a long word is enough to notice most of its forms. Chinese, Japanese and Thai are written without spaces, so there every two letters count as a word.

The numbers behind this were chosen by how often the right exchange came up for questions like the ones people ask, and then checked with questions that had no part in it. [Benchmarks](benchmarks.md#finding-what-is-meant) has the results. Some ideas made no difference there and were left out: a dictionary of Turkish and English words for the same thing, what the exchanges before and after hold, and counting rare words for even more.

## Questions in the past tense

Many questions about earlier work have no word that says so. "Which pull request did that break" only has a question and a verb in the past tense. That is just as well how one asks about what happened a minute ago, so two things have to be told apart.

**Is it such a question?** `src/past.rs` has a small table for each of the seven languages: words that ask, the usual verbs in the past, and endings that hardly any other word has. The language of a line is decided first, because "was" asks in German and tells of the past in English. Then it looks at one part of a sentence at a time, because "I restarted it, what should I do next" asks nothing about the past. What makes this harder than it sounds:

- Words that ask also join sentences. "Show me which tests failed", "ya encontré por qué fallaba" and "I updated it, which broke the build" ask nothing. So such a word only counts at the beginning of its part of a sentence. Before it there can be "so", "can you tell me" or "I forgot", and what the question is about ("la rama del rediseño cómo se llamaba"). In the languages that also ask after the verb it counts there as well ("on a choisi quoi"), and in Turkish anywhere before the verb.
- Some of them also mean "as" or "because": "como te dije, no lo toques", "lascia stare, perché l'ho già fatto". Next to another part of a sentence they do not count.
- The verb can belong to something else. "How do I undo a commit that was pushed" and "what happens if the token was revoked" are about now. So the question's own verb decides, and what comes after a condition or another question does not count.
- The same form can be a state. "Why is this deprecated" and "warum ist das als veraltet markiert" are about now.
- Many nouns look like verbs: "estado", "données", "Zertifikat", "el siguiente paso". So a participle only counts together with "have" or "be", and what follows an article is a noun. In Turkish the last verb of a clause decides: in "redirecti kaldırdık" the first word is the thing that was removed.
- "What if we moved it" and "ne yazık ki düzelmedi" are fixed phrases.

**Is it about the work at hand?** The conversation itself tells. What the best match has of the topic is compared with what Claude has said since the session began or was last compacted. The words that are new have to weigh enough: about two ordinary words, or one that is rare. Verbs in the past do not count for this. "Where did you save the video" has hardly any other word, and people have saved things in every session. After "did" the verb looks like any other word. The usual ones are known, and when there is none of them, the word that weighs most does not count. So "why did the test fail" has nothing new when Claude has spoken of the test. What the user said does not count as known, because that can be the same question, asked once more in other words.

In a session that has only begun Claude has said nothing, so everything is new. There, three things are different:

- The topic only has to say something at all, like that of any other question.
- 40% of it is enough in place of half. For questions about earlier work, matches between 40% and 50% were right as often as those above: 21 of 25, and 111 of 132. This also holds for words such as "did we" or "hani".
- A question for yes or no, such as "did you run the tests", counts. Later it is about the work at hand.

What did not help: letting verbs weigh less when messages are ranked, asking for a single rare word instead of enough weight in total, comparing how well the conversation as a whole fits, which fails when its words were never said in one breath, and asking for something new when a message has words such as "did we". That changed nothing for real messages, and lost some that were right.

## Searching

1. Sessions are picked by project and by the time they were last written.
2. The index says where their messages are. What is new since it was written is looked at first, in pieces of 16 MB and in parallel.
3. A line that has none of the words is passed over without being parsed. This looks at the raw JSON, with letters written as numbers as the one exception.
4. `sonic-rs` parses the few fields that matter and passes over the rest without building it.
5. Text and query are lowercased and stripped of accents. Every query word has to begin a word of the message.
6. Matches rank by how close together the words are (a phrase, near, anywhere in the message), then by date.
7. Copies of a message in resumed or forked sessions are shown once.

## Listing sessions, and how one ended

`list` does not look at more than it shows, and does without the index:

1. The files are sorted by when they were written last. Nothing can have happened in a session after that, so the ones that were active last are among the first of them, and the others are not opened.
2. The last 64 KB of a file mostly have both the last message and the name, because Claude Code writes the name again and again. Of 142 real sessions, 24 had the last message further back, before something long that Claude Code adds after an answer. The name can be megabytes back in or after a long turn. So the search goes on from there, in steps of 256 KB and up to 16 MB, and only a line that was cut is read again.
3. Now and then a message is stored after others that came later, one in 350 in a real history. So the latest time in the part with the last message counts. The times are compared without reading the lines they are in.
4. The name that the user chose counts more than a generated one, and Claude Code writes them one right after the other.
5. A session without a name is shown with its first request, from the start of the file.
6. That is cleaned of credentials like everything else. Getting the patterns for this ready takes longer than all the rest, so each is only used where the text has something that it could match.

How many sessions there are is how many files there are. That nothing happened in one is only noticed when it is looked at.

What the last message is also tells whether Claude was done: after an answer it was, and after a request, a tool or an error it was not.

Version 0.4.0 read six lines of every session by the index, which it had to load and check first, and cleaned a first request of each. Half of the time went into requests that nobody saw.

With words, `list` looks at the end of every session, and takes the first requests from the index.

`read` with a session id alone reads the last messages from the places that the index has, also in a session of more than a gigabyte. The price is that a long session does not show how many messages it has.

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
