use super::*;
use alfonso_core::{panes::welcome::machine, stack::machine::Status};
use serde_json::{Value, json};

thread_local! {
    static PREVIEW: std::cell::Cell<Option<(machine::Page, bool)>> = const { std::cell::Cell::new(None) };
}

pub(in crate::module_health::welcome) fn preview(s: &InWindow) -> Option<El> {
    let (page_words, take_back) = PREVIEW.get()?;
    let button =
        |label, weight| action::pointer_focus(&s.palette, label, weight, Size::Form, None, true);
    let mut buttons = vec![button("Close Alfonso", Weight::Plain).key("close-machine")];
    if take_back {
        buttons.push(button("Keep using the other computer", Weight::Plain).key("take-back"));
    }
    if let Some((label, _)) = page_words.button {
        buttons.push(button(label, Weight::Primary).key("review-machine"));
    }
    Some(page(
        s,
        Page {
            key: "machine-decision",
            title: page_words.title,
            reason: reason(s, page_words.reason),
            trouble: None,
            buttons,
            note: page_words.note,
            first: None,
            hints: Vec::new(),
        },
    ))
}

#[test]
fn preview_machine_decisions() {
    let Some(dir) = std::env::var_os("ALFONSO_MACHINE_PICTURES") else {
        return;
    };
    let sample = |name| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/ck-machine-v1")
            .join(name);
        std::fs::read_to_string(path).unwrap()
    };
    let load = |name| serde_json::from_str::<Value>(&sample(name)).unwrap();
    let replaced = load("status-replaced.json");
    let mut separate = replaced.clone();
    separate["replaced"]["same_key"] = json!(false);
    let start: Value =
        serde_json::from_str(sample("recovery-key.jsonl").lines().next().unwrap()).unwrap();
    let mut resume = start["status"].clone();
    resume["choices"] = start["choices"].clone();
    resume["can"] = start["can"].clone();
    for (name, value) in [
        ("copied", load("status-copied.json")),
        ("replaced", replaced),
        ("separate", separate),
        ("resume", resume.clone()),
        ("update", resume),
        ("sign-in", load("status-needs-sign-in.json")),
    ] {
        let status = Status::read(&serde_json::to_vec(&value).unwrap()).unwrap();
        let shown = machine::page(&status, name == "update").unwrap();
        PREVIEW.set(Some((shown, status.can_take_back())));
        let mut rt = window_of((900., 600.));
        rt.update(|s, _| scenes::not_set_up(s));
        settle(&mut rt, 8);
        assert!(shows_text(&rt, shown.title));
        assert_eq!(
            rect_of(&rt, "review-machine").is_some(),
            shown.button.is_some()
        );
        assert_eq!(rect_of(&rt, "take-back").is_some(), name == "sign-in");
        assert!(!frame_drawn(&rt));
        let mut pictures = crate::screen_tests::gpu::Pictures::sized(900, 600);
        let path = std::path::Path::new(&dir).join(format!("{name}.png"));
        rune::render::write_png(&path, 900, 600, &pictures.capture(&mut rt)).unwrap();
        PREVIEW.set(None);
    }
}
