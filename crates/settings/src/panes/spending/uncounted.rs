//! The block at the top of Budgets that names the API keys no spending limit
//! counts. A limit counts a key's calls only once it is known who pays for
//! them, so a key nobody has said this of passes every limit unseen.

use super::money::group_digits;
use crate::wire::spend_limits::{Sent, Status};

pub const TITLE: &str = "Not counted by any limit";
/// A key's button, which opens the dialog where its cost is set.
pub const SAY: &str = "Say how it\u{2019}s paid\u{2026}";
/// In place of the button on a key kept on another computer, whose cost is
/// set there: with that computer's name, when one is known.
pub fn say_there(computer: Option<&str>) -> String {
    let computer = computer.unwrap_or("another computer");
    format!("Say how it\u{2019}s paid on {computer}.")
}

/// Under the keys.
pub const WHY: &str = "Limits count a key\u{2019}s calls only once it is known who pays for them.";

/// How many keys the block names before it only counts the rest.
const NAMED: usize = 3;

/// One key, as the block names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// The vault's id for it.
    pub id: String,
    pub name: String,
    /// "12 calls this month".
    pub calls: String,
}

/// What the block says. There is none while every key is counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uncounted {
    /// The first few, most calls first.
    pub keys: Vec<Key>,
    /// "and 4 more keys", when there are more than the block names.
    pub more: Option<String>,
}

/// The block for `status`. `name` is what Sign-ins & keys calls a key, none
/// for one it doesn't list, which then goes by its id in words.
pub fn uncounted(status: &Status, name: impl Fn(&str) -> Option<String>) -> Option<Uncounted> {
    let Sent::Read(listed) = &status.unknown_payer else {
        return None;
    };
    let keys: Vec<Key> = listed
        .items
        .iter()
        .take(NAMED)
        .map(|key| Key {
            name: name(&key.credential_id).unwrap_or_else(|| key.id_words()),
            calls: match key.calls_this_month {
                1 => "1 call this month".into(),
                calls => format!("{} calls this month", group_digits(&calls.to_string())),
            },
            id: key.credential_id.clone(),
        })
        .collect();
    (!keys.is_empty()).then(|| Uncounted {
        more: match listed.items.len() - keys.len() {
            0 => None,
            1 => Some("and 1 more key".into()),
            more => Some(format!("and {more} more keys")),
        },
        keys,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::wire::spend_limits::status_reply;

    /// The recorded reply with one key, its list replaced by one key for
    /// each of `calls`.
    fn status(calls: &[u64]) -> Status {
        let mut exchange: Value = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/budget-unknown-payer-v1/one-key.json"
        ))
        .unwrap();
        exchange["reply"]["result"]["unknown_payer"] = calls
            .iter()
            .enumerate()
            .map(|(at, calls)| {
                json!({"credential_id": format!("apikey:key-{at}:work"), "calls_this_month": calls})
            })
            .collect();
        status_reply(&serde_json::to_vec(&exchange["reply"]).unwrap())
            .unwrap()
            .0
    }

    #[test]
    fn it_names_three_keys_and_counts_the_rest() {
        let said = |calls: &[u64]| {
            let said = uncounted(&status(calls), |_| None).expect("a key is not counted");
            (said.keys.len(), said.more)
        };
        assert_eq!(said(&[9, 8, 7]), (3, None));
        assert_eq!(said(&[9, 8, 7, 6]), (3, Some("and 1 more key".into())));
        assert_eq!(
            said(&[9, 8, 7, 6, 5, 4, 3]),
            (3, Some("and 4 more keys".into()))
        );
    }

    #[test]
    fn a_key_goes_by_its_listed_name_or_else_its_id_in_words() {
        let said = uncounted(&status(&[1204, 1]), |id| {
            (id == "apikey:key-0:work").then(|| "Listed".to_owned())
        })
        .unwrap();
        let words: Vec<_> = said
            .keys
            .iter()
            .map(|key| (key.name.as_str(), key.calls.as_str()))
            .collect();
        assert_eq!(
            words,
            [
                ("Listed", "1,204 calls this month"),
                ("key-1 work", "1 call this month"),
            ]
        );
    }

    #[test]
    fn a_key_kept_elsewhere_says_where_its_cost_is_set() {
        assert_eq!(
            say_there(Some("Workshop")),
            "Say how it\u{2019}s paid on Workshop."
        );
        assert_eq!(
            say_there(None),
            "Say how it\u{2019}s paid on another computer."
        );
    }

    #[test]
    fn nothing_is_said_without_a_key_to_name() {
        let mut status = status(&[]);
        assert_eq!(uncounted(&status, |_| None), None);
        for member in [Sent::Absent, Sent::Unreadable] {
            status.unknown_payer = member;
            assert_eq!(uncounted(&status, |_| None), None);
        }
    }
}
