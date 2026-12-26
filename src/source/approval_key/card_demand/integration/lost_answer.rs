//! A permission answer lost on this computer's own connection, driven
//! through the grant answer rules over a real client and the offline daemon
//! ([`StatusService::with_gets`]). The daemon writes the answer down and then
//! ends its route, so the answer may have arrived. The rules then get one
//! card read of their own over that same connection, and never send the
//! answer again.
//!
//! Allow is signed with the recorded signature from the served bot-grant
//! samples. The app's key store can't sign grant bytes outside its own
//! signer, so this computer's registration holds the samples' public key
//! instead of the key in memory.

use std::{
    cell::Cell,
    future::poll_fn,
    task::Poll,
    time::{Duration, Instant},
};

use alfonso_core::{
    approval_registration::{ApprovalKey, Keys, LiveRoutes, Rules as Registration, Slot},
    gate::{DWELL, Gate, Press},
    grant_approval::{
        self, AnswerOutcome, Current, Decision, Handoff, Intent, LostAnswer, Opening, Refusal,
        SendContext, SignError, Signer, SigningInput, Started, StatusContext, StatusRead,
        StatusResult,
    },
    wire::{
        consent::{Approvals, observation::ReadKind},
        paired_approval::registration::ApprovalPublicKey,
    },
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::Utc;
use serde::Deserialize;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

use super::*;

/// The window that shows the review, as the rules name it.
const OWNER: u64 = 1;
const ANSWER: &str = "consent.answer";
const GET: &str = "consent.get";
const BOTH: [Decision; 2] = [Decision::Allow, Decision::Decline];

/// The migration grant from the served bot-grant samples: its list reply
/// byte for byte, the test signer's public key, and the signed approve answer.
struct Signed {
    list: &'static [u8],
    id: String,
    case: Value,
    key: ApprovalKey,
}

#[derive(Deserialize)]
struct Listed<'a> {
    #[serde(borrow)]
    result: Records<'a>,
}

#[derive(Deserialize)]
struct Records<'a> {
    #[serde(borrow)]
    records: Vec<&'a RawValue>,
}

impl Signed {
    fn migration() -> Self {
        let (list, card) = super::runtime_lists::migration();
        let mut suite: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/bot-grants-served-v1/cases.json"
        ))
        .unwrap();
        let case = suite["cases"][1].take();
        assert_eq!(case["case"], "migration");
        let public = URL_SAFE_NO_PAD
            .decode(case["signer_public_key_sec1_b64url"].as_str().unwrap())
            .unwrap();
        let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
            public.as_slice().try_into().unwrap(),
        ))
        .unwrap();
        // The recorded answer names the key that made its signature.
        assert_eq!(
            case["approve"]["params"]["grantSignature"]["signer"],
            hex::encode(Sha256::digest(&public))
        );
        Self {
            list,
            id: card.id,
            case,
            key,
        }
    }

    fn fingerprint(&self) -> String {
        hex::encode(self.key.fingerprint())
    }

    fn keys(&self) -> Keys {
        Keys {
            approval: Slot::Found(self.key.clone()),
            deposit: Slot::Missing,
        }
    }

    fn signer(&self) -> Recorded {
        let signature = &self.case["approve"]["params"]["grantSignature"];
        Recorded {
            signer: signature["signer"].as_str().unwrap().to_owned(),
            signature: URL_SAFE_NO_PAD
                .decode(signature["signature_b64url"].as_str().unwrap())
                .unwrap(),
            signed: Cell::new(0),
        }
    }

    /// The parameters the one answer for `decision` must carry.
    fn answer(&self, decision: Decision) -> Value {
        match decision {
            Decision::Allow => self.case["approve"]["params"].clone(),
            Decision::Decline => json!({
                "elicitationId": self.id,
                "choiceId": "decline",
                "clientFeatures": ["grant-card", "grant-card-groups"],
            }),
        }
    }

    /// The parameters of the local desktop's recorded card read.
    fn get_params(&self) -> Value {
        // The recording is from before the reads asked for the clock, and for
        // cards that hold secrets or several permissions.
        let mut params = self.case["local_desktop_get"]["params"].clone();
        let features = params["clientFeatures"].as_array_mut().unwrap();
        features.extend(
            [
                "grant-card-secrets",
                "grant-card-batch",
                "grant-card-alternatives",
                "served-time",
            ]
            .map(Value::from),
        );
        params
    }

    fn record(&self) -> &'static RawValue {
        let listed: Listed<'static> = serde_json::from_slice(self.list).unwrap();
        let [record] = listed.result.records[..] else {
            panic!("one listed record");
        };
        record
    }

    /// The card read's reply while the card is still pending: the listed
    /// record byte for byte, so the read shows the very card that was listed.
    fn pending(&self) -> Vec<u8> {
        let reply = format!(r#"{{"result":{}}}"#, self.record().get()).into_bytes();
        let recorded =
            json!({"result": serde_json::from_str::<Value>(self.record().get()).unwrap()});
        assert_eq!(self.case["local_desktop_get"]["reply"], recorded);
        reply
    }

    /// The card read's reply once this computer's answer for `decision` is final.
    fn answered(&self, decision: Decision) -> Vec<u8> {
        let mut record: Value = serde_json::from_str(self.record().get()).unwrap();
        record["state"] = json!("answered");
        record["answeredChoiceId"] = json!(match decision {
            Decision::Allow => "approve",
            Decision::Decline => "decline",
        });
        record["answeredAtMs"] = json!(NOW);
        record["answeredSurface"] = json!("operator_app");
        serde_json::to_vec(&json!({"result": record})).unwrap()
    }
}

/// Hands the rules the recorded signature, after checking that the bytes
/// it is asked to sign name the recorded signer.
struct Recorded {
    signer: String,
    signature: Vec<u8>,
    signed: Cell<usize>,
}

impl Signer for Recorded {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        let envelope: Value = serde_json::from_slice(input.text()).unwrap();
        assert_eq!(envelope["signer"]["fingerprint"], self.signer.as_str());
        assert_eq!(
            input.confirmation().title(),
            "Keep what your bots can do today?"
        );
        assert_eq!(input.confirmation().row_count(), 37);
        self.signed.set(self.signed.get() + 1);
        Ok(self.signature.clone())
    }
}

/// A press on the review in [`OWNER`], authorizing exactly `intent`.
fn pressed(intent: &Intent) -> (Gate, Instant) {
    let mut gate = Gate::default();
    let active = Instant::now();
    let now = active + DWELL;
    gate.set_active(OWNER, true, active);
    gate.authorize(intent.operation().clone(), Press::Direct, now)
        .unwrap();
    (gate, now)
}

fn current<'a>(
    approvals: &'a Approvals,
    registration: &'a Registration,
    routes: &'a dyn LiveRoutes,
) -> Current<'a, Utc> {
    Current {
        approvals,
        registration,
        routes,
        zone: &Utc,
        now_ms: NOW,
    }
}

/// Runs `f` with the window's live owners, as a poll of the window would.
fn owners<R>(
    w: &mut Window,
    f: impl FnOnce(&mut Approvals, &Registration, &dyn LiveRoutes) -> R,
) -> R {
    let mut out = None;
    w.rt.update(|s, _| {
        let data = &mut s.data;
        let device = data.approval_keys.current_device();
        let routes = s.live.as_ref().expect("the local connection").routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        out = Some(f(
            &mut data.approvals,
            &data.approval_keys.registration,
            &routes,
        ));
    });
    out.unwrap()
}

/// One window on this computer's connection, with the migration grant
/// listed on it, and the grant answer rules outside the window.
struct Lost {
    rules: grant_approval::Rules,
    w: Window,
    daemon: StatusService,
    signed: Signed,
    /// This computer, as the rules name the filing computer of a local card.
    computer: String,
    /// The daemon and its client run here, apart from the window.
    runtime: tokio::runtime::Runtime,
}

impl Lost {
    /// A window whose registration on this computer is proven over the
    /// daemon's connection, and whose one card read is answered by `get`.
    fn new(get: Option<Vec<u8>>) -> Self {
        let signed = Signed::migration();
        let runtime = daemon_runtime();
        let mut w = Window::new();
        let daemon = StatusService::with_gets(
            &runtime,
            json!({"registered": true, "fingerprint": signed.fingerprint(), "registered_at_ms": 100}),
            vec![get],
        );
        let epoch = daemon.consumer.current_epoch();
        let keys = signed.keys();
        w.rt.update(|s, _| {
            // As a look at the key store would report it, before any read.
            s.data.approval_keys.looked_at(keys, Some(false));
            install_local(s, &daemon);
            report(s, epoch);
        });
        w.await_proof(None);
        let computer = owners(&mut w, |_, _, routes| {
            routes.here().unwrap().computer().to_owned()
        });
        assert_eq!(computer, HERE);
        let mut lost = Self {
            rules: grant_approval::Rules::default(),
            w,
            daemon,
            signed,
            computer,
            runtime,
        };
        lost.list();
        lost.transcript(None, 0);
        lost
    }

    /// Shows the card as pending, from the recorded list reply over this
    /// computer's connection.
    fn list(&mut self) {
        let (list, id) = (self.signed.list, self.signed.id.clone());
        owners(&mut self.w, |approvals, registration, routes| {
            let route = routes.here().expect("the local route");
            let conn = route.conn().unwrap();
            let start = approvals
                .begin_read(&route, conn, ReadKind::List, routes, registration)
                .unwrap();
            let parsed = start.parse_list(&[list]).unwrap();
            assert!(
                approvals
                    .apply_observed(&route, conn, start, parsed, routes, registration)
                    .is_some()
            );
            assert!(
                approvals
                    .observed_grant(&route, &id, routes, registration)
                    .is_some()
            );
        });
    }

    fn open(&mut self) -> Opening {
        let rules = &mut self.rules;
        let id = &self.signed.id;
        owners(&mut self.w, |approvals, registration, routes| {
            rules
                .open(&current(approvals, registration, routes), OWNER, id)
                .unwrap()
        })
    }

    /// A press on `decision` that is not used yet.
    fn prepare(&mut self, opening: &Opening, decision: Decision) -> Result<Intent, Refusal> {
        let rules = &mut self.rules;
        owners(&mut self.w, |approvals, registration, routes| {
            rules.prepare(&current(approvals, registration, routes), opening, decision)
        })
    }

    /// Spends a press made for `intent`, with `gate` as it was pressed.
    fn start(
        &mut self,
        intent: Intent,
        (mut gate, now): (Gate, Instant),
    ) -> Result<Started, Refusal> {
        let rules = &mut self.rules;
        owners(&mut self.w, |approvals, registration, routes| {
            rules.start(
                &current(approvals, registration, routes),
                &mut gate,
                now,
                intent,
            )
        })
    }

    /// A fresh press on `decision`, spent at once.
    fn press(&mut self, opening: &Opening, decision: Decision) -> Result<Started, Refusal> {
        let intent = self.prepare(opening, decision)?;
        let gate = pressed(&intent);
        self.start(intent, gate)
    }

    /// Presses `decision`, and for Allow signs it, then hands the answer to
    /// the connection. Returns how the rules settled the write.
    fn answer(&mut self, opening: &Opening, decision: Decision) -> AnswerOutcome {
        let request = match self.press(opening, decision).unwrap() {
            Started::Ready(request) => {
                assert_eq!(decision, Decision::Decline);
                request
            }
            Started::Sign(job) => {
                assert_eq!(decision, Decision::Allow);
                let signer = self.signed.signer();
                let result = job.run(&signer);
                assert_eq!(signer.signed.get(), 1);
                let rules = &mut self.rules;
                // The rules check the signature against the registered key
                // over the bytes they asked to have signed, so the recorded
                // signature passes only if those bytes are the recorded ones.
                owners(&mut self.w, |approvals, registration, routes| {
                    rules.signing_finished(&current(approvals, registration, routes), result)
                })
                .expect("the recorded signature verifies over the exact signing input")
            }
        };
        let rules = &mut self.rules;
        let runtime = &self.runtime;
        let continuation = owners(&mut self.w, |approvals, registration, routes| {
            let live = SendContext {
                approvals: &*approvals,
                registration,
                routes,
                zone: &Utc,
            };
            let conn = routes.here().unwrap().conn().unwrap().clone();
            let mut pending = Some(rules.dispatch(&live, || NOW, conn, request).unwrap());
            let handoff = runtime.block_on(poll_fn(|cx| {
                Poll::Ready(rules.handoff(&live, || NOW, pending.take().unwrap(), cx))
            }));
            match handoff {
                Handoff::Pending(continuation) => continuation,
                Handoff::Complete(outcome) => panic!("the write finished at once: {outcome:?}"),
            }
        });
        // Spawned at once on the runtime the first poll ran on, as the rules
        // ask, so the write goes on while the test looks at the rules.
        let running = self.runtime.spawn(continuation);
        // Nothing is lost while the write is still out, so there is nothing to check.
        assert_eq!(self.lost(), None);
        assert!(self.automatic().is_none());
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.daemon.asked(ANSWER) == 0 {
            assert!(
                Instant::now() < deadline,
                "the answer never reached the daemon"
            );
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(self.lost(), None);
        assert!(self.automatic().is_none());
        self.daemon.lose_answer();
        self.runtime.block_on(running).unwrap()
    }

    fn automatic(&mut self) -> Option<StatusRead> {
        let rules = &mut self.rules;
        let (computer, id) = (&self.computer, &self.signed.id);
        owners(&mut self.w, |approvals, registration, routes| {
            let mut live = StatusContext {
                approvals,
                registration,
                routes,
                zone: &Utc,
            };
            rules.begin_automatic_status(&mut live, NOW, computer, id)
        })
    }

    fn finish(&mut self, result: StatusResult) -> Option<bool> {
        let rules = &mut self.rules;
        owners(&mut self.w, |approvals, registration, routes| {
            let mut live = StatusContext {
                approvals,
                registration,
                routes,
                zone: &Utc,
            };
            rules.status_finished(&mut live, NOW, result)
        })
    }

    fn lost(&self) -> Option<LostAnswer> {
        self.rules.lost_answer(&self.computer, &self.signed.id)
    }

    /// The answer is lost in transport after the daemon wrote it down, and
    /// the one card read the rules then begin goes out. Returns that read,
    /// once it has its reply.
    fn lose(&mut self, opening: &Opening, decision: Decision) -> StatusResult {
        assert_eq!(self.answer(opening, decision), AnswerOutcome::Unknown);
        self.transcript(Some(decision), 0);
        assert_eq!(self.lost(), Some(LostAnswer::Checking));
        let read = self.automatic().expect("one card read without a press");
        for _ in 0..3 {
            assert!(self.automatic().is_none(), "{decision:?}");
        }
        assert_eq!(self.lost(), Some(LostAnswer::Checking));
        self.idle();
        self.transcript(Some(decision), 0);
        let result = self.runtime.block_on(read.run());
        self.transcript(Some(decision), 1);
        result
    }

    /// Draws frames for a while, so anything the window would send by
    /// itself has gone out.
    fn idle(&mut self) {
        for _ in 0..20 {
            self.w.rt.frame(0.);
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// The daemon saw the one answer for `answered`, if any, then `gets`
    /// card reads with the recorded parameters, and nothing but status reads
    /// and routes besides.
    #[track_caller]
    fn transcript(&self, answered: Option<Decision>, gets: usize) {
        let answers: Vec<_> = answered
            .map(|d| self.signed.answer(d))
            .into_iter()
            .collect();
        assert_eq!(self.daemon.params(ANSWER), answers, "{answered:?}");
        assert_eq!(
            self.daemon.params(GET),
            vec![self.signed.get_params(); gets],
            "{answered:?}"
        );
        let operations = self.daemon.operations();
        let consent: Vec<_> = operations
            .iter()
            .filter(|op| op.starts_with("consent."))
            .collect();
        let expected: Vec<_> = answered
            .map(|_| ANSWER)
            .into_iter()
            .chain(std::iter::repeat_n(GET, gets))
            .collect();
        assert_eq!(consent, expected, "{answered:?}");
        assert!(
            operations.iter().all(|op| matches!(
                op.as_str(),
                LOCAL | ANSWER | GET | "route.open" | "server.describe" | DEVICES | COMPUTERS
            )),
            "unexpected local operations: {operations:?}"
        );
    }
}

/// The card is still pending after the lost answer: the answer never
/// arrived, so the card is free again, but only for a press made after the
/// read freed it. Nothing is sent again by itself.
#[test]
fn a_pending_card_after_a_lost_local_answer_takes_only_a_fresh_press() {
    for decision in BOTH {
        let signed = Signed::migration();
        let mut l = Lost::new(Some(signed.pending()));
        let opening = l.open();
        let result = l.lose(&opening, decision);
        // Pressed while the card was still being checked.
        let early = l.prepare(&opening, decision).unwrap();
        let early_gate = pressed(&early);
        assert!(l.finish(result).is_some(), "{decision:?}");
        assert_eq!(l.lost(), None, "{decision:?}");
        assert!(l.automatic().is_none(), "{decision:?}");
        assert_eq!(
            l.start(early, early_gate).err(),
            Some(Refusal::NotAuthorized),
            "{decision:?}"
        );
        let fresh = l.press(&opening, decision).unwrap();
        assert!(fresh.is_reserved(), "{decision:?}");
        // Dropped unsent: the test checks that a press may answer, not a send.
        drop(fresh);
        l.idle();
        l.transcript(Some(decision), 1);
    }
}

/// The card read shows this computer's answer as final: the card settles,
/// and no press can answer it again, even once it is listed as pending.
#[test]
fn an_answered_card_after_a_lost_local_answer_settles_it() {
    for decision in BOTH {
        let signed = Signed::migration();
        let mut l = Lost::new(Some(signed.answered(decision)));
        let opening = l.open();
        let result = l.lose(&opening, decision);
        assert!(l.finish(result).is_some(), "{decision:?}");
        assert_eq!(l.lost(), None, "{decision:?}");
        assert!(l.automatic().is_none(), "{decision:?}");
        for choice in BOTH {
            assert_eq!(
                l.prepare(&opening, choice).err(),
                Some(Refusal::Unavailable),
                "{decision:?} then {choice:?}"
            );
        }
        l.list();
        let reopened = l.open();
        for choice in BOTH {
            assert_eq!(
                l.press(&reopened, choice).err(),
                Some(Refusal::Busy),
                "{decision:?} then {choice:?}"
            );
        }
        l.idle();
        l.transcript(Some(decision), 1);
    }
}

/// The card read fails: the answer stays unconfirmed, no second read goes
/// out by itself, and the card stays busy for either choice.
#[test]
fn a_failed_card_read_after_a_lost_local_answer_leaves_it_unconfirmed() {
    for decision in BOTH {
        let mut l = Lost::new(None);
        let opening = l.open();
        let result = l.lose(&opening, decision);
        assert!(l.finish(result).is_some(), "{decision:?}");
        assert_eq!(l.lost(), Some(LostAnswer::Unconfirmed), "{decision:?}");
        for _ in 0..3 {
            assert!(l.automatic().is_none(), "{decision:?}");
        }
        l.list();
        let reopened = l.open();
        for choice in BOTH {
            assert_eq!(
                l.press(&reopened, choice).err(),
                Some(Refusal::Busy),
                "{decision:?} then {choice:?}"
            );
        }
        assert_eq!(l.lost(), Some(LostAnswer::Unconfirmed), "{decision:?}");
        l.idle();
        l.transcript(Some(decision), 1);
    }
}
