//! A move that leaves the chat's older messages where they were written:
//! what the choice says before it, what its start carries, why it can't go
//! somewhere, and its own steps.

use serde_json::{Value, json};

use super::tests::row;
use super::*;
use crate::wire::harness_switch::status_reply;

const NOTICE: &str = "If this Fonso's chat was ever summarized, the Fonso can't be archived \
                      or moved to another computer after this switch, until a later update. \
                      Everything else works as before.";
const NOW: i64 = 1_700_000_000_000;

fn reply(set: &str, name: &str) -> Vec<u8> {
    let path = format!("{}/../../fixtures/{set}/{name}", env!("CARGO_MANIFEST_DIR"));
    let sample: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    json!({"result": sample["replies"][0]})
        .to_string()
        .into_bytes()
}

fn served(name: &str) -> Vec<Target> {
    wire::targets_reply(Ok(reply("harness-switch-targets-v2", name))).unwrap()
}

fn record(name: &str) -> Switch {
    status_reply(Ok(reply("harness-switch-app-v2", name)))
        .unwrap()
        .unwrap()
}

/// The choice for Clio on `from`, with one model read on each harness.
fn chooser(from: &str, targets: Vec<Target>) -> (Chooser, DestinationLists) {
    let tiles = Targets::Served(targets).tiles(from, "Clio");
    let mut lists = DestinationLists::default();
    lists.want(&tiles);
    let reads: Vec<_> = lists.start_reads().collect();
    for (harness, runner) in reads {
        let choices = json!({"catalog_version": "41", "runner_module": runner, "models": [
            {"provider": "anthropic", "model": "claude-opus-5-5", "service_tiers": ["standard"]}
        ]});
        lists.finish_read(&harness, Ok(serde_json::from_value(choices).unwrap()));
    }
    (Chooser::new(tiles, None, &mut lists), lists)
}

fn params(chooser: &Chooser) -> Value {
    let (_, request) = chooser.request("desk").unwrap();
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    body["params"].clone()
}

#[test]
fn every_list_reads_with_how_the_history_goes_along() {
    for (name, offered, history, notices) in [
        ("targets-thalamus-opencode2.json", 2, History::Copy, 0),
        ("targets-antigravity-offered.json", 3, History::Copy, 0),
        ("targets-agent-moving.json", 0, History::Copy, 0),
        ("targets-model-runner.json", 0, History::Copy, 0),
        ("targets-move-unavailable.json", 1, History::Copy, 0),
        ("targets-sealed-first.json", 4, History::Sealed, 4),
        ("targets-sealed-again.json", 4, History::Sealed, 0),
        ("targets-sealed-from-pi.json", 4, History::Sealed, 4),
        (
            "targets-sealed-from-model-runner.json",
            4,
            History::Sealed,
            4,
        ),
        (
            "targets-sealed-parts-unreadable.json",
            0,
            History::Sealed,
            0,
        ),
    ] {
        let targets = served(name);
        let can: Vec<_> = targets.iter().filter(|target| target.offered).collect();
        assert_eq!(can.len(), offered, "{name}");
        assert!(
            can.iter()
                .all(|target| target.history == Some(history.clone())),
            "{name}: {can:?}"
        );
        assert_eq!(
            targets
                .iter()
                .filter(|target| target.notice.is_some())
                .count(),
            notices,
            "{name}"
        );
    }
}

/// The first such move shows what Prefrontal says about it, and only then
/// does the start say that it was shown.
#[test]
fn a_first_move_shows_its_notice_and_the_start_says_so() {
    let names = Names::new();
    let (first, _) = chooser(OPENCODE, served("targets-sealed-first.json"));
    assert_eq!(
        first.sentence("Ada", &names).unwrap(),
        "Ada pauses for a few seconds while the messages in use move to a new chat on Claude Code \
         with Claude Opus 5.5. The older ones stay readable in this chat, and its memory goes \
         with it. Messages you send meanwhile wait and arrive afterwards."
    );
    assert_eq!(first.to_read(), Some(NOTICE));
    assert_eq!(params(&first)["noticeShown"], json!(true));

    let (again, _) = chooser(OPENCODE, served("targets-sealed-again.json"));
    assert_eq!(again.sentence("Ada", &names), first.sentence("Ada", &names));
    assert_eq!(again.to_read(), None);
    assert_eq!(params(&again).get("noticeShown"), None);

    // With no model picked the page shows neither, and nothing can start.
    let tiles = Targets::Served(served("targets-sealed-first.json")).tiles(OPENCODE, "Ada");
    let unread = Chooser::new(tiles, None, &mut DestinationLists::default());
    assert_eq!(
        (unread.to_read(), unread.request("desk").is_none()),
        (None, true)
    );

    // A move that copies the whole chat keeps its own words.
    let (copy, _) = chooser(OPENCODE, served("targets-thalamus-opencode2.json"));
    assert_eq!(
        copy.sentence("Ada", &names).unwrap(),
        "Ada pauses while its whole history moves to a new chat on Claude Code with Claude Opus \
         5.5. Its memory goes with it. Then it carries on there. Messages you send meanwhile wait \
         and arrive afterwards. A second move brings it back."
    );
    assert_eq!(params(&copy).get("noticeShown"), None);
}

/// Every harness can be left this way, Pi and Model Runner included.
#[test]
fn a_fonso_on_pi_or_model_runner_can_move() {
    for (from, name, to) in [
        (PI, "targets-sealed-from-pi.json", "Model Runner"),
        (MODEL_RUNNER, "targets-sealed-from-model-runner.json", "Pi"),
    ] {
        let targets = Targets::Served(served(name));
        assert!(targets.shows(from) && targets.movable(from), "{from}");
        assert_eq!(targets.blocked(from, "Ada"), None);
        let tiles = targets.tiles(from, "Ada");
        assert!(
            tiles.iter().any(|tile| tile.title == to),
            "{from}: {tiles:?}"
        );
        assert!(tiles.iter().all(|tile| tile.harness != from));
    }
}

#[test]
fn a_harness_that_cant_take_the_older_messages_says_why() {
    let unreadable = Targets::Served(served("targets-sealed-parts-unreadable.json"));
    assert!(!unreadable.movable(OPENCODE));
    assert_eq!(
        unreadable.blocked(OPENCODE, "Ada").unwrap(),
        format!("{MOVE_NOT_NOW} Ada\u{2019}s older messages can\u{2019}t go along yet.")
    );
    for (code, under, start) in [
        (
            "sealed_history_source_unsupported",
            "Ada\u{2019}s harness can\u{2019}t pass on its older messages yet.",
            "Ada\u{2019}s harness can\u{2019}t pass on its older messages yet.",
        ),
        (
            "sealed_history_destination_unsupported",
            "It can\u{2019}t take over Ada\u{2019}s older messages yet.",
            "Pi can\u{2019}t take over Ada\u{2019}s older messages yet.",
        ),
        (
            "sealed_history_parts_unreadable",
            "It can\u{2019}t open Ada\u{2019}s older messages.",
            "Pi can\u{2019}t open Ada\u{2019}s older messages.",
        ),
        (
            "sealed_history_compaction_unsupported",
            "Ada\u{2019}s memory can\u{2019}t follow its older messages there yet.",
            "Ada\u{2019}s memory can\u{2019}t follow its older messages to Pi yet.",
        ),
    ] {
        let mut target = served("targets-sealed-first.json").remove(3);
        assert_eq!(target.harness, PI);
        (target.offered, target.reason) = (false, Some(code.into()));
        (target.history, target.notice) = (None, None);
        assert_eq!(target_refusal(&target, "Ada").as_deref(), Some(under));
        let refused = StartFailure::Other(Failure::Refused(code.into()));
        assert_eq!(start_refusal(&refused, "Ada", PI, "GPT-6 Sol"), start);
    }
}

/// A way for the history to go along that this app doesn't know can't be
/// explained before the move, so that harness can't be picked.
#[test]
fn an_unknown_way_for_the_history_cant_be_picked() {
    let mut targets = served("targets-sealed-again.json");
    for target in targets.iter_mut().filter(|target| target.offered) {
        target.history = Some(History::Other("later".into()));
    }
    let list = Targets::Served(targets.clone());
    assert!(!list.movable(OPENCODE));
    assert!(
        list.tiles(OPENCODE, "Ada")
            .iter()
            .all(|tile| !tile.offered() && tile.under() == Some(NOT_NOW))
    );
    assert_eq!(list.blocked(OPENCODE, "Ada").as_deref(), Some(MOVE_NOT_NOW));
    // One that says nothing about it is an older Prefrontal's, as before.
    targets.iter_mut().for_each(|target| target.history = None);
    assert!(Targets::Served(targets).movable(OPENCODE));
}

/// A start refused because the page was out of date reads the list again;
/// any other refusal doesn't.
#[test]
fn a_refusal_that_makes_the_list_out_of_date_reads_it_again() {
    for (code, again) in [
        ("switch_notice_required", true),
        ("sealed_history_parts_unreadable", true),
        ("switch_in_progress", false),
        ("model_not_served", false),
    ] {
        let mut read = TargetsRead::default();
        assert!(read.start());
        read.finish(Ok(served("targets-sealed-again.json")));
        read.outdated(&StartFailure::Other(Failure::Refused(code.into())));
        assert_eq!(read.due(), again, "{code}");
        assert!(matches!(read.targets(), Targets::Served(_)), "{code}");
    }
}

#[test]
fn its_steps_have_their_own_words_and_the_first_counts_messages() {
    let words = |name: &str| -> Vec<String> {
        step_lines(&record(name), "Ada", NOW, Zone::Utc)
            .into_iter()
            .map(|line| line.words)
            .collect()
    };
    assert_eq!(
        words("status-seal-running.json"),
        [
            "Preparing older messages",
            "Pausing Ada",
            "Summarizing its history",
            "Collecting the current messages",
            "Bringing its history into Claude Code",
            "Checking its memory can move",
            "Moving its memory",
            "Setting up the new chat",
            "Starting on Claude Code",
            "Closing the old chat",
        ]
    );
    assert!(
        !words("status-sealed-export-without-summary.json")
            .contains(&"Summarizing its history".to_owned())
    );

    let preparing = record("status-seal-running.json");
    let first = &step_lines(&preparing, "Ada", NOW, Zone::Utc)[0];
    assert_eq!(first.mark, Mark::Running);
    assert_eq!(first.note.as_deref(), Some("41,000 of 64,000"));
    assert_eq!(
        first.bar,
        Some(Figures {
            done: 41_000,
            total: 64_000
        })
    );
    assert_eq!(
        chat_line(&preparing, "Ada", NOW, Zone::Utc).unwrap().words,
        "Moving to Claude Code: Preparing older messages \u{b7} 41,000 of 64,000"
    );
    // Once it is done it counts nothing any more.
    let held = &step_lines(&record("status-sealed-hold.json"), "Ada", NOW, Zone::Utc)[0];
    assert_eq!(
        (held.mark, held.note.as_deref(), held.bar),
        (Mark::Done, None, None)
    );
    let closing = step_lines(&record("status-leave.json"), "Ada", NOW, Zone::Utc);
    assert_eq!(closing.last().unwrap().mark, Mark::Running);
    for name in [
        "status-seal-pending.json",
        "status-seal-cancelled.json",
        "status-sealed-done.json",
    ] {
        assert!(
            words(name).iter().all(|words| words != "One more step"),
            "{name}"
        );
    }
}

/// Which part of CortexKit refused a step stands in Agent Coordination's own
/// sentence, before the point of no return and after it. The part's own words
/// are technical and only logged.
#[test]
fn a_move_that_a_part_of_cortexkit_refused_names_it() {
    let names = Names::new();
    let presses = Presses::default();
    let undone = record("status-aborted-step-refused.json");
    assert_eq!(
        row(Some(&undone), &presses, &names).shown(),
        Shown::Stopped {
            title: "OpenCode 2 \u{b7} Claude".into(),
            first: "Third-Party Harnesses refused a step of the move, so nothing moved. \
                    The Fonso goes on where it was."
                .into(),
            second: None,
        }
    );
    let stuck = record("status-stuck-step-refused.json");
    let detail = stuck.stopped.as_ref().unwrap().detail.as_ref().unwrap();
    assert_eq!(
        detail.message.as_deref(),
        Some("the old chat has newer messages")
    );
    let Shown::Moving { alert, action, .. } = row(Some(&stuck), &presses, &names).shown() else {
        panic!("a stuck move shows its steps")
    };
    assert_eq!(
        alert.as_deref(),
        Some(
            "Magic Context refused a step of the move, so the move couldn't finish. \
             Clio is paused until it does."
        )
    );
    assert_eq!(action, Some(Action::TryAgain));

    // A sentence without a part of CortexKit behind it isn't shown.
    let mut other = stuck.clone();
    other.stopped.as_mut().unwrap().detail = None;
    let Shown::Moving { alert, .. } = row(Some(&other), &presses, &names).shown() else {
        panic!("a stuck move shows its steps")
    };
    assert_eq!(
        alert.as_deref(),
        Some("The move didn\u{2019}t finish. Clio is paused until it does.")
    );
}
