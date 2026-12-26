//! Small text helpers shared by the commands.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// The local time zone. Nearly every system but Windows has its rules in this
/// file. To find out its name as well would take many times as long.
static LOCAL: LazyLock<TimeZone> = LazyLock::new(|| {
    let rules = match std::env::var_os("TZ") {
        Some(_) => None,
        None => fs::read("/etc/localtime").ok(),
    };
    let zone = rules.and_then(|rules| TimeZone::tzif("Local", &rules).ok());
    zone.unwrap_or_else(TimeZone::system)
});

pub(crate) fn time_zone() -> TimeZone {
    LOCAL.clone()
}

/// Finds out the local time zone, which is remembered from then on.
pub(crate) fn prepare() {
    LazyLock::force(&LOCAL);
}

/// Formats a time in the local time zone, to the minute.
pub(crate) fn local_time(time: Option<Timestamp>) -> String {
    time.map_or_else(
        || "unknown time".to_owned(),
        |time| {
            time.to_zoned_datetime(time_zone())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}

/// Says how long ago something was: "5 min ago", "7.5 h ago", "3 days ago".
pub(crate) fn age(time: Timestamp, now: Timestamp) -> String {
    let minutes = (now.as_second() - time.as_second()).max(0) / 60;
    match minutes {
        ..60 => format!("{minutes} min ago"),
        60..2880 => format!("{}.{} h ago", minutes / 60, minutes % 60 / 6),
        _ => format!("{} days ago", minutes / 1440),
    }
}

/// Shortens a path inside the home folder to `~/...`.
pub(crate) fn home_relative(path: &str) -> String {
    let home = std::env::home_dir();
    match home.and_then(|home| Path::new(path).strip_prefix(home).ok().map(Path::to_owned)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.to_owned(),
    }
}

/// Cuts text to at most `limit` characters and says how much is missing.
pub(crate) fn truncate(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        None => text.to_owned(),
        Some((end, _)) => {
            let missing = text[end..].chars().count();
            format!(
                "{}… ({missing} more characters, --full shows them)",
                &text[..end]
            )
        }
    }
}

/// Returns up to `radius` characters on both sides of a byte offset, on one line.
pub(crate) fn excerpt(text: &str, at: usize, radius: usize) -> String {
    stretch(text, at, radius, radius)
}

/// Returns up to `length` characters on one line. A byte offset is in their
/// middle, unless it is so close to the start or the end that there are more
/// characters on its other side.
pub(crate) fn surroundings(text: &str, at: usize, length: usize) -> String {
    let after = text[at..].chars().count();
    let before = text[..at].chars().count();
    let before = before.min((length / 2).max(length.saturating_sub(after)));
    stretch(text, at, before, length - before)
}

/// Returns so many characters before a byte offset and after it, on one line.
fn stretch(text: &str, at: usize, before: usize, after: usize) -> String {
    let start = text[..at]
        .char_indices()
        .rev()
        .take(before)
        .last()
        .map_or(at, |(index, _)| index);
    let end = text[at..]
        .char_indices()
        .nth(after)
        .map_or(text.len(), |(index, _)| at + index);
    let line = text[start..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let before = if start > 0 { "…" } else { "" };
    let after = if end < text.len() { "…" } else { "" };
    format!("{before}{line}{after}")
}

/// The part of an id used in references.
pub(crate) fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

/// Writes a number with the right form of its noun.
pub(crate) fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Writes a file size.
#[expect(clippy::cast_precision_loss, reason = "shown with one decimal")]
pub(crate) fn size(bytes: u64) -> String {
    match bytes {
        1_000_000_000.. => format!("{:.1} GB", bytes as f64 / 1e9),
        1_000_000.. => format!("{:.0} MB", bytes as f64 / 1e6),
        _ => format!("{:.0} KB", bytes as f64 / 1e3),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use super::*;

    #[test]
    fn an_age_can_be_compared_with_a_number_of_hours() {
        let now = Timestamp::from_second(1_000_000_000).unwrap();
        let ago = |minutes: i64| {
            age(
                Timestamp::from_second(1_000_000_000 - 60 * minutes).unwrap(),
                now,
            )
        };
        assert_eq!([ago(0), ago(59)], ["0 min ago", "59 min ago"]);
        assert_eq!([ago(60), ago(12 * 60 + 30)], ["1.0 h ago", "12.5 h ago"]);
        assert_eq!(
            [ago(48 * 60 - 1), ago(48 * 60)],
            ["47.9 h ago", "2 days ago"]
        );
        // Clocks can be a little apart.
        assert_eq!(ago(-3), "0 min ago");
    }

    #[test]
    fn excerpt_never_splits_a_character() {
        let text = "ğüşiöç ".repeat(50);
        for (at, _) in text.char_indices() {
            assert!(excerpt(&text, at, 7).chars().count() <= 16);
        }
        assert_eq!(excerpt("one\n  two", 0, 100), "one two");
    }

    #[test]
    fn surroundings_are_as_long_as_the_text_allows() {
        let text = "0123456789";
        assert_eq!(surroundings(text, 5, 4), "…3456…");
        assert_eq!(surroundings(text, 1, 6), "012345…");
        assert_eq!(surroundings(text, 9, 6), "…456789");
        assert_eq!(surroundings(text, 10, 3), "…789");
        assert_eq!(surroundings(text, 5, 10), text);
        assert_eq!(surroundings(text, 5, 100), text);
        assert_eq!(surroundings("şğüşiö", "şğü".len(), 2), "…üş…");
        assert_eq!(surroundings("", 0, 5), "");
    }

    #[test]
    fn truncate_reports_what_is_missing() {
        assert_eq!(truncate("şşş", 3), "şşş");
        assert_eq!(
            truncate("şşşab", 3),
            "şşş… (2 more characters, --full shows them)"
        );
    }
}
