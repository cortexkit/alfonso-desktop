//! Stands in for the samples of chats in a build without the app's tooling.
//! The sample scenes are compiled there, too, but nothing can show one, so their
//! chats hold nothing.

use alfonso_chat::rows::steps::Thing;
use alfonso_core::clock::Zone;
use serde_json::Value;

use super::{Data, Failure, Key};

pub(crate) struct Sample;

impl Sample {
    pub(crate) fn of_page(_: &Value) -> Self {
        Self
    }

    pub(crate) fn waits(&mut self, _: &[Value]) -> Value {
        Value::Null
    }

    pub(crate) fn knows(&mut self, _: &Value) -> Value {
        Value::Null
    }

    pub(crate) fn things_at(&self, _: i64, _: Zone) -> Vec<Thing> {
        Vec::new()
    }
}

impl Data {
    pub(crate) fn hold_chat_list(&mut self, _: &Key, _: &Sample) {}

    pub(crate) fn hold_chat_list_at(&mut self, _: &Key, _: &Sample, _: i64) {}

    pub(crate) fn refuse_chat_list(&mut self, _: &Key, _: Failure) {}
}
