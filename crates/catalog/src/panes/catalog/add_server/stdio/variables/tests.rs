//! The variables page without a window: names, what is secret, when a secret
//! can be kept, and when a key kept before is used again.

use serde_json::{Map, Value, json};
use subc_client_rs::CallError;
use subc_control::config::ConfigStatus;
use zeroize::Zeroizing;

use super::super::super::import::{Chosen, Import};
use super::*;

const SLUG: &str = "notes";
const INCARNATION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_INCARNATION: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// The state Subconscious recorded for a computer where approval is on.
fn stamped() -> ConfigStatus {
    let sample: Value = serde_json::from_slice(fixture_bytes!(
        "config-settings-v1/project-status-root-io.json"
    ))
    .unwrap();
    serde_json::from_value(sample["reply"]["status"].clone()).unwrap()
}

fn state(word: &str) -> ConfigStatus {
    let mut status = stamped();
    status.state = word.into();
    status
}

fn answer(variables: &mut Variables, status: Option<&ConfigStatus>) -> bool {
    let asked = variables.ask_status();
    variables.status_answered(asked, status).changed
}

/// A page on a computer that can keep secrets.
fn page() -> Variables {
    let mut variables = Variables::default();
    assert!(answer(&mut variables, Some(&stamped())));
    variables
}

fn secret(variables: &mut Variables, name: &str, text: &str) -> RowId {
    let id = variables.add();
    variables.edit_name(id, name);
    assert!(variables.key_edited(id, text));
    id
}

fn plain(variables: &mut Variables, name: &str, value: &str) -> RowId {
    let id = variables.add();
    variables.edit_name(id, name);
    variables.set_secret(id, false);
    variables.edit_value(id, value);
    id
}

fn check(variables: &Variables) -> Result<Vec<Variable>, Blocked> {
    variables.check(SLUG, &Map::new())
}

fn row(variables: &Variables, id: RowId) -> &Row {
    variables.rows().iter().find(|row| row.id() == id).unwrap()
}

/// The vault's list holding `keys`, each as its id and its incarnation, which
/// another key kept later under the same id doesn't share.
fn listed(keys: &[(&str, &str)]) -> Vec<u8> {
    let rows: Vec<Value> = keys
        .iter()
        .map(|(id, incarnation)| {
            json!({
                "groups": [], "id": id, "incarnation": incarnation, "kind": "api_key",
                "name": id, "permissions": [], "setup": [], "status": { "state": "ok" },
            })
        })
        .collect();
    serde_json::to_vec(&json!({ "result": { "rows": rows } })).unwrap()
}

fn vault_answers(variables: &mut Variables, keys: &[(&str, &str)]) {
    let asked = variables.ask_vault();
    variables.vault_answered(asked, Ok(&listed(keys)));
}

/// The one variable of the page as a press that stopped left its key.
fn stop(variables: &mut Variables, saved: Saved, receipt: Option<Receipt>) {
    let reviewed = check(variables).unwrap();
    let [variable] = reviewed.as_slice() else {
        panic!("one variable");
    };
    let (Source::New { vault_name } | Source::Kept { vault_name, .. }) = &variable.source else {
        panic!("a secret");
    };
    variables.stopped(&[KeyFate {
        row: variable.row,
        revision: variable.revision,
        vault_name: vault_name.clone(),
        saved,
        receipt,
    }]);
}

/// A page whose one secret, TOKEN, was kept and not used.
fn kept() -> (Variables, RowId) {
    let mut variables = page();
    let id = secret(&mut variables, "TOKEN", "one");
    let receipt = Receipt::for_test("apikey:mcp-env-notes:TOKEN", INCARNATION);
    stop(&mut variables, Saved::NotUsed, Some(receipt));
    (variables, id)
}

#[test]
fn a_new_row_is_secret_and_only_the_persons_click_makes_it_plain() {
    let mut variables = page();
    let id = secret(&mut variables, "TOKEN", "typed as a secret");
    assert!(row(&variables, id).secret());
    assert_eq!(row(&variables, id).value(), None);
    // Typing in the plain field can't reach a secret row, nor the reverse.
    assert!(!variables.edit_value(id, "x"));

    let field = variables.set_secret(id, false).expect("it changed");
    assert_eq!(*field, "", "the protected field is emptied");
    assert_eq!(row(&variables, id).value(), Some(""), "nothing shows");
    assert_eq!(check(&variables), Err(Blocked::ValueEmpty(id)));
    assert!(!variables.key_edited(id, "x"));
    assert_eq!(variables.set_secret(id, false), None, "it already is");

    // Ticking it again takes the value along, out of sight.
    variables.edit_value(id, "eu");
    let field = variables.set_secret(id, true).expect("it changed");
    assert_eq!(*field, "eu");
    assert!(row(&variables, id).secret());
    assert_eq!(row(&variables, id).value(), None);
    assert!(check(&variables).is_ok());
}

#[test]
fn a_variables_name_is_held_to_the_schemas_rule_and_is_the_only_one() {
    let mut variables = page();
    let first = plain(&mut variables, "REGION", "eu");
    let id = plain(&mut variables, "", "x");
    assert_eq!(check(&variables), Err(Blocked::NameEmpty(id)));
    assert_eq!(Blocked::NameEmpty(id).words(), Some(NAME_EMPTY));
    for name in ["A=B", "=", "A\0B"] {
        variables.edit_name(id, name);
        assert_eq!(check(&variables), Err(Blocked::Name(id)), "{name:?}");
    }
    assert_eq!(
        Blocked::Name(id).words(),
        Some("A variable\u{2019}s name can\u{2019}t have an equals sign in it.")
    );
    variables.edit_name(id, "REGION");
    assert_eq!(check(&variables), Err(Blocked::SameName(id)));
    assert_eq!(
        Blocked::SameName(id).words(),
        Some("Another variable already has this name. Choose another name.")
    );
    assert_eq!(Blocked::SameName(id).row(), Some(id));
    // Letter case makes another name, as it does for the program.
    variables.edit_name(id, "region");
    assert!(check(&variables).is_ok());
    variables.edit_name(id, "REGION");
    assert!(variables.remove(first));
    assert!(!variables.remove(first));
    assert!(check(&variables).is_ok());
}

#[test]
fn an_empty_value_stops_the_review_and_hides_no_other_problem() {
    let mut variables = page();
    let id = plain(&mut variables, "REGION", "");
    assert_eq!(check(&variables), Err(Blocked::ValueEmpty(id)));
    assert_eq!(Blocked::ValueEmpty(id).words(), Some(VALUE_EMPTY));
    variables.edit_value(id, " ");
    assert!(check(&variables).is_ok(), "a space is a value");

    let token = secret(&mut variables, "TOKEN", "  ");
    assert_eq!(
        check(&variables),
        Err(Blocked::ValueEmpty(token)),
        "the vault reads a blank key as none"
    );
    let other = plain(&mut variables, "A=B", "x");
    assert_eq!(check(&variables), Err(Blocked::Name(other)));
}

#[test]
fn a_secret_shows_on_the_review_only_as_kept_in_the_vault() {
    let mut variables = page();
    secret(&mut variables, "TOKEN", "sentinel-3f1c");
    plain(&mut variables, "REGION", "eu");
    let reviewed = check(&variables).unwrap();
    let lines: Vec<_> = reviewed.iter().map(Variable::line).collect();
    assert_eq!(
        lines,
        ["TOKEN \u{b7} kept in the vault", "REGION \u{b7} eu"]
    );
    // A row's own line, which shows while the save is blocked, reads the same.
    let rows: Vec<_> = variables.rows().iter().map(Row::line).collect();
    assert_eq!(rows, lines);
    for printed in [format!("{variables:?}"), format!("{reviewed:?}")] {
        assert!(!printed.contains("sentinel"), "{printed}");
    }
}

/// Every value an import brings is a secret, and its text goes to the
/// protected field alone.
#[test]
fn imported_variables_are_all_secret_and_take_the_rows_place() {
    let mut variables = page();
    plain(&mut variables, "OLD", "x");
    let fields = variables.import(imported());
    let [(token, token_text), (region, region_text)] = fields.as_slice() else {
        panic!("two rows");
    };
    assert_eq!(
        (token_text.as_str(), region_text.as_str()),
        ("sentinel-1", "sentinel-2")
    );
    let names: Vec<_> = variables.rows().iter().map(Row::name).collect();
    assert_eq!(names, ["TOKEN", "REGION"]);
    assert_eq!(
        [row(&variables, *token).id(), row(&variables, *region).id()],
        [*token, *region]
    );
    assert!(variables.rows().iter().all(Row::secret));
    assert!(check(&variables).is_ok());
    assert!(!format!("{variables:?}").contains("sentinel"));
}

/// The variables of a program read from an `mcp.json`.
fn imported() -> Vec<import::Variable> {
    let file = json!({ "mcpServers": { "notes": {
        "command": "notes-index",
        "env": { "TOKEN": "sentinel-1", "REGION": "sentinel-2" },
    } } });
    match Import::default().paste(Zeroizing::new(file.to_string())) {
        Some(Chosen::Program(read)) => read.program.env,
        other => panic!("one program, not {other:?}"),
    }
}

/// Where this computer can't give a program a key, everything held as a
/// secret is erased, typed or imported, and never becomes a plain value.
#[test]
fn a_computer_that_keeps_no_secrets_erases_them_and_offers_none() {
    for word in ["unstamped", "", "a_later_state"] {
        let mut variables = page();
        let typed = secret(&mut variables, "TOKEN", "sentinel-typed");
        let region = plain(&mut variables, "REGION", "eu");
        let asked = variables.ask_status();
        let taken = variables.status_answered(asked, Some(&state(word)));
        assert_eq!(taken.erased, [typed], "{word:?}");
        assert!(taken.changed);
        assert_eq!(variables.secrets(), Secrets::Off, "{word:?}");
        assert_eq!(row(&variables, typed).value(), Some(""), "{word:?}");
        assert_eq!(row(&variables, region).value(), Some("eu"));
        assert_eq!(check(&variables), Err(Blocked::ValueEmpty(typed)));

        // Neither a click, a new row nor an import makes a secret now.
        assert_eq!(variables.set_secret(typed, true), None);
        assert!(!variables.key_edited(typed, "x"));
        let added = variables.add();
        assert!(!row(&variables, added).secret());
        assert!(
            variables.import(imported()).is_empty(),
            "no text comes back"
        );
        assert!(variables.rows().iter().all(|row| row.value() == Some("")));
        assert_eq!(
            check(&variables),
            Err(Blocked::ValueEmpty(variables.rows()[0].id()))
        );
        assert!(!format!("{variables:?}").contains("sentinel"));
    }
    assert_eq!(
        NO_SECRETS,
        "This computer can\u{2019}t give a program a saved key yet. That comes with a CortexKit update. Don\u{2019}t enter a password or key here: values are saved in this computer\u{2019}s settings."
    );
}

/// Once this computer can keep secrets, a row left empty is secret again.
/// What the person typed in sight stays as it is.
#[test]
fn a_row_left_empty_is_secret_again_once_secrets_can_be_kept() {
    let mut variables = page();
    let empty = secret(&mut variables, "TOKEN", "x");
    let typed = secret(&mut variables, "REGION", "x");
    let clicked = plain(&mut variables, "DEBUG", "");
    answer(&mut variables, Some(&state("unstamped")));
    variables.edit_value(typed, "eu");
    answer(&mut variables, Some(&stamped()));
    assert!(row(&variables, empty).secret());
    assert_eq!(row(&variables, typed).value(), Some("eu"));
    assert_eq!(
        row(&variables, clicked).value(),
        Some(""),
        "the person's click"
    );
}

#[test]
fn a_secret_waits_until_it_is_known_that_it_can_be_kept() {
    let mut variables = Variables::default();
    let id = secret(&mut variables, "TOKEN", "x");
    assert_eq!(variables.secrets(), Secrets::Unread);
    assert_eq!(check(&variables), Err(Blocked::SecretsUnread));
    assert_eq!(Blocked::SecretsUnread.words(), None);
    // Without a secret, nothing waits.
    let mut open = Variables::default();
    plain(&mut open, "REGION", "eu");
    assert!(check(&open).is_ok());

    assert!(answer(&mut variables, None));
    assert_eq!(variables.secrets(), Secrets::Unchecked);
    assert_eq!(check(&variables), Err(Blocked::SecretsUnchecked));
    assert_eq!(
        Blocked::SecretsUnchecked.words(),
        Some("Couldn\u{2019}t check whether this computer can give a program a saved key.")
    );
    assert!(row(&variables, id).secret(), "it stays protected");
    assert_eq!(variables.approval_on(), None);

    // Try again.
    assert!(answer(&mut variables, Some(&stamped())));
    assert!(check(&variables).is_ok());
    assert_eq!(variables.approval_on(), Some(true));

    // A new link reads it again, and an answer from the old one is nothing.
    let old = variables.ask_status();
    variables.link_changed();
    assert_eq!(check(&variables), Err(Blocked::SecretsUnread));
    assert!(row(&variables, id).secret());
    let late = variables.status_answered(old, Some(&state("unstamped")));
    assert_eq!(late, StatusTaken::default());
    assert_eq!(check(&variables), Err(Blocked::SecretsUnread));
    assert!(answer(&mut variables, Some(&stamped())));
    assert!(check(&variables).is_ok());
}

/// The vault keeps names with `-gw-` in them for gateways.
#[test]
fn a_name_the_vault_keeps_for_gateways_holds_no_secret() {
    let mut variables = page();
    let id = secret(&mut variables, "TOKEN", "x");
    for slug in ["a-gw-b", "gw-notes"] {
        assert_eq!(
            variables.check(slug, &Map::new()),
            Err(Blocked::NameHoldsNoKey),
            "{slug}"
        );
    }
    assert_eq!(
        Blocked::NameHoldsNoKey.words(),
        Some("Give the server another name. This one can\u{2019}t hold a saved key.")
    );
    for slug in ["gw", "gwen-notes", "notes-gw"] {
        assert!(variables.check(slug, &Map::new()).is_ok(), "{slug}");
    }
    // A program without a secret may have the name.
    variables.set_secret(id, false);
    variables.edit_value(id, "x");
    assert!(variables.check("gw-notes", &Map::new()).is_ok());
}

/// All local servers together may name 32 different keys. A key two of them
/// name counts once, and a value that isn't a key doesn't count.
#[test]
fn the_local_servers_may_name_32_keys_in_all() {
    let servers = |keys: usize| -> Map<String, Value> {
        let env: Map<String, Value> = (0..keys)
            .map(|n| {
                let id = format!("apikey:mcp-env-other:K{n}");
                (
                    format!("K{n}"),
                    json!({ "credential_ref": { "vault_ref": id } }),
                )
            })
            .collect();
        let again = env.get("K0").cloned().unwrap();
        let Value::Object(servers) = json!({
            "other": { "command": "x", "env": env },
            "second": { "command": "x", "env": { "A": again, "B": { "value": "b" } } },
            "third": { "command": "x" },
        }) else {
            unreachable!()
        };
        servers
    };
    let mut variables = page();
    secret(&mut variables, "TOKEN", "x");
    assert!(variables.check(SLUG, &servers(31)).is_ok(), "the 32nd key");
    assert_eq!(
        variables.check(SLUG, &servers(32)),
        Err(Blocked::TooManyKeys),
        "the 33rd"
    );
    assert_eq!(
        Blocked::TooManyKeys.words(),
        Some(
            "The programs on this computer can use 32 saved keys in all. Remove a secret variable to save this program."
        )
    );
    let second = secret(&mut variables, "OTHER", "x");
    assert_eq!(
        variables.check(SLUG, &servers(31)),
        Err(Blocked::TooManyKeys)
    );
    variables.remove(second);
    let mut open = page();
    plain(&mut open, "REGION", "eu");
    assert!(open.check(SLUG, &servers(40)).is_ok(), "no key of its own");
}

/// A key kept before is used again only for the same server, variable and
/// text, and only when the vault's list, read since the press stopped, shows
/// the same key.
#[test]
fn a_kept_key_is_used_again_only_while_the_vault_shows_exactly_it() {
    const ID: &str = "apikey:mcp-env-notes:TOKEN";
    let (mut variables, id) = kept();
    assert!(variables.needs_vault());
    assert_eq!(check(&variables), Err(Blocked::CheckingKey(id)));
    assert_eq!(
        Blocked::CheckingKey(id).words(),
        Some("Checking the saved key in the vault\u{2026}")
    );

    let asked = variables.ask_vault();
    let lost = CallError::OutcomeUnknown("no answer".into());
    assert!(variables.vault_answered(asked, Err(&lost)));
    assert_eq!(check(&variables), Err(Blocked::KeyUnchecked(id)));
    assert_eq!(
        Blocked::KeyUnchecked(id).words(),
        Some("Couldn\u{2019}t check the saved key in the vault.")
    );

    vault_answers(&mut variables, &[(ID, INCARNATION)]);
    let reviewed = check(&variables).unwrap();
    assert_eq!(
        reviewed[0].source,
        Source::Kept {
            vault_name: "mcp-env-notes:TOKEN".into(),
            receipt: Receipt::for_test(ID, INCARNATION),
        }
    );

    // Another key under the name: the person removes it, or changes a name.
    vault_answers(&mut variables, &[(ID, OTHER_INCARNATION)]);
    assert_eq!(check(&variables), Err(Blocked::KeyInUse(id)));

    // Removed: the text goes to the vault again, as a new key.
    vault_answers(&mut variables, &[]);
    assert_eq!(new_key(&variables), "mcp-env-notes:TOKEN");
}

/// The vault name of the page's one secret, which is kept anew.
fn new_key(variables: &Variables) -> String {
    let reviewed = check(variables).unwrap();
    match &reviewed[0].source {
        Source::New { vault_name } => vault_name.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn another_name_makes_a_new_key_and_another_text_is_refused_under_a_used_one() {
    const LISTED: &[(&str, &str)] = &[("apikey:mcp-env-notes:TOKEN", INCARNATION)];
    let (mut variables, id) = kept();
    vault_answers(&mut variables, LISTED);
    assert!(matches!(
        variables.check("other", &Map::new()).unwrap()[0].source,
        Source::New { ref vault_name } if vault_name == "mcp-env-other:TOKEN"
    ));
    variables.edit_name(id, "KEY");
    assert_eq!(new_key(&variables), "mcp-env-notes:KEY");
    variables.edit_name(id, "TOKEN");
    assert!(matches!(
        check(&variables).unwrap()[0].source,
        Source::Kept { .. }
    ));

    // The same text typed anew counts as another one: nothing here holds
    // the text to compare.
    variables.key_edited(id, "one");
    assert_eq!(check(&variables), Err(Blocked::KeyInUse(id)));
    assert_eq!(
        Blocked::KeyInUse(id).words(),
        Some(
            "A key for this server is already saved. You can remove it in Sign-ins & keys. The server wasn\u{2019}t installed."
        )
    );

    // Another row with the same name isn't the row the key was kept for.
    let (mut variables, id) = kept();
    vault_answers(&mut variables, LISTED);
    variables.remove(id);
    let id = secret(&mut variables, "TOKEN", "one");
    assert_eq!(check(&variables), Err(Blocked::KeyInUse(id)));
}

/// After a create whose answer was lost, or a name the vault held already,
/// nothing proves which key is under the name, so the one there isn't used.
#[test]
fn a_key_without_a_receipt_is_never_used() {
    for saved in [Saved::Maybe, Saved::Already, Saved::NotUsed] {
        let mut variables = page();
        let id = secret(&mut variables, "TOKEN", "one");
        stop(&mut variables, saved, None);
        assert_eq!(
            check(&variables),
            Err(Blocked::CheckingKey(id)),
            "{saved:?}"
        );
        vault_answers(
            &mut variables,
            &[("apikey:mcp-env-notes:TOKEN", INCARNATION)],
        );
        assert_eq!(check(&variables), Err(Blocked::KeyInUse(id)), "{saved:?}");
        vault_answers(&mut variables, &[]);
        new_key(&variables);
    }
    // Nothing was kept: nothing is asked of the vault.
    let mut variables = page();
    secret(&mut variables, "TOKEN", "one");
    stop(&mut variables, Saved::Nothing, None);
    assert!(!variables.needs_vault());
    new_key(&variables);
}

#[test]
fn each_row_says_what_became_of_its_key_until_the_next_press() {
    for (saved, words) in [
        (
            Saved::Nothing,
            "Nothing was saved. The server wasn\u{2019}t installed.",
        ),
        (
            Saved::Maybe,
            "The key may have been saved. The server wasn\u{2019}t installed.",
        ),
        (
            Saved::NotUsed,
            "The key was saved but not used. The server wasn\u{2019}t installed.",
        ),
        (
            Saved::Already,
            "A key for this server is already saved. You can remove it in Sign-ins & keys. The server wasn\u{2019}t installed.",
        ),
    ] {
        let mut variables = page();
        let id = secret(&mut variables, "TOKEN", "one");
        assert_eq!(variables.said(id), None);
        stop(&mut variables, saved, None);
        assert_eq!(variables.said(id), Some(words));
        variables.pressed();
        assert_eq!(variables.said(id), None);
    }
}

#[test]
fn a_moved_page_keeps_names_and_plain_values_and_no_secret() {
    let (mut variables, id) = kept();
    plain(&mut variables, "REGION", "eu");
    let mut moved = variables.moved();
    let rows: Vec<_> = moved
        .rows()
        .iter()
        .map(|row| (row.name(), row.value()))
        .collect();
    assert_eq!(rows, [("TOKEN", None), ("REGION", Some("eu"))]);
    let token = moved.rows()[0].id();
    assert_ne!(token, id, "no field of the old window belongs to it");
    assert!(!moved.needs_vault());
    assert_eq!(moved.secrets(), Secrets::Unread);
    answer(&mut moved, Some(&stamped()));
    assert_eq!(check(&moved), Err(Blocked::ValueEmpty(token)));
}

/// Each row says what is wrong with it, whatever stands wrong above it.
#[test]
fn every_row_says_what_is_wrong_with_it() {
    let mut variables = page();
    let nameless = variables.add();
    let empty = variables.add();
    variables.edit_name(empty, "TOKEN");
    let twice = secret(&mut variables, "TOKEN", "sentinel");
    let bad = secret(&mut variables, "A=B", "sentinel");
    let fine = plain(&mut variables, "REGION", "eu");
    let said = |id| variables.row_problem(id);
    assert_eq!(said(nameless), Some(Blocked::NameEmpty(nameless)));
    assert_eq!(said(empty), Some(Blocked::ValueEmpty(empty)));
    assert_eq!(said(twice), Some(Blocked::SameName(twice)));
    assert_eq!(said(bad), Some(Blocked::Name(bad)));
    assert_eq!(said(fine), None);
}

/// Continue waits while a secret row waits for what only a read can say.
#[test]
fn a_secret_waits_for_whether_this_computer_keeps_one() {
    let mut variables = Variables::default();
    assert!(!variables.waits(None), "nothing is secret");
    let token = variables.add();
    assert!(variables.waits(None));
    let asked = variables.ask_status();
    variables.status_answered(asked, None);
    assert!(variables.waits(None), "the read failed");
    drop(variables.set_secret(token, false));
    assert!(!variables.waits(None));
    assert!(variables.waits(Some(Blocked::CheckingKey(token))));
}
