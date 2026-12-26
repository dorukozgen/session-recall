//! Hides what looks like a credential, and anything a terminal would act on.

use std::borrow::Cow;
use std::sync::LazyLock;
use std::thread;

use regex::{Captures, Regex};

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

/// Text that could be a credential, decided by [`is_credential`].
static CANDIDATE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?:sk|pk|rk)[-_][A-Za-z0-9_-]{16,}|[A-Za-z0-9_-]{26,}"));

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

/// Begins to compile the patterns, which takes longer than using them.
pub(crate) fn prepare() {
    for pattern in [&TOKEN, &ASSIGNMENT, &URL_PASSWORD, &ESCAPE, &CANDIDATE] {
        thread::spawn(|| LazyLock::force(pattern));
    }
}

/// Makes transcript text safe to print.
pub(crate) fn clean(text: &str) -> String {
    let text = ESCAPE.replace_all(text, "");
    let text = TOKEN.replace_all(&text, MASK);
    let text = CANDIDATE.replace_all(&text, |found: &Captures<'_>| {
        let word = &found[0];
        if is_credential(word) {
            MASK.to_owned()
        } else {
            word.to_owned()
        }
    });
    let text = URL_PASSWORD.replace_all(&text, format!("${{head}}{MASK}@"));
    let text: Cow<'_, str> = ASSIGNMENT.replace_all(&text, mask_assignment);
    text.chars()
        .filter(|&c| !(c.is_control() || is_bidi_control(c)) || matches!(c, '\n' | '\t'))
        .collect()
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

    #[test]
    fn drops_terminal_control_sequences() {
        assert_eq!(clean("\x1b[31mred\x1b[0m\x07\n\tend"), "red\n\tend");
        assert_eq!(clean("invoice\u{202e}gnp.exe"), "invoicegnp.exe");
    }
}
