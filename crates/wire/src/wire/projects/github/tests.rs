use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::{ErrorBody, RouteTarget};

use super::*;
use crate::wire::{Reach, busy_wait, conn::CatalogOp};

fn samples() -> Vec<Value> {
    serde_json::from_str(fixture!("github-picker-v1/samples.json")).unwrap()
}

fn sample(case: &str) -> Value {
    samples()
        .into_iter()
        .find(|sample| sample["case"] == case)
        .unwrap_or_else(|| panic!("no sample {case}"))
}

/// What the app's connection hands over for a sample's reply: a Response
/// frame's body, or an Error frame's refusal.
fn result(sample: &Value) -> Result<Vec<u8>, CallError> {
    let reply = &sample["reply"];
    match reply["frame"].as_str().unwrap() {
        "Response" => Ok(serde_json::to_vec(&reply["body"]).unwrap()),
        "Error" => Err(CallError::Module(ErrorBody {
            code: reply["body"]["code"].as_str().unwrap().into(),
            message: reply["body"]["message"].as_str().unwrap().into(),
            detail: None,
        })),
        frame => panic!("unexpected frame {frame}"),
    }
}

/// The request the app builds for what a sample asked.
fn request(sample: &Value) -> Request {
    let params = &sample["request"]["params"];
    match sample["request"]["method"].as_str().unwrap() {
        "github.installations" => installations(),
        "github.installation_repositories" => installation_repositories(
            params["installation_id"].as_u64().unwrap(),
            params.get("cursor").map(|cursor| cursor.as_str().unwrap()),
        ),
        method => panic!("unexpected method {method}"),
    }
}

fn body(request: &Request) -> Value {
    serde_json::from_slice(&request.body()).unwrap()
}

/// What the app reads from a sample's reply, by the operation it answered.
enum Seen {
    Installations(Read<Vec<Installation>>),
    Repositories(Read<Page>),
}

fn seen(sample: &Value) -> Seen {
    match request(sample).op() {
        Op::GithubInstallations => Seen::Installations(installations_answer(result(sample))),
        Op::GithubInstallationRepositories => {
            Seen::Repositories(repositories_answer(result(sample)))
        }
        op => panic!("unexpected {op:?}"),
    }
}

fn installation(id: u64, login: &str, account_type: AccountType, read: bool) -> Installation {
    Installation {
        installation_id: id,
        account_login: login.into(),
        account_type,
        contents_read: read,
    }
}

fn repository(full_name: &str, branch: &str, private: bool) -> Repository {
    Repository {
        full_name: full_name.into(),
        default_branch: branch.into(),
        private,
    }
}

#[test]
fn each_of_the_eight_samples_is_asked_as_recorded_of_this_computers_vault() {
    let samples = samples();
    let cases: Vec<_> = samples
        .iter()
        .map(|s| s["case"].as_str().unwrap())
        .collect();
    assert_eq!(
        cases,
        [
            "installations-two",
            "installations-empty",
            "repositories-page-one",
            "repositories-page-two",
            "installations-disabled",
            "installations-sign-in-required",
            "repositories-rate-limited",
            "installations-unstamped",
        ]
    );
    for sample in &samples {
        let asked = request(sample);
        let case = &sample["case"];
        assert_eq!(body(&asked), sample["request"], "{case}");
        let op = asked.op();
        assert_eq!(
            (op.reach(), op.far_module(), op.module()),
            (Reach::ThisComputer, None, "claustrum"),
            "{case}"
        );
        let (target, _, sent) = crate::wire::request(op, asked.params());
        assert_eq!(sent, asked.body(), "{case}");
        assert!(
            matches!(target, RouteTarget::ManagementSurface { ref module_id } if module_id == "claustrum"),
            "{case}"
        );
    }
    // The connection sends the vault's request once: only Prefrontal's
    // `store_busy` is ever sent again, and not this one's.
    let busy = Err(CallError::Module(ErrorBody {
        code: "store_busy".into(),
        message: "busy".into(),
        detail: Some(json!({"retry_after_ms": 10})),
    }));
    assert_eq!(busy_wait("claustrum", &busy), None);
}

#[test]
fn each_recorded_reply_reads_as_what_it_says() {
    use AccountType::*;
    let expected_installations = [
        (
            "installations-two",
            Read::Listed(vec![
                installation(1101, "example-user", User, true),
                installation(1102, "example-org", Organization, false),
            ]),
        ),
        ("installations-empty", Read::Listed(vec![])),
        (
            "installations-disabled",
            Read::Declined(Declined::Unavailable),
        ),
        (
            "installations-sign-in-required",
            Read::Declined(Declined::SignInRequired),
        ),
        (
            "installations-unstamped",
            Read::Transport(Transport::NotTrusted),
        ),
    ];
    for (case, expected) in expected_installations {
        let Seen::Installations(read) = seen(&sample(case)) else {
            panic!("{case} isn't an installations read");
        };
        assert_eq!(read, expected, "{case}");
        assert!(!read.failed(), "{case}");
    }
    let expected_repositories = [
        (
            "repositories-page-one",
            Read::Listed(Page {
                repositories: vec![
                    repository("example-org/alpha", "main", true),
                    repository("example-org/beta", "main", false),
                ],
                cursor: Some("synthetic-cursor-0001".into()),
            }),
        ),
        (
            "repositories-page-two",
            Read::Listed(Page {
                repositories: vec![repository("example-org/gamma", "trunk", false)],
                cursor: None,
            }),
        ),
        (
            "repositories-rate-limited",
            Read::Declined(Declined::RateLimited {
                retry_after: Duration::from_millis(60_000),
            }),
        ),
    ];
    for (case, expected) in expected_repositories {
        let Seen::Repositories(read) = seen(&sample(case)) else {
            panic!("{case} isn't a repositories read");
        };
        assert_eq!(read, expected, "{case}");
    }
}

/// A sample's reply with `change` made to its `result`.
fn changed(case: &str, change: impl FnOnce(&mut Value)) -> Result<Vec<u8>, CallError> {
    let mut sample = sample(case);
    change(&mut sample["reply"]["body"]["result"]);
    result(&sample)
}

#[test]
fn an_unknown_account_type_error_code_or_class_fails_the_whole_read() {
    let unknown_type = changed("installations-two", |result| {
        result["installations"][1]["account_type"] = "Enterprise".into();
    });
    let read = installations_answer(unknown_type);
    assert_eq!(read, Read::Unreadable);
    assert!(read.failed());

    let errors = [
        ("installations-disabled", "code", json!("github_down")),
        ("installations-disabled", "class", json!("permanent")),
        // Each known code comes with its own class only.
        ("installations-disabled", "class", json!("auth_required")),
        (
            "installations-sign-in-required",
            "class",
            json!("transient"),
        ),
        ("repositories-rate-limited", "class", json!("auth_required")),
        // A code that is only ever a refusal of the call is unknown here.
        (
            "installations-disabled",
            "code",
            json!("operator_carrier_required"),
        ),
    ];
    for (case, member, value) in errors {
        let reply = changed(case, |result| result["error"][member] = value.clone());
        let failed = match seen(&sample(case)) {
            Seen::Installations(_) => installations_answer(reply).failed(),
            Seen::Repositories(_) => repositories_answer(reply).failed(),
        };
        assert!(failed, "{case}: {member} = {value}");
    }
}

#[test]
fn a_rate_limit_carries_its_wait_and_only_a_rate_limit_does() {
    let cases = [
        ("repositories-rate-limited", None),
        ("repositories-rate-limited", Some(json!(-1))),
        ("repositories-rate-limited", Some(json!(1.5))),
        ("repositories-rate-limited", Some(json!("60000"))),
        ("repositories-rate-limited", Some(Value::Null)),
        ("installations-disabled", Some(json!(60000))),
    ];
    for (case, wait) in cases {
        let reply = changed(case, |result| match &wait {
            Some(wait) => result["error"]["retry_after_ms"] = wait.clone(),
            None => {
                result["error"]
                    .as_object_mut()
                    .unwrap()
                    .remove("retry_after_ms");
            }
        });
        let failed = match seen(&sample(case)) {
            Seen::Installations(_) => installations_answer(reply).failed(),
            Seen::Repositories(_) => repositories_answer(reply).failed(),
        };
        assert!(failed, "{case}: {wait:?}");
    }
    // The same wait under a renamed member is not a wait.
    let renamed = changed("repositories-rate-limited", |result| {
        let wait = result["error"]
            .as_object_mut()
            .unwrap()
            .remove("retry_after_ms")
            .unwrap();
        result["error"]["retryAfterMs"] = wait;
    });
    assert_eq!(repositories_answer(renamed), Read::Unreadable);
}

#[test]
fn a_cursor_is_kept_exactly_when_the_page_returned_one() {
    let Read::Listed(first) = repositories_answer(result(&sample("repositories-page-one"))) else {
        panic!("page one didn't read");
    };
    assert_eq!(first.cursor.as_deref(), Some("synthetic-cursor-0001"));
    let without = changed("repositories-page-one", |result| {
        result.as_object_mut().unwrap().remove("cursor");
    });
    let Read::Listed(last) = repositories_answer(without) else {
        panic!("a page without a cursor didn't read");
    };
    assert_eq!(last.cursor, None);
    assert_eq!(last.repositories, first.repositories);
    for cursor in [Value::Null, json!(1), json!(["synthetic-cursor-0001"])] {
        let reply = changed("repositories-page-one", |result| {
            result["cursor"] = cursor.clone()
        });
        assert_eq!(repositories_answer(reply), Read::Unreadable, "{cursor}");
    }
}

#[test]
fn a_reply_of_another_shape_keeps_no_rows() {
    let installations: [fn(&mut Value); 11] = [
        // The bare reply, without the success body around it.
        |reply| *reply = reply["result"].take(),
        |result| result["error"] = json!({"class": "transient", "code": "github_unavailable"}),
        |result| *result = json!({}),
        |result| result["installations"] = Value::Null,
        |result| result["installations"][0]["installation_id"] = "1101".into(),
        |result| result["installations"][0]["contents_read"] = "true".into(),
        |result| result["installations"][0]["account_login"] = Value::Null,
        |result| result["installations"][1]["installation_id"] = 1101.into(),
        |result| result["installations"][0]["html_url"] = "https://example.invalid".into(),
        |result| {
            let row = result["installations"][0].as_object_mut().unwrap();
            let id = row.remove("installation_id").unwrap();
            row.insert("installationId".into(), id);
        },
        |result| result["installations"][0]["installation_id"] = json!(-1),
    ];
    for (index, change) in installations.into_iter().enumerate() {
        let mut sample = sample("installations-two");
        let target = if index == 0 {
            &mut sample["reply"]["body"]
        } else {
            &mut sample["reply"]["body"]["result"]
        };
        change(target);
        let read = installations_answer(result(&sample));
        assert_eq!(read, Read::Unreadable, "change {index}");
        assert!(read.failed());
    }
    let repositories: [fn(&mut Value); 7] = [
        |result| result["repositories"][0]["private"] = "yes".into(),
        |result| result["repositories"][1]["full_name"] = "example-org/alpha".into(),
        |result| result["repositories"][0]["full_name"] = "alpha".into(),
        |result| result["repositories"][0]["full_name"] = "example-org/alpha/x".into(),
        |result| result["repositories"][0]["default_branch"] = Value::Null,
        |result| {
            result["error"] =
                json!({"class": "transient", "code": "rate_limited", "retry_after_ms": 1})
        },
        |result| {
            result.as_object_mut().unwrap().remove("repositories");
        },
    ];
    for (index, change) in repositories.into_iter().enumerate() {
        let mut sample = sample("repositories-page-one");
        change(&mut sample["reply"]["body"]["result"]);
        assert_eq!(
            repositories_answer(result(&sample)),
            Read::Unreadable,
            "change {index}"
        );
    }
}

#[test]
fn a_failed_call_is_kept_apart_from_the_vaults_own_error() {
    // The same code as an Error frame is the call's refusal, not the
    // vault's rate limit, and has no wait to keep.
    let refused = Err(CallError::Module(ErrorBody {
        code: "rate_limited".into(),
        message: "slow down".into(),
        detail: Some(json!({"retry_after_ms": 60000})),
    }));
    let read = repositories_answer(refused);
    assert_eq!(read, Read::Transport(Transport::Failed));
    assert!(read.failed());
    let lost = Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "connection closed",
    ))));
    assert_eq!(
        installations_answer(lost),
        Read::Transport(Transport::Failed)
    );
    // Only the recorded refusal says this app isn't on a trusted route.
    let unstamped = sample("installations-unstamped");
    assert_eq!(
        installations_answer(result(&unstamped)),
        Read::Transport(Transport::NotTrusted)
    );
    assert!(!Read::<()>::Transport(Transport::NotTrusted).failed());
}

#[test]
fn neither_read_is_ever_offered_by_a_paired_computer() {
    for op in [Op::GithubInstallations, Op::GithubInstallationRepositories] {
        assert!(
            CatalogOp::details_offers().all(|offer| offer.method != op.name()),
            "{op:?}"
        );
        assert!(crate::wire::conn::paired_module(op).is_err(), "{op:?}");
    }
}
