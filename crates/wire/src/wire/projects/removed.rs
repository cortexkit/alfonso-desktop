//! The projects the person removed. Agents and Projects keeps a removed
//! project's name, so that what other services still hold of it can be shown
//! by that name rather than by an id.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Op, Request, decode};

pub fn removed() -> Request {
    Request::new(Op::ProjectRemoved, json!({}))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct RemovedProject {
    pub project_id: String,
    /// Absent for a removal from before names were kept with it.
    pub name: Option<String>,
    /// Absent where only the name is known; some builds of Fonsos and Projects
    /// send 0 there, which is no time.
    #[serde(default, deserialize_with = "a_time")]
    pub removed_at_ms: Option<i64>,
}

fn a_time<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<i64>, D::Error> {
    Ok(Option::<i64>::deserialize(value)?.filter(|at| *at > 0))
}

/// The list in its reply, the project removed last first. A row that can't be
/// read is left out and logged; the others still give their names.
pub fn reply(bytes: &[u8]) -> serde_json::Result<Vec<RemovedProject>> {
    #[derive(Deserialize)]
    struct Reply {
        projects: Vec<Value>,
    }
    let rows = decode::<Reply>(bytes)?.projects;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            serde_json::from_value(row)
                .inspect_err(|error| crate::log_line!("project.removed: skipped a row: {error}"))
                .ok()
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use subc_client_rs::CallError;

    use super::*;
    use crate::wire::memories::{Failure, RefusalKind};

    const LIST: &[u8] = fixture_bytes!("project-removed-v1/removed-list.json");
    const EMPTY: &[u8] = fixture_bytes!("project-removed-v1/removed-empty.json");
    const FORBIDDEN: &[u8] = fixture_bytes!("project-removed-v1/removed-caller-forbidden.json");

    #[test]
    fn the_recorded_list_names_each_removed_project_the_last_one_first() {
        let request = removed();
        assert_eq!(request.op(), Op::ProjectRemoved);
        assert_eq!(request.params(), &json!({}));
        let rows = reply(LIST).unwrap();
        let rows: Vec<_> = rows
            .iter()
            .map(|row| (&*row.project_id, row.name.as_deref(), row.removed_at_ms))
            .collect();
        assert_eq!(
            rows,
            [
                ("pj-alpha", Some("Alpha Renamed"), Some(1_700_000_003_000)),
                ("pj-beta", Some("Beta Removed"), Some(1_700_000_002_000)),
                ("pj-gamma", Some("Gamma Removed"), Some(1_700_000_002_000)),
                ("pj-legacy", Some("Legacy timestamp"), None),
            ]
        );
        assert_eq!(reply(EMPTY).unwrap(), []);
    }

    #[test]
    fn a_removal_without_a_real_time_has_none() {
        let list = |at: Value| {
            let row = json!({"project_id": "pj-pearfold", "name": "pearfold", "removed_at_ms": at});
            let rows = reply(&serde_json::to_vec(&json!({"result": {"projects": [row]}})).unwrap());
            rows.unwrap()[0].removed_at_ms
        };
        assert_eq!(list(json!(0)), None);
        assert_eq!(list(Value::Null), None);
        assert_eq!(list(json!(1_798_700_000_000_i64)), Some(1_798_700_000_000));
    }

    /// The recorded refusal is what the connection hands over as the module's
    /// own error. As a reply it must not read as a list without projects.
    #[test]
    fn the_recorded_refusal_is_no_empty_list() {
        assert!(reply(FORBIDDEN).is_err());
        let refused = CallError::Module(serde_json::from_slice(FORBIDDEN).unwrap());
        let Failure::Refused { kind, .. } = Failure::from_call(&refused) else {
            panic!("{refused:?}");
        };
        assert_eq!(kind, RefusalKind::Other("caller_forbidden".into()));
    }

    #[test]
    fn a_row_says_what_it_knows_and_an_unreadable_one_costs_no_other() {
        let mut body: Value = serde_json::from_slice(LIST).unwrap();
        let rows = body["result"]["projects"].as_array_mut().unwrap();
        rows[0].as_object_mut().unwrap().remove("project_id");
        rows[1]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| key == "project_id");
        let rows = reply(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!((&rows[0].name, rows[0].removed_at_ms), (&None, None));
        assert_eq!(rows[1].name.as_deref(), Some("Gamma Removed"));
        assert_eq!(
            (rows[2].name.as_deref(), rows[2].removed_at_ms),
            (Some("Legacy timestamp"), None)
        );
        assert!(
            reply(br#"{"result":{}}"#).is_err(),
            "a reply without its list doesn't say that nothing was removed"
        );
    }
}
