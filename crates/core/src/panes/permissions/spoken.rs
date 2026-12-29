//! What a screen reader hears of the rows and their buttons. It reads one
//! thing at a time, so a row says whose permission it is, which only the
//! heading over it shows, and a button says which permission it is about.

use super::everywhere::{NOT_ALLOWED, NOT_ALLOWED_LOCKED, Standing};
use super::{ComputerLine, Notice, Row, answered_line};
use crate::clock::Zone;
use crate::spoken;

impl Row {
    /// The permission as a button names it: "Send email with Gmail for Cedar".
    pub fn called(&self) -> String {
        let called = format!("{} for {}", self.what(), self.holder);
        match &self.there {
            Some(place) => format!("{called} on {}", place.name),
            None => called,
        }
    }

    /// The row's name: "Send email with Gmail, Cedar". A row that gives
    /// nothing now, because it is a "no" or waits for the person, says so.
    pub fn name(&self) -> String {
        let standing = self.standing.as_ref().map(|standing| match standing {
            Standing::Waiting { line, .. }
            | Standing::Stopped { line, .. }
            | Standing::NoThere { line } => line.as_str(),
            Standing::No => NOT_ALLOWED,
            Standing::NoLocked => NOT_ALLOWED_LOCKED,
        });
        let state = standing.or(self.refusal);
        let what = self.what();
        let what = what.trim_end_matches(',');
        [Some(what), Some(&self.holder), state, self.only.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn what(&self) -> String {
        if !self.alike {
            return self.subject.clone();
        }
        // An email rule's scope has a line for each address and one for its
        // connection's id, which nobody wants read out.
        let lines: Vec<&str> = self.scope.lines().collect();
        let scope = match lines.as_slice() {
            [_, rest @ ..] if !rest.is_empty() => rest
                .iter()
                .filter(|line| !line.starts_with("Connection"))
                .copied()
                .collect::<Vec<_>>()
                .join(", "),
            _ => self.scope.clone(),
        };
        format!("{}, {scope},", self.subject)
    }

    /// The button that opens the permission this one is stopped by.
    pub fn stopped(&self, line: &str) -> String {
        spoken::about(line, &self.called(), sentences::Language::English)
    }

    /// The control that unfolds the row's computers, whose words are `line`:
    /// "2 computers, Send email with Gmail for Cedar, collapsed".
    pub fn unfolds(&self, line: &str, expanded: bool) -> String {
        let line = line.trim_end_matches('.');
        format!("{line}, {}, {}", self.called(), super::card::fold(expanded))
    }
}

impl ComputerLine {
    /// The name of a computer's row under an unfolded permission.
    pub fn spoken(&self, zone: Zone) -> String {
        let answered = answered_line(self.answered_at, zone);
        [
            Some(self.name.as_str()),
            self.this_computer,
            Some(self.word),
            answered.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
    }
}

impl Notice {
    /// The name of a removal's notice.
    pub fn spoken(&self) -> String {
        format!("{}, {}, {}", self.subject, self.scope, self.sentence)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::{List, tests::list_of};
    use crate::wire::health::ModuleNames;
    use crate::wire::permissions::{self, Permissions};

    /// The list of two holders' permissions, one with two of the same kind.
    fn list() -> List {
        let grant = |id: &str, holder: &str, subject: &str, scope: &str| {
            json!({"id": id, "module": "plexus", "granted_at_ms": 1, "scope_label": scope, "subject_label": subject,
                "holder": {"kind": "module", "module_id": holder, "label": holder}})
        };
        let mut held = Permissions::default();
        held.inventory = Some(permissions::tests::inventory_of_reply(&json!({
            "version": "v",
            "modules": [{"module": "plexus", "status": "ok", "grants": [
                grant("a", "Cedar", "Send email with Gmail", "To anyone"),
                grant("b", "Marble", "Open websites", "Example.com"),
                grant("c", "Marble", "Open websites", "Example.net"),
            ]}],
        })));
        list_of(&held, None)
    }

    #[test]
    fn a_row_and_its_button_say_the_permission_and_its_holder() {
        let row = &list().given[0].rows[0];
        assert_eq!(row.name(), "Send email with Gmail, Cedar");
        assert_eq!(row.called(), "Send email with Gmail for Cedar");
    }

    /// Nothing names a Fonso by its id, neither the heading over the row nor
    /// the row's own name.
    #[test]
    fn an_agent_without_a_name_is_a_fonso() {
        let mut held = Permissions::default();
        held.inventory = Some(permissions::tests::inventory_of_reply(&json!({
            "version": "v",
            "modules": [{"module": "plexus", "status": "ok", "grants": [
                {"id": "a", "module": "plexus", "granted_at_ms": 1,
                    "scope_label": "To anyone", "subject_label": "Send email",
                    "holder": {"kind": "agent", "agent_id": "agent-0f3c"}},
            ]}],
        })));
        let group = &list_of(&held, None).given[0];
        assert_eq!(group.name, "A Fonso");
        assert_eq!(group.rows[0].called(), "Send email for A Fonso");
        assert_eq!(group.rows[0].name(), "Send email, A Fonso");
    }

    /// A module that leaves the time out sends none, which would read as 1970.
    #[test]
    fn a_time_the_module_left_out_isnt_shown() {
        const NOW: i64 = 1_798_000_000_000;
        let detail = |at: Option<i64>| {
            let mut grant = json!({"id": "a", "module": "plexus", "scope_label": "To anyone",
                "subject_label": "Send email", "holder": {"kind": "agent", "agent_id": "a"}});
            if let Some(at) = at {
                grant["granted_at_ms"] = json!(at);
            }
            let inventory = permissions::tests::inventory_of_reply(&json!({
                "version": "v",
                "modules": [{"module": "plexus", "status": "ok", "grants": [grant]}],
            }));
            super::super::detail(&inventory.grants[0], &ModuleNames::default(), NOW, None)
        };
        let without = "Until revoked \u{b7} kept by Service Connections";
        assert_eq!(detail(None), without);
        assert_eq!(detail(Some(0)), without);
        assert_eq!(
            detail(Some(NOW - 5 * 86_400_000)),
            "Until revoked \u{b7} granted 5d ago \u{b7} kept by Service Connections"
        );
    }

    #[test]
    fn two_permissions_of_one_holder_for_one_thing_are_told_apart_by_scope() {
        let rows = &list().given[1].rows;
        assert_eq!(rows[0].called(), "Open websites, Example.com, for Marble");
        assert_eq!(rows[1].called(), "Open websites, Example.net, for Marble");
        assert_eq!(rows[1].name(), "Open websites, Example.net, Marble");
    }
}
