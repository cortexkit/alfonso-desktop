use super::*;
use serde_json::json;

fn sample(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/restore-run-v1-preview")
        .join(format!("{name}.json"));
    std::fs::read(path).unwrap()
}

fn run(name: &str) -> Run {
    status(&sample(name)).unwrap().run.unwrap()
}

#[test]
fn only_the_service_can_offer_whole_computer_restore() {
    let offered = |word: &str| {
        crate::wire::settings::lifecycle::description(&[word.into()], None).restore_run
    };
    assert!(!offered("backup/v1"));
    assert!(!offered("restore-run/v2"));
    assert!(offered("restore-run/v1"));
}

#[test]
fn every_watch_snapshot_matches_the_corresponding_read() {
    let watch: Value = serde_json::from_slice(&sample("watch")).unwrap();
    let events = watch["events"].as_array().unwrap();
    let names = [
        "running", "cut", "refused", "stopped", "partial", "expired", "undoing", "done",
    ];
    assert_eq!(events.len(), names.len());
    for (event, name) in events.iter().zip(names) {
        let from_watch = notice(&serde_json::to_vec(event).unwrap()).unwrap();
        let from_read = status(&sample(&format!("status-{name}"))).unwrap();
        assert_eq!(from_watch, from_read, "{name}");
        let mut forwarded = event["status"].clone();
        forwarded["local"] = json!(true);
        let remote = paired(&serde_json::to_vec(&forwarded).unwrap()).unwrap();
        assert_eq!(remote.run, from_watch.run);
        assert_eq!(remote.todo, from_watch.todo);
        assert_eq!(remote.recent, from_watch.recent);
        let actions = [
            Action::Stop,
            Action::Undo,
            Action::TryAgain,
            Action::Dismiss,
        ];
        assert!(actions.iter().any(|a| from_watch.offers(*a)), "{name}");
        assert!(actions.iter().all(|a| !remote.offers(*a)), "{name}");
    }
}

#[test]
fn a_cut_is_not_a_stopped_restore_and_neither_invents_an_action() {
    let progress = run("status-running");
    assert!(!progress.reconnecting());
    assert_eq!(progress.modules[0].done_bytes, Some(262144));
    assert_eq!(progress.modules[0].total_bytes, Some(1048576));
    assert_eq!(progress.modules[1].total_bytes, None);
    let cut = run("status-cut");
    assert!(cut.reconnecting());
    assert!(cut.offers(Action::Stop));
    assert!(!cut.offers(Action::TryAgain));
    let stopped = run("status-stopped");
    assert!(!stopped.reconnecting());
    assert!(stopped.changed && stopped.lost_removed);
    assert!(stopped.offers(Action::TryAgain) && stopped.offers(Action::Undo));
    assert!(!stopped.offers(Action::Stop));
    let refused = run("status-refused");
    assert!(!refused.changed && !refused.lost_removed);
    assert_eq!(refused.causes[0].code, "spending_history_here");
    assert!(refused.offers(Action::Dismiss));
    assert!(refused.offers(Action::TryAgain));
    assert!(!refused.offers(Action::Undo));
    let partial = run("status-partial");
    assert_eq!(partial.modules[0].state, "held");
    assert_eq!(partial.modules[1].state, "back");
    assert!(partial.offers(Action::Undo));
    assert!(partial.offers(Action::Dismiss));
    let expired = run("status-expired");
    assert!(expired.offers(Action::Undo));
    assert!(!expired.offers(Action::TryAgain));
    let undoing = run("status-undoing");
    assert!(undoing.undoing && undoing.offers(Action::Stop));
    assert!(!undoing.offers(Action::Undo));
}

#[test]
fn a_checklist_is_matched_by_run_even_when_another_run_is_newer() {
    let mut done: Value = serde_json::from_slice(&sample("status-done")).unwrap();
    let mut other = done["recent"][0].clone();
    other["lost"]["name"] = json!("A different computer");
    other["run"] = json!("another");
    done["recent"].as_array_mut().unwrap().insert(0, other);
    let snapshot = status(&serde_json::to_vec(&done).unwrap()).unwrap();
    let (row, tasks) = snapshot.finished().unwrap();
    assert_eq!(row.lost.name, "Fern Study");
    assert_eq!(tasks[0].code, "switch_on");
    assert_eq!(tasks[0].group, "settings");
    assert_eq!(tasks[0].values["count"], 3);
    done["todo"]["run"] = json!("somewhere else");
    assert!(
        status(&serde_json::to_vec(&done).unwrap())
            .unwrap()
            .finished()
            .is_none()
    );
}

#[test]
fn eligibility_and_prior_changes_are_never_inferred_from_an_omission() {
    let mut body: Value = serde_json::from_slice(&sample("status-stopped")).unwrap();
    for field in ["changed", "lost_removed", "alive", "can"] {
        let mut missing = body.clone();
        missing["run"].as_object_mut().unwrap().remove(field);
        assert!(status(&serde_json::to_vec(&missing).unwrap()).is_err());
    }
    body["run"]["state"] = json!("newer_state");
    let row = status(&serde_json::to_vec(&body).unwrap())
        .unwrap()
        .run
        .unwrap();
    assert_eq!(row.state, "newer_state");
    assert!(!row.offers(Action::Undo));
}
