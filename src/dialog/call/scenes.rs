//! Offline pictures of the call reader. The selected fields are examples for
//! the reader, not data the live dialog substitutes for a reply.

use std::sync::Arc;

use alfonso_core::{
    context_parts::{self, Body, Entry, EntryBody, Param, Tokens},
    panes::call_dialog::{
        CallId, Tab, has_ended,
        page::{Tree, TreeNode, TreeValue, prop, string},
    },
    panes::call_view::{Change, Part, View},
    step_log::ExactRead,
    wire::{
        media, plan_view,
        tool_display::{self, Template},
        transcript::{Message, Part as Called},
    },
};
use serde_json::{Value, json};

use super::{Dialog, Heading, Opened, Pending};
use crate::{
    chat::items::{Note, Tone, Trailing},
    icons,
    state::App,
};

pub(super) mod aft;
pub(super) mod built;
mod file;
pub(super) mod file_open;
pub(super) mod prefrontal;
pub(super) mod rest;
pub(crate) mod shells;
mod twins;

const STORIES: &str = include_str!("scenes_data.json");
const ROW_TEMPLATE: &str =
    include_str!("../../../fixtures/phone-reader-tool-display-v12/04-template.json");
const EDIT_VECTOR: &str =
    include_str!("../../../fixtures/occipital-template-rows-v25/template-edit-page-diff.json");
const EDIT_PAGE: &str = "<Diff hunks={view.detail.hunks} />";
const PLAN: &[u8] =
    include_bytes!("../../../fixtures/phone-reader-request-context-v1/01-opencode2-in-force.json");

/// The scene `name` for a call the host stored but the model was never sent.
pub(crate) fn show_not_sent(s: &mut App, name: &str) {
    show(s, name);
    if let Some(Dialog::Call(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.heading.mark.not_sent = true;
        opened.heading.mark.tokens = 0;
    }
}

/// A step that was tried again without the call the dialog is open on.
fn show_tried_again(s: &mut App) {
    show(s, "command-failed");
    if let Some(Dialog::Call(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.tried_again = true;
    }
}

pub(crate) const FOLD_SCENES: &[crate::Scene] = &[
    ("call-tool-fits", |s| show(s, "tool-fits")),
    ("call-tried-again", show_tried_again),
    (
        "call-aft-read-attached-picture-page",
        show_read_picture_page,
    ),
];
pub(crate) use file::FILE_SCENES;
pub(crate) use file_open::SCENES as OPEN_FILE_SCENES;
pub(crate) use twins::SCENES as TWIN_SCENES;

fn show_read_picture_page(s: &mut App) {
    let (digest, bytes) = built::STATION_PNG;
    let message: Message = serde_json::from_value(json!({
        "messageId":"call-picture-scene","role":"assistant","parts":[{
            "type":"tool","tool":"read","status":"completed","content":aft::PICTURE_OUTPUT,
            "media":[{"type":"file","name":"station.png","mime":"image/png",
                "sha256":digest,"byteCount":bytes,"width":640,"height":160}]
        }]
    }))
    .unwrap();
    let part = message.parts[0].clone();
    let heading = Heading::of(&part);
    let mut opened = Opened::new(
        Some(("opencode2".into(), "sample-pictures".into())),
        CallId {
            message: message.message_id,
            part: 0,
        },
        part,
        heading,
    );
    let agent = s.model.agents.first();
    opened.author = agent.map(|agent| agent.name.clone()).unwrap_or_default();
    opened.agent = agent.map(|agent| agent.id.clone());
    opened.reads.offline = true;
    // The sample transcript leaves out the input so the built-in adapter
    // defers to the recorded provider page.
    opened.scene_page = Some(aft::picture_page("captures/station.png"));
    picture_reply(
        s,
        digest,
        Ok(media::Thumb {
            mime: "image/png".into(),
            width: 640,
            height: 160,
            bytes: crate::chat::scenes::map_png(640, 160, 0),
        }),
    );
    present(s, opened);
}

/// A file read whose lines the chat left out, open while the dialog reads
/// the whole call. The read's own view is built once, from the whole call,
/// so until then the dialog draws its frame only.
pub(crate) fn show_waiting(s: &mut App) {
    let read = aft::sample("aft-read").expect("the read sample");
    let answer = read.answer.unwrap_or_default();
    let start = (17 * 60 + 18) * 60_000u64;
    let message: Message = serde_json::from_value(
        json!({"messageId":"call-scene","role":"assistant","parts":[{
            "type":"tool","tool":read.tool,"status":read.status,"input":read.input,
            "outputBytes":answer.len(),"startedAtMs":start,"finishedAtMs":start + 120,
        }]}),
    )
    .expect("a sample call part");
    let part = message.parts[0].clone();
    let mut heading = Heading::of(&part);
    heading.mark.tokens = 218;
    let id = CallId {
        message: message.message_id,
        part: 0,
    };
    let mut opened = Opened::new(None, id, part, heading);
    let agent = s.model.agents.first();
    opened.author = agent.map(|agent| agent.name.clone()).unwrap_or_default();
    opened.agent = agent.map(|agent| agent.id.clone());
    opened.reads.offline = true;
    opened.reads.exact = Some(ExactRead::Reading);
    opened.scene_step = Some((310, 324));
    present(s, opened);
}

pub(crate) fn show(s: &mut App, name: &str) {
    if let Some(opened) = aft::scene(name) {
        present(s, opened);
        return;
    }
    if let Some(opened) = built::scene(s, name)
        .or_else(|| prefrontal::scene(s, name))
        .or_else(|| rest::scene(s, name))
    {
        present(s, opened);
        return;
    }
    let stories: Value = serde_json::from_str(STORIES).expect("recorded dialog states");
    let pick = match name {
        "page-reading" | "module-page" => "changes-wide",
        "tool-removed" | "tool-fits" => "tool",
        "long" => "control-refused",
        name => name,
    };
    let state = &stories[pick];
    let view = &state["view"];
    let tool = match pick {
        "raw" | "tool" => "bash",
        "no-view" | "no-view-says-so" => "board",
        "control" | "control-refused" => "computer_use",
        _ => "edit",
    };
    let status = if state["failed"] == true {
        if pick == "control-refused" {
            "refused"
        } else {
            "error"
        }
    } else {
        "completed"
    };
    let time = field(state, "at");
    let start = time
        .split_once(':')
        .and_then(|(h, m)| Some((h.parse::<u64>().ok()? * 60 + m.parse::<u64>().ok()?) * 60_000));
    let elapsed = field(state, "took").split_once(' ').and_then(|(n, unit)| {
        Some((n.parse::<f64>().ok()? * if unit == "s" { 1000. } else { 1. }) as u64)
    });
    let raw = &state["raw"];
    let output = raw["output"]["text"]
        .as_str()
        .or_else(|| raw["output"]["json"].as_str());
    let output_bytes = output
        .map(|value| value.len() as u64)
        .or_else(|| (name == "no-view").then_some(1126));
    let message: Message = serde_json::from_value(json!({"messageId":"call-scene","role":"assistant","parts":[{
        "type":"tool","tool":tool,"status":status,"startedAtMs":start,"finishedAtMs":start.zip(elapsed).map(|(at, took)| at + took),
        "arguments":raw["input"]["json"],"content":output,"outputBytes":output_bytes
    }]})).expect("recorded call part");
    let part = message.parts[0].clone();
    let mut heading = Heading::of(&part);
    heading.title = field(state, "title").into();
    heading.subtitle = field(state, "subtitle").into();
    heading.icon = if tool == "edit" {
        &icons::FILE_DIFF
    } else {
        heading.icon
    };
    heading.failed = state["failed"] == true;
    heading.mark.stamped = state["mark"] == "to-drop";
    heading.mark.tokens = field(state, "tokens").parse().unwrap_or(0);
    let outcome = &state["ended"];
    heading.trailing = if outcome["kind"] == "changes" {
        outcome["added"]
            .as_u64()
            .zip(outcome["removed"].as_u64())
            .map(|(added, removed)| Trailing::Changes { added, removed })
    } else {
        outcome["text"].as_str().map(|text| {
            Trailing::Text(Note::new(
                text,
                if heading.failed {
                    Tone::Danger
                } else {
                    Tone::Muted
                },
            ))
        })
    };
    let mut opened = Opened::new(
        None,
        CallId {
            message: message.message_id,
            part: 0,
        },
        part,
        heading,
    );
    opened.author = field(state, "creature").into();
    opened.agent = s.model.agents.first().map(|agent| agent.id.clone());
    opened.reads.offline = true;
    opened.scene_width = state["width"]
        .as_f64()
        .map(|width| width as f32)
        .or_else(|| (name == "changes-new-file").then_some(860.));
    opened.scene_step = state["step"]["at"]
        .as_u64()
        .zip(state["step"]["of"].as_u64())
        .map(|(at, total)| (at as usize, total as usize));
    opened.tab = match name {
        "tool" | "tool-removed" | "tool-fits" => Some(Tab::Tool),
        "no-view-says-so" | "page-reading" => Some(Tab::View),
        "raw" => Some(Tab::Raw),
        _ => None,
    };
    match pick {
        "tool" if name != "tool-removed" => {
            let mut definition = state["tool"].clone();
            if name == "tool-fits" {
                definition["html"] = json!(format!(
                    "{}Wait for the result to finish before reading it.",
                    "Run a command inside the current project and return its output and exit status. ".repeat(12),
                ));
            }
            opened.reads.context = Pending::Answer(Ok(Arc::new(plan_for(&definition))));
        }
        "tool" => opened.reads.context = Pending::Answer(Ok(Arc::new(held_plan()))),
        "no-view" | "no-view-says-so" => {
            opened.reads.context = Pending::Answer(Ok(Arc::new(plan_for(
                &json!({"name":"board","from":"Prefrontal"}),
            ))));
            if name == "no-view" && raw["reading"].is_string() {
                opened.reads.exact = Some(ExactRead::Reading);
            }
        }
        "control" | "control-refused" => {
            // These two views use the sample pictures' data, not a provider's template or
            // record. The same part renderer draws the result.
            let mut view = view.clone();
            if name == "long" {
                let long = "LongUnbrokenName".repeat(24);
                opened.author.clone_from(&long);
                opened.heading.title = format!("The action with no break in its title {long}");
                opened.heading.subtitle.clone_from(&long);
                view["refused"]["title"] = json!(long);
                view["refused"]["text"] = json!(format!(
                    "The reason has a word as long as the title. {long}"
                ));
                view["rows"][1]["text"] = json!(long);
            }
            opened.scene_page = Some(control(&view));
        }
        "changes-failed" => opened.scene_page = Some(failed_change(&view["files"][0]["failed"])),
        "changes-wide" if name == "page-reading" => opened.reads.wait_in_scene(),
        "changes-wide" if name == "module-page" => opened.scene_page = Some(changes(view, false)),
        "changes-narrow" => {
            opened.scene_view = Some(change_parts(&stories["changes-wide"]["view"]))
        }
        "changes-wide" | "changes-new-file" | "changes-several" => {
            opened.scene_view = Some(change_parts(view))
        }
        "changes-no-diff" => opened.scene_page = Some(changes(view, false)),
        _ => {}
    }
    present(s, opened);
}

/// Whether the call of a scene's part runs. A chat's list says that of a real
/// call. A scene has only the part, which says it by its status, or by having no
/// result and no end.
fn runs(part: &Called) -> bool {
    match part {
        Called::Tool {
            status: Some(status),
            finished_at_ms: None,
            ..
        } => matches!(&**status, "running" | "pending"),
        Called::Tool {
            status: None,
            content: None,
            started_at_ms: Some(_),
            ..
        } => !has_ended(part),
        _ => false,
    }
}

fn present(s: &mut App, mut opened: Opened) {
    opened.runs = runs(&opened.part);
    if let Some(agent) = &opened.agent {
        s.show_alone(agent.clone());
    }
    s.open_dialog(s.windows.first_id(), Dialog::Call(Box::new(opened)));
}

pub(crate) fn write_file(s: &mut App, show_menu: bool) {
    let mut opened = built::make(
        "write",
        "glossary-plan.md",
        json!({"path":"~/Work/Projects/phrasebook/.cortexkit/internal-docs/designs/glossary-plan.md", "content":"# Glossary hints: plan for the nightly refresh\n\n## Open questions\n\n1. Does the glossary change every night?\n2. Does a removed word wait for a check?"}),
        Some("Wrote glossary-plan.md."),
        "completed",
    );
    opened.tab = Some(Tab::Raw);
    present(s, opened);
    if show_menu {
        super::files::scene_menu(s, crate::panes::document::scenes::sample_apps());
    }
}

/// Gives an offline call scene a thumbnail answer. The normal files poll
/// decodes any made-up bytes once the window's image cache exists.
pub(super) fn picture_reply(
    s: &mut App,
    digest: &str,
    result: Result<media::Thumb, media::Failed>,
) {
    let png = result.as_ref().ok().map(|thumb| thumb.bytes.clone());
    s.data.chat_thumbs.landed(
        digest,
        result.map(media::Thumbnail::Picture),
        std::time::Instant::now(),
    );
    if let Some(png) = png {
        crate::chat::files::scene_stored_picture(s, digest, png);
    }
}

fn change_parts(view: &Value) -> View {
    let files = changes(view, true)
        .blocks
        .into_iter()
        .filter_map(|node| {
            let TreeNode::Component { props, .. } = node else {
                return None;
            };
            let Some(TreeValue::List(hunks)) = prop(&props, "hunks") else {
                return None;
            };
            Some(Change {
                path: string(&props, "path"),
                hunks: hunks
                    .iter()
                    .filter_map(super::parts::diff::read_hunk)
                    .collect(),
            })
        })
        .collect();
    View {
        head: None,
        action: None,
        parts: vec![Part::Changes(files)],
    }
}

fn field<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().unwrap_or_default()
}

fn held_plan() -> context_parts::Part {
    let view = plan_view::view(PLAN).expect("pinned session context");
    let mut held = plan_view::part(&view, context_parts::Row::ToolDefinitions)
        .expect("pinned tool definitions");
    if let Body::Entries(entries) = &mut held.body {
        entries.retain(|entry| entry.name != "bash");
    }
    held
}

fn plan_for(value: &Value) -> context_parts::Part {
    let mut tool = context_parts::Tool::new(
        field(value, "html")
            .replace("</p>", "\n\n")
            .replace("<p>", "")
            .replace("<code>", "`")
            .replace("</code>", "`")
            .replace("&gt;", ">")
            .replace("&lt;", "<")
            .replace("&amp;", "&"),
        &json!({}),
    )
    .from(value["from"].as_str().map(str::to_owned));
    if let Some(params) = value["params"].as_array() {
        tool.params = params
            .iter()
            .map(|param| Param {
                name: field(param, "name").into(),
                kind: field(param, "type").into(),
                required: param["required"] == true,
                description: field(param, "text").into(),
            })
            .collect();
    }
    if let Some((_, more)) = field(value, "more").split_once(": ") {
        tool.params.extend(more.split(", ").map(|name| Param {
            name: name.into(),
            kind: String::new(),
            required: false,
            description: String::new(),
        }));
    }
    let mut plan = held_plan();
    plan.body = Body::Entries(vec![Entry {
        name: field(value, "name").into(),
        tokens: value["cost"].is_string().then_some(Tokens {
            count: 2100,
            exact: false,
        }),
        body: EntryBody::Tool(tool),
    }]);
    plan
}

pub(super) fn template(source: &str) -> Template {
    let mut template: Value = serde_json::from_str::<Value>(ROW_TEMPLATE)
        .expect("pinned tool template")["result"]["template"]
        .clone();
    template["profile"] = json!("tool_page");
    template["source"] = json!(source);
    serde_json::from_value(template).expect("page template")
}

pub(super) fn evaluate(source: &str, input: Value, records: Value) -> Tree {
    tool_display::evaluate(&template(source), input, records, Vec::new(), 0, "UTC")
        .expect("the scene has a drawable template")
}

fn changes(view: &Value, built_view: bool) -> Tree {
    // The pinned Occipital vector declares the shape of an edit's hunks. The sample
    // pictures use longer examples of that shape, including a whole new file.
    let vector: Value = serde_json::from_str(EDIT_VECTOR).expect("pinned diff vector");
    let original: Value = serde_json::from_str(field(&vector["request"], "ctx_json"))
        .expect("pinned diff evaluation context");
    let mut details = original["context"]["tool"]["view"]["value"].clone();
    let mut tree = evaluate(EDIT_PAGE, json!({}), details.clone());
    if let Some(note) = view["note"].as_str() {
        tree = evaluate(
            "<Callout description={input.note} tone=\"warning\" />",
            json!({"note":note}),
            json!({}),
        );
    } else {
        tree.blocks.clear();
    }
    for file in view["files"].as_array().into_iter().flatten() {
        let hunks = if let Some(whole) = file["lines"].as_array() {
            let lines = whole
                .iter()
                .filter_map(|line| line["text"].as_str())
                .map(|text| json!({"kind":"add","text":text}))
                .collect::<Vec<_>>();
            // The complete new file was sent in the call's input. The
            // renderer keeps the first 26 until the reader asks for the rest.
            vec![json!({"oldStart":0,"newStart":1,"lines":lines})]
        } else {
            file["hunks"].as_array().into_iter().flatten().map(|hunk| {
                let rows = hunk["lines"].as_array().into_iter().flatten().map(|row| json!({"kind":match row[0].as_str() { Some("+") => "add", Some("-") => "delete", _ => "context" }, "text":row[1]})).collect::<Vec<_>>();
                let mut result = json!({"lines":rows});
                if file["unnumbered"] != true { result["oldStart"] = hunk["oldStart"].clone(); result["newStart"] = hunk["newStart"].clone(); }
                result
            }).collect()
        };
        details["detail"]["hunks"] = json!(hunks);
        let mut file_tree = evaluate(EDIT_PAGE, json!({}), details.clone());
        // The app-built change view takes the recorded folder and file name.
        // The provider page scene keeps the pinned pathless template's shape.
        if built_view && let Some(TreeNode::Component { props, .. }) = file_tree.blocks.first_mut()
        {
            let path = format!("{}/{}", field(file, "folder"), field(file, "name"));
            use alfonso_core::panes::call_dialog::page::DisplayText;
            props.push((
                DisplayText::new("path"),
                TreeValue::String(DisplayText::new(&path)),
            ));
        }
        tree.blocks.extend(file_tree.blocks);
    }
    tree
}

fn control(view: &Value) -> Tree {
    use alfonso_core::panes::call_dialog::page::DisplayText;

    let component = |name: &str, props: Vec<(&str, &str)>, children| TreeNode::Component {
        name: DisplayText::new(name),
        props: props
            .into_iter()
            .map(|(key, value)| {
                (
                    DisplayText::new(key),
                    TreeValue::String(DisplayText::new(value)),
                )
            })
            .collect(),
        children,
        streaming: None,
    };
    let mut tree = evaluate(
        "<ToolText tone=\"muted\" text={input.note} />",
        view.clone(),
        json!({}),
    );
    let note = std::mem::take(&mut tree.blocks);
    if view["refused"].is_object() {
        tree.blocks.push(component(
            "Callout",
            vec![
                ("tone", "danger"),
                ("title", field(&view["refused"], "title")),
                ("description", field(&view["refused"], "text")),
            ],
            Vec::new(),
        ));
    }
    for fact in view["rows"].as_array().into_iter().flatten() {
        let mut cells = vec![
            component(
                "ToolText",
                vec![
                    ("width", "natural"),
                    ("tone", "muted"),
                    ("text", field(fact, "name")),
                ],
                Vec::new(),
            ),
            component("ToolText", vec![("text", field(fact, "text"))], Vec::new()),
        ];
        if let Some(code) = fact["code"].as_str() {
            cells.push(component(
                "ToolText",
                vec![("font", "mono"), ("text", code)],
                Vec::new(),
            ));
        }
        tree.blocks
            .push(component("Card", vec![("direction", "row")], cells));
    }
    tree.blocks.extend(note);
    tree
}

fn failed_change(failure: &Value) -> Tree {
    let source = "<Callout tone=\"danger\" title={input.title} description={input.text} />\n<ToolText tone=\"muted\" text={input.pieces[0].name} />\n<CodeBlock codeString={input.pieces[0].text} />\n<ToolText tone=\"muted\" text={input.pieces[1].name} />\n<CodeBlock codeString={input.pieces[1].text} />";
    evaluate(source, failure.clone(), json!({}))
}
