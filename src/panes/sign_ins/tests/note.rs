//! The vault's sentence above the key field when a saved key is changed in
//! Sign-ins & keys (`detail` draws the row's step through `session::draw`).

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{Effect, SessionWatch, WriteId, WriteKind};
use alfonso_core::sign_ins::uses::Section;
use alfonso_core::sign_ins::words;
use rune::{ClipboardContent, Runtime};
use serde_json::{Value, json};

use super::{row_key, wait, window_of};
use crate::holder::pane_key;
use crate::panes::sign_ins::{
    route::{self, Arrival},
    scenes, session,
};
use crate::screen_tests::{click, rect_of};
use crate::state::App;

const SENTENCE: &str = "Without billing, Google may use what you send to improve its products, except in the EEA, Switzerland and the UK.";

#[derive(Default)]
struct Recording {
    writes: Vec<WriteKind>,
    last_write_id: Option<WriteId>,
    #[allow(dead_code)]
    session: Option<SessionWatch>,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::new(Recording::default());
}

fn record(effect: Effect) {
    ROUTE.with_borrow_mut(|route| match effect {
        Effect::Write { id, kind, .. } => {
            route.writes.push(kind);
            route.last_write_id = Some(id);
        }
        Effect::WatchSession(watch) => route.session = Some(watch),
        Effect::Read(_) | Effect::WatchInventory(_) => {}
        Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("a window effect went to the route")
        }
    });
}

fn writes() -> Vec<WriteKind> {
    ROUTE.with_borrow(|route| route.writes.clone())
}

fn last_write() -> (WriteId, WriteKind) {
    ROUTE.with_borrow(|route| {
        let id = route.last_write_id.expect("a write was recorded");
        let kind = *route.writes.last().expect("a write kind was recorded");
        (id, kind)
    })
}

fn note_catalog(route_name: &str) -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/login-provider-note-v1/login-providers.json"
    ))
    .unwrap();
    sample["cases"][route_name]["body"].clone()
}

fn key_row(id: &str, catalog_provider: Option<&str>, model_provider: &str) -> Value {
    let mut value = scenes::connector(
        id,
        id,
        "ai_models",
        "key_refused",
        Some(model_provider),
        true,
    );
    if let Some(provider) = catalog_provider {
        value["provider"] = json!(provider);
    }
    value
}

fn rows() -> Vec<Value> {
    let mut gemini = scenes::connector(
        "oauth:google",
        "Gemini",
        "ai_models",
        "needs_sign_in",
        Some("google"),
        false,
    );
    gemini["provider"] = json!("google");
    vec![
        key_row("apikey:google", None, "google"),
        key_row("apikey:google:work", None, "google"),
        key_row("my-google-key", Some("google"), "google"),
        // The model catalog's provider id says google, while the catalog's
        // own provider is the separate Vertex entry, which has no note.
        key_row("apikey:google-vertex", Some("google-vertex"), "google"),
        key_row("apikey:openai", Some("openai"), "openai"),
        gemini,
    ]
}

fn window_at(rows: Vec<Value>, catalog: Value, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.use_clipboard(&rune::clipboard::memory());
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        s.show_view_keyed(crate::panes::sign_ins::TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        let (vault, _) = scenes::inventory_with_catalog(rows, catalog);
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && !e.exiting && e.key.as_deref() == Some(pane_key(1).as_str()))
    });
    rt
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

fn settle_clicks(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1.);
}

fn reply_last_start(rt: &mut Runtime<App>, payload: Value) {
    let (id, kind) = last_write();
    assert_eq!(kind, WriteKind::Start);
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Start,
                Ok(serde_json::to_vec(&payload).unwrap()),
            ),
            tx,
        );
    });
    rt.frame(0.);
}

fn start_replace(rt: &mut Runtime<App>, id: &str, button: &str, reply: Value) {
    press(
        rt,
        &format!("{}-{button}", row_key(1, Section::AiModels, id)),
    );
    reply_last_start(rt, reply);
    wait(rt, "the row's step took focus", |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && !e.exiting && e.key.as_deref() == Some(session::SECRET))
    });
    settle_clicks(rt);
}

fn close_panel(rt: &mut Runtime<App>) {
    press(rt, session::CLOSE);
    wait(rt, "the panel closed", |rt| {
        rt.state.panes.sign_ins.vault.panel().is_none()
    });
    assert!(rt.state.panes.sign_ins.secret.empty());
    assert!(!shows_note(rt), "the note left with its panel");
    settle_clicks(rt);
}

fn note_element(rt: &Runtime<App>) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(SENTENCE))
}

fn shows_note(rt: &Runtime<App>) -> bool {
    note_element(rt).is_some()
}

fn assert_note_position(rt: &Runtime<App>) {
    let note = note_element(rt).expect("the provider's note is drawn");
    assert!(note.wrap, "wraps");
    assert!(!note.text_cut, "never cut: {note:?}");
    assert!(!note.truncate, "never shortened");
    assert!(!note.focusable, "asks for nothing and takes no Tab stop");

    let explanation = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.text.as_deref().is_some_and(|text| {
                    text.starts_with("The vault asks ")
                        && text.ends_with(" whether the key works before it saves it.")
                })
        })
        .expect("form explanation drawn");
    let field = rect_of(rt, session::SECRET).unwrap();
    // The lowest one down to the field, which it stands above or beside: the
    // row over the form has the same words for what kind of sign-in it is.
    let label = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words::API_KEY))
        .filter(|e| e.rect[1] < field[1] + field[3])
        .max_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .expect("field label drawn");

    assert!(
        explanation.rect[1] + explanation.rect[3] <= note.rect[1] + 0.5,
        "under the form's explanation: {:?} vs {:?}",
        explanation.rect,
        note.rect
    );
    assert!(
        note.rect[1] < label.rect[1] && note.rect[1] + note.rect[3] <= label.rect[1] + 1.,
        "over the field's label: {:?} vs {:?}",
        note.rect,
        label.rect
    );
    assert!(
        note.rect[1] + note.rect[3] <= field[1] + 1.,
        "over the key field"
    );
    assert!(note.visible[2] > 0. && note.visible[3] >= note.rect[3] - 1.);
}

#[test]
fn provider_note_shows_above_the_field_when_changing_a_key() {
    for route_name in ["desktop", "phone"] {
        for size in [(1250., 920.), (980., 640.)] {
            for id in ["apikey:google", "apikey:google:work"] {
                let mut rt = window_at(rows(), note_catalog(route_name), size);
                start_replace(
                    &mut rt,
                    id,
                    "replace-key",
                    json!({"session":"change","mode":"key"}),
                );
                // Before a key is typed into the field.
                assert!(rt.state.panes.sign_ins.secret.empty(), "{route_name} {id}");
                assert_eq!(note_element(&rt).unwrap().text.as_deref(), Some(SENTENCE));
                assert_note_position(&rt);

                // And with a key typed, saving still sends once.
                rt.paste_content(ClipboardContent::new("replacement-key-value"));
                rt.frame(0.);
                press(&mut rt, session::SUBMIT);
                assert_eq!(
                    writes(),
                    [WriteKind::Start, WriteKind::Complete],
                    "{route_name} {id}: key saved once"
                );
                drop(rt);
            }
        }
    }
}

#[test]
fn provider_note_only_for_its_provider_when_changing_keys_and_switching_takes_it_away() {
    let mut rt = window_at(rows(), note_catalog("desktop"), (1250., 920.));

    start_replace(
        &mut rt,
        "apikey:google",
        "replace-key",
        json!({"session":"g1","mode":"key"}),
    );
    assert_note_position(&rt);
    close_panel(&mut rt);

    // A key kept under a name, and one under an id of its own, still belong
    // to the same catalog key entry and show its note.
    for id in ["apikey:google:work", "my-google-key"] {
        start_replace(
            &mut rt,
            id,
            "replace-key",
            json!({"session":"g2","mode":"key"}),
        );
        assert_note_position(&rt);
        close_panel(&mut rt);
    }

    // Vertex's row names model provider google too, but is another key
    // entry without a note; OpenAI is another provider altogether.
    for id in ["apikey:google-vertex", "apikey:openai"] {
        start_replace(
            &mut rt,
            id,
            "replace-key",
            json!({"session":"other","mode":"key"}),
        );
        assert!(
            rect_of(&rt, session::SECRET).is_some(),
            "{id} key field shown"
        );
        assert!(!shows_note(&rt), "{id} must not show the other key's note");
        close_panel(&mut rt);
    }

    // A browser sign-in for the same service never shows the key's note.
    press(
        &mut rt,
        &format!(
            "{}-sign-in-again",
            row_key(1, Section::AiModels, "oauth:google")
        ),
    );
    reply_last_start(
        &mut rt,
        json!({"session":"gem","mode":"paste","url":"https://example.com/auth"}),
    );
    wait(&mut rt, "the paste field is shown", |rt| {
        rect_of(rt, session::SECRET).is_some()
    });
    assert!(
        !shows_note(&rt),
        "an account's step never shows the key's note"
    );
    close_panel(&mut rt);

    // Back on Google it is there again.
    start_replace(
        &mut rt,
        "apikey:google",
        "replace-key",
        json!({"session":"g3","mode":"key"}),
    );
    assert_note_position(&rt);
    drop(rt);

    // An unreadable catalog note never appears on a change-key step either.
    for bad in [Value::Null, json!(""), json!("a\tb"), json!(false)] {
        let mut catalog = note_catalog("desktop");
        catalog["result"]["providers"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == "apikey:google")
            .unwrap()["note"] = bad.clone();
        let mut rt = window_at(rows(), catalog, (1250., 920.));
        start_replace(
            &mut rt,
            "apikey:google",
            "replace-key",
            json!({"session":"clean","mode":"key"}),
        );
        assert!(rect_of(&rt, session::SECRET).is_some());
        assert!(!shows_note(&rt), "bad note drawn: {bad}");
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|e| !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|t| t.contains("Without billing")))
                .count(),
            0,
            "bad note leaked"
        );
        drop(rt);
    }
}
