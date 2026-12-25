use std::{collections::VecDeque, sync::Mutex, time::Duration};

use serde_json::Value;

use super::*;
use crate::wire::{
    ChangeOrder,
    conn::{CancelWrite, Conn, PairedError, PairedFuture, PairedLink, PairedStream},
};

fn sample(name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/attachment-upload-v1/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

struct Step {
    head: Value,
    payload: Option<Vec<u8>>,
    result: Value,
}

impl Step {
    fn recorded(sample: &Value) -> Self {
        assert_eq!(sample["outcome"], "result");
        Self {
            head: sample["request"].clone(),
            payload: sample["payload_base64"].as_str().map(|encoded| {
                base64::engine::general_purpose::STANDARD
                    .decode(encoded)
                    .unwrap()
            }),
            result: sample["reply"].clone(),
        }
    }

    fn status(id: &str, offsets: &[u64]) -> Self {
        Self {
            head: json!({"method": "attachment.status", "params": {"attachment_id": id}}),
            payload: None,
            result: json!({"state": "staging", "landed_offsets": offsets}),
        }
    }

    fn commit(id: &str) -> Self {
        Self {
            head: json!({"method": "attachment.commit", "params": {"attachment_id": id}}),
            payload: None,
            result: json!({"committed": true}),
        }
    }
}

struct Service(Mutex<VecDeque<Step>>);

impl Service {
    fn answer(&self, head: Vec<u8>, payload: Option<Vec<u8>>) -> Result<Vec<u8>, PairedError> {
        let next = self
            .0
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected upload call");
        assert_eq!(serde_json::from_slice::<Value>(&head).unwrap(), next.head);
        assert_eq!(payload, next.payload);
        Ok(json!({"result": next.result}).to_string().into_bytes())
    }
}

impl PairedLink for Service {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        assert!(super::super::is_prefrontal(module));
        Box::pin(async move { self.answer(body, None) })
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _: ChangeOrder,
        head: Vec<u8>,
        payload: Option<Vec<u8>>,
        _: Duration,
        _: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        assert!(super::super::is_prefrontal(module));
        Box::pin(async move { self.answer(head, payload) })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("an upload doesn't watch")
    }
}

fn writer(steps: Vec<Step>) -> (Write, Arc<Service>) {
    let service = Arc::new(Service(Mutex::new(steps.into())));
    let conn = Conn::Paired {
        fingerprint: "paired".into(),
        link: service.clone(),
        name: None,
    };
    (Write::new(conn, Arc::default()), service)
}

#[tokio::test]
async fn ask_upload_uses_the_offered_wire_format_and_keeps_the_id_on_resume() {
    let framed_begin = sample("framed-begin");
    let payload: Arc<[u8]> = Arc::from([0, 255, 128, 127]);
    let framed_append = sample("framed-append");
    let mut legacy_begin = sample("01-begin");
    legacy_begin["request"]["params"]["max_chunk_bytes"] = json!(1048576);
    let legacy_append = sample("03-append");
    for (begin, append, data) in [
        (framed_begin, framed_append, payload),
        (legacy_begin, legacy_append, Arc::from(b"hello".as_slice())),
    ] {
        let id = begin["reply"]["attachment_id"].as_str().unwrap();
        let mime = begin["request"]["params"]["mime"].as_str().unwrap();
        // A missing landed offset keeps the id and negotiated chunk size.
        let (write, service) = writer(vec![
            Step::recorded(&begin),
            Step::recorded(&append),
            Step::status(id, &[]),
        ]);
        let (_, started) = upload(write, "upload".into(), mime.into(), data.clone(), None)
            .await
            .unwrap_err();
        assert!(service.0.lock().unwrap().is_empty());
        let started = started.unwrap();
        assert_eq!(started.id, id);
        assert_eq!(
            started.chunk,
            begin["reply"]["chunk_bytes"].as_u64().unwrap() as usize
        );
        // The reply to append was not enough: status now proves the piece landed.
        let (write, service) = writer(vec![
            Step::status(id, &[0]),
            Step::status(id, &[0]),
            Step::commit(id),
        ]);
        assert_eq!(
            upload(write, "upload".into(), mime.into(), data, Some(started))
                .await
                .unwrap(),
            id
        );
        assert!(service.0.lock().unwrap().is_empty());
    }
}

#[test]
fn recorded_framed_upload_refusals_are_not_retryable() {
    for name in [
        "refused-framed-append-both-forms",
        "refused-framed-append-wrong-length",
    ] {
        let refused = sample(name);
        assert_eq!(refused["outcome"], "error");
        assert_eq!(
            refused["request"]["method"],
            Op::CoreAttachmentAppend.name()
        );
        let refusal = CallError::Module(serde_json::from_value(refused["reply"].clone()).unwrap());
        assert!(
            described(Op::CoreAttachmentAppend, "upload", &refusal)
                .waits
                .is_none()
        );
    }
}
