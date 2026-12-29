//! Drive only the recording transport. The other computer is never connected.

use super::*;
use alfonso_core::wire::computer_ids::{Ids, Row};
use alfonso_core::wire::secrets::{self, Failure};
use serde_json::json;

const SAMPLES: &str =
    include_str!("../../../../../fixtures/secret-delete-elsewhere-v1/samples.json");
const NAMED: &str = "unreachable_named_target";
const UNNAMED: &str = "unpaired_unnamed_target";
const CAPABILITY: &str = "secret-delete-elsewhere/v1";

fn case(name: &str) -> Value {
    let rows: Value = serde_json::from_str(SAMPLES).unwrap();
    rows["recorded"][name].clone()
}

fn declare(s: &mut App, link: u64, op: &str, capability: &str) {
    let catalog = serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id": "claustrum", "control_ops": [], "ready": true, "nonce_verified": true,
        "capabilities": {"provides": [capability], "requires": [], "must_never_reach": []},
        "roles": [{"role": "management_surface", "operations": [{"name": op, "kind": "mutate"}],
            "config_schema": {}, "observability": [], "identity_scope": []}],
    }]}))
    .unwrap();
    s.data.local_vault.observe(link, Some(&catalog));
}

fn answer(rt: &mut Runtime<App>, method: &str, row: &Value) -> Value {
    reply(rt, method, &json!({"reply":row["body"]}).to_string())
}

fn connect(rt: &mut Runtime<App>, sample: &Value, named: bool) {
    let computer = sample["list"]["body"]["result"]["programs_elsewhere"][0]["computer"]
        .as_str()
        .unwrap();
    answer(rt, "secret.list", &sample["list"]);
    rt.update(|s, _| {
        declare(s, 1, "secret.delete", CAPABILITY);
        s.data.sign_ins_transport_epoch = Some(1);
        s.data.computers.ids = Some(Ids {
            here: None,
            paired: if named {
                vec![Row {
                    fingerprint: computer.strip_prefix("fed-computer:").unwrap().into(),
                    name: Some("Birch".into()),
                    machine: "offline".into(),
                }]
            } else {
                vec![]
            },
        });
    });
    let remote = super::super::there::id(computer, "sudo");
    press(rt, &format!("secrets-1-disclose-{remote}"));
    wait(rt, "only the other password opens", |rt| {
        rt.state.panes.sign_ins.secrets.opened.as_deref() == Some(&remote)
    });
    quiet("opening the row cannot even issue a preview");
}

fn button(rt: &Runtime<App>, prefix: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|key| key.starts_with(prefix))
}

fn prepare(rt: &mut Runtime<App>, sample: &Value) -> String {
    wait(rt, "the vault offers a targeted delete", |rt| {
        button(rt, "secrets-delete-there-").is_some()
    });
    let key = button(rt, "secrets-delete-there-").unwrap();
    press(rt, &key);
    let request = answer(rt, "secret.delete", &sample["prepare"]);
    let mut expected = sample["prepare"]["request"].clone();
    expected["params"]["items"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(request, expected);
    quiet("review cannot confirm itself");
    wait(rt, "the confirmation is reachable", |rt| {
        button(rt, "secrets-confirm-there-").is_some()
    });
    button(rt, "secrets-confirm-there-").unwrap()
}

#[test]
fn a_second_press_deletes_only_the_listed_copies_and_never_the_local_sudo() {
    for (name, label) in [
        (NAMED, "Birch"),
        (UNNAMED, "a computer that was removed (00000041)"),
    ] {
        let sample = case(name);
        let mut rt = window(HOME);
        connect(&mut rt, &sample, name == NAMED);
        let control = prepare(&mut rt, &sample);
        assert!(has_words(
            &rt,
            &format!("Delete the saved sudo password “sudo” for {label}?")
        ));
        assert!(has_words(
            &rt,
            "Your computers will remove these 2 copies when they sync. This won’t change the login password or delete a newer copy."
        ));
        if name == NAMED {
            wait(&mut rt, "the question takes the keyboard", |rt| {
                rt.elements()
                    .iter()
                    .any(|e| e.focused && e.key.as_deref() == Some(&control))
            });
            key(&mut rt, Key::Enter);
        } else {
            press(&mut rt, &control);
        }
        REQUESTS.with_borrow(|waiting| assert_eq!(waiting[0].0.options().timeout.as_secs(), 300));
        let commit = answer(&mut rt, "secret.delete", &sample["commit"]);
        assert_eq!(commit, sample["commit"]["request"]);
        answer(&mut rt, "secret.list", &sample["list_after"]);
        let book = &rt.state.panes.sign_ins.secrets.book;
        assert!(book.entry("sudo").is_some());
        assert!(!book.lists_there());
        quiet("only the reviewed envelope was sent");
    }
}

#[test]
fn old_or_different_vault_and_partial_rows_never_offer_a_delete() {
    for (name, link, op, cap) in [
        (NAMED, 1, "secret.delete", "other/v1"),
        (NAMED, 1, "secret.list", CAPABILITY),
        (NAMED, 2, "secret.delete", CAPABILITY),
        ("update_needed", 1, "secret.delete", CAPABILITY),
    ] {
        let mut rt = window(HOME);
        connect(&mut rt, &case(name), true);
        rt.update(|s, _| declare(s, link, op, cap));
        wait(&mut rt, "the same password is visible", |rt| {
            has_words(rt, "For sudo as root") && button(rt, "secrets-delete-there-").is_none()
        });
        assert!(rect_of(&rt, detail::DELETE).is_none());
        quiet("a name-only delete must not replace the missing operation");
    }
}

#[test]
fn changed_version_or_withdrawn_offer_invalidates_the_open_confirmation() {
    let sample = case("change_between_prepare_and_commit");
    for changed in [true, false] {
        let mut rt = window(HOME);
        connect(&mut rt, &sample, true);
        let key = prepare(&mut rt, &sample);
        let rect = rect_of(&rt, &key).unwrap();
        rt.update(|s, _| {
            if changed {
                let bytes = serde_json::to_vec(&sample["list_before_commit"]["body"]).unwrap();
                let listed = secrets::decode_list(&bytes).unwrap();
                s.panes.sign_ins.secrets.book.set_list(Ok(listed));
            } else {
                declare(s, 1, "secret.delete", "other/v1");
            }
        });
        click(&mut rt, rect);
        wait(&mut rt, "the old confirmation disappears", |rt| {
            rect_of(rt, &key).is_none()
        });
        quiet("the old question cannot act on a different listing");
    }
}

#[test]
fn expired_or_refused_or_unanswered_delete_reads_back_once_and_never_sends_again() {
    // The Android example starts from the same listing. Use its refusal
    // and newer listing, but expect the desktop’s own confirmation request.
    let sample = case(NAMED);
    let changed = case("change_between_prepare_and_commit");
    assert_eq!(sample["list"]["body"], changed["list"]["body"]);
    assert_eq!(
        changed["commit"]["body"]["result"]["error"]["code"],
        "not_found"
    );
    for case in ["expired", "changed", "lost", "storage"] {
        let mut rt = window(HOME);
        connect(&mut rt, &sample, true);
        let control = prepare(&mut rt, &sample);
        if case == "expired" {
            rt.update(|s, _| s.panes.sign_ins.secrets.driver.test_now = Some(1_700_000_600_000));
        }
        press(&mut rt, &control);
        if case == "changed" {
            let request = answer(&mut rt, "secret.delete", &changed["commit"]);
            assert_eq!(request, sample["commit"]["request"]);
        } else if case == "storage" {
            let failed = json!({"body":{"result":{"error":{"code":"store_error"}}}});
            let request = answer(&mut rt, "secret.delete", &failed);
            assert_eq!(request, sample["commit"]["request"]);
        } else if case == "lost" {
            let (purpose, message) = REQUESTS.with_borrow_mut(|calls| calls.pop().unwrap());
            assert_eq!(message, sample["commit"]["request"]);
            rt.update(|s, tx| driver::receive(s, purpose, Err(Failure::Unanswered), tx));
        }
        answer(&mut rt, "secret.list", &changed["list_before_commit"]);
        let page = &rt.state.panes.sign_ins.secrets;
        let notice = page.notice.as_deref().unwrap();
        assert!(
            notice.contains(match case {
                "expired" => "expired",
                "changed" => "Nothing was deleted",
                _ => "Couldn’t tell whether",
            }),
            "{notice}"
        );
        assert!(page.question.is_none());
        assert!(page.book.entry("sudo").is_some());
        quiet("no automatic retry");
    }
}

#[test]
fn escape_dismisses_the_review_without_deleting() {
    let sample = case(NAMED);
    let mut rt = window(HOME);
    connect(&mut rt, &sample, true);
    let control = prepare(&mut rt, &sample);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closes the question", |rt| {
        rect_of(rt, &control).is_none()
    });
    quiet("Escape sends nothing");
}
