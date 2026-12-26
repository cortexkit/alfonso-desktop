use std::path::Path;

use super::*;
use crate::screen_tests::menus::{labels, pick};

const OPEN: &str = "call-open-in";
const COPY: &str = "call-copy-path";
const FOLDER: &str = if cfg!(windows) {
    "C:/project/src"
} else {
    "/project/src"
};

fn one_call(tool: &str, input: Value) -> Runtime<App> {
    call_with_output(tool, input, None)
}

fn call_with_output(tool: &str, input: Value, output: Option<&str>) -> Runtime<App> {
    let message = serde_json::from_value(json!({
        "messageId": "dialog-step", "ordinal": 7, "role": "assistant", "parts": [
            {"type": "tool", "tool": tool, "status": "completed", "input": input, "content": output}
        ]
    }))
    .unwrap();
    window_with_message((1440., 900.), message)
}

#[test]
fn file_head_distinguishes_a_file_outline_from_other_targets() {
    for tool in ["aft_outline", "outline"] {
        let path = format!("{FOLDER}/station.rs");
        let outline = "station.rs\n  struct Station 10:18";
        for (target, output, expected) in [
            (json!(path), outline, true),
            (json!(FOLDER), "src/\n  station.rs", false),
            (json!("https://example.com/station.rs"), outline, false),
            (json!([path, "other.rs"]), outline, false),
        ] {
            let mut rt = call_with_output(tool, json!({"target": target}), Some(output));
            open(&mut rt);
            assert_eq!(
                rect_of(&rt, OPEN).is_some(),
                expected,
                "Open in for outline {target}"
            );
            assert_eq!(
                rect_of(&rt, COPY).is_some(),
                expected,
                "Copy path for outline {target}"
            );
        }
    }
}

fn open(rt: &mut Runtime<App>) {
    hit(rt, FIRST);
    // A call whose result the chat doesn't hold waits for the whole message,
    // which the dialog reads when it opens. Here the host returns the chat's
    // own copy, so the file's buttons stand beside the call's own view.
    let message = opened(rt).messages(&rt.state).unwrap().all()[0].clone();
    land_whole(
        rt,
        Ok(ExactMessage {
            message,
            unavailable: None,
        }),
    );
    reached(rt, |rt| rect_of(rt, "call-title").is_some());
}

#[test]
fn file_head_controls_belong_to_calls_that_name_one_file() {
    let path = format!("{FOLDER}/station.md");
    let patch = |directives: &str| json!({"patchText": format!("*** Begin Patch\n{directives}\n*** End Patch")});
    for (tool, input, expected) in [
        ("read", json!({"path": path}), true),
        ("edit", json!({"filePath": path}), true),
        ("write", json!({"path": path, "content": "# Station"}), true),
        ("aft_import", json!({"path": path, "op": "organize"}), true),
        ("aft_import", json!({"path": path, "op": "unknown"}), false),
        (
            "patch",
            patch(&format!("*** Add File: {path}\n+# Station")),
            true,
        ),
        (
            "patch",
            patch(&format!(
                "*** Add File: {path}\n+# Station\n*** Delete File: {FOLDER}/other.md"
            )),
            false,
        ),
        (
            "bash",
            json!({"command": "echo station", "path": path}),
            false,
        ),
        ("read", json!({"path": "src/station.md"}), false),
        ("read", json!({"path": "~someone/station.md"}), false),
        ("read", json!({"path": "~"}), false),
        ("read", json!({"path": format!("{FOLDER}/")}), false),
        ("read", json!({"path": format!("{FOLDER}\\")}), false),
    ] {
        let mut rt = one_call(tool, input.clone());
        open(&mut rt);
        assert_eq!(
            rect_of(&rt, OPEN).is_some(),
            expected,
            "Open in for {tool} {input}"
        );
        assert_eq!(
            rect_of(&rt, COPY).is_some(),
            expected,
            "Copy path for {tool} {input}"
        );
    }
}

#[test]
fn file_head_expands_a_local_home_path_before_copying_it() {
    let mut rt = one_call("read", json!({"path": "~/notes/station.md"}));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    open(&mut rt);
    assert!(rect_of(&rt, OPEN).is_some());
    hit(&mut rt, COPY);
    let expected = dirs::home_dir().unwrap().join("notes/station.md");
    assert_eq!(
        clipboard.content().unwrap().text(),
        expected.to_str().unwrap()
    );
}

#[test]
fn file_head_copy_folder_path_copies_the_folder_not_the_file() {
    let path = format!("{FOLDER}/station.md");
    let mut rt = one_call("write", json!({"path": path}));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    open(&mut rt);
    hit(&mut rt, OPEN);
    reached(&mut rt, |rt| {
        labels(rt).iter().any(|label| label == "Copy folder path")
    });
    pick(&mut rt, "Copy folder path");
    assert_eq!(
        clipboard.content().unwrap().text(),
        FOLDER,
        "Copy folder path must leave only the containing folder on the clipboard"
    );
    hit(&mut rt, COPY);
    assert_eq!(clipboard.content().unwrap().text(), path);
}

#[test]
fn file_head_copy_does_not_replace_the_clipboard_in_a_look_only_window() {
    let mut rt = one_call("read", json!({"path": format!("{FOLDER}/station.md")}));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open(&mut rt);
    hit(&mut rt, COPY);
    hit(&mut rt, OPEN);
    pick(&mut rt, "Copy folder path");
    assert_eq!(clipboard.content().unwrap().text(), "unchanged");
}

#[test]
fn file_head_of_a_paired_chat_can_copy_but_cannot_open_here() {
    let path = "C:\\work\\station.md";
    let mut rt = one_call("read", json!({"path": path}));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| {
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        let home = s.data.chat_of(&agent).unwrap();
        s.data.scene_away(&agent, "Other computer", true, &home);
        assert!(s.data.chat_elsewhere(&home));
    });
    settle(&mut rt, 3);
    open(&mut rt);
    assert!(rect_of(&rt, OPEN).is_none());
    hit(&mut rt, COPY);
    assert_eq!(clipboard.content().unwrap().text(), path);
    // A link in the page's words names a file there, too.
    rt.update(|s, tx| super::super::open_link(s, "/work/station.md", tx));
    settle(&mut rt, 3);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Document(view)) if matches!(
            &view.original,
            alfonso_core::history::Document::Elsewhere { computer: Some(name), .. }
                if name == "Other computer"
        )
    ));
    assert!(rt.state.documents.reads.is_empty());
}

/// Windows signs in at the server that such a path names as soon as a program
/// looks for the file, so the page doesn't even look.
#[test]
fn file_head_leaves_a_network_shares_path_alone() {
    for path in ["\\\\server\\share\\station.md", "//server/share/station.md"] {
        let mut rt = one_call("read", json!({"path": path}));
        settle(&mut rt, 3);
        open(&mut rt);
        assert!(rect_of(&rt, OPEN).is_none(), "{path}");
        assert!(rect_of(&rt, COPY).is_none(), "{path}");
    }
}

#[test]
fn file_head_resolves_relative_paths_only_with_a_known_project_folder() {
    let relative = "notes/station.md";
    let mut rt = one_call("edit", json!({"path": relative}));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let add_project = |s: &mut App, _: &mut rune::Tx| {
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        s.data.residences.rows.get_mut(&agent).unwrap().project =
            Some(serde_json::from_value(json!({"id":"station"})).unwrap());
        s.data.projects.registry = Some(
            serde_json::from_value(json!({
                "projects": [{"projectId":"station", "name":"Station", "roots":[FOLDER]}]
            }))
            .unwrap(),
        );
    };
    rt.update(add_project);
    open(&mut rt);
    assert!(rect_of(&rt, OPEN).is_some());
    hit(&mut rt, COPY);
    let expected = Path::new(FOLDER).join(relative);
    assert_eq!(
        clipboard.content().unwrap().text(),
        expected.to_str().unwrap()
    );
    for folder in [".", ".."] {
        let mut rt = one_call("read", json!({"path": folder}));
        rt.update(add_project);
        open(&mut rt);
        assert!(rect_of(&rt, OPEN).is_none());
        assert!(rect_of(&rt, COPY).is_none());
    }
}
