use std::collections::BTreeMap;

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::timeout,
};

use super::*;

const VECTORS: &str = include_str!("../../../../fixtures/device-host-v1.1/routes.json");
const TEST_WAIT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
struct Vectors {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    request: Request,
    reply: Reply,
}

#[derive(Deserialize)]
struct Request {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

#[derive(Deserialize)]
struct Reply {
    status: u16,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    body: String,
}

async fn replay(case: Case, token: &str, host: &str) -> Result<Outcome, Failure> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut url = Url::parse(ROUTE).unwrap();
    url.set_scheme("http").unwrap();
    url.set_host(Some("127.0.0.1")).unwrap();
    url.set_port(Some(listener.local_addr().unwrap().port()))
        .unwrap();
    let server = async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = BufReader::new(socket);
        let mut line = String::new();
        socket.read_line(&mut line).await.unwrap();
        assert_eq!(
            line,
            format!("{} {} HTTP/1.1\r\n", case.request.method, case.request.path)
        );
        let mut headers = BTreeMap::new();
        loop {
            line.clear();
            assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            let (key, value) = line.split_once(':').unwrap();
            headers.insert(key.to_ascii_lowercase(), value.trim().to_owned());
        }
        // CF-Connecting-IP is inserted by the worker's edge, not the client.
        for header in ["Authorization", "Content-Type"] {
            assert!(headers.get(&header.to_ascii_lowercase()) == case.request.headers.get(header));
        }
        let mut body = vec![0; headers["content-length"].parse().unwrap()];
        socket.read_exact(&mut body).await.unwrap();
        assert_eq!(body, case.request.body.as_bytes(), "{}", case.name);
        let Reply {
            status,
            headers,
            body,
        } = case.reply;
        let mut reply = format!(
            "HTTP/1.1 {status} Replay\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        for (key, value) in headers {
            reply.push_str(&format!("{key}: {value}\r\n"));
        }
        reply.push_str("\r\n");
        reply.push_str(&body);
        socket.write_all(reply.as_bytes()).await.unwrap();
    };
    let client = client().unwrap();
    let (result, ()) = timeout(TEST_WAIT, async {
        tokio::join!(post(&client, url, token, host), server)
    })
    .await
    .expect("the test server and client must finish one request");
    result
}

#[tokio::test]
async fn every_recorded_host_request_and_reply() {
    let expected = BTreeMap::from([
        ("host not yet in account", Ok(Outcome::HostNotFound)),
        ("phone cannot name a host", Ok(Outcome::HostNotAllowed)),
        (
            "paired entry cannot name a host",
            Ok(Outcome::HostNotAllowed),
        ),
        (
            "app names its host with removals-other off",
            Ok(Outcome::Stored),
        ),
        ("repeat the same statement", Ok(Outcome::Stored)),
        (
            "another living host is already set",
            Ok(Outcome::HostAlreadySet),
        ),
        ("removed app token is refused", Err(Failure::Revoked)),
        ("host has been removed", Ok(Outcome::HostNotFound)),
        ("expired token is refused", Err(Failure::Expired)),
    ]);
    let vectors: Vectors = serde_json::from_str(VECTORS).unwrap();
    let mut observed = 0;
    for case in vectors.cases {
        // Only the host route belongs to this client; the other recordings
        // show what happens when another device removes the host.
        if case.request.path != "/v1/device/host" {
            continue;
        }
        observed += 1;
        let token = case.request.headers["Authorization"]
            .strip_prefix("Bearer ")
            .unwrap()
            .to_owned();
        let body: serde_json::Value = serde_json::from_str(&case.request.body).unwrap();
        let name = case.name.clone();
        assert_eq!(
            &replay(case, &token, body["host_device_id"].as_str().unwrap()).await,
            &expected[name.as_str()],
            "{name}"
        );
    }
    assert_eq!(observed, expected.len());
}

#[tokio::test]
async fn distinguishes_old_service_and_temporary_failures() {
    let template = serde_json::from_str::<serde_json::Value>(VECTORS).unwrap();
    for (status, wait, body, expected) in [
        (
            404,
            None,
            r#"{"error":"not_found"}"#,
            Ok(Outcome::NotSupported),
        ),
        (502, None, "no service", Err(Failure::Server)),
        (
            429,
            Some("120"),
            "wait",
            Err(Failure::RateLimited(Some(RetryAfter::Delay(
                Duration::from_secs(120),
            )))),
        ),
        (
            429,
            Some("Sun, 06 Nov 1994 08:49:37 GMT"),
            "wait",
            Err(Failure::RateLimited(Some(RetryAfter::Date(
                "Sun, 06 Nov 1994 08:49:37 GMT".into(),
            )))),
        ),
    ] {
        let mut case: Case = serde_json::from_value(template["cases"][0].clone()).unwrap();
        let token = case.request.headers["Authorization"]
            .strip_prefix("Bearer ")
            .unwrap()
            .to_owned();
        let request: serde_json::Value = serde_json::from_str(&case.request.body).unwrap();
        case.reply = Reply {
            status,
            headers: wait
                .into_iter()
                .map(|value| ("Retry-After".into(), value.into()))
                .collect(),
            body: body.into(),
        };
        assert_eq!(
            replay(case, &token, request["host_device_id"].as_str().unwrap()).await,
            expected
        );
    }
}

#[test]
fn rejects_app_as_its_own_host_and_noncanonical_ids() {
    let own = "a".repeat(64);
    assert_eq!(check_host(&own, &own), Err(Failure::SelfHost));
    assert_eq!(check_host(&"A".repeat(64), &own), Err(Failure::InvalidHost));
    assert_eq!(check_host(&"b".repeat(63), &own), Err(Failure::InvalidHost));
    assert_eq!(check_host(&"b".repeat(64), &own), Ok(()));
}
