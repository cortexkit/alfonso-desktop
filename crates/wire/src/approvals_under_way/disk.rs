//! A disk for tests: what was saved last, which a second app can start from.

use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::{Store, UnderWay, Written};

#[derive(Clone, Default)]
pub struct Disk(Arc<Mutex<Option<Vec<u8>>>>);

impl Store for Disk {
    fn save(&self, bytes: Vec<u8>) {
        *self.0.lock().unwrap() = Some(bytes);
    }

    fn written(&self) -> Written {
        Box::pin(std::future::ready(()))
    }
}

impl Disk {
    /// What an app that starts now reads from this disk.
    pub fn start(&self, now_ms: i64) -> UnderWay {
        let held = self.0.lock().unwrap().clone();
        UnderWay::open(held.as_deref(), now_ms, Box::new(self.clone()))
    }

    /// The entries as the file holds them.
    pub fn entries(&self) -> Vec<Value> {
        let held = self.0.lock().unwrap();
        held.as_deref().map_or_else(Vec::new, |bytes| {
            serde_json::from_slice(bytes).expect("a list of entries")
        })
    }

    /// The kind and the stage of each entry.
    pub fn stages(&self) -> Vec<(String, String)> {
        let entries = self.entries();
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        entries
            .iter()
            .map(|entry| (text(&entry["kind"]), text(&entry["stage"])))
            .collect()
    }

    /// Another program writes the file.
    pub fn plant(&self, entries: &[Value]) {
        *self.0.lock().unwrap() = Some(serde_json::to_vec(entries).unwrap());
    }
}
