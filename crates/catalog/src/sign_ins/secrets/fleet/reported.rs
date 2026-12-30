//! These reports are not permissions this vault has checked. Keep them out of
//! the local key lookup and the actions for a checked copy, even on a name match.

use std::collections::BTreeMap;

use super::{Holder, Input, Query, Request, State, authorize, flow_timing_of, holder, timing_of};
use crate::{clock::Zone, wire::secrets::Report};

pub const REPORT_NOTE: &str = "This computer can’t verify these permissions, because it doesn’t recognize the device that approved them.";
pub const REPORTS_HEADING: &str = "Reported permissions";
pub const REPORTS_INCOMPLETE: &str = "Some revocations may still be waiting for another computer.";

/// Explain the limit of a revocation once for all waiting rows in the group.
pub fn waiting_note(rows: &[ReportRow]) -> Option<String> {
    let waiting = rows.iter().find(|row| row.report.grant.removing)?;
    let computer = if waiting.computer == "another computer" {
        "the other computer"
    } else {
        &waiting.computer
    };
    Some(format!(
        "Until {computer} confirms a revocation, access may still work there."
    ))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportRow {
    pub report: Report,
    pub computer: String,
    pub who: String,
    pub scope: String,
}

impl ReportRow {
    fn for_report<'a>(
        report: &Report,
        name: &str,
        agent: &impl Fn(&str) -> Option<&'a str>,
    ) -> Self {
        let grant = &report.grant;
        let (who, scope) = match &grant.holder {
            Holder::Agent { agent_id, .. } => {
                // The report names the duration, not a local clock for
                // the permission's remaining life or its last use.
                let mut lines = vec![];
                if grant.sign_in {
                    lines.push("Fill in and sign in".to_owned());
                }
                lines.push(timing_of(&grant.duration, None, None, 0));
                (holder(grant, agent(agent_id)), lines.join(" · "))
            }
            Holder::Flow(flow) => (
                format!("Automation: {}", flow.flow_id),
                flow_timing_of(flow, &grant.methods, None, 0),
            ),
        };
        Self {
            report: report.clone(),
            computer: name.to_owned(),
            who,
            scope,
        }
    }

    fn matches(&self, query: &Query, heading: &str) -> bool {
        [heading, &self.report.name, &self.who, &self.scope]
            .into_iter()
            .any(|text| query.finds(text))
    }

    pub fn question(&self) -> String {
        let subject = match &self.report.grant.holder {
            Holder::Flow(flow) => format!("access for the automation {}", flow.flow_id),
            Holder::Agent { .. } if self.who == "A Fonso" => "this Fonso’s access".to_owned(),
            _ => format!("{}’s access", self.who),
        };
        format!(
            "This asks {} and every other computer with this permission to end {subject}. If a key on this computer has the same name, it isn’t affected.",
            self.computer
        )
    }

    /// The compact status on the row, and its spoken sentence.
    pub fn removing_words(&self, zone: Zone) -> Option<(String, String)> {
        if !self.report.grant.removing {
            return None;
        }
        let revoked = self
            .report
            .removing_since_ms
            .and_then(|ms| zone.at(ms))
            .map_or_else(
                || "Revoked".to_owned(),
                |at| format!("Revoked {}", at.format("%-d %b, %H:%M")),
            );
        Some((
            format!("{revoked} · Not confirmed yet"),
            format!("{revoked}, not confirmed yet."),
        ))
    }
}

impl State {
    /// Only the one reviewed row needs to be checked between frames.
    pub fn report_current<'a>(
        &self,
        row: &ReportRow,
        query: &str,
        computer: Option<&str>,
        agent: impl Fn(&str) -> Option<&'a str>,
    ) -> bool {
        let name = computer.unwrap_or("another computer");
        self.caught_up()
            .is_some_and(|fleet| fleet.reported.contains(&row.report))
            && row.computer == name
            && row.matches(&Query::new(query), &format!("Reported by {name}"))
            && *row == ReportRow::for_report(&row.report, name, &agent)
    }

    pub fn revoke_report(&self, row: &ReportRow, input: Input<'_>) -> Option<Request> {
        let report = &row.report;
        if !self.writable() || report.grant.removing || !self.caught_up()?.reported.contains(report)
        {
            return None;
        }
        let request = report.revoke_request()?;
        authorize(
            input,
            "admin.secret_revoke_grant",
            &report.reference(),
            &report.name,
        )
        .then_some(request)
    }

    pub fn has_reports(&self) -> bool {
        self.caught_up()
            .is_some_and(|fleet| !fleet.reported.is_empty())
    }

    pub fn reports_incomplete(&self) -> bool {
        self.fleet()
            .is_some_and(|fleet| fleet.shown_grants_incomplete)
    }

    /// A successful reply starts removal immediately. Only the next list can
    /// supply its date or say whether the row is still being kept.
    pub fn took_report_revoke(&mut self, sent: &Report) {
        if let Some(report) = self
            .fleet
            .as_mut()
            .and_then(|fleet| fleet.reported.iter_mut().find(|report| *report == sent))
        {
            report.grant.removing = true;
            report.can_revoke = false;
        }
    }

    /// Group by computer ID, not display name. Resolve names when the page
    /// is drawn so that a later rename also updates search.
    pub fn reports<'a>(
        &self,
        query: &str,
        computer: impl Fn(&str) -> Option<&'a str>,
        agent: impl Fn(&str) -> Option<&'a str>,
    ) -> Vec<(String, String, Vec<ReportRow>)> {
        let Some(fleet) = self.caught_up() else {
            return Vec::new();
        };
        let query = Query::new(query);
        let mut groups = BTreeMap::<&str, (String, Vec<ReportRow>)>::new();
        for report in &fleet.reported {
            let name = computer(&report.computer).unwrap_or("another computer");
            let (heading, rows) = groups
                .entry(&report.computer)
                .or_insert_with(|| (format!("Reported by {name}"), vec![]));
            let row = ReportRow::for_report(report, name, &agent);
            if row.matches(&query, heading) {
                rows.push(row);
            }
        }
        groups
            .into_iter()
            .filter(|(_, (_, rows))| !rows.is_empty())
            .map(|(id, (heading, rows))| (id.to_owned(), heading, rows))
            .collect()
    }
}
