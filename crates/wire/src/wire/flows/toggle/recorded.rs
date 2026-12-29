use std::path::Path;

use super::*;
use crate::wire::flows::{Flow, body, details, overview_reply};

const FOLDER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/flows-phone-v1.13"
);

fn sample(name: &str) -> Value {
    let bytes = std::fs::read(Path::new(FOLDER).join(name))
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn wrapped(value: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": value})).unwrap()
}

fn assert_actions(file: &str, fields: &Value, read: &Flow) {
    let actions = fields["allowed_actions"]
        .as_array()
        .unwrap_or_else(|| panic!("{file}: {} has no action list", read.id));
    assert_eq!(
        read.allowed_actions,
        Some(AllowedActions {
            pause: actions.contains(&json!("pause")),
            resume: actions.contains(&json!("resume")),
            uninstall: actions.contains(&json!("uninstall")),
        }),
        "{file}: {}",
        read.id
    );
}

fn assert_overview(file: &str, reply: &Value) {
    let (overview, unreadable) =
        overview_reply(&wrapped(reply)).unwrap_or_else(|error| panic!("{file}: {error}"));
    assert!(unreadable.is_empty(), "{file}: {unreadable:?}");
    let rows = reply["flows"].as_array().unwrap();
    assert_eq!(rows.len(), overview.flows.len(), "{file}");
    for (fields, read) in rows.iter().zip(&overview.flows) {
        assert_eq!(fields["flow_id"].as_str(), Some(read.id.as_str()), "{file}");
        assert_actions(file, fields, read);
    }
}

#[test]
fn flow_toggle_recorded_allowed_actions_in_every_overview_and_detail() {
    let manifest = std::fs::read_to_string(Path::new(FOLDER).join("SHA256SUMS")).unwrap();
    for file in manifest
        .lines()
        .map(|line| line.split_whitespace().nth(1).unwrap())
    {
        if file == "overview-watch.json" {
            let reply = sample(file);
            for frame in [
                &reply["read"],
                &reply["changedRead"],
                &reply["snapshot"]["body"],
                &reply["changed"]["body"],
            ] {
                assert_overview(file, frame);
            }
        } else if file.starts_with("overview") {
            assert_overview(file, &sample(file));
        } else if file.starts_with("details") {
            let reply = sample(file);
            let (detail, unreadable) = details(&body(&wrapped(&reply)).unwrap())
                .unwrap_or_else(|error| panic!("{file}: {error}"));
            assert!(unreadable.is_empty(), "{file}: {unreadable:?}");
            assert_actions(file, &reply, &detail.flow);
        }
    }
}

#[tokio::test]
async fn flow_toggle_recorded_phone_and_desktop_receipts_accept_repeats() {
    for (action, op, name, file_prefix) in [
        (Toggle::Pause, Op::BasalFlowDisable, "flow.disable", "pause"),
        (Toggle::Resume, Op::BasalFlowEnable, "flow.enable", "resume"),
    ] {
        for caller in ["phone", "desktop"] {
            for (file_suffix, changed) in [("", true), ("-repeat", false)] {
                let file = format!("{file_prefix}-{caller}{file_suffix}.json");
                let reply = action
                    .send_using("flow-phone-paused", async |sent, params| {
                        assert_eq!(sent, op);
                        assert_eq!(sent.module(), "basal");
                        assert_eq!(sent.name(), name);
                        assert_eq!(params, json!({"flow_id": "flow-phone-paused"}));
                        Ok(wrapped(&sample(&file)))
                    })
                    .await;
                assert_eq!(reply, ToggleReply::Accepted { changed }, "{file}");
            }
        }
    }
}

#[test]
fn flow_toggle_recorded_policy_refusals_do_not_become_success_or_order_another_read() {
    for (action, file, reason) in [
        (
            Toggle::Pause,
            "refusal-pause-operator-carrier-required.json",
            "This computer refused to pause the automation.",
        ),
        (
            Toggle::Resume,
            "refusal-resume-operator-carrier-required.json",
            "This computer refused to resume the automation.",
        ),
        (
            Toggle::Resume,
            "refusal-resume-persona-off.json",
            "This computer refused to resume the automation.",
        ),
        (
            Toggle::Resume,
            "refusal-resume-agent-retired.json",
            "This computer refused to resume the automation.",
        ),
    ] {
        let refusal = serde_json::from_value(sample(file)["error"].clone()).unwrap();
        assert_eq!(
            action.outcome(Err(CallError::Module(refusal))),
            ToggleReply::Refused(reason.into()),
            "{file}"
        );
    }
}

/// After a restore, Resume answers with what the automation waits for. The
/// recorded answers never read as a resumed automation.
#[test]
fn flow_toggle_recorded_resume_after_a_restore() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/restore-resume-v1-pretag"
    );
    let sample = |name: &str| -> Value {
        let bytes = std::fs::read(Path::new(folder).join(format!("{name}.json"))).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    let answer = |answer: &Value| {
        let sent = match answer.get("error") {
            Some(error) => Err(CallError::Module(
                serde_json::from_value(error.clone()).unwrap(),
            )),
            None => Ok(wrapped(&answer["reply"])),
        };
        Toggle::Resume.outcome(sent)
    };
    let refused = |words: &str| ToggleReply::Refused(words.into());
    let approvals = || refused("It\u{2019}s still paused. Open Approvals to review it.");
    for (name, resume, enabled) in [
        ("no-request", None, None),
        (
            "delivery-unconfirmed",
            None,
            Some(refused(
                "It\u{2019}s still paused. Check Approvals before you try again.",
            )),
        ),
        (
            "card-confirmed",
            Some(ResumeWait::ForApproval),
            Some(approvals()),
        ),
        (
            "waiting-for-key",
            Some(ResumeWait::ForKey),
            Some(refused(
                "It\u{2019}s still paused, because it needs a saved key.",
            )),
        ),
        ("declined", Some(ResumeWait::Declined), None),
        ("key-not-granted", Some(ResumeWait::KeyNotGranted), None),
        ("expired", Some(ResumeWait::Expired), None),
        ("cancelled", None, None),
        (
            "temporarily-unsent",
            None,
            Some(refused("It\u{2019}s still paused. Try Resume again.")),
        ),
        (
            "provider-refused",
            None,
            Some(refused("This computer refused to resume the automation.")),
        ),
    ] {
        let file = sample(name);
        assert_overview(name, &json!({"flows": [file["overview"]]}));
        let row = overview_reply(&wrapped(&json!({"flows": [file["overview"]]})))
            .unwrap()
            .0
            .flows
            .remove(0);
        let full = details(&body(&wrapped(&file["details"])).unwrap())
            .unwrap()
            .0;
        assert_actions(name, &file["details"], &full.flow);
        for flow in [&row, &full.flow] {
            assert_eq!(flow.resume, resume, "{name}");
            assert_eq!(
                flow.update(),
                None,
                "{name}: Resume asks for no new version"
            );
            assert_eq!(flow.first_attempt(), None, "{name}");
        }
        assert_eq!(file.get("enable").map(answer), enabled, "{name}");
    }
    assert_eq!(
        answer(&sample("card-confirmed")["enable_repeat"]),
        approvals()
    );
    assert_eq!(
        answer(&sample("ordinary-resume")["enable"]),
        ToggleReply::Accepted { changed: true }
    );
}
