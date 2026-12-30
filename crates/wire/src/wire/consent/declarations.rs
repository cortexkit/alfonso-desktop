use serde_json::{Value, json};

use super::{Conn, Features, features_on, served_time};
use crate::recovery_transfer_card as transfer;

impl Features {
    pub fn features(self, conn: &Conn) -> Vec<&'static str> {
        features_on(self.on(conn))
    }

    pub(super) fn for_recovery(mut self, conn: &Conn) -> Self {
        self.recovery_epoch = self.recovery_epoch.filter(|epoch| {
            matches!(conn,
            Conn::Here(consumer) if *epoch != 0 && *epoch == consumer.current_epoch())
        });
        self
    }

    pub fn recovery(self, conn: &Conn) -> &'static [&'static str] {
        transfer::features(self.for_recovery(conn).recovery_epoch.is_some())
    }

    /// Add the vault's offers without disturbing the features of another kind of card.
    pub fn add_recovery(self, conn: &Conn, params: &mut Value) {
        let extra = self.recovery(conn);
        if extra.is_empty() {
            return;
        }
        let values = params
            .as_object_mut()
            .expect("approval parameters")
            .entry("clientFeatures")
            .or_insert_with(|| json!([]));
        let values = values.as_array_mut().expect("approval feature list");
        for &feature in extra.iter().chain([&served_time::FEATURE]) {
            if !values.iter().any(|value| value == feature) {
                values.push(feature.into());
            }
        }
    }

    pub fn answer_body(self, conn: &Conn, body: &[u8]) -> Vec<u8> {
        if self.recovery(conn).is_empty() {
            return body.to_vec();
        }
        let mut body: Value = serde_json::from_slice(body).expect("encoded approval answer");
        self.add_recovery(conn, &mut body["params"]);
        serde_json::to_vec(&body).expect("approval answer encodes")
    }
}
