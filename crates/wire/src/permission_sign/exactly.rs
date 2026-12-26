//! Whether a permission that Service Connections prepared is exactly the one
//! that was asked for: for that Fonso, with those rows, no more and no fewer.
//! What isn't goes no further, so that it is neither shown nor signed.

use std::collections::BTreeMap;

use cingulate_grant::Holder;
use serde_json::{Value, json};

use crate::grant_review::{Decision, ListedGrant, ResourceKind, SubjectKind};

/// The Fonso that a new permission is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fonso {
    pub id: String,
    /// Its name, as this app knows it. Without one its id stands in the
    /// sentences.
    pub name: Option<String>,
}

/// One row that was asked for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Row<'a> {
    /// What the Fonso may use: a plugin's package, or one account of it.
    pub(super) subject: (SubjectKind, &'a str),
    /// Where it may go, such as one address; none when the permission doesn't
    /// limit that.
    pub(super) resource: Option<(ResourceKind, &'a str)>,
    /// The one thing it may do; none where the request leaves that to the
    /// service, and the sentence says what it is.
    pub(super) action: Option<&'a str>,
}

impl Row<'_> {
    fn is(&self, row: &cingulate_grant::Row) -> bool {
        let subject = row.subject();
        let resource = row.resource().map(|one| (one.kind, one.key.as_str()));
        let acts = self.action.is_none_or(|action| {
            matches!(row.actions(), [only] if only.id == action) && row.groups().is_empty()
        });
        (subject.kind, subject.id.as_str()) == self.subject
            && subject.destination.is_none()
            && resource == self.resource
            && row.methods().is_none()
            && acts
    }
}

/// The names an answer gave, each by what it names: the member of the answer
/// that held it, and the id.
pub(super) type Named = BTreeMap<(&'static str, String), String>;

/// The permission in `entry`, when `issuer` gives it for good, it lets `fonso`
/// do what `rows` say and nothing else, and it counts on exactly the computers
/// that `reply` names.
pub(super) fn checked(
    issuer: &str,
    fonso: &Fonso,
    rows: &[Row<'_>],
    entry: &Value,
    reply: &Value,
) -> Option<(ListedGrant, Named)> {
    let mut entry = entry.clone();
    let shown = entry
        .pointer_mut("/card/rows")
        .and_then(Value::as_array_mut);
    for row in shown.into_iter().flatten() {
        // The Fonso is called what this app calls it.
        let holder = match &fonso.name {
            Some(name) => json!({"id": fonso.id, "name": name, "name_source": "directory"}),
            None => Value::Null,
        };
        row.as_object_mut()?.insert("holder".into(), holder);
    }
    let grant = ListedGrant::decode(&entry)
        .inspect_err(|error| log_line!("a prepared permission can't be read: {error:?}"))
        .ok()?;
    let payload = &grant.payload;
    let own = |row: &cingulate_grant::Row| {
        matches!(row.holder(),
            Holder::Agent { agent_id, workers: None } if *agent_id == fonso.id)
    };
    let there = payload.rows();
    let same = there.len() == rows.len()
        && there.iter().all(own)
        && rows
            .iter()
            .all(|asked| there.iter().any(|row| asked.is(row)))
        && (there.iter()).all(|row| rows.iter().any(|asked| asked.is(row)));
    let named = reply["computers"].as_object()?;
    let computers = payload.computers();
    let alone = payload.issuer() == issuer
        && payload.decision() == Decision::Use
        && payload.expires_at_ms().is_none()
        && payload.replaces().is_empty()
        && computers.len() == named.len()
        && computers.iter().all(|id| named.contains_key(id));
    if !(same && alone) {
        return None;
    }
    let mut names = Named::new();
    for of in ["names", "subject_names"] {
        for (id, name) in reply[of].as_object().into_iter().flatten() {
            names.insert((of, id.clone()), name.as_str()?.to_owned());
        }
    }
    for (id, computer) in named {
        let name = computer["name"].as_str().unwrap_or_default();
        names.insert(("computers", id.clone()), name.to_owned());
    }
    Some((grant, names))
}

#[cfg(test)]
mod tests;
