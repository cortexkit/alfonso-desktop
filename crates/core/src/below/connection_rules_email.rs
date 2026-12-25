//! Tests of `crate::wire::connection_rules::email` that need a page: its words, rows or controls.

use crate::gate::Gate;
use crate::gate::Operation;
use crate::gate::Press;
use crate::panes::connection_rules::AddLine;
use crate::panes::connection_rules::add_line;
use crate::wire::Request;
use crate::wire::RouteTarget;
use crate::wire::connection_rules::NewRule;
use crate::wire::connection_rules::Refusal;
use crate::wire::connection_rules::RuleEffect;
use crate::wire::connection_rules::Scope;
use crate::wire::connection_rules::email::*;
use crate::wire::permissions::EmailAccount;
use crate::wire::permissions::EmailRecipients;
use serde_json::Value;
use serde_json::json;
use std::time::Instant;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

/// The service computer every recorded rule names: where the recorded
/// requests went.
const COMPUTER: &str = "0123456789abcdef0123456789abcdef";

fn records() -> Value {
    serde_json::from_str(fixture!("email-send-v1.2/calls.json")).unwrap()
}

fn gmail(connection: &str) -> EmailAccount {
    EmailAccount::Gmail {
        connection_id: connection.into(),
        address: "fixture@example.test".into(),
        credential_id: "oauth:google-workspace".into(),
        account_id: "fixture-google-subject".into(),
    }
}

fn review(accounts: Vec<EmailAccount>, recipients: EmailRecipients) -> Reviewed {
    Reviewed {
        agent_id: "agent-mail".into(),
        computer: COMPUTER.into(),
        accounts,
        recipients,
    }
}

fn rule(accounts: Vec<EmailAccount>, recipients: EmailRecipients) -> EmailRule {
    EmailRule::new(&review(accounts, recipients)).expect("a rule as reviewed")
}

fn exact(address: &str) -> EmailRecipients {
    EmailRecipients::Exact(address.into())
}

/// The rule of `shared_sign_in.rules_add`: two connections on one sign-in,
/// reviewed work first.
fn shared_rule() -> EmailRule {
    rule(
        vec![gmail("gmail-work"), gmail("gmail-personal")],
        exact("zoe@example.com"),
    )
}

fn plexus() -> RouteTarget {
    RouteTarget::ManagementSurface {
        module_id: "plexus".into(),
    }
}

/// Checks that `built` goes where the recording went, with its very bytes.
fn sends_exactly(built: &Request, recorded: &Value) {
    let (target, _, body) = built;
    assert_eq!(*target, plexus());
    assert_eq!(
        String::from_utf8(body.clone()).unwrap(),
        serde_json::to_string(recorded).unwrap()
    );
}

fn ok(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(value).unwrap())
}

fn module_error(value: &Value) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value::<ErrorBody>(value.clone()).unwrap(),
    ))
}

#[test]
fn a_public_mail_domain_is_refused_with_the_existing_line() {
    let records = records();
    let case = &records["refusals"]["public_mail_domain"];
    let public = rule(
        vec![gmail("gmail-work")],
        EmailRecipients::Domain("gmail.com".into()),
    );
    sends_exactly(&public.request(), &case["request"]);
    let refused = EmailAdded::Refused(EmailRefusal::Rule(Refusal::PublicMailDomain));
    assert_eq!(public.outcome(module_error(&case["reply"])), refused);
    assert_eq!(
        public.outcome(ok(&json!({ "error": case["reply"] }))),
        refused
    );
    assert_eq!(
        add_line(&Err(Refusal::PublicMailDomain), Some("email"), "gmail.com"),
        Some(AddLine::Field(
            "Many people share gmail.com, so only an exact address can be allowed.".into()
        ))
    );
}

#[test]
fn the_press_authorises_the_whole_rule_on_its_computer_and_nothing_else() {
    let all = shared_rule();
    // Written out in full, not built by the code under test.
    let expected = Operation {
        kind: "rules.add",
        target: "0123456789abcdef0123456789abcdef".into(),
        choice: concat!(
            r#"{"effect":"allow","email":{"accounts":["#,
            r#"{"account_id":"fixture-google-subject","address":"fixture@example.test","#,
            r#""connection_id":"gmail-work","credential_id":"oauth:google-workspace"},"#,
            r#"{"account_id":"fixture-google-subject","address":"fixture@example.test","#,
            r#""connection_id":"gmail-personal","credential_id":"oauth:google-workspace"}],"#,
            r#""recipients":{"kind":"exact","value":"zoe@example.com"}},"#,
            r#""holder":{"agent_id":"agent-mail","kind":"agent"}}"#,
        )
        .into(),
    };
    assert_eq!(all.operation(), expected);
    assert_eq!(all.computer(), COMPUTER);

    let reviewed = review(
        vec![gmail("gmail-work"), gmail("gmail-personal")],
        exact("zoe@example.com"),
    );
    let changed = |change: fn(&mut Reviewed)| {
        let mut review = reviewed.clone();
        change(&mut review);
        EmailRule::new(&review).unwrap().operation()
    };
    let second = |change: fn(&mut EmailAccount)| {
        let mut review = reviewed.clone();
        change(&mut review.accounts[1]);
        EmailRule::new(&review).unwrap().operation()
    };
    fn gmail_mut(
        account: &mut EmailAccount,
    ) -> (&mut String, &mut String, &mut String, &mut String) {
        match account {
            EmailAccount::Gmail {
                connection_id,
                address,
                credential_id,
                account_id,
            } => (connection_id, address, credential_id, account_id),
            EmailAccount::AppleMail { .. } => unreachable!(),
        }
    }
    let others = [
        (
            "another computer",
            changed(|review| review.computer = "fedcba9876543210fedcba9876543210".into()),
        ),
        (
            "another Fonso",
            changed(|review| review.agent_id = "agent-other".into()),
        ),
        (
            "another recipient",
            changed(|review| review.recipients = exact("zed@example.com")),
        ),
        (
            "a domain",
            changed(|review| review.recipients = EmailRecipients::Domain("example.com".into())),
        ),
        (
            "anyone",
            changed(|review| review.recipients = EmailRecipients::Anyone),
        ),
        (
            "the second connection",
            second(|account| *gmail_mut(account).0 = "gmail-other".into()),
        ),
        (
            "the second address",
            second(|account| *gmail_mut(account).1 = "Fixture@example.test".into()),
        ),
        (
            "the second credential",
            second(|account| *gmail_mut(account).2 = "oauth:other".into()),
        ),
        (
            "the second account",
            second(|account| *gmail_mut(account).3 = "other-subject".into()),
        ),
        (
            "only the first row",
            changed(|review| review.accounts.truncate(1)),
        ),
        (
            "only the second row",
            changed(|review| {
                review.accounts.remove(0);
            }),
        ),
        (
            "a rule on the connection",
            crate::panes::connection_rules::add_operation(
                "gmail-work",
                &NewRule {
                    action: "send_message".into(),
                    agent: Some("agent-mail".into()),
                    target: Some(("email".into(), Scope::Exact, "zoe@example.com".into())),
                    effect: RuleEffect::Allow,
                },
            ),
        ),
    ];
    let now = Instant::now();
    for (what, other) in &others {
        assert_ne!(*other, expected, "{what}");
        let mut gate = Gate::settled(now);
        gate.authorize(all.operation(), Press::Direct, now).unwrap();
        assert!(!gate.authorized(other, now), "{what}");
        assert_eq!(
            gate.consume(other, now),
            Err(crate::gate::Refusal::NotAuthorized),
            "{what}"
        );
    }
    // The same review, made again, consumes it once.
    let mut gate = Gate::settled(now);
    gate.authorize(all.operation(), Press::Direct, now).unwrap();
    assert_eq!(gate.consume(&shared_rule().operation(), now), Ok(()));
    assert_eq!(
        gate.consume(&expected, now),
        Err(crate::gate::Refusal::NotAuthorized)
    );
}
