//! Every sample of the device's side in Callosum's `remote-pairing-batch-v1`
//! goes through the readers and writers this app's side uses.

use std::sync::Mutex;

use cortexkit_fed_client::remote_pairing::BatchChannel;

use super::*;

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/remote-pairing-batch-v1"
);

fn read(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{DIR}/{name}")).unwrap()).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The valid and the invalid payloads of one operation's list.
fn payloads(operation: &str, list: &str) -> (Vec<Value>, Vec<Value>) {
    let items = read("operations.json")[operation][list]
        .as_array()
        .unwrap()
        .clone();
    let (invalid, valid): (Vec<_>, Vec<_>) = items
        .into_iter()
        .partition(|item| item.get("error_contains").is_some());
    let payload = |item: Value| item["payload"].clone();
    (
        valid.into_iter().map(payload).collect(),
        invalid.into_iter().map(payload).collect(),
    )
}

/// A request the runner hands the channel writes back as the sample, and a
/// bad one is refused before any channel sees it.
fn round_trips<T: serde::de::DeserializeOwned + Serialize>(operation: &str) {
    let (valid, invalid) = payloads(operation, "requests");
    assert!(!valid.is_empty());
    for sample in valid {
        let typed: T = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(payload(&typed).unwrap(), sample, "{operation}");
    }
    for bad in invalid {
        assert!(serde_json::from_value::<T>(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn the_device_requests_are_the_samples() {
    round_trips::<OfferWatchParams>("callosum.remote_pairing_offer_watch");
    round_trips::<OfferAcceptParams>("callosum.remote_pairing_offer_accept");
    round_trips::<OfferReportParams>("callosum.remote_pairing_offer_report");
}

#[test]
fn the_device_replies_read_as_the_samples_say() {
    let (notices, bad_notices) = payloads("callosum.remote_pairing_offer_watch", "replies");
    for notice in &notices {
        assert!(offer_notice(&bytes(notice)).is_ok());
        // The live reply may come inside a success body.
        assert!(offer_notice(&bytes(&serde_json::json!({ "result": notice }))).is_ok());
    }
    assert_eq!(bad_notices.len(), 5);
    for bad in bad_notices {
        assert_eq!(
            offer_notice(&bytes(&bad)).unwrap_err(),
            BatchChannelError::Protocol,
            "{bad}"
        );
    }
    for operation in [
        "callosum.remote_pairing_offer_accept",
        "callosum.remote_pairing_offer_report",
    ] {
        let (valid, invalid) = payloads(operation, "replies");
        for reply in valid {
            assert_eq!(acknowledged(&bytes(&reply)), Ok(()));
        }
        for bad in invalid {
            assert_eq!(acknowledged(&bytes(&bad)), Err(BatchChannelError::Protocol));
        }
    }
}

/// Each state sequence's view from the device reads, and each accept and
/// report it shows writes back as shown.
#[test]
fn every_sequence_reads_from_the_devices_side() {
    let (mut notices, mut accepts, mut reports) = (0, 0, 0);
    for entry in std::fs::read_dir(DIR).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name == "operations.json" {
            continue;
        }
        let sample = read(&name);
        if let Some(notice) = sample.get("d_watch") {
            offer_notice(&bytes(notice)).unwrap_or_else(|_| panic!("{name}: d_watch"));
            notices += 1;
        }
        if let Some(accept) = sample.get("accept") {
            let typed: OfferAcceptParams = serde_json::from_value(accept.clone()).unwrap();
            assert_eq!(&payload(&typed).unwrap(), accept, "{name}");
            accepts += 1;
        }
        if let Some(report) = sample.get("report") {
            let typed: OfferReportParams = serde_json::from_value(report.clone()).unwrap();
            assert_eq!(&payload(&typed).unwrap(), report, "{name}");
            reports += 1;
        }
    }
    assert!(notices > 20 && accepts > 0 && reports > 0);
}

/// A route that records each call and answers from a script.
struct Script {
    /// Each call by its method, and a watch as none.
    calls: Mutex<Vec<(Option<Method>, Value)>>,
    answer: Result<Vec<u8>, RouteError>,
    notices: Vec<Vec<u8>>,
}

impl LocalRoute for Script {
    fn call(
        &self,
        method: Method,
        params: Value,
    ) -> BoxFuture<'static, Result<Vec<u8>, RouteError>> {
        self.calls.lock().unwrap().push((Some(method), params));
        let answer = self.answer.clone();
        Box::pin(async move { answer })
    }

    fn watch(&self, params: Value) -> BoxFuture<'static, Result<Notices, RouteError>> {
        self.calls.lock().unwrap().push((None, params));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        for notice in &self.notices {
            tx.send(Ok(notice.clone())).unwrap();
        }
        Box::pin(async move { Ok(rx) })
    }
}

#[tokio::test]
async fn the_local_channel_sends_only_with_the_capability() {
    let (accepts, _) = payloads("callosum.remote_pairing_offer_accept", "requests");
    let with: OfferAcceptParams = serde_json::from_value(accepts[1].clone()).unwrap();
    let without: OfferAcceptParams = serde_json::from_value(accepts[0].clone()).unwrap();
    let route = Arc::new(Script {
        calls: Mutex::new(Vec::new()),
        answer: Ok(b"{}".to_vec()),
        notices: Vec::new(),
    });
    let channel = LocalChannel(route.clone());
    assert_eq!(channel.accept(with).await, Ok(()));
    assert_eq!(
        channel.accept(without).await,
        Err(BatchChannelError::Protocol)
    );
    assert_eq!(
        *route.calls.lock().unwrap(),
        [(Some(Method::Accept), accepts[1].clone())]
    );

    let refused = LocalChannel(Arc::new(Script {
        calls: Mutex::new(Vec::new()),
        answer: Err(RouteError::Refused),
        notices: Vec::new(),
    }));
    let (reports, _) = payloads("callosum.remote_pairing_offer_report", "requests");
    let report: OfferReportParams = serde_json::from_value(reports[1].clone()).unwrap();
    assert_eq!(
        refused.report(report).await,
        Err(BatchChannelError::Refused)
    );
}

#[tokio::test]
async fn the_local_watch_reads_each_notice() {
    let (notices, bad) = payloads("callosum.remote_pairing_offer_watch", "replies");
    let route = Arc::new(Script {
        calls: Mutex::new(Vec::new()),
        answer: Ok(Vec::new()),
        notices: vec![bytes(&notices[0]), bytes(&bad[0])],
    });
    let channel = LocalChannel(route.clone());
    assert!(
        channel
            .watch(OfferWatchParams { capability: None })
            .await
            .is_err(),
        "a local watch without the capability"
    );
    let (watches, _) = payloads("callosum.remote_pairing_offer_watch", "requests");
    let params: OfferWatchParams = serde_json::from_value(watches[0].clone()).unwrap();
    let mut watch = channel.watch(params).await.unwrap();
    assert!(watch.next().await.unwrap().is_ok());
    assert_eq!(
        watch.next().await.unwrap(),
        Err(BatchChannelError::Protocol)
    );
    assert_eq!(*route.calls.lock().unwrap(), [(None, watches[0].clone())]);
}
