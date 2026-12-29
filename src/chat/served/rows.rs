//! Messages as rows of a page, for tests that have them read already.

use alfonso_core::wire::transcript::{Message, Part, ReplyMethod, Role};
use serde_json::{Value, json};

/// A value without the members that are absent.
fn present(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let map = map.into_iter().filter(|(_, value)| !value.is_null());
            map.map(|(name, value)| (name, present(value))).collect()
        }
        other => other,
    }
}

fn part(part: &Part, at: usize) -> Value {
    let mut value = match part {
        Part::Text(text) => json!({"type": "text", "text": text}),
        Part::ClosingOnly => json!({"type": "text", "text": "", "closingRemoved": true}),
        Part::Reasoning { text, part_key } => {
            json!({"type": "reasoning", "text": text, "partKey": part_key})
        }
        Part::Injected { text, host_code } => json!({
            "type": "injected", "text": text, "hostCode": host_code,
            "host": host_code.is_some().then_some(true),
        }),
        Part::HostNote(note) => {
            json!({"type": "injected", "host": true, "hostCode": note.code(), "text": note.words(sentences::Language::English)})
        }
        Part::Tool {
            tool,
            arguments,
            content,
            // A list never has a call's files. Only an exact read has them.
            media: _,
            arguments_truncated,
            output_bytes,
            status,
            is_error,
            started_at_ms,
            finished_at_ms,
            unanswered,
            call_key,
            call_id,
            schema_pin,
            input,
            input_truncated_fields,
            part_key,
            provider_executed,
        } => {
            json!({
                "type": "tool", "tool": tool, "arguments": arguments, "content": content,
                "argumentsTruncated": arguments_truncated, "outputBytes": output_bytes,
                "status": status, "isError": is_error, "startedAtMs": started_at_ms,
                "finishedAtMs": finished_at_ms, "unanswered": unanswered, "callKey": call_key,
                "callId": call_id, "schemaPin": schema_pin, "input": input,
                "inputTruncatedFields": (!input_truncated_fields.is_empty())
                    .then_some(input_truncated_fields),
                "partKey": part_key,
                "providerExecuted": provider_executed.then_some(true),
            })
        }
        Part::File {
            name,
            mime,
            bytes,
            sha256,
            width,
            height,
            video,
        } => json!({
            "type": "file", "filename": name, "mime": mime, "byteCount": bytes,
            "sha256": sha256, "width": width, "height": height, "video": video,
        }),
        Part::Message(said) => {
            let mut value = json!(said);
            value["type"] = "message".into();
            value
        }
        Part::Unreadable => json!({"type": "unreadable"}),
        Part::Other(kind) => json!({"type": kind}),
    };
    value["partIndex"] = at.into();
    present(value)
}

fn role(role: &Role) -> &str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
        Role::Other(other) => other,
    }
}

fn method(method: ReplyMethod) -> Option<ReplyMethod> {
    (method != ReplyMethod::Unknown).then_some(method)
}

/// The rows of a page with these messages.
pub(crate) fn rows(messages: &[Message]) -> Vec<Value> {
    messages.iter().map(row).collect()
}

fn row(message: &Message) -> Value {
    let parts = message.parts.iter().enumerate();
    let mut parts: Vec<Value> = parts.map(|(at, own)| part(own, at)).collect();
    for (value, order) in parts.iter_mut().zip(&message.orders) {
        if let Some(order) = order {
            value["order"] = (*order).into();
        }
    }
    let frames = message.host_frames.iter().map(|frame| {
        if parts[frame.part]["partKey"].is_null() {
            parts[frame.part]["partKey"] = frame.part.to_string().into();
        }
        json!({"partKey": parts[frame.part]["partKey"], "code": frame.code})
    });
    let frames: Vec<Value> = frames.collect();
    let mut value = json!({
        "messageId": message.message_id, "ordinal": message.ordinal, "role": role(&message.role),
        "replyMethod": method(message.reply_method), "parts": parts,
        "hostFrames": (!frames.is_empty()).then_some(frames), "richUi": message.rich_ui,
        "createdAtMs": message.created_at_ms, "clientMessageId": message.client_message_id,
        "error": message.error, "modelFallback": message.model_fallback,
        "runnerEntry": message.runner_entry,
    });
    let Value::Object(marks) = json!(message.marks) else {
        unreachable!("the marks are members");
    };
    for (name, mark) in marks {
        value[name] = mark;
    }
    present(value)
}
