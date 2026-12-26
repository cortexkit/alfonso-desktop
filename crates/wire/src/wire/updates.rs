//! This computer's software check, shared by the status read and the watch.
//! The daemon owns the check and its schedule. A request to refresh can
//! return the previous report while the next check runs.

use subc_control::{UpdatesStatus, UpgradeCheckIndexState, UpgradeCheckReason, UpgradeCheckReport};

use crate::setup::upgrade::{RECOVERY_NEEDED, RunState};

mod feed;
pub use feed::{Check, Feed, Report};

/// A report with no available updates is not necessarily a successful check.
/// Keep the entire report: a held target can also have an updatable part,
/// and a staged app can coexist with other updates.
#[derive(Debug, PartialEq, Eq)]
pub enum Reading<'a> {
    Checking,
    Unavailable,
    /// The check itself says why it found nothing out, such as that the list
    /// of updates couldn't be reached.
    Failed(&'a UpgradeCheckReason),
    /// The last update or setup was cut off, by a power cut for example. No
    /// check can say what is new until it is finished. The words are `ck`'s,
    /// and say what helps.
    CutOff(&'a str),
    Checked(&'a UpgradeCheckReport),
}

impl<'a> From<&'a UpdatesStatus> for Reading<'a> {
    fn from(status: &'a UpdatesStatus) -> Self {
        let Some(report) = &status.report else {
            return if status.refreshing {
                Self::Checking
            } else {
                Self::Unavailable
            };
        };
        if let Some(reason) = &report.index.reason
            && reason.code == RECOVERY_NEEDED
        {
            return Self::CutOff(&reason.message);
        }
        if report.index.state != UpgradeCheckIndexState::Ok
            && let Some(reason) = &report.index.reason
        {
            return Self::Failed(reason);
        }
        let digest = report.plan_digest.as_deref().is_some_and(|s| {
            s.len() == 64 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        });
        if report.index.state != UpgradeCheckIndexState::Ok
            || report.index.reason.is_some()
            || report.index.signed_at_ms.is_none()
            || !digest
            || report.app.is_none()
        {
            return Self::Unavailable;
        }
        Self::Checked(report)
    }
}

/// The newest run of an update, whoever started it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Apply {
    pub run_id: String,
    pub state: RunState,
}

/// The run the status names, so that an update started in a terminal shows
/// here too. This is the one place that reads it. Today it is always none:
/// the client library keeps `updates.status.apply` as an untyped member that
/// the service sends as null. Once the library gives it a type, this reads
/// `status.apply`'s `run_id` and `state`, and nothing else has to change.
pub fn apply(_status: &UpdatesStatus) -> Option<Apply> {
    None
}

impl Reading<'_> {
    /// Only a complete check with nothing skipped can say the software is current.
    pub fn up_to_date(&self) -> bool {
        matches!(self, Self::Checked(report) if report.updates.is_empty()
            && report.held.is_empty() && report.unmanaged.is_empty()
            && report.app.as_ref().is_some_and(|app| !app.restart_needed && app.staged.is_none()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use subc_control::{
        UPDATES_WATCH_LAGGED, UpdatesRefresh, UpdatesStatusReply, UpdatesWatchEvent,
    };

    fn report(bytes: &[u8]) -> UpgradeCheckReport {
        serde_json::from_slice(bytes).unwrap()
    }

    /// The code of the reason that a failed check gives.
    fn failure(status: &UpdatesStatus) -> &str {
        match Reading::from(status) {
            Reading::Failed(reason) => &reason.code,
            other => panic!("a failed check, not {other:?}"),
        }
    }

    #[test]
    fn first_check_refresh_lag_and_reopening_use_whole_snapshots() {
        let initial: UpdatesStatusReply =
            serde_json::from_slice(fixture_bytes!("updates-v1/daemon-pending.json")).unwrap();
        assert_eq!(initial.refresh, Some(UpdatesRefresh::Pending));
        assert_eq!(Reading::from(&initial.status), Reading::Checking);
        let mixed = report(fixture_bytes!("updates-v1/ck-mixed.json"));
        let stale = report(fixture_bytes!("updates-v1/ck-index-stale.json"));
        let frames: Vec<Value> = fixture!("updates-v1/daemon-watch.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(frames.len(), 7);
        let snapshot = |i: usize| {
            assert_eq!(frames[i]["type"], "STREAM_DATA");
            let UpdatesWatchEvent::Status { status } =
                serde_json::from_value(frames[i]["body"].clone()).unwrap()
            else {
                panic!("expected status")
            };
            status
        };
        assert_eq!(snapshot(0), initial.status);
        for (i, refreshing) in [(1, false), (2, true)] {
            let status = snapshot(i);
            assert_eq!(status.refreshing, refreshing);
            assert_eq!(Reading::from(&status), Reading::Checked(&mixed));
            assert_eq!(mixed.unmanaged.len(), 1);
            assert_eq!(
                mixed.app.as_ref().unwrap().installed.as_deref(),
                Some("1.2.3")
            );
        }
        for i in [3, 4] {
            let status = snapshot(i);
            assert_eq!(status.report.as_ref(), Some(&stale));
            assert_eq!(failure(&status), "index_stale");
        }
        assert_eq!(frames[5]["type"], "ERROR");
        assert_eq!(frames[5]["body"]["code"], UPDATES_WATCH_LAGGED);
        assert_ne!(frames[5]["correlation_id"], frames[6]["correlation_id"]);
        let reopened = snapshot(6);
        assert_eq!(failure(&reopened), "ck_missing");
    }

    #[test]
    fn skipped_targets_are_not_hidden_by_an_update_for_the_same_component() {
        let held = report(fixture_bytes!("updates-v1/ck-held.json"));
        let status = UpdatesStatus::new(Some(held), false);
        let Reading::Checked(checked) = Reading::from(&status) else {
            panic!("held report lost")
        };
        assert_eq!(checked.updates.len(), 1);
        assert_eq!(checked.held.len(), 2);
        assert_eq!(checked.held[0].id, "basal");
        assert_eq!(checked.updates[0].id, checked.held[1].id);
        let service = report(fixture_bytes!("updates-v1/ck-service-and-module.json"));
        let rows: Vec<_> = service
            .updates
            .iter()
            .map(|r| (r.id.as_str(), r.finish.as_str(), r.notes_url.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "aft",
                    "module_restart",
                    Some("https://github.com/cortexkit/aft/releases/tag/aft-v2.0.0")
                ),
                ("core", "service_restart", None)
            ]
        );
    }

    #[test]
    fn no_rows_is_not_proof_of_a_current_installation() {
        let mut current = UpdatesStatus::new(
            Some(report(fixture_bytes!("updates-v1/ck-current.json"))),
            false,
        );
        assert!(Reading::from(&current).up_to_date());
        for file in [
            fixture_bytes!("updates-v1/ck-ownership-refused.json").as_slice(),
            fixture_bytes!("updates-v1/ck-index-stale.json").as_slice(),
        ] {
            let reply = UpdatesStatus::new(Some(report(file)), false);
            assert!(matches!(Reading::from(&reply), Reading::Failed(_)));
            assert!(!Reading::from(&reply).up_to_date());
        }
        let original = current.report.clone().unwrap();
        for change in ["no_inventory", "no_plan", "restart", "held", "unmanaged"] {
            let mut changed = original.clone();
            match change {
                "no_inventory" => changed.app = None,
                "no_plan" => changed.plan_digest = None,
                "restart" => changed.app.as_mut().unwrap().restart_needed = true,
                "held" => changed.held = report(fixture_bytes!("updates-v1/ck-held.json")).held,
                "unmanaged" => {
                    changed.unmanaged = report(fixture_bytes!("updates-v1/ck-mixed.json")).unmanaged
                }
                _ => unreachable!(),
            }
            current.report = Some(changed);
            assert!(!Reading::from(&current).up_to_date(), "{change}");
        }
    }

    /// The check after an update was cut off can say nothing about updates,
    /// but it does say what helps.
    #[test]
    fn a_cut_off_update_is_told_from_a_check_that_failed() {
        let cut_off = report(fixture_bytes!(
            "ck-upgrade-run-v1/check-recovery-needed.json"
        ));
        let status = UpdatesStatus::new(Some(cut_off.clone()), false);
        assert_eq!(
            Reading::from(&status),
            Reading::CutOff(&cut_off.index.reason.as_ref().unwrap().message)
        );
        assert!(!Reading::from(&status).up_to_date());
    }

    #[test]
    fn plan_digest_is_the_daemons_not_a_hash_of_display_rows() {
        let check = report(fixture_bytes!("updates-v1/ck-plan-digest.json"));
        let digest = Sha256::digest(fixture_bytes!("updates-v1/ck-plan-preimage.json"));
        assert_eq!(check.plan_digest, Some(hex::encode(digest)));
        assert_eq!(check.updates[0].to, "2.0.0");
    }
}
