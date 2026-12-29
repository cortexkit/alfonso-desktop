//! The page's header under its title: how many modules need attention and
//! how many are healthy or still being checked, Subconscious's version and how long it has run,
//! and the totals of every module and of Subconscious itself.
//!
//! A total sums each module's figure the way its row counts it (the module
//! with its children where that tree is measured, otherwise its own
//! process) and the daemon's own row. A module with no reading adds
//! nothing; when a running module or the daemon gave none, the total is a
//! lower bound and is marked "≥" for a figure that is at least what it
//! shows.

use subc_client_rs::SupervisorEntry;
use subc_control::ResourceBound;

use super::card;
use super::figures::{self, Figure};
use crate::status_page::supervisor_reads::{CpuLastHour, ListFields, ModuleResources};
use crate::wire::health::{Health, Summary};

/// The mark before a total that leaves out a running module or the daemon,
/// or that the daemon itself says is a lower bound.
const AT_LEAST: &str = "\u{2265}";

/// How the header opens: a health count or the progress of health checks.
#[derive(Debug, PartialEq, Eq)]
pub enum Lead {
    /// There is no link, so nothing is known of the modules now.
    NoLink(&'static str),
    /// A pill counting the modules needing attention, the status bar's
    /// count, then how many are healthy.
    Attention { pill: String, healthy: String },
    /// Every module that runs is healthy.
    AllHealthy(String),
    /// None needs attention, but not every one has been found healthy yet.
    Healthy(String),
}

/// The pill's words: "1 needs attention", "3 need attention".
pub fn attention(count: usize) -> String {
    if count == 1 {
        "1 needs attention".into()
    } else {
        format!("{count} need attention")
    }
}

/// The header's opening for `health` as it stands. None before the first
/// health read has answered.
pub fn lead_now(
    health: &Health,
    disk: Option<&crate::wire::disk::DiskStatus>,
    hints: usize,
) -> Option<Lead> {
    if health.link_dropped() {
        return Some(Lead::NoLink(crate::wire::reconnect::NO_LINK));
    }
    let summary = health.summary()?;
    Some(lead_with(&summary, health.restarted(), disk, hints))
}

pub fn lead(summary: &Summary, restarted: bool) -> Lead {
    lead_with(summary, restarted, None, 0)
}

/// [`lead`], also counting a disk that is nearly full and the hints that a
/// Fonso needs a permission on this Mac, as the status bar does.
pub fn lead_with(
    summary: &Summary,
    restarted: bool,
    disk: Option<&crate::wire::disk::DiskStatus>,
    hints: usize,
) -> Lead {
    let healthy = format!("{} of {} healthy", summary.healthy, summary.modules);
    let count =
        summary.attention.len() + usize::from(crate::wire::disk::low(disk).is_some()) + hints;
    if count > 0 {
        Lead::Attention {
            pill: attention(count),
            healthy,
        }
    } else if !summary.unchecked.is_empty() {
        Lead::Healthy(summary.checking_text(restarted))
    } else if summary.modules > 0 && summary.healthy == summary.modules {
        Lead::AllHealthy(format!("All {} healthy", summary.modules))
    } else {
        Lead::Healthy(healthy)
    }
}

/// Subconscious's version, as its row gives it, or a dash.
pub fn version(fields: Option<&ListFields>) -> String {
    fields
        .and_then(|fields| fields.daemon.as_ref()?.version.clone())
        .unwrap_or_else(|| "\u{2014}".into())
}

/// The words after its version: how long it has run, or that it did as the app
/// last heard of it.
pub fn runs_for(health: &Health, now: i64, fields: Option<&ListFields>) -> String {
    if health.link_dropped() {
        super::HealthWord::LastSeenRunning.label().to_lowercase()
    } else {
        format!("running {}", running(now, fields).text())
    }
}

/// How long Subconscious has run, on the model's minute clock `now`.
pub fn running(now: i64, fields: Option<&ListFields>) -> Figure {
    figures::uptime(
        now,
        fields.and_then(|fields| fields.daemon.as_ref()?.start_time_ms),
    )
}

/// One total: the sum of the figures given, and whether a running module
/// or the daemon gave none.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sum<T> {
    known: Option<T>,
    partial: bool,
}

/// Sums `figure` over every module that runs and the daemon's `own`.
fn sum<T: std::ops::Add<Output = T> + Copy>(
    roster: &[SupervisorEntry],
    fields: &ListFields,
    mut figure: impl FnMut(&ModuleResources) -> Option<T>,
    own: Option<T>,
) -> Sum<T> {
    let mut total = Sum {
        known: own,
        partial: own.is_none(),
    };
    for module in &fields.modules {
        match figure(module) {
            Some(value) => total.known = Some(total.known.map_or(value, |held| held + value)),
            None => total.partial |= runs(roster, &module.module_id),
        }
    }
    total
}

/// Whether the roster says `module` is running. A module that is stopped
/// or turned off has nothing to measure, so its absence leaves a total
/// whole.
fn runs(roster: &[SupervisorEntry], module: &str) -> bool {
    roster
        .iter()
        .any(|row| row.module_id == module && row.state == "running")
}

fn marked(partial: bool, text: &str) -> String {
    if partial {
        format!("{AT_LEAST}{text}")
    } else {
        text.into()
    }
}

/// The memory of every module and of Subconscious, by the roster the
/// status bar holds.
pub fn memory(health: &Health, fields: &ListFields) -> String {
    memory_in(health.held_roster().unwrap_or_default(), fields)
}

fn memory_in(roster: &[SupervisorEntry], fields: &ListFields) -> String {
    let own = fields
        .daemon
        .as_ref()
        .and_then(|daemon| daemon.resources.as_ref()?.memory_bytes);
    let total = sum(roster, fields, card::memory_bytes, own);
    match total.known {
        Some(bytes) => marked(total.partial, figures::memory(Some(bytes)).text()),
        None => "\u{2014}".into(),
    }
}

fn cores(hour: Option<&CpuLastHour>) -> Option<f64> {
    let hour = hour?;
    let covered = hour.covered_ms.filter(|&ms| ms > 0)?;
    Some(hour.cpu_ms? as f64 / covered as f64)
}

/// The cores every module and Subconscious used on average over the last
/// hour, by the roster the status bar holds.
pub fn last_hour(health: &Health, fields: &ListFields) -> String {
    last_hour_in(health.held_roster().unwrap_or_default(), fields)
}

fn last_hour_in(roster: &[SupervisorEntry], fields: &ListFields) -> String {
    let own = cores(
        fields
            .daemon
            .as_ref()
            .and_then(|daemon| daemon.cpu_last_hour.as_ref()),
    );
    let total = sum(
        roster,
        fields,
        |module| cores(module.cpu_last_hour.as_ref()),
        own,
    );
    match total.known {
        Some(cores) => marked(total.partial, &format!("{cores:.2} cores")),
        None => "\u{2014}".into(),
    }
}

/// The cumulative CPU time behind CPU now for every module and Subconscious,
/// which the reads turn into a rate between two replies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuCounter {
    pub cpu_ms: Option<u64>,
    /// Which counters the sum holds, the daemon's as `None`. A rate between
    /// two sums means something only while this stays the same.
    pub members: Vec<Option<String>>,
    /// The sum leaves out a running module or the daemon, or the daemon
    /// says one of its parts is a lower bound.
    pub at_least: bool,
}

/// A module's CPU counter as its row counts it: its tree where measured,
/// otherwise its own process, and whether the daemon says the tree's
/// figure is a lower bound.
pub fn module_cpu_ms(module: &ModuleResources) -> (Option<u64>, bool) {
    match &module.tree {
        Some(tree) => (tree.cpu_ms, tree.bound.as_ref().is_some_and(lower)),
        None => (
            module
                .resources
                .as_ref()
                .and_then(|resources| resources.cpu_ms()),
            false,
        ),
    }
}

fn lower(bound: &ResourceBound) -> bool {
    serde_json::json!(bound) == "lower"
}

pub fn cpu_counter(roster: &[SupervisorEntry], fields: &ListFields) -> CpuCounter {
    let own = fields
        .daemon
        .as_ref()
        .and_then(|daemon| daemon.resources.as_ref()?.cpu_ms());
    let mut members = Vec::new();
    if own.is_some() {
        members.push(None);
    }
    let mut lower_bound = false;
    let total = sum(
        roster,
        fields,
        |module| {
            let (ms, lower) = module_cpu_ms(module);
            if ms.is_some() {
                members.push(Some(module.module_id.clone()));
                lower_bound |= lower;
            }
            ms
        },
        own,
    );
    CpuCounter {
        cpu_ms: total.known,
        members,
        at_least: total.partial || lower_bound,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::wire::health::Trouble;

    fn summary(modules: usize, healthy: usize, attention: usize) -> Summary {
        Summary {
            modules,
            healthy,
            attention: (0..attention)
                .map(|at| Trouble {
                    module: format!("m{at}"),
                    word: "Degraded",
                    summary: None,
                    detail: None,
                })
                .collect(),
            unchecked: Vec::new(),
        }
    }

    #[test]
    fn the_pill_counts_the_bars_attention_set_in_good_grammar() {
        assert_eq!(attention(1), "1 needs attention");
        assert_eq!(attention(2), "2 need attention");
        let mut with_attention = summary(27, 25, 1);
        with_attention.unchecked.push("insula".into());
        assert_eq!(
            lead(&with_attention, true),
            Lead::Attention {
                pill: "1 needs attention".into(),
                healthy: "25 of 27 healthy".into(),
            }
        );
        assert_eq!(
            lead(&summary(27, 27, 0), false),
            Lead::AllHealthy("All 27 healthy".into())
        );
        assert_eq!(
            lead(&summary(0, 0, 0), false),
            Lead::Healthy("0 of 0 healthy".into())
        );
    }

    #[test]
    fn without_a_link_the_heading_counts_nothing_and_calls_nothing_running() {
        use subc_client_rs::ConnectionState;
        let mut health = Health::default();
        assert_eq!(lead_now(&health, None, 0), None);
        let ok = json!([{"module_id": "aft", "status": "ok", "consecutive_failures": 0}]);
        health.set_entries(Ok(serde_json::from_value(ok).unwrap()));
        let reading = fields(Vec::new(), Some((1, 1)));
        let now = 1_000 + 65 * 60_000;
        let said = |health: &Health| {
            (
                lead_now(health, None, 2),
                runs_for(health, now, Some(&reading)),
            )
        };
        let counted = Lead::Attention {
            pill: "2 need attention".into(),
            healthy: "1 of 1 healthy".into(),
        };
        assert_eq!(said(&health), (Some(counted), "running 1h 5m".to_owned()));
        health.connection_changed(ConnectionState::Dropped);
        assert_eq!(
            said(&health),
            (
                Some(Lead::NoLink("No link to CortexKit")),
                "last seen running".to_owned()
            )
        );
    }

    #[test]
    fn the_heading_says_why_health_checks_are_in_progress() {
        let mut summary = summary(27, 25, 0);
        summary.unchecked = vec!["aft".into(), "insula".into()];
        assert_eq!(
            [lead(&summary, false), lead(&summary, true)],
            [
                Lead::Healthy("Checking modules · 25 of 27 checked".into()),
                Lead::Healthy("Modules restarting · 25 of 27 back".into()),
            ]
        );
    }

    fn roster(rows: &[(&str, &str)]) -> Vec<SupervisorEntry> {
        rows.iter()
            .map(|(id, state)| {
                SupervisorEntry::new(
                    *id,
                    *state,
                    true,
                    true,
                    subc_control::SupervisorHealthStatus::Ok,
                )
            })
            .collect()
    }

    /// A module measured as a tree, or by its own process alone.
    fn module(id: &str, tree: bool, memory: Option<u64>, cpu_ms: Option<u64>) -> ModuleResources {
        let figures = json!({"memory_bytes": memory, "cpu_ms": cpu_ms});
        ModuleResources {
            module_id: id.into(),
            resources: (!tree).then(|| {
                serde_json::from_value(json!({
                    "memory_bytes": memory,
                    "cpu_user_ms": cpu_ms,
                    "cpu_system_ms": cpu_ms.map(|_| 0),
                }))
                .unwrap()
            }),
            tree: tree.then(|| serde_json::from_value(figures).unwrap()),
            tree_unavailable: None,
            cpu_last_hour: cpu_ms.map(|ms| {
                serde_json::from_value(json!({"cpu_ms": ms, "covered_ms": 3_600_000})).unwrap()
            }),
        }
    }

    fn fields(modules: Vec<ModuleResources>, daemon: Option<(u64, u64)>) -> ListFields {
        ListFields {
            modules,
            daemon: daemon.map(|(memory, cpu_ms)| {
                serde_json::from_value(json!({
                    "version": "0.56.22",
                    "start_time_ms": 1_000,
                    "resources": {"memory_bytes": memory, "cpu_user_ms": cpu_ms, "cpu_system_ms": 0},
                    "cpu_last_hour": {"cpu_ms": cpu_ms, "covered_ms": 3_600_000},
                }))
                .unwrap()
            }),
        }
    }

    #[test]
    fn totals_sum_every_module_as_its_row_counts_it_and_the_daemon() {
        let roster = roster(&[("aft", "running"), ("claustrum", "running")]);
        let reading = fields(
            vec![
                module("aft", true, Some(9_800_000_000), Some(3_600_000)),
                module("claustrum", false, Some(48_000_000), Some(36_000)),
            ],
            Some((152_000_000, 1_800_000)),
        );
        assert_eq!(memory_in(&roster, &reading), "10.0 GB");
        assert_eq!(last_hour_in(&roster, &reading), "1.51 cores");
        let counter = cpu_counter(&roster, &reading);
        assert_eq!(counter.cpu_ms, Some(3_600_000 + 36_000 + 1_800_000));
        assert_eq!(
            counter.members,
            [None, Some("aft".into()), Some("claustrum".into())]
        );
        assert!(!counter.at_least);
        assert_eq!(version(Some(&reading)), "0.56.22");
        assert_eq!(running(1_000 + 65 * 60_000, Some(&reading)).text(), "1h 5m");
    }

    #[test]
    fn a_running_module_with_no_reading_adds_nothing_and_marks_the_total() {
        let roster = roster(&[
            ("aft", "running"),
            ("claustrum", "running"),
            ("motor", "stopped"),
        ]);
        let reading = fields(
            vec![
                module("aft", true, Some(9_800_000_000), Some(3_600_000)),
                module("claustrum", false, None, None),
                // A stopped module has nothing to measure: the total stays whole.
                module("motor", false, None, None),
            ],
            Some((200_000_000, 0)),
        );
        assert_eq!(memory_in(&roster, &reading), "\u{2265}10.0 GB");
        assert_eq!(last_hour_in(&roster, &reading), "\u{2265}1.00 cores");
        let counter = cpu_counter(&roster, &reading);
        assert_eq!(counter.cpu_ms, Some(3_600_000));
        assert!(counter.at_least);

        let whole = fields(
            vec![module("aft", true, Some(9_800_000_000), Some(3_600_000))],
            Some((200_000_000, 0)),
        );
        let only_aft = self::roster(&[("aft", "running"), ("motor", "stopped")]);
        assert_eq!(memory_in(&only_aft, &whole), "10.0 GB");
        assert!(!cpu_counter(&only_aft, &whole).at_least);
    }

    #[test]
    fn without_the_daemons_row_the_totals_are_partial_and_its_line_dashes() {
        let roster = roster(&[("aft", "running")]);
        let reading = fields(
            vec![module("aft", true, Some(9_800_000_000), Some(3_600_000))],
            None,
        );
        assert_eq!(memory_in(&roster, &reading), "\u{2265}9.8 GB");
        assert!(cpu_counter(&roster, &reading).at_least);
        assert_eq!(version(Some(&reading)), "\u{2014}");
        assert_eq!(running(1_000, Some(&reading)).text(), "\u{2014}");
        assert_eq!(version(None), "\u{2014}");

        let nothing = fields(vec![module("aft", true, None, None)], None);
        assert_eq!(memory_in(&roster, &nothing), "\u{2014}");
        assert_eq!(last_hour_in(&roster, &nothing), "\u{2014}");
        assert_eq!(cpu_counter(&roster, &nothing).cpu_ms, None);
    }
}
