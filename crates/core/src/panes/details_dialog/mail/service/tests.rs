use serde_json::{Value, json};

use super::*;
use crate::panes::details_dialog::mail::{Assignment, Clock, Read, SourceRead, Sources, words};

const MIRA: &str = "agent_0123456789abcdef";
const CEDAR: &str = "agent_1123456789abcdef";
const HERE: &str = "01010101010101010101010101010101";

struct NamesRead;

impl Names for NamesRead {
    fn computer(&self, id: &str) -> Computer {
        Computer {
            id: id.into(),
            name: if id == HERE {
                "Birch"
            } else {
                "another computer"
            }
            .into(),
            here: id == HERE,
        }
    }

    fn agent(&self, id: &str) -> Agent {
        Agent {
            id: id.into(),
            name: if id == MIRA { "Mira" } else { "Cedar" }.into(),
        }
    }
}

fn registry(file: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/mail-assignments-v1-pretag")
        .join(file);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn apple(case: &str) -> Value {
    include_str!("../../../../../../../fixtures/apple-mail-source-draft-3/management.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|sample| sample["case"] == case)
        .unwrap()["response"]
        .clone()
}

fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, wire::Error> {
    wire::decode(&serde_json::to_vec(value).unwrap())
}

fn owners(assignments: Value) -> Option<wire::Assignments> {
    Some(decode(&json!({"result":{"sync_state":"current","log_position":"11","assignments":assignments}})).unwrap())
}

#[test]
fn mail_producer_picker_rows_keep_separate_account_ids_and_fleet_ownership() {
    for (case, expected) in [
        ("picker", ["Birch", "Use Gmail instead"]),
        ("picker-duplicate", ["Twice on Birch", "Twice on Birch"]),
        ("picker-renamed", ["Birch", "Birch"]),
        ("picker-repeat", ["Birch", "Use Gmail instead"]),
    ] {
        let rows = addresses(
            decode(&apple(case)).unwrap(),
            owners(json!([])),
            &NamesRead.computer(HERE),
            &NamesRead,
        );
        assert_eq!(rows.rows.len(), 2);
        assert_ne!(rows.rows[0].id, rows.rows[1].id);
        for (row, want) in rows.rows.iter().zip(expected) {
            assert_eq!(row.picker(MIRA, "Mira", "Birch").end.as_deref(), Some(want));
            if case == "picker-renamed" {
                assert!(row.selectable(MIRA));
                assert_eq!(rows.same_address_account(row), row.account_name.as_deref());
            }
            if case == "picker-duplicate" {
                // Picking the row can explain the duplicate, but cannot prepare it.
                assert!(
                    crate::panes::details_dialog::mail::Target::New(Box::new(row.clone()))
                        .prepare(MIRA, Rule::default(), false)
                        .is_none()
                );
                assert_eq!(
                    row.twice().unwrap().0,
                    "Mail on Birch has two accounts named “Office” with this address."
                );
            }
        }
    }
    let mut row = registry("assignments-read.json")["reply"]["result"]["assignments"][0].clone();
    row["normalized_address"] = json!("billing+uk@example.com");
    row["agent_id"] = json!(CEDAR);
    let rows = addresses(
        decode(&apple("picker")).unwrap(),
        owners(json!([row])),
        &NamesRead.computer(HERE),
        &NamesRead,
    );
    assert_eq!(
        rows.rows[0].picker(MIRA, "Mira", "Birch").end.as_deref(),
        Some("Cedar")
    );
    // Who has which address couldn't be read: the readable ones can be picked
    // all the same, and the list doesn't say that it lacks any.
    let rows = addresses(
        decode(&apple("picker")).unwrap(),
        None,
        &NamesRead.computer(HERE),
        &NamesRead,
    );
    assert!(rows.rows[0].selectable(MIRA) && !rows.rows[1].selectable(MIRA));
    assert_eq!(rows.rows[0].owner, None);
    assert_eq!(rows.incomplete_words(), None);
    let unavailable = decode::<wire::Addresses>(&apple("picker-incomplete"));
    assert!(
        matches!(unavailable, Err(wire::Error::Refused(error)) if error.code == wire::RefusalCode::SourceUnavailable)
    );
}

/// While Gmail gives no address to a Fonso, a Google account in Apple Mail
/// doesn't send the person there.
#[test]
fn a_google_account_in_apple_mail_waits_while_gmail_does() {
    let page = |value| {
        let names = NamesRead;
        let read = addresses(value, owners(json!([])), &names.computer(HERE), &names);
        Read::Known(SourceRead {
            addresses: read,
            checks: vec![],
        })
    };
    let gmail = |not_yet: bool| {
        let row = json!({"address_id": "b".repeat(64), "address": "billing@example.com",
            "account_name": "Mira", "can_assign": !not_yet,
            "reason": not_yet.then_some("not_yet")});
        decode(&json!({"result": {"source": "gmail", "addresses": [row]}})).unwrap()
    };
    let ends = |not_yet: bool| -> Vec<Option<String>> {
        let sources = Sources {
            gmail: page(gmail(not_yet)),
            apple: page(decode(&apple("picker")).unwrap()),
        };
        let shown = sources.addresses();
        let later = shown
            .rows
            .iter()
            .filter(|row| row.availability == Availability::NotYet);
        assert!(later.clone().all(|row| !row.selectable(MIRA)));
        shown
            .rows
            .iter()
            .map(|row| row.picker(MIRA, "Mira", "Birch").end)
            .collect()
    };
    let has = |ends: &[Option<String>], text: &str| {
        ends.iter()
            .filter(|end| end.as_deref() == Some(text))
            .count()
    };
    let (now, later) = (ends(false), ends(true));
    assert_eq!(has(&now, "Use Gmail instead"), 1);
    assert_eq!(has(&later, "Use Gmail instead"), 0);
    assert_eq!(has(&later, "Comes with a later version"), 2);
    assert_eq!(has(&later, "Birch"), has(&now, "Birch"));
}

/// Apple Mail can hold an account whose name and address it can't read. It
/// must not take the readable accounts out of the picker.
#[test]
fn an_unreadable_mail_account_leaves_the_others_in_the_picker() {
    let whole = apple("picker");
    let listed = whole["result"]["addresses"].as_array().unwrap().len();
    let read = |extra: serde_json::Value| {
        let mut answer = whole.clone();
        answer["result"]["addresses"]
            .as_array_mut()
            .unwrap()
            .push(extra);
        addresses(
            decode(&answer).unwrap(),
            owners(json!([])),
            &NamesRead.computer(HERE),
            &NamesRead,
        )
    };
    let unreadable =
        json!({"address_id": "a".repeat(64), "can_assign": false, "reason": "not_readable"});
    let mut empty = unreadable.clone();
    empty["address"] = json!("");
    empty["account_name"] = json!("");
    for row in [unreadable, empty] {
        let shown = read(row);
        assert_eq!(shown.rows.len(), listed);
        assert_eq!(
            shown.incomplete_words().as_deref(),
            Some("Alfonso couldn’t check addresses on Birch.")
        );
    }
    let twin = whole["result"]["addresses"][0].clone();
    assert_eq!(read(twin).rows.len(), listed - 1);
}

/// Apple Mail's own replies: an account without a readable name doesn't take
/// the other one's choice away, and one whose addresses are unreadable makes
/// Apple Mail withhold every choice, because it could include any address.
#[test]
fn apple_mails_unreadable_accounts_stand_as_it_lists_them() {
    let replies: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/apple-mail-picker-pair-v1-pretag/picker-pair.json"
    ))
    .unwrap();
    let shown: Vec<_> = replies
        .iter()
        .map(|reply| {
            addresses(
                decode(reply).unwrap(),
                owners(json!([])),
                &NamesRead.computer(HERE),
                &NamesRead,
            )
        })
        .collect();
    let row = |at: usize, address: &str| {
        let row = shown[at]
            .rows
            .iter()
            .find(|row| row.mailbox.address == address)
            .unwrap_or_else(|| panic!("{address}"));
        (row.account_name.clone(), row.availability.clone())
    };
    let office = "bill.ing+orders@example.org";
    assert_eq!(
        row(0, office),
        (Some("Office".into()), Availability::Available)
    );
    assert_eq!(
        row(0, "other@example.org"),
        (None, Availability::NotReadable)
    );
    assert_eq!(shown[0].incomplete_words(), None);
    assert_eq!(
        row(1, office),
        (Some("Office".into()), Availability::NotReadable)
    );
    assert_eq!(shown[1].rows.len(), 1);
    assert_eq!(
        shown[1].incomplete_words().as_deref(),
        Some("Alfonso couldn’t check addresses on Birch.")
    );
}

#[test]
fn mail_checks_join_only_at_the_exact_revision_in_either_order() {
    let answer = registry("assignments-read.json");
    let mut rows = assignments(MIRA, decode(&answer["reply"]).unwrap(), &NamesRead).unwrap();
    assert_eq!(rows.rows[0].mailbox.address, "billing+uk@example.com");
    let recorded = page_revision();
    rows.rows[0].key = recorded.clone();
    let row_words = |rows: &Read<Assignments>, sources: &Sources| {
        let overview = sources.join(rows, None).unwrap();
        overview.assignments[0]
            .row(
                "Mira",
                &overview.limit,
                Clock {
                    now: 1798586540000,
                    zone: crate::clock::Zone::Utc,
                },
            )
            .line
    };
    let ready = check(
        &recorded,
        decode(&apple("ready")).unwrap(),
        Source::AppleMail,
        &NamesRead,
    )
    .unwrap();
    let checks = |one| {
        Read::Known(SourceRead {
            checks: vec![one],
            ..Default::default()
        })
    };
    let mut sources_then_assignments = Sources {
        apple: checks(ready.clone()),
        ..Default::default()
    };
    assert!(sources_then_assignments.join(&Read::Unread, None).is_none());
    let assigned = Read::Known(rows);
    let mut assignments_then_sources = Sources::default();
    assert_eq!(
        row_words(&assigned, &assignments_then_sources),
        words::UNKNOWN
    );
    assignments_then_sources.apple = checks(ready.clone());
    assert_eq!(
        row_words(&assigned, &assignments_then_sources),
        row_words(&assigned, &sources_then_assignments)
    );
    assert!(
        row_words(&assigned, &assignments_then_sources).starts_with("From partner@example.org")
    );
    let mut old = ready;
    old.key.revision = "6".into();
    sources_then_assignments.apple = checks(old);
    assert_eq!(
        row_words(&assigned, &sources_then_assignments),
        words::UNKNOWN
    );
    let closed = check(
        &recorded,
        decode(&apple("closed-after-gap")).unwrap(),
        Source::AppleMail,
        &NamesRead,
    )
    .unwrap();
    assert!(
        closed
            .problems
            .iter()
            .any(|status| matches!(status, Status::Missed(gap) if gap.id == "gap-2"))
    );
    sources_then_assignments.apple = checks(closed);
    assert_eq!(
        row_words(&assigned, &sources_then_assignments),
        "Mail is closed on Birch. Open it there and let it fetch new mail."
    );
    sources_then_assignments.apple = checks(
        check(
            &recorded,
            decode(&apple("clock")).unwrap(),
            Source::AppleMail,
            &NamesRead,
        )
        .unwrap(),
    );
    assert_eq!(
        row_words(&assigned, &sources_then_assignments),
        "The clock on Birch is wrong. Set it right to get this mail."
    );
    assert!(decode::<wire::GapAcknowledged>(&apple("gap")).is_ok());
    assert!(decode::<wire::Empty>(&apple("invalidation")).is_ok());
    let older = decode::<wire::GapAcknowledged>(&apple("older-gap")).unwrap_err();
    assert_eq!(
        refusal(&older, &NamesRead).words(),
        "Something changed. Check it before trying again."
    );
}

fn page_revision() -> Revision {
    Revision {
        assignment_id: "assignment-1".into(),
        revision: "7".into(),
    }
}

fn gmail(case: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/gmail-source-v1-pretag")
        .join(case);
    let recording: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    recording["reply"]["body"].clone()
}

#[test]
fn mail_served_gmail_picker_and_check_states_reach_the_page() {
    let computer = NamesRead.computer(HERE);
    let picker = addresses(
        decode(&gmail("source-addresses.json")).unwrap(),
        owners(json!([])),
        &computer,
        &NamesRead,
    );
    let address = &picker.rows[0];
    assert_eq!(address.mailbox.source, Source::Gmail);
    assert_eq!(address.account_name.as_deref(), Some("billing@example.com"));
    assert!(address.selectable(MIRA));

    let key = Revision {
        assignment_id: "00000000000000000000000000000004".into(),
        revision: "7".into(),
    };
    let assigned = Read::Known(Assignments {
        rows: vec![SavedAssignment {
            key: key.clone(),
            mailbox: address.mailbox.clone(),
            rule: Rule::default(),
            pending: false,
        }],
        ..Default::default()
    });
    let clock = Clock {
        now: 1798586540000,
        zone: crate::clock::Zone::Utc,
    };
    use crate::panes::details_dialog::mail::Action;
    for (file, prefix, action, dismiss) in [
        ("state-ok.json", "All new mail · last checked", None, false),
        (
            "state-gap.json",
            "Checks may have missed mail",
            Some(Action::Open(Source::Gmail)),
            true,
        ),
        (
            "state-starting.json",
            "Checks haven’t started yet.",
            None,
            false,
        ),
        (
            "state-limit-reached.json",
            "Google’s limit for today is reached.",
            None,
            false,
        ),
        (
            "state-clock-wrong.json",
            "The clock on Birch is wrong.",
            None,
            false,
        ),
        ("state-permission-missing.json", words::UNKNOWN, None, false),
        ("state-sign-in-elsewhere.json", words::UNKNOWN, None, false),
        (
            "state-sign-in-here.json",
            "Google wants you to sign in again.",
            Some(Action::SignIn {
                credential: "oauth:google-workspace:work".into(),
                address: "billing@example.com".into(),
            }),
            false,
        ),
        (
            "state-sign-in-removed.json",
            "Gmail isn’t connected any more.",
            Some(Action::ReconnectGmail {
                address: "billing@example.com".into(),
            }),
            false,
        ),
    ] {
        let check = check(
            &key,
            decode(&gmail(file)).unwrap(),
            Source::Gmail,
            &NamesRead,
        )
        .unwrap();
        let sources = Sources {
            gmail: Read::Known(SourceRead {
                checks: vec![check],
                ..Default::default()
            }),
            ..Default::default()
        };
        let overview = sources.join(&assigned, None).unwrap();
        let row = &overview.assignments[0];
        let words = row.row("Mira", &overview.limit, clock);
        assert!(words.line.starts_with(prefix), "{file}: {}", words.line);
        assert!(words.action == action, "{file}: wrong action");
        assert_eq!(words.dismiss, dismiss, "{file}");
        if dismiss {
            let Status::Missed(gap) = &row.state else {
                panic!("expected a gap")
            };
            assert_eq!(gap.id, "opaque-9");
            assert!(decode::<wire::GapAcknowledged>(&gmail("gap-seen.json")).is_ok());
        }
    }
}

#[test]
fn mail_automation_source_reads_recorded_states() {
    use crate::panes::details_dialog::mail::PermissionState;

    macro_rules! recording {
        ($name:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/permission-mail-automation-v1/",
                $name
            ))
        };
    }
    let key = Revision {
        assignment_id: "first-assignment".into(),
        revision: "2".into(),
    };
    assert_eq!(
        key.source_request()
            .unwrap()
            .request(wire::Provider::AppleMail)
            .2,
        recording!("source-state-request.json")
    );
    for (bytes, state) in [
        (
            recording!("source-not-requested-response.json").as_slice(),
            PermissionState::NotRequested,
        ),
        (
            recording!("source-denied-response.json").as_slice(),
            PermissionState::Denied,
        ),
    ] {
        let value = wire::decode(bytes).unwrap();
        let check = check(&key, value, Source::AppleMail, &NamesRead).unwrap();
        assert_eq!(check.problems, [Status::PermissionMissing(Some(state))]);
    }
}

#[test]
fn mail_automation_source_distinguishes_denied_from_optional_or_unknown_state() {
    use crate::panes::details_dialog::mail::{Action, PermissionState, Tone};

    let key = Revision {
        assignment_id: "00000000000000000000000000000004".into(),
        revision: "7".into(),
    };
    let clock = Clock {
        now: 1798586540000,
        zone: crate::clock::Zone::Utc,
    };
    for (wire_state, expected) in [
        (Some("not_requested"), Some(PermissionState::NotRequested)),
        (Some("denied"), Some(PermissionState::Denied)),
        (None, None),
        (Some("new_state"), None),
    ] {
        let mut state = json!({"code": "permission_missing", "permission": "automation"});
        if let Some(value) = wire_state {
            state["permission_state"] = json!(value);
        }
        let value = json!({"result": {
            "assignment_id": key.assignment_id, "revision": "7", "last_checked_ms": null,
            "next_check_ms": null, "state": state,
        }});
        let check = check(&key, decode(&value).unwrap(), Source::AppleMail, &NamesRead).unwrap();
        assert_eq!(check.problems, [Status::PermissionMissing(expected)]);
        let mut row = Assignment {
            key: key.clone(),
            mailbox: Mailbox {
                source: Source::AppleMail,
                address: "office@example.com".into(),
                computer: NamesRead.computer(HERE),
            },
            rule: Rule::default(),
            last_checked: None,
            checks_less_often: false,
            state: check.problems[0].clone(),
        };
        let words = row.row("Mira", &Default::default(), clock);
        assert!(words.tone == Tone::Stopped);
        if expected == Some(PermissionState::Denied) {
            assert_eq!(
                words.line,
                "macOS doesn’t allow it. Turn on Mail under Browser and Computer Use in System Settings → Privacy & Security → Automation."
            );
            assert!(words.action == Some(Action::OpenAutomationSettings));
        } else {
            assert_eq!(
                words.line,
                "macOS hasn’t allowed this computer’s mail to be read yet."
            );
            assert!(words.action == Some(Action::AskAutomation));
        }
        row.mailbox.computer.here = false;
        let words = row.row("Mira", &Default::default(), clock);
        assert_eq!(
            words.line,
            "macOS on Birch hasn’t allowed its mail to be read yet. Turn it on in Alfonso there."
        );
        assert!(words.action.is_none());
        assert!(words.tone == Tone::Stopped);
    }
}

/// Mail signs in by itself, so nothing here can bring its account back.
#[test]
fn mail_for_an_account_that_apple_mail_lost_sends_the_person_to_mail() {
    let key = Revision {
        assignment_id: "00000000000000000000000000000004".into(),
        revision: "7".into(),
    };
    let row = |here: &str| {
        let gone = decode(&gmail("state-sign-in-removed.json")).unwrap();
        let state = check(&key, gone, Source::AppleMail, &NamesRead)
            .unwrap()
            .problems
            .remove(0);
        let assigned = Assignment {
            key: key.clone(),
            mailbox: Mailbox {
                source: Source::AppleMail,
                address: "office@example.com".into(),
                computer: NamesRead.computer(here),
            },
            rule: Rule::default(),
            last_checked: None,
            checks_less_often: false,
            state,
        };
        let clock = Clock {
            now: 1798586540000,
            zone: crate::clock::Zone::Utc,
        };
        assigned.row("Mira", &Default::default(), clock)
    };
    use crate::panes::details_dialog::mail::Action;
    let here = row(HERE);
    assert_eq!(
        here.line,
        "Mail on Birch no longer offers this address. Check the account in Mail."
    );
    assert!(here.action == Some(Action::Open(Source::AppleMail)));
    assert!(row("elsewhere").action.is_none());
}

#[test]
fn mail_registry_refusals_and_uncertain_commit_outcomes_use_page_words() {
    for (file, want) in [
        ("prepare-address-taken.json", "Cedar has this address now."),
        (
            "prepare-too-old.json",
            "Update CortexKit on Birch to make this change. If you no longer have it, remove it under Computers.",
        ),
        (
            "prepare-refused-direct.json",
            "The change couldn’t be made.",
        ),
        (
            "assignments-read-refused-direct.json",
            "The change couldn’t be made.",
        ),
        ("commit-refused-direct.json", "The change couldn’t be made."),
        ("result-refused-direct.json", "The change couldn’t be made."),
    ] {
        assert_eq!(
            refusal(
                &decode::<Value>(&registry(file)["reply"]).unwrap_err(),
                &NamesRead
            )
            .words(),
            want
        );
    }
    for (code, want) in [
        ("review_ended", "This review ended. Check the change again."),
        ("not_verified", "The change couldn’t be made."),
        ("too_many", "At most 32 addresses."),
        (
            "not_an_address",
            "From has an address that wasn’t accepted.",
        ),
        ("subject_too_long", "At most 256 characters."),
        ("computer_unreachable", "Alfonso can’t reach Birch."),
        ("a_new_refusal", "The change couldn’t be made."),
    ] {
        let body = json!({"error":{"code":code,"message":"Do not show this","detail":{"computer_id":HERE}}});
        assert_eq!(
            refusal(&decode::<Value>(&body).unwrap_err(), &NamesRead).words(),
            want
        );
    }
    for (file, expected) in [
        ("commit-active.json", Outcome::Done),
        ("commit-pending.json", Outcome::Done),
        ("commit-move.json", Outcome::Done),
        ("commit-edit.json", Outcome::Done),
        ("commit-unassign.json", Outcome::Done),
        ("result-unassign-done.json", Outcome::Done),
        ("result-done.json", Outcome::Done),
        (
            "result-not-done.json",
            Outcome::NotDone(Some(Refusal::Changed)),
        ),
        ("result-unknown.json", Outcome::Unknown),
    ] {
        assert_eq!(
            outcome(MIRA, decode(&registry(file)["reply"]), &NamesRead),
            expected
        );
    }
    assert_eq!(
        outcome(MIRA, Err(wire::Error::Unreadable), &NamesRead),
        Outcome::Unknown
    );
}

/// The first form is what Fonsos and Projects 0.1.189 sent in its trial.
#[test]
fn an_unassigned_address_is_done_in_both_forms_of_the_answer() {
    let done = |more: Value| {
        let mut answer = json!({
            "status": "done", "change_kind": "unassign",
            "assignment_id": "assignment_01", "restriction_revision": "1"
        });
        let fields = more.as_object().unwrap().clone();
        answer.as_object_mut().unwrap().extend(fields);
        outcome(MIRA, decode(&json!({"result": answer})), &NamesRead)
    };
    assert_eq!(done(json!({"removed": true})), Outcome::Done);
    assert_eq!(
        done(json!({"revision": "2", "state": "removed", "removed": true})),
        Outcome::Done
    );
    for unclear in [
        json!({}),
        json!({"removed": false}),
        json!({"state": "active", "removed": true}),
    ] {
        assert_ne!(done(unclear), Outcome::Done);
    }
}

#[test]
fn mail_only_blames_verification_when_the_reply_names_a_decline_or_failed_check() {
    for (cause, reason, expected) in [
        (None, None, Refusal::Other),
        (Some("operator_summary_invalid"), None, Refusal::Other),
        (
            Some("operator_presence_unavailable"),
            Some("queue_wait"),
            Refusal::Other,
        ),
        (
            Some("operator_presence_unavailable"),
            Some("timeout"),
            Refusal::NotVerified,
        ),
        (
            Some("operator_declined"),
            Some("caller_cancelled"),
            Refusal::Other,
        ),
        (
            Some("operator_declined"),
            Some("person"),
            Refusal::NotVerified,
        ),
        (
            Some("operator_confirmation_declined"),
            None,
            Refusal::NotVerified,
        ),
        (Some("a_new_cause"), None, Refusal::Other),
    ] {
        for reply in [
            json!({"result":{"status":"not_done", "code":"not_verified", "cause":cause, "detail":{"reason":reason}}}),
            json!({"error":{"code":"not_verified", "message":"Do not show this", "cause":cause, "detail":{"reason":reason}}}),
        ] {
            assert_eq!(
                outcome(MIRA, decode(&reply), &NamesRead),
                Outcome::NotDone(Some(expected.clone())),
                "{reply}"
            );
        }
    }
    // As the service has answered them, with the cause in `detail`.
    for (file, expected) in [
        ("commit-not-verified-declined.json", Refusal::NotVerified),
        ("commit-not-verified-not-shown.json", Refusal::Other),
    ] {
        assert_eq!(
            outcome(MIRA, decode(&registry(file)["reply"]), &NamesRead),
            Outcome::NotDone(Some(expected)),
            "{file}"
        );
    }
    let reply = json!({"error":{"code":"operator_summary_invalid", "message":"Do not show this"}});
    assert_eq!(
        outcome(MIRA, decode(&reply), &NamesRead),
        Outcome::NotDone(Some(Refusal::Other))
    );
}

#[test]
fn mail_says_when_this_computer_has_lost_the_main_one() {
    let mut reply = registry("assignments-read.json")["reply"].clone();
    let agent = reply["result"]["agent_id"].as_str().unwrap().to_owned();
    let read = |reply: &Value| assignments(&agent, decode(reply).unwrap(), &NamesRead);
    assert!(read(&reply).is_ok());
    for (state, refusal) in [("offline", Refusal::Offline), ("stale", Refusal::Other)] {
        reply["result"]["sync_state"] = json!(state);
        assert_eq!(read(&reply), Err(refusal), "{state}");
    }
}

#[test]
fn mail_served_reviews_bind_the_echoed_change_and_saved_assignment() {
    use crate::panes::details_dialog::mail::{Facts, Review, Target};
    for (file, button, verifies) in [
        ("prepare-assign.json", "Limit access and assign", true),
        ("prepare-move.json", "Move to Mira", true),
        ("prepare-narrow-edit.json", "Save", false),
        ("prepare-wide-edit.json", "Save", true),
        ("prepare-unassign.json", "Unassign", false),
    ] {
        let recording = registry(file);
        let request: wire::Prepare =
            serde_json::from_value(recording["request"]["params"].clone()).unwrap();
        let agent = request.agent_id.clone();
        let mut picker = Addresses::default();
        let mut assigned = Assignments::default();
        let mut held = registry("assignments-read.json")["reply"].clone();
        let (change, target) = match &request.change {
            wire::Change::Assign {
                address_id, rule, ..
            }
            | wire::Change::Move {
                address_id, rule, ..
            } => {
                let source = decode(&json!({"result":{"source":"gmail","addresses":[{
                    "address_id":address_id,"address":"billing@example.com","account_name":"Accounts","can_assign":true
                }]}})).unwrap();
                let previous = &recording["reply"]["result"]["previous"];
                let fleet = if previous.is_null() {
                    json!([])
                } else {
                    let row = &mut held["result"]["assignments"][0];
                    row["address"] = json!("billing@example.com");
                    row["normalized_address"] = row["address"].clone();
                    for field in ["agent_id", "assignment_id", "revision"] {
                        row[field] = previous[field].clone();
                    }
                    json!([row])
                };
                picker = addresses(source, owners(fleet), &NamesRead.computer(HERE), &NamesRead);
                let picked = picker.rows[0].clone();
                let address = picked.id.clone();
                let rule = words_rule(rule.clone());
                let change = match &picked.owner {
                    Some(from) => Change::Move {
                        address,
                        from: from.clone(),
                        rule,
                    },
                    None => Change::Assign { address, rule },
                };
                (change, Target::New(Box::new(picked)))
            }
            wire::Change::Edit {
                expected_revision, ..
            }
            | wire::Change::Unassign {
                expected_revision, ..
            } => {
                held["result"]["assignments"][0]["revision"] = json!(expected_revision);
                assigned = assignments(&agent, decode(&held).unwrap(), &NamesRead).unwrap();
                let row = &assigned.rows[0];
                let change = match &request.change {
                    wire::Change::Edit { rule, .. } => Change::Rules {
                        assignment: row.key.clone(),
                        rule: words_rule(rule.clone()),
                    },
                    _ => Change::Unassign {
                        assignment: row.key.clone(),
                    },
                };
                let overview = Sources::default()
                    .join(&Read::Known(assigned.clone()), None)
                    .unwrap();
                (
                    change,
                    Target::Existing(Box::new(overview.assignments[0].clone())),
                )
            }
            wire::Change::LiftLimit => unreachable!("lift has no mailbox target"),
        };
        let prepare = Prepare { agent, change };
        let review = || ReviewRequest::new(prepare.clone(), &picker, &assigned).unwrap();
        assert_eq!(review().wire, request);
        let prepared = review()
            .prepared(decode(&recording["reply"]).unwrap(), &NamesRead)
            .unwrap();
        assert_eq!(prepared.button("Mira"), button);
        assert_eq!(prepared.verifies, verifies);
        assert!(Review::take(prepared, &prepare, &target, Facts::default(), 1).is_some());
        let mut wrong = recording["reply"].clone();
        wrong["result"]["address"] = json!("different@example.org");
        assert_eq!(
            review().prepared(decode(&wrong).unwrap(), &NamesRead),
            Err(Refusal::Changed)
        );
        let mut wrong = recording["reply"].clone();
        wrong["result"]["agent_id"] = json!("another-agent");
        assert_eq!(
            review().prepared(decode(&wrong).unwrap(), &NamesRead),
            Err(Refusal::Changed)
        );
    }
}

#[test]
fn mail_lift_review_has_no_mailbox_and_requires_verification() {
    let recording = registry("prepare-lift-limit.json");
    let served: wire::Prepare =
        serde_json::from_value(recording["request"]["params"].clone()).unwrap();
    let prepare = Prepare {
        agent: served.agent_id.clone(),
        change: Change::LiftLimit,
    };
    let review = || {
        ReviewRequest::new(
            prepare.clone(),
            &Addresses::default(),
            &Assignments::default(),
        )
        .unwrap()
    };
    assert_eq!(review().wire, served);
    let mut prepared = review()
        .prepared(decode(&recording["reply"]).unwrap(), &NamesRead)
        .unwrap();
    assert!(prepared.verifies);
    assert!(prepared.mailbox.is_none());
    assert_eq!(prepared.button("Mira"), "Allow all mail");
    use crate::panes::details_dialog::mail::{Facts, Review, WiderAccess};
    assert!(Review::take_lift(prepared.clone(), &prepare, Facts::default(), 1).is_none());
    prepared.wider_access = Some(WiderAccess::default());
    assert!(Review::take_lift(prepared, &prepare, Facts::default(), 1).is_some());
    let mut unverified = recording["reply"].clone();
    unverified["result"]["needs_presence"] = json!(false);
    assert_eq!(
        review().prepared(decode(&unverified).unwrap(), &NamesRead),
        Err(Refusal::Changed)
    );

    let waiting = registry("assignments-read-after-lift-waiting.json");
    let rows = assignments(
        &prepare.agent,
        decode(&waiting["reply"]).unwrap(),
        &NamesRead,
    )
    .unwrap();
    assert_eq!(rows.limit.revision, "2");
    assert_eq!(
        rows.limit.ability_words().as_deref(),
        Some("Allowed. Birch hasn’t confirmed it yet.")
    );
    assert_eq!(
        outcome(
            &prepare.agent,
            decode(&registry("result-lift-limit-done.json")["reply"]),
            &NamesRead
        ),
        Outcome::Done
    );
    assert_eq!(
        outcome(
            "someone-else",
            decode(&registry("result-lift-limit-done.json")["reply"]),
            &NamesRead
        ),
        Outcome::Unknown
    );
}
