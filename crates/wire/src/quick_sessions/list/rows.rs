use std::collections::{BTreeMap, BTreeSet};

use super::{Row, RowRejection};

#[derive(Debug, Default)]
pub(super) struct Rows(BTreeMap<String, Entry>);

#[derive(Debug, Default)]
struct Entry {
    known: Option<Known>,
    retired: bool,
}

#[derive(Debug)]
struct Known {
    row: Row,
    first_observed: u64,
    last_observed: u64,
    display_issued: u64,
    title_issued: u64,
    listed_issued: Option<u64>,
    /// Only list pages report whether the last turn failed. A model receipt
    /// can supersede other display fields without superseding this one.
    failure_issued: Option<u64>,
    /// The epoch of the watch whose list page last accepted this row. Kept
    /// apart from `last_observed`, which open receipts and changed notices
    /// also move: neither shows that the service still lists the row as it is
    /// known here. `None` again once anything puts the row in doubt.
    accepted: Option<u64>,
    /// The `issued` serial of the newest page that contradicted this row.
    contradicted: Option<u64>,
}

/// What brought a decoded row here.
#[derive(Clone, Copy, Debug)]
pub(super) enum Source {
    /// A list page read under the watch with this epoch.
    Page { epoch: u64 },
    /// The receipt of the open that created the session.
    OpenReceipt,
    /// The answer to a change of the session's model.
    ModelReceipt,
}

impl Entry {
    fn live(&self) -> Option<&Known> {
        self.known.as_ref().filter(|_| !self.retired)
    }
}

impl Rows {
    pub(super) fn knows_open_key(&self, key: &str) -> bool {
        self.0.values().any(|entry| {
            entry
                .known
                .as_ref()
                .is_some_and(|known| known.row.open_request_key == key)
        })
    }

    pub(super) fn live(&self, id: &str) -> Option<&Row> {
        Some(&self.0.get(id)?.live()?.row)
    }

    pub(super) fn visible(&self, project: Option<&str>) -> impl Iterator<Item = &Row> {
        self.0.values().filter_map(move |entry| {
            let row = &entry.live()?.row;
            covers(project, row).then_some(row)
        })
    }

    // Test against known evidence even if the row is retired. An unseen ID
    // that was already deleted must not acquire evidence from a late row.
    pub(super) fn observe(
        &mut self,
        row: Row,
        source: Source,
        issued: u64,
        now: u64,
    ) -> Result<(), RowRejection> {
        let entry = self.0.entry(row.id.clone()).or_default();
        if let Some(known) = &mut entry.known {
            if !same_evidence(&known.row, &row) {
                if let Source::Page { .. } = source {
                    known.accepted = None;
                    known.contradicted = known.contradicted.max(Some(issued));
                }
                return Err(RowRejection::ChangedEvidence);
            }
            known.last_observed = now;
            if matches!(source, Source::Page { .. }) {
                known.listed_issued = known.listed_issued.max(Some(issued));
            }
            if matches!(source, Source::Page { .. })
                && known.failure_issued.is_none_or(|last| issued >= last)
            {
                known.failure_issued = Some(issued);
                known.row.last_turn_failed = row.last_turn_failed;
            }
            if issued >= known.display_issued {
                known.display_issued = issued;
                known.row.computer.name = row.computer.name;
                known.row.model = row.model;
                known.row.activity = row.activity;
                known.row.last_activity_at_ms = row.last_activity_at_ms;
            }
            if issued >= known.title_issued {
                known.title_issued = issued;
                known.row.title = row.title;
                known.row.title_by = row.title_by;
                known.row.auto_title = row.auto_title;
            }
        } else if !entry.retired {
            entry.known = Some(Known {
                row,
                first_observed: now,
                last_observed: now,
                display_issued: issued,
                title_issued: issued,
                listed_issued: matches!(source, Source::Page { .. }).then_some(issued),
                failure_issued: matches!(source, Source::Page { .. }).then_some(issued),
                accepted: None,
                contradicted: None,
            });
        }
        // Pages of overlapping scopes can arrive out of order. One asked for
        // before the page that contradicted the row does not settle the doubt.
        if let Source::Page { epoch } = source
            && let Some(known) = &mut entry.known
            && known.contradicted.is_none_or(|at| at < issued)
        {
            known.accepted = Some(epoch);
        }
        Ok(())
    }

    /// Whether something asked for after `issued` said what this live row
    /// shows now.
    pub(super) fn shown_since(&self, id: &str, issued: u64) -> bool {
        self.0
            .get(id)
            .and_then(Entry::live)
            .is_some_and(|known| known.display_issued > issued)
    }

    /// A rename receipt updates the title only, not the current model or
    /// whether a turn is running. It can't bring a retired row back.
    pub(super) fn rename(&mut self, row: Row, now: u64) -> bool {
        let Some(entry) = self.0.get_mut(&row.id).filter(|entry| !entry.retired) else {
            return false;
        };
        let Some(known) = entry
            .known
            .as_mut()
            .filter(|known| same_evidence(&known.row, &row))
        else {
            return false;
        };
        known.last_observed = now;
        known.title_issued = now;
        known.row.title = row.title;
        known.row.title_by = row.title_by;
        known.row.auto_title = row.auto_title;
        true
    }

    pub(super) fn listed_since(&self, id: &str, after: u64) -> bool {
        self.0
            .get(id)
            .and_then(Entry::live)
            .and_then(|known| known.listed_issued)
            .is_some_and(|listed| listed > after)
    }

    /// Whether a list page of the watch `epoch` accepted this live row, with
    /// nothing putting the row in doubt since, and no other live row names
    /// its chat.
    pub(super) fn proved(&self, id: &str, epoch: u64) -> bool {
        self.0
            .get(id)
            .and_then(Entry::live)
            .is_some_and(|known| known.accepted == Some(epoch))
            && self.rivals(id).next().is_none()
    }

    /// The other live rows naming the same chat as the row last known at
    /// `id`, whether or not that row is still live.
    fn rivals(&self, id: &str) -> impl Iterator<Item = &str> {
        let row = self.0.get(id).and_then(|entry| entry.known.as_ref());
        self.0.iter().filter_map(move |(other, entry)| {
            (other != id && same_chat(&entry.live()?.row, &row?.row)).then_some(other.as_str())
        })
    }

    pub(super) fn changed(&mut self, id: &str, now: u64) {
        if let Some(known) = self.0.get_mut(id).and_then(|entry| entry.known.as_mut()) {
            known.last_observed = now;
        }
    }

    pub(super) fn absent(
        &self,
        project: Option<&str>,
        seen: &BTreeSet<String>,
        started: u64,
    ) -> Vec<String> {
        self.0
            .iter()
            .filter_map(|(id, entry)| {
                let known = entry.known.as_ref()?;
                (!entry.retired
                    && covers(project, &known.row)
                    && !seen.contains(id)
                    && known.first_observed < started
                    && known.last_observed < started)
                    .then(|| id.clone())
            })
            .collect()
    }

    /// Retire `id` for good. Returns how many live rows name the same chat as
    /// the retired one, or `None` if `id` was already retired.
    pub(super) fn retire(&mut self, id: &str) -> Option<usize> {
        let entry = self.0.entry(id.to_owned()).or_default();
        if std::mem::replace(&mut entry.retired, true) {
            return None;
        }
        // While this row was live, a page that listed another row for the same
        // chat could not say which of the two owns it. Only a page accepted
        // from now on can.
        let rivals: Vec<String> = self.rivals(id).map(str::to_owned).collect();
        for rival in &rivals {
            if let Some(known) = self.0.get_mut(rival).and_then(|e| e.known.as_mut()) {
                known.accepted = None;
            }
        }
        Some(rivals.len())
    }
}

pub(super) fn covers(project: Option<&str>, row: &Row) -> bool {
    project.is_none_or(|project| row.project_id.as_deref() == Some(project))
}

/// Whether two rows of one owner name the same chat. The runner is left out on
/// purpose: every read of a chat and every write to it names only its harness
/// and session, so the service can't tell apart two rows that share the pair,
/// whatever runner each names.
fn same_chat(a: &Row, b: &Row) -> bool {
    a.session == b.session && a.harness == b.harness
}

/// Whether two rows with one ID agree on everything about a session that
/// never changes. Its model isn't among that: the person may change it.
fn same_evidence(a: &Row, b: &Row) -> bool {
    a.session == b.session
        && a.runner == b.runner
        && a.harness == b.harness
        && a.project_id == b.project_id
        && a.folder == b.folder
        && a.own_folder == b.own_folder
        && a.open_request_key == b.open_request_key
        && a.created_at_ms == b.created_at_ms
        && a.persona == b.persona
        && a.persona_version == b.persona_version
        && a.persona_incarnation == b.persona_incarnation
}
