//! What a question is about, and how well a text fits it.
//!
//! A question has words that say nothing about its topic, and words nobody
//! used back then. So the common ones are dropped, each of the others counts
//! for as much as it is rare, and only some of them have to be there.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::query::{can_hold, fold, word_starts};

/// What a word counts for when only its beginning is there: "planned" for "planning".
const PARTIAL: f64 = 0.6;
/// More words than this do not make a question clearer.
const MOST_TERMS: usize = 32;
/// A history with fewer messages is weighed as if it had this many.
const SHORT_HISTORY: usize = 1000;
/// How often one word is looked at in one text.
const MOST_SPOTS: usize = 64;

/// The words that say what a question is about.
pub(crate) struct Topic {
    terms: Vec<Term>,
}

struct Term {
    word: String,
    /// The beginning that other forms of the word share.
    stem: String,
}

/// Where a word of the topic is in a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spot {
    at: usize,
    term: usize,
    is_whole: bool,
}

/// How much each word of the topic counts for.
pub(crate) struct Weights(Vec<f64>);

impl Topic {
    /// Takes the topic out of a question, or returns `None` when it names none.
    pub(crate) fn of(question: &str) -> Option<Self> {
        let question = fold(question);
        let mut seen = HashSet::new();
        let mut terms: Vec<Term> = Vec::new();
        let mut add = |word: &str| {
            let is_useful = word.chars().nth(1).is_some() && !COMMON.contains(word);
            if is_useful && terms.len() < MOST_TERMS && seen.insert(word.to_owned()) {
                terms.push(Term::new(word));
            }
        };
        for word in question.split_whitespace() {
            // What follows an apostrophe is an ending: "Claude's", "Istanbul'da".
            let word = word.split(['\'', '’']).next().unwrap_or(word);
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            // "kaydetmistik" is about "kaydet", the ending only points to the past.
            let mut endings = POINTS_BACK.iter();
            let word = endings
                .find_map(|ending| word.strip_suffix(ending))
                .unwrap_or(word);
            // A name such as "pool.ts" counts as a whole, and so do its parts.
            add(word);
            for part in word.split(|c: char| !c.is_alphanumeric()) {
                add(part);
            }
        }
        (!terms.is_empty()).then_some(Self { terms })
    }

    /// Tells whether a folded line of JSON can hold any word of the topic.
    pub(crate) fn may_be_in(&self, folded: &[u8]) -> bool {
        self.terms.iter().any(|term| can_hold(folded, &term.stem))
    }

    /// Finds where the words are, in the order of the folded text.
    pub(crate) fn spots(&self, folded: &str) -> Vec<Spot> {
        let mut spots: Vec<Spot> = Vec::new();
        for (term, Term { word, stem }) in self.terms.iter().enumerate() {
            let starts = word_starts(folded, stem).take(MOST_SPOTS);
            spots.extend(starts.map(|at| Spot {
                at,
                term,
                is_whole: folded[at..].starts_with(word.as_str()),
            }));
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
        let weights = holding.into_iter();
        Weights(
            weights
                .map(|holding| (rarity(holding) / rarest).powi(2))
                .collect(),
        )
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

impl Term {
    fn new(word: &str) -> Self {
        let length = word.chars().count();
        let has_forms = length > 4 && word.chars().all(char::is_alphabetic);
        let kept = if has_forms {
            (length * 3).div_ceil(5).max(4)
        } else {
            length
        };
        Self {
            word: word.to_owned(),
            stem: word.chars().take(kept).collect(),
        }
    }
}

impl Weights {
    /// What all the words count for together. A single word that is in every
    /// other message is close to 0, and one that is nowhere is 1.
    pub(crate) fn sum(&self) -> f64 {
        self.0.iter().sum()
    }

    /// Says how much of the topic is in a text, from 0 to 1.
    pub(crate) fn share(&self, spots: &[Spot]) -> f64 {
        self.heaviest(spots, usize::MAX).0
    }

    /// Finds the stretch of at most `window` bytes that holds the most.
    ///
    /// Returns its share of the topic and where its middle is.
    pub(crate) fn heaviest(&self, spots: &[Spot], window: usize) -> (f64, usize) {
        let mut counts = vec![[0_usize; 2]; self.0.len()];
        let value = |counts: &[[usize; 2]], term: usize| match counts[term] {
            [0, 0] => 0.0,
            [_, 0] => PARTIAL * self.0[term],
            [_, _] => self.0[term],
        };
        let mut first = 0;
        let mut weight = 0.0;
        let mut best = (0.0, 0);
        for spot in spots {
            weight -= value(&counts, spot.term);
            counts[spot.term][usize::from(spot.is_whole)] += 1;
            weight += value(&counts, spot.term);
            while spot.at - spots[first].at > window {
                let gone = spots[first];
                weight -= value(&counts, gone.term);
                counts[gone.term][usize::from(gone.is_whole)] -= 1;
                weight += value(&counts, gone.term);
                first += 1;
            }
            // More than a rounding error better.
            if weight > best.0 + 1e-9 {
                best = (weight, spots[first].at.midpoint(spot.at));
            }
        }
        (best.0 / self.sum(), best.1)
    }
}

#[expect(clippy::cast_precision_loss, reason = "only compared with each other")]
fn number(count: usize) -> f64 {
    count as f64
}

/// Turkish endings that say "we had", "I had" and "you had" done something.
const POINTS_BACK: [&str; 6] = ["mistik", "mistim", "mistin", "mustuk", "mustum", "mustun"];

/// Words that say nothing about a topic, in English and Turkish, with accents dropped.
static COMMON: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    "a about after again agree agreed all also am an and any are as at back be because been \
     before but by can carry chat choose chose chosen continue continuing conversation could \
     decide decided decision did discuss discussed do does doing don done down each earlier \
     for from get go going got had has have he her here him his how if in into is it its just \
     keep know last leave left let like ll made make may me mean meant mention mentioned more \
     most my no not now of off on one only or other our out over past pick please previous \
     previously re recall remember remind resume said same say session sessions settle \
     settled she should so some something still stop stopped such talk talked talking tell \
     than that the their them then there these they thing think this those thought time to \
     too tried try up us use used ve very want was we were what when where which while who \
     why will with would yes yesterday yet you your \
     ac acaba al ama ancak artik asil at az bahset bak bana baska bazi belki ben bence beni \
     benim bile bir biraz biri birsey biz bize bizim boyle bu bul buna bunda bunlar bunlari \
     bunu bunun burada cok coz cunku da daha dair de defa degil den devam diger diye dun \
     dusun edebilir edebiliriz edelim eder en et evet falan filan gecen gecenlerde gel geri \
     gibi git gor gore gozuk gun hadi hafta hakkinda hala hangi hani hatirla hatirliyor hem \
     hep hepsi her hic icin icinde ile ilgili ise iste kadar kal kaldigim kaldigimiz kaldik \
     kalmis kalmistik karar kararlastir kendi ki kim kon konus konusma konustuk koy kur lazim \
     mi misin mu musun nasil ne neden nedir neler nerde nerede nereye neydi o oku ol olan \
     olarak oldu olsun olur on ona once onceki onlar onu onun orada oturum oturumda oturumu \
     oturumun oyle peki sadece sana sec secmis secti sectik sefer sen senin sey seyi seyler \
     simdi sohbet son sonra sor soyle su sunu tamam tekrar tum tut var varmis ve ver veya ya \
     yani yap yapalim yaptigimiz yaptik yaz yer yerde yerden yeri yine yok zaten"
        .split_whitespace()
        .collect()
});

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
        let nothing: [String; 0] = [];
        assert_eq!(words("let's continue where we left off"), nothing);
        assert_eq!(words("kaldığımız yerden devam edelim"), nothing);
        assert_eq!(words("?! ... a b"), nothing);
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
        let topic = Topic::of("planning coupon").unwrap();
        let weights = Weights(vec![1.0, 1.0]);
        let share = |text: &str| weights.share(&topic.spots(text));
        assert!((share("planning the coupon") - 1.0).abs() < 1e-9);
        assert!((share("planned the coupons") - 0.8).abs() < 1e-9);
        assert!(
            (share("the plan") - 0.0).abs() < 1e-9,
            "too short to be the same word"
        );
        assert!(share("nothing").abs() < 1e-9);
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
