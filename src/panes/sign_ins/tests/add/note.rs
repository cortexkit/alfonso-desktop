//! The vault's sentence above a provider's key field in Add: where it
//! stands, that it is there before anything is typed and never holds
//! saving back, and that it belongs to one provider alone.

use super::*;
use crate::panes::sign_ins::key_form;

const GOOGLE_KEY: &str = "apikey:google";
const NOTE_KEY: &str = "sign-ins-add-key-note";
const SENTENCE: &str = "Without billing, Google may use what you send to improve its products, except in the EEA, Switzerland and the UK.";

/// The recorded `login.providers` reply on `route` of the `note` hand-over.
fn note_catalog(route: &str) -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/login-provider-note-v1/login-providers.json"
    ))
    .unwrap();
    sample["cases"][route]["body"].clone()
}

fn window_at(catalog: Value, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.use_clipboard(&rune::clipboard::memory());
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        let (vault, _) = scenes::inventory_with_catalog(Vec::new(), catalog);
        s.panes.sign_ins.vault = vault;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt
}

fn pick(rt: &mut Runtime<App>, id: &str, query: &str) {
    let query = query.to_owned();
    let id = id.to_owned();
    rt.update(move |s, _| {
        s.panes.sign_ins.add = Some(add::Picker::scene(&query, Some(Pick::Provider(id)), false));
    });
    rt.frame(0.);
}

/// Opens Add, continues on catalog entry `id` and answers with a live key session.
fn open_key_step(rt: &mut Runtime<App>, id: &str, search: &str) {
    open(rt);
    pick(rt, id, search);
    wait(rt, "the entry is picked and Continue offered", |rt| {
        picked(rt) == provider(id) && continue_on(rt)
    });
    press(rt, add::CONTINUE);
    assert_eq!(started(), [json!(id)], "one start for {id}");
    let write = last_start();
    reply(rt, write, json!({"session":"one","mode":"key"}));
    wait(rt, "the key field took the keyboard", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    settle_clicks(rt);
}

fn explanation_rect(rt: &Runtime<App>) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.text.as_deref().is_some_and(|text| {
                    text.starts_with("The vault asks ")
                        && text.ends_with(" whether the key works before it saves it.")
                })
        })
        .unwrap_or_else(|| panic!("the form's explanation is drawn"))
        .rect
}

fn label_rect(rt: &Runtime<App>) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words::API_KEY))
        .expect("the key field's label is drawn")
        .rect
}

/// The note stands word for word under the form's own explanation and over
/// the key field's label, wrapped and never cut, while "Get a key" stays on
/// the field's line.
fn assert_note_above_key_field(rt: &Runtime<App>) {
    let note = element(rt, NOTE_KEY).expect("the provider's note is drawn");
    assert_eq!(note.text.as_deref(), Some(SENTENCE), "word for word");
    assert!(note.wrap, "the note wraps");
    assert!(!note.text_cut, "the note is never cut: {note:?}");
    assert!(
        !note.truncate,
        "the note is never shortened with an ellipsis"
    );
    assert!(!note.focusable, "the note is text, not a control");
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.key.as_deref() == Some(NOTE_KEY))
            .count(),
        1,
        "one note on the form"
    );

    let [_, ey, _, eh] = explanation_rect(rt);
    let [nx, ny, nw, nh] = note.rect;
    let [lx, ly, _, _] = label_rect(rt);
    let [fx, fy, fw, fh] = rect_of(rt, session::SECRET).unwrap();
    assert!(
        ey + eh <= ny + 0.5,
        "under the form's explanation: {ey}..{} vs {ny}",
        ey + eh
    );
    assert!(
        ny < ly && ny + nh <= ly + 1.,
        "over the field's label: {ny}..{} vs label {ly}",
        ny + nh
    );
    assert!(
        ny < fy && ny + nh <= fy + 1.,
        "above the key field: {ny} vs {fy}"
    );
    assert!(
        lx >= 0. && fx > lx,
        "label and field row unchanged: label {lx}, field {fx}"
    );

    let [sx, sy, sw, sh] = rect_of(rt, SURFACE).unwrap();
    assert!(
        nx >= sx - 0.5 && nx + nw <= sx + sw + 0.5 && nw > 100.,
        "inside the dialog's width: {nx}..{} in {sx}..{}",
        nx + nw,
        sx + sw
    );
    assert!(
        ny >= sy - 0.5 && ny + nh <= sy + sh + 0.5,
        "inside the dialog's height: {ny}..{} in {sy}..{}",
        ny + nh,
        sy + sh
    );
    assert!(
        note.visible[2] > 0. && note.visible[3] >= nh - 1.,
        "the whole note is in sight: visible {:?} vs rect {:?}",
        note.visible,
        note.rect
    );

    let link = key_form::link_key(session::SECRET);
    let [get_x, get_y, _, get_h] = rect_of(rt, &link).expect("Get a key is still drawn");
    assert!(
        ((get_y + get_h / 2.) - (fy + fh / 2.)).abs() < 2.,
        "Get a key stays on the field's line"
    );
    assert!(fx + fw <= get_x + 0.5, "Get a key stays after the field");
}

#[test]
fn provider_note_shows_word_for_word_above_the_add_key_field_at_both_sizes() {
    for route in ["desktop", "phone"] {
        for size in [(1440., 900.), (980., 640.)] {
            let mut rt = window_at(note_catalog(route), size);
            open_key_step(&mut rt, GOOGLE_KEY, "AI Studio");
            // Before a single letter is typed into the key field.
            assert!(rt.state.panes.sign_ins.secret.empty(), "{route} {size:?}");
            assert_note_above_key_field(&rt);

            // Typing leaves it standing, and saving goes once through the gate.
            rt.paste_content(ClipboardContent::new("a-key-typed-before-saving"));
            rt.frame(0.);
            assert_note_above_key_field(&rt);
            press(&mut rt, session::SUBMIT);
            assert_eq!(
                writes(),
                [WriteKind::Start, WriteKind::Complete],
                "{route} {size:?}: saved once with the note above the field"
            );
        }
    }
}

#[test]
fn provider_note_in_add_only_for_its_provider_and_switching_takes_it_away() {
    let mut rt = window_at(note_catalog("desktop"), (980., 640.));
    open_key_step(&mut rt, GOOGLE_KEY, "AI Studio");
    assert!(shows(&rt, SENTENCE));

    // Back to the list: Google is still picked, but its note belongs on its
    // key form, not on the list.
    press(&mut rt, add::BACK);
    wait(&mut rt, "the list came back", |rt| {
        rect_of(rt, add::SEARCH).is_some()
    });
    settle_clicks(&mut rt);
    assert_eq!(picked(&rt), provider(GOOGLE_KEY));
    assert!(
        !shows(&rt, SENTENCE),
        "the list itself never draws the note"
    );
    assert!(element(&rt, NOTE_KEY).is_none());

    // Another provider's key, and another key entry for the same company.
    for (id, search) in [
        ("apikey:openai", "OpenAI (API"),
        ("apikey:google-vertex", "Vertex"),
    ] {
        pick(&mut rt, id, search);
        wait(&mut rt, "picked", |rt| picked(rt) == provider(id));
        assert!(!shows(&rt, SENTENCE), "no note before continuing on {id}");
        press(&mut rt, add::CONTINUE);
        assert_eq!(started().last(), Some(&json!(id)));
        let write = last_start();
        reply(&mut rt, write, json!({"session":"other","mode":"key"}));
        wait(&mut rt, "other key field", |rt| {
            rect_of(rt, session::SECRET).is_some()
        });
        assert!(element(&rt, NOTE_KEY).is_none(), "{id} drew a note");
        assert!(
            !shows(&rt, SENTENCE),
            "{id} showed the other provider's note"
        );
        // Without a note, the form's explanation stays under the field as before.
        let [_, ey, _, _] = explanation_rect(&rt);
        let [_, fy, _, _] = rect_of(&rt, session::SECRET).unwrap();
        assert!(
            ey > fy,
            "{id}: explanation stays below the field ({ey} vs {fy})"
        );
        press(&mut rt, add::BACK);
        wait(&mut rt, "back on the list", |rt| {
            rect_of(rt, add::SEARCH).is_some()
        });
        settle_clicks(&mut rt);
    }

    // A browser sign-in to the very same service (`oauth:google`) has no key
    // field and shows none of the key's note either.
    pick(&mut rt, "oauth:google", "Gemini");
    wait(&mut rt, "Gemini picked", |rt| {
        picked(rt) == provider("oauth:google")
    });
    press(&mut rt, add::CONTINUE);
    assert_eq!(started().last(), Some(&json!("oauth:google")));
    let write = last_start();
    reply(
        &mut rt,
        write,
        json!({"session":"web","mode":"paste","url":"https://example.com/auth"}),
    );
    wait(&mut rt, "the paste field is drawn", |rt| {
        rect_of(rt, session::SECRET).is_some()
    });
    assert!(element(&rt, NOTE_KEY).is_none() && !shows(&rt, SENTENCE));

    // Coming back to Google in the same dialog brings its sentence back,
    // above an empty field.
    press(&mut rt, add::BACK);
    wait(&mut rt, "back on the list after browser step", |rt| {
        rect_of(rt, add::SEARCH).is_some()
    });
    settle_clicks(&mut rt);
    pick(&mut rt, GOOGLE_KEY, "AI Studio");
    wait(&mut rt, "Google picked again", |rt| {
        picked(rt) == provider(GOOGLE_KEY) && continue_on(rt)
    });
    press(&mut rt, add::CONTINUE);
    let write = last_start();
    reply(&mut rt, write, json!({"session":"again","mode":"key"}));
    wait(&mut rt, "Google's key field again", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    assert!(rt.state.panes.sign_ins.secret.empty());
    assert_note_above_key_field(&rt);
    drop(rt);

    // A note that can't be shown as clean text is never drawn, and the key
    // step still opens and saves.
    for bad in [
        json!(""),
        Value::Null,
        json!(5),
        json!("line one\nline two"),
    ] {
        let mut catalog = note_catalog("desktop");
        catalog["result"]["providers"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == GOOGLE_KEY)
            .unwrap()["note"] = bad.clone();
        let mut rt = window_at(catalog, (980., 640.));
        open_key_step(&mut rt, GOOGLE_KEY, "AI Studio");
        assert!(
            element(&rt, NOTE_KEY).is_none(),
            "unreadable note drawn: {bad}"
        );
        assert!(
            rect_of(&rt, session::SECRET).is_some(),
            "{bad}: key field still drawn"
        );
        drop(rt);
    }
}
