//! The page a server is set up on, for both types: switching the type, the
//! paste field and Open file…, and what the fields of a server at an address
//! say. A pasted key goes only into the protected key field, and from there
//! only into the vault's create.

use alfonso_core::panes::catalog::add_server::dialog::Method;
use alfonso_core::panes::catalog::add_server::import::{UNREADABLE, UNSUPPORTED};
use alfonso_core::panes::catalog::add_server::stdio::choices;
use alfonso_core::panes::catalog::add_server::{HEADER_RULE, KEY_RULE, NAME_RULE, URL_RULE};
use alfonso_core::wire::connections::add_mcp;
use rune::FileDialogKind;

use super::*;

/// The recorded paste of one server with its key in a header.
fn with_header() -> String {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/connections-app-v1.17/paste-parse/inline-header.json"
    ))
    .unwrap();
    sample["paste"].to_string()
}

/// The key that sample holds, which is never drawn.
const VALUE: &str = "synthetic-example-not-a-secret";

/// Whether stdio is the type picked.
fn program(rt: &Runtime<App>) -> bool {
    opened(rt).unwrap().stdio.page().is_some()
}

/// Whether `key`, a type or a way to sign in, is the one picked.
fn picked(rt: &Runtime<App>, key: &str) -> bool {
    match key {
        keys::STDIO => program(rt),
        keys::HTTP => !program(rt),
        _ => super::super::WAYS
            .iter()
            .any(|(way, method)| *way == key && opened(rt).unwrap().core.method() == *method),
    }
}

/// The text the paste field holds: none, whatever was put in it.
fn pasted_text(rt: &Runtime<App>) -> &str {
    &opened(rt).unwrap().paste.text
}

#[test]
fn switching_the_type_keeps_what_was_typed_for_both() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = window();
        open(&mut rt);
        assert!(program(&rt) && picked(&rt, keys::STDIO), "{by:?}");
        type_into(&mut rt, keys::PROGRAM_NAME, "Notes index");
        type_into(&mut rt, keys::PROGRAM, "notes-index");
        by.press(&mut rt, keys::HTTP);
        wait(&mut rt, "the address", |rt| {
            rect_of(rt, keys::URL).is_some()
        });
        assert!(picked(&rt, keys::HTTP) && !picked(&rt, keys::STDIO));
        assert!(rect_of(&rt, keys::PROGRAM).is_none(), "{by:?}");
        type_into(&mut rt, keys::URL, URL);
        by.press(&mut rt, keys::KEY_WAY);
        paste_into(&mut rt, keys::KEY, SENTINEL);
        by.press(&mut rt, keys::STDIO);
        settle(&mut rt);
        let held = opened(&rt).unwrap();
        assert_eq!(held.stdio.form.name(), "Notes index", "{by:?}");
        assert_eq!(held.stdio.form.program(), "notes-index", "{by:?}");
        assert!(unseen(&rt, SENTINEL), "{by:?}");
        by.press(&mut rt, keys::HTTP);
        settle(&mut rt);
        let held = opened(&rt).unwrap();
        assert_eq!(held.core.url(), URL, "{by:?}");
        assert_eq!(held.core.method(), Method::Key, "{by:?}");
        assert_eq!(held.key.text, SENTINEL, "{by:?}: the key too");
        assert!(SENT.with_borrow(Vec::is_empty), "nothing was sent");
    }
}

#[test]
fn arrows_move_between_the_types_and_between_the_ways_to_sign_in() {
    let mut rt = window();
    open(&mut rt);
    wait(&mut rt, "the picked type has the keyboard", |rt| {
        focused(rt).as_deref() == Some(keys::STDIO)
    });
    for (arrow, at) in [
        (Key::Right, keys::HTTP),
        (Key::Left, keys::STDIO),
        (Key::Down, keys::HTTP),
    ] {
        key(&mut rt, arrow);
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some(at));
        assert!(picked(&rt, at), "{at}");
    }
    let first = keys::BROWSER.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, first.clone()));
    settle(&mut rt);
    for (arrow, at) in [
        (Key::Down, keys::KEY_WAY),
        (Key::Right, keys::NONE),
        (Key::Down, keys::BROWSER),
        (Key::Up, keys::NONE),
        (Key::Left, keys::KEY_WAY),
    ] {
        key(&mut rt, arrow);
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some(at));
        assert!(picked(&rt, at), "{at}");
    }
    // An arrow in a text field moves its caret alone.
    type_into(&mut rt, keys::URL, "https://docs.example.test");
    key(&mut rt, Key::Left);
    assert!(picked(&rt, keys::HTTP) && picked(&rt, keys::KEY_WAY));
}

/// Tab goes through the page from top to bottom.
#[test]
fn tab_goes_from_top_to_bottom() {
    let mut rt = crate::screen_tests::buttons::scene("add-server-stdio-filled", (1280., 800.));
    let start = keys::STDIO.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, start.clone()));
    settle(&mut rt);
    let mut order = Vec::new();
    for _ in 0..40 {
        let at = focused(&rt).expect("something has the keyboard");
        if order.contains(&at) {
            break;
        }
        order.push(at);
        key(&mut rt, Key::Tab);
        settle(&mut rt);
    }
    let place = |key: &str| {
        order
            .iter()
            .position(|one| one == key)
            .unwrap_or_else(|| panic!("{key} isn't among {order:?}"))
    };
    let expected = [
        keys::STDIO,
        keys::HTTP,
        keys::PASTE,
        keys::OPEN_FILE,
        keys::PROGRAM_NAME,
        keys::PROGRAM,
        keys::ADD_ARGUMENT,
        keys::WORKING_FOLDER,
        keys::CHOOSE_FOLDER,
        keys::ADD_VARIABLE,
        keys::CHANGE_SANDBOX,
        keys::ADVANCED,
        keys::CANCEL,
        keys::CONTINUE,
    ];
    assert!(
        expected.map(place).is_sorted(),
        "Tab goes another way: {order:?}"
    );
}

#[test]
fn a_pasted_key_goes_only_into_its_field_and_the_vaults_create() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = window();
        open(&mut rt);
        paste_into(&mut rt, keys::PASTE, &with_header());
        settle(&mut rt);
        assert!(!program(&rt), "{by:?}: the type is set");
        assert!(shows(&rt, "Filled in from the configuration: Team docs."));
        let form = opened(&rt).unwrap();
        assert_eq!(form.core.method(), Method::Key);
        assert_eq!(form.url.text, "https://docs.example.test/mcp");
        assert_eq!(form.name.text, "Team docs");
        assert_eq!(form.header.text, "X-API-Key");
        assert_eq!(form.key.text, VALUE, "{by:?}: the key field holds the key");
        assert_eq!(
            pasted_text(&rt),
            "",
            "{by:?}: the paste field holds nothing"
        );
        assert!(unseen(&rt, VALUE), "{by:?}: the page shows the key");
        by.press(&mut rt, keys::CONTINUE);
        wait(&mut rt, "the review", |rt| page(rt) == Some(Page::Review));
        by.press(&mut rt, keys::ADD);
        let creates = sent("apikey.create");
        assert_eq!(creates.len(), 1, "{by:?}");
        assert_eq!(creates[0]["params"]["key"], VALUE);
        assert_eq!(
            creates[0]["params"]["name"],
            add_mcp::key_name("https://docs.example.test/mcp").unwrap()
        );
        assert!(!all_sent().contains(VALUE), "{by:?}");
        assert!(unseen(&rt, VALUE), "{by:?}");
    }
}

#[test]
fn a_pasted_command_fills_the_program_and_keeps_its_secret_protected() {
    let mut rt = window();
    open(&mut rt);
    // From the other type: the paste picks this one.
    press(&mut rt, keys::HTTP);
    let command = format!("NOTES_TOKEN={SENTINEL} npx -y @acme/notes --folder \"My notes\"");
    paste_into(&mut rt, keys::PASTE, &command);
    settle(&mut rt);
    assert!(program(&rt));
    let held = &opened(&rt).unwrap().stdio;
    assert_eq!(held.form.name(), "notes");
    assert_eq!(held.form.program(), "npx");
    assert_eq!(
        held.form.args(),
        ["-y", "@acme/notes", "--folder", "My notes"]
    );
    let [fields] = held.fields.as_slice() else {
        panic!("one variable");
    };
    assert_eq!(fields.name.text, "NOTES_TOKEN");
    assert!(fields.secret);
    assert_eq!(fields.value.text, SENTINEL);
    assert_eq!(pasted_text(&rt), "");
    assert!(unseen(&rt, SENTINEL));
    assert!(shows(&rt, "Filled in from the configuration: notes."));
    // A URL then picks HTTP, and leaves the program as it was filled in.
    paste_into(&mut rt, keys::PASTE, "https://mcp.example.com/mcp");
    settle(&mut rt);
    let held = opened(&rt).unwrap();
    assert!(!program(&rt));
    assert_eq!(
        (held.url.text.as_str(), held.name.text.as_str()),
        ("https://mcp.example.com/mcp", "mcp.example.com")
    );
    assert_eq!(held.stdio.form.program(), "npx");
    assert!(SENT.with_borrow(Vec::is_empty), "pasting sends nothing");
}

/// The rows of several servers, one of which can't be installed.
fn several() -> String {
    json!({ "mcpServers": {
        "Notes": {
            "type": "stdio", "command": "notes", "env": { "TOKEN": SENTINEL },
            "access": "full", "folders": ["/"],
        },
        "Old": { "command": "old", "disabled": true, "env": { "TOKEN": SENTINEL } },
        "Docs": { "url": "https://docs.example.test/mcp", "headers": { "X-Key": SENTINEL } },
    } })
    .to_string()
}

#[test]
fn several_servers_are_listed_and_the_one_picked_fills_the_page() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = window();
        open(&mut rt);
        paste_into(&mut rt, keys::PASTE, &several());
        wait(&mut rt, "the servers", |rt| {
            rect_of(rt, &keys::entry(2)).is_some()
        });
        assert!(shows(&rt, words::CHOOSE_ENTRY));
        assert!(shows(&rt, UNSUPPORTED), "{by:?}: why one can't be picked");
        assert!(!enabled(&rt, &keys::entry(1)));
        assert!(unseen(&rt, SENTINEL), "{by:?}: no key shows");
        press(&mut rt, &keys::entry(1));
        assert_eq!(opened(&rt).unwrap().import.rows().len(), 3);
        by.press(&mut rt, &keys::entry(0));
        settle(&mut rt);
        assert!(
            rect_of(&rt, &keys::entry(0)).is_none(),
            "{by:?}: the list goes"
        );
        let held = &opened(&rt).unwrap().stdio;
        assert_eq!(held.form.program(), "notes", "{by:?}");
        let sandbox = held.form.sandbox();
        assert!(sandbox.picked().is_none() && sandbox.folders().is_empty());
        assert_eq!(focused(&rt).as_deref(), Some(keys::PASTE), "{by:?}");
        assert!(unseen(&rt, SENTINEL), "{by:?}");
        // The other one needs a new paste.
        paste_into(&mut rt, keys::PASTE, &several());
        settle(&mut rt);
        by.press(&mut rt, &keys::entry(2));
        settle(&mut rt);
        assert_eq!(opened(&rt).unwrap().key.text, SENTINEL, "{by:?}");
        assert!(unseen(&rt, SENTINEL), "{by:?}");
    }
}

/// Text that can't be read says so and is gone, and so is anything typed in
/// the paste field: it might be a key.
#[test]
fn the_paste_field_keeps_nothing() {
    let mut rt = window();
    open(&mut rt);
    let broken = format!("{{\"mcpServers\": {{\"A\": {{\"env\": {{\"K\": \"{SENTINEL}\"}}}}");
    paste_into(&mut rt, keys::PASTE, &broken);
    settle(&mut rt);
    assert!(shows(&rt, UNREADABLE));
    assert_eq!(pasted_text(&rt), "");
    assert!(unseen(&rt, SENTINEL));
    type_into(&mut rt, keys::PASTE, SENTINEL);
    settle(&mut rt);
    assert_eq!(pasted_text(&rt), "");
    assert!(unseen(&rt, SENTINEL));
    assert!(opened(&rt).unwrap().stdio.form.program().is_empty());
}

#[test]
fn a_file_picker_that_cannot_open_says_so_below_the_paste_field() {
    let mut rt = window();
    open(&mut rt);
    press(&mut rt, keys::OPEN_FILE);
    assert_eq!(rt.file_dialog().unwrap().0, FileDialogKind::Open);
    press(&mut rt, keys::OPEN_FILE);
    let words = "The file picker couldn’t open. Try again.";
    wait(&mut rt, "the file picker failure", |rt| shows(rt, words));
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    press(&mut rt, keys::OPEN_FILE);
    wait(&mut rt, "the reopened picker without the failure", |rt| {
        rt.file_dialog().is_some() && !shows(rt, words)
    });
}

#[test]
fn a_file_fills_the_page_and_a_late_one_leaves_the_newer_paste_alone() {
    let folder = std::env::temp_dir().join(format!("alfonso-add-server-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("config.toml");
    std::fs::write(
        &file,
        "model = \"x\"\n\n[mcp_servers.notes]\ncommand = \"notes\"\nargs = [\"--local\"]\n",
    )
    .unwrap();
    let mut rt = window();
    open(&mut rt);
    let ask = |rt: &mut Runtime<App>| {
        press(rt, keys::OPEN_FILE);
        let (kind, _) = rt.file_dialog().expect("the file chooser opens");
        assert_eq!(kind, FileDialogKind::Open);
    };
    ask(&mut rt);
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    wait(&mut rt, "the file's server", |rt| {
        shows(rt, "Filled in from the configuration: notes.")
    });
    assert_eq!(opened(&rt).unwrap().stdio.form.args(), ["--local"]);
    // One chosen before the person pasted something else is passed over.
    ask(&mut rt);
    paste_into(&mut rt, keys::PASTE, "https://mcp.example.com/mcp");
    rt.resolve_file_dialog(Some(file.clone())).unwrap();
    settle(&mut rt);
    assert!(!program(&rt), "the newer paste stays");
    // So is one that comes once the page has gone on.
    ask(&mut rt);
    press(&mut rt, keys::CONTINUE);
    wait(&mut rt, "the review", |rt| page(rt) == Some(Page::Review));
    rt.resolve_file_dialog(Some(file)).unwrap();
    settle(&mut rt);
    assert_eq!(page(&rt), Some(Page::Review));
    assert!(!program(&rt));
    let _ = std::fs::remove_dir_all(folder);
}

/// A field says what is wrong once it was left, and an empty one only once
/// Continue is pressed, which then leads to the first of them.
#[test]
fn an_address_says_what_is_wrong_once_left_or_on_continue() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = window();
        open(&mut rt);
        by.press(&mut rt, keys::HTTP);
        type_into(&mut rt, keys::URL, "http://docs.example.test/mcp");
        assert!(!shows(&rt, URL_RULE), "{by:?}: not while it is typed");
        leave_field(&mut rt);
        assert!(shows(&rt, URL_RULE), "{by:?}");
        assert_eq!(opened(&rt).unwrap().name.text, "docs.example.test");
        by.press(&mut rt, keys::KEY_WAY);
        assert!(!shows(&rt, HEADER_RULE) && !shows(&rt, KEY_RULE));
        by.press(&mut rt, keys::CONTINUE);
        settle(&mut rt);
        assert_eq!(page(&rt), Some(Page::Form), "{by:?}");
        assert!(shows(&rt, HEADER_RULE) && shows(&rt, KEY_RULE), "{by:?}");
        assert!(!shows(&rt, NAME_RULE), "{by:?}: the host named it");
        assert_eq!(focused(&rt).as_deref(), Some(keys::URL), "{by:?}");
        assert!(SENT.with_borrow(Vec::is_empty));
    }
}

/// Return in the last field, or in any other, goes nowhere and sends nothing.
#[test]
fn return_in_a_field_does_not_go_on() {
    let mut rt = window();
    open(&mut rt);
    press(&mut rt, keys::HTTP);
    type_into(&mut rt, keys::URL, URL);
    press(&mut rt, keys::KEY_WAY);
    type_into(&mut rt, keys::HEADER, "X-API-Key");
    paste_into(&mut rt, keys::KEY, SENTINEL);
    key(&mut rt, Key::Enter);
    settle(&mut rt);
    assert_eq!(page(&rt), Some(Page::Form));
    press(&mut rt, keys::STDIO);
    for field in [keys::PROGRAM_NAME, keys::PROGRAM, keys::WORKING_FOLDER] {
        type_into(&mut rt, field, "notes");
        key(&mut rt, Key::Enter);
        settle(&mut rt);
    }
    assert!(opened(&rt).is_some_and(super::super::Opened::sets_up));
    assert!(SENT.with_borrow(Vec::is_empty));
}

/// In the smallest window the head and the foot stay whole in sight and the
/// parts between them scroll.
#[test]
fn the_page_scrolls_between_its_head_and_foot_in_a_small_window() {
    let mut rt = crate::screen_tests::buttons::scene("add-server-stdio-filled", (980., 640.));
    let whole = |rt: &Runtime<App>, key: &str| {
        let part = element(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        assert_eq!(part.visible, part.rect, "{key}");
    };
    for reached in [keys::STDIO, keys::CHANGE_SANDBOX, keys::ADVANCED] {
        rt.update(move |_, tx| tx.scroll_into_view(reached));
        settle(&mut rt);
        whole(&rt, crate::dialog::HEAD);
        whole(&rt, crate::dialog::FOOT);
        whole(&rt, keys::CANCEL);
        whole(&rt, keys::CONTINUE);
        assert!(in_sight(&rt, reached), "{reached} scrolls into sight");
    }
    assert!(
        !in_sight(&rt, keys::STDIO),
        "the page is taller than its room"
    );
    assert!(shows(
        &rt,
        choices::can_read(alfonso_core::wire::mcp_adapter::Access::FoldersInternet).unwrap()
    ));
}

/// The command list offers it by the words the Catalog and Settings use.
#[test]
fn the_command_list_opens_the_page() {
    let mut rt = window();
    rt.update(|s, _| crate::panes::commands::open(s, crate::state::FIRST));
    settle(&mut rt);
    key(&mut rt, Key::Text(words::ENTRY.into()));
    settle(&mut rt);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the page", |rt| rect_of(rt, keys::STDIO).is_some());
    wait(&mut rt, "the picked type has the keyboard", |rt| {
        focused(rt).as_deref() == Some(keys::STDIO)
    });
}
