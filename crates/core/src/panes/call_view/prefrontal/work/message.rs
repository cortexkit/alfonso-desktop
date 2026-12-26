use super::*;
use crate::panes::{
    call_dialog::{CallId, raw},
    call_view::{Body, HintStyle, choose},
};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Message<'a> {
    number: u64,
    role: &'a str,
    start: u64,
    end: u64,
    total: u64,
    parts: Vec<MessagePart<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
enum MessagePart<'a> {
    Text(&'a str),
    Literal(&'a str),
    Tool {
        name: &'a str,
        input: &'a str,
        output: &'a str,
        shortened: bool,
    },
}

pub(super) fn parse(text: &str) -> Option<Message<'_>> {
    let (header, body) = text.split_once('\n')?;
    let (number, rest) = header.strip_prefix('[')?.split_once("] ")?;
    let (role, range) = rest.split_once(" · characters ")?;
    if !token(role) {
        return None;
    }
    let (start, rest) = range.split_once('-')?;
    let (end, total) = rest.trim_end_matches('\r').split_once(" of ")?;
    let (number, start, end, total) = (
        number.parse().ok()?,
        start.parse().ok()?,
        end.parse().ok()?,
        total.parse().ok()?,
    );
    if start > end || end > total {
        return None;
    }

    let mut parts = Vec::new();
    let mut offset = 0;
    let mut chunk = 0;
    for line in body.split_inclusive('\n') {
        if marker(line.trim_end_matches(['\r', '\n'])).is_some() && offset > chunk {
            // The newline before a new tool separates parts; keep the rest of the text as sent.
            let part = &body[chunk..offset - 1];
            parts.extend(parse_part(part, role, false));
            chunk = offset;
        }
        offset += line.len();
    }
    parts.extend(parse_part(&body[chunk..], role, end < total));
    Some(Message {
        number,
        role,
        start,
        end,
        total,
        parts,
    })
}

fn token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c))
}

fn marker(line: &str) -> Option<&str> {
    line.strip_prefix("T: ").filter(|name| token(name))
}

fn parse_part<'a>(part: &'a str, role: &str, shortened: bool) -> Option<MessagePart<'a>> {
    if part.trim().is_empty() {
        return None;
    }
    let (line, rest) = part.split_once('\n').unwrap_or((part, ""));
    let Some(name) = marker(line.trim_end_matches('\r')) else {
        return Some(MessagePart::Text(part));
    };
    let answer = |text: &'a str| {
        text.strip_prefix("output: ")
            .or_else(|| (text == "output:").then_some(""))
    };
    if role == "tool"
        && name == "result"
        && let Some(text) = answer(rest)
    {
        return Some(MessagePart::Literal(text));
    }
    if let Some((request, result)) = rest.split_once('\n')
        && let Some(input) = request.strip_prefix("input: ")
        && serde_json::from_str::<Value>(input).is_ok()
        && let Some(output) = answer(result)
    {
        return Some(MessagePart::Tool {
            name,
            input,
            output,
            shortened,
        });
    }
    Some(MessagePart::Literal(part))
}

impl Message<'_> {
    pub(super) fn append(self, parts: &mut Vec<Part>, outer: &Call<'_>) {
        let mut header = format!("Message {} · {}", self.number, self.role);
        if self.start != 0 || self.end != self.total {
            header.push_str(&format!(
                " · characters {}–{} of {}",
                self.start, self.end, self.total
            ));
        }
        parts.push(Part::Hint {
            text: header,
            style: HintStyle::Quiet,
        });
        for part in self.parts {
            match part {
                MessagePart::Text(text) => parts.push(Part::words(text)),
                MessagePart::Literal(text) => card(parts, text, Format::Literal),
                MessagePart::Tool {
                    name,
                    input,
                    output: text,
                    shortened,
                } => {
                    if let Some(view) = adapted(outer, name, input, text, shortened) {
                        if let Some(head) = view.head {
                            parts.push(caption(
                                &head.title,
                                head.beside.into_iter().collect(),
                                None,
                            ));
                            parts.extend(head.outcome.map(Part::Outcome));
                        }
                        parts.extend(view.parts);
                    } else {
                        parts.push(caption(name, Vec::new(), Some(input.into())));
                        card(parts, input, Format::Json);
                        card(parts, text, Format::Literal);
                    }
                }
            }
        }
    }
}

fn card(parts: &mut Vec<Part>, text: &str, format: Format) {
    if !text.trim().is_empty() {
        parts.push(Part::Output {
            text: text.into(),
            fold: Fold::OUTPUT,
            format,
        });
    }
}

fn adapted(
    outer: &Call<'_>,
    name: &str,
    input: &str,
    output: &str,
    shortened: bool,
) -> Option<View> {
    let part = serde_json::from_value(serde_json::json!({
        "type": "tool", "tool": name, "arguments": input, "content": output,
    }))
    .ok()?;
    let mut raw = raw(
        &CallId {
            message: String::new(),
            part: 0,
        },
        &part,
        None,
    )?;
    raw.output.shortened = shortened;
    // The transcript carries only the call's text, not its provider's page or records.
    match choose(
        &Call {
            part: &part,
            raw: &raw,
            author: None,
            record: None,
            detail: None,
            runs: false,
            now: outer.now,
            zone: outer.zone,
            // The reply already holds this call whole, as it was written.
            reading_whole: false,
            counted: false,
            page_reading: false,
            name_of: outer.name_of,
        },
        || None,
    ) {
        Body::Built(view) if view.head.is_some() => Some(view),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
