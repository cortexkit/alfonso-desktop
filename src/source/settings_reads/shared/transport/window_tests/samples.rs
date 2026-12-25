use alfonso_approval_key::ApprovalPublic;
use alfonso_core::{panes::spending::settings as limits, wire::setting_status::RecordKey};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use cortexkit_fleet_records::{Record, SettingSubject, Signer, setting_subject_key, signing_input};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::service::Request;

pub(super) const DAY: &str = "/spend_limits/overall/day_usd";
pub(super) const MONTH: &str = "/spend_limits/overall/month_usd";
pub(super) const DEFAULT_MONTH: &str = "/spend_limits/alfonso_default/month_usd";
pub(super) const MACHINE: &str = "0123456789abcdef0123456789abcdef";
pub(super) const REGISTERED: u64 = 1_700_000_000_000;
const RECORD: &str = "ffffffffffffffffffffffffffffffff";
const PREVIOUS: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const PAYLOAD: &[u8] = br#"{"set":20}"#;

#[derive(Clone)]
pub(super) struct Samples {
    pub schema: Value,
    pub here: Value,
    pub fleet: Value,
    pub status: Value,
    pub plan: Value,
    pub published: Value,
    pub key: RecordKey,
    pub status_after_publish: Option<Value>,
    pub deliveries: Option<Value>,
    pub refuse_route: bool,
    /// The code and the words the service refuses the plan with.
    pub refuse_plan: Option<(&'static str, &'static str)>,
    /// What this computer's Connected Devices answers a registration of the
    /// approval key; none while it serves no such call.
    pub register: Option<Register>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Register {
    Takes,
    /// The person said no to its question.
    Declined,
    /// It asks for a typed confirmation first.
    Typed,
    /// Its question stays open.
    Asks,
}

impl Samples {
    pub fn new() -> Self {
        let period = json!({"type":"number", "minimum":0, "maximum":1000000,
            "x-ck-layers":["user"], "x-ck-required":false, "x-ck-fleet":true, "x-ck-bound":"lower_only"});
        let row = json!({"type":"object", "properties":{"day_usd":period,"month_usd":period}});
        let schema = json!({"op":"config.schema", "module_id":limits::MODULE,
            "schema_digest":format!("sha256:{}", digest(b"marked spending limits")),
            "schema":{"type":"object", "properties":{
            "spend_limits":{"type":"object","properties":{"overall":row, "alfonso_default":row}}
        }}});
        let show = |overridden: bool| {
            let mut shown = json!({"op":"config.show", "module_id":limits::MODULE,
                "base_generation":2, "stamped":true,
                "effective":{"spend_limits":{"overall":{"day_usd":12,"month_usd":30}}},
                "sources":{DAY:"fleet", "/spend_limits/overall/month_usd":"fleet"},
                "layers":[{"layer":"default","document":{}},
                    {"layer":"fleet","document":{"spend_limits":{"overall":{"day_usd":12,"month_usd":30}}}}]});
            if overridden {
                shown["effective"]["spend_limits"]["overall"]["day_usd"] = json!(15);
                shown["sources"][DAY] = json!("user");
                shown["layers"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"layer":"user",
                    "document":{"spend_limits":{"overall":{"day_usd":15}}}}));
            } else {
                shown["through"] = json!("fleet");
            }
            shown
        };
        let subject = setting_subject_key(&SettingSubject {
            guard: limits::MODULE.into(),
            key: DAY.into(),
        });
        let record = json!({"kind":"fleet-setting/v1", "id":RECORD, "fleet_id":"fleet-test",
            "generation":2, "issued_at_ms":REGISTERED, "issuer":"subc", "supersedes":PREVIOUS,
            "subject":{"guard":limits::MODULE,"key":DAY}, "value_digest":digest(PAYLOAD)});
        let bytes = serde_jcs::to_vec(&record).unwrap();
        Self {
            schema,
            here: show(true),
            fleet: show(false),
            status: json!({"op":"config.fleet_status", "subjects":[{
                "module_id":limits::MODULE, "pointer":DAY, "subject_key":subject,
                "record_id":PREVIOUS, "record_digest":"a".repeat(64),
                "state":"applied", "generation":1, "overridden":[]
            }]}),
            plan: json!({"op":"config.plan", "record":record, "record_b64url":BASE64.encode(&bytes),
                "payload_b64url":BASE64.encode(PAYLOAD), "subject_key":subject}),
            published: json!({"result":{"outcome":"published","record_id":RECORD}}),
            key: RecordKey::new(RECORD, digest(&bytes)).unwrap(),
            status_after_publish: None,
            deliveries: None,
            refuse_route: false,
            refuse_plan: None,
            register: None,
        }
    }

    pub fn operation(&mut self, path: &str, payload: &[u8]) {
        let subject = setting_subject_key(&SettingSubject {
            guard: limits::MODULE.into(),
            key: path.into(),
        });
        self.status["subjects"][0]["pointer"] = json!(path);
        self.status["subjects"][0]["subject_key"] = json!(subject);
        let record = &mut self.plan["record"];
        record["subject"]["key"] = json!(path);
        record["value_digest"] = json!(digest(payload));
        let bytes = serde_jcs::to_vec(record).unwrap();
        self.plan["record_b64url"] = json!(BASE64.encode(&bytes));
        self.plan["payload_b64url"] = json!(BASE64.encode(payload));
        self.plan["subject_key"] = json!(subject);
        self.key = RecordKey::new(RECORD, digest(&bytes)).unwrap();
    }

    pub fn day(&mut self, generation: u64, shared: u64, local: Option<u64>) {
        self.here = self.fleet.clone();
        self.here.as_object_mut().unwrap().remove("through");
        for show in [&mut self.here, &mut self.fleet] {
            show["base_generation"] = json!(generation);
            show["effective"]["spend_limits"]["overall"]["day_usd"] = json!(shared);
            show["layers"][1]["document"]["spend_limits"]["overall"]["day_usd"] = json!(shared);
        }
        if let Some(local) = local {
            self.here["effective"]["spend_limits"]["overall"]["day_usd"] = json!(local);
            self.here["sources"][DAY] = json!("user");
            self.here["layers"]
                .as_array_mut()
                .unwrap()
                .push(json!({"layer":"user",
                "document":{"spend_limits":{"overall":{"day_usd":local}}}}));
        } else {
            self.here["layers"]
                .as_array_mut()
                .unwrap()
                .push(json!({"layer":"user", "document":{}}));
        }
    }

    pub fn absent_day(&mut self) {
        self.day(2, 12, None);
        for show in [&mut self.here, &mut self.fleet] {
            for row in ["/effective", "/layers/1/document"] {
                show.pointer_mut(&format!("{row}/spend_limits/overall"))
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .remove("day_usd");
            }
            show["sources"].as_object_mut().unwrap().remove(DAY);
        }
        self.status["subjects"] = json!([]);
        self.plan["record"]["supersedes"] = Value::Null;
        self.plan["record"]["generation"] = json!(1);
        let bytes = serde_jcs::to_vec(&self.plan["record"]).unwrap();
        self.plan["record_b64url"] = json!(BASE64.encode(&bytes));
        self.key = RecordKey::new(RECORD, digest(&bytes)).unwrap();
    }

    pub fn check_publish(&self, request: &Request, public: &ApprovalPublic, fingerprint: &str) {
        let params = &request.body["params"];
        assert_eq!(request.body["method"], "fleet.setting_publish");
        assert_eq!(
            request.channel, 7,
            "publication did not use the opened route"
        );
        assert_eq!(params.as_object().unwrap().len(), 4);
        assert!(
            params["signer"] == fingerprint,
            "publication used another signer"
        );
        assert!(
            params["record_b64url"] == self.plan["record_b64url"],
            "publication changed the approved record"
        );
        assert!(
            BASE64
                .decode(params["payload_b64url"].as_str().unwrap())
                .unwrap()
                == BASE64
                    .decode(self.plan["payload_b64url"].as_str().unwrap())
                    .unwrap(),
            "publication changed the approved payload"
        );
        let record = Record::decode(
            &BASE64
                .decode(self.plan["record_b64url"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        let message = signing_input(
            &record,
            &Signer::Device {
                fingerprint: fingerprint.into(),
            },
        );
        let signature = BASE64
            .decode(params["signature_b64url"].as_str().unwrap())
            .unwrap();
        assert!(
            public.verify(&message, &signature),
            "signature did not cover the reviewed record"
        );
    }

    pub fn proof(&self) -> Value {
        json!({"op":"config.fleet_status", "subjects":[{
            "module_id":limits::MODULE, "pointer":self.plan["record"]["subject"]["key"],
            "subject_key":self.plan["subject_key"],
            "record_id":self.key.id(), "record_digest":self.key.digest(),
            "state":"applied", "generation":self.plan["record"]["generation"], "overridden":[]
        }]})
    }
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
