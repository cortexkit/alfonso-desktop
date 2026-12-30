//! Other computers an account knows but Connected Devices has not met yet.

use crate::account_login::devices_list::Read;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Stable row identity; never part of a visible or spoken label.
    pub key_id: String,
    pub name: String,
}

pub const SUMMARY: &str = "In your account, not connected yet";
pub const CONNECT: &str = "Connect…";

impl Row {
    pub fn title(&self) -> String {
        format!("Connect {}", self.name)
    }

    pub fn instructions(&self) -> String {
        format!("On {}, run this:", self.name)
    }
}

pub fn rows(read: Read, app_account: Option<&str>) -> Vec<Row> {
    let Read::Listed { account, computers } = read else {
        return Vec::new();
    };
    if app_account.is_some_and(|id| id != account) {
        return Vec::new();
    }
    let mut rows: Vec<_> = computers
        .into_iter()
        .filter(|machine| !machine.this_computer && machine.connected == Some(false))
        .map(|machine| Row {
            key_id: machine.key_id,
            name: if machine.name.trim().is_empty() {
                super::UNNAMED.into()
            } else {
                machine.name
            },
        })
        .collect();
    // Namesakes stay separate. A stable tie-breaker keeps them in place when
    // the service returns the same computers in a different order.
    rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.key_id.clone()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account_login::devices_list::{Computer, Refusal};
    use crate::panes::computers::{Notice, View, view};
    use crate::wire::computers::{Candidates, Computers};

    fn computer(key: &str, name: &str, connected: Option<bool>, here: bool) -> Computer {
        Computer {
            key_id: key.into(),
            name: name.into(),
            this_computer: here,
            added_at_ms: 10,
            last_used_at_ms: Some(20),
            connected,
            pairing_fingerprint: connected.filter(|&yes| yes).map(|_| "fingerprint".into()),
            connected_name: Some("Paired name".into()),
        }
    }

    fn listed(computers: Vec<Computer>) -> Read {
        Read::Listed {
            account: "one".into(),
            computers,
        }
    }

    #[test]
    fn names_only_other_explicitly_unconnected_computers_and_keeps_namesakes() {
        let rows = rows(
            listed(vec![
                computer("last", "Zebra", Some(false), false),
                computer("already", "Attic", Some(true), false),
                computer("unknown", "Kitchen", None, false),
                computer("local", "Office", Some(false), true),
                computer("one", "Attic", Some(false), false),
                computer("two", "Attic", Some(false), false),
            ]),
            Some("one"),
        );
        assert_eq!(
            rows.iter()
                .map(|one| (one.key_id.as_str(), one.name.as_str()))
                .collect::<Vec<_>>(),
            [("one", "Attic"), ("two", "Attic"), ("last", "Zebra"),]
        );
        assert_eq!(SUMMARY, "In your account, not connected yet");
        assert_eq!(CONNECT, "Connect…");
        assert_eq!(rows[0].title(), "Connect Attic");
        assert_eq!(rows[0].instructions(), "On Attic, run this:");
        assert_eq!(super::super::LOGIN_COMMAND, "ck account login --pair");
    }

    #[test]
    fn a_row_replaces_a_successful_empty_notice_but_not_an_unanswered_read() {
        let mut held = Computers::default();
        let rows = rows(
            listed(vec![computer("one", "Attic", Some(false), false)]),
            None,
        );
        assert!(matches!(
            view(&held, None::<()>, &rows),
            View::Column {
                message: Some(Notice::Reading),
                ..
            }
        ));
        held.apply_read(Ok((
            Candidates {
                registry: "synced".into(),
                automatic_shares: None,
                devices: Vec::new(),
            },
            Vec::new(),
        )));
        assert!(matches!(
            view(&held, None::<()>, &[]),
            View::Notice(Notice::Empty)
        ));
        assert!(matches!(
            view(&held, None::<()>, &rows),
            View::Column { message: None, .. }
        ));
    }

    #[test]
    fn no_rows_for_a_different_account_or_an_unsuccessful_list() {
        assert!(
            rows(
                listed(vec![computer("one", "Attic", Some(false), false)]),
                Some("two")
            )
            .is_empty()
        );
        for read in [
            Read::Unsupported,
            Read::Unreadable,
            Read::Refused(Refusal {
                code: "not_signed_in".into(),
                message: "not signed in".into(),
            }),
        ] {
            assert!(rows(read, None).is_empty());
        }
    }
}
