use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::{key_store::KeyItem, secrets::CustodyItems};

mod fake;

const ACCOUNT: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
const CONTEXT: &str = "fixture-sign-in-context";

fn jwt(claims: Value) -> String {
    format!("e30.{}.fixture", URL_SAFE_NO_PAD.encode(claims.to_string()))
}

fn input(claims: Value, name: &str, age: Duration) -> JoinInput {
    JoinInput::new(
        jwt(claims),
        CONTEXT.into(),
        Instant::now() - age,
        JoinPlatform::Linux,
        name.into(),
    )
}

fn valid_input() -> JoinInput {
    input(json!({"account_id": ACCOUNT}), "Desktop", Duration::ZERO)
}

struct Fixture {
    _dir: TempDir,
    store: Arc<FedStore>,
    items: CustodyItems,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let item = |name| Arc::new(KeyItem::mock(name));
        Self {
            store: Arc::new(FedStore::open(dir.path().join("fed.sqlite")).unwrap()),
            items: CustodyItems {
                device_key: item("key"),
                token: item("token"),
                pending: item("pending"),
                transition: item("transition"),
                leave_marker: item("marker"),
            },
            _dir: dir,
        }
    }
}

mod dev;
