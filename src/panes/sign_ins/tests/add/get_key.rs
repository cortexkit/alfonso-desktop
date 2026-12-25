//! The "Get a key" link beside a key field: where it stands, what a press
//! opens, what it leaves alone, and when it is not drawn.

use super::*;
use crate::panes::document::outside::Action;
use crate::panes::sign_ins::key_form;
use rune::Mods;

const GITHUB: &str = "apikey:github";
const GITHUB_URL: &str = "https://github-keys.example/new?scope=read";
const OPENAI: &str = "apikey:openai";
const OPENAI_URL: &str = "https://openai-keys.example/api-keys";
const STORE: &str = "tokenkey:appstoreconnect";
const STORE_URL: &str = "https://store-keys.example/api";
const TYPED: &str = "typed-key-value-in-the-form-and-kept";

/// The recorded catalog carrying `key_url`, after `change` on its providers.
fn key_catalog(change: impl FnOnce(&mut Value)) -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/login-warning-v1/login-providers.json"
    ))
    .unwrap();
    let mut catalog = sample["cases"]["desktop"]["body"].clone();
    change(&mut catalog["result"]["providers"]);
    catalog
}

fn row_mut<'a>(providers: &'a mut Value, id: &str) -> &'a mut Value {
    providers
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("the recorded catalog lists {id}"))
}

/// Sign-ins & keys in a window of `size` with `catalog`, a browser-way-out
/// recorder and a vault route recorder.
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

/// What the presses opened through the app's one guarded way out, in order.
fn opened_urls(rt: &Runtime<App>) -> Vec<String> {
    rt.state
        .documents
        .outside
        .as_ref()
        .expect("the window records outside actions")
        .iter()
        .map(|action| match action {
            Action::Web(url) => url.clone(),
            other => panic!("an unexpected outside action: {other:?}"),
        })
        .collect()
}

fn link_key() -> String {
    key_form::link_key(session::SECRET)
}

fn no_get_a_key(rt: &Runtime<App>) {
    assert!(element(rt, &link_key()).is_none(), "the link is drawn");
    assert!(!shows(rt, key_form::GET_A_KEY_WORDS), "Get a key is shown");
}

/// Picks `id` in the open Add dialog as a search for `query` leaves it.
fn pick_entry(rt: &mut Runtime<App>, id: &str, query: &str) {
    let query = query.to_owned();
    let id = id.to_owned();
    rt.update(move |s, _| {
        s.panes.sign_ins.add = Some(add::Picker::scene(&query, Some(Pick::Provider(id)), false));
    });
    rt.frame(0.);
}

/// Opens Add, picks catalog entry `id` through search and its row, continues
/// to the vault's key step and answers it with a live key session.
fn open_key_step(rt: &mut Runtime<App>, id: &str, search: &str) {
    open(rt);
    pick_entry(rt, id, search);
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

/// Opens Add's several-values form for App Store Connect, which sends nothing.
fn open_store_form(rt: &mut Runtime<App>) {
    open(rt);
    pick_entry(rt, STORE, "App Store");
    wait(
        rt,
        "App Store Connect is picked and Continue offered",
        |rt| picked(rt) == provider(STORE) && continue_on(rt),
    );
    press(rt, add::CONTINUE);
    wait(rt, "the fields form opened", |rt| {
        rect_of(rt, &create::value_key(0)).is_some()
    });
    assert!(writes().is_empty(), "opening the form sent a write");
    settle_clicks(rt);
}

fn assert_typed_kept(rt: &Runtime<App>, expected: &str) {
    assert_eq!(rt.state.panes.sign_ins.secret.text.text, expected);
    assert!(rt.state.panes.sign_ins.secret.text.is_secure());
    assert!(
        !rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(expected)),
        "the typed key is never drawn as words"
    );
    assert!(shown(rt), "the dialog is still open");
    assert!(
        rect_of(rt, session::SECRET).is_some(),
        "the key field is still shown"
    );
    assert_eq!(
        writes(),
        [WriteKind::Start],
        "opening the page sent nothing to the vault"
    );
}

#[test]
fn get_a_key_opens_exactly_that_address_once_by_pointer_and_keeps_the_form() {
    let mut catalog = key_catalog(|_| {});
    row_mut(&mut catalog["result"]["providers"], GITHUB)["key_url"] = json!(GITHUB_URL);
    let mut rt = window_at(catalog, (980., 640.));
    open_key_step(&mut rt, GITHUB, "github");

    let link = link_key();
    let drawn = element(&rt, &link).expect("Get a key is drawn");
    assert_eq!(drawn.role, "link");
    assert_eq!(
        drawn.label.as_deref(),
        Some("Get a key for GitHub, opens in the browser")
    );
    assert!(drawn.focusable && !drawn.disabled);
    assert!(shows(&rt, "Get a key"));

    rt.paste_content(ClipboardContent::new(TYPED));
    rt.frame(0.);
    assert_typed_kept(&rt, TYPED);

    // The link stands on the key field's label line, at the line's right end.
    let [lx, ly, lw, lh] = rect_of(&rt, &link).unwrap();
    let [fx, fy, fw, fh] = rect_of(&rt, session::SECRET).unwrap();
    let [sx, _, sw, _] = rect_of(&rt, SURFACE).unwrap();
    assert!(((ly + lh / 2.) - (fy + fh / 2.)).abs() < 2., "same line");
    assert!(
        fx + fw <= lx + 0.5,
        "after the field: {fx}..{} vs {lx}",
        fx + fw
    );
    assert!(lx + lw <= sx + sw, "inside the dialog's right edge");
    assert!(sx + sw - (lx + lw) < 32., "at the line's right end");

    press(&mut rt, &link);
    assert_eq!(opened_urls(&rt), vec![GITHUB_URL]);
    assert_typed_kept(&rt, TYPED);

    // Once per press: a second, separate press opens it once more.
    settle_clicks(&mut rt);
    press(&mut rt, &link);
    assert_eq!(opened_urls(&rt), vec![GITHUB_URL, GITHUB_URL]);
    assert_typed_kept(&rt, TYPED);
}

#[test]
fn get_a_key_is_reached_by_tab_after_the_field_and_works_by_return_and_space() {
    let mut catalog = key_catalog(|_| {});
    row_mut(&mut catalog["result"]["providers"], OPENAI)["key_url"] = json!(OPENAI_URL);
    let mut rt = window_at(catalog, (980., 640.));
    open_key_step(&mut rt, OPENAI, "OpenAI (API");
    rt.paste_content(ClipboardContent::new(TYPED));
    rt.frame(0.);

    let link = link_key();
    assert_eq!(
        element(&rt, &link).and_then(|e| e.label),
        Some("Get a key for OpenAI (API Key), opens in the browser".into())
    );
    assert_eq!(focused(&rt).as_deref(), Some(session::SECRET));

    key(&mut rt, Key::Tab);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(link.as_str()),
        "Tab from the field reaches Get a key"
    );
    assert!(
        element(&rt, &link).is_some_and(|e| e.focus_visible),
        "the link shows keyboard focus"
    );

    key(&mut rt, Key::Enter);
    assert_eq!(opened_urls(&rt), vec![OPENAI_URL], "Return opens once");
    assert_eq!(focused(&rt).as_deref(), Some(link.as_str()));
    assert_typed_kept(&rt, TYPED);

    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        opened_urls(&rt),
        vec![OPENAI_URL, OPENAI_URL],
        "Space opens once"
    );
    assert_typed_kept(&rt, TYPED);

    // Shift+Tab goes straight back to the field it belongs to.
    rt.key(rune::KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(0.);
    assert_eq!(focused(&rt).as_deref(), Some(session::SECRET));

    // Shift+Tab then Tab again walks field to link and back without opening.
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(link.as_str()));
    assert_typed_kept(&rt, TYPED);
    assert_eq!(opened_urls(&rt).len(), 2, "no extra page was opened");
}

#[test]
fn a_row_without_a_usable_key_url_shows_no_link_and_keeps_the_field_row() {
    // Add's browser step draws its callback field through the same row builder
    // and never offers a link on it: the reference for a field row without a link.
    let mut reference = window_at(key_catalog(|_| {}), (980., 640.));
    open(&mut reference);
    pick_entry(&mut reference, "chatgpt:openai", "ChatGPT");
    wait(&mut reference, "entry picked and Continue offered", |rt| {
        picked(rt) == provider("chatgpt:openai") && continue_on(rt)
    });
    press(&mut reference, add::CONTINUE);
    assert_eq!(started(), [json!("chatgpt:openai")]);
    let write = last_start();
    reply(
        &mut reference,
        write,
        json!({"session":"cb","mode":"paste","url":"https://example.com/auth"}),
    );
    wait(&mut reference, "callback field drawn", |rt| {
        rect_of(rt, session::SECRET).is_some()
    });
    let reference_shape = row_shape(&reference, words::CALLBACK);

    for (name, member) in [
        ("absent", None),
        ("null", Some(Value::Null)),
        (
            "plain http",
            Some(json!("http://openai-keys.example/api-keys")),
        ),
        (
            "with a password",
            Some(json!("https://u:p@example.com/keys")),
        ),
        ("a number", Some(json!(7))),
    ] {
        let mut catalog = key_catalog(|_| {});
        let providers = &mut catalog["result"]["providers"];
        let row = row_mut(providers, "apikey:deepseek");
        match member {
            None => {
                row.as_object_mut().unwrap().remove("key_url");
            }
            Some(value) => row["key_url"] = value,
        }
        let mut rt = window_at(catalog, (980., 640.));
        open_key_step(&mut rt, "apikey:deepseek", "DeepSeek");
        no_get_a_key(&rt);
        assert!(
            !rt.elements().iter().any(|e| !e.exiting && e.role == "link"),
            "{name}: a link role is drawn"
        );

        // Same label column and field box as a field row without a link.
        let shape = row_shape(&rt, words::API_KEY);
        for (i, what) in [
            (0, "label x"),
            (1, "label width"),
            (2, "field x"),
            (3, "field width"),
            (4, "field height"),
        ] {
            assert!(
                (shape[i] - reference_shape[i]).abs() < 0.5,
                "{name}: {what} {} differs from no-link row {}",
                shape[i],
                reference_shape[i]
            );
        }
    }
}

/// The label's left edge and width, and the field's left edge, width and
/// height, in window points.
fn row_shape(rt: &Runtime<App>, label_text: &str) -> [f32; 5] {
    let [lx, _, lw, _] = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(label_text))
        .map(|e| e.rect)
        .expect("the field label is drawn");
    let [fx, _, fw, fh] = rect_of(rt, session::SECRET).unwrap();
    [lx, lw, fx, fw, fh]
}

#[test]
fn app_store_connects_form_shows_the_link_only_when_the_service_gives_an_address() {
    // Recorded as sent: App Store Connect lists fields and no address.
    let mut rt = window_at(key_catalog(|_| {}), (980., 640.));
    open_store_form(&mut rt);
    let store_link = key_form::link_key(&create::value_key(0));
    assert!(rect_of(&rt, &create::value_key(0)).is_some());
    assert!(
        element(&rt, &store_link).is_none(),
        "no link without key_url"
    );
    assert!(!shows(&rt, key_form::GET_A_KEY_WORDS));
    assert!(shows(&rt, "Private key (.p8)"));
    drop(rt);

    // When the service gives an address, one link stands on the first
    // field's label line, and opening it leaves every value typed alone.
    let catalog = key_catalog(|providers| {
        row_mut(providers, STORE)["key_url"] = json!(STORE_URL);
    });
    let mut rt = window_at(catalog, (980., 640.));
    open_store_form(&mut rt);
    assert_eq!(
        element(&rt, &store_link).and_then(|e| e.label),
        Some("Get a key for App Store Connect, opens in the browser".into())
    );
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(key_form::GET_A_KEY_WORDS))
            .count(),
        1,
        "one link for the whole form, not one per field"
    );

    let first_field = create::value_key(0);
    press(&mut rt, &first_field);
    rt.paste_content(ClipboardContent::new("issuer-value-typed"));
    rt.frame(0.);
    let typed_text = |rt: &Runtime<App>| match rt.state.panes.sign_ins.create.as_ref() {
        Some(create::Form::Fields(form)) => match &form.values.values[0] {
            key_form::Value::Text(edit) => edit.text.clone(),
            key_form::Value::File { .. } => panic!("field 0 is a text field"),
        },
        _ => panic!("the fields form is open"),
    };
    assert_eq!(typed_text(&rt), "issuer-value-typed");

    settle_clicks(&mut rt);
    press(&mut rt, &store_link);
    assert_eq!(opened_urls(&rt), vec![STORE_URL]);
    assert_eq!(typed_text(&rt), "issuer-value-typed");
    assert!(rect_of(&rt, &first_field).is_some(), "the form stays open");
    assert!(writes().is_empty(), "nothing was sent to the vault");
}

#[test]
fn a_long_provider_name_keeps_the_link_in_sight_at_a_narrow_width() {
    let long_name = format!("GitHub{}", "VeryLongUnbrokenProviderName".repeat(6));
    for size in [(560., 500.), (700., 540.)] {
        let long_for_catalog = long_name.clone();
        let catalog = key_catalog(|providers| {
            row_mut(providers, GITHUB)["display_name"] = json!(long_for_catalog);
        });
        let mut rt = window_at(catalog, size);
        open_key_step(&mut rt, GITHUB, "GitHub");

        let link = link_key();
        let drawn = element(&rt, &link).expect("the link is drawn");
        assert_eq!(
            drawn.label,
            Some(format!("Get a key for {long_name}, opens in the browser"))
        );
        let [lx, _, lw, lh] = rect_of(&rt, &link).unwrap();
        let [fx, _, fw, _] = rect_of(&rt, session::SECRET).unwrap();
        let [sx, _, sw, _] = rect_of(&rt, SURFACE).unwrap();
        assert!(lw > 40. && lh > 0., "{size:?}: link keeps its width: {lw}");
        assert!(
            lx >= sx - 0.5,
            "{size:?}: link is not pushed out left: {lx}"
        );
        assert!(
            lx + lw <= sx + sw + 0.5,
            "{size:?}: link is not pushed out right: {} vs {}",
            lx + lw,
            sx + sw
        );
        assert!(fw > 40., "{size:?}: the field keeps room to type: {fw}");
        assert!(
            fx + fw <= lx + 0.5,
            "{size:?}: field and link don't overlap: {} vs {lx}",
            fx + fw
        );
        assert!(
            element(&rt, &link).is_some_and(|e| e.visible[2] > 0. && e.visible[3] > 0.),
            "{size:?}: link is clipped out of sight"
        );
    }
}
