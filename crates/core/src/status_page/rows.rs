use std::collections::HashMap;

use subc_client_rs::SupervisorEntry;
use subc_control::SupervisorHealthStatus;

use crate::wire::health::{Health, ModuleNames, SupervisorHealthEntry};

use super::anatomy::{ANATOMY, Anatomy, Group, anatomy};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthWord {
    Healthy,
    /// It was healthy as the app last heard of it, but there is no link to
    /// CortexKit now, so nobody knows whether it still runs.
    LastSeenRunning,
    Degraded,
    Failing,
    Checking,
    NotBackYet,
    NotReported,
    TurnedOff,
}

impl HealthWord {
    pub fn label(self) -> &'static str {
        match self {
            Self::Healthy => "Healthy",
            Self::LastSeenRunning => "Last seen running",
            Self::Degraded => "Degraded",
            Self::Failing => "Failing",
            Self::Checking => "Checking",
            Self::NotBackYet => "Not back yet",
            Self::NotReported => "Not reported",
            Self::TurnedOff => "Turned off",
        }
    }

    fn from_reports(
        roster: Option<&SupervisorEntry>,
        report: Option<&SupervisorHealthEntry>,
        restarted: bool,
        coming_back: bool,
    ) -> Self {
        if roster.is_some_and(|row| !row.enabled) {
            return Self::TurnedOff;
        }
        if coming_back {
            return Self::NotBackYet;
        }
        if roster.is_some_and(|row| row.state == "failed") {
            return Self::Failing;
        }
        match report.map(|entry| &entry.status) {
            Some(SupervisorHealthStatus::Ok) => Self::Healthy,
            Some(SupervisorHealthStatus::Degraded) => Self::Degraded,
            Some(SupervisorHealthStatus::Failing | SupervisorHealthStatus::Unresponsive) => {
                Self::Failing
            }
            Some(SupervisorHealthStatus::Unknown) if restarted => Self::NotBackYet,
            Some(SupervisorHealthStatus::Unknown) => Self::Checking,
            None => Self::NotReported,
        }
    }
}

#[derive(Debug)]
pub struct Row<'a> {
    pub module_id: &'a str,
    pub name: &'a str,
    pub word: HealthWord,
    pub anatomy: Option<&'static Anatomy>,
    pub roster: Option<&'a SupervisorEntry>,
    pub report: Option<&'a SupervisorHealthEntry>,
}

impl Row<'_> {
    /// Whether a process of the module may be running. Without one, the
    /// figures last read are those of the process that ended, and none is
    /// shown.
    pub fn may_run(&self) -> bool {
        self.word != HealthWord::NotBackYet && self.roster.is_none_or(|row| row.state != "failed")
    }

    pub fn group(&self) -> Group {
        self.anatomy.map_or(Group::Nerves, |part| part.group)
    }

    pub fn in_the_brain(&self) -> Option<&'static str> {
        self.anatomy.map(|part| part.in_the_brain)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct AttentionLine<'a> {
    pub module_id: &'a str,
    pub name: &'a str,
    pub word: HealthWord,
    pub reason: String,
}

/// A view of the last roster and health entries the status bar uses. It
/// neither owns a second roster nor changes when the app reads health.
#[derive(Debug)]
pub struct StatusPage<'a> {
    rows: Option<Vec<Row<'a>>>,
    attention: Vec<AttentionLine<'a>>,
}

impl<'a> StatusPage<'a> {
    /// The page with each module's reason as `word` says it.
    pub fn worded(mut self, word: impl Fn(&str) -> String) -> Self {
        for line in &mut self.attention {
            line.reason = word(&line.reason);
        }
        self
    }

    pub fn new(health: &'a Health, names: &'a ModuleNames) -> Self {
        let roster = health.held_roster();
        let entries = health.held_entries();
        if roster.is_none() && entries.is_none() {
            return Self {
                rows: None,
                attention: Vec::new(),
            };
        }

        let mut modules = HashMap::<_, (Option<_>, Option<_>)>::new();
        for row in roster.into_iter().flatten() {
            modules.entry(row.module_id.as_str()).or_default().0 = Some(row);
        }
        for entry in entries.into_iter().flatten() {
            modules.entry(entry.module_id.as_str()).or_default().1 = Some(entry);
        }
        let seen = |word| match word {
            HealthWord::Healthy if health.link_dropped() => HealthWord::LastSeenRunning,
            word => word,
        };
        let mut rows: Vec<_> = modules
            .into_iter()
            .map(|(module_id, (roster, report))| Row {
                module_id,
                name: names
                    .display_name(module_id)
                    .or_else(|| names.own_name(module_id))
                    .unwrap_or_else(|| crate::module_names::label(module_id)),
                word: seen(HealthWord::from_reports(
                    roster,
                    report,
                    health.restarted(),
                    health.coming_back(module_id),
                )),
                anatomy: anatomy(module_id),
                roster,
                report,
            })
            .collect();
        rows.sort_by_cached_key(|row| {
            let design_order = ANATOMY
                .iter()
                .position(|part| part.module_id == row.module_id);
            let fallback_order = design_order.is_none().then(|| row.name.to_lowercase());
            (
                row.group(),
                design_order.unwrap_or(usize::MAX),
                fallback_order,
                row.module_id,
            )
        });

        // The bar may count failures known only to the roster. Reorder its
        // attention set here rather than making a second decision about it.
        let mut attention = Vec::new();
        if let Some(summary) = health.summary() {
            let order: HashMap<_, _> = rows
                .iter()
                .enumerate()
                .map(|(index, row)| (row.module_id, index))
                .collect();
            let mut trouble = summary.attention;
            trouble.sort_by_key(|item| order[item.module.as_str()]);
            for item in trouble {
                let row = &rows[order[item.module.as_str()]];
                attention.push(AttentionLine {
                    module_id: row.module_id,
                    name: row.name,
                    word: row.word,
                    reason: item
                        .summary
                        .unwrap_or_else(|| reason_without_summary(item.word).into()),
                });
            }
        }

        Self {
            rows: Some(rows),
            attention,
        }
    }

    /// There is no list yet until at least one of the reads has answered.
    pub fn rows(&self) -> Option<&[Row<'a>]> {
        self.rows.as_deref()
    }

    pub fn attention(&self) -> &[AttentionLine<'a>] {
        &self.attention
    }

    pub fn tab_target(&self) -> Option<&'a str> {
        self.attention
            .first()
            .map(|line| line.module_id)
            .or_else(|| self.first_row())
    }

    /// Details can open or stay open as long as either read names the row.
    pub fn details_target(&self, module_id: &str) -> Option<&'a str> {
        self.rows()?
            .iter()
            .find(|row| row.module_id == module_id)
            .map(|row| row.module_id)
    }

    pub fn escape_target(&self, module_id: &str) -> Option<&'a str> {
        self.details_target(module_id).or_else(|| self.first_row())
    }

    fn first_row(&self) -> Option<&'a str> {
        self.rows()?.first().map(|row| row.module_id)
    }
}

fn reason_without_summary(word: &'static str) -> &'static str {
    match word {
        "Degraded" => "It still works, but it reports a problem it didn’t describe.",
        "Failing" => "It reports that it isn’t working, but didn’t say why.",
        "Failed" => "It stopped and isn’t running.",
        "Not answering" => "It didn’t answer its last health check.",
        _ => word,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use subc_client_rs::{CatalogList, ConnectionState};

    use crate::wire::Link;

    use super::*;

    fn report(
        module_id: &str,
        status: &str,
        summary: Option<&str>,
        detail: Option<&str>,
    ) -> SupervisorHealthEntry {
        serde_json::from_value(json!({
            "module_id": module_id,
            "status": status,
            "summary": summary,
            "detail": detail,
            "consecutive_failures": 0,
        }))
        .unwrap()
    }

    fn roster(module_id: &str, state: &str, enabled: bool) -> SupervisorEntry {
        SupervisorEntry::new(
            module_id,
            state,
            enabled,
            true,
            SupervisorHealthStatus::Unknown,
        )
    }

    fn assert_matches_bar(health: &Health, page: &StatusPage<'_>, expected: &[&str]) {
        let link = Link::Connected {
            modules: expected.len(),
            ready: 0,
        };
        let count = (!expected.is_empty()).then(|| super::super::header::attention(expected.len()));
        assert_eq!(health.status(&link).attention, count);
        assert_eq!(
            page.attention()
                .iter()
                .map(|line| line.module_id)
                .collect::<Vec<_>>(),
            expected
        );
    }

    /// While a module starts again, its row says so without a color, the
    /// strip doesn't name it, and the figures of the process that ended
    /// aren't its own any more.
    #[test]
    fn a_module_that_starts_again_is_not_back_yet_and_no_failure() {
        const ENDED: u64 = 1_798_110_335_000;
        let mut health = Health::default();
        let mut ended = roster("synapse", "failed", true);
        ended.last_exit_ms = Some(ENDED);
        ended.last_exit_code = Some(0);
        health.set_roster(Ok(vec![ended]));
        health.set_entries(Ok(vec![report("synapse", "ok", None, None)]));
        health.settle(ENDED as i64 + 1_000);
        let names = ModuleNames::default();
        let page = StatusPage::new(&health, &names);
        let row = &page.rows().unwrap()[0];
        assert_eq!(row.word, HealthWord::NotBackYet);
        assert!(!row.may_run());
        assert_matches_bar(&health, &page, &[]);

        health.settle(ENDED as i64 + 61_000);
        let page = StatusPage::new(&health, &names);
        let row = &page.rows().unwrap()[0];
        assert_eq!(row.word, HealthWord::Failing);
        assert!(!row.may_run());
        assert_matches_bar(&health, &page, &["synapse"]);
    }

    #[test]
    fn the_strip_is_the_status_bars_attention_set_in_list_order() {
        let mut health = Health::default();
        health.set_roster(Ok(vec![
            roster("motor", "failed", true),
            roster("claustrum", "running", true),
            roster("synapse", "failed", false),
        ]));
        let names = ModuleNames::default();
        assert_matches_bar(&health, &StatusPage::new(&health, &names), &[]);
        health.set_entries(Ok(vec![
            report("synapse", "failing", Some("Old failing report"), None),
            report(
                "claustrum",
                "degraded",
                Some("Sign in again"),
                Some("Operator-only text"),
            ),
            report("wernicke", "unresponsive", None, None),
            report("prefrontal", "ok", None, None),
        ]));

        let page = StatusPage::new(&health, &names);
        assert_matches_bar(&health, &page, &["wernicke", "claustrum", "motor"]);
        assert_eq!(
            page.rows()
                .unwrap()
                .iter()
                .map(|row| row.module_id)
                .collect::<Vec<_>>(),
            ["prefrontal", "wernicke", "claustrum", "synapse", "motor"]
        );
        assert_eq!(page.tab_target(), Some("wernicke"));
        assert_eq!(page.escape_target("claustrum"), Some("claustrum"));
        assert_eq!(page.escape_target("gone"), Some("prefrontal"));
        assert_eq!(page.attention()[1].reason, "Sign in again");
        assert_eq!(page.attention()[2].reason, "It stopped and isn’t running.");
    }

    #[test]
    fn the_page_maps_every_health_word_and_never_uses_detail_as_a_reason() {
        let mut health = Health::default();
        health.set_roster(Ok(vec![
            roster("occipital", "failed", true),
            roster("wernicke", "failed", false),
            roster("fusiform", "running", true),
        ]));
        health.set_entries(Ok(vec![
            report("prefrontal", "ok", None, None),
            report("broca", "degraded", Some("  "), Some("Not for the strip")),
            report("entorhinal", "failing", None, Some("Not for the strip")),
            report("basal", "unresponsive", None, Some("Not for the strip")),
            report("insula", "unknown", None, None),
            report("occipital", "ok", None, None),
            report("wernicke", "degraded", None, None),
        ]));

        let names = ModuleNames::default();
        let page = StatusPage::new(&health, &names);
        assert_eq!(
            page.rows()
                .unwrap()
                .iter()
                .map(|row| (row.module_id, row.word.label()))
                .collect::<Vec<_>>(),
            [
                ("prefrontal", "Healthy"),
                ("fusiform", "Not reported"),
                ("broca", "Degraded"),
                ("occipital", "Failing"),
                ("wernicke", "Turned off"),
                ("entorhinal", "Failing"),
                ("basal", "Failing"),
                ("insula", "Checking"),
            ]
        );
        assert_eq!(
            page.attention()
                .iter()
                .map(|line| (line.module_id, line.word.label(), line.reason.as_str()))
                .collect::<Vec<_>>(),
            [
                (
                    "broca",
                    "Degraded",
                    "It still works, but it reports a problem it didn’t describe."
                ),
                ("occipital", "Failing", "It stopped and isn’t running."),
                (
                    "entorhinal",
                    "Failing",
                    "It reports that it isn’t working, but didn’t say why."
                ),
                (
                    "basal",
                    "Failing",
                    "It didn’t answer its last health check."
                ),
            ]
        );
    }

    /// What the app read before the link went says nothing about now.
    #[test]
    fn no_module_counts_as_healthy_while_the_link_is_down() {
        let mut health = Health::default();
        health.set_roster(Ok(vec![
            roster("prefrontal", "running", true),
            roster("motor", "running", false),
        ]));
        health.set_entries(Ok(vec![
            report("prefrontal", "ok", None, None),
            report("broca", "degraded", None, None),
        ]));
        let names = ModuleNames::default();
        let words = |health: &Health| {
            let page = StatusPage::new(health, &names);
            let mut words: Vec<_> = (page.rows().unwrap().iter())
                .map(|row| (row.module_id.to_owned(), row.word.label(), row.may_run()))
                .collect();
            words.sort();
            words
        };
        let seen = |first| {
            [
                ("broca".to_owned(), "Degraded", true),
                ("motor".to_owned(), "Turned off", true),
                ("prefrontal".to_owned(), first, true),
            ]
        };
        assert_eq!(words(&health), seen("Healthy"));
        health.connection_changed(ConnectionState::Dropped);
        assert_eq!(words(&health), seen("Last seen running"));
        health.connection_changed(ConnectionState::Restored { epoch: 2 });
        assert_eq!(words(&health), seen("Healthy"));
    }

    #[test]
    fn a_health_check_in_progress_differs_from_a_missing_report() {
        let names = ModuleNames::default();
        let mut health = Health::default();
        health.set_roster(Ok(vec![roster("fusiform", "running", true)]));
        health.set_entries(Ok(vec![report("insula", "unknown", None, None)]));

        let words = |health: &Health| {
            let page = StatusPage::new(health, &names);
            assert!(page.attention().is_empty());
            page.rows()
                .unwrap()
                .iter()
                .map(|row| row.word.label())
                .collect::<Vec<_>>()
        };
        let checking = words(&health);
        health.connection_changed(ConnectionState::Dropped);
        health.connection_changed(ConnectionState::Restored { epoch: 2 });
        health.set_entries(Ok(vec![report("insula", "unknown", None, None)]));
        assert_eq!(
            [checking, words(&health)],
            [
                ["Not reported", "Checking"],
                ["Not reported", "Not back yet"]
            ]
        );
    }

    #[test]
    fn unknown_modules_follow_nerves_and_keep_their_facts() {
        let catalog: CatalogList = serde_json::from_value(json!({
            "op": "catalog.list", "generation": 1,
            "modules": [
                {"module_id": "a-extension", "display_name": "zeta", "module_name": "Ignored", "roles": [], "control_ops": []},
                {"module_id": "z-extension", "module_name": "Alpha", "roles": [], "control_ops": []},
            ],
        }))
        .unwrap();
        let names = ModuleNames::from_catalog(&catalog);
        let mut health = Health::default();
        health.set_roster(Ok(vec![roster("z-extension", "running", true)]));
        health.set_entries(Ok(vec![
            report("aft", "ok", None, None),
            report("ckbus", "ok", None, None),
            report("a-extension", "ok", None, None),
            report(
                "z-extension",
                "degraded",
                Some("Visible fact"),
                Some("Operator fact"),
            ),
            report("middle-extension", "ok", None, None),
        ]));

        let page = StatusPage::new(&health, &names);
        let rows = page.rows().unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| (row.module_id, row.name, row.group()))
                .collect::<Vec<_>>(),
            [
                ("aft", "Agent Foundational Toolkit", Group::Nerves),
                ("z-extension", "Alpha", Group::Nerves),
                ("middle-extension", "middle-extension", Group::Nerves),
                ("a-extension", "zeta", Group::Nerves),
                ("ckbus", "ckbus", Group::SpinalCord),
            ]
        );
        let unknown = &rows[1];
        assert!(unknown.anatomy.is_none());
        assert_eq!(unknown.in_the_brain(), None);
        assert_eq!(unknown.word, HealthWord::Degraded);
        assert_eq!(unknown.roster.unwrap().state, "running");
        assert_eq!(
            unknown.report.unwrap().summary.as_deref(),
            Some("Visible fact")
        );
        assert_eq!(
            unknown.report.unwrap().detail.as_deref(),
            Some("Operator fact")
        );
    }

    #[test]
    fn details_can_open_for_a_health_only_row() {
        let names = ModuleNames::default();
        let mut health = Health::default();
        health.set_entries(Ok(vec![report("claustrum", "ok", None, None)]));
        let page = StatusPage::new(&health, &names);
        assert_eq!(page.details_target("claustrum"), Some("claustrum"));
    }

    #[test]
    fn removing_a_module_from_both_reads_closes_its_details() {
        let names = ModuleNames::default();
        let mut health = Health::default();
        health.set_roster(Ok(vec![
            roster("claustrum", "running", true),
            roster("prefrontal", "running", true),
        ]));
        health.set_entries(Ok(vec![report("claustrum", "ok", None, None)]));
        assert_eq!(
            StatusPage::new(&health, &names).details_target("claustrum"),
            Some("claustrum")
        );

        health.set_roster(Ok(vec![roster("prefrontal", "running", true)]));
        health.set_entries(Ok(Vec::new()));
        let page = StatusPage::new(&health, &names);
        assert_eq!(page.details_target("claustrum"), None);
        assert_eq!(page.escape_target("claustrum"), Some("prefrontal"));
    }

    #[test]
    fn removal_from_only_the_roster_keeps_the_row_attention_and_details() {
        let names = ModuleNames::default();
        let mut health = Health::default();
        health.set_roster(Ok(vec![roster("claustrum", "running", true)]));
        health.set_entries(Ok(vec![report(
            "claustrum",
            "degraded",
            Some("Sign in again"),
            None,
        )]));
        assert_eq!(
            StatusPage::new(&health, &names).details_target("claustrum"),
            Some("claustrum")
        );

        health.set_roster(Ok(Vec::new()));
        health.set_entries(Err("No answer".into()));
        let page = StatusPage::new(&health, &names);
        assert_matches_bar(&health, &page, &["claustrum"]);
        assert_eq!(page.rows().unwrap()[0].module_id, "claustrum");
        assert!(page.rows().unwrap()[0].roster.is_none());
        assert_eq!(page.details_target("claustrum"), Some("claustrum"));
        assert_eq!(page.escape_target("claustrum"), Some("claustrum"));

        health.set_entries(Ok(Vec::new()));
        let page = StatusPage::new(&health, &names);
        assert_matches_bar(&health, &page, &[]);
        assert!(page.rows().unwrap().is_empty());
        assert_eq!(page.details_target("claustrum"), None);
        assert_eq!(page.escape_target("claustrum"), None);
    }

    #[test]
    fn tab_starts_at_the_first_row_when_there_is_no_attention() {
        let names = ModuleNames::default();
        let mut health = Health::default();
        let page = StatusPage::new(&health, &names);
        assert!(
            page.rows().is_none(),
            "do not show an empty list before a read"
        );
        assert_eq!(page.tab_target(), None);

        health.set_entries(Ok(vec![
            report("claustrum", "ok", None, None),
            report("prefrontal", "ok", None, None),
        ]));
        let page = StatusPage::new(&health, &names);
        assert!(page.attention().is_empty());
        assert_eq!(page.tab_target(), Some("prefrontal"));
    }
}
