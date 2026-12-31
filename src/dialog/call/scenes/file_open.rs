use alfonso_core::{
    panes::{
        call_view::{Fact, FileMatches, Head, Icon, MatchLine, Part, View},
        document::line_anchor::Anchor,
    },
    wire::{projects::computers::Locations, tool_display::Read},
};
use serde_json::{Value, json};

use super::{Opened, built, present};
use crate::{panes::document, state::App};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("call-open-file-hover", search),
    ("call-open-file-reader", |s| reader(s, false)),
    ("call-open-file-changed", |s| reader(s, true)),
];

pub(in crate::dialog::call) const HERE: &str = "0123456789abcdef0123456789abcdef";
pub(in crate::dialog::call) const ROOT: &str = if cfg!(windows) {
    "C:/Work/CortexKit/broca"
} else {
    "/Work/CortexKit/broca"
};
pub(in crate::dialog::call) const RAW: &str = "crates/broca-provider/src/claude_code_persona.rs";
pub(in crate::dialog::call) const LINE: &str =
    "pub fn sends_per_turn_control(model: &str) -> bool {";

pub(in crate::dialog::call) fn computer(s: &mut App, id: &str) {
    crate::source::project_computers::scene(
        s,
        Locations {
            generation: 1,
            this_computer: Some(id.into()),
            projects: Default::default(),
            workspaces: Default::default(),
            skipped: 0,
        },
        &[],
        [],
    );
}

pub(in crate::dialog::call) fn publications(opened: &mut Opened, detail: Value) {
    let chat = ("sample".into(), "call-file-page".into());
    let call = "ck_file_page";
    let alfonso_core::wire::transcript::Part::Tool { call_key, .. } = &mut opened.part else {
        unreachable!()
    };
    *call_key = Some(call.into());
    opened.chat = Some(chat.clone());
    let reply =
        serde_json::to_vec(&json!({"result":{"detail":detail}})).expect("the detail encodes");
    assert!(
        opened
            .reads
            .display
            .land_bytes(&Read::Detail(chat, call.into()), Ok(&reply))
            .is_empty()
    );
}

pub(in crate::dialog::call) fn search(s: &mut App) {
    computer(s, HERE);
    let query = "per_turn_control|5-6|5_6|opus-5";
    let name = "claude_code_persona.rs";
    let mut opened = built::make(
        "grep",
        query,
        json!({"pattern":query,"path":RAW}),
        None,
        "completed",
    );
    publications(&mut opened, json!({"root":ROOT,"root_computer":HERE}));
    opened.scene_view = Some(View {
        head: Some(Head {
            icon: Icon::Search,
            title: query.into(),
            beside: Some(format!("in {name}")),
            outcome: None,
        }),
        action: None,
        parts: vec![
            Part::Caption { label: "Searched for".into(), facts: Vec::new(), copies: None },
            Part::Facts(vec![
                Fact { icon: None, label: None, text: query.into(), copies: None },
                Fact { icon: None, label: None, text: RAW.into(), copies: None },
            ]),
            Part::Caption { label: "Found".into(), facts: vec!["5 matches in 1 file".into()], copies: None },
            Part::Matches(vec![FileMatches {
                path: RAW.into(),
                lines: [
                    (506, "    if base_model.starts_with(\"claude-opus-5\") || base_model.starts_with(\"claude-sonnet-5\") {"),
                    (555, LINE),
                    (558, "        \"claude-opus-5\","),
                    (609, "    if sends_per_turn_control(model) {"),
                    (916, "        for model in [\"claude-opus-5\", \"claude-fable-5-1\", \"claude-haiku-5\"] {"),
                ].into_iter().map(|(number, text)| MatchLine {
                    number,
                    text: text.into(),
                    spans: ["per_turn_control", "opus-5"].into_iter().flat_map(|needle| {
                        text.match_indices(needle).map(move |(at, _)| at..at + needle.len())
                    }).collect(),
                }).collect(),
            }]),
        ],
    });
    present(s, opened);
}

fn reader(s: &mut App, changed: bool) {
    search(s);
    let path = format!("{ROOT}/{RAW}");
    let source = source(if changed { None } else { Some(555) });
    document::scenes::sample_call_file(s, &path, source.into_bytes());
    document::scenes::call_file(
        s,
        &path,
        Anchor {
            line: 555,
            text: Some(LINE.into()),
        },
    );
}

pub(in crate::dialog::call) fn source(at: Option<u32>) -> String {
    (1..=930)
        .map(|line| {
            if at == Some(line) {
                return LINE.to_owned();
            }
            match line {
                546 => "        }",
                547 => "    }",
                548 => "    kept.join(\",\")",
                549 => "}",
                522..=545 | 550 | 566 => "",
                551 => "/// Whether the persona’s main requests to `model` use per-turn control.",
                552 => "/// The runner checks this before it changes the effort for a request.",
                553 => "/// The check is on the model family, not a particular release build.",
                554 => "/// Models added here must support the same request field.",
                555 => "pub fn supports_session_control(model: &str) -> bool {",
                556 => "    [",
                557 => "        \"claude-sonnet-5\",",
                558 => "        \"claude-opus-5\",",
                559 => "        \"claude-fable-5-1\",",
                560 => "        \"claude-fable-5-2\",",
                561 => "        \"claude-haiku-5\",",
                562 => "        \"claude-mythos-5\",",
                563 => "    ]",
                564 => "    .iter()",
                565 => "    .any(|prefix| model.starts_with(prefix))",
                567 => "}",
                _ => "// Other source in the file.",
            }
            .into()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
