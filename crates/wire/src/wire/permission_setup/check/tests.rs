use std::collections::VecDeque;
use std::sync::Mutex;

use serde_json::{Value, json};
use subc_client_rs::{PermissionSetupWatchSnapshot, PermissionStatusState};

use super::*;

const EXAMPLES: &str = fixture!("permission-setup-v1/permission_setup.jsonl");

fn example(line: usize) -> &'static str {
    EXAMPLES.lines().nth(line - 1).unwrap()
}

/// An inventory of one process, `spawn`, with `rows` as (feature,
/// permission, program, install id).
fn inventory(spawn: u64, rows: &[(&str, &str, &str, Option<&str>)]) -> Value {
    json!({"op": "permission.setup_inventory", "modules": [{
        "module_id": "cerebellum",
        "target": {"incarnation": "d1", "spawn": spawn},
        "rows": rows.iter().map(|(feature, permission, program, install)| json!({
            "feature": feature, "permission": permission, "program": program,
            "install_id": install,
        })).collect::<Vec<_>>(),
    }]})
}

const ACCESSIBILITY: (&str, &str, &str, Option<&str>) =
    ("computer-use", "accessibility", "ck-cerebellum", Some("i1"));

fn granted() -> Value {
    json!({"result": {"rows": [
        {"feature": "computer-use", "permission": "accessibility", "state": "granted"}
    ]}})
}

/// Plays back Subconscious's and the module's answers in order, and keeps
/// what they were asked.
#[derive(Default)]
struct Played {
    inventories: Mutex<VecDeque<Result<Value, PermissionSetupError>>>,
    statuses: Mutex<VecDeque<Result<Value, String>>>,
    files: Mutex<VecDeque<Result<Value, PermissionSetupError>>>,
    asked: Mutex<Vec<Value>>,
}

impl Played {
    fn new(
        inventories: impl IntoIterator<Item = Value>,
        statuses: impl IntoIterator<Item = Result<Value, String>>,
    ) -> Self {
        Self {
            inventories: Mutex::new(inventories.into_iter().map(Ok).collect()),
            statuses: Mutex::new(statuses.into_iter().collect()),
            ..Self::default()
        }
    }

    fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }
}

impl Calls for Played {
    async fn inventory(&self) -> Result<PermissionSetupInventoryReply, PermissionSetupError> {
        let next = self.inventories.lock().unwrap().pop_front();
        next.expect("one more inventory")
            .map(|body| serde_json::from_value(body).unwrap())
    }

    async fn status(
        &self,
        module: PermissionSetupModule,
        target: PermissionSetupTarget,
        rows: PermissionStatusRequest,
    ) -> Result<PermissionStatusReply, String> {
        let (route, _, body) = status_request(module, &rows);
        assert_eq!(
            route,
            RouteTarget::ManagementSurface {
                module_id: "cerebellum".into()
            }
        );
        self.asked.lock().unwrap().push(json!({
            "spawn": target.spawn,
            "body": serde_json::from_slice::<Value>(&body).unwrap(),
        }));
        let next = self.statuses.lock().unwrap().pop_front();
        let body = next.expect("one more status")?;
        serde_json::from_value(body).map_err(|error| error.to_string())
    }

    async fn resolve(
        &self,
        row: PermissionSetupResolveRequest,
    ) -> Result<PermissionSetupResolveReply, PermissionSetupError> {
        self.asked
            .lock()
            .unwrap()
            .push(serde_json::to_value(&row).unwrap());
        let next = self.files.lock().unwrap().pop_front();
        next.unwrap_or(Err(PermissionSetupError::OutcomeUnknown))
            .map(|body| serde_json::from_value(body).unwrap())
    }
}

/// The state each row of `reading` was answered with.
fn states(reading: &Reading) -> Vec<Option<PermissionStatusState>> {
    reading
        .rows()
        .map(|(module, row)| reading.answer(module, row).map(|answer| answer.state))
        .collect()
}

#[test]
fn every_example_reply_and_snapshot_reads() {
    assert_eq!(EXAMPLES.lines().count(), 12);
    let shown: subc_client_rs::PermissionSetupShowReply = serde_json::from_str(example(2)).unwrap();
    assert_eq!(
        (shown.request_id.as_str(), shown.remaining_ms),
        ("r1", 300_000)
    );
    serde_json::from_str::<subc_client_rs::PermissionSetupWithdrawReply>(example(4)).unwrap();
    let open: PermissionSetupWatchSnapshot = serde_json::from_str(example(6)).unwrap();
    assert_eq!(open.requests.len(), 1);
    assert_eq!(open.requests[0].permissions.len(), 2);
    let inventory: PermissionSetupInventoryReply = serde_json::from_str(example(8)).unwrap();
    let reading = Reading::listed(inventory);
    let (module, row) = reading.rows().next().unwrap();
    assert_eq!(row.permission, PermissionSetupPermission::FullDiskAccess);
    assert_eq!(VerifiedRow::of(module, row), None, "no verified program");
    let file: PermissionSetupResolveReply = serde_json::from_str(example(10)).unwrap();
    assert_eq!(file.program, PermissionSetupProgram::CerebellumFda);
    let status: PermissionStatusReply = serde_json::from_str(example(12)).unwrap();
    assert_eq!(status.result.rows[0].state, PermissionStatusState::Granted);
}

/// The status request the app sends is the producer's example, byte for
/// byte in its meaning: the same method and the same rows.
#[tokio::test]
async fn a_check_asks_each_module_once_as_the_example_does() {
    let calls = Played::new(
        [
            inventory(7, &[ACCESSIBILITY]),
            inventory(7, &[ACCESSIBILITY]),
        ],
        [Ok(serde_json::from_str(example(12)).unwrap())],
    );
    assert!(
        check(&calls, &Names::default())
            .await
            .unwrap()
            .was_checked()
    );
    assert_eq!(
        calls.asked(),
        [json!({
            "spawn": 7,
            "body": serde_json::from_str::<Value>(example(11)).unwrap(),
        })]
    );
}

/// A program that Subconscious couldn't verify is asked about with the
/// others: macOS can allow it already.
#[tokio::test]
async fn a_check_asks_about_a_program_that_is_not_verified_too() {
    let rows = [
        ACCESSIBILITY,
        ("mail", "full-disk-access", "ck-cerebellum-fda", None),
    ];
    let calls = Played::new(
        [inventory(7, &rows), inventory(7, &rows)],
        [Ok(serde_json::from_str(example(12)).unwrap())],
    );
    let reading = check(&calls, &Names::default()).await.unwrap();
    let [asked] = &calls.asked()[..] else {
        panic!("asked once");
    };
    let asked: Vec<_> = asked["body"]["params"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["permission"].as_str().unwrap())
        .collect();
    assert_eq!(asked, ["accessibility", "full-disk-access"]);
    assert_eq!(
        states(&reading),
        [Some(PermissionStatusState::Granted), None]
    );
    assert_eq!(states(&reading.without_states()), [None, None]);
}

/// The installed file says what macOS's lists call its program: the app it is
/// installed as, or the file itself where it is one. Each program is asked for
/// once, and one that is allowed already isn't asked for at all.
#[tokio::test]
async fn a_check_learns_what_the_lists_call_a_program() {
    let recording = (
        "computer-use",
        "screen-recording",
        "ck-cerebellum",
        Some("i1"),
    );
    let calendar = ("calendar", "calendars", "ck-cerebellum-pim", Some("i2"));
    let rows = [ACCESSIBILITY, recording, calendar];
    let denied = json!({"result": {"rows": [
        {"feature": "computer-use", "permission": "accessibility", "state": "denied"},
        {"feature": "computer-use", "permission": "screen-recording", "state": "denied"},
        {"feature": "calendar", "permission": "calendars", "state": "unknown"},
    ]}});
    let mut file: Value = serde_json::from_str(example(10)).unwrap();
    file["program"] = json!("ck-cerebellum");
    for (path, name) in [
        (
            "/example/bin/Browser and Computer Use.app/Contents/MacOS/ck-cerebellum",
            "Browser and Computer Use",
        ),
        ("/example/bin/ck-cerebellum", "ck-cerebellum"),
    ] {
        file["path"] = json!(path);
        let calls = Played {
            files: Mutex::new([Ok(file.clone())].into()),
            ..Played::new([7, 7].map(|n| inventory(n, &rows)), [Ok(denied.clone())])
        };
        let reading = check(&calls, &Names::default()).await.unwrap();
        assert_eq!(
            reading.name_of(PermissionSetupProgram::Cerebellum),
            Some(name)
        );
        assert_eq!(reading.name_of(PermissionSetupProgram::CerebellumPim), None);
        // Both only read: the states, and where one program's file is.
        let asked = calls.asked();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(asked[0]["body"].is_object(), "{asked:?}");
        assert_eq!(asked[1]["install_id"], "i1", "{asked:?}");
    }
    let calls = Played::new(
        [7, 7].map(|n| inventory(n, &[ACCESSIBILITY])),
        [Ok(granted())],
    );
    let reading = check(&calls, &Names::default()).await.unwrap();
    assert_eq!(reading.name_of(PermissionSetupProgram::Cerebellum), None);
    assert_eq!(calls.asked().len(), 1);
}

/// A name is asked for once for each installation. A later check has it
/// already, and an update, whose installation has another id, asks again. No
/// reply, or a refusal, leaves the program without a name and the next check
/// free to ask.
#[tokio::test]
async fn a_name_is_asked_for_again_only_for_another_installation() {
    let denied = json!({"result": {"rows": [
        {"feature": "computer-use", "permission": "accessibility", "state": "denied"},
    ]}});
    let mut file: Value = serde_json::from_str(example(10)).unwrap();
    file["program"] = json!("ck-cerebellum");
    let known = Names::default();
    let mut looks_up = async |install: &str, reply: Option<&str>| {
        let row = (
            ACCESSIBILITY.0,
            ACCESSIBILITY.1,
            ACCESSIBILITY.2,
            Some(install),
        );
        let calls = Played::new([7, 7].map(|n| inventory(n, &[row])), [Ok(denied.clone())]);
        if let Some(app) = reply {
            file["install_id"] = json!(install);
            file["path"] = json!(format!("/example/{app}.app/Contents/MacOS/ck-cerebellum"));
            calls.files.lock().unwrap().push_back(Ok(file.clone()));
        }
        let reading = check(&calls, &known).await.unwrap();
        let name = reading.name_of(PermissionSetupProgram::Cerebellum);
        // The first is the question for the states, which every check asks.
        (calls.asked().len() - 1, name.map(str::to_owned))
    };
    assert_eq!(looks_up("i1", None).await, (1, None));
    let first = Some("Browser".to_owned());
    assert_eq!(looks_up("i1", Some("Browser")).await, (1, first.clone()));
    assert_eq!(looks_up("i1", Some("Unasked")).await, (0, first));
    let second = Some("Browser and Computer Use".to_owned());
    assert_eq!(
        looks_up("i2", Some("Browser and Computer Use")).await,
        (1, second)
    );
}

/// An answer counts only for the program both inventories name: another
/// process or another installation in between drops it, and the one more try
/// is asked of the newer one.
#[tokio::test]
async fn a_program_that_changed_during_the_check_is_asked_again() {
    let mut replaced = ACCESSIBILITY;
    replaced.3 = Some("i2");
    for (after, spawn) in [
        (inventory(8, &[ACCESSIBILITY]), 8),
        (inventory(7, &[replaced]), 7),
    ] {
        let denied = json!({"result": {"rows": [
            {"feature": "computer-use", "permission": "accessibility", "state": "denied"}
        ]}});
        let calls = Played::new(
            [inventory(7, &[ACCESSIBILITY]), after.clone(), after],
            [Ok(granted()), Ok(denied)],
        );
        let reading = check(&calls, &Names::default()).await.unwrap();
        assert_eq!(
            states(&reading),
            [Some(PermissionStatusState::Denied)],
            "the first answer was about another program"
        );
        assert_eq!(calls.asked()[1]["spawn"], spawn);
    }
}

#[tokio::test]
async fn a_program_that_keeps_changing_has_no_known_state() {
    let calls = Played::new(
        [7, 8, 9].map(|spawn| inventory(spawn, &[ACCESSIBILITY])),
        [Ok(granted()), Ok(granted())],
    );
    let reading = check(&calls, &Names::default()).await.unwrap();
    assert!(reading.was_checked());
    assert_eq!(states(&reading), [None], "asked twice, then left unknown");
    assert_eq!(calls.asked().len(), 2);
}

#[tokio::test]
async fn a_module_that_fails_or_answers_unreadably_leaves_its_rows_unanswered() {
    for status in [
        Err("no answer".into()),
        Ok(json!({"result": {"rows": [
            {"feature": "computer-use", "permission": "accessibility", "state": "maybe"}
        ]}})),
        Ok(json!({"result": {"rows": [
            {"feature": "computer-use", "permission": "screen-recording", "state": "granted"}
        ]}})),
    ] {
        let calls = Played::new([7, 7].map(|n| inventory(n, &[ACCESSIBILITY])), [status]);
        assert_eq!(
            states(&check(&calls, &Names::default()).await.unwrap()),
            [None]
        );
    }
}

#[tokio::test]
async fn an_inventory_that_is_missing_refused_or_empty_says_why() {
    for (first, why) in [
        (Err(PermissionSetupError::Unsupported), Gone::TooOld),
        (Err(PermissionSetupError::Protocol), Gone::Unreadable),
        (
            Err(PermissionSetupError::Refused {
                code: "not_authorized".into(),
            }),
            Gone::Unreadable,
        ),
        (Ok(inventory(7, &[])), Gone::Empty),
        (
            Ok(json!({"op": "permission.setup_inventory", "modules": []})),
            Gone::Empty,
        ),
    ] {
        let calls = Played {
            inventories: Mutex::new([first].into()),
            ..Played::default()
        };
        assert_eq!(check(&calls, &Names::default()).await, Err(why));
        assert!(calls.asked().is_empty(), "nothing else is asked");
    }
    // The second inventory counts as much as the first.
    let calls = Played {
        inventories: Mutex::new(
            [
                Ok(inventory(7, &[ACCESSIBILITY])),
                Err(PermissionSetupError::OutcomeUnknown),
            ]
            .into(),
        ),
        statuses: Mutex::new([Ok(granted())].into()),
        ..Played::default()
    };
    assert_eq!(
        check(&calls, &Names::default()).await,
        Err(Gone::Unreadable)
    );
}

/// A press names exactly the row it is on, and takes only an answer about
/// that row's own program.
#[tokio::test]
async fn a_press_gets_the_file_of_its_own_row_only() {
    let row = ("mail", "full-disk-access", "ck-cerebellum-fda", Some("i1"));
    let reading = Reading::listed(serde_json::from_value(inventory(7, &[row])).unwrap());
    let (module, held) = reading.rows().next().unwrap();
    let row = VerifiedRow::of(module, held).unwrap();
    let answer: Value = serde_json::from_str(example(10)).unwrap();
    let mut other_install = answer.clone();
    other_install["install_id"] = json!("i2");
    let mut other_program = answer.clone();
    other_program["program"] = json!("ck-cerebellum");
    other_program["path"] = json!("/example/bin/ck-cerebellum");
    let refused = |code: &str| Err(PermissionSetupError::Refused { code: code.into() });
    let calls = Played {
        files: Mutex::new(
            [
                Ok(answer),
                Ok(other_install),
                Ok(other_program),
                refused(UNVERIFIED),
                refused("target_changed"),
                Err(PermissionSetupError::OutcomeUnknown),
            ]
            .into(),
        ),
        ..Played::default()
    };
    let file = resolve(&calls, &row).await.unwrap();
    assert_eq!(
        calls.asked(),
        [serde_json::from_str::<Value>(example(9)).unwrap()]
    );
    let handoff = row.handoff(file.clone());
    assert_eq!(
        handoff,
        Handoff {
            feature: PermissionSetupFeature::Mail,
            permission: PermissionSetupPermission::FullDiskAccess,
            program: PermissionSetupProgram::CerebellumFda,
            file,
        }
    );
    for why in [
        NoFile::Failed,
        NoFile::Failed,
        NoFile::Unverified,
        NoFile::Failed,
        NoFile::Failed,
    ] {
        assert_eq!(resolve(&calls, &row).await, Err(why));
    }
}

/// Picking the app in macOS's list for Mail touches its files, so the row for
/// Messages, read before that, is refused. The press looks it up again, once.
#[tokio::test]
async fn a_press_on_a_row_that_is_out_of_date_looks_it_up_once_more() {
    let listed = |spawn, install| {
        let row = ("mail", "full-disk-access", "ck-cerebellum-fda", install);
        inventory(spawn, &[row])
    };
    let reading = Reading::listed(serde_json::from_value(listed(7, Some("i1"))).unwrap());
    let (module, held) = reading.rows().next().unwrap();
    let row = VerifiedRow::of(module, held).unwrap();
    let changed = || {
        Err(PermissionSetupError::Refused {
            code: CHANGED.into(),
        })
    };
    let mut answer: Value = serde_json::from_str(example(10)).unwrap();
    answer["install_id"] = json!("i2");
    let asked = |calls: &Played| -> Vec<Value> {
        let asked = calls.asked();
        asked.iter().map(|ask| ask["install_id"].clone()).collect()
    };
    for (now, files, found, installs) in [
        (
            Some("i2"),
            vec![changed(), Ok(answer.clone())],
            None,
            vec!["i1", "i2"],
        ),
        // Refused again: it doesn't go on asking.
        (
            Some("i2"),
            vec![changed(), changed()],
            Some(NoFile::Failed),
            vec!["i1", "i2"],
        ),
        (None, vec![changed()], Some(NoFile::Unverified), vec!["i1"]),
    ] {
        let calls = Played {
            inventories: Mutex::new([Ok(listed(8, now))].into()),
            files: Mutex::new(files.into()),
            ..Played::default()
        };
        assert_eq!(resolve_pressed(&calls, &row).await.err(), found);
        assert_eq!(asked(&calls), installs);
    }
    // Any other refusal is final, and the inventory is not read for it.
    let calls = Played {
        files: Mutex::new([Err(PermissionSetupError::OutcomeUnknown)].into()),
        ..Played::default()
    };
    assert_eq!(resolve_pressed(&calls, &row).await, Err(NoFile::Failed));
    assert_eq!(asked(&calls), ["i1"]);
}
