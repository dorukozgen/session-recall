//! Whether a message asks about something that has happened.
//!
//! "Which change broke that" has no word that points to earlier work. All that
//! tells is a question together with a verb in the past tense.
//!
//! This is not a grammar. It knows the words that ask, the most usual verbs and
//! the endings that hardly any other word has. What it takes for a question by
//! mistake is only looked up, and nothing is said unless something fits.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::language::Language;
use crate::query::fold;

/// What a message asks about the past.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Asks {
    /// What, which, why or how it was.
    What,
    /// Only whether it was.
    Whether,
}

/// Finds out whether a message asks about something that has happened, by
/// nothing but the tense of its verbs.
pub(crate) fn asks_about_the_past(message: &str) -> Option<Asks> {
    let asked = message.lines().flat_map(|line| {
        // The same word can be another in the next language: "was" asks in German.
        let languages = Language::likely(line).into_iter();
        languages.filter_map(|language| language.tense.asks_in(line))
    });
    asked.min()
}

/// Nobody writes so many words without a sign between them. The words of a clause
/// are compared with each other, and in a pasted log that would take forever.
const MOST_WORDS: usize = 100;

/// A part of a sentence, with a verb of its own.
struct Clause {
    words: Vec<Word>,
    /// Whether it ends with a question mark, or begins like a question in French.
    is_question: bool,
    /// The signs before and after it.
    before: Option<char>,
    after: Option<char>,
}

/// A word in small letters, as it is written and without accents.
struct Word {
    written: String,
    plain: String,
    /// Whether it is a part of something like "built-in".
    is_part: bool,
    /// Whether it is a part of a name like "isLoaded", "saved.json" or `updated_at`.
    is_name: bool,
}

/// Takes a line apart where one statement or question ends and another begins,
/// which is also before a word like "but".
fn clauses(line: &str, but: &str) -> Vec<Clause> {
    let mut clauses = Vec::new();
    let mut words: Vec<Word> = Vec::new();
    let mut last_sign = None;
    let mut end = |words: &mut Vec<Word>, sign: Option<char>| {
        if !words.is_empty() {
            // Not "c'est ce que je voulais".
            let is_in_french = |at: usize| {
                let is = |at: usize, list: &str| words.get(at).is_some_and(|word| word.is_in(list));
                is(at, "est")
                    && is(at + 1, "ce")
                    && is(at + 2, "que qu")
                    && !(at > 0 && is(at - 1, "c"))
            };
            clauses.push(Clause {
                is_question: sign == Some('?') || (0..words.len()).any(is_in_french),
                before: last_sign,
                after: sign,
                words: std::mem::take(words),
            });
        }
        last_sign = sign;
    };
    for piece in line.split_whitespace() {
        let whole = piece.trim_matches(|c: char| !c.is_alphanumeric());
        let (is_part, is_name) = (whole.contains('-'), is_name(whole));
        let piece: String = piece.nfc().collect::<String>().to_lowercase();
        let is_between = |c: char| !c.is_alphanumeric() && !is_combining_mark(c);
        for written in piece.split(is_between).filter(|word| !word.is_empty()) {
            let word = Word {
                is_part,
                is_name,
                ..Word::new(written)
            };
            let begins_another = word.is_in(but);
            if begins_another || words.len() == MOST_WORDS {
                end(&mut words, None);
            }
            if !begins_another {
                words.push(word);
            }
        }
        let last = piece.trim_end_matches(['"', '\'', ')', '”', '’']);
        if last.ends_with([',', ';', ':', '.', '!', '?', '…']) {
            end(&mut words, last.chars().next_back());
        }
    }
    end(&mut words, None);
    clauses
}

/// Whether something without a space is a name in a program and no word, or made of
/// several: "isLoaded", "saved.json", `updated_at`.
pub(crate) fn is_name(text: &str) -> bool {
    let mut letters = text.chars().skip_while(|c| !c.is_lowercase());
    text.contains(['.', '/', '\\', '_', ':', '@', '#', '=']) || letters.any(char::is_uppercase)
}

impl Word {
    fn new(written: &str) -> Self {
        Self {
            written: written.to_owned(),
            plain: fold(written),
            is_part: false,
            is_name: false,
        }
    }

    /// Whether a list has the word. A star stands for any letters. What is in the
    /// list with an accent has to be written with it, and what has an equals sign
    /// before it exactly as it is there.
    fn is_in(&self, list: &str) -> bool {
        list.split_ascii_whitespace().any(|entry| self.is(entry))
    }

    /// The same, for the words that are in a list as a whole.
    fn is_listed(&self, list: &str) -> bool {
        let mut entries = list.split_ascii_whitespace();
        entries.any(|entry| !entry.contains('*') && self.is(entry))
    }

    fn is(&self, entry: &str) -> bool {
        if let Some(exact) = entry.trim_start_matches('*').strip_prefix('=') {
            return self.written == exact;
        }
        let (end, beginning) = (entry.strip_prefix('*'), entry.strip_suffix('*'));
        let is = |word: &str| match (end, beginning) {
            (Some(end), Some(_)) => word.contains(end.trim_end_matches('*')),
            (Some(end), None) => word.ends_with(end),
            (None, Some(beginning)) => word.starts_with(beginning),
            (None, None) => word == entry,
        };
        is(&self.written) || is(&self.plain)
    }
}

/// How questions and the past tense look in a language. Where a list has a plus
/// sign, the first word only counts when the other one follows: "do+you".
pub(crate) struct Tense {
    /// Words with which another statement or question begins.
    but: &'static str,
    /// Words with which a condition begins. What is asked about ends before it.
    until: &'static str,

    /// Words that ask something at the beginning of a clause, and after its only
    /// verb: "on a choisi quelle lib".
    asks: &'static str,
    /// Words that ask what the verb after them says, wherever they are.
    asks_before: &'static str,
    /// Words that also join two parts of a sentence, as in "the file which was
    /// changed". They only ask something at the beginning.
    asks_in_front: &'static str,
    /// Words that mostly say when or where, as in "when i clicked it crashed".
    asks_seldom: &'static str,
    /// Those of all these words that ask how to do something as well.
    asks_how: &'static str,
    /// Those that join even at the beginning, after a comma: ", which broke it".
    joins: &'static str,
    /// Those that give a reason there: ", perché l'ho già fatto".
    because: &'static str,
    /// Those that mean "as" next to another clause: "como te dije, no lo toques".
    like: &'static str,
    /// What looks like a question and is none: "what about". It can begin before
    /// the word that asks, which is then the one without a star.
    phrases: &'static [&'static str],
    /// What can come before a question: "so what", "for which", "can you tell me".
    fillers: &'static str,
    /// Who says one of these asks for what comes next: "i forgot which one it was".
    forgets: &'static str,
    /// With one of these a clause asks nothing: "neden çalışmadığını buldum".
    rules_out: &'static str,
    /// With one of these after it, a word asks wherever it is: "what limit did".
    inverts: &'static str,
    /// The most usual verbs in the form they have there: "how did the test end".
    usual: &'static str,
    /// Verbs that ask about now, whatever comes later: "how do i undo what was".
    present: &'static str,
    /// Verbs that begin a question for yes or no: "did it finish".
    begins: &'static str,
    /// Words that ask for yes or no, right after a verb or somewhere before one.
    whether: &'static str,
    /// What stands between two things: "was it this or that".
    or: &'static str,
    /// With one of these somebody tells what they did, or it is a condition: "ho
    /// provato con node 20 o 22".
    tells: &'static str,

    /// Verbs in the past tense, also those that `form` knows.
    past: &'static str,
    form: fn(&str) -> bool,
    /// What looks like one of them by its ending, but is not.
    not_past: &'static str,
    /// Those that are nouns with one of `articles` close before them.
    nouns: &'static str,
    /// Forms that are the same in the present: "elegimos".
    either: &'static str,
    /// Words that make a description of the form before them: "marked as".
    describes: &'static str,
    /// Forms that describe a thing between one of `determiners` and its name:
    /// "which scheduled jobs".
    adjectives: &'static str,
    determiners: &'static str,
    /// Verbs that tell of now, where the last verb tells the time of a clause.
    /// What looks like a verb before it can be a noun with an ending.
    still: &'static str,
    /// Forms that cannot be such a noun.
    surely: &'static str,

    /// Forms of the past that need a verb of `have` before them.
    participles: &'static str,
    participle: fn(&str) -> bool,
    have: &'static str,
    /// Those that need one of `be`, as in "ist gesunken" or "has written". With
    /// others `be` tells of a state: "is marked".
    gone: &'static str,
    be: &'static str,
    /// Before `be` these make a past of all of them: "si è risolto".
    reflexive: &'static str,
    /// How many words can be between a verb of `have` or `be` and its form, and
    /// which ones, if only some of them can.
    reach: usize,
    between: &'static str,
    /// Whether that verb comes last where a clause only adds to another one.
    ends_with_verb: bool,
    /// After one of these comes a noun, whatever it looks like: "lo stato".
    articles: &'static str,

    /// In English the same forms need no other verb, unless one of these is there.
    now: &'static str,
    /// Or one of these before it.
    now_before: &'static str,
    /// Verbs that are the same in the present. After who did it they are taken for
    /// the past, "the limit we set", but not after one of `wishes`.
    same: &'static str,
    wishes: &'static str,
    /// Who did it.
    subjects: &'static str,
}

const fn never(_: &str) -> bool {
    false
}

const NOTHING: Tense = Tense {
    but: "",
    until: "",
    asks: "",
    asks_before: "",
    asks_in_front: "",
    asks_seldom: "",
    asks_how: "",
    joins: "",
    because: "",
    like: "",
    phrases: &[],
    fillers: "",
    forgets: "",
    rules_out: "",
    inverts: "",
    usual: "",
    present: "",
    begins: "",
    whether: "",
    or: "",
    tells: "",
    past: "",
    form: never,
    not_past: "",
    nouns: "",
    either: "",
    describes: "",
    adjectives: "",
    determiners: "",
    still: "",
    surely: "",
    participles: "",
    participle: never,
    have: "",
    gone: "",
    be: "",
    reflexive: "",
    reach: 3,
    between: "",
    ends_with_verb: false,
    articles: "",
    now: "",
    now_before: "",
    same: "",
    wishes: "",
    subjects: "",
};

/// The time that a word tells.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Time {
    Past,
    /// The past or the present.
    Either,
    None,
}

/// The verbs of a line that say what was done, without accents.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Deeds {
    pub verbs: Vec<String>,
    /// One of these is a verb as well, and nothing tells which: "why did the last
    /// test fail".
    pub one_of: Vec<String>,
}

/// So many words can be between a word that asks and its verb.
const FAR: usize = 5;

impl Tense {
    /// Finds the verbs of a line that say what was done.
    pub(crate) fn deeds(&self, line: &str) -> Deeds {
        let mut deeds = Deeds::default();
        for clause in clauses(line, self.but) {
            let times = self.times(&clause.words);
            let helps = clause
                .words
                .iter()
                .position(|word| word.is_in(self.inverts));
            let after = helps.map_or(usize::MAX, |helps| helps + 1);
            // "How did the migration go", but not "why did the build fail".
            let is_usual = |at: usize| {
                let is_article = at > 0 && clause.words[at - 1].is_in(self.articles);
                at >= after && clause.words[at].is_in(self.usual) && !is_article
            };
            let usual: Vec<bool> = (0..times.len()).map(is_usual).collect();
            let is_known =
                (0..times.len()).any(|at| at >= after && (usual[at] || times[at] != Time::None));
            let after = if is_known { usize::MAX } else { after };
            for (at, (word, time)) in clause.words.into_iter().zip(times).enumerate() {
                if time != Time::None || usual[at] {
                    deeds.verbs.push(word.plain);
                } else if at >= after {
                    deeds.one_of.push(word.plain);
                }
            }
        }
        deeds
    }

    /// What a line asks about the past.
    fn asks_in(&self, line: &str) -> Option<Asks> {
        let clauses = clauses(line, self.but);
        let asked = (0..clauses.len()).filter_map(|number| self.asks(&clauses, number));
        asked.min()
    }

    /// What one of the clauses asks about the past.
    fn asks(&self, clauses: &[Clause], number: usize) -> Option<Asks> {
        let clause = &clauses[number];
        let words = &clause.words;
        // Most of what people write asks nothing, and that has to be found out quickly.
        let is_sign = |at: usize| {
            let word = &words[at];
            let is_asking = self.is_question_word(word) || is_there(words, at, self.begins);
            is_asking || word.is_in(self.whether) || word.is_in(self.or)
        };
        // "What I tried: a restart" is a heading.
        let is_heading = clause.after == Some(':');
        if is_heading || !clause.is_question && !(0..words.len()).any(is_sign) {
            return None;
        }
        let first = self.first(words)?;
        let times = self.times(words);
        let has_past = |from: usize| times[from..].contains(&Time::Past);
        let before = number.checked_sub(1).map(|before| &clauses[before]);
        let is_added = clause.before == Some(',') && self.only_adds(clause, before, first, &times);
        let is_all = clauses.len() == 1;

        let is_what = |at: usize| {
            let Some(asked) = self.asked(clause, first, at, &times, is_all) else {
                return false;
            };
            let word = &words[at];
            let is_today = |word: &Word| word.is_in("ahora agora");
            // "Qué mostramos si falla" is about now.
            let is_all_asked = asked.end == words.len();
            let is_past = |time: &Time| match time {
                Time::Past => true,
                Time::Either => {
                    is_all_asked && !word.is_in(self.asks_how) && !words.iter().any(is_today)
                }
                Time::None => false,
            };
            !(is_added && at == first) && times[asked].iter().any(is_past)
        };
        // "You suggested a library, which one?" has the verb before the question.
        let is_all_of_it = |before: &Clause| {
            let is_asking = |word: &Word| self.is_question_word(word) || word.is_in("one ones ca");
            let is_open = |word: &Word| self.is_question_word(word) && !word.is_in(self.asks_how);
            words.iter().any(is_open)
                && words.iter().all(is_asking)
                && self.times(&before.words).contains(&Time::Past)
        };
        if (0..words.len()).any(is_what) || before.is_some_and(is_all_of_it) {
            let is_command = |last: &Word| last.is_in(COMMANDS_AT_THE_END);
            return (!words.last().is_some_and(is_command)).then_some(Asks::What);
        }

        // "You did run it" has who did it before the verb.
        let is_told = words[..first].iter().any(|word| word.is_in(self.subjects));
        let begins = is_there(words, first, self.begins) && !is_told;
        let is_other = self.is_question_word(&words[first])
            || !clause.is_question && self.is_phrase(words, first) && !has_past(first + 1)
            || words.iter().any(|word| word.is_in(self.rules_out));
        let is_condition = is_there(words, first, self.until);
        // "I tried it with 20 or 22" tells something, "did I keep it or not" does not.
        let is_choice = |at: usize| {
            let is_or_not = words
                .get(at + 1)
                .is_some_and(|not| not.is_in("pas no nao non"));
            at > first && has_past(0) && (is_or_not || has_past(at) || !self.tells(words))
        };
        let is_about_it = |at: usize| {
            let is_next = at > 0 && times[at - 1] == Time::Past;
            words[at].is_in(self.whether) && (is_next || has_past(at))
                || words[at].is_in(self.or) && !is_condition && is_choice(at)
        };
        let is_whether = (begins || clause.is_question) && !is_other && has_past(0);
        (is_whether || (0..words.len()).any(is_about_it)).then_some(Asks::Whether)
    }

    /// Where a question can begin: after "so" and "can you tell me", and after "i
    /// forgot" and the like.
    fn first(&self, words: &[Word]) -> Option<usize> {
        let mut first = (0..words.len()).find(|&at| !is_there(words, at, self.fillers))?;
        let asks = |at: usize| {
            words
                .get(at)
                .is_some_and(|word| self.is_question_word(word))
        };
        // "When and why did we drop it"
        while asks(first) && asks(first + 2) && words[first + 1].is_in(AND) {
            first += 2;
        }
        // "I remember that" asks nothing.
        let asks = self.forgot(words).and_then(|forgot| {
            let mut close = (forgot + 1..words.len()).take(FAR);
            close.find(|&at| self.is_question_word(&words[at]) && !words[at].is_in("=que =qu =che"))
        });
        Some(asks.unwrap_or(first))
    }

    /// Where somebody says that they do not know something any more.
    fn forgot(&self, words: &[Word]) -> Option<usize> {
        (0..words.len()).find(|&at| is_there(words, at, self.forgets))
    }

    /// Whether some words tell what somebody did, and ask nothing.
    fn tells(&self, words: &[Word]) -> bool {
        let is_one = |at: usize| !self.is_question_word(&words[at]);
        (0..words.len()).any(|at| is_one(at) && is_there(words, at, self.tells))
    }

    /// The part of a clause with the verb that a word asks about, if it asks at all.
    fn asked(
        &self,
        clause: &Clause,
        first: usize,
        at: usize,
        times: &[Time],
        is_all: bool,
    ) -> Option<Range<usize>> {
        let words = &clause.words;
        let (word, all) = (&words[at], words.len());
        if !self.is_question_word(word) || self.is_phrase(words, at) || self.is_about_now(words, at)
        {
            return None;
        }
        if word.is_in(self.asks_before) {
            let is_inside = words[at..].iter().any(|word| word.is_in(self.rules_out));
            if is_inside && self.forgot(words).is_none() || self.tells(words) {
                return None;
            }
            // It can also come last, right after the verb.
            let is_last = at > 0 && at + 1 == all;
            return Some(if is_last { at - 1..all } else { at..all });
        }
        let asked = at..self.end(words, at);
        let is_mostly_other = word.is_in(self.asks_seldom) && !word.is_in(self.asks);
        if !is_mostly_other && (at == first || self.is_inverted(words, at)) {
            let is_like =
                clause.after == Some(',') && !clause.is_question && self.is_like(words, at);
            return (!is_like && !self.names_a_thing(words, at, times)).then_some(asked);
        }
        // "C'était quoi" and "ils ont répondu quoi" ask wherever it is, and in French and
        // the like other words do at the end: "ça a planté pourquoi".
        let is_over = times[..at].contains(&Time::Past);
        let is_last = at + 1 == all && is_over && self.inverts.is_empty();
        let is_told =
            self.tells(&words[..at]) && words[..at].iter().any(|word| word.is_in(FOUND_OUT));
        if word.is("quoi") || is_last && !is_told {
            return Some(0..all);
        }
        if word.is_in(self.asks) {
            // "La query era lenta per quale motivo". What has a verb after the word is
            // a part of something else: "ho capito qual era il problema".
            let lists = [self.have, self.be, self.subjects];
            let is_verb = |at: usize| {
                times[at] != Time::None || lists.iter().any(|list| words[at].is_in(list))
            };
            let is_open = !(at + 1..all).any(is_verb);

            // "Trouve" is one, and "trouvé" is not.
            let is_command =
                |before: usize| times[before] == Time::None && words[before].is_in(COMMANDS);
            let is_command = (0..at).any(is_command);
            return if clause.is_question && !is_command {
                Some(if is_open { 0..all } else { asked })
            } else {
                // "El script que me diste cuál era" has it at the end.
                let is_end = at + 2 == all && times[at + 1] == Time::Past;
                // "En staging qué versión pusimos" begins with what it is about.
                // But not "au moment où" and "la branche sur laquelle".
                let is_topic = (words[0].is_in(BEFORE_A_TOPIC) || words[0].is_in(self.articles))
                    && at <= first + 5
                    && !is_over
                    && !word.is_in("où lequel laquelle lesquels lesquelles");
                if is_command || is_told {
                    None
                } else if is_topic {
                    Some(asked)
                } else {
                    (is_end || is_open && is_over).then_some(0..all)
                }
            };
        }
        // "Lo script di backup dove l'abbiamo messo" ends with the verb. But "la página de
        // onde veio" names a page.
        let is_thing =
            |at: usize| words[at].is_in(self.articles) || words[at].is_in(BEFORE_A_TOPIC);
        let ends = times.last().is_some_and(|time| *time != Time::None);
        let is_part = at > 0 && words[at - 1].is_in("de da di do");
        let is_named = is_thing(0) && !is_over && !is_part;
        if word.is_in(self.asks_how) && !self.ends_with_verb && is_named && ends {
            return Some(at..all);
        }
        // English shows by the order of its words that "when did we drop it" asks. In
        // the others "when we dropped it" is a question if there is nothing else. But
        // "quand le paiement a échoué affiche un message" says when to do something.
        let is_over = times.iter().rposition(|time| *time == Time::Past);
        let is_all_said = is_over.is_some_and(|verb| verb + 2 >= all);
        let is_thing = words
            .get(at + 1)
            .is_some_and(|next| next.is_in(self.articles))
            && !is_there(words, at + 1, "a+gente");
        let is_open = self.inverts.is_empty() && is_all && (!is_thing || is_all_said);
        let is_only = || times.iter().filter(|time| **time != Time::None).count() == 1;
        let is_marked = clause.is_question || is_open && is_only();
        let is_asking =
            is_mostly_other && (is_there(words, at + 1, self.begins) || at == first && is_marked);
        is_asking.then_some(asked)
    }

    /// Where the part of a clause ends that a word asks about: where a condition or
    /// another question begins.
    fn end(&self, words: &[Word], at: usize) -> usize {
        let is_how = words[at].is_in(self.asks_how);
        let asks = |at: usize| {
            words
                .get(at)
                .is_some_and(|word| self.is_question_word(word))
        };
        let ends = |next: usize| {
            is_there(words, next, self.until)
                || words[next].is_in(AND) && asks(next + 1)
                // "Cómo veo quién cambió esto" asks how to see it. But "comment est-ce
                // qu'on a" and "cómo es que se" are one question.
                || is_how && next > at + 1 && asks(next) && !words[next - 1].is_in("ce es é è")
        };
        let end = (at + 1..words.len()).find(|&next| ends(next));
        end.unwrap_or(words.len())
    }

    /// Whether the verb that belongs to a word that asks tells of now, as in "how do
    /// i undo a commit that was pushed".
    fn is_about_now(&self, words: &[Word], at: usize) -> bool {
        let after = &words[at + 1..];
        if self.ends_with_verb {
            // "Wie mache ich das" has the verb there, and then who does it.
            let lists = [self.have, self.be, self.past];
            let is_known = |verb: &Word| lists.iter().any(|list| verb.is_in(list));
            // "Welche version wir genommen haben" has it at the end.
            let is_over = words.last().is_some_and(is_known);
            return matches!(after, [verb, who, ..] if who.is_in(self.subjects)
                && !is_known(verb) && !verb.is_in(self.subjects)
                && (!is_over || who.is("ich") && verb.plain.ends_with('e')));
        }
        let lists = [self.present, self.past, self.inverts, self.subjects];
        let mut near = after.iter().take(FAR);
        let verb = near.find(|word| lists.iter().any(|list| word.is_in(list)));
        verb.is_some_and(|verb| verb.is_in(self.present))
    }

    /// Whether a word that can mean "as" does so: "como te dije, no lo toques" and
    /// "como el build falló, mira los logs".
    fn is_like(&self, words: &[Word], at: usize) -> bool {
        let is_thing = !self.ends_with_verb
            && words
                .get(at + 1)
                .is_some_and(|next| next.is_in(self.articles));
        words[at].is_in(self.like) && (is_thing || words.iter().any(|word| word.is_in(SAID)))
    }

    /// Whether what begins like a question only names something: "what you wrote is
    /// wrong". English asks with the verb before who did it.
    fn names_a_thing(&self, words: &[Word], at: usize, times: &[Time]) -> bool {
        const SAYS_HOW_IT_IS: &str = "is isnt isn was wasnt wasn are were s has needs works looks";
        let is_told = words
            .get(at + 1)
            .is_some_and(|who| who.is_in(self.subjects));
        if self.ends_with_verb {
            // "Was du geschrieben hast stimmt nicht" goes on after the verb.
            let lists = [self.have, self.be, self.past];
            let is_verb = |last: &Word| lists.iter().any(|list| last.is_in(list));
            return is_told && !words.last().is_some_and(is_verb);
        }
        let verb = (at + 1..words.len()).find(|&at| times[at] == Time::Past);
        !self.inverts.is_empty()
            && is_told
            && verb.is_some_and(|verb| {
                let mut after = words[verb + 1..].iter();
                after.any(|word| word.is_in(SAYS_HOW_IT_IS))
            })
    }

    /// Whether a clause after a comma only adds something to the one before it, as
    /// in "I updated it, which broke the build".
    fn only_adds(
        &self,
        clause: &Clause,
        before: Option<&Clause>,
        first: usize,
        times: &[Time],
    ) -> bool {
        // "Can you tell me, which one was it" asks all the same.
        let is_request = |before: &Clause| {
            let words = &before.words;
            (0..words.len()).all(|at| is_there(words, at, self.fillers))
                || self.forgot(words).is_some()
        };
        if clause.is_question || before.is_none_or(is_request) {
            return false;
        }
        let words = &clause.words;
        let is_verb = |at: usize| words[at].is_in(self.have) || words[at].is_in(self.be);
        let is_finite = |at: usize| is_verb(at) || words[at].is_in(self.past);
        if self.ends_with_verb {
            return (first + 1..words.len()).find(|&at| is_finite(at)) == Some(words.len() - 1);
        }
        if words[first].is_in(self.because) || self.is_like(words, first) {
            return true;
        }
        let next = (first + 1..words.len()).find(|&at| !words[at].is_in(ADVERBS));
        let is_next = |next: usize| {
            let is_other = words[next].is_in(self.subjects) || words[next].is_in(self.now);
            times[next] != Time::None || is_verb(next) || is_other
        };
        words[first].is_in(self.joins) && next.is_some_and(is_next)
    }

    /// Whether a word can ask for something, and not only for yes or no.
    fn is_question_word(&self, word: &Word) -> bool {
        let lists = [
            self.asks,
            self.asks_before,
            self.asks_in_front,
            self.asks_seldom,
        ];
        lists.iter().any(|list| word.is_in(list))
    }

    /// Whether a word belongs to something that only looks like a question.
    fn is_phrase(&self, words: &[Word], at: usize) -> bool {
        self.phrases.iter().any(|phrase| {
            let entries: Vec<&str> = phrase.split(' ').collect();
            let asks = entries.iter().position(|entry| !entry.starts_with('*'));
            let start = asks.and_then(|asks| at.checked_sub(asks));
            let words = start.and_then(|start| words.get(start..start + entries.len()));
            words.is_some_and(|words| {
                words
                    .iter()
                    .zip(&entries)
                    .all(|(word, entry)| word.is(entry))
            })
        })
    }

    /// Whether the verb comes before who did it, as only questions have it. In
    /// "undo what you did" it does not.
    fn is_inverted(&self, words: &[Word], asks: usize) -> bool {
        let after = words.iter().enumerate().skip(asks + 1).take(FAR);
        let mut after = after.take_while(|(_, word)| !word.is_in(self.subjects));
        let verb = after.find(|(_, word)| word.is_in(self.inverts));
        let is_helped =
            verb.is_some_and(|(at, _)| at > asks + 1 || !words[asks].is_in("who which"));
        // "In the old project how was it done"
        let next = words.get(asks + 1);
        let is_was = words[asks].is_in("how why where when")
            && !self.inverts.is_empty()
            && next.is_some_and(|next| next.is_in("was were wasnt werent"));
        // "Beim Checkout welchen Anbieter haben wir genommen"
        let is_finite = |word: &Word| word.is_in(self.have) || word.is_in(self.be);
        let mut pairs = words[asks + 1..].windows(2).take(3);
        let is_german = self.ends_with_verb
            && pairs.any(|pair| is_finite(&pair[0]) && pair[1].is_in(self.subjects));
        is_helped || is_was || is_german
    }

    /// The time that each word of a clause tells.
    fn times(&self, words: &[Word]) -> Vec<Time> {
        // "Can you tell me" says nothing about the time of what comes after it.
        let first = (0..words.len()).find(|&at| !is_there(words, at, self.fillers));
        let first = first.unwrap_or_default();
        let mut times = vec![Time::None; words.len()];
        for (at, time) in times[first..].iter_mut().enumerate() {
            *time = self.time_of(&words[first..], at);
        }
        if !self.still.is_empty() {
            self.let_the_last_decide(words, &mut times);
        }
        times
    }

    fn time_of(&self, words: &[Word], at: usize) -> Time {
        const NOT: &str = "not ever never even";
        let word = &words[at];
        let next = words.get(at + 1);
        // "Self-hosted" says how something is. In French "a-t-on" is a verb.
        let is_name = word.is_name || word.is_part && !self.now.is_empty();
        if is_name || next.is_some_and(|next| next.is_in(self.describes)) || self.is_noun(words, at)
        {
            return Time::None;
        }
        let is_known = word.is_listed(self.past);
        let is_other = word.is_in(self.not_past);
        if is_known || !is_other && (word.is_in(self.past) || (self.form)(&word.plain)) {
            return Time::Past;
        }
        if !is_other && word.is_in(self.either) {
            return Time::Either;
        }
        // "Where did you save it" has the verb after who did it, in its basic form.
        // Between them there can be a "not" or "actually".
        let is_between = |word: &Word| word.is_in(NOT) || word.is_in(ADVERBS);
        let mut before = words[..at].iter().rev().skip_while(|word| is_between(word));
        let is_told =
            !is_between(word) && before.next().is_some_and(|last| last.is_in(self.subjects));
        let helps = before.find(|word| !word.is("t"));
        if is_told && helps.is_some_and(|helps| helps.is_in(self.inverts)) {
            return Time::Past;
        }
        let is_other = is_other && !word.is_listed(self.participles);
        if self.is_participle_in(words, at) && !is_other {
            return Time::Past;
        }
        Time::None
    }

    /// Whether what looks like a verb is a noun, as in "el siguiente paso", or says
    /// how a thing is, as in "which scheduled jobs".
    fn is_noun(&self, words: &[Word], at: usize) -> bool {
        let word = &words[at];
        let is_article = |before: usize| {
            let article = at.checked_sub(before).map(|article| &words[article]);
            article.is_some_and(|word| word.is_in(self.articles))
        };
        // "Was ist der aktuelle Stand" has another verb. "Wo der Fehler lag" has none.
        let is_verb = |word: &Word| word.is_in(self.be) || word.is_in(self.have);
        let has_verb = words[..at].iter().any(is_verb);
        let is_noun = word.is_in(self.nouns) && (is_article(1) || is_article(2) && has_verb);
        let last = at.checked_sub(1).map(|last| &words[last]);
        let is_determined = last.is_some_and(|last| last.is_in(self.determiners));
        let lists = [
            self.articles,
            self.fillers,
            self.subjects,
            self.whether,
            ADVERBS,
        ];
        let is_thing = |next: &Word| !lists.iter().any(|list| next.is_in(list));
        is_noun
            || is_determined
                && word.is_in(self.adjectives)
                && words.get(at + 1).is_some_and(is_thing)
    }

    /// Whether a word is a form that makes a past together with another verb.
    fn is_participle_in(&self, words: &[Word], at: usize) -> bool {
        let word = &words[at];
        let has = |words: &[Word], list: &str| words.iter().any(|word| word.is_in(list));
        let last = at.checked_sub(1).map(|last| &words[last]);
        let is_article =
            |word: &Word| word.is_in(self.articles) || word.plain.chars().all(char::is_numeric);
        // "Wer hat das entfernt" and "auf 30 gesetzt" have them before a verb as well.
        let is_of_many = at + 1 == words.len()
            && last.is_some_and(|last| last.plain.chars().all(char::is_numeric));
        if !self.ends_with_verb && last.is_some_and(is_article) && !is_of_many {
            return false;
        }
        let is_participle = word.is_in(self.participles) || (self.participle)(&word.plain);
        let near = at.saturating_sub(self.reach)..at;
        if !self.now.is_empty() {
            // "Who set it up" is the past as well. In the present that is "who sets".
            let is_told = last.is_some_and(|last| last.is_in(self.subjects) || last.is("who"))
                && !has(&words[..at], self.wishes);
            let is_now = || {
                has(&words[..at], self.now)
                    || has(&words[..at], self.now_before)
                    || has(&words[at + 1..], self.now)
            };
            return (is_participle || word.is_in(self.same)) && is_told
                || is_participle && !is_now()
                || word.is_in(self.gone) && has(&words[near], self.be);
        }
        // "On a deux tables séparées" has a thing between them, and says how it is. So
        // has "il y a une clé cachée".
        let is_apart = |from: usize| {
            let between = &words[from + 1..at];
            let is_other = |word: &Word| !self.between.is_empty() && !word.is_in(self.between);
            !self.ends_with_verb
                && between
                    .iter()
                    .any(|word| is_article(word) || is_other(word))
        };
        let is_there = |from: usize| {
            from > 0 && words[from - 1].is("y") && words[from].is("a") && !word.is("eu")
        };
        // "Warum wir das entfernt haben" has the other verb after it.
        let next = words.get(at + 1).filter(|_| self.ends_with_verb);
        let is_with = |list: &str| {
            let is_one =
                |from: usize| words[from].is_in(list) && !is_apart(from) && !is_there(from);
            near.clone().any(is_one) || next.is_some_and(|next| next.is_in(list))
        };
        let is_reflexive =
            |be: usize| words[be].is_in(self.be) && be > 0 && words[be - 1].is_in(self.reflexive);
        is_participle && (is_with(self.have) || near.clone().any(is_reflexive))
            || word.is_in(self.gone) && is_with(self.be)
    }

    /// Takes what looks like a verb for a noun where a later one tells the time, in
    /// a language where the verb comes last: "redirecti kaldirdik".
    fn let_the_last_decide(&self, words: &[Word], times: &mut [Time]) {
        let is_verb = |at: &usize| times[*at] == Time::Past || words[*at].is_in(self.still);
        let last = (0..words.len()).rfind(is_verb);
        let is_over = last.is_some_and(|last| times[last] == Time::Past);
        for (at, time) in times.iter_mut().enumerate() {
            let is_asked = words
                .get(at + 1)
                .is_some_and(|next| next.is_in(self.whether));
            let is_sure = is_over && (Some(at) == last || words[at].is_in(self.surely));
            if !is_sure && !is_asked {
                *time = Time::None;
            }
        }
    }
}

/// "É" and "è" are verbs.
const AND: &str = "and und et y =e ed ve";

/// Whether a list has a word of a clause, together with the next one where the
/// list has two with a plus sign between them.
fn is_there(words: &[Word], at: usize, list: &str) -> bool {
    let is = |at: usize, entry: &str| words.get(at).is_some_and(|word| word.is(entry));
    let mut entries = list.split_ascii_whitespace();
    entries.any(|entry| match entry.split_once('+') {
        Some((word, next)) => is(at, word) && is(at + 1, next),
        None => is(at, entry),
    })
}

/// "As I said" is no question in any language.
const SAID: &str = "dije dijo dijiste dijimos dicho comente comentaste comentamos mencione mencionaste \
    acordamos quedamos hablamos sugeriste propusiste pediste disse disseste dissemos dito falei falou \
    falamos falaste comentei comentou mencionei combinamos combinado sugeriu pediu propos detto dicevo \
    dicevi disse accennato menzionato concordato suggerito proposto chiesto \
    gesagt vorgeschlagen besprochen erwahnt beschrieben vereinbart geschrieben gewunscht empfohlen";
/// Who found something out does not ask for it: "ya encontré por qué fallaba".
const FOUND_OUT: &str = "encontre encontramos entendi entiendo descubri descubrimos vi vimos sé averigue \
    descobri descobrimos achei sei trouvé trouve compris vu sais trovato capito scoperto visto so";
/// With one of these a question can name what it is about before it asks.
const BEFORE_A_TOPIC: &str = "en em in nel nella nello sul sulla dans sur pour per para pra por con \
    com avec del de do da dal no na al ao au du sobre";
/// Words that can stand before any verb and say nothing about who or what.
const ADVERBS: &str = "first last also then now still already just really actually finally probably maybe only \
    again even once later d ailleurs tra l altro ya ja gia deja";

/// These want something shown, not told: "montre moi quels tests ont échoué".
const COMMANDS: &str = "montre montrez montrer affiche afficher liste lister trouve trouver \
    explique expliquer verifie verifier regarde regarder muestrame muestra mostrar lista listar \
    busca buscar explicame explicar revisa revisar mira mirar comprueba averigua ensename mostra \
    mostre explica verifica verificar ver vedere voir olha veja fammi elenca trova spiegami controlla cerca guarda \
    vedi";
/// In Turkish they come last.
const COMMANDS_AT_THE_END: &str = "goster gosterir listele bul bak yaz duzelt anlat acikla incele \
    anlamadim anlayamadim";

pub(crate) static ENGLISH: Tense = Tense {
    asks_in_front: "what whats which who whos whom whose why how",
    asks_seldom: "when where",
    asks_how: "how",
    fillers: "so and ok okay hey hi well btw also then wait sorry now or for in on at to from by \
        with about of under over after before since until tell me remind us say again quick \
        question please pls just could can would you know do+you do+u i+wanted wanted+to i+was \
        was+wondering wondering the+end end i+need need+to",
    forgets: "forgot forget idea remember recall unsure",
    rules_out: "mean",
    inverts: "did didnt didn",
    usual: "say go do get take make come run work happen end look need want give find tell ask \
        try keep leave put set show start stop break fail change cause cost return choose decide \
        pick drop add remove fix move build ship deploy merge push use turn lose become write \
        read send pay mean land finish crash hang pass skip miss catch solve handle think call \
        name replace switch land grow last",
    present: "do does dont doesnt don doesn can cant cannot could should shall will wont would \
        may might must happens",
    begins: "did didnt didn was wasnt wasn were werent weren had hadnt hadn",
    past: "did didnt didn was wasnt wasn were werent weren had hadnt hadn couldnt couldn went \
        came gave took chose broke wrote ran saw began became fell threw knew grew forgot drove \
        drew spoke stole swore tore wore woke rose shrank sank hid",
    not_past: "need speed feed seed embed indeed exceed proceed succeed hundred red bed shed \
        weed breed",
    adjectives: "*ed built broken hidden written",
    determiners: "which why how where",
    participles: "*ed got made said told found kept lost built brought bought thought meant sent \
        spent won paid held led caught taught sold felt dealt hung stuck struck",
    gone: "done gone taken given written broken chosen shown seen begun become come drawn driven \
        fallen forgotten frozen grown hidden run stolen thrown torn",
    be: "has have had been ive weve youve",
    same: "set put cut hit cost let split read reset left quit shut",
    subjects: "i we you they he she it",
    but: "but because",
    until: "if unless although though while whereas",
    joins: "which",
    phrases: &[
        "what if",
        "what about",
        "how about",
        "was *ing",
        "were *ing",
        "was about",
        "was able",
        "was just",
        "had to",
        "was a",
        "was an",
        "was only",
        "was my",
        "had a",
        "had an",
        "had some",
        "did some",
        "*from what",
    ],
    now_before: "be being if to",
    wishes: "do does dont doesnt don doesn can cant cannot could should shall will wont would may \
        might must to if happens gets when whenever",
    articles: "the a an this that these those my your our their its some any all no each every",
    now: "is are am isn isnt aren arent do does dont doesnt don doesn can cant cannot should \
        shall will wont would may might must gets get whats whos s re needs happens means makes",
    ..NOTHING
};

pub(crate) static TURKISH: Tense = Tense {
    asks_before: "ne neyi neye neyin neyle neyden nesi nesini neler neleri nelere nelerin \
        nelerden nelerdi nelermis neydi neymis neden nedendi niye niyeydi nicin nasil nasildi \
        nasilmis kac kaca kaci kacini kacinci kacinda kactan kacti kacmis kim kimi kime kimin \
        kimden kimle kimler* kimdi kimmis noldu nolmus* naptik naptin napmis* napiyordu* kacinci* \
        kacinda* kacta* kimde* kimin* nere nereye nereyi nerede neredeydi neredeymis nereden \
        neresi* nereler* nerde nerden nerdeydi nerdeymis nerdeler hangi hangisi* hangileri*",
    asks_how: "nasil",
    whether: "mi mu",
    tells: "olsa*",
    rules_out: "*digini *digimi *digimizi *diklerini *dugunu *dugumu *dugumuzu *duklarini *tigini \
        *tigimi *tigimizi *tiklerini *tugunu *tugumu *tugumuzu *tuklarini *acagini *acagimi \
        *acagimizi *ecegini *ecegimi *ecegimizi merak",
    forgets: "unuttum unuttuk hatirlayamadi*",
    describes: "olarak olan gibi bir",
    form: is_turkish_past,
    past: "neydi nelerdi noldu naptik naptin napiyordu*",
    not_past: "kaldi yapardin yapardiniz soracaktim soracaktik",
    adjectives: "*mis *mus",
    determiners: "hangi kac bir bu su o her",
    but: "ama fakat lakin cunku diye",
    phrases: &[
        "ne yazik",
        "ne olur",
        "ne olursa",
        "ne de",
        "ne varsa",
        "*na neden ol*",
        "*ne neden ol*",
        "*ya neden ol*",
        "*ye neden ol*",
        "*den kacti",
        "*dan kacti",
        "*ten kacti",
        "*tan kacti",
        "*ra neden ol*",
        "*re neden ol*",
        "ne guzel",
        "ne iyi",
        "ne olmaz",
        "ne *diys*",
        "ne *duys*",
        "ne *tiys*",
        "ne *tuys*",
        "ne * ne",
        "*ne * ne",
        "*her ne",
        "*bir kac",
        "*=a neden ol*",
        "*=e neden ol*",
    ],
    still: "*yor *yoruz *yorum *yorsun *yorsunuz *yorlar *acak *ecek *acagiz *ecegiz *acagim \
        *ecegim *acaklar *ecekler *alim *elim *ayim *eyim *mali *meli *maliyiz *meliyiz *maliyim \
        *meliyim *abilir* *ebilir* *iriz *eriz *ariz *uruz *irim *erim *arim *urum *maz *mez *sin \
        *sun var yok lazim gerek",
    surely: "*yordu* *yodu* *misti* *mustu* *dik *duk *tik *tuk *diniz *dunuz *tiniz *tunuz \
        *acakti* *ecekti* neydi nelerdi noldu naptik naptin",
    ..NOTHING
};

pub(crate) static GERMAN: Tense = Tense {
    asks_in_front: "was wer wen wem wessen wie wieviel* warum wieso weshalb weswegen wann wo \
        woran worauf wodurch wofur womit woruber wozu wovon woher wohin welche*",
    asks_how: "wie",
    like: "wie",
    fillers: "und also ok okay hey hi na sag mal sagmal mir bitte auf in an bei mit fur von zu \
        aus uber um unter seit bis ab wegen nach gegen durch eigentlich nochmal kannst du sagen \
        weißt noch ich+wollte wollte+wissen wollte+fragen wollte+nur wollte+mal nur wissen fragen \
        am+ende ende",
    forgets: "vergessen ahnung erinner* entfallen weiß+nicht weiss+nicht fällt+mir fällt+nicht \
        fällt+gerade",
    begins: "hat hast haben habt war waren warst ist sind bist =hatte =hatten =hattest =wurde \
        =wurden habe+ich hab+ich bin+ich gab gabs",
    past: "war waren warst wart wars gab gabs ging gingen kam kamen lag lagen lags stand standen \
        blieb blieben hieß hiess hießen lief liefen fand fanden nahm nahmen schlug schlugen brach \
        fiel fielen wollte wollten wolltest machte machten sagte sagten sagtest kostete dauerte \
        nutzte klappte scheiterte passierte fehlte fehlten entschied schrieb sah ließ liess hielt \
        rief verlor trat stieg sank ergab bekam bekamen benutzte benutzten verwendete lautete \
        stammte stellte setzte legte baute wählte löste meldete meinte startete stoppte landete \
        verursachte verhinderte empfahl begann erschien gelang half trug warf zog bestand \
        entstand verschwand vergaß =hatte =hatten =hattest =wurde =wurden =wurdest =konnte \
        =konnten =konntest =musste =mussten =durfte =dachte =dachten =brachte =brachten =brauchte \
        =brauchten",
    nouns: "stand bestand lag",
    participle: is_german_participle,
    have: "habe hab haben hat hast habt",
    gone: "*gesunken *gestiegen *gegangen *gekommen *geblieben *geworden *gewesen *gelaufen \
        *gefallen *gewachsen passiert worden abgesturzt verschwunden entstanden aufgetreten \
        gescheitert *gezogen *gelandet *gewechselt *geschlagen *gebrochen *gesprungen *gestorben",
    be: "ist sind bin bist",
    reach: 40,
    subjects: "ich du wir ihr er sie es man",
    but: "but aber weil",
    until: "wenn falls obwohl ob dass sobald solange bevor nachdem",
    ends_with_verb: true,
    phrases: &[
        "haben den",
        "haben dem",
        "haben das",
        "haben einen",
        "haben es",
        "wie gesagt",
        "wie besprochen",
        "wie vereinbart",
        "wie beschrieben",
        "wie erwahnt",
        "wie immer",
        "war nur",
        "war ein",
        "war eine",
        "hatte ein",
        "hatte eine",
        "hatte einen",
        "hatte nur",
    ],
    articles: "der die das den dem des ein eine einen einem einer eines kein keine keinen mein \
        meine dein deine sein seine unser unsere diese dieser dieses diesen im am zum zur vom \
        beim ins zwei drei viele mehr viel jeder jeden",
    ..NOTHING
};

pub(crate) static FRENCH: Tense = Tense {
    phrases: &[
        "*depuis que",
        "*depuis qu",
        "*alors que",
        "*alors qu",
        "*pour que",
        "*pour qu",
        "*des que",
        "*des qu",
        "*sans que",
        "*apres que",
        "*avant que",
        "*parce que",
        "*parce qu",
        "*est pourquoi",
        "*sais que",
        "*sais qu",
    ],
    asks: "quoi combien quel quelle quels quelles lequel laquelle lesquels lesquelles où",
    asks_in_front: "que qu qui comment ou pourquoi pk pkoi pq",
    asks_seldom: "quand",
    asks_how: "comment",
    fillers: "et alors du coup dis donc au fait euh bon ok hey salut en de d a pour par sur dans \
        avec depuis jusqu c est moi tu peux me dire sais pouvez vous je+voulais voulais savoir te \
        demander juste bout final finalement pourrais pourriez voudrais ai+besoin besoin \
        je+voudrais j+aimerais",
    forgets: "rappelle souviens sais+plus sais+pas =oublié ai+oublie rappelles",
    or: "=ou",
    tells: "j+ai",
    past: "etait etaient etais etions avait avaient avais avions aviez faisais utilisais voulais \
        pouvais savais disais *ait *aient entrait montrait ouvrait tirait durait gerait generait \
        demarrait livrait comparait courait integrait enregistrait preparait separait",
    not_past: "fait sait trait lait parfait portrait retrait extrait souhait attrait plait parait \
        connait disparait apparait nait satisfait refait abstrait distrait *rait *raient forfait \
        bienfait paient essaient",
    participles: "*é *ée *és *ées choisi* fini finis finie reussi suivi servi etabli rempli \
        defini garanti pris prise* appris compris repris mis mise* remis permis promis dit dite* \
        ecrit* inscrit decrit fait faite* refait conduit produit traduit construit detruit reduit \
        introduit vu revu prevu* eu lu lue* pu su voulu fallu tenu obtenu retenu maintenu perdu* \
        rendu* vendu repondu attendu entendu defendu etendu recu* apercu concu resolu* connu \
        reconnu disparu apparu battu interrompu convaincu conclu exclu ouvert* offert couvert \
        decouvert* ete sorties change casse decide teste utilise ajoute supprime garde retire \
        installe configure laisse donne cree regle bloque lance demande propose essaye essaie \
        remplace active desactive deploye marche echoue corrige trouve note parle prefere modifie \
        passe vues",
    have: "ai as =a ont avons avez",
    gone: "venu* devenu* descendu* revenu* apparu* mort* passé* parti partis tombé* arrivé* allé* \
        resté* sorti sortis entré entrés monté* né née nés nées",
    be: "est sont es suis",
    reflexive: "s m t nous vous",
    but: "mais",
    until: "si",
    joins: "que qu qui",
    subjects: "j je tu il on nous vous ils elle elles",
    articles: "le la les l un une des du de d mon ton son ma ta sa mes tes ses nos vos leur leurs \
        ce cet cette ces deux trois aucun aucune quel quelle quels quelles plusieurs quelques",
    begins: "as+tu avez+vous avons+nous a+t ont+ils",
    ..NOTHING
};

pub(crate) static SPANISH: Tense = Tense {
    phrases: &[
        "que bueno",
        "que bien",
        "que raro",
        "que pena",
        "*desde =que",
        "*hasta =que",
        "*para =que",
        "como no",
        "como siempre",
        "*la cual",
        "*el cual",
        "*lo cual",
        "*las cuales",
        "*los cuales",
        "porque el",
        "porque la",
        "porque los",
        "porque las",
        "porque un",
        "porque una",
    ],
    asks: "qué cuál cuáles cómo quién quiénes cuándo dónde adónde cuánto cuánta cuántos cuántas",
    asks_in_front: "que cual cuales como quien quienes donde cuanto cuanta cuantos cuantas porque \
        pq xq",
    asks_seldom: "cuando",
    fillers: "y entonces oye ok vale bueno en de del a al para por con sobre desde hasta segun \
        dime me puedes decir decirme sabes partir queria saber preguntar* final necesito+saber \
        podria podrias gustaria",
    forgets: "recuerdo acuerdo olvidé olvidó olvide olvido olvidado olvidamos",
    or: "o",
    tells: "he yo hice puse *é *í descubrimos encontramos vimos",
    past: "*ó *aste *iste *aron *ieron *eron *aba *abas *abamos *aban fue fueron fui fuiste hizo \
        hice hicieron dijo dije dijeron puso puse pusieron tuvo tuve tuvieron estuvo estuve pudo \
        pude quiso quise supo vino trajo hubo dio vio era eran eras eramos habia habian habias \
        habiamos tenia tenian teniamos decia podia queria querian hacía salia debia servia ponia \
        iba iban usé dejé pasé puesto* rompio decidio eligio resolvio quedo paso fallo arreglo \
        funciono costo tardo hacian perdia* salian recibia devolvia aparecia* existia ocurria \
        leia* *é *í *dujo *puso *tuvo *hizo *dijo *ía *ías *ían *íamos sugeria preferia requeria \
        referia resolvimos movimos pusimos hicimos tuvimos dijimos vimos perdimos metimos \
        rompimos corrimos fuimos vendimos estuvimos quería querías querían corría corrían ocurría \
        abría abrían cubría sugería prefería requería requerían refería di escribio subio salio \
        pidio perdio abrio movio cayo",
    nouns: "paso fallo arreglo costo",
    not_past: "existe insiste consiste resiste persiste asiste triste chiste contraste desgaste \
        graba acaba vamos estamos damos hagamos necesitamos ultimos proximos minimos maximos \
        optimos anonimos decimos ramos tramos qué sé té café bebé porqué esté dé comité así aquí \
        allí ahí sí mí ti casi día días mediodía vía vías guía guías *goría *orías *logía *logías \
        *grafía *nomía *quía *antía *antías *ñía *ñías todavía vacía fría envía confía varía \
        amplía aré *aré *eré *iré *dré tía rubí *ría *rías *ríamos *rían caché josé envían \
        reenvía reenvían confían traba traban graban acaban paste liste",
    participles: "*ado *ada *ados *adas *ido *ida *idos *idas hecho* dicho puesto* visto* \
        escrito* roto* vuelto abierto* resuelto* cubierto descubierto",
    // Nothing can be between "he" and "probado".
    reach: 1,
    have: "he has ha hemos habeis han",
    be: "es son está están",
    but: "pero",
    until: "si aunque mientras",
    joins: "=que",
    because: "porque pq xq",
    like: "=como",
    either: "*amos *imos",
    asks_how: "como donde adonde cómo dónde adónde",
    subjects: "yo tu te me nos se le les lo la los las",
    articles: "el la los las un una unos unas mi tu su este esta estos estas ese esa del al de \
        nuestro nuestra dos tres",
    begins: "has habeis",
    ..NOTHING
};

pub(crate) static PORTUGUESE: Tense = Tense {
    phrases: &[
        "que bom",
        "que pena",
        "*desde que",
        "*ate que",
        "como nao",
        "*=na qual",
        "*=no qual",
        "*=da qual",
        "*=do qual",
        "*=à qual",
        "*=ao qual",
        "*=a qual",
        "*=o qual",
        "*=nas quais",
        "*=nos quais",
        "*=das quais",
        "*=dos quais",
        "*=às quais",
        "*=aos quais",
        "*=as quais",
        "*=os quais",
        "porque o",
        "porque os",
        "porque as",
    ],
    asks: "quê qual quais quanto quanta quantos quantas",
    asks_in_front: "que como quem onde porque pq oq",
    asks_seldom: "quando",
    fillers: "e entao ok oi em de do da no na o a ao pra para por com sobre desde ate me diz pode \
        podes dizer voce sabe eu+queria queria saber perguntar gostaria fala conta final \
        preciso+saber poderia poderias",
    forgets: "esqueci lembro",
    or: "ou",
    tells: "eu fiz *ei descobri descobrimos entendi vi",
    past: "*ou *iu *ceu *veu *rreu *ndeu *rdeu *lheu leu deu *ei *aram *eram *iram *aste *iste \
        *ava *avam *avas *avamos foi foram fui fomos fez fiz fizemos fizeste disse dissemos \
        disseste teve tive tivemos pôs pus pusemos veio era eram eramos havia haviam tinha* \
        tínhamos podia podiam queria queriam fazia faziam dizia devia ia iam impedia* perdia* \
        acontecia* recebia* abria saia caia vinha* trouxe trouxeram quis quiseram soube souberam \
        pôde puderam *beu *teu pedia* dependia* continha* servia* existia* parecia* respondia* \
        permitia* exigia* seguia* *vi consegui decidi defini perdi corrigi abri pedi subi recebi",
    not_past: "ou sou vou estou dou you sei lei rei hei *arei *erei *irei existe insiste consiste \
        resiste persiste triste contraste java trava grava lava vamos estamos ultimos proximos \
        minimos maximos otimos anonimos teu temos podemos devemos queremos sabemos vemos fazemos \
        lemos seremos *aremos *eremos *iremos param disparam preparam separam comparam declaram \
        reparam geram operam consideram esperam superam liberam alteram recuperam tiram retiram \
        viram giram expiram inspiram desiste paste",
    but: "=mas",
    until: "se+o se+a se+os se+as se+um se+uma se+eu se+ele se+ela embora enquanto",
    joins: "que",
    because: "porque pq",
    like: "como",
    either: "*amos *imos *emos",
    asks_how: "como onde",
    be: "é são está estão",
    subjects: "eu tu voce voces ele ela eles elas nos se me te",
    articles: "o a os as um uma uns umas meu minha seu sua este esta esse essa do da dos das de no na \
        dois duas tres",
    ..NOTHING
};

pub(crate) static ITALIAN: Tense = Tense {
    phrases: &[
        "che bello",
        "che bene",
        "che strano",
        "*da quando",
        "come detto",
        "*la quale",
        "*l quale",
        "*le quali",
        "*ei quali",
        "*ui quali",
        "*ai quali",
    ],
    asks: "quale quali qual quanti quante",
    asks_in_front: "che cosa cos come com chi dove dov perche quanto quanta perke xke xche",
    asks_seldom: "quando",
    asks_how: "come dove",
    fillers: "e allora ok senti di da a in con su per tra fra dal nel sul dimmi mi dici puoi \
        dirmi sai volevo sapere chiedere chiederti alla fine dire sapresti devo+sapere vorrei \
        potresti ricordi",
    forgets: "dimenticato dimenticata ricordo",
    or: "o oppure",
    tells: "ho io avevo",
    past: "era erano ero eri eravamo *ava *avano *avamo *avo *avi *eva *evano *evamo *evo *evi \
        *iva *ivano *ivamo fu furono disse *ò *arono *irono sentiva consentiva partiva garantiva",
    not_past: "java lava brava bravo bravi chiavi grava cava scava leva rileva preleva solleva \
        eleva alleva brevi iva arriva attiva nativa relativa alternativa reattiva interattiva \
        priva scriva viva deriva definitiva iniziativa negativa positiva successiva esclusiva \
        effettiva devo devi ricevo ricevi bevo bevi levo levi cavo cavi navi lavo lavi scavo \
        gravi dati formati risultati route minuti update template sqlite però ciò può perciò \
        ricavo *ttiva *ativa *itiva *siva *arò *erò *irò *drò *vrò *rrò potrò preventiva *untiva",
    participles: "*ato *ata *ati *ate *ito *ita *iti *ite fatto* fatta fatti fatte detto* messo \
        messa messi scelto scelta scelti scritto scritta letto letta visto vista preso presa \
        presi deciso decisa rotto rotta aperto aperta chiuso chiusa risolto risolta corretto \
        corretta tolto tolta aggiunto aggiunta perso persa chiesto risposto successo speso mosso \
        ridotto prodotto tradotto introdotto spento acceso rimosso rimossa raccolto raggiunto \
        messe scelte scritte lette prese chiuse aperte risolte tolte perse rotte vinto spinto \
        dipinto offerto scoperto coperto nascosto sospeso concesso permesso ammesso trasmesso \
        promesso omesso esteso difeso diviso escluso incluso concluso proposto imposto esposto \
        composto disposto posto espresso compresso avuto avuta venduto* perduto* saputo potuto \
        voluto* dovuto creduto ricevuto* tenuto* ottenuto* mantenuto* cresciuto conosciuto \
        battuto bevuto valuto smesso",
    have: "ho hai ha abbiamo avete hanno",
    gone: "successo successa stato stata stati state andato andata andati venuto venuta venuti \
        diventato diventata arrivato arrivata uscito uscita usciti uscite caduto caduta rimasto \
        rimasta rimasti partito partita sceso scesa salito salita nato nata cambiato sparito \
        sparita costato durato finito finita passato passata passati arrivati fallito fallita \
        falliti crashato scaduto scaduta morto morta finiti finite andate venute arrivate partite \
        cadute rimaste salite salite scese saliti scesi nati nate diventati diventate spariti \
        sparite passate fallite scaduti scadute morti morte durata durati durate costata costati \
        costate",
    be: "è sono sei siamo",
    reflexive: "si mi ti ci vi",
    between: "gia mai poi anche appena sempre ancora solo proprio piu davvero subito quasi pure \
        finalmente *mente tu lui lei noi voi per caso di nuovo",
    but: "",
    until: "se+il se+lo se+la se+l se+i se+gli se+le se+un se+una mentre",
    joins: "che",
    because: "perche xke perke xche",
    like: "come",
    subjects: "io tu lui lei noi voi loro si mi ti ci vi lo la li le l",
    articles: "il lo la i gli le l un uno una del della dei delle dello degli al alla di mio tuo suo \
        questo questa quel quella due tre",
    begins: "hai avete hanno",
    ..NOTHING
};

/// Whether a Turkish word ends like a verb in the past: "vazgectik",
/// "bildiriyorduk", "neymis". The ending is "-ti" after some letters and "-di"
/// after others, which leaves out most nouns that end the same way.
fn is_turkish_past(word: &str) -> bool {
    // "Now", "self", "help", "seventy" and the like.
    const OTHER_WORDS: &str = "simdi kendi* hadi haydi yardim* adim* kadin efendi yedi birdi idi \
        istatistik lojistik plastik elastik optik taktik karakteristik statistik ustun gumus \
        altmis yetmis gecmis anladim anlamadim anlayamadim bilemedim";
    // With another ending these look like one: "testi", "kodu", "scripti".
    const NOUNS: &str = "test host post list request manifest digest rust cost *script prompt react \
        project object select backend frontend trend build field thread *board *word record card \
        guard standard cloud feed speed grid android id uuid ad soyad tad kayd ust dost kred uyd \
        ked gid hat hatt kad redirect *load *cast derd aded";
    let is_in = |word: &str, list: &str| {
        list.split_ascii_whitespace().any(|entry| {
            let ending = entry.strip_prefix('*').map(|end| word.ends_with(end));
            let beginning = entry.strip_suffix('*').map(|start| word.starts_with(start));
            ending.or(beginning).unwrap_or(word == entry)
        })
    };
    if is_in(word, OTHER_WORDS) {
        return false;
    }
    let without = |persons: &'static str| {
        let persons = persons.split_ascii_whitespace();
        persons
            .filter_map(|person| word.strip_suffix(person))
            .chain([word])
    };
    let is_heard = |form: &str| {
        let stem = form.strip_suffix("mis").or(form.strip_suffix("mus"));
        stem.is_some_and(|stem| !stem.is_empty())
    };
    let is_seen = |form: &str| {
        let mut letters = form.chars().rev();
        let is_closed = matches!(letters.next(), Some('i' | 'u'));
        let is_after = match letters.next() {
            Some('t') => matches!(letters.next(), Some('s' | 't' | 'k' | 'c' | 'p')),
            Some('d') => match letters.next() {
                Some('o') => letters.next() == Some('y'),
                before => before.is_some_and(|before| !"cdfhkpqstx".contains(before)),
            },
            _ => false,
        };
        is_closed && is_after && !is_in(&form[..form.len() - 1], NOUNS)
    };
    without("m n k niz nuz lar ler").any(is_seen)
        || without("im um sin sun iz uz siniz sunuz lar ler").any(is_heard)
}

/// Whether a German word is a participle: "geloscht", "angelegt", "entschieden".
fn is_german_participle(word: &str) -> bool {
    const APART: &str = "an ab auf aus ein um vor zu zuruck hoch runter raus rein fest weg hin her \
        nach los durch fertig frei zusammen weiter bei mit wieder wiederher herunter hinunter \
        hinzu heraus hinaus vorbei bereit kaputt sicher";
    const INSEPARABLE: [&str; 9] = [
        "be", "ver", "er", "ent", "zer", "miss", "uber", "unter", "um",
    ];
    // Those in "-en" that have no "ge" look like any other word.
    const IRREGULAR: &str = "besprochen entschieden beschlossen vergessen verloren verworfen \
        verschoben erhalten vergeben verglichen beschrieben unterschieden unterschrieben ubernommen \
        entnommen bekommen begonnen verstanden empfohlen versprochen verbunden betrieben vermieden \
        ubertragen uberschrieben verlassen erfunden verboten ergeben \
        erschienen erfahren hinterlassen uberschritten unterbrochen ubersehen ubergeben umgangen";
    const NOUNS: &str = "gerat geraten gebiet gewicht geschaft gesicht gericht gehalt gestalt gesamt \
        geeignet gegenden bericht bereit besteht enthalt erhalt versteht entsteht bekommt beginnt \
        betrifft bekannt beliebt verlust verbot zertifikat angebot unterricht ubersicht \
        uberschrift entgelt verdacht verzicht umwelt unterkunft gedicht gerucht";
    // "Geschwindigkeit" and "Entitat" are nouns as well.
    const NOUNS_BY_ENDING: [&str; 4] = ["keit", "heit", "schaft", "tat"];
    let is_in = |list: &str| list.split_ascii_whitespace().any(|entry| entry == word);
    let begins = |word: &str| word.starts_with("ge");
    let is_apart = |prefix: &str| word.strip_prefix(prefix).is_some_and(begins);
    let has_ge = begins(word) || APART.split_ascii_whitespace().any(is_apart);
    let is_long = word.len() > 5;
    let ends = has_ge && (word.ends_with('t') || word.ends_with("en"))
        || word.ends_with('t') && INSEPARABLE.iter().any(|prefix| word.starts_with(prefix));
    let is_noun = is_in(NOUNS) || NOUNS_BY_ENDING.iter().any(|end| word.ends_with(end));
    word.ends_with("iert") || is_in(IRREGULAR) || is_long && ends && !is_noun
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_sentences_that_only_look_like_it() {
        let messages = [
            "what limit should we set for uploads",
            "which port should i set for the redis container",
            "which folder do i put the hooks in",
            "what happens if i set it to 0",
            "why isn't this function exported",
            "why aren't my env vars loaded",
            "which unused imports can i remove",
            "which required fields are missing",
            "what about the shared folder",
            "what gets passed to the handler",
            "what if we moved this to the server",
            "how about we split this file",
            "i upgraded node, which broke the build",
            "was wondering if you could add a coupon field to the cart",
            "had to restart the server, please check the logs",
            "neredeyse bitirdim, şunu da ekle",
            "ne yazık ki düzelmedi, tekrar dene",
            "bu satır gözümden kaçtı",
            "son değişiklik build hatasına neden oldu, geri al",
            "neden silinmiş kayıtlar listede görünüyor",
            "neden seçilmiş eleman görünmüyor",
            "hangi dosyada redirecti yapıyoruz",
            "hangi commandı çalıştırayım",
            "neden linkedin linki çalışmıyor",
            "bu hata ne kadar ciddi",
            "wie könnte man das besser machen",
            "wie wäre es wenn wir redis verwenden würden",
            "welche laufzeit hat das zertifikat",
            "habe den importer umgebaut, schau bitte mal drüber",
            "qual è lo stato del deploy",
            "perché abbiamo due route uguali",
            "come devo configurare il server",
            "pourquoi il y a une clé dans le fichier",
            "qui a la priorité ici",
            "où est-ce qu'on mettrait ce bouton",
            "por dónde empezamos",
            "por qué querría alguien usar esto",
            "cómo debería llamarse el módulo",
            "perché non può partire",
            "cómo arreglamos esto",
            "por onde começamos",
        ];
        assert_eq!(others(&messages, None), [""; 0]);
    }

    #[test]
    fn the_verb_can_be_in_other_places() {
        let messages = [
            "weißt du noch, warum wir redis rausgeworfen haben",
            "kannst du mir sagen, welche version wir genommen haben",
            "qué contenía el archivo de configuración viejo",
            "de qué dependía el importador",
            "o que o cliente pedia na fatura",
            "qué consulta más tardaba",
            "quando abbiamo tolto mongodb",
            "quando tiramos o mongodb",
            "quand a-t-on supprimé mongodb",
            "wieso sind wir bei server side rendering gelandet",
            "qu'est-ce qui a fait doubler la facture",
            "como eu resolvi o problema do certificado",
            "perché il rollback non bastò",
            "quién sugería usar otra cola",
            // Nouns that look like verbs do not hide the real one.
            "hangi payloadı küçülttük",
            "neden redirecti kaldırdık",
            "por qué cambiamos el estado del pedido",
            "chi ha cambiato lo stato del deploy",
            "qui a changé la clé",
            "wer hat das zertifikat erneuert",
        ];
        assert_eq!(others(&messages, Some(Asks::What)), [""; 0]);
    }

    #[test]
    fn verbs_that_say_what_was_done_are_told_from_nouns() {
        for (line, expected) in [
            // After "did" the verb has its basic form.
            ("where did you save the video", &["did", "save"][..]),
            ("why did you not serialize it", &["did", "serialize"]),
            (
                "where did you put saved.json and updated_at",
                &["did", "put"],
            ),
            ("why did the last test fail", &["did", "fail"]),
            ("how did the migration go", &["did", "go"]),
            ("why did the build fail on push", &["did", "fail", "push"]),
            ("why did the linter complain", &["did"]),
            ("why didn't it finish", &["didn", "finish"]),
            ("the saved video is gone", &[]),
            ("redirecti kaldırdık", &["kaldirdik"]),
            ("hai cambiato lo stato del deploy", &["cambiato"]),
            ("el estado del pedido no cambia", &[]),
            ("wir haben das zertifikat erneuert", &["erneuert"]),
            ("on a changé la clé", &["change"]),
        ] {
            let [language, ..] = Language::likely(line)[..] else {
                panic!("{line}");
            };
            assert_eq!(language.tense.deeds(line).verbs, expected, "{line}");
        }
    }

    #[test]
    fn one_word_after_did_is_a_verb_as_well() {
        let one_of = |line: &str| Language::english().tense.deeds(line).one_of;
        // "Complain" is none of the usual verbs.
        let expected = ["the", "linter", "complain"];
        assert_eq!(one_of("why did the linter complain"), expected);
        assert_eq!(one_of("why did the last test fail"), [""; 0]);
        assert_eq!(one_of("why did you skip the last test"), [""; 0]);
        assert_eq!(one_of("why the last test failed"), [""; 0]);
    }

    /// Those of the messages that ask something else than they should.
    fn others<'a>(messages: &[&'a str], expected: Option<Asks>) -> Vec<&'a str> {
        let messages = messages.iter().copied();
        messages
            .filter(|message| asks_about_the_past(message) != expected)
            .collect()
    }

    #[test]
    fn a_question_word_and_a_past_tense_ask_about_the_past() {
        let messages = [
            "which pull request did that break",
            "what limit was it for uploads",
            "why did you pick sqlite over postgres for the offline cache",
            "so what came out of the load test",
            "they rejected the build, what was the reason they gave",
            "whats the cron expression you wrote for the nightly export",
            "for the export job what limit did we set",
            "who broke the login page",
            "how many rows were skipped by the importer",
            "hangi pr çakışmaya düştü",
            "kaç gün önceden bildiriyorduk",
            "neden vazgeçtik",
            "sepet servisinde yanıt süresi kaça düşmüştü",
            "ödeme ekranındaki çökmenin sebebi neymiş",
            "openrouter için ne yapmamız gerekiyodu",
            "disk listede çıkmıyordu, sorun neymiş",
            "borçları da katınca neyi ekleyemedik",
            "siteye 1.0 yerine ne yazacaktık",
            "kim kapatmış bu özelliği",
            "auf wie viel ist die ladezeit gesunken",
            "warum hast du dich gegen graphql entschieden",
            "wo lag eigentlich der fehler im kalender",
            "wie viele worker haben wir dem dienst gegeben",
            "ich hatte dir eine obergrenze genannt, wie hoch war die",
            "on était descendu à combien sur le temps de build",
            "comment t'as réglé le souci de fuseau horaire",
            "quelle lib on a prise pour les graphiques",
            "où est passé le script d'export",
            "tu m'avais proposé un nom pour le service, lequel",
            "ils ont répondu quoi pour le quota",
            "cuánto bajó el consumo de memoria",
            "pidieron cambiar algo en la documentación, qué era",
            "qué puerto le puse al servicio",
            "te pasé un límite por minuto, cuál era",
            "qué hemos cambiado en el carrito",
            "pra quanto caiu o tempo de resposta",
            "por que o container reiniciava sozinho",
            "que biblioteca eu acabei usando",
            "quantos testes quebraram com o django novo",
            "perché avevi scartato kafka per gli ordini",
            "che nome ho dato alla variabile",
            "cosa è venuto fuori dall'analisi",
            "la query era lenta per quale motivo",
            "cosa rallentiva la pagina, cosa appesantiva il sito",
            // Looks like Spanish as much as like Portuguese.
            "que biblioteca de imagem eu acabei usando",
            "a partir de cuántas líneas se perdía contenido",
            "o que impedia o app de voltar",
        ];
        assert_eq!(others(&messages, Some(Asks::What)), [""; 0]);
    }

    #[test]
    fn a_pasted_log_is_taken_apart_even_without_a_sign() {
        let log = "the file changed ".repeat(1000);
        let clauses = clauses(&log, "");
        assert!(
            clauses
                .iter()
                .all(|clause| clause.words.len() <= MOST_WORDS)
        );
        let words: usize = clauses.iter().map(|clause| clause.words.len()).sum();
        assert_eq!(words, 3000);
    }

    #[test]
    fn irregular_verbs_are_known() {
        let messages = [
            "whats the limit we set for uploads",
            "who set up the first queue",
            "which key did it use and who sold it",
            "what drove the costs up",
            "how much it cost we knew, but what caught the bug",
            "was ergab der lasttest",
            "welchen port bekam der dienst",
            "wie lautete der befehl",
            "wer empfahl die bibliothek",
            "dónde guardé la copia",
            "qué escribí en el contrato",
            "qué redujo el tiempo de carga",
            "quién propuso el nombre",
            "quem trouxe esse erro",
            "por que ele recebeu dois emails",
            "o que a gente quis dizer com isso",
            "quali prove abbiamo escluso",
            "che cosa ha proposto il cliente",
            "kaçıncı sıradaydı bu ürün",
            "bu iş kimdeydi",
            "qu'est-ce qui rendait la page si lente",
        ];
        assert_eq!(others(&messages, Some(Asks::What)), [""; 0]);
    }

    #[test]
    fn a_question_can_be_built_in_other_ways() {
        let messages = [
            // The word that asks comes last.
            "on a supprimé la table quand",
            "ça a planté pourquoi",
            // Something else comes first.
            "en staging qué versión pusimos",
            "la rama del rediseño cómo se llamaba",
            "beim checkout welchen anbieter haben wir genommen",
            "in the old project how was the login done",
            "j'ai mis quel port pour l'api",
            "je voudrais savoir quelle version on a prise",
            "how many of the 40 failed",
            "weißt du noch wie wir das login gelöst haben",
            "i forgot which port we picked",
            "when and why did we drop redis",
            "porque é que o deploy falhou",
            "rapor sayfası boş geliyodu neden",
            "dosyayı sildik niye",
            "what have you done with the old exporter",
            "which files has it written so far",
            "why have the snapshots broken",
            // Someone is asked to tell.
            "could you tell me how many strings were left",
            "can you tell me which one it was",
            "kannst du mir sagen woran es lag",
            "tu peux me dire pourquoi ça plantait",
            "me puedes decir por qué fallaba",
            "pode me dizer onde ficou o arquivo",
            "mi dici perché il plugin gracchiava",
            // Participles without the usual beginning.
            "was haben die lasttests ergeben",
            "womit habe ich die sicherung wiederhergestellt",
            "was habt ihr noch hinzugefügt",
            // As people write in a hurry.
            "pq a página reprovou na auditoria",
            "pk ça a planté",
            "deu quanto o teste de carga",
        ];
        assert_eq!(others(&messages, Some(Asks::What)), [""; 0]);
    }

    #[test]
    fn some_only_ask_whether_something_was() {
        let messages = [
            "did the migration on the invoices table ever finish",
            "i tried a longer timeout, did that do anything",
            "was it the cdn or the service worker",
            "was a backup taken before the migration?",
            "push bildirimleri ios tarafında çalıştı mı",
            "jwt mi session mı seçtik",
            "hat das zertifikat am ende funktioniert",
            "haben wir den alten cronjob gelöscht oder nur deaktiviert",
            "ist aus dem test was geworden",
            "gab es einen grund für die datenbank",
            "avete poi spostato le immagini sulla cdn",
            "has probado con más réplicas",
            "as-tu testé le nouveau cache",
            "est-ce que le correctif a marché",
            "probamos a subir el pool, sirvió de algo?",
            "o cliente aprovou o layout novo?",
            "il problema delle email si è risolto?",
            "o erro no checkout era do front ou da api",
            "on a gardé ou supprimé l'ancienne page",
            "quedó activado o no el renderizado",
            "la pipeline girava su runner nostri o esterni",
        ];
        assert_eq!(others(&messages, Some(Asks::Whether)), [""; 0]);
    }

    #[test]
    fn a_question_about_now_or_a_statement_asks_nothing_about_the_past() {
        let messages = [
            "",
            "why is this endpoint deprecated",
            "how are the values stored",
            "which env vars are required",
            "show me which tests failed in the log",
            "i restarted the server and now it works, can you add a healthcheck",
            "the file which was changed is too long",
            "undo what you did",
            "what if the user closed the tab",
            "what do we need for speed",
            "when i clicked it crashed",
            "yaptım ama neden çalışmıyor",
            "sunucuyu yeniden başlattım şimdi ne yapalım",
            "bu kodu nasıl düzeltirim",
            "şimdi hangi testi çalıştıralım",
            "hangi testler patladı göster",
            "kendi modunu nasıl seçer",
            "warum ist diese methode als veraltet markiert",
            "was passiert wenn die api 429 zurückgibt",
            "ich hab den server neu gestartet, jetzt geht es",
            "welche versionen haben wir",
            "pourquoi cette fonction est dépréciée",
            "montre moi quels tests ont échoué",
            "liste les endpoints qui ont renvoyé une 500",
            "j'ai relancé le conteneur et ça marche",
            "por qué está obsoleto este método",
            "reinicié el servidor y ya funciona",
            "cuáles son los últimos cambios",
            "por que essa função está depreciada",
            "lista os arquivos que foram alterados",
            "perché questo metodo è deprecato",
            "come funziona java qui",
            "which set of icons is better",
            "what should we put there",
            "qué café hay aquí",
            "bu fonksiyon neden kaldırılmış olarak işaretli",
            "kapanmış gibi görünen sekme hangisi",
            "quelle est la différence entre un thread et une coroutine",
            "qu'est-ce qui reste à faire",
            "mira qué se rompió y arréglalo",
            "kannst du mir sagen welche tests fehlschlagen",
            "can you fix what broke",
            "du hast den server neu gestartet",
            "you did run the formatter",
            // What is asked ends before a condition, and before another question.
            "how do i check if a file was changed",
            "qué mostramos si falla el pago",
            "cómo veo quién cambió esta línea",
            // It only says that somebody knows something.
            "n'oublie pas que j'ai changé le port",
            // "As" and "because".
            "como te dije, no lo toques",
            "usa pnpm, come ti ho detto",
            "lascia stare, perché l'ho già fatto",
            // The word that asks is inside of something else.
            "ya encontré por qué fallaba",
            "la page où on a ajouté le bouton est trop large",
            "la branche sur laquelle j'ai travaillé est prête",
            "o usuário precisa voltar pra página de onde veio",
            "neden çalışmadığını buldum",
            "what you wrote is wrong",
            "was du geschrieben hast stimmt nicht",
            // The noun is not a verb, and what describes one is none either.
            "cuál es el siguiente paso",
            "was ist der aktuelle stand",
            "which scheduled jobs run at night",
            "pourquoi il y a un fichier généré ici",
            // These are headings.
            "what i tried: a restart and a new token",
            "was ich gemacht habe: neustart",
            "ne yaptık: sunucuyu yeniden başlattık",
            "how is it done in the other module",
            "quale iva si attiva qui",
            "o cliente quer o layout novo ou o antigo",
        ];
        assert_eq!(others(&messages, None), [""; 0]);
    }
}
