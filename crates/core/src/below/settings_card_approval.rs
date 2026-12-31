//! Tests of `crate::settings_card_approval` that need a page: its words, rows or controls.

use crate::approval_registration::ApprovalKey;
use crate::approval_registration::Keys;
use crate::approval_registration::LocalAction;
use crate::approval_registration::LocalTarget;
use crate::approval_registration::Rules as Registration;
use crate::approval_registration::Slot;
use crate::settings_card_approval::*;
use crate::wire::consent;
use crate::wire::consent::Card;
use crate::wire::paired_approval::local::decode_local_status;
use crate::wire::paired_approval::registration::ApprovalPublicKey;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use serde_json::json;

const HERE: &str = "648aa5c579fb30f38af744d97d6ec840";

const EPOCH: u64 = 7;

/// Between the samples' filing and their deadline.
const NOW: i64 = 1_763_100_002_000;

fn statements() -> Value {
    serde_json::from_str(fixture!("config-consent-v8.0/statements.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

/// The card as Approvals' own samples serve one to this desktop.
fn served() -> Value {
    let sample: Value =
        serde_json::from_str(fixture!("config-plan-local-v1.1/dedup-key.json")).unwrap();
    sample["operator_reads"][0]["reply"]["result"]["records"][0].clone()
}

/// The same card, carrying the plan Connected Devices' sample `case` signed.
fn card_of(case: &Value) -> Value {
    let filed = &case["card"];
    let mut card = served();
    card["configPlan"] = filed["consent_request_params"]["config_plan"].clone();
    card["elicitationId"] = filed["elicitation_id"].clone();
    card["createdAtMs"] = filed["filed_at_ms"].clone();
    card["expiresAtMs"] = filed["expires_at_ms"].clone();
    if filed["round"] != json!(0) {
        card["round"] = filed["round"].clone();
    }
    card
}

fn read(card: &Value) -> Card {
    consent::card(card).unwrap()
}

fn key(sample: &Value) -> ApprovalKey {
    let public = bytes(&sample["public_key_b64url"]);
    ApprovalKey::from_public(match sample["form"].as_str().unwrap() {
        "p256_sec1" => ApprovalPublicKey::P256(public.as_slice().try_into().unwrap()),
        "rsa2048_spki" => ApprovalPublicKey::Rsa(&public),
        other => panic!("{other}"),
    })
    .unwrap()
}

/// The registration the signed samples were made for, as a status reply. They
/// record it without the member that names this computer, which a status
/// carries in its own samples (`local-approval-key-v1.2-preview`).
fn status_of(sample: &Value, computer: Option<&str>) -> Value {
    let mut status = sample["status"].clone();
    if let Some(computer) = computer {
        status["computer"] = computer.into();
    }
    status
}

fn answer_status(rules: &mut Registration, status: &Value) {
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("a status read");
    };
    rules.local_status_finished(
        &ticket,
        decode_local_status(&serde_json::to_vec(status).unwrap()).map_err(Into::into),
    );
}

fn holding(key: ApprovalKey) -> Registration {
    let mut rules = Registration::new(Keys {
        approval: Slot::Found(key),
        deposit: Slot::Missing,
    });
    rules.observe_local_target(Some(LocalTarget {
        computer: HERE.into(),
        epoch: EPOCH,
    }));
    rules.observe_local_check(true);
    rules
}

fn registered(case: &Value) -> Registration {
    let sample = &case["local_registered_key"];
    let mut rules = holding(key(sample));
    let computer = statements()["computer"].as_str().unwrap().to_owned();
    answer_status(&mut rules, &status_of(sample, Some(&computer)));
    rules
}

fn named(id: &str) -> Option<String> {
    (id == "example-project").then(|| "Example project".into())
}

fn current<'a>(card: &'a Card, registration: &'a Registration) -> Current<'a> {
    Current {
        card: Some(card),
        origin: Origin::Here,
        epoch: Some(EPOCH),
        advertised: Some(true),
        registration,
        project_name: &named,
        workspace_name: &|_| None,
        naming: false,
        now_ms: NOW,
    }
}

/* ---------------------- restarts and hidden values, from their samples */

fn later() -> Value {
    serde_json::from_str(fixture!("config-consent-v8.1/cases.json")).unwrap()
}

fn later_case(name: &str) -> Value {
    let samples = later();
    let mut case = samples["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap()
        .clone();
    case["local_registered_key"] = samples["local_registered_key"].clone();
    case
}

/// What approving restarts, and that a hidden value changes, in words; never
/// a digest.
#[test]
fn a_restart_and_a_hidden_value_are_said_in_words() {
    let row = |name: &str| {
        let card = read(&card_of(&later_case(name)));
        let mut groups = crate::panes::settings::file_change::plan_groups(
            card.settings.as_deref().unwrap(),
            &card.setting_words,
            card.plan.as_deref(),
            &Default::default(),
            &Default::default(),
            &|_| None,
            true,
        );
        groups.remove(0).rows.remove(0)
    };
    let restart = row("module_restart");
    assert!(
        restart
            .takes_effect
            .unwrap()
            .ends_with("restarts to use it")
    );
    // No schema was read, so the setting goes by its path, said once.
    assert_eq!(row("module_restart").title(), None);
    let waits = row("module_setting_waits_for_core_restart");
    assert_eq!(
        waits.takes_effect.as_deref(),
        Some("Applies when CortexKit next restarts. Approving restarts nothing.")
    );
    let hidden = row("credential_reference");
    assert_eq!(
        (&*hidden.old, &*hidden.new),
        ("a hidden value", "a different hidden value")
    );
    assert!(!hidden.spoken.contains("sha256"));
}

/// A setting that takes its first hidden value, or gives its last one up,
/// says so without claiming that another stood there.
#[test]
fn a_hidden_value_on_one_side_reads_as_one() {
    let case = later_case("credential_reference");
    for (side, source) in [("old", "old_source"), ("new", "new_source")] {
        let mut card = card_of(&case);
        card["configPlan"]["changes"][0][side] = Value::Null;
        card["configPlan"]["changes"][0][source] = "default".into();
        let (card, registration) = (read(&card), registered(&case));
        assert_eq!(standing(&current(&card, &registration)), Standing::Ready);
        let groups = crate::panes::settings::file_change::plan_groups(
            card.settings.as_deref().unwrap(),
            &card.setting_words,
            card.plan.as_deref(),
            &Default::default(),
            &Default::default(),
            &|_| None,
            true,
        );
        let row = &groups[0].rows[0];
        let expected = if side == "old" {
            ("Default", "a hidden value")
        } else {
            ("a hidden value", "Default")
        };
        assert_eq!((&*row.old, &*row.new), expected);
    }
}

/* ------------------------------------ changes in words, from their samples */

/// Approvals' samples of cards with words, each through the rows a card
/// draws: the words where it has them, and what the settings file holds
/// always in reach of them.
#[test]
fn a_change_goes_by_its_words_and_keeps_its_path_and_values() {
    use crate::panes::settings::file_change::{LOOSENS, TIGHTENS, Worded};

    let group = |card: &Value| {
        let card = read(card);
        let mut groups = crate::panes::settings::file_change::plan_groups(
            card.settings.as_deref().unwrap(),
            &card.setting_words,
            card.plan.as_deref(),
            &Default::default(),
            &Default::default(),
            &|id| (id == "garden").then(|| "Garden".into()),
            true,
        );
        assert_eq!(groups.len(), 1);
        groups.remove(0)
    };
    let first = |sample: &str| {
        let sample: Value = serde_json::from_str(sample).unwrap();
        group(&sample["operator_reads"][0]["reply"]["result"]["records"][0])
    };
    let worded = |from: &str, to: &str, at| Worded {
        from: from.into(),
        to: to.into(),
        at,
    };

    let both = first(fixture!("config-plan-texts-v1/both-lists.json"));
    assert_eq!(both.name, "Example Tools");
    let [asks, waits] = both.rows.as_slice() else {
        panic!("two changes")
    };
    assert_eq!(asks.title(), Some("Ask before sending"));
    assert_eq!(asks.worded, Some(worded("On", "Off", 0)));
    assert_eq!(
        (&*asks.path, &*asks.old, &*asks.new),
        ("/ask_before_sending", "true", "false")
    );
    assert_eq!(
        asks.spoken,
        format!("Ask before sending: On to Off. {LOOSENS}")
    );
    assert_eq!(waits.worded, Some(worded("30 min", "2 h 15 min", 1)));
    assert!(!waits.loosens && !waits.tightens, "nothing is known of it");

    let project = first(fixture!("config-plan-texts-v1/project-setting.json"));
    assert_eq!(
        project.rows[1].spoken,
        "Waiting time: 30 min to 2 h 15 min. Only in Garden"
    );

    // Without words the change shows as it always did, with its direction.
    let bare = first(fixture!("config-plan-texts-v1/directions-only.json"));
    assert_eq!(bare.name, "Example tools");
    assert_eq!((bare.rows[0].title(), &bare.rows[0].worded), (None, &None));
    assert_eq!(
        bare.rows[0].spoken,
        format!("/ask_before_sending: true to false. {LOOSENS}")
    );

    let changed: Value =
        serde_json::from_str(fixture!("config-plan-texts-v1/changed-in-place.json")).unwrap();
    let after = group(&changed["open_page"]["items"][1]["card"]);
    assert!(after.rows[1].tightens);
    assert_eq!(
        after.rows[1].spoken,
        format!("How long to wait: 30 min to 2 hours 15 minutes. {TIGHTENS}")
    );
}

/* ------------------------------- a plan's other parts, from their samples */

use crate::panes::settings::plan_parts::{self, Told};

const RECONCILES: &str = "Afterwards, the computer applies the new module settings. Modules may start, stop or restart to match them.";
const STAYS: &str = "Everything else in this file stays the same.";

/// Every line a card shows for the parts of the plan `served` beside its
/// changes, top to bottom, on `computer`'s list.
fn lines(served: &Value, computer: Option<&str>) -> Vec<String> {
    let mut card = self::served();
    card["configPlan"] = served.clone();
    let card = read(&card);
    let Told {
        replaced,
        safety_level,
        own,
        files,
        affected,
    } = plan_parts::told(
        card.plan.as_ref().unwrap().parts(),
        computer,
        &Default::default(),
        &Default::default(),
        &named,
        &|id| (id == "example-workspace").then(|| "Example workspace".into()),
    );
    let mut lines = Vec::new();
    if let Some(replaced) = replaced {
        lines.push(replaced.sentence);
        lines.extend(replaced.path);
    }
    lines.extend(safety_level);
    if let Some(own) = own {
        lines.extend(own.lines);
        lines.extend(own.notes.into_iter().map(str::to_owned));
    }
    for file in files {
        lines.extend([file.module, file.says, file.place]);
    }
    lines.extend(affected);
    lines
}

#[test]
fn each_later_plan_is_told_in_the_words_the_phone_uses() {
    let affected = "Projects affected: Example project";
    let project = "Project: Example project";
    let module = "Example module";
    let expected: [(&str, &[&str]); 11] = [
        ("module_restart", &[]),
        ("module_setting_waits_for_core_restart", &[]),
        (
            "core_service_port",
            &["port: 4100 \u{2192} 4200", STAYS, RECONCILES],
        ),
        ("credential_reference", &[]),
        ("two_settings_edited", &[]),
        (
            "project_file_written",
            &[
                module,
                "Changes .cortexkit/example-module.jsonc in /home/example/repos/project",
                project,
                affected,
            ],
        ),
        (
            "workspace_file_accepted",
            &[
                module,
                "Accepts changes to .cortexkit/example-module.jsonc in /home/example/repos/workspace",
                "Workspace: Example workspace",
                affected,
            ],
        ),
        (
            "project_file_removed",
            &[
                module,
                "Accepts that .cortexkit/example-module.jsonc is gone from /home/example/repos/project",
                project,
                affected,
            ],
        ),
        (
            "project_file_moved",
            &[
                module,
                "Accepts that .cortexkit/example-module.jsonc is gone from /home/example/repos/project",
                project,
                module,
                "Accepts changes to .cortexkit/example-module.jsonc in /home/example/repos/project-second",
                project,
                affected,
            ],
        ),
        ("safety_level_locked", &["Safety level: Locked"]),
        (
            "unreadable_settings_replaced",
            &["CortexKit’s own settings can’t be read. Approving replaces them completely."],
        ),
    ];
    assert_eq!(later()["cases"].as_array().unwrap().len(), expected.len());
    for (name, expected) in expected {
        let plan = &later_case(name)["card"]["consent_request_params"]["config_plan"];
        assert_eq!(lines(plan, None), expected, "{name}");
    }
    let unreadable = &later_case("unreadable_settings_replaced")["card"]["consent_request_params"]
        ["config_plan"];
    assert_eq!(
        lines(unreadable, Some("Studio")),
        ["CortexKit’s own settings on Studio can’t be read. Approving replaces them completely."]
    );
}

/// The plans a sample of Approvals' serves an app, each under its read.
fn plans(sample: &str) -> Vec<Value> {
    let sample: Value = serde_json::from_str(sample).unwrap();
    let reads = sample["operator_reads"].as_array().unwrap();
    reads
        .iter()
        .map(|read| {
            ["/reply/result/records/0", "/reply/result", "/item/card"]
                .iter()
                .find_map(|at| read.pointer(at)?.get("configPlan"))
                .unwrap()
                .clone()
        })
        .collect()
}

#[test]
fn approvals_samples_are_told_in_the_same_words_on_every_route() {
    let files = [
        "Example module",
        "Changes .cortexkit/example-module.jsonc in /home/example/repos/project",
        "Project: Example project",
        "Example module",
        "Accepts changes to .cortexkit/example-module.jsonc in /home/example/repos",
        "Workspace: Example workspace",
        "Another module",
        "Accepts that .cortexkit/another-module.jsonc is gone from /home/example/repos/project",
        "Project: Example project",
    ];
    let path = "/home/example/.config/example/settings.jsonc";
    let here = "The settings of Example module can’t be read. Approving replaces them completely.";
    let there = "The settings of Example module on Studio can’t be read. Approving replaces them completely.";
    let level = "Safety level: Balanced \u{2192} Locked";
    for sample in [
        fixture!("config-plan-files-v1/local-desktop-approve.json"),
        fixture!("config-plan-files-v1/local-desktop-decline.json"),
        fixture!("config-plan-files-v1/paired-desktop-approve.json"),
        fixture!("config-plan-files-v1/paired-desktop-decline.json"),
        fixture!("config-plan-files-v1/phone-approve.json"),
        fixture!("config-plan-files-v1/phone-decline.json"),
    ] {
        for plan in plans(sample) {
            for (computer, first) in [(None, here), (Some("Studio"), there)] {
                let mut all = vec![first, path, level];
                all.extend(files);
                assert_eq!(lines(&plan, computer), all);
            }
        }
    }
    let moved = [
        "Example module",
        "Accepts that .cortexkit/example-module.jsonc is gone from /home/example/repos/project",
        "Project: Example project",
        "Example module",
        "Accepts changes to .cortexkit/example-module.jsonc in /home/example/repos/project-second-checkout",
        "Project: Example project",
    ];
    for (sample, expected) in [
        (fixture!("config-plan-files-v1/files-only.json"), &files[..]),
        (
            fixture!("config-plan-files-v1/file-moved-between-folders.json"),
            &moved,
        ),
        (
            fixture!("config-plan-files-v1/replaces-unreadable-settings-only.json"),
            &[here, path],
        ),
        (
            fixture!("config-plan-files-v1/safety-level-custom-before.json"),
            &["Safety level: Custom \u{2192} Locked"],
        ),
        (
            fixture!("config-plan-files-v1/safety-level-unknown-before.json"),
            &["Safety level: Locked"],
        ),
    ] {
        let [with, without] = plans(sample).try_into().unwrap();
        assert_eq!(lines(&with, None), expected);
        assert_eq!(lines(&without, None), [""; 0], "left out, so not claimed");
    }
}

/// Lines for the other ways CortexKit's own settings can change.
#[test]
fn own_settings_say_what_is_added_removed_hidden_or_only_commented() {
    let mut plan =
        later_case("core_service_port")["card"]["consent_request_params"]["config_plan"].clone();
    let hidden = |digit: &str| json!({"kind": "redacted", "redacted": true, "digest": format!("sha256:{}", digit.repeat(64))});
    let mut own = |old: Value, new: Value| {
        let row = &mut plan["policy_changes"][0];
        (row["old"], row["new"]) = (old, new);
        row.as_object_mut().unwrap().remove("reason");
        lines(&plan, None)
    };
    assert_eq!(
        own(
            json!({"host": "::1", "level": "1", "tls": {"key": hidden("0")}, "token": hidden("0")}),
            json!({"level": 1, "port": 4200, "tls": {"key": hidden("1")}, "trace": null}),
        ),
        [
            "host: removed, was ::1",
            "level: \"1\" \u{2192} 1",
            "port: added, 4200",
            "tls.key: a hidden value \u{2192} a different hidden value",
            "token: removed, was a hidden value",
            "trace: added, null",
            STAYS,
            RECONCILES,
        ]
    );
    assert_eq!(
        own(json!({}), json!({})),
        ["Only comments changed.", RECONCILES]
    );
}

/// A plan names no project or workspace by its id, even where Approve is off
/// because their names aren't known.
#[test]
fn a_place_with_no_known_name_is_never_shown_by_its_id() {
    let mut plan = plans(fixture!("config-plan-files-v1/files-only.json")).remove(0);
    plan["files"][0]["scope_id"] = "secret-id".into();
    plan["files"][1]["scope_id"] = "secret-id".into();
    plan["affected_projects"] = json!(["example-project", "secret-id"]);
    let lines = lines(&plan, None);
    assert_eq!(
        (&*lines[2], &*lines[5]),
        ("In one project", "In one workspace")
    );
    assert_eq!(
        lines.last().unwrap(),
        "Projects affected: Example project and 1 more"
    );
    assert!(lines.iter().all(|line| !line.contains("secret-id")));
}

/// A settings card with an end says what not answering does. One without an
/// end stays until somebody answers, so it must not name an answer that never
/// comes.
#[test]
fn only_a_settings_card_with_an_end_says_what_not_answering_does() {
    use crate::panes::ask_dialog::approval::{grants, sheet};

    let mut undo = served();
    undo["declineDoes"] = json!("restores_the_file");
    let mut keep = served();
    keep["declineDoes"] = json!("leaves_the_file");
    keep["options"][1]["label"] = json!("Keep the approved ones");
    let mut open_ended = served();
    open_ended.as_object_mut().unwrap().remove("expiresAtMs");
    for (served, expected) in [
        (
            served(),
            Some("If you don’t answer: Don’t use the new settings"),
        ),
        (undo, Some("If you don’t answer: Undo the change")),
        (keep, Some("If you don’t answer: Keep the approved ones")),
        (open_ended, None),
    ] {
        let card = read(&served);
        let ask = crate::live::tests_approval(&card);
        let choices = grants::VaultChoices::at(&ask, card.created_at);
        let shown = sheet::show(
            Some(&card),
            &ask,
            None,
            sheet::State {
                now: card.created_at,
                clock: Default::default(),
                folds: &sheet::Folds::default(),
                vault: &choices,
                vault_stop: None,
                hide_decline: false,
                armed: None,
                sending: None,
                can_act: true,
                danger_open: false,
                secret_field: true,
                notice: None,
                computer: None,
                connect_here: true,
                settings_here: true,
                picks: None,
                flow_keys: None,
                headline_lines: &|_| 1,
            },
        );
        assert_eq!(shown.foot.no_answer.as_deref(), expected);
    }
}
