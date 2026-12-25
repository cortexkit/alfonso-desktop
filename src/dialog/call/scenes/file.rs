//! Write and Patch pages with the input from Occipital's evaluation samples.

use alfonso_core::panes::call_dialog::page::{FileContent, TreeNode};
use serde_json::{Value, json};

use super::{Opened, built, evaluate, present};
use crate::state::App;

pub(crate) const FILE_SCENES: &[crate::Scene] = &[
    ("call-write-markdown", |s| write(s, MARKDOWN, false)),
    ("call-write-markdown-source", |s| write(s, MARKDOWN, true)),
    ("call-write-code", |s| write(s, CODE, false)),
    ("call-write-plain", |s| write(s, PLAIN, false)),
    ("call-write-long", |s| {
        let (mut input, view) = sample(CODE);
        input["content"] = json!(format!(
            "fn send(sent: Message) {{\n{}    notify(sent);\n}}\n",
            "    queue.push(sent);\n".repeat(18)
        ));
        show_file(s, input, view, false);
    }),
    ("call-patch-two-files", |s| patch(s, false)),
    ("call-patch-two-files-long", |s| patch(s, true)),
];

const MARKDOWN: &str = include_str!(
    "../../../../fixtures/occipital-template-rows-v25/template-write-page-markdown.json"
);
const CODE: &str =
    include_str!("../../../../fixtures/occipital-template-rows-v25/template-write-page-code.json");
const PLAIN: &str =
    include_str!("../../../../fixtures/occipital-template-rows-v25/template-write-page-plain.json");
const PATCH: &str = include_str!(
    "../../../../fixtures/occipital-template-rows-v25/template-patch-page-two-files.json"
);

fn sample(vector: &str) -> (Value, Value) {
    let vector: Value = serde_json::from_str(vector).expect("pinned template vector");
    let request = &vector["request"];
    let context: Value = serde_json::from_str(request["ctx_json"].as_str().unwrap()).unwrap();
    let tool = &context["context"]["tool"];
    (
        tool["input"]["value"].clone(),
        tool["view"]["value"].clone(),
    )
}

fn write(s: &mut App, sample_json: &str, source: bool) {
    let (input, view) = sample(sample_json);
    show_file(s, input, view, source);
}

fn show_file(s: &mut App, input: Value, view: Value, source: bool) {
    let template = "<FileContent path={input.path} text={input.content} />";
    let path = input["path"].as_str().unwrap();
    let title = path.rsplit('/').next().unwrap();
    let mut opened = built::make("write", title, input.clone(), None, "completed");
    let tree = evaluate(template, input, view);
    let TreeNode::Component { props, .. } = &tree.blocks[0] else {
        unreachable!("the pinned write page has a FileContent part");
    };
    let added = FileContent::from_props(props).text.lines().count();
    let mut page = header("Write", &format!("Applied · 1 change · +{added} −0"));
    // The sample page starts with its call title; the file follows it just
    // as a provider's captioned page follows its own title.
    let file_at = page.blocks.len();
    page.blocks.extend(tree.blocks);
    opened.scene_page = Some(page);
    if source {
        let mut face = crate::dialog::call::parts::file::Face::default();
        face.source = true;
        opened.file_faces.insert(vec![file_at], face);
    }
    present(s, opened);
}

fn patch(s: &mut App, long: bool) {
    let (input, mut view) = sample(PATCH);
    let source = "<Diff path={view.detail.first.path} hunks={view.detail.first.hunks} />\n<Diff path={view.detail.second.path} hunks={view.detail.second.hunks} />";
    if long {
        let name = "LongUnbrokenName".repeat(16);
        view["detail"]["first"]["path"] = json!(format!("/home/ada/{name}/{name}.rs"));
    }
    let names = ["first", "second"].map(|key| view["detail"][key]["path"].as_str().unwrap());
    let patch = format!(
        "*** Update File: {}\n*** Update File: {}",
        names[0], names[1]
    );
    let mut opened: Opened = built::make(
        "patch",
        "2 files",
        json!({"patchText":patch}),
        None,
        "completed",
    );
    let mut page = header("Patch", "Applied · 2 changes · +2 −1");
    page.blocks.extend(evaluate(source, input, view).blocks);
    opened.scene_page = Some(page);
    present(s, opened);
}

fn header(title: &str, subtitle: &str) -> alfonso_core::panes::call_dialog::page::Tree {
    evaluate(
        "<CardHeader title={input.title} subtitle={input.subtitle} />",
        json!({"title":title,"subtitle":subtitle}),
        json!({}),
    )
}
