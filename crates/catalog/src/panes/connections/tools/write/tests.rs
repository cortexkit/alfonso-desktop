use std::time::Duration;

use serde_json::{Value, json};
use subc_protocol::ErrorBody;

use super::*;
use crate::panes::connections::tools::target::VaultIdentity;
use crate::panes::connections::tools::tests::{LATER, REVISION};

fn target() -> Target {
    Target {
        package: "@demo/demo-service".into(),
        source: Source::Catalog("2.3.0".into()),
        connection_id: "conn-1".into(),
        url: Some("https://Mcp.example.com/team-a/".into()),
        credential: Some("vault-row-1".into()),
        account: Some("person@example.com".into()),
        identity: VaultIdentity {
            name: Some("Demo".into()),
            account: Some("person".into()),
        },
    }
}

fn write(action: Action) -> Write {
    Write {
        target: target(),
        tool: "remove".into(),
        revision: REVISION.into(),
        action,
    }
}

const EVERY_ACTION: [Action; 6] = [
    Action::Approve,
    Action::TurnOff,
    Action::TurnOn,
    Action::Label(Choice::Read),
    Action::Label(Choice::Write),
    Action::Label(Choice::Destructive),
];

/// The body a request carries, `{method, params}`.
fn sent((_, _, body): Request) -> Value {
    serde_json::from_slice(&body).unwrap()
}

fn ok(body: Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&body).unwrap())
}

#[test]
fn each_change_sends_exactly_its_keys_and_a_revision_only_where_it_needs_one() {
    let set = |params: Value| json!({ "method": "connections.tools.set", "params": params });
    let cases = [
        (
            Action::Approve,
            json!({
                "method": "connections.tools.approve",
                "params": {
                    "connection_id": "conn-1",
                    "tools": [{ "name": "remove", "revision": REVISION }],
                },
            }),
        ),
        (
            Action::TurnOff,
            set(json!({ "connection_id": "conn-1", "tool": "remove", "off": true })),
        ),
        (
            Action::TurnOn,
            set(json!({
                "connection_id": "conn-1", "tool": "remove", "off": false, "revision": REVISION,
            })),
        ),
        (
            Action::Label(Choice::Read),
            set(json!({
                "connection_id": "conn-1", "tool": "remove", "label": "read", "revision": REVISION,
            })),
        ),
        (
            Action::Label(Choice::Write),
            set(json!({ "connection_id": "conn-1", "tool": "remove", "label": "write" })),
        ),
        (
            Action::Label(Choice::Destructive),
            set(json!({ "connection_id": "conn-1", "tool": "remove", "label": "destructive" })),
        ),
    ];
    for (action, expected) in cases {
        assert_eq!(sent(write(action).request()), expected, "{action:?}");
    }
}

#[test]
fn each_change_that_can_lift_a_restriction_waits_for_this_computers_confirmation() {
    for action in EVERY_ACTION {
        let deadline = write(action).deadline();
        let confirms = matches!(
            action,
            Action::Approve | Action::TurnOn | Action::Label(Choice::Read | Choice::Write)
        );
        assert_eq!(
            deadline,
            if confirms {
                Deadline::Confirmation
            } else {
                Deadline::Ordinary
            },
            "{action:?}"
        );
    }
    assert_eq!(
        Deadline::Confirmation
            .options(Op::ConnectionsToolsSet)
            .timeout,
        Duration::from_secs(300)
    );
    assert_eq!(
        Deadline::Ordinary.options(Op::ConnectionsToolsSet).timeout,
        crate::wire::call_options().timeout
    );
}

/// Service Connections' recording of a destructive tool labelled "write",
/// which asks the person first.
#[test]
fn a_less_strict_label_waits_for_the_person_and_says_when_they_declined() {
    let recorded: Value =
        serde_json::from_str(fixture!("connections-app-v1.26/tools-set-less-strict.json")).unwrap();
    let action = Action::Label(Choice::Write);
    let mut label = write(action);
    label.target.connection_id = "server-demo".into();
    assert_eq!(sent(label.request()), recorded["request"]);
    assert_eq!(label.deadline(), Deadline::Confirmation);
    assert_eq!(label.reply(ok(recorded["reply"]["body"].clone())), Ok(()));
    assert_eq!(
        words_for(action, ok(json!({ "outcome": "declined" }))),
        Some("The change was declined.")
    );
}

#[test]
fn each_change_is_its_own_operation() {
    let operations: Vec<Operation> = EVERY_ACTION
        .iter()
        .map(|action| write(*action).operation())
        .collect();
    for (i, one) in operations.iter().enumerate() {
        for other in &operations[i + 1..] {
            assert_ne!(one, other);
        }
    }
    assert_eq!(operations[0].kind, "connections.tools.approve");
    assert!(
        operations[1..]
            .iter()
            .all(|operation| operation.kind == "connections.tools.set")
    );
}

#[test]
fn every_bound_value_changes_the_operation() {
    let base = write(Action::TurnOn);
    let mut changed: Vec<Write> = Vec::new();
    let mut with = |change: &dyn Fn(&mut Write)| {
        let mut one = base.clone();
        change(&mut one);
        changed.push(one);
    };
    with(&|w| w.target.package.push('x'));
    with(&|w| w.target.source = Source::Catalog("2.3.1".into()));
    with(&|w| w.target.source = Source::Added("2.3.0".into()));
    with(&|w| w.target.connection_id = "conn-2".into());
    with(&|w| w.target.url = Some("https://Mcp.example.com/team-a".into()));
    with(&|w| w.target.url = None);
    with(&|w| w.target.credential = None);
    with(&|w| w.target.account = Some("other@example.com".into()));
    with(&|w| w.target.identity.name = None);
    with(&|w| w.target.identity.account = Some(String::new()));
    with(&|w| w.tool = "search".into());
    with(&|w| w.revision = LATER.into());
    for one in changed {
        assert_ne!(one.operation(), base.operation(), "{one:?}");
    }
}

#[test]
fn texts_run_together_never_give_the_same_operation() {
    // Read one after another, "conn-a" + "bc" and "conn-ab" + "c" are the
    // same letters.
    let mut first = write(Action::TurnOff);
    first.target.connection_id = "conn-a".into();
    first.tool = "bc".into();
    let mut second = write(Action::TurnOff);
    second.target.connection_id = "conn-ab".into();
    second.tool = "c".into();
    assert_eq!(
        format!("{}{}", first.target.connection_id, first.tool),
        format!("{}{}", second.target.connection_id, second.tool)
    );
    assert_ne!(first.operation(), second.operation());

    // A missing account and an empty one stay apart, as do an account and
    // a vault name that trade places.
    let mut missing = write(Action::TurnOff);
    missing.target.account = None;
    let mut empty = write(Action::TurnOff);
    empty.target.account = Some(String::new());
    assert_ne!(missing.operation(), empty.operation());

    let mut one = write(Action::TurnOff);
    one.target.account = Some("a".into());
    one.target.identity.name = None;
    let mut other = write(Action::TurnOff);
    other.target.account = None;
    other.target.identity.name = Some("a".into());
    assert_ne!(one.operation(), other.operation());
}

#[test]
fn a_change_is_made_only_when_the_answer_names_exactly_its_tool() {
    let approve = write(Action::Approve);
    assert_eq!(
        approve.reply(ok(json!({ "outcome": "approved", "tools": ["remove"] }))),
        Ok(())
    );
    for body in [
        json!({ "outcome": "approved", "tools": ["search"] }),
        json!({ "outcome": "approved", "tools": ["remove", "search"] }),
        json!({ "outcome": "updated", "tool": "remove" }),
    ] {
        assert_eq!(
            approve.reply(ok(body.clone())),
            Err(Refusal::Unconfirmed),
            "{body}"
        );
    }
    for action in &EVERY_ACTION[1..] {
        let set = write(*action);
        assert_eq!(
            set.reply(ok(json!({ "outcome": "updated", "tool": "remove" }))),
            Ok(()),
            "{action:?}"
        );
        for body in [
            json!({ "outcome": "updated", "tool": "search" }),
            json!({ "outcome": "approved", "tools": ["remove"] }),
        ] {
            assert_eq!(
                set.reply(ok(body.clone())),
                Err(Refusal::Unconfirmed),
                "{body}"
            );
        }
    }
}

/// The words each refusal reads as, for `action`.
fn words_for(action: Action, reply: Result<Vec<u8>, CallError>) -> Option<&'static str> {
    write(action)
        .reply(reply)
        .err()
        .map(|refusal| outcome_words(action, refusal))
}

#[test]
fn every_outcome_and_refusal_reads_as_the_spec_says() {
    const SECRET: &str = "zz-distinctive-text-from-the-module";
    let refused = |code: &str| {
        let mut error = ErrorBody::new(code, SECRET);
        error.detail = Some(json!({ "why": SECRET }));
        Err(CallError::Module(error))
    };
    let changed_on_approval =
        "The tool changed during approval. Review the current version before approving it.";
    let changed_otherwise = "The tool changed. Review the current version before trying again.";
    let gone = "This tool is no longer available as shown.";
    let refused_words = "Service Connections refused the change.";
    let unconfirmed = "The change couldn\u{2019}t be confirmed.";
    for action in EVERY_ACTION {
        let changed = if action == Action::Approve {
            changed_on_approval
        } else {
            changed_otherwise
        };
        let cases: Vec<(Result<Vec<u8>, CallError>, &str)> = vec![
            (
                ok(json!({ "outcome": "declined" })),
                "The change was declined.",
            ),
            (
                refused("operator_confirmation_unavailable"),
                "This computer couldn\u{2019}t ask you to verify it\u{2019}s you.",
            ),
            (refused("tool_revision_changed"), changed),
            (
                ok(json!({ "error": { "code": "tool_revision_changed", "message": SECRET } })),
                changed,
            ),
            (refused("unknown_tool"), gone),
            (refused("tool_not_held"), gone),
            (refused("tools_not_from_server"), gone),
            (
                refused("credential_returning_tool"),
                "This tool can return credentials. It can\u{2019}t be approved.",
            ),
            (refused("invalid_request"), refused_words),
            (refused("a_refusal_from_later"), refused_words),
            (ok(json!({ "outcome": "a-later-outcome" })), unconfirmed),
            (
                ok(json!({ "outcome": "approved", "tools": ["other"] })),
                unconfirmed,
            ),
            (
                ok(json!({ "outcome": "updated", "tool": "other" })),
                unconfirmed,
            ),
            (Ok(b"not json".to_vec()), unconfirmed),
            (
                Err(CallError::OutcomeUnknown("lost reply".into())),
                unconfirmed,
            ),
        ];
        for (reply, expected) in cases {
            let words = words_for(action, reply);
            assert_eq!(words, Some(expected), "{action:?}");
            assert!(!expected.contains(SECRET));
            assert!(
                !expected.contains('\''),
                "a straight apostrophe in {expected}"
            );
        }
    }
}

#[test]
fn every_refusal_has_its_words_for_every_action() {
    let refusals = [
        Refusal::Declined,
        Refusal::ConfirmationUnavailable,
        Refusal::RevisionChanged,
        Refusal::UnknownTool,
        Refusal::NotHeld,
        Refusal::NotFromServer,
        Refusal::ReturnsCredentials,
        Refusal::InvalidRequest,
        Refusal::Other,
        Refusal::Unconfirmed,
    ];
    for action in EVERY_ACTION {
        for refusal in refusals {
            let words = outcome_words(action, refusal);
            assert!(words.ends_with('.'), "{action:?} {refusal:?}: {words}");
        }
    }
    // The two ways a changed revision reads.
    assert_ne!(
        outcome_words(Action::Approve, Refusal::RevisionChanged),
        outcome_words(Action::TurnOn, Refusal::RevisionChanged)
    );
    assert_eq!(
        outcome_words(Action::TurnOn, Refusal::RevisionChanged),
        outcome_words(Action::Label(Choice::Read), Refusal::RevisionChanged)
    );
}
