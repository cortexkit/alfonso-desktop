//! The system prompt and tool definitions an Alfonso's model is given before
//! the conversation, for the context parts window (`session.request_context`
//! on Occipital, samples `phone-reader-request-context-v1`).
//!
//! The runner that hosts the session keeps the plan in force on it: the
//! system text, and the tools in the order the model is offered them, each
//! with its input schema and the module that provides it. Occipital relays
//! that view for the sessions a runner hosts. It is the request as the plan
//! built it, not a copy of one sent to a provider: a login plugin or gateway
//! may rename tools or add text when the request goes out, which
//! `asPlanned: true` says and the window repeats.
//!
//! A member the reply leaves out is unknown, never zero or empty: a runner
//! that doesn't keep the byte range of each module's part of the system text
//! has its text shown whole, and one that doesn't record when the plan was
//! applied shows no time.

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::CallError;

use super::conn::Conn;
use super::{Op, call_options, out_of_reach};
use crate::context_parts::{Block, Body, Entry, EntryBody, Part, Row, Tokens, Tool};

/// The plan in force on a session, as `session.request_context` answers.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// The plan generation in force.
    pub generation: u64,
    pub system: System,
    /// In the order the model is offered them.
    pub tools: Vec<PlannedTool>,
    /// The newest request made under this plan, when the runner saw one.
    pub newest_step: Option<NewestStep>,
    /// A newer generation accepted but not yet in force.
    pub pending: Option<Pending>,
    /// When the plan was applied, when the runner recorded it.
    pub applied_at_ms: Option<i64>,
    /// The view is the plan as built, which the request may differ from on
    /// its way out. Absent when the reader doesn't say.
    pub as_planned: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct System {
    /// The system text exactly as planned.
    pub text: String,
    /// The UTF-8 byte range of each module's part of `text`, when the
    /// runner keeps them; Thalamus's runner doesn't.
    pub items: Option<Vec<SystemItem>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SystemItem {
    pub provider: String,
    /// The preset the module chose, such as `head` or `worker`, when it says.
    pub preset: Option<String>,
    pub start: usize,
    /// Exclusive.
    pub end: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlannedTool {
    pub name: String,
    /// Absent when the provider gave none.
    pub description: Option<String>,
    /// With its keys sorted, which is the order the model is offered them.
    pub input_schema: Value,
    /// The module that provides it, when the runner can vouch for it.
    pub provider: Option<String>,
    pub tokens: Option<Estimate>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Estimate {
    pub count: u64,
    /// `false` for an estimate, as every runner gives today.
    pub exact: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewestStep {
    pub at_ms: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Pending {
    pub generation: u64,
    /// Each text the model was told about the newer plan, exactly and in the
    /// order it got them. Absent where the runner tells the model nothing of
    /// a pending plan, as Broca doesn't.
    pub notes: Option<Vec<String>>,
}

/// Why the view can't be shown, in words for the person. A runner that
/// can't vouch yet for which module serves each tool serves the view only
/// from the session's next applied plan, which can be hours away, so the
/// window reads again when it is next opened, never on a timer.
pub fn refused(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => match refusal.code.as_str() {
            "no_plan" => "This Fonso has no plan in force yet.".into(),
            "context_not_ready" => {
                "Not available yet: it shows after the chat\u{2019}s next plan change.".into()
            }
            "unsupported" => "This chat\u{2019}s runner doesn\u{2019}t offer its system \
                              prompt and tools."
                .into(),
            "too_large" => concat!(
                "This plan is larger than ",
                crate::module_name!(OCCIPITAL),
                " can send."
            )
            .into(),
            _ => super::read_refusal(
                "occipital",
                "the plan",
                &refusal.code,
                &refusal.message,
                false,
                None,
            ),
        },
        other => out_of_reach("occipital", other),
    }
}

/// Reads the plan in force on `harness`'s session `session` from Occipital,
/// and what `row` shows of it.
pub async fn fetch(conn: &Conn, harness: &str, session: &str, row: Row) -> Result<Part, String> {
    fetch_sized(conn, harness, session, row)
        .await
        .map(|(part, _)| part)
}

/// The wire size estimates the cost of retaining the decoded answer.
pub async fn fetch_sized(
    conn: &Conn,
    harness: &str,
    session: &str,
    row: Row,
) -> Result<(Part, usize), String> {
    let params = serde_json::json!({ "harness": harness, "session": session });

    let reply = conn
        .call(Op::OccipitalRequestContext, &params, call_options())
        .await
        .map_err(|error| refused(&error))?;
    let view = view(&reply)?;
    part(&view, row)
        .map(|part| (part, reply.len()))
        .ok_or_else(|| "This part isn\u{2019}t the runner\u{2019}s.".into())
}

/// The view in a `session.request_context` reply.
pub fn view(body: &[u8]) -> Result<View, String> {
    super::decode(body).map_err(|error| {
        format!(
            "a reply from {module} this app cannot read: {error}",
            module = crate::module_names::OCCIPITAL
        )
    })
}

/// What `row` shows of `view`: the system text, by module where the runner
/// names each module's part, or the tools in their order. `None` for a row
/// that isn't the runner's.
pub fn part(view: &View, row: Row) -> Option<Part> {
    let mut notes = Vec::new();
    if view.as_planned == Some(true) {
        notes.push(
            "Shown as its plan built it. A login plugin or gateway may change it when the \
             request goes out."
                .into(),
        );
    }
    if let Some(pending) = &view.pending {
        notes.push(format!(
            "A newer plan (generation {}) waits. The model hasn\u{2019}t been given it yet.",
            pending.generation
        ));
    }
    let at_ms = view.newest_step.as_ref().and_then(|step| step.at_ms);
    let (body, tokens, count) = match row {
        Row::SystemPrompt => {
            let mut blocks = system_blocks(&view.system);
            if let Some(told) = view.pending.as_ref().and_then(|p| p.notes.as_ref())
                && !told.is_empty()
            {
                blocks.push(Block::Text {
                    caption: Some("What the model was told about the newer plan".into()),
                    text: told.join("\n\n"),
                });
            }
            (Body::Column(blocks), None, None)
        }
        Row::ToolDefinitions => {
            let entries: Vec<Entry> = view
                .tools
                .iter()
                .map(|tool| Entry {
                    name: tool.name.clone(),
                    tokens: tool.tokens.map(estimate),
                    body: EntryBody::Tool(
                        Tool::new(
                            tool.description.clone().unwrap_or_default(),
                            &tool.input_schema,
                        )
                        .from(tool.provider.clone()),
                    ),
                })
                .collect();
            // The whole only when every tool has its size.
            let tokens = view
                .tools
                .iter()
                .map(|tool| tool.tokens.map(|t| t.count))
                .sum::<Option<u64>>()
                .map(|count| Tokens {
                    count,
                    exact: view.tools.iter().all(|t| t.tokens.is_some_and(|t| t.exact)),
                });
            let count = entries.len();
            (Body::Entries(entries), tokens, Some(count))
        }
        _ => return None,
    };
    Some(Part {
        row,
        tokens,
        count,
        at_ms,
        pending: false,
        notes,
        body,
    })
}

fn estimate(tokens: Estimate) -> Tokens {
    Tokens {
        count: tokens.count,
        exact: tokens.exact,
    }
}

/// The system text as blocks: one per module, under its name, where the
/// runner gives each module's byte range, with any words between them under
/// a caption of their own; the whole text as one block otherwise, or when a
/// range doesn't fall on the text's characters in order.
fn system_blocks(system: &System) -> Vec<Block> {
    let whole = || {
        vec![Block::Text {
            caption: None,
            text: system.text.clone(),
        }]
    };
    let Some(items) = system.items.as_ref().filter(|items| !items.is_empty()) else {
        return whole();
    };
    let text = system.text.as_str();
    let mut blocks = Vec::new();
    let mut at = 0;
    for item in items {
        if item.start < at || item.end < item.start {
            return whole();
        }
        let (Some(between), Some(own)) = (text.get(at..item.start), text.get(item.start..item.end))
        else {
            return whole();
        };
        if !between.trim().is_empty() {
            blocks.push(unattributed(between));
        }
        let caption = match &item.preset {
            Some(preset) => format!("From {} \u{b7} {preset}", item.provider),
            None => format!("From {}", item.provider),
        };
        blocks.push(Block::Text {
            caption: Some(caption),
            text: own.to_string(),
        });
        at = item.end;
    }
    let Some(rest) = text.get(at..) else {
        return whole();
    };
    if !rest.trim().is_empty() {
        blocks.push(unattributed(rest));
    }
    blocks
}

fn unattributed(text: &str) -> Block {
    Block::Text {
        caption: Some("Not attributed to a module".into()),
        text: text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(raw: &str) -> Result<View, CallError> {
        let reply: Value = serde_json::from_str(raw).unwrap();
        match reply.get("code") {
            Some(code) => Err(CallError::Module(subc_protocol::ErrorBody::new(
                code.as_str().unwrap(),
                reply["message"].as_str().unwrap(),
            ))),
            None => Ok(view(raw.as_bytes()).unwrap()),
        }
    }

    fn texts(part: &Part) -> Vec<(Option<&str>, &str)> {
        let Body::Column(blocks) = &part.body else {
            panic!("not a column")
        };
        blocks
            .iter()
            .map(|block| match block {
                Block::Text { caption, text } => (caption.as_deref(), text.as_str()),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn the_view_is_asked_for_as_occipital_recorded_it() {
        let recorded: Value = serde_json::from_str(fixture!(
            "phone-reader-request-context-v1/01-opencode2-in-force.request.json"
        ))
        .unwrap();
        assert_eq!(
            (
                Op::OccipitalRequestContext.module(),
                Op::OccipitalRequestContext.name()
            ),
            ("occipital", recorded["method"].as_str().unwrap())
        );
        assert_eq!(
            serde_json::json!({ "harness": "opencode2", "session": "ses_head" }),
            recorded["params"]
        );
    }

    /// Tools come in the order offered, each with its module, schema table
    /// and size; the whole part's size only when every tool has one.
    #[test]
    fn the_tools_show_in_their_order_with_their_module_and_size() {
        let view = sample(fixture!(
            "phone-reader-request-context-v1/01-opencode2-in-force.json"
        ))
        .unwrap();
        let part = part(&view, Row::ToolDefinitions).unwrap();
        let Body::Entries(entries) = &part.body else {
            panic!()
        };
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        let offered: Vec<&str> = view.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, offered);
        let EntryBody::Tool(read) = &entries[2].body else {
            panic!()
        };
        assert_eq!(read.provider.as_deref(), Some("aft"));
        let params: Vec<&str> = read.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(params, ["alpha_param", "zeta_param"]);
        assert_eq!(part.count, Some(view.tools.len()));
        let sum: u64 = view.tools.iter().map(|t| t.tokens.unwrap().count).sum();
        assert_eq!(
            part.tokens,
            Some(Tokens {
                count: sum,
                exact: false
            })
        );
        assert_eq!(part.at_ms, Some(1_794_460_090_630));
        assert!(part.notes[0].contains("A login plugin or gateway"));
    }

    /// Thalamus keeps no module ranges, so its system text shows whole;
    /// Broca's shows one block per module under its name, with nothing of the
    /// text lost between them.
    #[test]
    fn the_system_text_shows_by_module_where_the_runner_names_each_part() {
        let thalamus = sample(fixture!(
            "phone-reader-request-context-v1/01-opencode2-in-force.json"
        ))
        .unwrap();
        let shown = part(&thalamus, Row::SystemPrompt).unwrap();
        assert_eq!(texts(&shown), [(None, "Frozen OpenCode 2 system")]);
        let broca = sample(fixture!(
            "phone-reader-request-context-v1/08-broca-applied.json"
        ))
        .unwrap();
        let shown = part(&broca, Row::SystemPrompt).unwrap();
        let blocks = texts(&shown);
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!(blocks[0].0, Some("From prefrontal-core \u{b7} head"));
        assert_eq!(blocks[1].0, Some("From aft \u{b7} worker"));
        let joined: String = blocks
            .iter()
            .map(|(_, text)| *text)
            .collect::<Vec<_>>()
            .join("\n\n");
        assert_eq!(joined, broca.system.text, "a word of the text went missing");
        // A range that doesn't fall on the text's characters shows it whole.
        let mut odd = broca.system.clone();
        odd.items.as_mut().unwrap()[0].end = 1_000;
        assert_eq!(system_blocks(&odd).len(), 1);
    }

    /// A newer plan that waits says so; where the model was told of it, what
    /// it was told shows under the system text, and Broca, which tells the
    /// model nothing of it, shows only that it waits.
    #[test]
    fn a_newer_plan_that_waits_says_so_with_what_the_model_was_told() {
        let thalamus = sample(fixture!(
            "phone-reader-request-context-v1/02-opencode2-pending.json"
        ))
        .unwrap();
        let shown = part(&thalamus, Row::SystemPrompt).unwrap();
        assert!(shown.notes.iter().any(|n| n.contains("generation 1")));
        let blocks = texts(&shown);
        let told = blocks.last().unwrap();
        assert_eq!(told.0, Some("What the model was told about the newer plan"));
        assert!(told.1.contains("Tool \"bash\" is no longer available."));
        let broca = sample(fixture!(
            "phone-reader-request-context-v1/09-broca-pending.json"
        ))
        .unwrap();
        let shown = part(&broca, Row::SystemPrompt).unwrap();
        assert!(shown.notes.iter().any(|n| n.contains("generation 2")));
        assert!(texts(&shown).iter().all(|(caption, _)| {
            !caption.is_some_and(|c| c.starts_with("What the model was told"))
        }));
    }

    /// Each refusal reads in this app's words, never as Occipital's own
    /// message, whose text can carry the same words.
    #[test]
    fn each_refusal_says_what_it_means() {
        let not_ready = "Not available yet: it shows after the chat\u{2019}s next plan change.";
        let no_plan = "This Fonso has no plan in force yet.";
        for (raw, words) in [
            (
                fixture!("phone-reader-request-context-v1/05-no-plan.json"),
                no_plan,
            ),
            (
                fixture!("phone-reader-request-context-v1/06-awaiting-plan-applied.json"),
                not_ready,
            ),
            (
                fixture!("phone-reader-request-context-v1/07-pi-unsupported.json"),
                "This chat\u{2019}s runner doesn\u{2019}t offer its system prompt and tools.",
            ),
            (
                fixture!("phone-reader-request-context-v1/10-broca-no-plan.json"),
                no_plan,
            ),
        ] {
            let Err(error) = sample(raw) else { panic!() };
            assert_eq!(refused(&error), words);
        }
    }

    #[test]
    fn every_recorded_view_reads() {
        for raw in [
            fixture!("phone-reader-request-context-v1/03-opencode2-applied.json"),
            fixture!("phone-reader-request-context-v1/04-claude-code-in-force.json"),
        ] {
            let view = sample(raw).unwrap();
            assert!(part(&view, Row::ToolDefinitions).is_some());
            assert!(part(&view, Row::Memories).is_none());
        }
    }
}
