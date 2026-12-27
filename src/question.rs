//! What a question is about, and how well a text fits it.
//!
//! A question has words that say nothing about its topic, and words nobody
//! used back then. So the common ones are dropped, each of the others counts
//! for as much as it is rare, and only some of them have to be there.

use std::collections::HashSet;

use crate::language::{Language, is_form_of, is_name};
use crate::past;
use crate::query::{can_hold, fold, is_unspaced, word_starts};

// The numbers here and in `recall` are those that found the right exchange most
// often, for questions like the ones people ask. `docs/benchmarks.md` says how.

/// What a word counts for with another ending: "sessions" for "session".
const OTHER_ENDING: f64 = 0.8;
/// What it counts for when only its beginning is there: "planner" for "planning".
const BEGINNING: f64 = 0.3;
/// How much less it counts the longer the word is that it begins: "plan" for
/// "planetarium".
const LONGER: f64 = 0.4;
/// More words than this do not make a question clearer.
const MOST_TERMS: usize = 32;
/// A history with fewer messages is weighed as if it had this many.
const SHORT_HISTORY: usize = 1000;
/// Longer than this no word is one that has other forms.
const LONGEST_WORD: usize = 40;
/// Nobody looks for a longer word than this. It is pasted data.
const LONGEST_TOPIC: usize = 200;
/// How often one word is looked at in one text.
const MOST_SPOTS: usize = 64;

/// The words that say what a question is about.
pub(crate) struct Topic {
    terms: Vec<Term>,
}

struct Term {
    word: String,
    language: &'static Language,
    /// The word without its ending: "oturum" for "oturumlarini".
    root: String,
    /// The letter after the root that is not the same in all forms: "kitap",
    /// but "kitabi".
    lost: Option<char>,
    /// The beginning that other forms of the word share in most languages.
    beginning: String,
    /// Whether it is a verb that says what was done: "saved" in "where was the
    /// video saved".
    is_deed: bool,
    /// Whether it or another one like this is such a verb.
    may_be_deed: bool,
}

/// Where a word of the topic is in a text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    at: usize,
    term: usize,
    /// How much the word there is like the one asked for, from 0 to 1.
    likeness: f64,
}

/// How much each word of the topic counts for.
pub(crate) struct Weights(Vec<f64>);

impl Topic {
    /// Takes the topic out of a question, or returns `None` when it names none.
    pub(crate) fn of(question: &str) -> Option<Self> {
        let whole = Language::of(question).unwrap_or_else(Language::english);
        let mut terms: Vec<Term> = Vec::new();
        // One line can be in another language than the next.
        for line in question.lines() {
            let known = Language::of(line);
            let language = known.unwrap_or(whole);
            // Too little can tell the language and still be a question: "por qué falló".
            let likely = known.map_or_else(|| Language::likely(line), |known| vec![known]);
            let (mut verbs, mut one_of) = (HashSet::new(), HashSet::new());
            for deeds in likely.iter().map(|one| one.tense.deeds(line)) {
                verbs.extend(deeds.verbs);
                one_of.extend(deeds.one_of);
            }
            for piece in line.split_whitespace() {
                let whole = piece.trim_matches(|c: char| !c.is_alphanumeric());
                // The verb can come after an apostrophe, but not in the name of a file.
                let parts = whole.split(['\'', '’']).filter(|_| !past::is_name(whole));
                let parts: Vec<String> = parts.map(fold).collect();
                let is_in = |list: &HashSet<String>| parts.iter().any(|part| list.contains(part));
                for word in words_of(piece, line, language, &likely) {
                    let is_new = terms.iter().all(|term| term.word != word);
                    if is_new && terms.len() < MOST_TERMS {
                        let mut term = Term::new(word, language);
                        term.is_deed = is_in(&verbs);
                        term.may_be_deed = is_in(&one_of);
                        terms.push(term);
                    }
                }
            }
        }
        (!terms.is_empty()).then_some(Self { terms })
    }

    /// Tells whether a folded line of JSON can hold any word of the topic.
    pub(crate) fn may_be_in(&self, folded: &[u8]) -> bool {
        self.terms
            .iter()
            .any(|term| can_hold(folded, term.shortest()))
    }

    /// Finds where the words are, in the order of the folded text.
    pub(crate) fn spots(&self, folded: &str) -> Vec<Spot> {
        let mut spots: Vec<Spot> = Vec::new();
        for (number, term) in self.terms.iter().enumerate() {
            let starts = word_starts(folded, term.shortest());
            let found = starts.map(|at| Spot {
                at,
                term: number,
                likeness: term.likeness(&folded[at..]),
            });
            spots.extend(found.filter(|spot| spot.likeness > 0.0).take(MOST_SPOTS));
        }
        spots.sort_unstable_by_key(|spot| spot.at);
        spots
    }

    /// Weighs the words by how rare they are among `total` texts, given the
    /// spots of those that hold any: 1 for a word that is nowhere, and close to
    /// 0 for one that is everywhere.
    pub(crate) fn weights<'a>(
        &self,
        texts: impl Iterator<Item = &'a [Spot]>,
        total: usize,
    ) -> Weights {
        let mut holding = vec![0; self.terms.len()];
        for spots in texts {
            let terms: HashSet<usize> = spots.iter().map(|spot| spot.term).collect();
            for term in terms {
                holding[term] += 1;
            }
        }
        // In a short history nearly every word would seem common.
        let total = number(total.max(SHORT_HISTORY));
        let rarity = |holding: usize| (1.0 + total / (number(holding) + 0.5)).ln();
        let rarest = rarity(0);
        Weights(
            holding
                .into_iter()
                .map(|holding| rarity(holding) / rarest)
                .collect(),
        )
    }

    /// Says how much of the topic a text brings up that was not `said` before.
    ///
    /// A verb that only tells what was done does not count. Work at hand is asked
    /// about with hardly any other word: "where did you save it".
    pub(crate) fn news(&self, weights: &Weights, spots: &[Spot], said: &[Spot]) -> f64 {
        let (held, said) = (weights.held(spots), weights.held(said));
        let terms = self
            .terms
            .iter()
            .zip(&weights.0)
            .zip(held.iter().zip(&said));
        let (mut news, mut verb) = (0.0, 0.0_f64);
        for ((term, weight), (held, said)) in terms.filter(|((term, _), _)| !term.is_deed) {
            let new = weight * (held - said).max(0.0);
            news += new;
            if term.may_be_deed {
                verb = verb.max(new);
            }
        }
        news - verb
    }

    /// The words that are in none of the texts with these spots.
    pub(crate) fn missing<'a>(&self, texts: impl Iterator<Item = &'a [Spot]>) -> Vec<&str> {
        let found: HashSet<usize> = texts.flatten().map(|spot| spot.term).collect();
        let terms = self.terms.iter().enumerate();
        terms
            .filter(|(term, _)| !found.contains(term))
            .map(|(_, term)| term.word.as_str())
            .collect()
    }
}

/// Takes the words out of a piece of a question that say what it is about, folded.
/// Those that say nothing in any of the `likely` languages are left out.
fn words_of(piece: &str, line: &str, language: &Language, likely: &[&Language]) -> Vec<String> {
    let is_sign = |c: char| !c.is_alphanumeric();
    // These can make a name of a letter: "C++", "F#".
    let is_sign_but_name = |c: char| is_sign(c) && c != '+' && c != '#';
    let piece = piece.trim_matches(is_sign_but_name);
    // An apostrophe sets off an ending, as in "Claude's" and "Istanbul'da", or
    // else a word that says nothing, as in "l'utente".
    let piece = match piece.split_once(['\'', '’']) {
        Some((before, after)) if language.joins && language.is_common(&fold(before)) => after,
        Some((before, after)) if is_one_name(before, after) => after,
        Some((before, _)) => before,
        None => piece,
    };
    let piece = piece.trim_matches(is_sign_but_name);
    let is_name = is_name(piece, line);
    // A word on its own is what somebody looks for: "CI".
    let is_alone = line.split_whitespace().nth(1).is_none();
    let is_in_another = |word: &str| !is_alone && likely.iter().any(|one| one.is_common(word));
    let is_common = |word: &str| !is_name && (language.is_common(word) || is_in_another(word));
    let folded = fold(piece);
    let word = if is_name || is_common(&folded) {
        &folded
    } else {
        language.without_past(&folded)
    };
    let parts: Vec<&str> = word
        .split(is_sign)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.iter().any(|part| part.contains(is_unspaced)) {
        return parts.into_iter().flat_map(pairs).collect();
    }
    // A name such as "pool.ts" counts as a whole, and so do its parts. But "est-ce"
    // is two words that say nothing.
    let says_nothing = language.joins && parts.iter().all(|part| is_common(part));
    let whole = (!says_nothing).then_some(word);
    let words = whole.into_iter().chain(parts);
    let is_word = |word: &str| word.chars().nth(1).is_some() && word.len() <= LONGEST_TOPIC;
    let words = words.filter(|word| is_word(word) && !is_common(word));
    words.map(str::to_owned).collect()
}

/// Whether a letter belongs to what comes after its apostrophe, as in "O'Reilly"
/// and "d'angelo". In "X'te" and "I'm" that is only an ending.
fn is_one_name(before: &str, after: &str) -> bool {
    let is_letter = before.chars().nth(1).is_none() && before.chars().all(char::is_alphabetic);
    is_letter && (after.starts_with(char::is_uppercase) || after.chars().nth(4).is_some())
}

/// Cuts up text in a script without spaces, where nothing shows the words. Two
/// letters each are close enough to them. What is in another script is a word.
fn pairs(text: &str) -> Vec<String> {
    let letters: Vec<char> = text.chars().collect();
    let runs = letters.chunk_by(|&a, &b| is_unspaced(a) == is_unspaced(b));
    let words = runs.flat_map(|run| {
        let size = if is_unspaced(run[0]) {
            run.len().min(2)
        } else {
            run.len()
        };
        run.windows(size).map(|letters| letters.iter().collect())
    });
    words.collect()
}

impl Term {
    fn new(word: String, language: &'static Language) -> Self {
        let length = word.chars().count();
        let has_forms =
            (5..=LONGEST_WORD).contains(&length) && word.chars().all(char::is_alphabetic);
        let (root, lost) = if has_forms {
            language.root(&word)
        } else {
            (word.as_str(), None)
        };
        let kept = if has_forms {
            (length * 3).div_ceil(5).max(4)
        } else {
            length
        };
        Self {
            root: root.to_owned(),
            lost,
            beginning: word.chars().take(kept).collect(),
            word,
            language,
            is_deed: false,
            may_be_deed: false,
        }
    }

    /// What every form of the word begins with.
    fn shortest(&self) -> &str {
        if self.root.len() < self.beginning.len() {
            &self.root
        } else {
            &self.beginning
        }
    }

    /// Says how much the word at the start of a folded text is like this one, from 0 to 1.
    fn likeness(&self, text: &str) -> f64 {
        if self.word.starts_with(is_unspaced) {
            // Nothing shows where the word that is there ends.
            return 1.0;
        }
        let end = text.find(|c: char| !c.is_alphanumeric());
        let there = &text[..end.unwrap_or(text.len())];
        let likeness = if text.starts_with(&self.word) {
            // A name such as "pool.ts" is longer than the word that is there.
            let asked = self.word.chars().count();
            let there = there.chars().count().max(asked);
            1.0 - LONGER * (1.0 - number(asked) / number(there))
        } else if there.starts_with(&self.beginning) {
            BEGINNING
        } else {
            0.0
        };
        let ending = there.strip_prefix(self.root.as_str());
        if ending.is_some_and(|ending| self.can_end_in(ending)) {
            likeness.max(OTHER_ENDING)
        } else {
            likeness
        }
    }

    /// Tells whether the root and this are a form of the word.
    fn can_end_in(&self, ending: &str) -> bool {
        let is_ending = |ending: &str| ending.is_empty() || self.language.is_ending(ending);
        let Some(lost) = self.lost else {
            return is_ending(ending);
        };
        let mut rest = ending.chars();
        let is_there = rest.next().is_some_and(|letter| is_form_of(letter, lost));
        // "Debugging" has one letter more than "debug".
        let is_double = self.root.ends_with(lost);
        is_there && is_ending(rest.as_str()) || is_double && is_ending(ending)
    }
}

impl Weights {
    /// What all the words count for together. A single word that is in every
    /// other message is close to 0, and one that is nowhere is 1.
    pub(crate) fn sum(&self) -> f64 {
        self.0.iter().sum()
    }

    /// Says how much of the topic is in some texts together, from 0 to 1.
    pub(crate) fn share<'a>(&self, spots: impl IntoIterator<Item = &'a Spot>) -> f64 {
        let held = self.held(spots);
        let held = held
            .iter()
            .zip(&self.0)
            .map(|(likeness, weight)| likeness * weight);
        held.sum::<f64>() / self.sum()
    }

    /// Says how much of each word is in some texts together, from 0 to 1.
    fn held<'a>(&self, spots: impl IntoIterator<Item = &'a Spot>) -> Vec<f64> {
        let mut held = vec![0.0_f64; self.0.len()];
        for spot in spots {
            held[spot.term] = held[spot.term].max(spot.likeness);
        }
        held
    }

    /// Finds the stretch of at most `window` bytes that holds the most.
    ///
    /// Returns its share of the topic and where its middle is.
    pub(crate) fn heaviest(&self, spots: &[Spot], window: usize) -> (f64, usize) {
        let mut best = (0.0, 0);
        let mut found = vec![0.0_f64; self.0.len()];
        for (index, first) in spots.iter().enumerate() {
            found.fill(0.0);
            let mut weight = 0.0;
            for spot in spots[index..]
                .iter()
                .take_while(|spot| spot.at - first.at <= window)
            {
                let better = spot.likeness - found[spot.term];
                if better > 0.0 {
                    found[spot.term] = spot.likeness;
                    weight += better * self.0[spot.term];
                    // More than a rounding error better.
                    if weight > best.0 + 1e-9 {
                        best = (weight, first.at.midpoint(spot.at));
                    }
                }
            }
        }
        (best.0 / self.sum(), best.1)
    }
}

#[expect(clippy::cast_precision_loss, reason = "only compared with each other")]
pub(crate) fn number(count: usize) -> f64 {
    count as f64
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use super::*;

    fn words(question: &str) -> Vec<String> {
        let topic = Topic::of(question);
        topic.map_or_else(Vec::new, |topic| {
            topic.terms.into_iter().map(|term| term.word).collect()
        })
    }

    #[test]
    fn keeps_the_words_that_name_a_topic() {
        assert_eq!(
            words("What did we decide about the redirect rule?"),
            ["redirect", "rule"]
        );
        assert_eq!(
            words("Istanbul'da toplantiyi nereye kaydetmiştik"),
            ["istanbul", "toplantiyi", "kaydet"]
        );
        assert_eq!(
            words("error in pool.ts:88"),
            ["error", "pool.ts:88", "pool", "ts", "88"]
        );
        for (question, expected) in [
            (
                "Was haben wir zum Warenkorb beschlossen?",
                &["warenkorb"][..],
            ),
            (
                "welche Lizenz hatten wir, MIT oder Apache",
                &["lizenz", "mit", "apache"],
            ),
            ("qu'est-ce qu'on a dit de l'équipe ?", &["equipe"]),
            ("ti ricordi quell'errore?", &["errore"]),
            ("didn't we talk about Claude's cart", &["claude", "cart"]),
            (
                "did we choose 'redirect' or “rewrite”?",
                &["redirect", "rewrite"],
            ),
            ("why did we choose C++", &["c++"]),
            ("What did we decide about the time-out?", &["time-out"]),
            (
                "stop butonunu neden kaldırmıştık",
                &["stop", "butonunu", "kaldir"],
            ),
            ("hani login'i düzeltiyorduk ya", &["login", "duzelt"]),
            ("kupon konusunu hatırlıyor musun", &["kupon", "konusunu"]),
            ("geçen chat'te git için ne konuşmuştuk", &["git"]),
            // A letter with an apostrophe can be the beginning of a name.
            ("what did we decide about O'Reilly", &["reilly"]),
            ("o’reilly faturası ne olmuştu", &["reilly", "faturasi"]),
            ("did we ask D'Arcy or L'Oréal", &["arcy", "oreal"]),
            ("X'te ve 5'incisinde hangi afiş vardı", &["afis"]),
            // Words that ask are no topic either.
            (
                "combien de lignes et lequel des imports",
                &["lignes", "imports"],
            ),
            (
                "woran lag es, und womit habt ihr den cache geleert",
                &["lag", "habt", "cache", "geleert"],
            ),
            ("¿cuántas filas y adónde?", &["filas"]),
            ("kupon limiti kaçtı, hangisiydi", &["kupon", "limiti"]),
            ("CI", &["ci"]),
            ("cosa abbiamo deciso per la CI?", &["ci"]),
            ("todo", &["todo"]),
            // What Claude looks for, and below it what the user wrote
            (
                "what about the login redirect\ngiriş için ne karar vermiştik",
                &["login", "redirect", "giris"],
            ),
            ("登录页面bug", &["登录", "录页", "页面", "bug"]),
        ] {
            assert_eq!(words(question), expected, "{question}");
        }
        let nothing: [String; 0] = [];
        assert_eq!(words("let's continue where we left off"), nothing);
        assert_eq!(words("kaldığımız yerden devam edelim"), nothing);
        assert_eq!(words("?! ... a b"), nothing);
        assert_eq!(words(&"QWxhZGRpbjpv".repeat(20)), nothing);
        assert_eq!(words("geçen chat'te ne konuşmuştuk"), nothing);
        assert_eq!(words("what were we working on last time?"), nothing);
    }

    #[test]
    fn a_verb_in_the_name_of_a_file_is_a_topic() {
        let deeds = |question: &str| -> Vec<String> {
            let terms = Topic::of(question).unwrap().terms.into_iter();
            let deeds = terms.filter(|term| term.is_deed || term.may_be_deed);
            deeds.map(|term| term.word).collect()
        };
        assert_eq!(deeds("where did you put saved.json"), ["put"]);
        assert_eq!(deeds("which rows were saved in saved.json"), ["saved"]);
        assert_eq!(deeds("why did you not serialize the cart"), ["serialize"]);
        assert_eq!(deeds("neden updated_at alanını kaldırdık"), ["kaldirdik"]);
    }

    #[test]
    fn words_that_json_writes_differently_are_not_ruled_out() {
        let is_ruled_out = |question: &str, text: &str| {
            let line = sonic_rs::to_string(&[text]).unwrap();
            !Topic::of(question)
                .unwrap()
                .may_be_in(fold(&line).as_bytes())
        };
        assert!(!is_ruled_out(r"C:\a", r"it is in C:\a now"));
        assert!(!is_ruled_out(r#"x"y"#, r#"the x"y problem"#));
        assert!(is_ruled_out("walnut", r"it is in C:\a now"));
    }

    #[test]
    fn other_forms_of_a_word_count_for_less() {
        let like = |asked: &str, text: &str| {
            Term::new(asked.to_owned(), Language::english()).likeness(text)
        };
        let is = |likeness: f64, expected: f64| (likeness - expected).abs() < 1e-9;
        assert!(is(like("coupon", "coupon in the cart"), 1.0));
        assert!(is(like("coupon", "coupons"), 1.0 - LONGER / 7.0));
        assert!(is(like("plan", "planetarium"), 1.0 - LONGER * 7.0 / 11.0));
        assert!(is(like("pool.ts:88", "pool.ts:88 fails"), 1.0));
        assert!(is(like("debugging", "debug"), OTHER_ENDING));
        assert!(is(like("redirects", "redirected"), OTHER_ENDING));
        assert!(is(like("images", "image"), OTHER_ENDING));
        assert!(is(like("change", "changing"), OTHER_ENDING));
        assert!(like("change", "chance") < OTHER_ENDING);
        assert!(is(like("login", "log"), 0.0));
        assert!(is(like("登录", "登录页面"), 1.0));
        for (asked, there) in [
            ("oturumlarini", "oturum"),
            ("oturumlarini", "oturumdaki"),
            ("sunucularda", "sunucuya"),
            ("kitabini", "kitap"),
            ("kitabini", "kitaplari"),
        ] {
            let turkish = Language::of("nerede").unwrap();
            let likeness = Term::new(asked.to_owned(), turkish).likeness(there);
            assert!(is(likeness, OTHER_ENDING), "{asked} {there}");
        }
        assert!(is(like("planning", "planner"), BEGINNING));
        assert!(is(like("planning", "plan"), 0.0));
    }

    #[test]
    fn rare_words_weigh_more() {
        let topic = Topic::of("coupon file zebra").unwrap();
        let texts = ["file", "file", "file coupon", "file", "file"].map(|text| topic.spots(text));
        let weights = topic.weights(texts.iter().map(Vec::as_slice), 6);
        let [coupon, file, zebra] = weights.0[..] else {
            panic!()
        };
        assert!(zebra > coupon && coupon > file && (zebra - 1.0).abs() < 1e-9);
        assert_eq!(topic.missing(texts.iter().map(Vec::as_slice)), ["zebra"]);
    }

    #[test]
    fn finds_the_stretch_where_the_words_are_together() {
        let topic = Topic::of("coupon cart").unwrap();
        let weights = Weights(vec![1.0, 1.0]);
        let text = format!(
            "coupon {} the coupon in the cart {} cart",
            "x ".repeat(300),
            "x ".repeat(300)
        );
        let (share, middle) = weights.heaviest(&topic.spots(&text), 100);
        assert!((share - 1.0).abs() < 1e-9);
        assert!(text[middle - 10..middle + 25].contains("cart"), "{middle}");
        let apart = format!("coupon {} cart", "x ".repeat(300));
        assert!((weights.heaviest(&topic.spots(&apart), 100).0 - 0.5).abs() < 1e-9);
        assert!((weights.share(&topic.spots(&apart)) - 1.0).abs() < 1e-9);
    }
}
