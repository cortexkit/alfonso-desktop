use super::*;

const OPS: &str = include_str!("../../../../../fixtures/device-access-v1/operations.json");
const WATCH: &str = include_str!("../../../../../fixtures/device-access-v1/watch.json");
const FINGERPRINT: &str = "425ed4e4a36b30ea21b90e21c712c649";

fn target(name: &str) -> Target {
    Target::Use {
        module: "remote".into(),
        surface: "tool".into(),
        name: name.into(),
    }
}

fn use_ref(name: &str) -> UseRef {
    UseRef {
        module: "remote".into(),
        surface: Some("tool".into()),
        name: name.into(),
    }
}

fn assert_request(op: Op, params: Value, expected: &Value) {
    let (route, _, bytes) = request(op, &params);
    assert!(
        matches!(route, subc_protocol::RouteTarget::ManagementSurface { module_id } if module_id == "callosum")
    );
    assert_eq!(op.far_module(), None);
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), *expected);
}

#[test]
fn device_access_pinned_operations() {
    let v: Value = serde_json::from_str(OPS).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 22);
    for (i, case) in cases.iter().enumerate() {
        use Op::*;
        let (op, r, id, change, next) = match i {
            0..=2 => (CallosumDeviceAccessRead, 0, "", None, 1),
            3 => (
                CallosumDeviceAccessSave,
                1,
                "module_off",
                Some((Target::Module("remote".into()), false)),
                2,
            ),
            4 => (CallosumDeviceAccessReset, 2, "module_reset", None, 3),
            5 => (
                CallosumDeviceAccessSave,
                3,
                "view_only",
                Some((Target::ViewOnly("remote".into()), true)),
                4,
            ),
            6 => (CallosumDeviceAccessReset, 4, "view_reset", None, 5),
            7 => (
                CallosumDeviceAccessSave,
                5,
                "group_off",
                Some((
                    Target::Group {
                        module: "remote".into(),
                        group: "editing".into(),
                    },
                    false,
                )),
                6,
            ),
            8 => (CallosumDeviceAccessReset, 6, "group_reset", None, 7),
            9 => (
                CallosumDeviceAccessPreview,
                7,
                "",
                Some((target("read"), false)),
                0,
            ),
            10 => (
                CallosumDeviceAccessSave,
                7,
                "operation_off",
                Some((target("read"), false)),
                8,
            ),
            11 => (
                CallosumDeviceAccessSave,
                7,
                "conflict",
                Some((target("read"), true)),
                0,
            ),
            12 => (
                CallosumDeviceAccessPreview,
                8,
                "",
                Some((target("publish"), true)),
                0,
            ),
            13 => (
                CallosumDeviceAccessSave,
                8,
                "operation_on",
                Some((target("publish"), true)),
                9,
            ),
            14 => (
                CallosumDeviceAccessSave,
                7,
                "operation_off",
                Some((target("write"), true)),
                8,
            ),
            15 => (
                CallosumDeviceAccessPreview,
                9,
                "",
                Some((target("unavailable"), true)),
                0,
            ),
            16 => (
                CallosumDeviceAccessSave,
                9,
                "refused_enable",
                Some((target("unavailable"), true)),
                9,
            ),
            17 => (
                CallosumDeviceAccessSave,
                9,
                "enable_outside_universe",
                Some((target("outside"), true)),
                9,
            ),
            18 => (
                CallosumDeviceAccessSave,
                9,
                "new_requirement_off",
                Some((target("future"), false)),
                10,
            ),
            19 => (CallosumDeviceAccessRead, 0, "", None, 10),
            20 | 21 => (CallosumDeviceAccessReset, 10, "reset", None, 11),
            _ => unreachable!(),
        };
        let changes: Vec<_> = change
            .into_iter()
            .map(|(target, enabled)| Change { target, enabled })
            .collect();
        let params = match op {
            CallosumDeviceAccessRead => for_device(FINGERPRINT),
            CallosumDeviceAccessPreview => PreviewRequest {
                fingerprint: FINGERPRINT.into(),
                revision: r,
                changes,
            }
            .params(),
            _ => Write {
                fingerprint: FINGERPRINT.into(),
                revision: r,
                request_id: id.into(),
                kind: if op == CallosumDeviceAccessReset {
                    WriteKind::Reset
                } else {
                    WriteKind::Save(changes)
                },
            }
            .params(),
        };
        assert_request(op, params, &case["request"]);
        let reply = &case["reply"];
        let bytes = serde_json::to_vec(&reply["body"]).unwrap();
        let access = match op {
            CallosumDeviceAccessRead => bare::<Access>(&bytes).unwrap(),
            CallosumDeviceAccessPreview => {
                let preview: Preview = bare(&bytes).unwrap();
                let mut expected = Preview {
                    also_on: vec![],
                    also_off: vec![],
                    refused: vec![],
                    asks: false,
                };
                match i {
                    9 => expected.also_off = vec![use_ref("publish"), use_ref("write")],
                    12 => expected.also_on = vec![use_ref("read"), use_ref("write")],
                    _ => {
                        expected.refused = vec![Refusal {
                            target: use_ref("unavailable"),
                            reason: Reason::RequiresUnavailable,
                        }]
                    }
                }
                assert_eq!(preview, expected);
                continue;
            }
            _ if i == 11 => {
                let error =
                    CallError::Module(serde_json::from_value(reply["error"].clone()).unwrap());
                assert_eq!(failure(op, &error), Failure::Conflict);
                continue;
            }
            _ => {
                let saved: Saved = bare(&bytes).unwrap();
                let refused = match i {
                    16 => Some(use_ref("unavailable")),
                    17 => Some(use_ref("outside")),
                    _ => None,
                };
                let expected: Vec<_> = refused
                    .into_iter()
                    .map(|target| Refusal {
                        target,
                        reason: Reason::RequiresUnavailable,
                    })
                    .collect();
                assert_eq!(saved.refused, expected);
                saved.access
            }
        };
        assert_eq!(access.fingerprint, FINGERPRINT);
        assert_eq!(access.revision, next, "{}", case["case"]);
        assert_eq!(access.modules.len(), 1);
        assert_eq!(
            access.modules[0].view_only,
            matches!(i, 5 | 7 | 10 | 14 | 19)
        );
        if i == 0 {
            let first = &access.modules[0].operations[0];
            assert_eq!(first.title, None);
            assert_eq!(first.kind, None);
            assert_eq!(first.reason, Some(Reason::ModuleNotRunning));
        }
        if i == 2 {
            let unavailable = &access.modules[0].operations[2];
            assert_eq!(unavailable.requires[1].surface, None);
        }
    }
    // Callosum replays the original answer even when a caller changes the body
    // under the same id. The editor's own retries keep the whole request instead.
    assert_ne!(cases[10]["request"], cases[14]["request"]);
    assert_eq!(cases[10]["reply"], cases[14]["reply"]);
}

#[test]
fn device_access_pinned_watch_uses_full_bare_bodies() {
    let v: Value = serde_json::from_str(WATCH).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 4);
    assert_request(
        Op::CallosumDeviceAccessWatch,
        for_device(FINGERPRINT),
        &cases[0]["request"],
    );
    for (case, (revision, name, state, reason)) in cases[1..].iter().zip([
        (1, "initial", UseState::On, None),
        (2, "choice_change", UseState::Off, None),
        (
            2,
            "catalog_change",
            UseState::Unavailable,
            Some(Reason::RequiresUnavailable),
        ),
    ]) {
        assert_eq!(case["notice"], name);
        let bytes = serde_json::to_vec(&case["body"]).unwrap();
        let (body, skipped) = watch_body(&bytes).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(body.revision, revision);
        let write = &body.modules[0].groups[0].operations[1];
        assert_eq!(write.name, "write");
        assert_eq!((write.state, write.reason), (state, reason));
        assert!(
            watch_body(&serde_json::to_vec(&json!({"result": case["body"]})).unwrap()).is_err()
        );
    }
}

const ASKED: &str =
    include_str!("../../../../../fixtures/device-access-v1.6-pretag/confirmation.json");

/// Switching something on again asks the person at this computer first. The
/// preview says so, and without their yes nothing changes.
#[test]
fn device_access_a_change_that_asks_the_person_says_so_and_why_it_failed() {
    let v: Value = serde_json::from_str(ASKED).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 5);
    let preview = |at: usize| -> Preview {
        bare(&serde_json::to_vec(&cases[at]["reply"]["body"]).unwrap()).unwrap()
    };
    assert!(preview(0).asks, "switched on");
    assert!(!preview(1).asks, "switched off");
    // An older version never asks, and says nothing of it.
    let mut older = cases[0]["reply"]["body"].clone();
    older.as_object_mut().unwrap().remove("asks");
    let older: Preview = bare(&serde_json::to_vec(&older).unwrap()).unwrap();
    assert!(!older.asks);

    for (case, words) in cases[2..].iter().zip([
        "You declined. No change was made.",
        "This computer couldn't ask whether it's you. No change was made.",
        "Nobody answered the question on this computer in time. No change was made.",
    ]) {
        let op = match case["request"]["method"].as_str().unwrap() {
            "callosum.device_access_save" => Op::CallosumDeviceAccessSave,
            "callosum.device_access_reset" => Op::CallosumDeviceAccessReset,
            other => panic!("{other}"),
        };
        let refusal = serde_json::from_value(case["reply"]["error"].clone()).unwrap();
        assert_eq!(
            decode_write(op, Err(CallError::Module(refusal))),
            Err(Failure::NotConfirmed {
                words: words.into(),
                setup_required: false,
            }),
            "{}",
            case["case"]
        );
    }
}

const CATALOG: &str =
    include_str!("../../../../../fixtures/device-access-v1.1/catalog-metadata.json");

#[test]
fn device_access_reads_catalog_titles_groups_and_requirements() {
    let v: Value = serde_json::from_str(CATALOG).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    for case in cases {
        assert_request(
            Op::CallosumDeviceAccessRead,
            for_device(FINGERPRINT),
            &case["request"],
        );
    }
    let remote = |at: usize| -> Module {
        let access: Access =
            bare(&serde_json::to_vec(&cases[at]["reply"]["body"]).unwrap()).unwrap();
        access
            .modules
            .into_iter()
            .find(|module| module.module == "remote")
            .unwrap()
    };

    // An older daemon sends no titles, groups or requirements: every use
    // stands alone under its raw name.
    let old = remote(0);
    assert!(old.groups.is_empty());
    assert!(
        old.uses()
            .all(|u| u.title.is_none() && u.requires.is_empty())
    );

    let new = remote(1);
    let [group] = new.groups.as_slice() else {
        panic!("one group");
    };
    assert_eq!(
        (group.id.as_str(), group.title.as_str()),
        ("editing", "Edit notes")
    );
    // A title whose name is on both surfaces names both uses.
    let writes: Vec<_> = group
        .operations
        .iter()
        .filter(|u| u.name == "write")
        .collect();
    assert_eq!(writes.len(), 2);
    assert!(
        writes
            .iter()
            .all(|u| u.title.as_deref() == Some("Write notes"))
    );
    assert!(writes[0].requires.contains(&UseRef {
        module: "media".into(),
        surface: Some("management".into()),
        name: "upload.begin".into(),
    }));
    // A requirement Callosum can't place on one surface makes its use
    // unavailable, and the requirement carries no surface.
    for name in ["ambiguous", "missing"] {
        let u = new.uses().find(|u| u.name == name).unwrap();
        assert_eq!(
            (u.state, u.reason),
            (UseState::Unavailable, Some(Reason::RequiresUnavailable))
        );
        assert!(u.requires.iter().all(|r| r.surface.is_none()));
    }
}
