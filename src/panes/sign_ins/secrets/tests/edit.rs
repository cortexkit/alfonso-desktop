use alfonso_core::sign_ins::secrets::edit::{self as rules, Part};
use alfonso_core::wire::secrets::{Kind, edit as wire};
use serde_json::json;

use super::*;

const SCOPE: &str = include_str!("../../../../../fixtures/secret-edit-v1/desktop-scope.json");
const VALUE: &str = include_str!("../../../../../fixtures/secret-edit-v1/desktop-value.json");
const LOGIN_VALUE: &str =
    include_str!("../../../../../fixtures/secret-edit-v1/desktop-login-value.json");
const REFUSALS: &str = include_str!("../../../../../fixtures/secret-edit-v1/refusals.json");
const NAME: &str = "operations-key";
const NEW_VALUE: &str = "replacement-fixture-key";

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn put_recorded(s: &mut App, call: Call, purpose: Purpose, _: &mut Tx) {
    let message = match call {
        Call::Plain((_, _, body)) => serde_json::from_slice(&body).unwrap(),
        Call::Put((_, _, body)) => {
            let mut message: Value = serde_json::from_slice(body.as_ref()).unwrap();
            assert_eq!(format!("{body:?}"), "PutBody([redacted])");
            if let Some(material) = message["params"]
                .as_object_mut()
                .unwrap()
                .remove("material_b64url")
            {
                let entry = s.panes.sign_ins.secrets.book.entry(NAME).unwrap();
                let recording = if entry.kind == Kind::SiteLogin {
                    LOGIN_VALUE
                } else {
                    VALUE
                };
                assert!(
                    material == sample(recording)["params"]["material_b64url"],
                    "the masked field is framed exactly as in the vault recording"
                );
            } else {
                assert!(message["params"]["scope"].is_object());
            }
            message
        }
    };
    REQUESTS.with_borrow_mut(|calls| calls.push((purpose, message)));
}

fn list(rt: &mut Runtime<App>, rows: Vec<Value>) {
    reply(
        rt,
        "secret.list",
        &json!({"reply": {"result": {"secrets": rows}}}).to_string(),
    );
}

fn row_before() -> Value {
    sample(SCOPE)["before"]["row"].clone()
}

fn row_after() -> Value {
    sample(SCOPE)["after"]["row"].clone()
}

fn opened(row: Value, advertised: bool) -> Runtime<App> {
    let mut rt = window(HOME);
    rt.update(|s, _| {
        let features = if advertised {
            &[wire::FEATURE][..]
        } else {
            &[][..]
        };
        edit_scenes::declare(s, 1, features);
        s.panes.sign_ins.secrets.driver.run = Some(put_recorded);
    });
    list(&mut rt, vec![row]);
    press(&mut rt, "secrets-1-disclose-operations-key");
    rt
}

fn opener(part: Part) -> String {
    super::super::edit::view::button_key(NAME, part)
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    focused(rt).and_then(|(id, _)| id)
}

fn focused_field(rt: &mut Runtime<App>, index: usize) -> String {
    let suffix = format!("-{index}");
    wait(rt, &format!("field {} receives focus", index + 1), |rt| {
        focused_key(rt)
            .is_some_and(|key| key.starts_with("secret-edit-field-") && key.ends_with(&suffix))
    });
    focused_key(rt).unwrap()
}

fn new_scope(rt: &mut Runtime<App>) {
    press(rt, &opener(Part::Websites));
    focused_field(rt, 0);
    let field = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some("Website 2 of 2"));
    assert!(
        field.is_some(),
        "the second address has its own accessible label"
    );
    press(rt, "secret-edit-remove-website-1");
    press(rt, "secret-edit-add-website");
    focused_field(rt, 1);
    rt.paste_content(ClipboardContent::new("x.test/three"));
    rt.frame(0.);
    wait(rt, "the draft shows the changed path", |rt| {
        has_words(rt, "x.test/three")
    });
}

fn new_value(rt: &mut Runtime<App>) {
    press(rt, &opener(Part::Key));
    focused_field(rt, 0);
    rt.paste_content(ClipboardContent::new(NEW_VALUE));
    rt.frame(0.);
}

fn edit_reply(rt: &mut Runtime<App>, result: &Value) -> Value {
    reply(
        rt,
        "operator.op",
        &json!({"reply": {"result": result}}).to_string(),
    )
}

fn exact_public_request(mut observed: Value, recorded: &Value) {
    let mut expected = json!({"method": recorded["method"], "params": recorded["params"]});
    expected["params"]
        .as_object_mut()
        .unwrap()
        .remove("material_b64url");
    let id = observed["params"]["edit_id"].as_str().unwrap();
    assert!(id.len() == 26 && matches!(id.as_bytes()[0], b'0'..=b'7'));
    observed["params"]["edit_id"] = expected["params"]["edit_id"].clone();
    assert_eq!(observed, expected);
}

#[test]
fn waiting_controls_saved_secret_forms() {
    use crate::test_support::waiting::observe;

    for (part, lost) in [
        (Part::Websites, false),
        (Part::Websites, true),
        (Part::Key, false),
        (Part::Password, false),
    ] {
        let (row, recorded) = match part {
            Part::Websites => (row_before(), sample(SCOPE)),
            Part::Key => {
                let value = sample(VALUE);
                let mut row = value["stale"]["result"]["error"]["row"].clone();
                row["revision"] = json!(1);
                (row, value)
            }
            Part::Password => {
                let mut row = row_before();
                row.as_object_mut().unwrap().remove("rules");
                row.as_object_mut().unwrap().remove("location");
                row["kind"] = json!("site_login");
                row["origin"] = json!("https://site.test");
                (row, sample(LOGIN_VALUE))
            }
        };
        let mut rt = opened(row.clone(), true);
        match part {
            Part::Websites => new_scope(&mut rt),
            Part::Key => new_value(&mut rt),
            Part::Password => {
                press(&mut rt, &opener(Part::Password));
                focused_field(&mut rt, 0);
                rt.paste_content(ClipboardContent::new("second-fixture-password"));
                rt.frame(0.);
            }
        }
        let key = "secret-edit-save";
        rt.update(|_, tx| crate::ui::focus(tx, key));
        settle(&mut rt, 3);
        let seen = observe(
            &mut rt,
            key,
            |_| {
                REQUESTS
                    .with_borrow(|calls| calls.len() == 1 && calls[0].1["method"] == "operator.op")
            },
            |rt| {
                if lost {
                    unanswered::unanswered(rt, "operator.op");
                    list(rt, vec![row]);
                } else {
                    exact_public_request(edit_reply(rt, &recorded["result"]), &recorded);
                    let mut current = match part {
                        Part::Websites => row_after(),
                        Part::Key => recorded["stale"]["result"]["error"]["row"].clone(),
                        Part::Password => row,
                    };
                    current["revision"] = recorded["result"]["revision"].clone();
                    list(rt, vec![current]);
                }
            },
            |rt| {
                if lost {
                    has_words(rt, Part::Websites.uncertain())
                } else {
                    rt.state.panes.sign_ins.secrets.edit.is_none()
                }
            },
        );
        let moved = seen.while_waiting();
        assert!(moved.is_empty(), "{part:?}, lost={lost}: {moved:?}");
        assert!(
            seen.waits_with_focus(),
            "{part:?}, lost={lost}: {:?}",
            seen.focus_problem()
        );
        quiet("a secret edit never sends itself again");
    }
}

#[test]
fn secrets_edit_window_old_vault_has_no_controls_or_key_fact() {
    let mut rt = opened(row_before(), false);
    wait(&mut rt, "the row is open", |rt| has_words(rt, "Key goes"));
    assert!(rect_of(&rt, &opener(Part::Websites)).is_none());
    assert!(rect_of(&rt, &opener(Part::Key)).is_none());
    assert!(!has_words(&rt, "Key"));
    quiet("opening an old row does not send anything");
}

#[test]
fn secrets_edit_window_tab_order_and_scope_save_use_the_reviewed_revision() {
    let mut rt = opened(row_before(), true);
    key(&mut rt, Key::Tab);
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some(opener(Part::Websites).as_str())
    );
    key(&mut rt, Key::Tab);
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some(opener(Part::Key).as_str())
    );
    new_scope(&mut rt);
    crate::gate::take_authorized();
    key(&mut rt, Key::Enter);
    let recorded = sample(SCOPE);
    exact_public_request(edit_reply(&mut rt, &recorded["result"]), &recorded);
    let gate = crate::gate::take_authorized();
    assert_eq!(gate.len(), 1);
    let choice = sample(&gate[0].choice);
    assert_eq!(gate[0].kind, wire::OP);
    assert_eq!(choice["target"]["revision"], 1);
    assert_eq!(choice["websites"], recorded["params"]["scope"]);
    list(&mut rt, vec![row_after()]);
    assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
    quiet("saving websites commits only the single reviewed change");
}

#[test]
fn secrets_edit_window_replacement_text_stays_out_of_the_gate_log_and_window_dump() {
    let mut row = sample(VALUE)["stale"]["result"]["error"]["row"].clone();
    row["revision"] = json!(1);
    let mut rt = opened(row, true);
    let draft = Shown::version(&rt.state.drafts);
    crate::gate::take_authorized();
    let recorded = sample(VALUE);
    let lines = log::capture(|| {
        new_value(&mut rt);
        assert!(!rt.accessibility_json().to_string().contains(NEW_VALUE));
        assert!(!format!("{:?}", rt.elements()).contains(NEW_VALUE));
        key(&mut rt, Key::Enter);
        exact_public_request(edit_reply(&mut rt, &recorded["result"]), &recorded);
    });
    assert!(!format!("{lines:?}").contains(NEW_VALUE));
    let gate = crate::gate::take_authorized();
    assert_eq!(gate.len(), 1);
    assert!(!format!("{gate:?}").contains(NEW_VALUE));
    assert!(!format!("{gate:?}").contains(recorded["params"]["material_b64url"].as_str().unwrap()));
    list(
        &mut rt,
        vec![recorded["stale"]["result"]["error"]["row"].clone()],
    );
    assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
    assert_eq!(Shown::version(&rt.state.drafts), draft);
}

#[test]
fn secrets_edit_window_login_replaces_only_the_password_and_never_sends_it_empty() {
    let mut row = row_before();
    row.as_object_mut().unwrap().remove("rules");
    row.as_object_mut().unwrap().remove("location");
    row["kind"] = json!("site_login");
    row["origin"] = json!("https://site.test");
    let mut rt = opened(row.clone(), true);
    press(&mut rt, &opener(Part::Password));
    focused_field(&mut rt, 0);
    assert!(has_words(&rt, "New password"));
    key(&mut rt, Key::Enter);
    quiet("nothing is sent while the new password is empty");
    rt.paste_content(ClipboardContent::new("second-fixture-password"));
    rt.frame(0.);
    key(&mut rt, Key::Enter);
    let recorded = sample(LOGIN_VALUE);
    exact_public_request(edit_reply(&mut rt, &recorded["result"]), &recorded);
    row["revision"] = recorded["result"]["revision"].clone();
    list(&mut rt, vec![row]);
    assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
}

#[test]
fn secrets_edit_window_a_lost_scope_reply_is_settled_only_by_matching_websites() {
    for saved in [true, false] {
        let mut rt = opened(row_before(), true);
        new_scope(&mut rt);
        key(&mut rt, Key::Enter);
        unanswered::unanswered(&mut rt, "operator.op");
        list(
            &mut rt,
            vec![if saved { row_after() } else { row_before() }],
        );
        if saved {
            assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
        } else {
            wait(
                &mut rt,
                "an inconclusive read leaves the draft open",
                |rt| has_words(rt, Part::Websites.uncertain()),
            );
            key(&mut rt, Key::Escape);
            assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
        }
        quiet("a lost reply causes one read, not another write");
    }
}

#[test]
fn secrets_edit_window_a_replacement_retry_uses_the_original_id_and_revision() {
    let mut rt = opened(row_before(), true);
    new_value(&mut rt);
    key(&mut rt, Key::Enter);
    let first = REQUESTS.with_borrow(|calls| calls[0].1.clone());
    unanswered::unanswered(&mut rt, "operator.op");
    list(&mut rt, vec![row_after()]);
    wait(
        &mut rt,
        "revision alone cannot tell whether the key changed",
        |rt| has_words(rt, Part::Key.uncertain()),
    );
    quiet("the replacement did not repeat itself");
    key(&mut rt, Key::Enter);
    let repeated = edit_reply(&mut rt, &sample(VALUE)["repeat"]["result"]);
    assert_eq!(first, repeated);
    list(&mut rt, vec![row_after()]);
    assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
}

#[test]
fn secrets_edit_window_refusal_keeps_the_draft_and_row_change_requires_a_fresh_id() {
    let mut rt = opened(row_before(), true);
    new_value(&mut rt);
    key(&mut rt, Key::Enter);
    let rejected = edit_reply(&mut rt, &sample(REFUSALS)["key_is_placeholder"]);
    wait(&mut rt, "the vault explains why it refused", |rt| {
        has_words(rt, "This isn’t a real key. Paste the key itself.")
    });
    key(&mut rt, Key::Enter);
    let recorded = sample(VALUE);
    let changed = edit_reply(&mut rt, &recorded["stale"]["result"]);
    assert_eq!(rejected["params"]["edit_id"], changed["params"]["edit_id"]);
    wait(
        &mut rt,
        "the newer row is in sight while the field keeps the text",
        |rt| has_words(rt, rules::changed(Part::Key)),
    );
    key(&mut rt, Key::Enter);
    let next = edit_reply(&mut rt, &recorded["result"]);
    assert_eq!(next["params"]["revision"], 2);
    assert_ne!(next["params"]["edit_id"], changed["params"]["edit_id"]);
    list(&mut rt, vec![row_after()]);
}

#[test]
fn secrets_edit_window_stale_approval_reads_once_and_waits_for_a_new_press() {
    for (sample_name, part) in [
        ("stale_admission", Part::Websites),
        ("missing_reviewed_items", Part::Websites),
        ("stale_admission", Part::Key),
        ("missing_reviewed_items", Part::Password),
    ] {
        let mut row = row_before();
        if part == Part::Password {
            row.as_object_mut().unwrap().remove("rules");
            row.as_object_mut().unwrap().remove("location");
            row["kind"] = json!("site_login");
            row["origin"] = json!("https://site.test");
        }
        let mut rt = opened(row.clone(), true);
        let typed = match part {
            Part::Websites => {
                new_scope(&mut rt);
                "x.test/three"
            }
            Part::Key => {
                new_value(&mut rt);
                NEW_VALUE
            }
            Part::Password => {
                press(&mut rt, &opener(Part::Password));
                focused_field(&mut rt, 0);
                rt.paste_content(ClipboardContent::new("second-fixture-password"));
                rt.frame(0.);
                "second-fixture-password"
            }
        };
        key(&mut rt, Key::Enter);
        let first = edit_reply(&mut rt, &sample(REFUSALS)[sample_name]);
        assert_eq!(first["params"]["revision"], 1);
        row["revision"] = json!(2);
        list(&mut rt, vec![row.clone()]);
        let words = match part {
            Part::Websites => {
                "This key changed meanwhile. Look at it again; your websites are still in the fields."
            }
            Part::Key => {
                "This key changed meanwhile. Look at it again; your new key is still in the field."
            }
            Part::Password => {
                "This key changed meanwhile. Look at it again; your new password is still in the field."
            }
        };
        wait(&mut rt, "the stale refusal explains the new review", |rt| {
            has_words(rt, words)
        });
        quiet("there was a read, not another write");
        if part == Part::Websites {
            assert!(has_words(&rt, typed));
        }
        // The recorded transport checks that a replacement request includes its
        // original field value, without inspecting any painted secret text.
        key(&mut rt, Key::Enter);
        let next = edit_reply(
            &mut rt,
            &json!({"status":"edited", "incarnation": row["incarnation"], "revision": 3}),
        );
        assert_eq!(next["params"]["revision"], 2);
        assert_ne!(next["params"]["edit_id"], first["params"]["edit_id"]);
        if part == Part::Websites {
            assert_eq!(next["params"]["scope"], first["params"]["scope"]);
        }
        list(&mut rt, vec![row]);
        quiet("only the new press sent a new edit");
    }
}

#[test]
fn secrets_edit_window_refresh_keeps_the_draft_until_the_row_disappears() {
    let mut rt = opened(row_before(), true);
    new_scope(&mut rt);
    let mut other = row_before();
    other["name"] = json!("some-other-row");
    other["revision"] = json!(9);
    rt.update(driver::read_list);
    list(&mut rt, vec![row_before(), other.clone()]);
    wait(&mut rt, "the refresher does not replace the field", |rt| {
        has_words(rt, "x.test/three")
    });
    rt.update(driver::read_list);
    list(&mut rt, vec![other]);
    wait(&mut rt, "the vanished key is named", |rt| {
        has_words(rt, rules::ROW_GONE)
    });
    assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
    quiet("refresh only reads the inventory");
}

#[test]
fn secrets_edit_window_follows_a_permission_while_a_website_draft_is_open() {
    let mut rt = window(HOME);
    rt.update(|s, _| {
        edit_scenes::declare(s, 1, &[wire::FEATURE]);
        s.model.now = super::super::fleet_scenes::NOW;
    });
    let mut reply = super::super::fleet_scenes::case("fleet_own_grants");
    let mut row = row_before();
    let mut grant = reply["result"]["secrets"][0]["fleet_grants"][0].clone();
    grant["state"] = json!("held");
    row["fleet_grants"] = json!([grant]);
    reply["result"]["secrets"] = json!([row]);
    fleet::answer(&mut rt, "secret.list", &reply);
    // Finish the ordinary refresh when the window comes forward before
    // testing the independent refresh on the model clock.
    rt.update(|s, tx| {
        *s.windows.first_mut().window_active = true;
        driver::poll(s, true, tx);
    });
    let front_read = REQUESTS.with_borrow(|requests| {
        requests
            .first()
            .map(|(_, request)| request["method"].as_str().unwrap().to_owned())
    });
    if front_read.as_deref() == Some("secret.home") {
        super::reply(&mut rt, "secret.home", HOME);
    }
    if front_read.is_some() {
        fleet::answer(&mut rt, "secret.list", &reply);
    }
    press(&mut rt, "secrets-1-disclose-operations-key");
    new_scope(&mut rt);
    let advance = |rt: &mut Runtime<App>| {
        rt.update(|s, tx| {
            s.model.now += 60_000;
            driver::poll(s, true, tx);
        });
        REQUESTS.with_borrow(|requests| {
            assert_eq!(requests.len(), 1, "one read for each new minute");
            let (purpose, message) = &requests[0];
            assert_eq!(message["method"], "secret.list");
            assert!(
                matches!(purpose, Purpose::FollowList),
                "the clock starts a background read, not a foreground refresh"
            );
        });
    };
    let permission = "secret-fleet-grant-avatar-01010101010101010101010101010101-permission-face";
    wait(&mut rt, "the held permission is drawn", |rt| {
        has_words(rt, "Not active yet")
    });
    let before = rect_of(&rt, permission).expect("where the held permission stands");
    let focus = focused_key(&rt);

    let edition = Shown::version(&rt.state.panes.sign_ins);
    advance(&mut rt);
    unanswered::unanswered(&mut rt, "secret.list");
    assert_eq!(Shown::version(&rt.state.panes.sign_ins), edition);
    assert!(has_words(&rt, "Not active yet"));

    advance(&mut rt);
    fleet::answer(&mut rt, "secret.list", &reply);
    assert_eq!(Shown::version(&rt.state.panes.sign_ins), edition);

    advance(&mut rt);
    reply["result"]["secrets"][0]["fleet_grants"][0]["state"] = json!("live");
    fleet::answer(&mut rt, "secret.list", &reply);
    wait(&mut rt, "the permission becomes active in place", |rt| {
        !has_words(rt, "Not active yet")
    });
    assert_eq!(rect_of(&rt, permission), Some(before));
    assert_eq!(focused_key(&rt), focus);
    assert!(has_words(&rt, "x.test/three"));
    quiet("following a key never sends a write or starts another read");
}

#[test]
fn secrets_edit_window_explains_only_valid_website_changes_in_reserved_room() {
    let mut rt = opened(row_before(), true);
    press(&mut rt, &opener(Part::Websites));
    let field = focused_field(&mut rt, 0);
    let save = |rt: &Runtime<App>| rect_of(rt, "secret-edit-save").unwrap();
    let before = save(&rt);
    let fill = |rt: &mut Runtime<App>, value| {
        super::key(rt, Key::Home);
        rt.key(KeyEvent {
            key: Key::End,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        rt.paste_content(ClipboardContent::new(value));
        rt.frame(0.);
    };
    fill(&mut rt, "news.example.com/reports");
    wait(
        &mut rt,
        "the explanation names the host, not the path",
        |rt| {
            has_words(
                rt,
                "Fonsos ask before they use the key on news.example.com.",
            )
        },
    );
    assert_eq!(save(&rt), before);
    assert_eq!(focused_key(&rt).as_deref(), Some(field.as_str()));
    fill(&mut rt, "not a website");
    wait(&mut rt, "an invalid field doesn't name a website", |rt| {
        !has_words(
            rt,
            "Fonsos ask before they use the key on news.example.com.",
        )
    });
    quiet("drafting the explanation never reads or writes");
}

#[test]
fn secrets_edit_window_website_words_name_additions_removals_and_both() {
    use super::super::edit::view::website_words;
    let names = |values: &[&str]| {
        values
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    let added = names(&["news.example.com"]);
    let removed = names(&["api.example.com"]);
    assert_eq!(website_words(&[], &[], 3, 40), "");
    assert_eq!(
        website_words(&added, &[], 3, 40),
        "Fonsos ask before they use the key on news.example.com."
    );
    assert_eq!(
        website_words(&[], &removed, 3, 40),
        "Fonsos can’t use the key on api.example.com any more."
    );
    assert_eq!(
        website_words(&added, &removed, 3, 40),
        "Fonsos ask before they use the key on news.example.com. On api.example.com they can’t use it any more."
    );
    let several = names(&[
        "alpha.test",
        "beta.test",
        "gamma.test",
        "delta.test",
        "epsilon.test",
        "zeta.test",
    ]);
    assert_eq!(
        website_words(&several[..2], &[], 3, 40),
        "Fonsos ask before they use the key on alpha.test and beta.test."
    );
    assert_eq!(
        website_words(&several[..3], &[], 3, 40),
        "Fonsos ask before they use the key on alpha.test, beta.test and gamma.test."
    );
    assert_eq!(
        website_words(&several, &[], 3, 40),
        "Fonsos ask before they use the key on alpha.test, beta.test, gamma.test and 3 websites more."
    );
    let long = names(&["abcdefghijklmnopqrstuvwx.accounts.mail.example.com"]);
    assert!(website_words(&long, &[], 3, 40).contains("…lmnopqrstuvwx.accounts.mail.example.com"));
    assert!(website_words(&long, &[], usize::MAX, usize::MAX).contains(&long[0]));
}

#[test]
fn secrets_edit_window_validates_addresses_and_offers_at_most_eight_websites() {
    let mut rt = opened(row_before(), true);
    press(&mut rt, &opener(Part::Websites));
    for index in 2..rules::MAX_WEBSITES {
        press(&mut rt, "secret-edit-add-website");
        focused_field(&mut rt, index);
        rt.paste_content(ClipboardContent::new(format!("d{index}.test")));
        rt.frame(0.);
    }
    let last = focused_field(&mut rt, 7);
    press(&mut rt, "secret-edit-add-website");
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.label.as_deref() == Some("Website 8 of 8"))
    );
    assert!(!rt.elements().iter().any(|e| {
        !e.exiting
            && e.label
                .as_deref()
                .is_some_and(|label| label.starts_with("Website 9"))
    }));
    type_at(&mut rt, &last, " invalid address");
    wait(&mut rt, "the address field says why it is invalid", |rt| {
        has_words(
            rt,
            "The host must be a plain lowercase host name, such as api.example.com.",
        )
    });
    key(&mut rt, Key::Enter);
    quiet("a wrong address cannot go to the vault");
    key(&mut rt, Key::Escape);
    assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
}

#[test]
fn secrets_edit_window_waiting_closes_the_part_and_hides_both_buttons() {
    let mut rt = opened(row_before(), true);
    new_value(&mut rt);
    key(&mut rt, Key::Enter);
    let waiting = sample(REFUSALS)["waiting_edit"].clone();
    edit_reply(&mut rt, &waiting);
    let mut row = row_before();
    row["awaits"] = waiting["error"]["computer"].clone();
    list(&mut rt, vec![row]);
    wait(&mut rt, "the row names the vault it is waiting for", |rt| {
        has_words(rt, "Changing… Waiting for Travel vault.")
    });
    assert!(rt.state.panes.sign_ins.secrets.edit.is_none());
    assert!(rect_of(&rt, &opener(Part::Websites)).is_none());
    assert!(rect_of(&rt, &opener(Part::Key)).is_none());
}
