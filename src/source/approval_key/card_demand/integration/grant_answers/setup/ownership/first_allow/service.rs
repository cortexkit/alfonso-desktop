//! A stand-in for this computer's own CortexKit, over the real client and
//! its private endpoint. It keeps the registration as Connected Devices
//! would, and records every request in the order it came. A test scripts
//! what it says next to an operation, or holds a request open.

use std::collections::{HashMap, VecDeque};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest as _, Sha256};
use subc_protocol::Frame;
use tokio::sync::{Mutex as Shared, oneshot};

use super::*;

pub(super) const TOLD: &str = "fleet.desktop_key_register";
/// Which key the Credential Vault keeps, and having it make one.
pub(super) const HOLDS: &str = "approver.key_status";
pub(super) const CREATE: &str = "approver.key_create";
/// Having the vault ask the person and sign one text.
pub(super) const SIGN: &str = "approver.sign";
/// Having the vault grant what a card asks of it.
pub(super) const GRANT: &str = "secret.approve";
pub(super) const REMOVE: &str = "callosum.local_approval_key_remove";

/// One answer to one request.
pub(super) enum Say {
    /// What the operation answers by itself, with its effect.
    Usual,
    Body(Value),
    Refusal(Value),
    /// The effect of the operation, but its answer is lost on the way.
    Lost,
    /// Nothing until the test answers.
    Held(oneshot::Receiver<Say>),
}

impl Say {
    pub(super) fn refusal(code: &str) -> Self {
        Self::Refusal(json!({"code": code, "message": "refused"}))
    }

    /// Connected Devices' answer once the person said no to its question.
    pub(super) fn declined() -> Self {
        Self::Refusal(json!({
            "code": "fed_operator_confirmation_refused",
            "message": "You declined. Nothing was sent.",
            "detail": {"reason": "declined"},
        }))
    }

    pub(super) fn typed() -> Self {
        Self::Refusal(json!({
            "code": "fed_operator_typed_confirmation_required", "message": "type confirmation",
            "detail": {"confirm": "review-setup-token", "summary": CHALLENGE},
        }))
    }
}

#[derive(Default)]
struct State {
    calls: Vec<(String, Value)>,
    script: HashMap<String, VecDeque<Say>>,
    registered: Option<String>,
    /// The Credential Vault made its key, which it keeps in `vault`.
    vault_key: bool,
    vault: MemoryStore,
    routes: u16,
    served: i64,
    /// What this computer's own list holds.
    records: Vec<Value>,
}

pub(super) struct Service {
    _file: offline_transport::ConnectionFile,
    worker: tokio::task::JoinHandle<()>,
    state: Arc<Mutex<State>>,
}

/// The vault's refusal `code`, as it stands in its answer.
pub(super) fn refused(class: &str, code: &str) -> Value {
    json!({"result": {"error": {"class": class, "code": code}}})
}

/// The vault's signature of the text in `params`, once every record and
/// statement that text covers came with it. The vault signs nothing else.
fn signature(state: &State, params: &Value) -> Option<String> {
    let decode = |part: &Value| URL_SAFE_NO_PAD.decode(part.as_str()?).ok();
    let input = decode(&params["input_b64url"])?;
    let text = String::from_utf8(input.clone()).ok()?;
    let named = |part: &Value| {
        decode(part).is_some_and(|bytes| text.contains(&hex::encode(Sha256::digest(bytes))))
    };
    let statements = params["statements_b64url"].as_array()?;
    if !state.vault_key || statements.is_empty() || !statements.iter().all(named) {
        return None;
    }
    if let Some(payloads) = params.get("payloads_b64url") {
        let records = statements.iter().map(decode).collect::<Option<Vec<_>>>()?;
        let payloads = payloads.as_array()?;
        let own = |(record, payload): (&Vec<u8>, &Value)| {
            let digest = decode(payload).map(|bytes| hex::encode(Sha256::digest(bytes)));
            digest.is_some_and(|digest| String::from_utf8_lossy(record).contains(&digest))
        };
        if payloads.len() != records.len() || !records.iter().zip(payloads).all(own) {
            return None;
        }
    }
    if let Some(envelope) = params.get("envelope")
        && !named(&envelope["envelope_b64url"])
    {
        return None;
    }
    let (signature, _) = store::test_vault_signature(&state.vault, &input);
    Some(URL_SAFE_NO_PAD.encode(signature))
}

fn usual(state: &mut State, op: &str, params: &Value) -> (FrameType, Value) {
    let body = match op {
        "route.open" => {
            state.routes += 1;
            json!({"op": "route.open", "route_channel": 8 + state.routes, "route_epoch": 1})
        }
        REGISTER => {
            let key = URL_SAFE_NO_PAD
                .decode(params["public_key_b64url"].as_str().expect("a key"))
                .expect("the key's bytes");
            state.registered = Some(hex::encode(Sha256::digest(key)));
            return usual(state, LOCAL, params);
        }
        LOCAL => match &state.registered {
            Some(fingerprint) => json!({
                "registered": true, "registered_at_ms": 100, "fingerprint": fingerprint,
                "computer": COMPUTER,
            }),
            None => json!({"registered": false, "computer": COMPUTER}),
        },
        REMOVE => {
            state.registered = None;
            json!({"removed": true})
        }
        TOLD => json!({"state": "registered"}),
        HOLDS | CREATE => {
            let (_, public) = store::test_vault_signature(&state.vault, b"");
            if op == CREATE {
                state.vault_key = true;
                state.registered = Some(hex::encode(Sha256::digest(&public)));
            }
            if state.vault_key {
                let public = URL_SAFE_NO_PAD.encode(public);
                json!({"result": {"state": "held", "public_key_b64url": public}})
            } else {
                json!({"result": {"state": "none"}})
            }
        }
        SIGN => match signature(state, params) {
            Some(signature) => json!({"result": {"signature_b64url": signature}}),
            None => refused("permanent", "text_not_signable"),
        },
        GRANT => {
            let envelope = params["envelope_b64url"].as_str().expect("an envelope");
            let envelope = URL_SAFE_NO_PAD.decode(envelope).expect("its bytes");
            let envelope: Value = serde_json::from_slice(&envelope).expect("its text");
            let items = envelope["items"].as_array().expect("its requests").iter();
            let granted =
                |one: &Value| json!({"request_id": one["request_id"], "outcome": "granted"});
            json!({"result": {"results": items.map(granted).collect::<Vec<_>>()}})
        }
        "fleet.desktop_key_remove" => json!({"state": "none"}),
        LIST => {
            // Each reply says when it was built, which changes no request.
            state.served += 1;
            for record in &mut state.records {
                record["servedAtMs"] = json!(NOW + state.served);
            }
            json!({"result": {"records": state.records}})
        }
        super::GET => json!({"result": state.records[0]}),
        ANSWER => {
            let mut record = state.records[0].clone();
            record["state"] = json!("answered");
            record["answeredChoiceId"] = params["choiceId"].clone();
            record["answeredAtMs"] = json!(NOW);
            record["answeredSurface"] = json!("operator_app");
            json!({"result": {"ok": true, "alreadyAnswered": false, "elicitation": record}})
        }
        _ => {
            return (
                FrameType::Error,
                json!({"code": "not_served", "message": "outside the stand-in"}),
            );
        }
    };
    (FrameType::Response, body)
}

/// The fingerprint that names this computer in a signed statement about its
/// settings.
pub(super) const COMPUTER: &str =
    "358072d6365880d1aeea329adf9121383851ed21a28e3b75e965d0d2cd166254";

async fn reply(
    state: Arc<Mutex<State>>,
    out: Arc<Shared<impl tokio::io::AsyncWrite + Unpin>>,
    frame: Frame,
    op: String,
    params: Value,
    mut say: Say,
) {
    let (kind, body) = loop {
        break match say {
            Say::Usual => usual(&mut state.lock().unwrap(), &op, &params),
            Say::Body(body) => (FrameType::Response, body),
            Say::Refusal(body) => (FrameType::Error, body),
            Say::Lost => {
                usual(&mut state.lock().unwrap(), &op, &params);
                let body = json!({"code": "fed_outcome_unknown", "message": "the reply was lost"});
                (FrameType::Error, body)
            }
            Say::Held(answer) => match answer.await {
                Ok(next) => {
                    say = next;
                    continue;
                }
                // The test ended.
                Err(_) => return,
            },
        };
    };
    let corr = frame.header.corr;
    offline_transport::answer(&mut *out.lock().await, &frame, kind, corr, body).await;
}

impl Service {
    /// Starts it for the window's own connection, with `records` on this
    /// computer's list and no key registered.
    pub(super) fn install(
        w: &mut Window,
        runtime: &tokio::runtime::Runtime,
        records: Vec<Value>,
    ) -> Self {
        let (file, mut accepts) = offline_transport::listen(runtime);
        let state = Arc::new(Mutex::new(State {
            records,
            ..State::default()
        }));
        let held = state.clone();
        let worker = runtime.spawn(async move {
            let stream = accepts.next().await;
            let (mut read, write) = tokio::io::split(stream);
            let write = Arc::new(Shared::new(write));
            while let Ok(Some(frame)) = read_frame(&mut read).await {
                if frame.header.ty != FrameType::Request {
                    continue;
                }
                let body: Value = serde_json::from_slice(&frame.body).unwrap();
                let op = body["op"]
                    .as_str()
                    .or_else(|| body["method"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                let params = body["params"].clone();
                let say = {
                    let mut state = held.lock().unwrap();
                    state.calls.push((op.clone(), params.clone()));
                    let next = state.script.get_mut(&op).and_then(VecDeque::pop_front);
                    next.unwrap_or(Say::Usual)
                };
                tokio::spawn(reply(held.clone(), write.clone(), frame, op, params, say));
            }
        });
        let consumer = file.connect(runtime);
        w.rt.update(|s, _| {
            let live = Live::for_avatar_benchmark(Arc::new(|| {}));
            assert!(live.consumer.set(consumer.clone()).is_ok());
            s.data.computers.inventory = Some(Inventory {
                fingerprint: Some(HERE.into()),
                name: None,
                devices: vec![],
                unpaired_hub: None,
                local_network_refused: false,
                ..Inventory::default()
            });
            *s.live = Some(live);
            s.data.approval_keys.vault_in_test = true;
            report(s, consumer.current_epoch());
        });
        Self {
            _file: file,
            worker,
            state,
        }
    }

    /// What the next request of `op` that no earlier line answers gets.
    pub(super) fn says(&self, op: &str, say: Say) {
        let mut state = self.state.lock().unwrap();
        state.script.entry(op.into()).or_default().push_back(say);
    }

    /// From now on `op` answers by itself again.
    pub(super) fn scripts_nothing(&self, op: &str) {
        self.state.lock().unwrap().script.remove(op);
    }

    /// Holds the next request of `op` until the test answers it.
    pub(super) fn holds(&self, op: &str) -> oneshot::Sender<Say> {
        let (answer, held) = oneshot::channel();
        self.says(op, Say::Held(held));
        answer
    }

    pub(super) fn list(&self, records: Vec<Value>) {
        self.state.lock().unwrap().records = records;
    }

    /// Has `fingerprint` registered from the start.
    pub(super) fn register(&self, fingerprint: Option<String>) {
        self.state.lock().unwrap().registered = fingerprint;
    }

    /// Has the vault keep this computer's key from the start, or lose it.
    /// The key's fingerprint.
    pub(super) fn vault_keeps_key(&self, keeps: bool) -> String {
        let mut state = self.state.lock().unwrap();
        let (_, public) = store::test_vault_signature(&state.vault, b"");
        let fingerprint = hex::encode(Sha256::digest(public));
        state.vault_key = keeps;
        state.registered = keeps.then(|| fingerprint.clone());
        fingerprint
    }

    /// The store the vault keeps its key in.
    pub(super) fn vault(&self) -> MemoryStore {
        self.state.lock().unwrap().vault.clone()
    }

    /// The operations that left, whatever they were.
    pub(super) fn every_call(&self) -> Vec<String> {
        let state = self.state.lock().unwrap();
        state.calls.iter().map(|(op, _)| op.clone()).collect()
    }

    pub(super) fn registered(&self) -> bool {
        self.state.lock().unwrap().registered.is_some()
    }

    /// Every request that bears on approving, in order: the registration,
    /// its status, what the vault was told, the list, the card and the answer.
    pub(super) fn calls(&self) -> Vec<String> {
        let state = self.state.lock().unwrap();
        let ops = state.calls.iter().map(|(op, _)| op);
        ops.filter(|op| {
            matches!(
                op.as_str(),
                LOCAL | REGISTER | REMOVE | TOLD | LIST | super::GET | GRANT | ANSWER
            ) || op.ends_with("_confirm")
                || op.starts_with("approver.")
        })
        .cloned()
        .collect()
    }

    pub(super) fn count(&self, op: &str) -> usize {
        self.calls().iter().filter(|held| *held == op).count()
    }

    pub(super) fn params(&self, op: &str) -> Vec<Value> {
        let state = self.state.lock().unwrap();
        let calls = state.calls.iter().filter(|(held, _)| held == op);
        calls.map(|(_, params)| params.clone()).collect()
    }

    /// Forgets what was asked so far, so a test sees only what a press led
    /// to.
    pub(super) fn forget_calls(&self) {
        self.state.lock().unwrap().calls.clear();
    }

    /// The connection drops, with every request still out.
    pub(super) fn drops(&self, w: &mut Window) {
        self.worker.abort();
        w.rt.update(|s, _| connection_changed(&mut s.data, ConnectionState::Dropped));
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.worker.abort();
    }
}
