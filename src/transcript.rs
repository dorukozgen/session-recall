//! Turns transcript lines into the messages people and Claude wrote.
//!
//! The format is internal to Claude Code and changes between versions, so a
//! line that does not look as expected is passed over, never an error.

use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

use memchr::memmem;
use serde::Deserialize;
use serde::de::{Deserializer, SeqAccess, Visitor};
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
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
    uuid: Option<String>,
    timestamp: Option<String>,
    cwd: Option<String>,
    is_meta: Option<bool>,
    is_compact_summary: Option<bool>,
    is_sidechain: Option<bool>,
    is_api_error_message: Option<bool>,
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
    content: Content<'a>,
    #[serde(borrow)]
    model: Option<Cow<'a, str>>,
    #[serde(borrow)]
    stop_reason: Option<Cow<'a, str>>,
}

/// What a message or a tool result says: a string, or a list of blocks.
enum Content<'a> {
    Text(String),
    Blocks(Vec<Block<'a>>),
}

#[derive(Deserialize)]
struct Block<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
    text: Option<String>,
    name: Option<String>,
    // These can be long and are only read when they are asked for.
    #[serde(borrow)]
    input: Option<LazyValue<'a>>,
    #[serde(borrow)]
    content: Option<LazyValue<'a>>,
}

impl<'de: 'a, 'a> Deserialize<'de> for Content<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StringOrBlocks<'a>(PhantomData<&'a ()>);

        impl<'de: 'a, 'a> Visitor<'de> for StringOrBlocks<'a> {
            type Value = Content<'a>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a string or a list of blocks")
            }

            fn visit_str<E>(self, text: &str) -> Result<Self::Value, E> {
                Ok(Content::Text(text.to_owned()))
            }

            fn visit_string<E>(self, text: String) -> Result<Self::Value, E> {
                Ok(Content::Text(text))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Self::Value, A::Error> {
                let mut blocks = Vec::new();
                while let Some(block) = list.next_element()? {
                    blocks.push(block);
                }
                Ok(Content::Blocks(blocks))
            }
        }

        deserializer.deserialize_any(StringOrBlocks(PhantomData))
    }
}

impl Content<'_> {
    /// The text, or `None` when there is nothing but white space.
    fn into_text(self) -> Option<String> {
        let text = match self {
            Self::Text(text) => text,
            Self::Blocks(blocks) => {
                let texts = blocks.into_iter().filter(|block| block.kind == "text");
                let texts: Vec<String> = texts.filter_map(|block| block.text).collect();
                texts.join("\n\n")
            }
        };
        (!text.trim().is_empty()).then_some(text)
    }

    /// The tool calls and tool results.
    fn tool_text(&self) -> Option<String> {
        let Self::Blocks(blocks) = self else {
            return None;
        };
        let parts: Vec<String> = blocks.iter().filter_map(Block::tool_text).collect();
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    fn has_text(&self) -> bool {
        let is_text = |text: &str| !text.trim().is_empty();
        match self {
            Self::Text(text) => is_text(text),
            Self::Blocks(blocks) => blocks
                .iter()
                .any(|block| block.kind == "text" && block.text.as_deref().is_some_and(is_text)),
        }
    }
}

impl Block<'_> {
    fn tool_text(&self) -> Option<String> {
        match self.kind.as_ref() {
            "tool_use" => {
                let name = self.name.as_deref().unwrap_or("tool");
                let input = self.input.as_ref().map_or("", LazyValue::as_raw_str);
                Some(format!("{name} {input}"))
            }
            "tool_result" => {
                let content = self.content.as_ref()?.as_raw_str();
                sonic_rs::from_str::<Content<'_>>(content).ok()?.into_text()
            }
            _ => None,
        }
    }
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
    prompt: Option<Content<'a>>,
}

/// What a line with a title has in it.
pub(crate) const TITLE: &[u8] = b"-title\"";

/// Tells cheaply which lines can hold a title. They are short.
pub(crate) fn may_hold_title(line: &[u8]) -> bool {
    memmem::find(&line[..line.len().min(4096)], TITLE).is_some()
}

/// When and where something happened in a session.
pub(crate) struct Activity {
    pub time: String,
    pub cwd: Option<String>,
    /// Whether Claude had completed its answer with this. Unknown for what is
    /// neither asked nor answered, such as `/exit`, and when it was not wanted.
    pub is_answered: Option<bool>,
}

/// Reads when something was said or a tool was at work, but not what it was.
/// Whether it is an answer takes the most time, so it is only found out when
/// it is wanted.
pub(crate) fn parse_activity(line: &[u8], wants_answered: bool) -> Option<Activity> {
    let row: Row<'_> = sonic_rs::from_slice(line).ok()?;
    let is_talk = matches!(row.kind.as_ref(), "user" | "assistant");
    if !is_talk || row.is_meta == Some(true) || row.is_sidechain == Some(true) {
        return None;
    }
    Some(Activity {
        is_answered: wants_answered.then(|| is_answered(&row)).flatten(),
        time: row.timestamp?,
        cwd: row.cwd,
    })
}

fn is_answered(row: &Row<'_>) -> Option<bool> {
    let Body {
        content,
        model,
        stop_reason,
    } = body_of(row.message.as_ref()?)?;
    let has_tool = content.tool_text().is_some();
    if row.kind == "assistant" {
        if model.as_deref() == Some(NO_MODEL) {
            // An error or a limit cut it off. The rest are notes without a meaning.
            return row
                .is_api_error_message
                .filter(|&is_error| is_error)
                .map(|_| false);
        }
        // Older versions of Claude Code leave out why it stopped.
        return Some(match stop_reason.as_deref() {
            Some(reason) => reason != "tool_use" && !has_tool,
            None => !has_tool && content.has_text(),
        });
    }
    if has_tool {
        return Some(false);
    }
    let text = content.into_text()?;
    // Commands are typed as well, but most of them do not ask Claude anything.
    let is_command = ["<command-", "<local-command-", "<bash-"]
        .iter()
        .any(|tag| text.trim_start().starts_with(tag));
    let is_question = !is_command && row.is_compact_summary != Some(true);
    is_question.then_some(false)
}

/// Reads one line of a transcript.
pub(crate) fn parse_line(line: &[u8], include: Include) -> Option<Entry> {
    let row: Row<'_> = sonic_rs::from_slice(line).ok()?;
    let title = |text: &Option<String>, is_custom| {
        let text = text.clone().filter(|text| !text.trim().is_empty())?;
        Some(Entry::Title { text, is_custom })
    };
    let (speaker, text) = match row.kind.as_ref() {
        "custom-title" => return title(&row.custom_title, true),
        "ai-title" => return title(&row.ai_title, false),
        _ if row.is_meta == Some(true) || row.is_sidechain == Some(true) => return None,
        "user" if row.is_compact_summary == Some(true) => {
            if !include.summaries {
                return None;
            }
            let summary = body_of(row.message.as_ref()?)?.content;
            (Speaker::Summary, summary.into_text()?)
        }
        "user" | "assistant" => {
            let Body { content, model, .. } = body_of(row.message.as_ref()?)?;
            if model.as_deref() == Some(NO_MODEL) {
                let notice = content.into_text().filter(|_| include.tools);
                (Speaker::Tool, notice?)
            } else {
                said(content, row.kind == "user", include)?
            }
        }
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

/// The model of what Claude Code says in Claude's place, such as "API Error".
const NO_MODEL: &str = "<synthetic>";

fn body_of<'a>(message: &'a LazyValue<'_>) -> Option<Body<'a>> {
    sonic_rs::from_str(message.as_raw_str()).ok()
}

/// Reads what someone said, or else what a tool was told or answered.
fn said(content: Content<'_>, is_user: bool, include: Include) -> Option<(Speaker, String)> {
    // Taken first, because the text takes the content apart.
    let tool_text = if include.tools && (is_user || !content.has_text()) {
        content.tool_text()
    } else {
        None
    };
    let text = content.into_text();
    let (speaker, text) = if is_user {
        (Speaker::User, text.as_deref().and_then(typed_text))
    } else {
        (Speaker::Claude, text)
    };
    match text {
        Some(text) => Some((speaker, text)),
        None => Some((Speaker::Tool, tool_text?)),
    }
}

fn queued_text(attachment: &LazyValue<'_>) -> Option<String> {
    let queued: Queued<'_> = sonic_rs::from_str(attachment.as_raw_str()).ok()?;
    let is_typed = queued.kind == "queued_command"
        && queued.command_mode.as_deref() == Some("prompt")
        && queued.is_meta != Some(true);
    if !is_typed {
        return None;
    }
    typed_text(&queued.prompt?.into_text()?)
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
pub(crate) fn typed_text(text: &str) -> Option<String> {
    if let Some(name) = tag_content(text, "command-name") {
        let arguments = tag_content(text, "command-args").unwrap_or_default();
        return Some(
            format!("{} {}", name.trim(), arguments.trim())
                .trim()
                .to_owned(),
        );
    }
    let text = without_injected(text);
    let text = text.trim();
    let is_typed = !text.is_empty() && !text.starts_with("[Request interrupted by user");
    is_typed.then(|| text.to_owned())
}

fn tag_content<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let start = text.find(&format!("<{tag}>"))? + tag.len() + 2;
    let end = text[start..].find(&format!("</{tag}>"))?;
    Some(&text[start..start + end])
}

/// Takes out the blocks that Claude Code added, in one pass.
fn without_injected(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    // Once a block does not end, no later one of its kind does.
    let mut endless = [false; INJECTED.len()];
    while let Some(at) = rest.find('<') {
        let (before, block) = rest.split_at(at);
        kept.push_str(before);
        let mut tags = INJECTED.iter().zip(&mut endless);
        let end = tags.find_map(|(tag, is_endless)| {
            if *is_endless || !begins_block(block, tag) {
                return None;
            }
            let end = block_end(block, tag);
            *is_endless = end.is_none();
            end
        });
        if end.is_none() {
            kept.push('<');
        }
        rest = &block[end.unwrap_or(1)..];
    }
    kept.push_str(rest);
    kept
}

/// Tells whether text begins with `<tag>` or `<tag ...>`.
fn begins_block(text: &str, tag: &str) -> bool {
    let after = text[1..].strip_prefix(tag);
    after.is_some_and(|after| after.starts_with(['>', ' ']))
}

/// Finds where a block ends, whose closing tag may carry attributes as well.
fn block_end(block: &str, tag: &str) -> Option<usize> {
    let close = block.find(&format!("</{tag}"))?;
    Some(close + block[close..].find('>')? + 1)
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
    fn injected_blocks_are_taken_out_however_many_there_are() {
        let block = "<system-reminder>not typed</system-reminder>";
        let typed = |text: &str| typed_text(text).unwrap_or_default();
        assert_eq!(
            typed(&format!("a {block}b <b> 1 < 2{block}")),
            "a b <b> 1 < 2"
        );
        assert_eq!(
            typed("<agent-message from=\"x\">no</agent-message id=\"1\"> yes"),
            "yes"
        );
        assert_eq!(
            typed("<system-reminder>it never ends"),
            "<system-reminder>it never ends"
        );
        assert_eq!(
            typed("<system-reminders>typed</system-reminders>").len(),
            42
        );
        // Megabytes of them have to take no time worth mentioning.
        assert_eq!(typed(&format!("{}end", block.repeat(100_000))), "end");
        assert!(typed(&"<system-reminder>".repeat(200_000)).starts_with('<'));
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
    fn what_claude_code_says_in_place_of_claude_counts_as_a_tool() {
        let line = r#"{"type":"assistant","uuid":"u1","message":{"model":"<synthetic>","content":[{"type":"text","text":"API Error: Connection dropped"}]}}"#;
        assert_eq!(parse(line, Include::default()), None);
        let expected = (Speaker::Tool, "API Error: Connection dropped".into());
        assert_eq!(parse(line, ALL), Some(expected));
        let claude = line.replace("<synthetic>", "claude-opus-5");
        let expected = (Speaker::Claude, "API Error: Connection dropped".into());
        assert_eq!(parse(&claude, Include::default()), Some(expected));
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
