//! The variables' rows: a secret lives in its protected field alone, and is
//! erased whenever it stops being one.

use super::*;

/// Adds a variable and names it `name`.
fn add(rt: &mut Runtime<App>, by: By, name: &str) -> u64 {
    by.press(rt, keys::ADD_VARIABLE);
    wait(rt, "the new row's name takes the keyboard", |rt| {
        program(rt)
            .fields
            .last()
            .is_some_and(|one| focused(rt) == Some(keys::variable_name(one.id)))
    });
    let id = program(rt).fields.last().unwrap().id;
    type_into(rt, &keys::variable_name(id), name);
    id
}

/// What the row numbered `id` holds in its value's field.
fn value(rt: &Runtime<App>, id: u64) -> &str {
    let fields = &program(rt).fields;
    &fields.iter().find(|one| one.id == id).unwrap().value.text
}

#[test]
fn a_secret_never_shows_and_unticking_erases_it() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = filled();
        let id = add(&mut rt, by, "NOTES_TOKEN");
        assert!(
            program(&rt).fields[0].secret,
            "{by:?}: secret from the start"
        );
        assert!(!program(&rt).may_review(), "{by:?}: no value yet");
        paste_into(&mut rt, &keys::variable_value(id, true), SENTINEL);
        assert_eq!(value(&rt, id), SENTINEL);
        assert!(program(&rt).may_review(), "{by:?}");
        assert!(unseen(&rt, SENTINEL), "{by:?}");
        let held = format!("{:?}", program(&rt).variables);
        assert!(!held.contains(SENTINEL), "{by:?}: core never holds it");
        // Only the person's click makes it plain, and it comes out empty.
        by.press(&mut rt, &keys::variable_secret(id));
        settle(&mut rt);
        assert_eq!(value(&rt, id), "", "{by:?}: erased");
        assert!(!program(&rt).may_review(), "{by:?}");
        type_into(&mut rt, &keys::variable_value(id, false), "eu-north");
        assert!(!unseen(&rt, "eu-north"), "{by:?}: a plain value shows");
        assert_eq!(
            program(&rt).variables.rows()[0].value(),
            Some("eu-north"),
            "{by:?}"
        );
        // Ticked again, the value goes into the protected field.
        by.press(&mut rt, &keys::variable_secret(id));
        settle(&mut rt);
        assert_eq!(value(&rt, id), "eu-north", "{by:?}");
        assert!(unseen(&rt, "eu-north"), "{by:?}");
        only_read(&rt);
    }
}

#[test]
fn a_row_says_what_is_wrong_with_it_and_an_empty_one_goes() {
    let mut rt = filled();
    let first = add(&mut rt, By::Pointer, "A=B");
    assert!(!shows(&rt, variables::NAME_RULE), "not while it is typed");
    leave_field(&mut rt);
    assert!(shows(&rt, variables::NAME_RULE));
    retype(&mut rt, &keys::variable_name(first), "NAME");
    press(&mut rt, keys::ADD_VARIABLE);
    let second = program(&rt).fields[1].id;
    type_into(&mut rt, &keys::variable_name(second), "NAME");
    leave_field(&mut rt);
    assert!(shows(&rt, variables::SAME_NAME));
    press(&mut rt, keys::ADD_VARIABLE);
    let third = program(&rt).fields[2].id;
    press(&mut rt, &keys::remove_variable(first));
    assert_eq!(focused(&rt), Some(keys::variable_name(second)), "the next");
    assert!(!shows(&rt, variables::SAME_NAME));
    press(&mut rt, &keys::remove_variable(third));
    assert_eq!(focused(&rt).as_deref(), Some(keys::ADD_VARIABLE));
    // Continue takes a row left entirely empty away, and says of the other
    // that it has no value.
    press(&mut rt, keys::ADD_VARIABLE);
    assert_eq!(program(&rt).fields.len(), 2);
    assert!(!shows(&rt, variables::VALUE_EMPTY), "nothing is said yet");
    press(&mut rt, keys::CONTINUE);
    settle(&mut rt);
    assert_eq!(shown(&rt), Some(Stdio::Form));
    assert_eq!(program(&rt).fields.len(), 1);
    assert_eq!(program(&rt).variables.rows().len(), 1);
    assert!(shows(&rt, variables::VALUE_EMPTY));
    assert_eq!(focused(&rt), Some(keys::variable_value(second, true)));
}

#[test]
fn a_computer_that_keeps_no_secret_erases_the_typed_and_the_imported_ones() {
    for imported in [false, true] {
        let mut rt = filled();
        if imported {
            let file = json!({ "mcpServers": { "Notes index": {
                "command": "notes-index", "env": { "NOTES_TOKEN": SENTINEL },
            } } });
            paste_into(&mut rt, keys::PASTE, &file.to_string());
            settle(&mut rt);
        } else {
            let id = add(&mut rt, By::Pointer, "NOTES_TOKEN");
            paste_into(&mut rt, &keys::variable_value(id, true), SENTINEL);
        }
        let id = program(&rt).fields[0].id;
        assert_eq!(value(&rt, id), SENTINEL, "imported: {imported}");
        // A new link: until its status is read the value stays protected.
        relink(&mut rt, Some(2));
        assert_eq!(asked(&rt, "config.status"), 2, "the status is read again");
        answer_list(&mut rt, RECORDED);
        answer_settings(&mut rt, Some(show_of(&[])));
        answer(&mut rt, "connections.overview", overview(Vec::new()));
        assert_eq!(value(&rt, id), SENTINEL);
        assert!(unseen(&rt, SENTINEL));
        assert!(!program(&rt).may_review(), "the status is unread");
        answer_status(&mut rt, None);
        assert!(shows(&rt, variables::SECRETS_UNCHECKED));
        assert_eq!(value(&rt, id), SENTINEL, "a failed read erases nothing");
        assert!(!program(&rt).may_review());
        press(&mut rt, keys::TRY_SECRETS);
        settle(&mut rt);
        assert_eq!(asked(&rt, "config.status"), 3);
        answer_status(&mut rt, Some("unstamped"));
        assert!(shows(&rt, variables::NO_SECRETS));
        assert_eq!(value(&rt, id), "", "imported: {imported}: erased");
        assert!(!program(&rt).fields[0].secret);
        assert_eq!(program(&rt).variables.rows()[0].value(), Some(""));
        assert!(!program(&rt).may_review(), "its value is needed anew");
        let secret = element(&rt, &keys::variable_secret(id)).unwrap();
        assert!(secret.disabled && !secret.focusable);
        press(&mut rt, &keys::variable_secret(id));
        assert!(!program(&rt).fields[0].secret, "it can't be ticked");
        // A later link that can keep one makes the empty row a secret again.
        relink(&mut rt, Some(3));
        answer_status(&mut rt, Some("stamped"));
        assert!(program(&rt).fields[0].secret);
        assert_eq!(value(&rt, id), "");
        assert!(unseen(&rt, SENTINEL));
        only_read(&rt);
    }
}

#[test]
fn a_name_or_a_count_the_vault_takes_no_key_for_is_refused() {
    let mut rt = filled();
    let id = add(&mut rt, By::Pointer, "TOKEN");
    paste_into(&mut rt, &keys::variable_value(id, true), SENTINEL);
    retype(&mut rt, keys::PROGRAM_NAME, "GW notes");
    assert!(shows(&rt, variables::NAME_HOLDS_NO_KEY), "beside the rows");
    assert!(!program(&rt).may_review());
    // Without a secret the name is free to hold it.
    press(&mut rt, &keys::variable_secret(id));
    type_into(&mut rt, &keys::variable_value(id, false), "plain");
    assert!(!shows(&rt, variables::NAME_HOLDS_NO_KEY));
    assert!(program(&rt).may_review());
    // A secret again under another name, where the other programs name 31
    // keys already, and then 32.
    press(&mut rt, &keys::variable_secret(id));
    retype(&mut rt, keys::PROGRAM_NAME, "Notes");
    for (link, used, fits) in [(2, 31, true), (3, 32, false)] {
        relink(&mut rt, Some(link));
        answer_list(&mut rt, RECORDED);
        answer(&mut rt, "connections.overview", overview(Vec::new()));
        answer_status(&mut rt, Some("stamped"));
        let servers = (0..used).map(|at| {
            let key = json!({ "vault_ref": format!("apikey:mcp-env-tool-{at}:TOKEN") });
            let env = json!({ "TOKEN": { "credential_ref": key } });
            let server = json!({ "command": "tool", "access": "full", "env": env });
            (format!("tool-{at}"), server)
        });
        answer_settings(&mut rt, Some(show_with(servers.collect())));
        assert_eq!(shows(&rt, variables::TOO_MANY_KEYS), !fits, "{used} keys");
        assert_eq!(program(&rt).may_review(), fits, "{used} keys");
    }
}

#[test]
fn closing_the_dialog_drops_every_secret_with_it() {
    let mut rt = filled();
    let id = add(&mut rt, By::Pointer, "TOKEN");
    paste_into(&mut rt, &keys::variable_value(id, true), SENTINEL);
    rt.update(crate::dialog::close);
    settle(&mut rt);
    open(&mut rt);
    settle(&mut rt);
    answer_all(&mut rt);
    assert!(program(&rt).fields.is_empty());
    assert!(unseen(&rt, SENTINEL));
}
