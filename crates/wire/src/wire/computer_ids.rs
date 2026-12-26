//! Which computer is which: Connected Devices knows a computer by the id of
//! its pairing key, and every module that says where a Fonso lives knows it by
//! its machine id. `callosum.computers_read` has both ids of this computer and
//! of each one paired with it, also of one that this app has no connection to.
//!
//! It has no watch, so the app reads it over each new connection, after each
//! change in the list of paired devices, and once for each machine id that
//! turns up in a Fonso's place and isn't in the last answer
//! ([`Reads::due`]).

use std::collections::BTreeSet;
use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::SubcConsumer;

use super::ask_again::AskAgain;
use super::{Op, call_options, request};

/// One computer, by both of its ids.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Row {
    #[serde(rename = "machine_id")]
    pub machine: String,
    pub fingerprint: String,
    /// The name Connected Devices gives it; absent where it knows none.
    #[serde(default)]
    pub name: Option<String>,
}

/// The computers whose two ids Connected Devices knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ids {
    pub here: Option<Row>,
    /// The computers paired with this one.
    pub paired: Vec<Row>,
}

impl Ids {
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.here.iter().chain(&self.paired)
    }
}

/// Reads a reply. A row this app can't read is left out, with a line that says
/// so, and so are two with one machine id: nothing says which of them it is.
pub fn ids(bytes: &[u8]) -> Result<(Ids, Vec<String>), String> {
    let reply: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("the ids of computers this app cannot read: {error}"))?;
    let reply = reply.get("result").unwrap_or(&reply);
    let listed = reply
        .get("computers")
        .and_then(Value::as_array)
        .ok_or("the ids of computers without a list")?;
    let mut unreadable = Vec::new();
    let mut read = |value: &Value| match Row::deserialize(value) {
        Ok(row) if !row.machine.is_empty() && !row.fingerprint.is_empty() => Some(row),
        _ => {
            unreadable.push(format!("a computer's ids this app cannot read: {value}"));
            None
        }
    };
    let here = reply.get("self").and_then(&mut read);
    let mut paired: Vec<Row> = listed.iter().filter_map(read).collect();
    let mut seen = BTreeSet::new();
    let twice: BTreeSet<String> = here
        .iter()
        .chain(&paired)
        .filter(|row| !seen.insert(row.machine.clone()))
        .map(|row| row.machine.clone())
        .collect();
    paired.retain(|row| !twice.contains(&row.machine));
    let here = here.filter(|row| !twice.contains(&row.machine));
    Ok((Ids { here, paired }, unreadable))
}

/// Asks this computer's Connected Devices.
pub async fn read(consumer: &SubcConsumer) -> Result<(Ids, Vec<String>), String> {
    let (target, identity, body) = request(Op::CallosumComputersRead, &json!({}));
    super::call(consumer, target, identity, body, call_options())
        .await
        .map_err(|error| error.to_string())
        .and_then(|bytes| ids(&bytes))
}

/// When the ids are read.
#[derive(Debug, Default)]
pub struct Reads {
    /// The connection they were last asked over.
    link: Option<u64>,
    wanted: bool,
    /// The machine ids that a read has already looked for in vain.
    missed: BTreeSet<String>,
    again: AskAgain<(), Instant>,
}

impl Reads {
    /// Something in the list of paired devices changed.
    pub fn changed(&mut self) {
        self.wanted = true;
    }

    /// Whether to read now, over the connection `link`, with `unknown` the
    /// machine ids that places name and nothing translates. The caller asks
    /// only while no read is on its way.
    pub fn due(&mut self, link: u64, unknown: BTreeSet<String>, now: Instant) -> bool {
        if self.link != Some(link) {
            self.link = Some(link);
            self.wanted = true;
            self.missed.clear();
            self.again.clear();
        }
        self.missed.retain(|machine| unknown.contains(machine));
        if !unknown.is_subset(&self.missed) {
            self.missed = unknown;
            self.wanted = true;
        }
        if !(self.wanted || self.again.is_due(&(), now)) {
            return false;
        }
        self.wanted = false;
        self.again.begin(&());
        true
    }

    pub fn answered(&mut self, ok: bool, now: Instant) {
        if ok {
            self.again.answered(&());
        } else {
            self.again.failed((), now);
        }
    }

    /// When a read that failed goes again.
    pub fn again_at(&self) -> Option<Instant> {
        self.again.next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const HOME: [&str; 2] = [
        "11111111111111111111111111111111",
        "8faeadd8c23bc1ef227b41daafb525ba",
    ];
    const DESK: [&str; 2] = [
        "22222222222222222222222222222222",
        "75877bb41d393b5fb8455ce60ecd8dda",
    ];
    const UNNAMED: [&str; 2] = [
        "33333333333333333333333333333333",
        "648aa5c579fb30f38af744d97d6ec840",
    ];

    fn reply(name: &str) -> Vec<u8> {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/computers-read-v1.4/cases.json"
        ))
        .unwrap();
        let cases = cases.get("cases").unwrap_or(&cases).as_array().unwrap();
        let case = cases.iter().find(|case| case["name"] == name).unwrap();
        serde_json::to_vec(&case["reply"]).unwrap()
    }

    fn row([machine, fingerprint]: [&str; 2], name: Option<&str>) -> Row {
        Row {
            machine: machine.into(),
            fingerprint: fingerprint.into(),
            name: name.map(str::to_owned),
        }
    }

    #[test]
    fn a_reply_gives_both_ids_of_every_computer_bare_or_wrapped() {
        let bare = reply("all");
        let wrapped = json!({"result": serde_json::from_slice::<Value>(&bare).unwrap()});
        for bytes in [bare, serde_json::to_vec(&wrapped).unwrap()] {
            let (ids, unreadable) = ids(&bytes).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            assert_eq!(ids.here, Some(row(HOME, Some("Home Desk"))));
            assert_eq!(
                ids.paired,
                [row(DESK, Some("Work Desk")), row(UNNAMED, None)]
            );
        }
        // Rows that say more, as other callers get them, read the same.
        assert_eq!(ids(&reply("engram_account")).unwrap().0.paired.len(), 2);
        assert!(ids(&reply("refused")).is_err());
    }

    #[test]
    fn a_machine_id_that_comes_twice_is_nobodys_and_a_bad_row_costs_no_other() {
        let twice = json!({
            "self": {"machine_id": HOME[0], "fingerprint": HOME[1]},
            "computers": [
                {"machine_id": DESK[0], "fingerprint": DESK[1], "name": "Work Desk"},
                {"machine_id": DESK[0], "fingerprint": UNNAMED[1], "name": "Old Desk"},
                {"machine_id": 4},
                {"machine_id": UNNAMED[0], "fingerprint": UNNAMED[1]},
            ],
        });
        let (ids, unreadable) = ids(&serde_json::to_vec(&twice).unwrap()).unwrap();
        assert_eq!(ids.here, Some(row(HOME, None)));
        assert_eq!(ids.paired, [row(UNNAMED, None)]);
        assert_eq!(unreadable.len(), 1);
    }

    #[test]
    fn they_are_read_over_each_connection_after_a_change_and_once_for_an_unknown_machine() {
        let none = BTreeSet::new;
        let one = |machine: &str| BTreeSet::from([machine.to_owned()]);
        let now = Instant::now();
        let mut reads = Reads::default();
        assert!(reads.due(1, none(), now), "the first connection");
        reads.answered(true, now);
        assert!(!reads.due(1, none(), now));
        assert!(reads.due(1, one(DESK[0]), now), "a machine nobody knows");
        reads.answered(true, now);
        assert!(!reads.due(1, one(DESK[0]), now), "asked for it already");
        assert!(reads.due(1, one(UNNAMED[0]), now), "another one");
        reads.answered(true, now);
        reads.changed();
        assert!(reads.due(1, one(UNNAMED[0]), now), "the devices changed");
        reads.answered(true, now);
        assert!(reads.due(2, one(UNNAMED[0]), now), "a new connection");
        reads.answered(false, now);
        assert!(!reads.due(2, one(UNNAMED[0]), now), "it waits first");
        let next = reads.again_at().unwrap();
        assert!(next >= now + Duration::from_secs(30));
        assert!(reads.due(2, one(UNNAMED[0]), next));
        assert!(!reads.due(2, one(UNNAMED[0]), next), "one at a time");
    }
}
