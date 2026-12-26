//! Hides what looks like a credential, and anything a terminal would act on.

use std::borrow::Cow;
use std::sync::LazyLock;
use std::thread;

use memchr::memmem;
use regex::{Captures, Regex, Replacer};

const MASK: &str = "[redacted]";

/// Formats that nothing but a credential has. People paste keys right after a
/// label ("tokenxoxb-..."), so these match in the middle of a word too.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?x)
        -----BEGIN[A-Z\ ]*PRIVATE\ KEY-----[\s\S]*?(?:-----END[A-Z\ ]*PRIVATE\ KEY-----|\z)
        | gh[pousr]_[A-Za-z0-9]{20,}
        | github_pat_[A-Za-z0-9_]{20,}
        | glpat-[A-Za-z0-9_-]{16,}
        | x(?:ox[a-z]|app)-[A-Za-z0-9-]{10,}
        | (?:AKIA|ASIA)[0-9A-Z]{16}
        | AIza[0-9A-Za-z_-]{30,}
        | npm_[A-Za-z0-9]{30,}
        | eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}
        ",
    )
});

static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?xi)
        (?P<key> password | passwd | parola | şifre | sifre
               | secret | token | api[_-]?key | access[_-]?key | bearer )
        (?P<sep> ["']? \s* [:=] \s* ["']? | \s+ )
        (?P<value> [^\s"',;<>()]{6,} )"#,
    )
});

static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?P<head>://[^\s/:@]+:)[^\s/@]+@"));

static ESCAPE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\x1b\[[0-9;?]*[ -/]*[@-~]"));

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("built-in pattern is valid")
}

/// Begins to get the patterns ready, which takes longer than using them. A
/// command that shows little text does better without this: it needs none of
/// them most of the time.
pub(crate) fn prepare() {
    for pattern in [&TOKEN, &ASSIGNMENT, &URL_PASSWORD, &ESCAPE] {
        thread::spawn(|| LazyLock::force(pattern));
    }
}

/// Makes transcript text safe to print.
pub(crate) fn clean(text: &str) -> String {
    let has = |text: &str, some: &[&str]| {
        let mut some = some.iter();
        some.any(|word| memmem::find(text.as_bytes(), word.as_bytes()).is_some())
    };
    // Each pattern only where something for it can be. Most texts have none of
    // it, and then no pattern has to be made ready at all.
    let text = Cow::Borrowed(text);
    let is_possible = text.contains('\x1b');
    let text = replace(text, is_possible, &ESCAPE, "");
    let is_possible = has(&text, &TOKEN_STARTS);
    let text = replace(text, is_possible, &TOKEN, MASK);
    let text = mask_keys(text);
    let is_possible = has(&text, &["://"]) && text.contains('@');
    let masked = format!("${{head}}{MASK}@");
    let text = replace(text, is_possible, &URL_PASSWORD, masked.as_str());
    // Two letters from other alphabets are taken for "s" and "k" when case is ignored.
    let is_possible =
        has(&text.to_ascii_lowercase(), &ASSIGNED) || text.contains(['\u{17f}', '\u{212a}']);
    let text = replace(text, is_possible, &ASSIGNMENT, mask_assignment);
    text.chars()
        .filter(|&c| !(c.is_control() || is_bidi_control(c)) || matches!(c, '\n' | '\t'))
        .collect()
}

/// What anything that [`TOKEN`] matches has in it.
const TOKEN_STARTS: [&str; 15] = [
    "-----BEGIN",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xox",
    "xapp-",
    "AKIA",
    "ASIA",
    "AIza",
    "npm_",
    "eyJ",
];

/// What anything that [`ASSIGNMENT`] matches has in it, in small letters.
const ASSIGNED: [&str; 12] = [
    "passw",
    "parola",
    "ifre",
    "secret",
    "token",
    "bearer",
    "apikey",
    "api_key",
    "api-key",
    "accesskey",
    "access_key",
    "access-key",
];

fn replace<'t>(
    text: Cow<'t, str>,
    is_possible: bool,
    // Not the pattern itself: to pass that on it would have to be made ready.
    pattern: &LazyLock<Regex>,
    by: impl Replacer,
) -> Cow<'t, str> {
    if !is_possible {
        return text;
    }
    let new = match pattern.replace_all(&text, by) {
        Cow::Borrowed(_) => None,
        Cow::Owned(new) => Some(new),
    };
    new.map_or(text, Cow::Owned)
}

/// A word is long enough for a key from this length on, or from the other when
/// it begins like one: "sk-", and 16 more.
const LONG_WORD: usize = 26;
const LONG_KEY: usize = 19;

/// Masks long words that are credentials, decided by [`is_credential`].
fn mask_keys(text: Cow<'_, str>) -> Cow<'_, str> {
    let is_part = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    let mut masked = String::new();
    let mut done = 0;
    let mut start = 0;
    for word in text.as_bytes().split(|byte| !is_part(byte)) {
        let end = start + word.len();
        // Something can stand right before a key: "tokensk-..."
        let begins = |at: &usize| {
            matches!(&word[*at..], [b's' | b'p' | b'r', b'k', b'-' | b'_', ..])
                && word.len() - at >= LONG_KEY
        };
        let key = if word.len() >= LONG_WORD {
            Some(0)
        } else {
            (0..word.len()).find(begins)
        };
        if let Some(at) = key
            && is_credential(&text[start + at..end])
        {
            masked.push_str(&text[done..start + at]);
            masked.push_str(MASK);
            done = end;
        }
        start = end + 1;
    }
    if done == 0 {
        return text;
    }
    masked.push_str(&text[done..]);
    Cow::Owned(masked)
}

/// These reorder the text around them, so what is shown is not what is there.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn is_credential(word: &str) -> bool {
    let count = |test: fn(&u8) -> bool| word.bytes().filter(test).count();
    if count(u8::is_ascii_digit) == 0 {
        return false;
    }
    let has_key_prefix = ["sk-", "sk_", "pk-", "pk_", "rk-", "rk_"]
        .iter()
        .any(|prefix| word.contains(prefix));
    // Names, slugs, hashes and UUIDs do not mix digits with both letter cases.
    let is_mixed = count(u8::is_ascii_uppercase) > 0 && count(u8::is_ascii_lowercase) > 0;
    if is_mixed && word.len() >= if has_key_prefix { 20 } else { 32 } {
        return true;
    }
    // "sk-or-v1-" and others are followed by one long run, unlike "task-2026-12-01".
    if has_key_prefix && word.split(['-', '_']).any(|part| part.len() >= 16) {
        return true;
    }
    // Many services write their keys as "ab_" and a long run of letters and digits.
    word.split_once('_').is_some_and(|(prefix, run)| {
        let digits = run.bytes().filter(u8::is_ascii_digit).count();
        let is_random = run.len() >= 24 && digits >= 4 && run.len() - digits >= 4;
        let is_one_run = run.bytes().all(|byte| byte.is_ascii_alphanumeric());
        // Numbers of messages and calls, which are all over the output of tools.
        let is_id = ["msg", "toolu", "req", "call", "run", "resp", "evt"].contains(&prefix);
        is_random && is_one_run && !is_id
    })
}

fn mask_assignment(found: &Captures<'_>) -> String {
    let (key, sep, value) = (&found["key"], &found["sep"], &found["value"]);
    let is_assigned = sep.contains([':', '=']);
    let has_digit = value.contains(|c: char| c.is_ascii_digit());
    let is_secret = match key.to_lowercase().as_str() {
        "password" | "passwd" | "parola" | "şifre" | "sifre" => is_assigned,
        "bearer" => has_digit,
        // "token: string" is code; a real token practically always has a digit.
        _ => is_assigned && has_digit,
    };
    if is_secret {
        format!("{key}{sep}{MASK}")
    } else {
        found[0].to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use super::*;

    #[test]
    fn hides_credentials() {
        // Assembled here so that no scanner mistakes the test for a leak.
        let fake = "a1B2c3D4e5F6g7H8i9J0k1L2";
        for text in [
            format!("sk-ant-{fake}"),
            format!("ghp_{fake}"),
            format!("Bot tokenghp_{fake}"),
            format!("Bot tokenxoxb-1234567890-{fake}"),
            format!("App tokenxapp-1-A0-{fake}"),
            format!("keysk-proj-{fake}"),
            format!("here it is {fake}{fake}"),
            format!("sk-or-v1-{}", fake.to_lowercase()),
            format!("ok_{}", fake.to_lowercase()),
            format!("use this: ok_{} api key", fake.to_lowercase()),
            format!("keysk-or-v1-{}", fake.to_lowercase()),
            format!("API_KEY={fake}"),
            format!("Authorization: Bearer {fake}"),
            format!("\"token\": \"{fake}\""),
            format!("postgres://app:{fake}@db/main"),
            format!("şifre: {fake}"),
            format!("-----BEGIN PRIVATE KEY-----\n{fake}\n"),
        ] {
            let cleaned = clean(&text);
            assert!(
                !cleaned.to_lowercase().contains(&fake.to_lowercase()),
                "{text:?} became {cleaned:?}"
            );
            assert!(cleaned.contains(MASK));
        }
    }

    #[test]
    fn keeps_ordinary_text() {
        for text in [
            "token: string",
            "the password field is required",
            "370 bin token kullandı",
            "see https://example.com/a:b",
            "secret management",
            "task-notification-handler-for-sessions",
            "task-2026-12-01-plan-for-the-release",
            "7c1e09ab-1d2e-4f3a-8b4c-5d6e7f809a1b",
            "0a1b2c3d4e5f60718293a4b5c6d7e8f901234567",
            "RANLIB_aarch64_apple_darwin=/bin/true",
            "toolu_01a2b3c4d5e6f7a8b9c0d1e2",
            "crates_0a1b2c3d4e5f_60718293a4b5",
        ] {
            assert_eq!(clean(text), text);
        }
    }

    /// As [`clean`] was at first: every pattern on every text.
    fn clean_slowly(text: &str) -> String {
        static CANDIDATE: LazyLock<Regex> =
            LazyLock::new(|| pattern(r"(?:sk|pk|rk)[-_][A-Za-z0-9_-]{16,}|[A-Za-z0-9_-]{26,}"));
        let text = ESCAPE.replace_all(text, "");
        let text = TOKEN.replace_all(&text, MASK);
        let text = CANDIDATE.replace_all(&text, |found: &Captures<'_>| {
            let word = &found[0];
            let is_key = is_credential(word);
            if is_key {
                MASK.to_owned()
            } else {
                word.to_owned()
            }
        });
        let text = URL_PASSWORD.replace_all(&text, format!("${{head}}{MASK}@"));
        let text = ASSIGNMENT.replace_all(&text, mask_assignment);
        let is_kept =
            |c: &char| !(c.is_control() || is_bidi_control(*c)) || matches!(c, '\n' | '\t');
        text.chars().filter(is_kept).collect()
    }

    #[test]
    fn a_pattern_is_left_out_only_where_it_would_do_nothing() {
        let parts = [
            "sk-",
            "pk_",
            "rk-",
            "sk",
            "a1B2c3D4",
            "e5F6g7H8i9",
            "0123456789",
            "ABCDEFGH",
            "abcdefgh",
            "password",
            "PassWord",
            "pa\u{17f}\u{17f}word",
            "to\u{212a}en",
            "passwd",
            "Parola",
            "şifre",
            "ŞIFRE",
            "sifre",
            "secret",
            "Token",
            "api_key",
            "API-KEY",
            "apikey",
            "access key",
            "ACCESS_KEY",
            "Bearer",
            "=",
            ": ",
            " ",
            "\"",
            "'",
            "\n",
            "\t",
            ";",
            "://",
            "user",
            ":",
            "@",
            "/",
            ".",
            "-",
            "_",
            "ghp_",
            "gho_",
            "github_pat_",
            "glpat-",
            "xoxb-",
            "xapp-",
            "AKIA",
            "ASIA",
            "AIza",
            "npm_",
            "eyJ",
            "-----BEGIN PRIVATE KEY-----",
            "-----END PRIVATE KEY-----",
            "\x1b[31m",
            "\x1b",
            "\x07",
            "\u{202e}",
            "ğ",
            "登录",
            "toolu_",
            "msg_",
        ];
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = |limit: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % limit as u64).unwrap()
        };
        let mut masked = 0;
        for _ in 0..40_000 {
            let text: String = (0..=random(9))
                .map(|_| parts[random(parts.len())])
                .collect();
            let cleaned = clean(&text);
            assert_eq!(cleaned, clean_slowly(&text), "{text:?}");
            masked += usize::from(cleaned.contains(MASK));
        }
        assert!(masked > 2000, "only {masked} of them had something to hide");
    }

    #[test]
    fn drops_terminal_control_sequences() {
        assert_eq!(clean("\x1b[31mred\x1b[0m\x07\n\tend"), "red\n\tend");
        assert_eq!(clean("invoice\u{202e}gnp.exe"), "invoicegnp.exe");
    }
}
