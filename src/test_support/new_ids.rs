//! Recorded answers for projects and workspaces that the app makes. The app
//! puts a random part behind each new id, so an answer is given back with the
//! id that was sent in place of the recorded one.

use std::collections::HashMap;

use serde_json::Value;

/// Whether `id` is `named` with a random part behind it, as every new project
/// and workspace has.
pub(crate) fn is_new_id(id: &Value, named: &str) -> bool {
    let own = id
        .as_str()
        .and_then(|id| id.strip_prefix(named)?.strip_prefix('-'));
    own.is_some_and(|own| own.len() == 8 && own.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The new ids sent so far, each by the id a recording has for it.
#[derive(Default)]
pub(crate) struct NewIds(HashMap<String, String>);

impl NewIds {
    /// `reply`, an answer to a request with `params` or to a later one, with
    /// the ids that were sent.
    pub(crate) fn answer(&mut self, params: &Value, reply: &[u8]) -> Vec<u8> {
        self.note(params);
        if self.0.is_empty() {
            return reply.to_vec();
        }
        let mut words = String::from_utf8(reply.to_vec()).expect("an answer in JSON");
        for (recorded, sent) in &self.0 {
            words = words.replace(&format!("\"{recorded}\""), &format!("\"{sent}\""));
        }
        words.into_bytes()
    }

    /// Remembers the new ids in `params`, for later answers.
    pub(crate) fn note(&mut self, params: &Value) {
        match params {
            Value::String(id) => {
                let named = id.rsplit_once('-').map(|(named, _)| named);
                let new = |named: &&str| {
                    (named.starts_with("pj-") || named.starts_with("wk-"))
                        && is_new_id(params, named)
                };
                if let Some(named) = named.filter(new) {
                    self.0.insert(named.to_owned(), id.clone());
                }
            }
            Value::Array(all) => all.iter().for_each(|one| self.note(one)),
            Value::Object(all) => all.values().for_each(|one| self.note(one)),
            _ => {}
        }
    }
}
