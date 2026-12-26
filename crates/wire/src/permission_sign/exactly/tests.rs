use super::*;
use crate::permission_sign::samples::rules::{CEDAR, MAIL, TOOL, edited, recorded};

const SENDS: &str = "email.send_unasked";
const MINE: (SubjectKind, &str) = (
    SubjectKind::Connection,
    "@example/plugin-mail:me@example.com",
);
const WORK: (SubjectKind, &str) = (
    SubjectKind::Connection,
    "@example/plugin-post:work@example.com",
);

fn cedar() -> Fonso {
    Fonso {
        id: CEDAR.into(),
        name: Some("Cedar".into()),
    }
}

fn sends(subject: (SubjectKind, &'static str), to: (ResourceKind, &'static str)) -> Row<'static> {
    Row {
        subject,
        resource: Some(to),
        action: Some(SENDS),
    }
}

/// The sentences of what `reply` holds, when it is exactly `rows`.
fn lines(reply: &Value, rows: &[Row<'_>]) -> Option<Vec<String>> {
    let reply = &reply["result"];
    let (grant, _) = checked("plexus", &cedar(), rows, &reply["records"][0], reply)?;
    Some(grant.lines)
}

/// The same check holds for a tool, for one address and for two accounts that
/// may send to a whole domain: the recorded sentences come out of the bytes.
#[test]
fn each_recorded_permission_is_exactly_what_it_was_asked_as() {
    let anna = (ResourceKind::Email, "exact:anna@example.com");
    let domain = (ResourceKind::Email, "domain:example.org");
    let tool = format!("tool.unasked:{TOOL}");
    let tool = Row {
        subject: (SubjectKind::Package, MAIL),
        resource: None,
        action: Some(&tool),
    };
    let cases: [(&str, Vec<Row<'_>>); 3] = [
        ("prepare-tool", vec![tool]),
        ("prepare-email", vec![sends(MINE, anna)]),
        (
            "prepare-email-two-accounts",
            vec![sends(WORK, domain), sends(MINE, domain)],
        ),
    ];
    for (name, rows) in cases {
        let reply = &recorded(name)["reply"];
        let served = &reply["result"]["records"][0]["lines"];
        assert_eq!(json!(lines(reply, &rows)), *served, "{name}");
    }
}

#[test]
fn another_address_or_account_and_a_row_more_or_less_are_refused() {
    let anna = (ResourceKind::Email, "exact:anna@example.com");
    let domain = (ResourceKind::Email, "domain:example.org");
    let one = &recorded("prepare-email")["reply"];
    let two = &recorded("prepare-email-two-accounts")["reply"];
    let refused = |reply: &Value, rows: &[Row<'_>], why: &str| {
        assert_eq!(lines(reply, rows), None, "{why}");
    };
    let zoe = (ResourceKind::Email, "exact:zoe@example.com");
    refused(one, &[sends(MINE, zoe)], "another address");
    refused(one, &[sends(WORK, anna)], "another account");
    refused(two, &[sends(MINE, domain)], "a row more than was asked for");
    refused(
        one,
        &[sends(MINE, anna), sends(WORK, anna)],
        "a row fewer than was asked for",
    );
    // Asked for twice, the one row there doesn't hide the other that wasn't.
    refused(
        two,
        &[sends(MINE, domain), sends(MINE, domain)],
        "a row that nobody asked for",
    );
    let other = edited("prepare-email-two-accounts", |payload, _, _| {
        payload["rows"][1]["holder"]["agent_id"] = "agent_oak".into();
    });
    refused(
        &other,
        &[sends(WORK, domain), sends(MINE, domain)],
        "one row for another Fonso",
    );
}
