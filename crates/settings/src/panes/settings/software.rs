//! This computer's section of Updates. A component can have both an update
//! and parts the update leaves alone. Neither row supersedes the other.

use subc_control::UpdatesStatus;

use super::updates::{
    ALFONSO, ALFONSO_NAME, Changelog, Changes, Computer, Finish, Notes, Own, Pending, Ready,
    Section, Skipped, Updates,
};
use crate::{
    app_update::{APP_NEEDS_NEWER_SYSTEM, Placement, needs_newer_system_sentence, waiting},
    module_names,
    setup::upgrade::still_to_do,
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

/// What the check found, independently of any downloaded version of Alfonso.
fn section(status: &UpdatesStatus) -> Section<Computer> {
    match Reading::from(status) {
        Reading::CutOff(helps) => Section::CutOff(helps.into()),
        // A report that contradicts itself about Alfonso cannot establish that
        // the installation is current. A failed check can omit Alfonso entirely.
        _ if status
            .report
            .as_ref()
            .is_some_and(|report| report.app.is_some())
            && waiting(status).is_none() =>
        {
            Section::Unavailable
        }
        Reading::Checking => Section::Checking,
        Reading::Unavailable => Section::Unavailable,
        Reading::Failed(reason) => {
            failure(&reason.code).map_or(Section::Unavailable, Section::Failed)
        }
        Reading::Checked(report) => Section::Known(checked(report)),
    }
}

fn checked(report: &subc_control::UpgradeCheckReport) -> Computer {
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
            // A bad changelog doesn't make the update itself unreadable.
            changes: match (row.extra.get("changelog"), row.extra.get("changelog_in")) {
                (Some(value), None) => {
                    Changelog::read(value, row.from.as_deref(), &row.to).map(Changes::Listed)
                }
                (None, Some(value)) if value.as_str() == Some("core") => {
                    Some(Changes::WithCortexKit)
                }
                _ => None,
            },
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
    Computer {
        pending,
        skipped: held.chain(unmanaged).collect(),
        still_to_do: still_to_do(report.extra.get("still_to_do")),
    }
}

/// Take what the service says about the check and the downloaded version.
pub fn take_status(facts: &mut Updates, status: &UpdatesStatus) -> bool {
    let checked = facts.computer.take(section(status));
    take_own(facts, status) || checked
}

/// Even when a check cannot replace the last known list, the service can
/// tell us what happened to the new version of Alfonso on this computer.
pub fn take_own(facts: &mut Updates, status: &UpdatesStatus) -> bool {
    let Some(waiting) = waiting(status) else {
        return false;
    };
    let installed = status
        .report
        .as_ref()
        .and_then(|report| report.app.as_ref())
        .and_then(|app| app.installed.as_ref())
        .or(facts.own.installed.as_ref());
    let listed = match &facts.computer {
        Section::Known(found) => found.pending.iter().find(|update| update.id == ALFONSO),
        _ => None,
    };
    let own = Own {
        installed: installed.cloned(),
        restart: waiting.map(|version| Ready {
            name: ALFONSO_NAME.into(),
            version: version.into(),
        }),
        ..Own::default()
    }
    .with_placement(Placement::of(status), listed);
    if facts.own == own {
        return false;
    }
    facts.own = own;
    true
}

#[cfg(test)]
mod tests {
    use super::super::updates::{Action, CUT_OFF, FINISH_UPDATE};
    use super::*;
    use serde_json::json;
    use subc_control::{UpgradeCheckReport, UpgradeCheckStagedApp};

    fn read(report: UpgradeCheckReport) -> Computer {
        let status = UpdatesStatus::new(Some(report), false);
        let Section::Known(computer) = section(&status) else {
            panic!("a verified report must reach the software section");
        };
        computer
    }

    fn projected(status: &UpdatesStatus) -> Updates {
        let mut page = Updates {
            checked_at: None,
            own: Own::default(),
            computer: Section::Checking,
            catalog: Section::Unavailable,
        };
        take_status(&mut page, status);
        page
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
                own: Own::default(),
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
            own: Own::default(),
            computer: Section::Known(read(report)),
            catalog: Section::Unavailable,
        };
        let section = page.computer();
        assert_eq!(section.rows.len(), 1);
        let row = &section.rows[0];
        assert_eq!(row.detail, "2.0.0");
        assert!(
            matches!(&row.action, Some((_, Action::ReleaseNotes { id, from: None, to, notes })) if id == "claustrum" && to == "2.0.0" && notes.url() == link)
        );
    }

    /// The service's own recording of a report that names what's new.
    #[test]
    fn a_recorded_report_shows_each_parts_changes() {
        let status = fixture_bytes!("updates-v1-0.25.69/daemon-changelogs.json");
        let shown = projected(&serde_json::from_slice(status).unwrap()).computer();
        let of = |id: &str| {
            let part = shown.pending.iter().find(|part| part.id == id);
            part.unwrap_or_else(|| panic!("{id} has an update"))
                .changes
                .as_ref()
        };
        let versions = |id: &str| match of(id) {
            Some(Changes::Listed(log)) => (
                log.entries
                    .iter()
                    .map(|entry| (entry.version.as_str(), entry.truncated))
                    .collect::<Vec<_>>(),
                log.earlier_missing,
            ),
            other => panic!("{id} lists its changes: {other:?}"),
        };
        assert_eq!(
            versions("core"),
            (vec![("2.0.0", false), ("1.5.0", true)], false)
        );
        assert_eq!(versions("claustrum"), (vec![("2.0.0", false)], true));
        assert_eq!(of("mcp-stdio-adapter"), Some(&Changes::WithCortexKit));
        assert_eq!(of("plexus"), None);
    }

    /// Magic Context and the Local AI Engine are alphas, and write the number in
    /// different ways. Their rows open their changes like every other one.
    #[test]
    fn an_update_between_two_alphas_shows_its_changes_in_the_page() {
        let report: serde_json::Value =
            serde_json::from_slice(fixture_bytes!("updates-v1/ck-held.json")).unwrap();
        for alpha in ["1.0.0-alpha", "0.1.0-alpha."] {
            let version = |n: u64| format!("{alpha}{n}");
            let note = |n: u64| json!({"version": version(n), "notes": "- **Faster.**"});
            let mut report = report.clone();
            let row = &mut report["updates"][0];
            row["from"] = json!(version(7));
            row["to"] = json!(version(9));
            row["notes_url"] = json!("https://github.com/cortexkit/claustrum/releases/tag/v9");
            row["changelog"] = json!({"entries": [note(9), note(8)]});
            let status = UpdatesStatus::new(Some(serde_json::from_value(report).unwrap()), false);
            let body = serde_json::to_value(&status).unwrap();
            let shown = projected(&serde_json::from_value(body).unwrap()).computer();
            assert!(shown.rows[0].action.is_none(), "no link beside the changes");
            let Some(Changes::Listed(log)) = shown.pending[0].changes.as_ref() else {
                panic!("{alpha}: the update shows its changes")
            };
            assert_eq!(log.entries.len(), 2);
        }
    }

    #[test]
    fn updates_status_carries_only_well_formed_changes_into_the_page() {
        use super::super::updates::{RELEASE_NOTES, ReleaseNote};
        let report: serde_json::Value =
            serde_json::from_slice(fixture_bytes!("updates-v1/ck-held.json")).unwrap();
        let project = |member: &str, value: serde_json::Value| {
            let mut report = report.clone();
            report["updates"][0]["notes_url"] =
                json!("https://github.com/cortexkit/claustrum/releases/tag/v2.0.0");
            report["updates"][0][member] = value;
            let body = serde_json::to_string(&UpdatesStatus::new(
                Some(serde_json::from_value(report).unwrap()),
                false,
            ))
            .unwrap();
            projected(&serde_json::from_str(&body).unwrap()).computer()
        };
        let good = json!({"entries": [{"version": "2.0.0", "published_at": "2026-12-30T06:08:00Z",
            "notes": "## New\n\n- **Open the vault offline.**", "truncated": true}],
            "earlier_missing": true});
        let shown = project("changelog", good.clone());
        assert_eq!(shown.rows.len(), 1);
        assert!(
            shown.rows[0].action.is_none(),
            "in-app changes replace the link"
        );
        let Some(Changes::Listed(log)) = shown.pending[0].changes.as_ref() else {
            panic!("the update shows its changes")
        };
        assert!(log.earlier_missing);
        assert_eq!(
            log.entries,
            [ReleaseNote {
                version: "2.0.0".into(),
                published_at: Some("2026-12-30T06:08:00Z".into()),
                notes: "## New\n\n- **Open the vault offline.**".into(),
                truncated: true,
            }]
        );

        let without_gap = project("changelog", json!({"entries": good["entries"]}));
        let Some(Changes::Listed(log)) = without_gap.pending[0].changes.as_ref() else {
            panic!("earlier_missing can be omitted")
        };
        assert!(!log.earlier_missing);

        let mut metadata = json!({"entries": good["entries"], "source": "publisher"});
        metadata["entries"][0]["language"] = json!("en");
        let with_metadata = project("changelog", metadata);
        assert_eq!(
            with_metadata.pending[0].changes,
            without_gap.pending[0].changes
        );
        assert!(with_metadata.rows[0].action.is_none());

        for date in [json!(null), json!(false), json!("not a date")] {
            let shown = project(
                "changelog",
                json!({"entries": [{"version": "2.0.0", "notes": "Now works offline.", "published_at": date}]}),
            );
            assert!(matches!(shown.pending[0].changes, Some(Changes::Listed(_))));
        }

        for bad in [
            json!(null),
            json!({"entries": good["entries"], "earlier_missing": null}),
            json!({"entries": [], "earlier_missing": false}),
            json!({"entries": [{"version": "1.0.0", "notes": "Not the offered version."}]}),
            json!({"entries": [{"version": "2.0.0", "changes": []}], "earlier_missing": false}),
            json!({"entries": [{"version": "2.0.0", "notes": "Hidden\0char"}]}),
            json!({"entries": [{"version": "2.0.0", "notes": "x".repeat(16 * 1024 + 1)}]}),
            json!({"entries": [{"version": "2.0.0", "notes": "Now works offline.", "truncated": "yes"}]}),
            json!({"entries": [{"version": "2.0.0", "notes": "Now works offline."}, {"version": "2.1.0", "notes": "Wrong order."}]}),
            json!({"entries": (0..11).map(|i| json!({"version": format!("{}.0.0", 2 + i), "notes": "More."})).collect::<Vec<_>>()}),
        ] {
            let shown = project("changelog", bad.clone());
            assert_eq!(shown.rows.len(), 1, "{bad}");
            assert!(shown.pending[0].changes.is_none(), "{bad}");
            assert_eq!(
                shown.rows[0].action.as_ref().unwrap().0,
                RELEASE_NOTES,
                "{bad}"
            );
        }
        let shared = project("changelog_in", json!("core"));
        assert_eq!(shared.pending[0].changes, Some(Changes::WithCortexKit));
        assert!(shared.rows[0].action.is_none());
        for bad in [json!("another-part"), json!(null), json!({"id": "core"})] {
            let shown = project("changelog_in", bad);
            assert!(shown.pending[0].changes.is_none());
            assert_eq!(shown.rows[0].action.as_ref().unwrap().0, RELEASE_NOTES);
        }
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
                own: Own::default(),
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

    fn status_from(bytes: &[u8]) -> UpdatesStatus {
        UpdatesStatus::new(Some(serde_json::from_slice(bytes).unwrap()), false)
    }

    fn failed_check(code: &str) -> UpdatesStatus {
        let mut status = status_from(fixture_bytes!("updates-v1/ck-index-stale.json"));
        let report = status.report.as_mut().unwrap();
        report.index.reason.as_mut().unwrap().code = code.into();
        let app = report.app.as_mut().unwrap();
        app.restart_needed = true;
        app.staged = staged("1.2.4");
        status
    }

    fn assert_ready(page: &Updates, below: Option<&str>) {
        use super::super::updates::{RESTART, RESTART_LATER, Row, TITLE};
        let shown = page.computer();
        assert_eq!(shown.rows.len(), 1 + usize::from(below.is_some()));
        assert_eq!(
            shown.rows[0],
            Row {
                title: Some("Alfonso 1.2.4 is ready".into()),
                detail: RESTART_LATER.into(),
                action: Some((RESTART, Action::RestartAlfonso)),
            }
        );
        if let Some(detail) = below {
            assert_eq!(shown.rows[1].title, None);
            assert_eq!(shown.rows[1].detail, detail);
            assert_eq!(shown.rows[1].action, None);
        }
        assert_eq!(shown.all, None);
        assert!(page.title_entry());
        assert_eq!(page.title_words(), TITLE);
        assert_eq!(page.restarts_into(), Some("1.2.4"));
    }

    #[test]
    fn a_failed_check_can_add_alfonso_above_a_held_good_check() {
        use super::super::updates::UP_TO_DATE;
        let mut page = projected(&status_from(fixture_bytes!("updates-v1/ck-current.json")));
        assert_eq!(page.computer().rows[0].title.as_deref(), Some(UP_TO_DATE));
        assert!(!page.title_entry());

        let mut status = failed_check("index_stale");
        assert!(take_status(&mut page, &status));
        assert_eq!(page.computer, Section::Known(Computer::default()));
        assert_ready(&page, None);
        assert!(
            !take_status(&mut page, &status),
            "the same report is not news"
        );

        let app = status.report.as_mut().unwrap().app.as_mut().unwrap();
        app.restart_needed = false;
        app.staged = None;
        assert!(take_status(&mut page, &status));
        assert_eq!(page.computer().rows[0].title.as_deref(), Some(UP_TO_DATE));
        assert_eq!(page.restarts_into(), None);
        assert!(!page.title_entry());
    }

    #[test]
    fn a_failed_first_check_says_why_below_the_waiting_version() {
        let page = projected(&failed_check("index_stale"));
        assert_ready(
            &page,
            Some("The list of updates is out of date. Check again later."),
        );
    }

    #[test]
    fn a_waiting_version_is_shown_from_the_start_offline_and_can_go_away_offline() {
        let offline = "The list of updates couldn’t be downloaded. Check the network connection, then check again.";
        let mut status = failed_check("offline");
        let mut page = projected(&status);
        assert_ready(&page, Some(offline));

        let app = status.report.as_mut().unwrap().app.as_mut().unwrap();
        app.staged = None;
        app.restart_needed = false;
        assert!(take_status(&mut page, &status));
        let shown = page.computer();
        assert_eq!(shown.rows.len(), 1);
        assert_eq!(shown.rows[0].detail, offline);
        assert_eq!(page.restarts_into(), None);
        assert!(!page.title_entry());
    }

    #[test]
    fn only_a_clear_answer_about_alfonso_can_replace_its_row() {
        use super::super::updates::UNAVAILABLE;
        let valid = failed_check("index_stale");
        for (needed, staged) in [(true, None), (false, staged("1.2.4"))] {
            let mut status = valid.clone();
            let app = status.report.as_mut().unwrap().app.as_mut().unwrap();
            app.restart_needed = needed;
            app.staged = staged;
            assert_eq!(waiting(&status), None);
            let page = projected(&status);
            assert_eq!(page.computer, Section::Unavailable);
            assert!(!page.title_entry());

            let mut page = projected(&failed_check("unrecognized"));
            assert_ready(&page, Some(UNAVAILABLE));
            assert!(!take_status(&mut page, &status));
            assert_ready(&page, Some(UNAVAILABLE));

            status.report.as_mut().unwrap().app = None;
            take_status(&mut page, &status);
            assert_ready(
                &page,
                Some("The list of updates is out of date. Check again later."),
            );
        }
    }

    #[test]
    fn a_failed_installation_is_listed_even_when_the_check_fails() {
        use super::super::updates::{RESTART, TITLE};
        let mut status = failed_check("index_stale");
        status.app_placement = Some(json!({
            "version": "1.2.4", "state": "failed",
            "error": {"code": "place_failed", "message": "The disk is full."}
        }));
        let mut page = projected(&status);
        let shown = page.computer();
        assert_eq!(shown.rows.len(), 2);
        assert_eq!(
            shown.rows[0].title.as_deref(),
            Some("Alfonso 1.2.4 couldn’t be installed")
        );
        assert_eq!(shown.rows[0].detail, "The version you have wasn’t changed.");
        assert_eq!(
            shown.rows[0].action,
            Some((RESTART, Action::RestartAlfonso))
        );
        assert_eq!(
            shown.rows[1].detail,
            "The list of updates is out of date. Check again later."
        );
        assert!(page.title_entry());
        assert_eq!(page.title_words(), TITLE);
        assert_eq!(page.restarts_into(), Some("1.2.4"));

        let app = status.report.as_mut().unwrap().app.as_mut().unwrap();
        app.restart_needed = false;
        app.staged = None;
        take_status(&mut page, &status);
        assert!(
            page.title_entry(),
            "the failed installation alone keeps the entry"
        );
        assert_eq!(page.computer().rows[0].title, shown.rows[0].title);
        assert_eq!(page.computer().rows[0].action, None);
        assert_eq!(page.restarts_into(), None);

        status
            .report
            .as_mut()
            .unwrap()
            .app
            .as_mut()
            .unwrap()
            .installed = Some("1.2.4".into());
        take_status(&mut page, &status);
        assert!(!page.title_entry(), "the version is now installed");
        assert_eq!(page.computer().rows, shown.rows[1..]);
    }

    #[test]
    fn a_placement_failure_uses_the_installed_version_and_listing_from_previous_reports() {
        let mut status = failed_check("index_stale");
        let app = status.report.as_mut().unwrap().app.as_mut().unwrap();
        app.installed = None;
        app.restart_needed = false;
        app.staged = None;
        status.app_placement = Some(json!({"version": "1.2.2", "state": "failed"}));
        for (fixture, title, entry) in [
            (
                fixture_bytes!("updates-v1/ck-current.json").as_slice(),
                "Up to date",
                false,
            ),
            (
                fixture_bytes!("updates-v1/ck-app-update.json").as_slice(),
                ALFONSO_NAME,
                true,
            ),
        ] {
            let mut page = projected(&status_from(fixture));
            let before = page.computer();
            assert!(!take_status(&mut page, &status));
            assert_eq!(page.computer(), before);
            assert_eq!(before.rows[0].title.as_deref(), Some(title));
            assert_eq!(page.title_entry(), entry);
        }
    }

    #[test]
    fn a_version_listed_and_waiting_only_offers_the_restart() {
        let mut status = status_from(fixture_bytes!("updates-v1/ck-app-update.json"));
        let report = status.report.as_mut().unwrap();
        report.updates[0].to = "1.2.4".into();
        let app = report.app.as_mut().unwrap();
        app.restart_needed = true;
        app.staged = staged("1.2.4");
        assert_ready(&projected(&status), None);
    }

    #[test]
    fn an_interrupted_update_takes_precedence_over_the_waiting_version() {
        use super::super::updates::{NOT_FINISHED, TITLE};
        let mut status = status_from(fixture_bytes!(
            "ck-upgrade-run-v1/check-recovery-needed.json"
        ));
        let valid = failed_check("index_stale");
        status.report.as_mut().unwrap().app = valid.report.as_ref().unwrap().app.clone();
        let mut page = projected(&status);
        let shown = page.computer();
        assert_eq!(shown.rows.len(), 1);
        assert_eq!(shown.rows[0].title.as_deref(), Some(CUT_OFF));
        assert_eq!(shown.all, Some((FINISH_UPDATE, Action::UpdateThisComputer)));
        assert!(page.title_entry());
        assert_eq!(page.title_words(), NOT_FINISHED);
        assert_eq!(page.restarts_into(), None);
        assert_eq!(
            page.own
                .restart
                .as_ref()
                .map(|ready| ready.version.as_str()),
            Some("1.2.4"),
            "the interruption hides the waiting version without forgetting it"
        );

        // A later check can resolve the interruption without saying that
        // the download has gone away.
        let mut current = status_from(fixture_bytes!("updates-v1/ck-current.json"));
        current.report.as_mut().unwrap().app = status.report.take().unwrap().app;
        assert!(take_status(&mut page, &current));
        assert_ready(&page, None);
        assert_eq!(page.title_words(), TITLE);
    }

    #[test]
    fn a_waiting_version_offers_the_restart_only_when_the_report_says_it_twice() {
        use super::super::updates::{Action, RESTART};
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
        let page = projected(&UpdatesStatus::new(Some(report), false));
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
            projected(&status)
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
        use super::super::updates::{BY_HAND, RESTART_LATER};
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
            let page = projected(&status);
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
            projected(&status)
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

    /// The list stands beside what the check found and takes nothing from it:
    /// the software is as current as without it, and rows that need attention come first.
    #[test]
    fn what_an_update_left_to_do_is_listed_under_a_current_computer() {
        use super::super::updates::{AUTOMATIC_LEFTOVERS, Action, OPEN_SETUP};
        let with = |list: serde_json::Value| {
            let mut report: UpgradeCheckReport =
                serde_json::from_slice(fixture_bytes!("updates-v1/ck-current.json")).unwrap();
            report.extra.insert("still_to_do".into(), list);
            projected(&UpdatesStatus::new(Some(report), false))
        };
        let none = with(json!([]));
        assert_eq!(none.still_to_do(), None);

        let page = with(json!([
            {"code": "chrome_extension", "module_id": "cerebellum", "fix": "upgrade",
             "name": "Browser and Computer Use", "sentence": "The extension for your own Chrome isn’t up to date yet."},
            {"code": "a_later_code", "name": "A later part", "sentence": "Do this."},
            {"code": "chrome_extension", "module_id": "cerebellum", "name": "Legacy", "sentence": "Run ck setup cerebellum."},
            {"code": "chrome_extension", "name": "Setup first", "sentence": "Old", "fix": "setup", "part": "cerebellum", "message": "Open setup."},
            {"code": "chrome_extension", "name": "Setup unspecified", "sentence": "Old", "fix": "setup"},
            {"code": "chrome_extension", "name": "Another way", "sentence": "Old", "fix": "something_else"},
            {"code": "unfamiliar", "name": "Manual part", "sentence": "Old", "message": "Run `ck setup` again."},
            {"code": "chrome_extension", "name": "Without a sentence"},
            {"code": "chrome_extension", "name": "Empty", "sentence": " "},
        ]));
        assert_eq!(page.computer_report(true), none.computer_report(true));
        assert!(!page.title_entry());
        let left = page.still_to_do().unwrap();
        assert_eq!(left.heading, super::super::updates::STILL_TO_DO);
        assert_eq!(left.all, None);
        let rows: Vec<_> = left
            .rows
            .iter()
            .map(|row| (row.title.as_deref().unwrap(), row.detail.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("A later part", "Do this."),
                (
                    "Legacy",
                    "The extension for your own Chrome doesn’t have its new version yet."
                ),
                ("Setup first", "Open setup."),
                ("Setup unspecified", "Old"),
                ("Another way", "Old"),
                ("Manual part", "Manual part isn’t finished yet."),
                (
                    "Browser and Computer Use",
                    "The extension for your own Chrome isn’t up to date yet."
                ),
            ]
        );
        assert_eq!(
            page.leftover_captions(),
            [
                None,
                None,
                None,
                None,
                None,
                None,
                Some(AUTOMATIC_LEFTOVERS)
            ]
        );
        assert_eq!(
            left.rows[2].action,
            Some((OPEN_SETUP, Action::OpenSetup("cerebellum".into())))
        );
        for at in [0, 1, 3, 4, 5, 6] {
            assert!(left.rows[at].action.is_none());
        }
    }

    #[test]
    fn an_app_needing_a_newer_system_is_listed_with_the_services_sentence_and_nothing_to_press() {
        use super::super::updates::SKIPPED;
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
            projected(&status)
        };

        // Only Alfonso's version is left as it is.
        let page = page_for(false);
        assert_eq!(page.restarts_into(), None);
        assert!(
            !page.title_entry(),
            "software left as it is alone stays out of the title bar"
        );
        assert_eq!(page.computer_report(false).all, None);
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
            assert!(matches!(section(&status), Section::Failed(_)));
        }
        assert_eq!(section(&UpdatesStatus::new(None, true)), Section::Checking);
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
        assert!(computer.take(section(&status)));
        assert!(!computer.take(Section::Unavailable));
        let mut page = Updates {
            checked_at: None,
            own: Own::default(),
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
        assert_eq!(shown.all, Some((FINISH_UPDATE, Action::UpdateThisComputer)));
        assert!(page.title_entry());
        assert!(page.computer.take(Section::Known(Computer::default())));
        assert!(!page.title_entry());
    }
}
