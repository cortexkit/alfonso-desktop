//! The Credential Vault and Connected Devices of one computer in a window
//! test, as far as they bear on the second key. The key lies in a store in
//! memory, and what each says is what `approver-tap-key-v1` and
//! `tap-key-vectors-v1.0` record.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use alfonso_approval_key::memory::MemoryStore;
use alfonso_core::approval_registration::fingerprint;
use alfonso_core::wire::paired_approval::local::LocalPlan;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::super::here::{Call, HereLink, Step};
use super::super::store::{VaultLink, test_vault_signature};

pub(crate) struct Services {
    /// The approval key's fingerprint, which the statement names.
    first: String,
    second: MemoryStore,
    /// The approval key, where the vault keeps that one, too.
    kept: Option<MemoryStore>,
    /// The vault is from before the second key's statement.
    pub(crate) older: AtomicBool,
    /// How often this vault asked the person.
    questions: AtomicUsize,
    epoch: u64,
    made: Mutex<bool>,
    registered: Mutex<Option<String>>,
    calls: Mutex<Vec<&'static str>>,
    /// What an operation answers in place of doing its work.
    instead: Mutex<BTreeMap<&'static str, Value>>,
}

impl Services {
    pub(crate) fn new(first: String, epoch: u64) -> Arc<Self> {
        Self::with(first, None, epoch)
    }

    /// The services of a computer whose vault keeps the approval key, and
    /// that key's public half.
    pub(crate) fn keeping_both(epoch: u64) -> (Arc<Self>, Vec<u8>) {
        let kept = MemoryStore::default();
        let public = test_vault_signature(&kept, b"").1;
        let first = hex::encode(fingerprint(&public));
        (Self::with(first, Some(kept), epoch), public)
    }

    fn with(first: String, kept: Option<MemoryStore>, epoch: u64) -> Arc<Self> {
        Arc::new(Self {
            first,
            second: MemoryStore::default(),
            kept,
            older: AtomicBool::default(),
            questions: AtomicUsize::default(),
            epoch,
            made: Mutex::default(),
            registered: Mutex::default(),
            calls: Mutex::default(),
            instead: Mutex::default(),
        })
    }

    /// The second key is made and counts here, as after the first everyday
    /// permission.
    pub(crate) fn set_up(&self) {
        *self.made.lock().unwrap() = true;
        *self.registered.lock().unwrap() = Some(self.fingerprint());
    }

    /// Has `op` answer `reply` from now on.
    pub(crate) fn answers(&self, op: &'static str, reply: Value) {
        self.instead.lock().unwrap().insert(op, reply);
    }

    /// Has `op` refuse with `code`.
    pub(crate) fn refuses(&self, op: &'static str, code: &str) {
        let error = json!({"result": {"error": {"class": "permanent", "code": code}}});
        self.answers(op, error);
    }

    /// The operations asked since the last look.
    pub(crate) fn asked(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }

    pub(crate) fn questions(&self) -> usize {
        self.questions.load(Ordering::Relaxed)
    }

    /// Whether this call has a member the vault doesn't know. It refuses that
    /// before it asks anybody, in a frame of its own.
    fn refuses_unread(&self, op: &str, params: &Value) -> bool {
        op == "approver.sign"
            && self.older.load(Ordering::Relaxed)
            && params.get("tap_statement_b64url").is_some()
    }

    fn key(&self) -> Vec<u8> {
        test_vault_signature(&self.second, b"").1
    }

    /// The second key's fingerprint.
    pub(crate) fn fingerprint(&self) -> String {
        hex::encode(fingerprint(&self.key()))
    }

    fn held(&self) -> Value {
        if !*self.made.lock().unwrap() {
            return json!({"result": {"state": "none"}});
        }
        let public = URL_SAFE_NO_PAD.encode(self.key());
        let statement = format!(
            r#"{{"approval_key_fingerprint":"{}","tap_public_key_b64url":"{public}","v":"ck-tap-key/v1"}}"#,
            self.first
        );
        let own = test_vault_signature(&self.second, statement.as_bytes()).0;
        json!({"result": {
            "state": "held",
            "public_key_b64url": public,
            "statement_b64url": URL_SAFE_NO_PAD.encode(statement),
            "tap_key_signature_b64url": URL_SAFE_NO_PAD.encode(own),
        }})
    }

    /// What the operation `op` answers; none for one that has nothing to do
    /// with the second key.
    pub(crate) fn answer(&self, op: &'static str, params: &Value) -> Option<Value> {
        let known = op.contains("tap_") || op == "approver.sign";
        if !known {
            return None;
        }
        self.calls.lock().unwrap().push(op);
        if op == "approver.sign" {
            self.questions.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(instead) = self.instead.lock().unwrap().get(op) {
            return Some(instead.clone());
        }
        let registration = |key: &Option<String>| match key {
            Some(key) => json!({"registered": true, "registered_at_ms": 1, "fingerprint": key}),
            None => json!({"registered": false}),
        };
        Some(match op {
            "approver.tap_key_status" => self.held(),
            "approver.tap_key_create" => {
                *self.made.lock().unwrap() = true;
                self.held()
            }
            "approver.tap_sign" => {
                let text = params["input_b64url"].as_str().unwrap();
                let text = URL_SAFE_NO_PAD.decode(text).unwrap();
                let signature = test_vault_signature(&self.second, &text).0;
                json!({"result": {"signature_b64url": URL_SAFE_NO_PAD.encode(signature)}})
            }
            "approver.sign" => {
                let kept = self.kept.as_ref().expect("this vault keeps the key");
                let sign = |member: &str| {
                    let text = URL_SAFE_NO_PAD
                        .decode(params.get(member)?.as_str()?)
                        .unwrap();
                    Some(URL_SAFE_NO_PAD.encode(test_vault_signature(kept, &text).0))
                };
                let mut signed = json!({"signature_b64url": sign("input_b64url").unwrap()});
                if let Some(second) = sign("tap_statement_b64url") {
                    signed["tap_signature_b64url"] = json!(second);
                }
                json!({"result": signed})
            }
            "callosum.local_tap_key_status" => registration(&self.registered.lock().unwrap()),
            "callosum.local_tap_key_register" => {
                let mut registered = self.registered.lock().unwrap();
                *registered = Some(self.fingerprint());
                registration(&registered)
            }
            other => panic!("{other} isn't this computer's"),
        })
    }

    /// The way of one signature to this vault.
    pub(in crate::source::approval_key) fn link(self: &Arc<Self>) -> VaultLink {
        // The test's own thread waits for each call, and nothing else runs.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_time()
            .build()
            .unwrap();
        let handle = runtime.handle().clone();
        // It ends with the test process.
        std::mem::forget(runtime);
        VaultLink {
            runtime: handle,
            link: self.clone(),
            epoch: self.epoch,
        }
    }
}

impl HereLink for Services {
    fn epoch(&self) -> u64 {
        self.epoch
    }

    fn call(&self, _: Step, plan: LocalPlan, _: u64) -> Call<'_> {
        let (op, params) = plan.for_test_connection(None).unwrap();
        if self.refuses_unread(op.name(), params) {
            self.calls.lock().unwrap().push(op.name());
            let refusal = CallError::Module(ErrorBody {
                code: "invalid_params".into(),
                message: "unknown field".into(),
                detail: None,
            });
            return Box::pin(async move { Err(refusal) });
        }
        let answer = self.answer(op.name(), params);
        let answer = answer.unwrap_or_else(|| panic!("{} has no part in this", op.name()));
        Box::pin(async move { Ok(serde_json::to_vec(&answer).unwrap()) })
    }
}
