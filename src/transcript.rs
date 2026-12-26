//! Turns transcript lines into the messages people and Claude wrote.
//!
//! The format is internal to Claude Code and changes between versions, so a
//! line that does not look as expected is passed over, never an error.

use serde::Deserialize;
use sonic_rs::LazyValue;

use crate::redact::clean;
use crate::text::excerpt;

/// Who a message comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Speaker {
    User,
    Claude,
    Tool,
    Summary,
}

impl Speaker {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Claude => "claude",
            Self::Tool => "tool",
            Self::Summary => "summary",
        }
    }
}

/// What to return besides the conversation itself.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Include {
    pub tools: bool,
    pub summaries: bool,
}

/// One message of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Message {
    pub id: String,
    pub time: String,
    pub cwd: Option<String>,
    pub speaker: Speaker,
    pub text: String,
}

/// What a transcript line can hold for us.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Entry {
    Message(Message),
    /// The session's name; one the user chose wins over a generated one.
    Title {
        text: String,
        is_custom: bool,
    },
}

/// The name of a session, as far as its transcript has been read.
#[derive(Debug, Default)]
pub(crate) struct Title {
    text: Option<String>,
    is_custom: bool,
}

impl Title {
    /// Takes over a newer name, unless the user chose the one it has.
    pub(crate) fn update(&mut self, text: String, is_custom: bool) {
        if is_custom || !self.is_custom {
            self.text = Some(text);
            self.is_custom = is_custom;
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_none()
    }

    /// The name in quotes, set off from what comes before it, or nothing.
    pub(crate) fn quoted(&self) -> String {
        self.text.as_deref().map_or_else(String::new, |text| {
            format!("  \"{}\"", excerpt(&clean(text), 0, 80))
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row<'a> {
    #[serde(rename = "type")]
    kind: String,
    uuid: Option<String>,
    timestamp: Option<String>,
    cwd: Option<String>,
    is_meta: Option<bool>,
    is_compact_summary: Option<bool>,
    is_sidechain: Option<bool>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    #[serde(borrow)]
    message: Option<LazyValue<'a>>,
    #[serde(borrow)]
    attachment: Option<LazyValue<'a>>,
}

#[derive(Deserialize)]
struct Body<'a> {
    #[serde(borrow)]
    content: LazyValue<'a>,
}

#[derive(Deserialize)]
struct Block<'a> {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    name: Option<String>,
    #[serde(borrow)]
    input: Option<LazyValue<'a>>,
    #[serde(borrow)]
    content: Option<LazyValue<'a>>,
}

/// A message typed while Claude was working is stored as an attachment.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Queued<'a> {
    #[serde(rename = "type")]
    kind: String,
    command_mode: Option<String>,
    is_meta: Option<bool>,
    #[serde(borrow)]
    prompt: Option<LazyValue<'a>>,
}

/// Reads one line of a transcript.
pub(crate) fn parse_line(line: &[u8], include: Include) -> Option<Entry> {
    let row: Row<'_> = sonic_rs::from_slice(line).ok()?;
    let title = |text: &Option<String>, is_custom| {
        let text = text.clone().filter(|text| !text.trim().is_empty())?;
        Some(Entry::Title { text, is_custom })
    };
    let (speaker, text) = match row.kind.as_str() {
        "custom-title" => return title(&row.custom_title, true),
        "ai-title" => return title(&row.ai_title, false),
        _ if row.is_meta == Some(true) || row.is_sidechain == Some(true) => return None,
        "user" if row.is_compact_summary == Some(true) => {
            let text = include
                .summaries
                .then(|| spoken_text(row.message.as_ref()?))?;
            (Speaker::Summary, text?)
        }
        "user" => user_message(row.message.as_ref()?, include)?,
        "assistant" => claude_message(row.message.as_ref()?, include)?,
        "attachment" => (Speaker::User, queued_text(row.attachment.as_ref()?)?),
        _ => return None,
    };
    Some(Entry::Message(Message {
        id: row.uuid?,
        time: row.timestamp.unwrap_or_default(),
        cwd: row.cwd,
        speaker,
        text,
    }))
}

fn user_message(message: &LazyValue<'_>, include: Include) -> Option<(Speaker, String)> {
    if let Some(text) = spoken_text(message).as_deref().and_then(typed_text) {
        return Some((Speaker::User, text));
    }
    Some((Speaker::Tool, include.tools.then(|| tool_text(message))??))
}

fn claude_message(message: &LazyValue<'_>, include: Include) -> Option<(Speaker, String)> {
    if let Some(text) = spoken_text(message) {
        return Some((Speaker::Claude, text));
    }
    Some((Speaker::Tool, include.tools.then(|| tool_text(message))??))
}

fn queued_text(attachment: &LazyValue<'_>) -> Option<String> {
    let queued: Queued<'_> = sonic_rs::from_str(attachment.as_raw_str()).ok()?;
    let is_typed = queued.kind == "queued_command"
        && queued.command_mode.as_deref() == Some("prompt")
        && queued.is_meta != Some(true);
    if !is_typed {
        return None;
    }
    typed_text(&plain_text(&queued.prompt?)?)
}

fn spoken_text(message: &LazyValue<'_>) -> Option<String> {
    let body: Body<'_> = sonic_rs::from_str(message.as_raw_str()).ok()?;
    plain_text(&body.content)
}

/// Joins the text of a value that is either a string or a list of blocks.
fn plain_text(content: &LazyValue<'_>) -> Option<String> {
    let raw = content.as_raw_str();
    let text = if raw.starts_with('"') {
        sonic_rs::from_str(raw).ok()?
    } else {
        let blocks: Vec<Block<'_>> = sonic_rs::from_str(raw).ok()?;
        let texts: Vec<String> = blocks
            .into_iter()
            .filter(|block| block.kind == "text")
            .filter_map(|block| block.text)
            .collect();
        texts.join("\n\n")
    };
    (!text.trim().is_empty()).then_some(text)
}

fn tool_text(message: &LazyValue<'_>) -> Option<String> {
    let body: Body<'_> = sonic_rs::from_str(message.as_raw_str()).ok()?;
    let blocks: Vec<Block<'_>> = sonic_rs::from_str(body.content.as_raw_str()).ok()?;
    let parts: Vec<String> = blocks
        .iter()
        .filter_map(|block| match block.kind.as_str() {
            "tool_use" => {
                let input = block.input.as_ref().map_or("", LazyValue::as_raw_str);
                Some(format!(
                    "{} {input}",
                    block.name.as_deref().unwrap_or("tool")
                ))
            }
            "tool_result" => plain_text(block.content.as_ref()?),
            _ => None,
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// Blocks that Claude Code adds to a user message on its own.
const INJECTED: [&str; 11] = [
    "system-reminder",
    "task-notification",
    "side-sessions-event",
    "ci-monitor-event",
    "agent-message",
    "cross-session-message",
    "command-message",
    "local-command-caveat",
    "local-command-stdout",
    "local-command-stderr",
    "tools-used-before-summary",
];

/// Keeps what the user typed, or returns `None` when they typed nothing.
fn typed_text(text: &str) -> Option<String> {
    if let Some(name) = tag_content(text, "command-name") {
        let arguments = tag_content(text, "command-args").unwrap_or_default();
        return Some(
            format!("{} {}", name.trim(), arguments.trim())
                .trim()
                .to_owned(),
        );
    }
    let mut text = text.to_owned();
    for tag in INJECTED {
        while let Some((start, end)) = tag_span(&text, tag) {
            text.replace_range(start..end, "");
        }
    }
    let text = text.trim();
    let is_typed = !text.is_empty() && !text.starts_with("[Request interrupted by user");
    is_typed.then(|| text.to_owned())
}

fn tag_content<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let start = text.find(&format!("<{tag}>"))? + tag.len() + 2;
    let end = text[start..].find(&format!("</{tag}>"))?;
    Some(&text[start..start + end])
}

/// Finds `<tag ...>...</tag ...>`; either end may carry attributes.
fn tag_span(text: &str, tag: &str) -> Option<(usize, usize)> {
    let open = format!("<{tag}");
    let start = text
        .match_indices(&open)
        .map(|(at, _)| at)
        .find(|at| text[at + open.len()..].starts_with(['>', ' ']))?;
    let close = start + text[start..].find(&format!("</{tag}"))?;
    let end = close + text[close..].find('>')? + 1;
    Some((start, end))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed setup should fail the test")]
mod tests {
    use super::*;

    const ALL: Include = Include {
        tools: true,
        summaries: true,
    };

    fn row(kind: &str, extra: &str, content: &str) -> String {
        format!(
            r#"{{"type":"{kind}","uuid":"u1","timestamp":"2026-12-01T10:00:00.000Z","cwd":"/w"{extra},"message":{{"role":"x","content":{content}}}}}"#
        )
    }

    fn parse(line: &str, include: Include) -> Option<(Speaker, String)> {
        match parse_line(line.as_bytes(), include)? {
            Entry::Message(message) => Some((message.speaker, message.text)),
            Entry::Title { .. } => None,
        }
    }

    #[test]
    fn reads_what_each_side_wrote() {
        let user = row("user", "", r#""merhaba \"dünya\"""#);
        assert_eq!(
            parse(&user, Include::default()),
            Some((Speaker::User, "merhaba \"dünya\"".into()))
        );
        let claude = row(
            "assistant",
            "",
            r#"[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"selam"}]"#,
        );
        assert_eq!(
            parse(&claude, Include::default()),
            Some((Speaker::Claude, "selam".into()))
        );
    }

    #[test]
    fn tools_and_summaries_are_opt_in() {
        let call = row(
            "assistant",
            "",
            r#"[{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]"#,
        );
        let result = row(
            "user",
            "",
            r#"[{"type":"tool_result","content":[{"type":"text","text":"a.rs"}]}]"#,
        );
        let summary = row("user", r#","isCompactSummary":true"#, r#""so far""#);
        for line in [&call, &result, &summary] {
            assert_eq!(parse(line, Include::default()), None);
        }
        assert_eq!(
            parse(&call, ALL),
            Some((Speaker::Tool, r#"Bash {"command":"ls"}"#.into()))
        );
        assert_eq!(parse(&result, ALL), Some((Speaker::Tool, "a.rs".into())));
        assert_eq!(
            parse(&summary, ALL),
            Some((Speaker::Summary, "so far".into()))
        );
    }

    #[test]
    fn leaves_out_what_the_user_did_not_type() {
        let meta = row("user", r#","isMeta":true"#, r#""injected""#);
        let side = row("user", r#","isSidechain":true"#, r#""subagent""#);
        let notice = row(
            "user",
            "",
            r#""<task-notification>\ndone</task-notification>""#,
        );
        for line in [&meta, &side, &notice] {
            assert_eq!(parse(line, ALL), None);
        }
        let mixed = row(
            "user",
            "",
            r#""<system-reminder id=\"a\">x</system-reminder id=\"a\"> asıl soru""#,
        );
        assert_eq!(
            parse(&mixed, ALL),
            Some((Speaker::User, "asıl soru".into()))
        );
    }

    #[test]
    fn an_unclosed_tag_the_user_typed_is_kept() {
        let typed = row("user", "", r#""what is <system-reminder> for?""#);
        assert_eq!(
            parse(&typed, ALL),
            Some((Speaker::User, "what is <system-reminder> for?".into()))
        );
    }

    #[test]
    fn slash_commands_read_as_typed() {
        let line = row(
            "user",
            "",
            r#""<command-message>x</command-message>\n<command-name>/ship</command-name>\n<command-args>now</command-args>""#,
        );
        assert_eq!(parse(&line, ALL), Some((Speaker::User, "/ship now".into())));
    }

    #[test]
    fn includes_messages_typed_while_claude_worked() {
        let queued = |mode: &str| {
            format!(
                r#"{{"type":"attachment","uuid":"u2","timestamp":"t","attachment":{{"type":"queued_command","commandMode":"{mode}","prompt":"bir de şu"}}}}"#
            )
        };
        assert_eq!(
            parse(&queued("prompt"), Include::default()),
            Some((Speaker::User, "bir de şu".into()))
        );
        assert_eq!(parse(&queued("task-notification"), ALL), None);
    }

    #[test]
    fn unknown_or_broken_lines_are_passed_over() {
        for line in [
            "",
            "{",
            "[]",
            "null",
            r#"{"type":"new-kind"}"#,
            r#"{"type":"user"}"#,
            r#"{"type":"user","uuid":"u","message":{"content":42}}"#,
        ] {
            assert_eq!(parse_line(line.as_bytes(), ALL), None, "{line}");
        }
    }
}
