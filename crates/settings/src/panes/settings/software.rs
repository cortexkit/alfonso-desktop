//! This computer's section of Updates. A component can have both an update
//! and parts the update leaves alone. Neither row supersedes the other.

use subc_control::UpdatesStatus;

use super::updates::{
    ALFONSO, ALFONSO_NAME, Computer, Finish, Notes, Pending, Ready, Section, Skipped,
};
use crate::{
    app_update::{APP_NEEDS_NEWER_SYSTEM, Placement, needs_newer_system_sentence},
    module_names,
    wire::updates::Reading,
};

fn name(id: &str, supplied: &str) -> String {
    match id {
        "core" => "CortexKit",
        ALFONSO => ALFONSO_NAME,
        _ => module_names::plain(id).unwrap_or(supplied),
    }
    .to_owned()
}

fn reason(code: &str, partial: bool) -> &'static str {
    match (code, partial) {
        ("version_unknown", true) => {
            "Some parts will stay as they are because their versions are unknown."
        }
        ("version_unknown", false) => "The installed version is unknown.",
        ("declared_unavailable", _) => "No release is available for this computer.",
        ("target_refused", true) => "CortexKit can’t update some parts on this computer.",
        ("target_refused", false) => "CortexKit can’t update this program on this computer.",
        (_, true) => "Some parts will stay as they are.",
        (_, false) => "This program was skipped.",
    }
}

/// What kept a check from finding anything out, and what helps. The words are
/// those that `ck` says for the same code when somebody asks it for an update.
/// The reason's own message is the technical cause, so it isn't shown. None
/// for a code that says nothing a person can use.
fn failure(code: &str) -> Option<&'static str> {
    Some(match code {
        "offline" => {
            "The list of updates couldn’t be downloaded. Check the network connection, then check again."
        }
        "index_stale" => "The list of updates is out of date. Check again later.",
        "signature_invalid" | "index_invalid" | "key_list_refresh_failed" => {
            "The list of updates couldn’t be verified. Nothing was changed. Check again later."
        }
        "release_incomplete" => {
            "An update hasn’t been published for this system yet. Check again later."
        }
        "unsupported_platform" => "Updates aren’t available for this system.",
        "macos_too_old" => "This Mac’s macOS is older than CortexKit’s updates need.",
        "busy" => "Another update or setup is changing this computer. Check again when it’s done.",
        "check_timeout" => "The check for updates took too long. Check again.",
        "ck_missing" => {
            "CortexKit’s ck program is missing on this computer, so nothing can be updated. Set up CortexKit again."
        }
        "discovery_failed" => "The records of this computer’s installation couldn’t be read.",
        "check_refused" => {
            "No safe update could be planned for this installation. Run ck upgrade in a terminal to see why."
        }
        _ => return None,
    })
}

impl From<Reading<'_>> for Section<Computer> {
    fn from(reading: Reading<'_>) -> Self {
        let report = match reading {
            Reading::Checking => return Self::Checking,
            Reading::Unavailable => return Self::Unavailable,
            Reading::Failed(reason) => {
                return failure(&reason.code).map_or(Self::Unavailable, Self::Failed);
            }
            Reading::CutOff(helps) => return Self::CutOff(helps.into()),
            Reading::Checked(report) => report,
        };
        // The two members say the same thing. A report where they disagree
        // must not read as a current installation, nor offer a restart into
        // a version it doesn't plainly say waits.
        let restart = match report
            .app
            .as_ref()
            .map(|app| (app.restart_needed, &app.staged))
        {
            Some((false, None)) => None,
            Some((true, Some(staged))) => Some(Ready {
                name: ALFONSO_NAME.into(),
                version: staged.version.clone(),
            }),
            _ => return Self::Unavailable,
        };
        let pending = report
            .updates
            .iter()
            .map(|row| Pending {
                id: row.id.clone(),
                name: name(&row.id, &row.name),
                from: row.from.clone(),
                to: row.to.clone(),
                finish: match row.finish.as_str() {
                    "service_restart" => Finish::ServiceRestarts,
                    "app_restart" => Finish::RestartAlfonso,
                    "module_restart" => Finish::ModuleRestarts,
                    _ => Finish::Unknown,
                },
                // A version pair alone doesn't tell us release notes exist.
                notes: row.notes_url.as_deref().and_then(Notes::from_url),
            })
            .collect();
        let held = report.held.iter().map(|row| {
            let fallback = reason(
                &row.code,
                report.updates.iter().any(|update| update.id == row.id),
            );
            let text = if row.code == APP_NEEDS_NEWER_SYSTEM {
                // The held row itself has no sentence; the placement result on
                // the same report carries the service's sentence for the person.
                report
                    .extra
                    .get("app_placement")
                    .and_then(needs_newer_system_sentence)
                    .unwrap_or_else(|| fallback.into())
            } else {
                fallback.into()
            };
            Skipped {
                name: name(&row.id, &row.name),
                reason: text,
            }
        });
        let unmanaged = report.unmanaged.iter().map(|row| Skipped {
            name: name(&row.id, &row.name),
            reason: "CortexKit setup does not manage this copy.".into(),
        });
        Self::Known(Computer {
            failed: None,
            by_hand: false,
            restart,
            pending,
            skipped: held.chain(unmanaged).collect(),
        })
    }
}

/// This computer's section from the service's whole status: its report,
/// and how the last installation of Alfonso's own version ended.
pub fn section(status: &UpdatesStatus) -> Section<Computer> {
    let reading = Reading::from(status);
    let installed = match &reading {
        Reading::Checked(report) => report.app.as_ref().and_then(|app| app.installed.as_deref()),
        _ => None,
    };
    match Section::from(reading) {
        Section::Known(computer) => {
            Section::Known(computer.with_placement(Placement::of(status), installed))
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::super::updates::{Action, CUT_OFF, FINISH_UPDATE, Updates};
    use super::*;
    use serde_json::json;
    use subc_control::{UpgradeCheckReport, UpgradeCheckStagedApp};

    fn read(report: UpgradeCheckReport) -> Computer {
        let status = UpdatesStatus::new(Some(report), false);
        let Section::Known(computer) = Section::<Computer>::from(Reading::from(&status)) else {
            panic!("a verified report must reach the software section");
        };
        computer
    }

    #[test]
    fn the_partial_vault_update_keeps_both_rows() {
        let report = serde_json::from_slice(fixture_bytes!("updates-v1/ck-held.json")).unwrap();
        let computer = read(report);
        assert_eq!(computer.pending.len(), 1);
        let update = &computer.pending[0];
        assert_eq!(update.name, "Credential Vault");
        assert_eq!(update.finish, Finish::ModuleRestarts);
        assert!(update.notes.is_none());
        assert_eq!(computer.skipped.len(), 2);
        assert_eq!(computer.skipped[0].name, "Automations");
        assert_eq!(
            computer.skipped[0].reason,
            "The installed version is unknown."
        );
        assert_eq!(computer.skipped[1].name, update.name);
        assert_eq!(
            computer.skipped[1].reason,
            "Some parts will stay as they are because their versions are unknown."
        );
    }

    #[test]
    fn a_service_restart_and_an_unmanaged_copy_do_not_become_module_updates() {
        let report = serde_json::from_slice(fixture_bytes!("updates-v1/ck-mixed.json")).unwrap();
        let computer = read(report);
        assert_eq!(computer.pending.len(), 2);
        assert_eq!(computer.pending[0].name, "Agent Foundational Toolkit");
        assert_eq!(computer.pending[0].finish, Finish::ModuleRestarts);
        assert_eq!(computer.pending[1].name, "CortexKit");
        assert_eq!(computer.pending[1].finish, Finish::ServiceRestarts);
        assert_eq!(
            computer.pending[0].notes.as_ref().unwrap().url(),
            "https://github.com/cortexkit/aft/releases/tag/aft-v2.0.0"
        );
        assert!(computer.pending[1].notes.is_none());
        assert_eq!(computer.skipped.len(), 1);
        assert_eq!(computer.skipped[0].name, "Model Catalog");
        assert_eq!(
            computer.skipped[0].reason,
            "CortexKit setup does not manage this copy."
        );
    }

    #[test]
    fn unknown_future_reasons_never_claim_a_restart_or_expose_raw_codes() {
        let mut report: UpgradeCheckReport =
            serde_json::from_slice(fixture_bytes!("updates-v1/ck-held.json")).unwrap();
        report.updates[0].finish = "new_finish".into();
        report.held[0].code = "new_code".into();
        report.held[1].code = "target_refused".into();
        let computer = read(report);
        assert_eq!(computer.pending[0].finish, Finish::Unknown);
        assert_eq!(computer.skipped[0].reason, "This program was skipped.");
        assert_eq!(
            computer.skipped[1].reason,
            "CortexKit can’t update some parts on this computer."
        );
    }

    #[test]
    fn only_a_release_link_in_the_checked_report_offers_notes() {
        use super::super::updates::Updates;
        let report: UpgradeCheckReport =
            serde_json::from_slice(fixture_bytes!("updates-v1/ck-held.json")).unwrap();
        let offered = |candidate: Option<&str>| {
            let mut copy = report.clone();
            copy.updates[0].notes_url = candidate.map(str::to_owned);
            Updates {
                checked_at: None,
                computer: Section::Known(read(copy)),
                catalog: Section::Unavailable,
            }
            .computer()
            .rows[0]
                .action
                .is_some()
        };
        assert!(offered(Some(
            "https://github.com/cortexkit/example_2.1-a/releases/tag/v2.0.0-rc_1+build"
        )));
        assert!(!offered(None));
        for invalid in [
            "",
            "https://example.org/version",
            "https://github.com/cortexkit/example/releases/tag/",
            "https://github.com/cortexkit//releases/tag/v1",
            "https://github.com/cortexkit/../releases/tag/v1",
            "https://github.com/cortexkit/example/releases/tag/.",
            "https://github.com/cortexkit/example/releases/tag/v1\n",
            "https://github.com/cortexkit/example/releases/tag/v1/more",
            "https://github.com/cortexkit/example/releases/tag/v1?q",
            "https://github.com/cortexkit/example/releases/tag/v1#here",
            "https://github.com/cortexkit/example/releases/tag/%20",
            "https://github.com/cortexkit/example+b/releases/tag/v1",
            "https://github.com:443/cortexkit/example/releases/tag/v1",
            "https://user@github.com/cortexkit/example/releases/tag/v1",
            "https://www.github.com/cortexkit/example/releases/tag/v1",
            "http://github.com/cortexkit/example/releases/tag/v1",
            "https://github.com/other/a/releases/tag/v1",
        ] {
            assert!(!offered(Some(invalid)), "{invalid:?}");
        }
    }

    #[test]
    fn no_previous_version_means_no_comparison_or_invented_release() {
        use super::super::updates::{Action, Updates};
        let mut report: UpgradeCheckReport =
            serde_json::from_slice(fixture_bytes!("updates-v1/ck-held.json")).unwrap();
        report.updates[0].from = None;
        let link = "https://github.com/cortexkit/claustrum/releases/tag/build-405+vault";
        report.updates[0].notes_url = Some(link.into());
        let page = Updates {
            checked_at: None,
            computer: Section::Known(read(report)),
            catalog: Section::Unavailable,
        };
        let section = page.computer();
        assert_eq!(section.rows.len(), 1);
        let row = &section.rows[0];
        assert_eq!(row.detail, "2.0.0  ·  This module will restart.");
        assert!(
            matches!(&row.action, Some((_, Action::ReleaseNotes { id, from: None, to, notes })) if id == "claustrum" && to == "2.0.0" && notes.url() == link)
        );
    }

    /// The recorded failures: the page says why, and a later failure for
    /// another reason takes the place of the first. What a good check found
    /// stays through both.
    #[test]
    fn a_check_that_failed_says_why() {
        let page = |bytes: &[u8]| {
            let report = serde_json::from_slice(bytes).unwrap();
            section(&UpdatesStatus::new(Some(report), false))
        };
        let stale = page(fixture_bytes!("updates-v1/ck-index-stale.json"));
        let refused = page(fixture_bytes!("updates-v1/ck-ownership-refused.json"));
        let words = |computer: &Section<Computer>| {
            Updates {
                checked_at: None,
                computer: computer.clone(),
                catalog: Section::Unavailable,
            }
            .computer()
            .rows[0]
                .detail
                .clone()
        };
        assert_eq!(
            words(&stale),
            "The list of updates is out of date. Check again later."
        );
        assert!(words(&refused).ends_with("Run ck upgrade in a terminal to see why."));
        let mut held = Section::Unavailable;
        assert!(held.take(stale.clone()) && held.take(refused.clone()));
        assert_eq!(held, refused);
        assert!(!held.take(Section::Unavailable));
        let mut known = page(fixture_bytes!("updates-v1/ck-mixed.json"));
        assert!(!known.take(stale));
        // The service's own attempt can fail in ways that say nothing useful.
        assert_eq!(failure("check_unreadable"), None);
    }

    fn staged(version: &str) -> Option<UpgradeCheckStagedApp> {
        Some(UpgradeCheckStagedApp {
            version: version.into(),
            sha256: "ab".into(),
            verified_at_ms: 1,
            extra: Default::default(),
        })
    }

    #[test]
    fn a_waiting_version_offers_the_restart_only_when_the_report_says_it_twice() {
        use super::super::updates::{Action, RESTART, Updates};
        let current: UpgradeCheckReport =
            serde_json::from_slice(fixture_bytes!("updates-v1/ck-current.json")).unwrap();
        for (needed, waits) in [(true, false), (false, true)] {
            let mut report = current.clone();
            let app = report.app.as_mut().unwrap();
            app.restart_needed = needed;
            app.staged = waits.then(|| staged("1.2.4")).flatten();
            assert_eq!(
                section(&UpdatesStatus::new(Some(report), false)),
                Section::Unavailable
            );
        }
        let mut report = current;
        let app = report.app.as_mut().unwrap();
        app.restart_needed = true;
        app.staged = staged("1.2.4");
        let page = Updates {
            checked_at: None,
            computer: section(&UpdatesStatus::new(Some(report), false)),
            catalog: Section::Unavailable,
        };
        assert_eq!(page.restarts_into(), Some("1.2.4"));
        let shown = page.computer_report(false);
        assert_eq!(shown.rows.len(), 1);
        assert_eq!(
            shown.rows[0].title.as_deref(),
            Some("Alfonso 1.2.4 is ready")
        );
        assert_eq!(
            shown.rows[0].action,
            Some((RESTART, Action::RestartAlfonso))
        );
    }

    /// The recorded life of one new version: listed, waiting, failed and
    /// still waiting, and installed. The service repeats the report's own
    /// `app_placement` in its status.
    #[test]
    fn each_recorded_state_of_a_new_version_has_its_row() {
        use super::super::updates::Updates;
        let page = |bytes: &[u8]| {
            let report: UpgradeCheckReport = serde_json::from_slice(bytes).unwrap();
            let placement = report.extra.get("app_placement").cloned();
            let mut status = UpdatesStatus::new(Some(report), false);
            status.app_placement = placement;
            Updates {
                checked_at: None,
                computer: section(&status),
                catalog: Section::Unavailable,
            }
        };
        let title = |page: &Updates| page.computer_report(false).rows[0].title.clone().unwrap();

        let listed = page(fixture_bytes!("updates-v1/ck-app-update.json"));
        assert_eq!(title(&listed), ALFONSO_NAME);
        assert_eq!(listed.restarts_into(), None);
        let waits = page(fixture_bytes!("updates-v1/ck-app-waiting.json"));
        assert_eq!(title(&waits), "Alfonso 1.2.3 is ready");
        assert_eq!(waits.restarts_into(), Some("1.2.3"));
        let failed = page(fixture_bytes!("updates-v1/ck-app-place-failed.json"));
        assert_eq!(title(&failed), "Alfonso 1.2.3 couldn\u{2019}t be installed");
        assert_eq!(
            failed.restarts_into(),
            Some("1.2.3"),
            "it can be tried again"
        );
        assert!(failed.computer_report(false).rows[0].action.is_some());
        let placed = page(fixture_bytes!("updates-v1/ck-app-placed.json"));
        assert_eq!(placed.computer, Section::Known(Computer::default()));
    }

    /// `app_placement.reason` is made up here: it is added to a recorded
    /// report of a waiting version, because no recording has one yet.
    #[test]
    fn a_version_a_restart_would_not_place_offers_none() {
        use super::super::updates::{BY_HAND, RESTART_LATER, Updates};
        use crate::app_update::{placed_at_quit, waiting};
        for (reason, held) in [
            (json!(null), false),
            (json!("app_running"), false),
            (json!("busy"), false),
            (json!("placing"), false),
            (json!("app_state_unknown"), true),
            (json!("an_invented_reason"), true),
        ] {
            let mut status: UpdatesStatus =
                serde_json::from_slice(fixture_bytes!("updates-v1/daemon-app-waiting.json"))
                    .unwrap();
            status.app_placement.as_mut().unwrap()["reason"] = reason.clone();
            let page = Updates {
                checked_at: None,
                computer: section(&status),
                catalog: Section::Unavailable,
            };
            let rows = page.computer_report(false).rows;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].title.as_deref(), Some("Alfonso 1.2.3 is ready"));
            let line = if held { BY_HAND } else { RESTART_LATER };
            assert_eq!(rows[0].detail, line, "{reason}");
            assert_eq!(rows[0].action.is_some(), !held, "{reason}");
            assert_eq!(page.restarts_into().is_some(), !held, "{reason}");
            assert!(page.title_entry());
            assert_eq!(placed_at_quit(&status), Some((!held).then_some("1.2.3")));
            assert_eq!(waiting(&status), Some(Some("1.2.3")));
            // A reason about another version says nothing of this one.
            status.app_placement.as_mut().unwrap()["version"] = json!("1.2.2");
            assert_eq!(placed_at_quit(&status), Some(Some("1.2.3")));
        }
    }

    /// The failure comes through `app_placement`, on the report of an installation at 1.2.3.
    #[test]
    fn a_failed_installation_is_the_one_row_about_alfonso() {
        use super::super::updates::{Action, RESTART, Updates};
        let page = |waits: Option<&str>, listed: Option<&str>, failed: &str, state: &str| {
            let mut report: UpgradeCheckReport =
                serde_json::from_slice(fixture_bytes!("updates-v1/ck-mixed.json")).unwrap();
            let mut row = report.updates.pop().unwrap();
            report.updates.clear();
            if let Some(to) = listed {
                row.id = ALFONSO.into();
                row.to = to.into();
                report.updates.push(row);
            }
            let app = report.app.as_mut().unwrap();
            assert_eq!(app.installed.as_deref(), Some("1.2.3"));
            app.restart_needed = waits.is_some();
            app.staged = waits.and_then(staged);
            let mut status = UpdatesStatus::new(Some(report), false);
            status.app_placement = Some(json!({
                "version": failed, "sha256": "ab", "state": state, "at_ms": 1,
                "error": {"code": "place_failed", "message": "The disk is full."}
            }));
            Updates {
                checked_at: None,
                computer: section(&status),
                catalog: Section::Unavailable,
            }
        };
        let titles = |page: &Updates| -> Vec<_> {
            page.computer_report(false)
                .rows
                .into_iter()
                .map(|row| (row.title.unwrap_or_default(), row.action.is_some()))
                .collect()
        };
        let words = "Alfonso 1.2.4 couldn\u{2019}t be installed".to_owned();

        // It still waits, so the restart tries it again.
        let waits = page(Some("1.2.4"), None, "1.2.4", "failed");
        let rows = waits.computer_report(false).rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title.as_ref(), Some(&words));
        assert_eq!(
            rows[0].detail, "The version you have wasn\u{2019}t changed.",
            "never the technical cause"
        );
        assert_eq!(rows[0].action, Some((RESTART, Action::RestartAlfonso)));
        assert!(waits.title_entry());

        // It has to be downloaded again, or nothing offers it any more.
        for listed in [Some("1.2.4"), None] {
            let gone = page(None, listed, "1.2.4", "failed");
            assert_eq!(titles(&gone), [(words.clone(), false)]);
            assert!(gone.title_entry());
            assert_eq!(gone.restarts_into(), None);
        }

        // A later version took its place, or it is installed after all.
        assert_eq!(
            titles(&page(Some("1.2.5"), None, "1.2.4", "failed")),
            [("Alfonso 1.2.5 is ready".to_owned(), true)]
        );
        assert_eq!(
            titles(&page(None, Some("1.2.5"), "1.2.4", "failed"))[0].0,
            ALFONSO_NAME
        );
        for installed in ["1.2.3", "1.2.2"] {
            let over = page(None, None, installed, "failed");
            assert!(
                !titles(&over)
                    .iter()
                    .any(|(title, _)| title.contains("couldn"))
            );
            assert!(!over.title_entry());
        }
        assert_eq!(
            titles(&page(Some("1.2.4"), None, "1.2.4", "waiting")),
            [("Alfonso 1.2.4 is ready".to_owned(), true)]
        );
    }

    #[test]
    fn an_app_needing_a_newer_system_is_listed_with_the_services_sentence_and_nothing_to_press() {
        use super::super::updates::{SKIPPED, Updates};
        let placement_sample: serde_json::Value = serde_json::from_str(fixture!(
            "ck-app-place-v1/failed-app_needs_newer_system.json"
        ))
        .unwrap();
        let sentence = placement_sample["sentence"].as_str().unwrap();

        let page_for = |with_other_update: bool| {
            let mut report: UpgradeCheckReport =
                serde_json::from_slice(fixture_bytes!("updates-v1/ck-current.json")).unwrap();
            report.app.as_mut().unwrap().installed = Some("0.1.0".into());
            if with_other_update {
                let mut other: UpgradeCheckReport =
                    serde_json::from_slice(fixture_bytes!("updates-v1/ck-mixed.json")).unwrap();
                report.updates = std::mem::take(&mut other.updates);
            }
            report.held.push(subc_control::UpgradeCheckHeld {
                id: ALFONSO.into(),
                name: "Alfonso".into(),
                code: APP_NEEDS_NEWER_SYSTEM.into(),
                extra: Default::default(),
            });
            report.extra.insert(
                "app_placement".into(),
                json!({
                    "version": "0.2.0", "sha256": "ab", "state": "failed", "reason": null,
                    "at_ms": 5,
                    "error": {"code": APP_NEEDS_NEWER_SYSTEM, "message": sentence, "needs_glibc": "2.38"},
                }),
            );
            let mut status = UpdatesStatus::new(Some(report), false);
            status.app_placement = status
                .report
                .as_ref()
                .and_then(|r| r.extra.get("app_placement").cloned());
            Updates {
                checked_at: None,
                computer: section(&status),
                catalog: Section::Unavailable,
            }
        };

        // Only Alfonso's version is left as it is.
        let page = page_for(false);
        assert_eq!(page.restarts_into(), None);
        assert!(
            !page.title_entry(),
            "software left as it is alone stays out of the title bar"
        );
        assert_eq!(page.computer_report(false).foot, None);
        assert!(
            page.computer_report(false)
                .rows
                .iter()
                .all(|row| row.action.is_none())
        );
        let skipped = page.skipped().expect("skipped section");
        assert_eq!(skipped.heading, SKIPPED);
        assert_eq!(skipped.rows.len(), 1);
        assert_eq!(skipped.rows[0].title.as_deref(), Some(ALFONSO_NAME));
        assert_eq!(skipped.rows[0].detail, sentence);
        assert_eq!(skipped.rows[0].action, None);

        // Other modules still have updates: Alfonso is left out of them and
        // not repeated as a failed installation row on the card above.
        let with_updates = page_for(true);
        let left_out = with_updates.skipped().expect("not-included section");
        assert_eq!(left_out.heading, super::super::updates::NOT_INCLUDED);
        assert!(left_out.rows.iter().any(|row| {
            row.title.as_deref() == Some(ALFONSO_NAME)
                && row.detail == sentence
                && row.action.is_none()
        }));
        let main = with_updates.computer_report(true);
        assert!(main.rows.iter().all(|row| {
            row.title
                .as_deref()
                .is_none_or(|title| !title.contains("couldn"))
        }));
        assert!(
            !main
                .rows
                .iter()
                .any(|row| row.title.as_deref() == Some(ALFONSO_NAME))
        );
    }

    #[test]
    fn stale_and_incomplete_checks_are_not_current() {
        for bytes in [
            fixture_bytes!("updates-v1/ck-index-stale.json").as_slice(),
            fixture_bytes!("updates-v1/ck-ownership-refused.json").as_slice(),
        ] {
            let status = UpdatesStatus::new(Some(serde_json::from_slice(bytes).unwrap()), false);
            assert!(matches!(
                Section::<Computer>::from(Reading::from(&status)),
                Section::Failed(_)
            ));
        }
        assert_eq!(
            Section::<Computer>::from(Reading::Checking),
            Section::Checking
        );
        let report = serde_json::from_slice(fixture_bytes!("updates-v1/ck-current.json")).unwrap();
        assert_eq!(read(report), Computer::default());
    }

    /// A computer whose update was cut off says so and offers to finish it,
    /// also after it showed updates and while a later check can't be read.
    #[test]
    fn a_cut_off_update_says_so_and_offers_to_finish() {
        let status = UpdatesStatus::new(
            Some(
                serde_json::from_slice(fixture_bytes!(
                    "ck-upgrade-run-v1/check-recovery-needed.json"
                ))
                .unwrap(),
            ),
            false,
        );
        let mut computer = Section::Known(Computer::default());
        assert!(computer.take(Section::from(Reading::from(&status))));
        assert!(!computer.take(Section::Unavailable));
        let mut page = Updates {
            checked_at: None,
            computer,
            catalog: Section::Known(Vec::new()),
        };
        let shown = page.computer_report(true);
        assert_eq!(shown.rows.len(), 1);
        assert_eq!(shown.rows[0].title.as_deref(), Some(CUT_OFF));
        assert_eq!(
            shown.rows[0].detail,
            "The last update was cut off before it was finished. Start it again to finish it."
        );
        assert_eq!(
            shown.foot,
            Some((FINISH_UPDATE, Action::UpdateThisComputer))
        );
        assert!(page.title_entry());
        assert!(page.computer.take(Section::Known(Computer::default())));
        assert!(!page.title_entry());
    }
}
