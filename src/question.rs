//! What a question is about, and how well a text fits it.
//!
//! A question has words that say nothing about its topic, and words nobody
//! used back then. So the common ones are dropped, each of the others counts
//! for as much as it is rare, and only some of them have to be there.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::query::{can_hold, fold, word_starts};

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
/// How often one word is looked at in one text.
const MOST_SPOTS: usize = 64;

/// The words that say what a question is about.
pub(crate) struct Topic {
    terms: Vec<Term>,
}

struct Term {
    word: String,
    /// The word without its ending: "oturum" for "oturumlarini".
    root: String,
    /// Whether the root is short of a letter that is not the same in all forms:
    /// "kitap", but "kitabi".
    is_open: bool,
    /// The beginning that other forms of the word share in most languages.
    beginning: String,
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
            let mut endings = POINTS_BACK.split_whitespace();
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
        let (root, is_open) = if has_forms { root(word) } else { (word, false) };
        let kept = if has_forms {
            (length * 3).div_ceil(5).max(4)
        } else {
            length
        };
        Self {
            word: word.to_owned(),
            root: root.to_owned(),
            is_open,
            beginning: word.chars().take(kept).collect(),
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
        let is_ending = |ending: &str| ending.is_empty() || ENDINGS.contains(ending);
        let mut after_a_letter = ending.chars();
        after_a_letter.next();
        is_ending(ending) || self.is_open && is_ending(after_a_letter.as_str())
    }
}

/// Takes the longest ending off a folded word.
///
/// Also tells whether a letter went with it that changes before some endings.
fn root(word: &str) -> (&str, bool) {
    let cuts = word.char_indices().map(|(at, _)| at).skip(3);
    let forms = cuts.map(|at| word.split_at(at));
    for (root, ending) in forms.filter(|(_, ending)| ENDINGS.contains(ending)) {
        // A single letter is too often part of the word itself.
        if ending.len() == 1 && root.chars().nth(3).is_none() {
            continue;
        }
        let changes = root.chars().nth(4).is_some()
            && root.ends_with(['b', 'c', 'd', 'g'])
            && ending.starts_with(['a', 'e', 'i', 'u']);
        return (&root[..root.len() - usize::from(changes)], changes);
    }
    (word, false)
}

impl Weights {
    /// What all the words count for together. A single word that is in every
    /// other message is close to 0, and one that is nowhere is 1.
    pub(crate) fn sum(&self) -> f64 {
        self.0.iter().sum()
    }

    /// Says how much of the topic is in some texts together, from 0 to 1.
    pub(crate) fn share<'a>(&self, spots: impl IntoIterator<Item = &'a Spot>) -> f64 {
        let mut found = vec![0.0_f64; self.0.len()];
        for spot in spots {
            found[spot.term] = found[spot.term].max(spot.likeness);
        }
        let held = found
            .iter()
            .zip(&self.0)
            .map(|(likeness, weight)| likeness * weight);
        held.sum::<f64>() / self.sum()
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

/// Turkish endings that say somebody "had" done something.
const POINTS_BACK: &str = "mistik mistim mistin misti mistiniz mislardi mislerdi \
     mustuk mustum mustun mustu mustunuz muslardi muslerdi";

/// Endings that make another form of the same word, in Turkish and English. In
/// Turkish a word seldom comes without one, and often with several.
static ENDINGS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    "lar ler lari leri larin lerin larini lerini larinin lerinin lara lere larina lerine larda \
     lerde larinda lerinde lardan lerden larindan lerinden larla lerle lariyla leriyle lardaki \
     lerdeki larindaki lerindeki larimiz lerimiz larimizi lerimizi lariniz leriniz \
     i u yi yu si su ini unu sini sunu in un nin nun inin unun sinin sunun \
     a e ya ye na ne ina ine una une sina sine suna sune \
     da de ta te nda nde inda inde unda unde sinda sinde sunda sunde \
     dan den tan ten ndan nden indan inden undan unden sindan sinden sundan sunden \
     la le yla yle iyla iyle uyla uyle siyla siyle suyla suyle \
     daki deki taki teki indaki indeki undaki undeki sindaki sindeki sundaki sundeki \
     im um imiz umuz imizi umuzu iniz unuz \
     iyor uyor iyordu uyordu iyordum iyordun iyorduk uyorduk miyordu muyordu mak mek acak ecek \
     acagi ecegi digi dugu tigi tugu digini dugunu tigini tugunu diginiz \
     s es ed ing"
        .split_whitespace()
        .collect()
});

/// Words that say nothing about a topic, in English and Turkish, with accents dropped.
static COMMON: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    "a about after again agree agreed all also am an and any are as at back be because been \
     before but by can carry chat choose chose chosen continue continuing conversation could \
     decide decided decision did discuss discussed do does doing don done down each earlier \
     ever for from get go going got had has have he her here him his how if in into is it its just \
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
     yani yap yapalim yaptigimiz yaptik yaz yer yerde yerden yeri yine yok yoktu zaten \
     vardi kac kaca kacinci kacta tane tanesi olay olayi olayina olayini mesele meselesi mevzu \
     mevzusu isi isin isinde isine isini isiyle isler isleri sira sirada hangileri hangisi \
     nereler nerelere nereyi kimden kime kimi kimin \
     midir misiniz miydi miydik miydim miydin miydiniz miyim miyiz mudur musunuz muydu muyduk \
     muydum muydun muydunuz muyum muyuz"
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
        let like = |asked: &str, text: &str| Term::new(asked).likeness(text);
        let is = |likeness: f64, expected: f64| (likeness - expected).abs() < 1e-9;
        assert!(is(like("coupon", "coupon in the cart"), 1.0));
        assert!(is(like("coupon", "coupons"), 1.0 - LONGER / 7.0));
        assert!(is(like("plan", "planetarium"), 1.0 - LONGER * 7.0 / 11.0));
        assert!(is(like("pool.ts:88", "pool.ts:88 fails"), 1.0));
        for (asked, there) in [
            ("oturumlarini", "oturum"),
            ("oturumlarini", "oturumdaki"),
            ("sunucularda", "sunucuya"),
            ("kitabini", "kitap"),
            ("kitabini", "kitaplari"),
            ("debugging", "debug"),
            ("redirects", "redirected"),
        ] {
            assert!(is(like(asked, there), OTHER_ENDING), "{asked} {there}");
        }
        assert!(is(like("planning", "planner"), BEGINNING));
        assert!(is(like("oturumlarini", "oturumsuzluk"), 0.0));
        assert!(is(like("planning", "plan"), 0.0));
    }

    #[test]
    fn endings_are_only_taken_off_words_that_stay_long_enough() {
        for (word, expected) in [
            ("oturumlarini", ("oturum", false)),
            ("ekranindaki", ("ekran", false)),
            ("dosyasini", ("dosya", false)),
            ("bagimliligini", ("bagimlili", true)),
            ("veri", ("veri", false)),
            ("masada", ("masa", false)),
            ("cart", ("cart", false)),
            ("the", ("the", false)),
            ("", ("", false)),
        ] {
            assert_eq!(root(word), expected, "{word}");
        }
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
