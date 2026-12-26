//! Matching that ignores case and accents.

use std::cell::RefCell;
use std::sync::LazyLock;

use memchr::memmem;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// A parsed search query.
#[derive(Debug)]
pub(crate) struct Query {
    words: Vec<String>,
    phrase: String,
}

/// Where a query matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Match {
    /// Byte offset in the original text to centre an excerpt on.
    pub at: usize,
    pub closeness: Closeness,
}

/// How close together the words of a query were found, from worst to best.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Closeness {
    /// Somewhere in the same message.
    Far,
    /// Close enough to be seen in one excerpt.
    Near,
    /// Next to each other, in the order of the query.
    Phrase,
}

/// Longest distance, in bytes, that still counts as [`Closeness::Near`].
const NEAR: usize = 200;

impl Query {
    /// Parses a query, or returns `None` when it holds nothing to search for.
    pub(crate) fn parse(query: &str) -> Option<Self> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|word| fold(word.trim_matches(|c: char| !c.is_alphanumeric())))
            .filter(|word| !word.is_empty())
            .collect();
        let phrase = words.join(" ");
        (!words.is_empty()).then_some(Self { words, phrase })
    }

    /// Tells whether a line of JSON is worth parsing. Says no only when it cannot match.
    pub(crate) fn may_match(&self, line: &[u8]) -> bool {
        may_hold(line, |folded| {
            self.words.iter().all(|word| can_hold(folded, word))
        })
    }

    /// Matches when every word of the query begins a word of the text.
    pub(crate) fn find(&self, text: &str) -> Option<Match> {
        let folded = fold(text);
        let mut places = Vec::new();
        for (index, word) in self.words.iter().enumerate() {
            let known = places.len();
            places.extend(word_starts(&folded, word).map(|at| (at, index)));
            if places.len() == known {
                return None;
            }
        }
        if let Some(at) = word_starts(&folded, &self.phrase).next() {
            let at = original_offset(text, at);
            return Some(Match {
                at,
                closeness: Closeness::Phrase,
            });
        }
        places.sort_unstable();
        let (start, end) = tightest_span(&places, self.words.len());
        let is_near = end - start <= NEAR;
        let middle = start + (end - start) / 2;
        Some(Match {
            at: original_offset(text, if is_near { middle } else { start }),
            closeness: if is_near {
                Closeness::Near
            } else {
                Closeness::Far
            },
        })
    }
}

/// Finds the shortest stretch that holds every word, given sorted `(offset, word)` pairs.
fn tightest_span(places: &[(usize, usize)], words: usize) -> (usize, usize) {
    let mut counts = vec![0_usize; words];
    let mut missing = words;
    let mut first = 0;
    let mut best = (0, usize::MAX);
    for &(end, word) in places {
        if counts[word] == 0 {
            missing -= 1;
        }
        counts[word] += 1;
        while missing == 0 {
            let (start, word) = places[first];
            if end - start < best.1 - best.0 {
                best = (start, end);
            }
            counts[word] -= 1;
            if counts[word] == 0 {
                missing += 1;
            }
            first += 1;
        }
    }
    best
}

/// Finds where a word begins a word of the text.
pub(crate) fn word_starts<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    // Where there are no spaces a word can begin after any letter.
    let is_anywhere = word.starts_with(is_unspaced);
    memmem::find_iter(text.as_bytes(), word).filter(move |&at| {
        let before = text[..at].chars().next_back();
        is_anywhere || !before.is_some_and(|c| c.is_alphanumeric() && !is_unspaced(c))
    })
}

/// Whether a letter is from a script that is written without spaces between
/// words, as for Chinese, Japanese and Thai.
pub(crate) fn is_unspaced(c: char) -> bool {
    matches!(c,
        '\u{e00}'..='\u{eff}'
        | '\u{1000}'..='\u{109f}'
        | '\u{1780}'..='\u{17ff}'
        | '\u{3040}'..='\u{30ff}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3ffff}')
}

/// Tells whether a folded line of JSON can hold a word in one of its strings.
///
/// JSON always writes a quotation mark or a backslash differently, and can do
/// so with a slash.
pub(crate) fn can_hold(folded: &[u8], word: &str) -> bool {
    word.contains(['"', '\\'])
        || memmem::find(folded, word.as_bytes()).is_some()
        || word.contains('/') && memmem::find(folded, br"\/").is_some()
}

/// Tells whether a line of JSON is worth parsing to look for words in its strings.
///
/// Says no only when they cannot be there. This takes a fraction of the time
/// that parsing takes, and most lines hold nothing that is looked for.
pub(crate) fn may_hold(line: &[u8], has_words: impl FnOnce(&[u8]) -> bool) -> bool {
    thread_local! {
        static FOLDED: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }
    let Ok(text) = std::str::from_utf8(line) else {
        return true;
    };
    // In JSON a letter can be written as a number, which nothing here would recognise.
    // Claude Code only does that to control characters.
    let mut escapes = memmem::find_iter(line, br"\u");
    let is_letter = |at: usize| !matches!(line.get(at + 2..at + 5), Some(b"000" | b"001"));
    if escapes.any(is_letter) {
        return true;
    }
    FOLDED.with_borrow_mut(|folded| {
        folded.clear();
        fold_into(text, folded);
        has_words(folded)
    })
}

/// Lowercases text and drops accents, so "Dönüşüm" and "donusum" are equal.
pub(crate) fn fold(text: &str) -> String {
    let mut folded = Vec::with_capacity(text.len());
    fold_into(text, &mut folded);
    String::from_utf8(folded).expect("whole characters were written")
}

fn fold_into(text: &str, folded: &mut Vec<u8>) {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        // Most text is ASCII, which the compiler folds many bytes at a time.
        let plain = &bytes[at..at + ascii_length(&bytes[at..])];
        folded.extend(plain.iter().map(|&byte| fold_ascii(byte)));
        at += plain.len();
        if let Some(c) = text[at..].chars().next() {
            match LATIN.get((c as usize).wrapping_sub(FIRST_LATIN)) {
                Some(letter) => folded.extend_from_slice(letter.as_bytes()),
                None => fold_char(c, |c| {
                    folded.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }),
            }
            at += c.len_utf8();
        }
    }
}

const FIRST_LATIN: usize = 0x80;

/// The letters with accents of most European languages, folded once for all.
/// They are in every line of a text in Turkish, say, and folding takes a while.
static LATIN: LazyLock<Vec<String>> = LazyLock::new(|| {
    let letters = '\u{80}'..='\u{24f}';
    let fold = |c| {
        let mut folded = String::new();
        fold_char(c, |c| folded.push(c));
        folded
    };
    letters.map(fold).collect()
});

/// How many bytes at the start are ASCII.
fn ascii_length(bytes: &[u8]) -> usize {
    let (blocks, _) = bytes.as_chunks::<32>();
    let length = 32 * blocks.iter().take_while(|block| block.is_ascii()).count();
    length
        + bytes[length..]
            .iter()
            .take_while(|byte| byte.is_ascii())
            .count()
}

fn fold_ascii(byte: u8) -> u8 {
    if byte.is_ascii_whitespace() {
        b' '
    } else {
        byte.to_ascii_lowercase()
    }
}

fn fold_char(c: char, mut push: impl FnMut(char)) {
    if let Ok(byte) = u8::try_from(c)
        && byte.is_ascii()
    {
        push(fold_ascii(byte).into());
        return;
    }
    for c in c.to_lowercase().nfd().filter(|&c| !is_combining_mark(c)) {
        push(if c == 'ı' { 'i' } else { c });
    }
}

/// Maps a byte offset in folded text back to the text it came from.
pub(crate) fn original_offset(text: &str, folded_offset: usize) -> usize {
    let mut folded_len = 0;
    for (at, c) in text.char_indices() {
        if folded_len >= folded_offset {
            return at;
        }
        fold_char(c, |c| folded_len += c.len_utf8());
    }
    text.len()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    fn find(query: &str, text: &str) -> Option<Match> {
        Query::parse(query).unwrap().find(text)
    }

    #[test]
    fn words_are_found_where_there_are_no_spaces() {
        let finds = |query: &str, text: &str| Query::parse(query).unwrap().find(text).is_some();
        assert!(finds("登录", "我们决定了登录页面的颜色"));
        assert!(finds("redis", "使用redis缓存"));
        assert!(finds("カート", "新しいカートの色"));
        assert!(!finds("log", "blog"));
    }

    #[test]
    fn ignores_case_and_accents_both_ways() {
        assert!(find("donusum plani", "Dönüşüm PLANI hazır").is_some());
        assert!(find("DÖNÜŞÜM", "donusum").is_some());
        assert!(find("istanbul", "İSTANBUL").is_some());
        assert!(find("ışık", "ISIK").is_some());
    }

    #[test]
    fn folding_many_bytes_at_a_time_changes_nothing() {
        let slowly = |text: &str| {
            let mut folded = String::new();
            text.chars().for_each(|c| fold_char(c, |c| folded.push(c)));
            folded
        };
        let samples = [
            "Plain ASCII\t\r\n\u{c}\u{b}\0~",
            "İĞÜŞÖÇ ıiIİ ğüşöç",
            "ﬁ ß Å 한국 🦓 e\u{301}",
            "└── a",
        ];
        for c in ('\0'..='\u{2fff}').chain('\u{fb00}'..='\u{fb06}') {
            assert_eq!(fold(&c.to_string()), slowly(&c.to_string()), "{c:?}");
        }
        for before in 0..70 {
            for sample in samples {
                let text = format!(
                    "{}{sample}{}{sample}",
                    "Ab ".repeat(before),
                    "x".repeat(before)
                );
                assert_eq!(fold(&text), slowly(&text));
            }
        }
    }

    #[test]
    fn a_line_that_could_match_is_never_ruled_out() {
        let texts = [
            "Dönüşüm planı",
            "a \"quoted\" plan",
            r"C:\Users\plan",
            "tab\tplan\nnext",
            "\u{1b}[31mplan\u{1b}[0m",
            "İSTANBUL ıhlamur",
            "🦓plan",
        ];
        let queries = [
            "donusum",
            "plan",
            "quoted",
            r"c:\users",
            "istanbul",
            "ihlamur",
            "next plan",
            "\"quoted\" plan",
            "zebra",
        ];
        for text in texts {
            let line = sonic_rs::to_string(&[text]).unwrap();
            // The same with every letter written as a number, which is also valid JSON.
            let mut numbers = String::new();
            for unit in text.encode_utf16() {
                write!(numbers, "\\u{unit:04x}").unwrap();
            }
            for query in queries {
                let query = Query::parse(query).unwrap();
                if query.find(text).is_some() {
                    assert!(query.may_match(line.as_bytes()), "{query:?} in {line}");
                    assert!(query.may_match(format!("[\"{numbers}\"]").as_bytes()));
                }
            }
        }
        let zebra = Query::parse("zebra").unwrap();
        assert!(!zebra.may_match(br#"["nothing of the kind \n \u001b[0m"]"#));
        assert!(
            zebra.may_match(b"\xff"),
            "not text, so the parser has to decide"
        );
        let path = Query::parse("src/main.rs").unwrap();
        assert!(path.may_match(br#"["src\/main.rs"]"#));
        assert!(!path.may_match(br#"["src and main.rs"]"#));
    }

    #[test]
    fn a_word_matches_only_where_a_word_begins() {
        assert!(find("plan", "planı inceledik").is_some());
        assert!(find("history", "claude_history.rs").is_some());
        assert!(find("lan", "planı inceledik").is_none());
    }

    #[test]
    fn needs_every_word_in_any_order() {
        assert!(find("redirect cloudflare", "cloudflare redirect rule").is_some());
        assert!(find("redirect cloudflare", "cloudflare only").is_none());
    }

    #[test]
    fn points_at_the_phrase_in_the_original_text() {
        let text = "İĞÜ plan. Sonra dönüşüm planı";
        let found = find("donusum plan", text).unwrap();
        assert_eq!(found.closeness, Closeness::Phrase);
        assert!(text[found.at..].starts_with("dönüşüm planı"));
        assert_eq!(
            find("plan donusum", text).unwrap().closeness,
            Closeness::Near
        );
    }

    #[test]
    fn prefers_the_place_where_the_words_are_closest() {
        let text = format!("redirect {} cloudflare a redirect rule", "x ".repeat(300));
        let found = find("redirect cloudflare", &text).unwrap();
        assert_eq!(found.closeness, Closeness::Near);
        assert!(found.at > 600, "the far first word was chosen: {found:?}");

        let text = format!("redirect {} cloudflare", "x ".repeat(300));
        let found = find("redirect cloudflare", &text).unwrap();
        assert_eq!((found.closeness, found.at), (Closeness::Far, 0));
    }

    #[test]
    fn a_repeated_word_needs_only_one_place() {
        assert!(find("plan plan", "one plan").is_some());
    }

    #[test]
    fn punctuation_alone_is_not_a_query() {
        assert!(Query::parse(" ?! -- ").is_none());
        assert!(find("#213", "see PR #213").is_some());
    }
}
