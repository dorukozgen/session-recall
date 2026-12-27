//! Whether a message asks about something that has happened.
//!
//! "Which limit did we pick" has no word that points to earlier work. All that
//! tells is a question together with a verb in the past tense.
//!
//! This is not a grammar. It knows the words that ask, the most usual verbs and
//! the endings that hardly any other word has. What it takes for a question by
//! mistake is only looked up, and nothing is said unless something fits.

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
    /// Whether it is followed by a colon, as in "What I tried: a restart".
    is_heading: bool,
    /// Whether it comes after a comma.
    goes_on: bool,
}

/// A word in small letters, as it is written and without accents.
struct Word {
    written: String,
    plain: String,
}

/// Takes a line apart where one statement or question ends and another begins,
/// which is also before a word like "but".
fn clauses(line: &str, but: &str) -> Vec<Clause> {
    let mut clauses = Vec::new();
    let mut words: Vec<Word> = Vec::new();
    let mut last_sign = None;
    let mut end = |words: &mut Vec<Word>, sign: Option<char>| {
        if !words.is_empty() {
            let is_in_french = |words: &[Word]| {
                words[0].plain == "est" && words[1].plain == "ce" && words[2].is_in("que qu")
            };
            clauses.push(Clause {
                is_question: sign == Some('?') || words.windows(3).any(is_in_french),
                is_heading: sign == Some(':'),
                goes_on: last_sign == Some(','),
                words: std::mem::take(words),
            });
        }
        last_sign = sign;
    };
    for piece in line.split_whitespace() {
        let piece: String = piece.nfc().collect::<String>().to_lowercase();
        let is_between = |c: char| !c.is_alphanumeric() && !is_combining_mark(c);
        for written in piece.split(is_between).filter(|word| !word.is_empty()) {
            let word = Word::new(written);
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

impl Word {
    fn new(written: &str) -> Self {
        Self {
            written: written.to_owned(),
            plain: fold(written),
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
        if let Some(exact) = entry.strip_prefix('=') {
            return self.written == exact;
        }
        let is = |word: &str| {
            if let Some(end) = entry.strip_prefix('*') {
                word.ends_with(end)
            } else if let Some(beginning) = entry.strip_suffix('*') {
                word.starts_with(beginning)
            } else {
                word == entry
            }
        };
        is(&self.written) || is(&self.plain)
    }
}

/// How questions and the past tense look in a language.
pub(crate) struct Tense {
    /// Words with which another statement or question begins.
    but: &'static str,

    /// Words that ask, wherever they are.
    asks: &'static str,
    /// Words that ask what the verb after them says.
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
    /// What looks like a question and is none: "what about". It can begin before
    /// the word that asks, which is then the one without a star.
    phrases: &'static [&'static str],
    /// What can come before a question: "so what", "for which", "can you tell me".
    fillers: &'static str,
    /// With one of these after it, a word asks wherever it is: "what limit did".
    inverts: &'static str,
    /// Verbs that begin a question for yes or no: "did it finish". With a plus
    /// sign only when the other word follows.
    begins: &'static str,
    /// Words that ask for yes or no, right after a verb or somewhere before one.
    whether: &'static str,
    /// What stands between two things: "was it this or that".
    or: &'static str,

    /// Verbs in the past tense, also those that `form` knows.
    past: &'static str,
    form: fn(&str) -> bool,
    /// What looks like one of them by its ending, but is not.
    not_past: &'static str,
    /// Forms that are the same in the present: "elegimos".
    either: &'static str,
    /// Words that make a description of the form before them: "marked as".
    describes: &'static str,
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
    /// How many words can be between a verb of `have` or `be` and its form.
    reach: usize,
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
    asks: "",
    asks_before: "",
    asks_in_front: "",
    asks_seldom: "",
    asks_how: "",
    joins: "",
    phrases: &[],
    fillers: "",
    inverts: "",
    begins: "",
    whether: "",
    or: "",
    past: "",
    form: never,
    not_past: "",
    either: "",
    describes: "",
    still: "",
    surely: "",
    participles: "",
    participle: never,
    have: "",
    gone: "",
    be: "",
    reflexive: "",
    reach: 3,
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

impl Tense {
    /// The verbs of a line that say what was done, without accents.
    pub(crate) fn deeds(&self, line: &str) -> Vec<String> {
        let mut deeds = Vec::new();
        for clause in clauses(line, self.but) {
            let times = self.times(&clause.words);
            let verbs = clause.words.into_iter().zip(times);
            let verbs = verbs.filter(|(_, time)| *time != Time::None);
            deeds.extend(verbs.map(|(word, _)| word.plain));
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
            let is_asking = self.is_question_word(word) || self.begins(words, at);
            is_asking || word.is_in(self.whether) || word.is_in(self.or)
        };
        if clause.is_heading || !clause.is_question && !(0..words.len()).any(is_sign) {
            return None;
        }
        let first = words.iter().position(|word| !word.is_in(self.fillers))?;
        let times = self.times(words);
        let has_past = |from: usize| times[from..].contains(&Time::Past);
        let before = number.checked_sub(1).map(|before| &clauses[before]);
        let joins = clause.goes_on && self.only_adds(clause, before, first, &times);
        let is_all = clauses.len() == 1;

        let is_what = |at: usize| {
            let Some(from) = self.asks_from(clause, first, at, &times, is_all) else {
                return false;
            };
            let word = &words[at];
            let is_past = |time: &Time| match time {
                Time::Past => true,
                Time::Either => !word.is_in(self.asks_how),
                Time::None => false,
            };
            !(joins && at == first) && times[from..].iter().any(is_past)
        };
        // "You suggested a library, which one?" has the verb before the question.
        let is_all_of_it = |before: &Clause| {
            let is_asking = |word: &Word| self.is_question_word(word) || word.is_in("one ones ca");
            words.iter().any(|word| self.is_question_word(word))
                && words.iter().all(is_asking)
                && self.times(&before.words).contains(&Time::Past)
        };
        if (0..words.len()).any(is_what) || before.is_some_and(is_all_of_it) {
            let is_command = |last: &Word| last.is_in(COMMANDS_AT_THE_END);
            return (!words.last().is_some_and(is_command)).then_some(Asks::What);
        }

        // "You did run it" has who did it before the verb.
        let is_told = words[..first].iter().any(|word| word.is_in(self.subjects));
        let begins = self.begins(words, first) && !is_told && !self.is_phrase(words, first);
        let is_about_it = |at: usize| {
            let is_next = at > 0 && times[at - 1] == Time::Past;
            words[at].is_in(self.whether) && (is_next || has_past(at))
                || words[at].is_in(self.or) && at > first && has_past(0)
        };
        let is_whether = (begins || clause.is_question) && has_past(0);
        (is_whether || (0..words.len()).any(is_about_it)).then_some(Asks::Whether)
    }

    /// Where the verb can begin that a word asks about, if it asks at all.
    fn asks_from(
        &self,
        clause: &Clause,
        first: usize,
        at: usize,
        times: &[Time],
        is_all: bool,
    ) -> Option<usize> {
        let words = &clause.words;
        let word = &words[at];
        if !self.is_question_word(word) || self.is_phrase(words, at) {
            return None;
        }
        if word.is_in(self.asks) && !words[0].is_in(COMMANDS) {
            return Some(0);
        }
        if word.is_in(self.asks_before) {
            // It can also come last, right after the verb.
            let is_last = at > 0 && at + 1 == words.len();
            return Some(if is_last { at - 1 } else { at });
        }
        if word.is_in(self.asks_in_front) {
            return (at == first || self.is_inverted(words, at)).then_some(at);
        }
        // English shows by the order of its words that "when did we drop it" asks. In
        // the others "when we dropped it" is a question if there is nothing else.
        let is_open = self.inverts.is_empty() && is_all;
        let is_only = || times.iter().filter(|time| **time != Time::None).count() == 1;
        let is_marked = clause.is_question || is_open && is_only();
        let is_asking = word.is_in(self.asks_seldom)
            && (self.begins(words, at + 1) || at == first && is_marked);
        is_asking.then_some(at)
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
        let is_request = |before: &Clause| before.words.iter().all(|word| word.is_in(self.fillers));
        if clause.is_question || before.is_none_or(is_request) {
            return false;
        }
        let words = &clause.words;
        let is_verb = |at: usize| words[at].is_in(self.have) || words[at].is_in(self.be);
        let is_finite = |at: usize| is_verb(at) || words[at].is_in(self.past);
        if self.ends_with_verb {
            return (first + 1..words.len()).find(|&at| is_finite(at)) == Some(words.len() - 1);
        }
        let next = first + 1;
        words[first].is_in(self.joins)
            && next < words.len()
            && (times[next] != Time::None || is_verb(next) || words[next].is_in(self.subjects))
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

    /// Whether a question for yes or no can begin with a word of a clause.
    fn begins(&self, words: &[Word], at: usize) -> bool {
        let is_there = |at: usize, entry: &str| words.get(at).is_some_and(|word| word.is(entry));
        let mut entries = self.begins.split_ascii_whitespace();
        entries.any(|entry| match entry.split_once('+') {
            Some((verb, next)) => is_there(at, verb) && is_there(at + 1, next),
            None => is_there(at, entry),
        })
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
        const FAR: usize = 5;
        let after = words.iter().enumerate().skip(asks + 1).take(FAR);
        let mut after = after.take_while(|(_, word)| !word.is_in(self.subjects));
        let verb = after.find(|(_, word)| word.is_in(self.inverts));
        verb.is_some_and(|(at, _)| at > asks + 1 || !words[asks].is_in("who which"))
    }

    /// The time that each word of a clause tells.
    fn times(&self, words: &[Word]) -> Vec<Time> {
        // "Can you tell me" says nothing about the time of what comes after it.
        let first = words.iter().position(|word| !word.is_in(self.fillers));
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
        let word = &words[at];
        let next = words.get(at + 1);
        if next.is_some_and(|next| next.is_in(self.describes)) {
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
        let mut before = words[..at].iter().rev();
        let is_told = before.next().is_some_and(|last| last.is_in(self.subjects));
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

    /// Whether a word is a form that makes a past together with another verb.
    fn is_participle_in(&self, words: &[Word], at: usize) -> bool {
        let word = &words[at];
        let has = |words: &[Word], list: &str| words.iter().any(|word| word.is_in(list));
        let last = at.checked_sub(1).map(|last| &words[last]);
        let is_number = |word: &Word| word.plain.chars().all(char::is_numeric);
        if last.is_some_and(|last| last.is_in(self.articles) || is_number(last)) {
            return false;
        }
        let is_participle = word.is_in(self.participles) || (self.participle)(&word.plain);
        let near = at.saturating_sub(self.reach)..at;
        if !self.now.is_empty() {
            let is_told = last.is_some_and(|last| last.is_in(self.subjects))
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
        // "Warum wir das entfernt haben" has the other verb after it.
        let next = words.get(at + 1).filter(|_| self.ends_with_verb);
        let is_with = |list: &str| {
            has(&words[near.clone()], list) || next.is_some_and(|next| next.is_in(list))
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

/// These want something shown, not told: "montre moi quels tests ont échoué".
const COMMANDS: &str = "montre montrez affiche liste trouve explique verifie regarde \
    muestrame muestra lista busca explicame revisa ensename mostra mostre explica verifica \
    mira comprueba averigua fammi elenca trova spiegami controlla cerca";
/// In Turkish they come last.
const COMMANDS_AT_THE_END: &str = "goster gosterir listele bul bak yaz duzelt anlat acikla incele";

pub(crate) static ENGLISH: Tense = Tense {
    asks_in_front: "what whats which who whos whom whose why how",
    asks_seldom: "when where",
    fillers: "so and ok okay hey hi well btw also then wait sorry now or for in on at to from by \
        with about of under over after before since until tell me remind us say again quick \
        question please pls just could can would you do know",
    inverts: "did didnt didn",
    begins: "did didnt didn was wasnt wasn were werent weren had hadnt hadn",
    past: "did didnt didn was wasnt wasn were werent weren had hadnt hadn couldnt couldn went \
        came gave took chose broke wrote ran saw began became fell threw knew grew forgot drove \
        drew spoke stole swore tore wore woke rose shrank sank hid hung stuck struck",
    not_past: "need speed feed seed embed indeed exceed proceed succeed hundred red bed shed \
        weed breed",
    participles: "*ed got made said told found left kept lost built brought bought thought meant \
        sent spent won paid held led caught taught sold felt dealt",
    gone: "done gone taken given written broken chosen shown seen begun become come drawn driven \
        fallen forgotten frozen grown hidden run stolen thrown torn",
    be: "has have had been ive weve youve",
    same: "set put cut hit cost let split read reset",
    subjects: "i we you they he she it",
    but: "but because",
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
    ],
    now_before: "be being if to",
    wishes: "do does dont doesnt don doesn can cant cannot could should shall will wont would may \
        might must to if happens gets",
    articles: "the a an this that these those my your our their its some any all no each every",
    now: "is are am isn isnt aren arent do does dont doesnt don doesn can cant cannot should shall \
        will wont would may might must gets get whats whos s re needs happens",
    ..NOTHING
};

pub(crate) static TURKISH: Tense = Tense {
    asks_before: "ne neyi neye neyin neyle neyden nesi nesini neler neleri nelere nelerin \
        nelerden nelerdi nelermis neydi neymis neden nedendi niye niyeydi nicin nasil nasildi \
        nasilmis kac kaca kaci kacini kacinci kacinda kactan kacti kacmis kim kimi kime kimin \
        kimden kimle kimler* kimdi kimmis noldu nolmus* naptik naptin napmis* napiyordu* kacinci* \
        kacinda* kacta* kimde* kimin* nere nereye nereyi nerede neredeydi neredeymis nereden \
        neresi* nereler* nerde nerden nerdeydi nerdeymis nerdeler hangi hangisi* hangileri*",
    whether: "mi mu",
    describes: "olarak olan gibi bir",
    form: is_turkish_past,
    past: "neydi nelerdi noldu naptik naptin napiyordu*",
    but: "ama fakat lakin cunku",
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
    fillers: "und also ok okay hey hi na sag mal sagmal mir bitte auf in an bei mit fur von zu \
        aus uber um unter seit bis ab wegen nach gegen durch eigentlich nochmal kannst du sagen \
        weißt noch",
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
    participle: is_german_participle,
    have: "habe hab haben hat hast habt",
    gone: "*gesunken *gestiegen *gegangen *gekommen *geblieben *geworden *gewesen *gelaufen \
        *gefallen *gewachsen passiert worden abgesturzt verschwunden entstanden aufgetreten \
        gescheitert *gezogen *gelandet *gewechselt",
    be: "ist sind bin bist",
    reach: 40,
    subjects: "ich du wir ihr er sie es man",
    but: "but aber weil",
    ends_with_verb: true,
    phrases: &[
        "haben den",
        "haben dem",
        "haben das",
        "haben einen",
        "haben es",
    ],
    articles: "der die das den dem des ein eine einen einem einer eines kein keine keinen mein \
        meine dein deine sein seine unser unsere diese dieser dieses diesen im am zum zur vom beim \
        ins zwei drei viele mehr",
    ..NOTHING
};

pub(crate) static FRENCH: Tense = Tense {
    asks: "quoi combien quel quelle quels quelles lequel laquelle lesquels lesquelles pourquoi où \
        pk pkoi pq",
    asks_in_front: "que qu qui comment ou",
    asks_seldom: "quand",
    fillers: "et alors du coup dis donc au fait euh bon ok hey salut en de d a pour par sur dans \
        avec depuis jusqu c est moi tu peux me dire sais pouvez vous",
    or: "=ou",
    past: "etait etaient etais etions avait avaient avais avions aviez faisais utilisais voulais \
        pouvais savais disais *ait *aient entrait montrait ouvrait tirait durait gerait generait \
        demarrait livrait comparait courait integrait enregistrait preparait separait",
    not_past: "fait sait trait lait parfait portrait retrait extrait souhait attrait plait parait \
        connait disparait apparait nait satisfait refait abstrait distrait *rait *raient",
    participles: "*é *ée *és *ées choisi* fini finis finie reussi suivi servi etabli rempli \
        defini garanti pris prise* appris compris repris mis mise* remis permis promis dit dite* \
        ecrit* inscrit decrit fait faite* refait conduit produit traduit construit detruit reduit \
        introduit vu vue* revu prevu* eu lu lue* pu su voulu fallu tenu obtenu retenu maintenu \
        perdu* rendu* vendu repondu attendu entendu defendu etendu recu* apercu concu resolu* \
        connu reconnu disparu apparu battu interrompu convaincu conclu exclu ouvert* offert \
        couvert decouvert* ete sorties change casse decide teste utilise ajoute supprime garde \
        retire installe configure laisse donne cree regle bloque lance demande propose essaye \
        essaie remplace active desactive deploye marche echoue corrige trouve note parle prefere \
        modifie passe",
    have: "ai as =a ont avons avez",
    gone: "venu* devenu* descendu* revenu* apparu* mort* passé* parti partis tombé* arrivé* allé* \
        resté* sorti sortis entré entrés monté* né née nés nées",
    be: "est sont es suis",
    reflexive: "s m t nous vous",
    but: "mais",
    joins: "que qu qui",
    subjects: "j je tu il on nous vous ils elle elles",
    articles: "le la les l un une des du de d mon ton son ma ta sa mes tes ses nos vos leur leurs ce \
        cet cette ces deux trois aucun aucune quel quelle quels quelles",
    begins: "as+tu avez+vous avons+nous a+t ont+ils",
    ..NOTHING
};

pub(crate) static SPANISH: Tense = Tense {
    asks: "qué cuál cuáles cómo quién quiénes cuándo dónde adónde cuánto cuánta cuántos cuántas",
    asks_in_front: "que cual cuales como quien quienes donde cuanto cuanta cuantos cuantas porque \
        pq xq",
    asks_seldom: "cuando",
    fillers: "y entonces oye ok vale bueno en de del a al para por con sobre desde hasta segun \
        dime me puedes decir decirme sabes",
    or: "o",
    past: "*ó *aste *iste *aron *ieron *eron *aba *abas *abamos *aban fue fueron fui fuiste hizo \
        hice hicieron dijo dije dijeron puso puse pusieron tuvo tuve tuvieron estuvo estuve pudo \
        pude quiso quise supo vino trajo hubo dio vio era eran eras eramos habia habian habias \
        habiamos tenia tenian teniamos decia podia queria querian hacía salia debia servia ponia \
        iba iban usé dejé pasé puesto* rompio decidio eligio resolvio quedo paso fallo arreglo \
        funciono costo tardo hacian perdia* salian recibia devolvia aparecia* existia ocurria \
        leia* *é *í *dujo *puso *tuvo *hizo *dijo *ía *ías *ían *íamos sugeria preferia requeria \
        referia resolvimos movimos pusimos hicimos tuvimos dijimos vimos perdimos metimos \
        rompimos corrimos fuimos vendimos estuvimos quería querías querían corría corrían ocurría \
        abría abrían cubría sugería prefería requería requerían refería",
    not_past: "existe insiste consiste resiste persiste asiste triste chiste contraste desgaste \
        graba acaba vamos estamos damos hagamos necesitamos ultimos proximos minimos maximos \
        optimos anonimos decimos ramos tramos qué sé té café bebé porqué esté dé comité así aquí \
        allí ahí sí mí ti casi día días mediodía vía vías guía guías *goría *orías *logía *logías \
        *grafía *nomía *quía *antía *antías *ñía *ñías todavía vacía fría envía confía varía \
        amplía aré *aré *eré *iré *dré tía rubí *ría *rías *ríamos *rían",
    participles: "*ado *ada *ados *adas *ido *ida *idos *idas hecho* dicho puesto* visto* \
        escrito* roto* vuelto abierto* resuelto* cubierto descubierto",
    have: "he has ha hemos habeis han",
    but: "pero",
    joins: "=que",
    either: "*amos *imos",
    asks_how: "como donde adonde cómo dónde adónde",
    subjects: "yo tu te me nos se le les lo la los las",
    articles: "el la los las un una unos unas mi tu su este esta estos estas ese esa del al de \
        nuestro nuestra dos tres",
    begins: "has habeis",
    ..NOTHING
};

pub(crate) static PORTUGUESE: Tense = Tense {
    asks: "quê qual quais quanto quanta quantos quantas",
    asks_in_front: "que como quem onde porque pq oq",
    asks_seldom: "quando",
    fillers: "e entao ok oi olha em de do da no na o a ao pra para por com sobre desde ate me diz \
        pode podes dizer voce sabe",
    or: "ou",
    past: "*ou *iu *ceu *veu *rreu *ndeu *rdeu *lheu leu deu *ei *aram *eram *iram *aste *iste \
        *ava *avam *avas *avamos foi foram fui fomos fez fiz fizemos fizeste disse dissemos \
        disseste teve tive tivemos pôs pus pusemos veio era eram eramos havia haviam tinha* \
        tínhamos podia podiam queria queriam fazia faziam dizia devia ia iam impedia* perdia* \
        acontecia* recebia* abria saia caia vinha* trouxe trouxeram quis quiseram soube souberam \
        pôde puderam *beu *teu pedia* dependia* continha* servia* existia* parecia* respondia* \
        permitia* exigia* seguia* *vi consegui decidi defini perdi corrigi abri pedi subi recebi \
        li",
    not_past: "ou sou vou estou dou you sei lei rei hei *arei *erei *irei existe insiste consiste \
        resiste persiste triste contraste java trava grava lava vamos estamos ultimos proximos \
        minimos maximos otimos anonimos teu temos podemos devemos queremos sabemos vemos fazemos \
        lemos seremos *aremos *eremos *iremos",
    but: "=mas",
    joins: "que",
    either: "*amos *imos *emos",
    asks_how: "como onde",
    subjects: "eu tu voce voces ele ela eles elas nos se me te",
    articles: "o a os as um uma uns umas meu minha seu sua este esta esse essa do da dos das de no na \
        dois duas tres",
    ..NOTHING
};

pub(crate) static ITALIAN: Tense = Tense {
    asks: "quale quali qual quanti quante",
    asks_in_front: "che cosa cos come com chi dove dov perche quanto quanta perke xke xche",
    asks_seldom: "quando",
    fillers: "e allora ok senti di da a in con su per tra fra dal nel sul dimmi mi dici puoi \
        dirmi sai",
    or: "o oppure",
    past: "era erano ero eri eravamo *ava *avano *avamo *avo *avi *eva *evano *evamo *evo *evi \
        *iva *ivano *ivamo fu furono disse *ò *arono *irono",
    not_past: "java lava brava bravo bravi chiavi grava cava scava leva rileva preleva solleva \
        eleva alleva brevi iva arriva attiva nativa relativa alternativa reattiva interattiva \
        priva scriva viva deriva definitiva iniziativa negativa positiva successiva esclusiva \
        effettiva devo devi ricevo ricevi bevo bevi levo levi cavo cavi navi lavo lavi scavo \
        gravi dati formati risultati route minuti update template sqlite però ciò può perciò",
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
        battuto bevuto valuto",
    have: "ho hai ha abbiamo avete hanno",
    gone: "successo successa stato stata stati state andato andata andati venuto venuta venuti \
        diventato diventata arrivato arrivata uscito uscita usciti uscite caduto caduta \
        rimasto rimasta rimasti partito partita sceso scesa salito salita nato nata cambiato \
        sparito sparita costato durato finito finita",
    be: "è sono sei siamo",
    reflexive: "si mi ti ci vi",
    but: "",
    joins: "che",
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
        ked gid hat hatt kad";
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
        betrifft bekannt beliebt verlust verbot";
    let is_in = |list: &str| list.split_ascii_whitespace().any(|entry| entry == word);
    let begins = |word: &str| word.starts_with("ge");
    let is_apart = |prefix: &str| word.strip_prefix(prefix).is_some_and(begins);
    let has_ge = begins(word) || APART.split_ascii_whitespace().any(is_apart);
    let is_long = word.len() > 5;
    let ends = has_ge && (word.ends_with('t') || word.ends_with("en"))
        || word.ends_with('t') && INSEPARABLE.iter().any(|prefix| word.starts_with(prefix));
    word.ends_with("iert") || is_in(IRREGULAR) || is_long && ends && !is_in(NOUNS)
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
            assert_eq!(language.tense.deeds(line), expected, "{line}");
        }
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
