//! Pictures of the update dialog and of what the window says while an
//! update runs, played from the hand-written drafts in
//! `fixtures/ck-upgrade-draft/`. Nothing here starts `ck`.

#[cfg(not(any(feature = "tooling", test)))]
pub(crate) const SCENES: &[crate::Scene] = &[];

#[cfg(any(feature = "tooling", test))]
pub(crate) use played::*;

#[cfg(any(feature = "tooling", test))]
mod played {
    use std::sync::OnceLock;

    use alfonso_core::wire::Link;
    use alfonso_core::wire::reconnect::outage::Stage;
    use serde_json::{Value, json};
    use subc_client_rs::ConnectionState;

    use crate::source::setup::Recording;
    use crate::source::update::Script;
    use crate::state::App;

    pub(crate) const PLAN: &str =
        include_str!("../../../fixtures/ck-upgrade-draft/draft-dry-run.json");
    pub(crate) const RUN: &str = include_str!("../../../fixtures/ck-upgrade-draft/draft-run.jsonl");
    pub(crate) const APP_NEEDS_NEWER_SYSTEM_RUN: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/updated-app-needs-newer-system.jsonl");
    /// The recorded plan and runs of an update that leaves a part as it is,
    /// because settings approval is on and nobody approved its new file.
    pub(crate) const PART_WAITS: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/review-needs-approval.json");
    pub(crate) const PART_WAITED_RUN: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/updated-one-needs-approval.jsonl");
    pub(crate) const ALL_WAITED_RUN: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/needs-approval.jsonl");
    /// Recorded plan and runs of service 0.25.40: an in-place handover, a
    /// module that still doesn't run, and settings protection turned on.
    pub(crate) const IN_PLACE_PLAN: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/review-in-place.json");
    pub(crate) const NOT_RUNNING_RUN: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/updated-one-not-running.jsonl");
    pub(crate) const PROTECTION_ON_RUN: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/updated-protection-on.jsonl");
    /// The digest the draft plan names.
    pub(crate) const DIGEST: &str =
        "7d1f0c5e9a3b48c2be6f1a0d94e75c3862fb1d0ea7c94b53d8e2f60a1b7c9d34";
    pub(crate) const RUN_ID: &str = "20261222T160000Z-4f9a";
    /// The draft run's lines up to Alfonso's own download at half, and up to
    /// the stage that restarts CortexKit.
    const DOWNLOADING: usize = 16;
    pub(crate) const RESTARTING: usize = 21;

    /// The draft plan with `change` made to it.
    pub(crate) fn plan(change: impl FnOnce(&mut Value)) -> String {
        let mut plan: Value = serde_json::from_str(PLAN).unwrap();
        change(&mut plan);
        plan.to_string()
    }

    /// The recorded plan with nothing in it but the part that waits.
    pub(crate) fn only_waits() -> String {
        let mut plan: Value = serde_json::from_str(PART_WAITS).unwrap();
        let waits = plan["plan"]["parts"][1].take();
        plan["plan"]["parts"] = json!([waits]);
        plan.to_string()
    }

    fn no_room(plan: &mut Value) {
        plan["plan"]["backup"] = json!({
            "bytes": 2_147_483_648_u64,
            "free_bytes": 912_680_550_u64,
            "possible": false,
            "reason": "There isn’t enough room for a backup: it needs 2.1 GB and 0.9 GB is free. Without a backup you can’t go back.",
        });
    }

    /// The plan a newer list gives.
    pub(crate) fn newer() -> String {
        plan(|plan| {
            plan["plan"]["digest"] = "a".repeat(64).into();
            plan["plan"]["parts"][1]["version"] = "0.50.1".into();
        })
    }

    /// The draft run's first `lines` lines and then `more`, numbered on.
    fn cut(lines: usize, more: &[Value]) -> String {
        RUN.lines()
            .take(lines)
            .map(str::to_owned)
            .chain(more.iter().enumerate().map(|(at, line)| {
                let mut line = line.clone();
                line["schema"] = "ck.setup.event/v1".into();
                line["seq"] = (lines + at + 1).into();
                line.to_string()
            }))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn end(code: i32, result: &str) -> Value {
        json!({"type": "end", "exit_code": code,
               "upgrade": {"result": result, "app": null, "undo": null}})
    }

    /// A stream made once for the whole process, as a recording's is.
    macro_rules! stream {
        ($(#[$doc:meta])* $name:ident, $lines:expr) => {
            $(#[$doc])*
            pub(crate) fn $name() -> &'static str {
                static LINES: OnceLock<String> = OnceLock::new();
                LINES.get_or_init(|| $lines)
            }
        };
    }

    stream!(
        /// The list moved on between the plan and the press.
        stale,
        cut(
            1,
            &[
                json!({"type": "error", "code": "plan_stale", "retry": true,
                       "sentence": "The list of versions has changed."}),
                end(2, "nothing_changed"),
            ]
        )
    );
    stream!(
        stoppable,
        cut(
            DOWNLOADING,
            &[
                json!({"type":"phase", "phase":"download", "text":"Downloading 4 parts.", "can_stop":true}),
                json!({"type":"phase", "phase":"install", "text":"Installing 4 parts.", "can_stop":false}),
            ]
        )
    );
    pub(crate) const CAN_STOP_AT: usize = DOWNLOADING + 1;

    stream!(
        stopped,
        cut(
            DOWNLOADING,
            &[
                json!({"type":"phase", "phase":"download", "text":"Downloading 4 parts.", "can_stop":true}),
                json!({"type":"end", "exit_code":0, "upgrade":{
                    "result":"stopped", "sentence":"The update was stopped. Nothing was changed.",
                    "app":null, "undo":null
                }})
            ]
        )
    );

    stream!(
        /// Only Alfonso's new version can't run on this computer and nothing else changes.
        app_needs_newer_system_nothing,
        cut(
            2,
            &[
                json!({"type": "notice", "text": "Alfonso 0.2.0 needs a newer Linux than this one (glibc 2.38 or newer, this computer has 2.35), so the Alfonso you have stays installed."}),
                json!({"type": "nothing_changed", "reason": "app_needs_newer_system"}),
                end(0, "nothing_changed"),
            ]
        )
    );
    stream!(
        partly,
        cut(
            24,
            &[
                json!({"type": "part", "component": "claustrum", "state": "failed",
                       "text": "couldn’t be updated; version 0.6.0 runs again"}),
                json!({"type": "part", "component": "alfonso-desktop", "state": "done",
                       "text": "ready; installed as soon as you close Alfonso"}),
                end(1, "partly"),
            ]
        )
    );
    stream!(
        not_approved,
        cut(
            4,
            &[
                json!({"type": "nothing_changed", "reason": "not_approved"}),
                end(0, "nothing_changed"),
            ]
        )
    );
    stream!(
        current,
        cut(
            1,
            &[
                json!({"type": "nothing_changed", "reason": "up_to_date"}),
                end(0, "nothing_changed"),
            ]
        )
    );
    stream!(
        failed,
        cut(
            19,
            &[
                json!({"type": "error", "code": "install_failed", "retry": true,
                       "sentence": "CortexKit couldn’t install the update. Everything runs as it did before."}),
                end(1, "failed"),
            ]
        )
    );
    stream!(
        /// Long words in every place a name or a sentence goes.
        long,
        RUN.lines()
            .take(DOWNLOADING)
            .map(|line| {
                let mut event: Value = serde_json::from_str(line).unwrap();
                match event["type"].as_str() {
                    Some("plan") => long_parts(&mut event["parts"]),
                    Some("part" | "phase") => {
                        event["text"] = "downloading a very long phrase ".repeat(6).into();
                    }
                    _ => {}
                }
                event.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    );

    /// An update of every part, more than the list has room for.
    pub(crate) fn many() -> String {
        plan(|answer| {
            let parts = answer["plan"]["parts"].as_array_mut().unwrap();
            let alfonso = parts.pop().unwrap();
            let another = parts[1].clone();
            for name in [
                "Agent Coordination",
                "Model Runner",
                "Chat Views",
                "Approvals",
                "Connected Devices",
                "Automations",
                "AI Model Routing",
                "Model Catalog",
                "Spending Tracker",
                "Usage Limits",
                "Voice and Media",
                "Backup and Restore",
                "Service Connections",
                "Third-Party Harnesses",
                "Local AI Engine",
            ] {
                let mut part = another.clone();
                part["name"] = name.into();
                parts.push(part);
            }
            parts.push(alfonso);
        })
    }

    fn long_parts(parts: &mut Value) {
        for part in parts.as_array_mut().unwrap() {
            part["name"] = "AVeryLongPartNameWithoutSpaces".repeat(3).into();
            part["version"] = "0.17.10-averylongprerelease".repeat(3).into();
        }
    }

    /// Settings' Updates page with `script` in place of `ck`.
    fn behind(s: &mut App, answers: &[String]) {
        crate::panes::settings::live_updates_scene(s);
        link(s);
        s.update_run.script = Some(Script::answering(answers.iter().cloned()));
    }

    fn take(s: &mut App) {
        let run = s.run();
        s.update_run.take(&mut s.data, None, run);
    }

    /// The dialog on its first page, with `answer` as the plan; none while
    /// `ck` still reads it.
    pub(crate) fn review(s: &mut App, answer: Option<String>) {
        behind(s, &answer.into_iter().collect::<Vec<_>>());
        super::super::show(s, s.windows.first_id());
        take(s);
    }

    /// The draft plan's update, begun without the dialog, with the first
    /// `lines` lines of `stdout`. `more`
    /// is what `ck` answers after the plan.
    pub(crate) fn run(
        s: &mut App,
        stdout: &'static str,
        lines: usize,
        exit: Option<i32>,
        more: &[String],
    ) {
        let answers: Vec<_> = std::iter::once(PLAN.to_owned())
            .chain(more.iter().cloned())
            .collect();
        behind(s, &answers);
        let run = s.run();
        s.update_run.read_plan(&mut s.data, None, run, None);
        take(s);
        s.update_run
            .script
            .as_mut()
            .unwrap()
            .runs
            .push_back(Recording::Stream {
                stdout,
                lines,
                exit,
            });
        let started = s
            .update_run
            .start(&mut s.data, None, run, (DIGEST, true), None);
        assert!(started, "the draft plan starts");
    }

    fn running(s: &mut App, stdout: &'static str, lines: usize) {
        run(s, stdout, lines, None, &[]);
        super::super::show(s, s.windows.first_id());
    }

    fn ended(s: &mut App, stdout: &'static str) {
        run(s, stdout, usize::MAX, Some(0), &[]);
        super::super::show_over(s, s.windows.first_id());
    }

    pub(crate) fn updated_with_leftover(s: &mut App, result: &str, setup: bool) {
        let value: Value = serde_json::from_str(&many()).unwrap();
        let count = if setup { 3 } else { 10 };
        let mut parts = value["plan"]["parts"].as_array().unwrap()[..count].to_vec();
        for (i, part) in parts.iter_mut().enumerate() {
            part["component"] = format!("part-{i}").into();
            part["module_id"] = format!("part-{i}").into();
        }
        let mut lines = vec![json!({"type":"plan", "total_download_bytes":0, "parts":parts})];
        lines.extend((0..count).map(|i| {
            json!({
                "type":"part", "component":format!("part-{i}"), "state":"done", "text":""
            })
        }));
        let sentence = if setup {
            "The extension for your own Chrome couldn’t be checked or was changed by hand; run ck setup cerebellum."
        } else {
            "The extension for your own Chrome isn’t up to date yet."
        };
        let mut left = json!({
            "code":"chrome_extension", "module_id":"cerebellum",
            "name":"Browser and Computer Use", "sentence":sentence,
            "fix":if setup { "setup" } else { "upgrade" }
        });
        if setup {
            left["part"] = "cerebellum".into();
        }
        lines.push(json!({"type":"notice", "text":sentence}));
        lines.push(json!({"type":"end", "exit_code":0, "upgrade":{
            "result":result, "still_to_do":[left]
        }}));
        let mut run = alfonso_core::panes::update::Run::started(DIGEST);
        for line in cut(1, &lines).lines() {
            run.apply(alfonso_core::setup::decode_line(line.as_bytes()));
        }
        crate::panes::settings::leftover_updates_scene(s);
        if let Some(source) = s.data.updates.as_mut()
            && let alfonso_core::panes::settings::updates::Section::Known(computer) =
                &mut source.facts.computer
        {
            computer.still_to_do = alfonso_core::panes::update::end_leftovers(&run).to_vec();
        }
        link(s);
        s.pick_theme(alfonso_core::appearance::Theme::Light);
        s.data.update.run = Some(run);
        super::super::show_over(s, s.windows.first_id());
    }

    /// The failed update's dialog after Show details found nothing on this
    /// computer to open the log with.
    fn show_details_failed(s: &mut App) {
        ended(s, failed());
        let log = s
            .data
            .update
            .run
            .as_ref()
            .and_then(|run| run.state.log_path())
            .unwrap_or("/example/state/cortexkit/setup/setup.log")
            .to_owned();
        let window = s.windows.first_id();
        if let Some(crate::dialog::Dialog::Update(opened)) = &mut *s.windows.get_mut(window).dialog
        {
            opened
                .open_failure
                .set_for_scene(crate::ui::open_failure::Failure::for_error(
                    crate::ui::open_failure::Action::OpenFile,
                    &alfonso_open_with::Error::NoApplication,
                    std::path::Path::new(&log),
                ));
        }
    }

    fn link(s: &mut App) {
        s.model.source = alfonso_core::model::Source::Live;
        *s.connection_scene = true;
        *s.data.link = Link::Connected {
            modules: 27,
            ready: 27,
        };
    }

    /// The link as an update's restart leaves it.
    fn drop_link(s: &mut App) {
        link(s);
        s.data.health.connection_changed(ConnectionState::Dropped);
        *s.outage = crate::module_health::no_link::Absence::fixed(Stage::Said);
    }

    fn unseen(s: &mut App) {
        run(s, RUN, RESTARTING, Some(0), &["{}".into()]);
        super::super::show_over(s, s.windows.first_id());
    }

    pub(crate) const SCENES: &[crate::Scene] = &[
        ("update-reading", |s| review(s, None)),
        ("update-review", |s| review(s, Some(PLAN.into()))),
        ("update-review-many", |s| review(s, Some(many()))),
        ("update-review-no-room", |s| {
            review(s, Some(plan(no_room)));
        }),
        ("update-review-newer", |s| {
            run(s, stale(), usize::MAX, Some(2), &[newer()]);
            take(s);
            super::super::show_over(s, s.windows.first_id());
        }),
        ("update-review-long", |s| {
            review(
                s,
                Some(plan(|answer| long_parts(&mut answer["plan"]["parts"]))),
            );
        }),
        ("update-cant-plan", |s| {
            review(
                s,
                Some(plan(|answer| {
                    answer["plan"] = Value::Null;
                    answer["error"] = json!({
                        "code": "index_unreachable",
                        "sentence": "The list of versions couldn’t be read. Check the network and try again.",
                    });
                })),
            );
        }),
        ("update-too-old", |s| {
            review(
                s,
                Some(plan(|answer| {
                    answer.as_object_mut().unwrap().remove("plan");
                })),
            );
        }),
        ("update-prompt", |s| running(s, RUN, 3)),
        ("update-downloading", |s| running(s, RUN, DOWNLOADING)),
        ("update-downloading-can-stop", |s| {
            running(s, stoppable(), CAN_STOP_AT)
        }),
        ("update-stopping", |s| {
            running(s, stoppable(), CAN_STOP_AT);
            // Show the pending state without simulating a press or a write.
            assert!(s.data.update.run.as_mut().unwrap().request_stop(RUN_ID));
        }),
        ("update-stopped", |s| ended(s, stopped())),
        ("update-restarting", |s| {
            running(s, RUN, RESTARTING);
            drop_link(s);
        }),
        ("update-running-long", |s| running(s, long(), DOWNLOADING)),
        ("update-updated", |s| ended(s, RUN)),
        ("update-updated-open-setup", |s| {
            updated_with_leftover(s, "updated", true)
        }),
        ("update-updated-with-leftover", |s| {
            updated_with_leftover(s, "updated", false)
        }),
        ("update-partly", |s| ended(s, partly())),
        ("update-nothing-changed", |s| ended(s, not_approved())),
        ("update-current", |s| ended(s, current())),
        ("update-app-needs-newer-system", |s| {
            ended(s, APP_NEEDS_NEWER_SYSTEM_RUN)
        }),
        ("update-app-needs-newer-system-nothing", |s| {
            ended(s, app_needs_newer_system_nothing())
        }),
        ("update-review-part-stays", |s| {
            review(s, Some(PART_WAITS.into()))
        }),
        ("update-review-all-stay", |s| review(s, Some(only_waits()))),
        ("update-updated-part-stays", |s| ended(s, PART_WAITED_RUN)),
        ("update-nothing-part-stays", |s| ended(s, ALL_WAITED_RUN)),
        ("update-review-in-place", |s| {
            review(s, Some(IN_PLACE_PLAN.into()))
        }),
        ("update-updated-not-running", |s| ended(s, NOT_RUNNING_RUN)),
        ("update-protection-on", |s| ended(s, PROTECTION_ON_RUN)),
        ("update-failed", |s| ended(s, failed())),
        ("update-show-details-failed", show_details_failed),
        ("update-unseen", unseen),
        ("settings-updates-running", |s| run(s, RUN, 20, None, &[])),
        ("settings-updates-failed", |s| {
            run(s, failed(), usize::MAX, Some(1), &[])
        }),
        ("settings-updates-partly", |s| {
            run(s, partly(), usize::MAX, Some(1), &[])
        }),
        ("settings-updates-unseen", |s| {
            run(s, RUN, RESTARTING, Some(0), &["{}".into()])
        }),
        ("update-outside-restarting", |s| {
            run(s, RUN, RESTARTING, None, &[]);
            s.show_view_keyed("Fleet");
            drop_link(s);
        }),
        ("no-link-restarting", |s| {
            run(s, RUN, RESTARTING, None, &[]);
            s.show_view_keyed("Fleet");
            crate::module_health::scenes::unavailable(s);
        }),
    ];
}
