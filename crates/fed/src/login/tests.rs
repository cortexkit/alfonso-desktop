use std::collections::BTreeMap;

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    task::JoinHandle,
    time::timeout,
};

use super::*;

const VECTORS: &str = include_str!("../../../../fixtures/account-login-vectors-v1/replies.json");
const HANDLE: &str = "<login_handle>";
const UNKNOWN_HANDLE: &str = "<unknown_login_handle>";
const EMAIL: &str = "account-login-vectors@example.test";
const CODE: &str = "<email_code>";
const WRONG_CODE: &str = "<wrong_code>";
const JWT: &str = "<account_jwt>";
const CONTEXT: &str = "<signin_context>";
const TEST_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Request {
    method: String,
    path: String,
    body: Option<String>,
}

#[derive(Deserialize)]
struct Vector {
    name: String,
    request: Request,
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

async fn replay(vector: Vector) -> (LoginClient, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap())
        .parse()
        .unwrap();
    let server = tokio::spawn(async move {
        timeout(TEST_TIMEOUT, async {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(socket);
            let mut line = String::new();
            socket.read_line(&mut line).await.unwrap();
            let mut request_line = line.split_whitespace();
            let method = request_line.next().unwrap().to_owned();
            let path = request_line.next().unwrap().to_owned();
            let mut length = 0;
            loop {
                line.clear();
                assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                let (key, value) = line.split_once(':').unwrap();
                if key.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            socket.read_exact(&mut body).await.unwrap();
            let body = (!body.is_empty()).then(|| String::from_utf8(body).unwrap());
            assert_eq!(
                Request { method, path, body },
                vector.request,
                "{}",
                vector.name
            );

            let mut reply = format!(
                "HTTP/1.1 {} Replay\r\nConnection: close\r\nContent-Length: {}\r\n",
                vector.status,
                vector.body.len()
            );
            for (key, value) in vector.headers {
                reply.push_str(&format!("{key}: {value}\r\n"));
            }
            reply.push_str("\r\n");
            reply.push_str(&vector.body);
            socket.write_all(reply.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        })
        .await
        .expect("the client must send one request");
    });
    (LoginClient::with_origin(origin).unwrap(), server)
}

fn assert_credentials(signin: &SignIn) {
    assert_eq!(signin.account_jwt(), JWT);
    assert_eq!(signin.signin_context(), CONTEXT);
    assert_eq!(
        signin.signin_context_deadline() - signin.received_at(),
        Duration::from_secs(300)
    );
    assert!(signin.received_at() <= Instant::now());
}

fn assert_refusal<T: fmt::Debug>(result: Result<T, LoginError>, status: u16, code: &str) {
    match result.unwrap_err() {
        LoginError::Refused {
            status: actual,
            code: actual_code,
            retry_after,
        } => {
            assert_eq!(actual.as_u16(), status);
            assert_eq!(actual_code.as_deref(), Some(code));
            assert_eq!(retry_after, None);
        }
        other => panic!("expected HTTP {status} {code}, got {other:?}"),
    }
}

fn assert_rate_limit<T: fmt::Debug>(result: Result<T, LoginError>, wait: u64) {
    match result.unwrap_err() {
        LoginError::RateLimited { code, retry_after } => {
            assert_eq!(code.as_deref(), Some("rate_limited"));
            assert_eq!(retry_after, Some(Duration::from_secs(wait)));
        }
        other => panic!("expected an IP rate limit, got {other:?}"),
    }
}

#[tokio::test]
async fn replays_all_tagged_account_login_vectors() {
    let vectors: Vec<Vector> = serde_json::from_str(VECTORS).unwrap();
    assert_eq!(vectors.len(), 35);
    for vector in vectors {
        let name = vector.name.clone();
        let path = vector.request.path.clone();
        let body = vector.request.body.clone();
        let (client, server) = replay(vector).await;
        match name.as_str() {
            "github-start" | "google-start" => {
                let (provider, uri, expires_in) = if name == "github-start" {
                    (
                        DeviceProvider::GitHub,
                        "https://github.com/login/device",
                        900,
                    )
                } else {
                    (
                        DeviceProvider::Google,
                        "https://www.google.com/device",
                        1800,
                    )
                };
                let start = client.start_device(provider).await.unwrap();
                assert_eq!(start.login_handle, HANDLE);
                assert_eq!(start.user_code, "<user_code>");
                assert_eq!(start.verification_uri, uri);
                assert_eq!(start.interval, Duration::from_secs(5));
                assert_eq!(start.expires_in, Duration::from_secs(expires_in));
            }
            "start-provider-error" => {
                assert_refusal(
                    client.start_device(DeviceProvider::GitHub).await,
                    502,
                    "provider_error",
                );
            }
            "start-ip-rate-limited" => {
                assert_rate_limit(client.start_device(DeviceProvider::GitHub).await, 900);
            }
            "poll-slow-down" | "poll-provider-slow-down" | "poll-pending" => {
                let outcome = client.poll(HANDLE).await.unwrap();
                if name == "poll-pending" {
                    assert!(matches!(outcome.status, LoginStatus::Pending));
                } else {
                    assert!(matches!(outcome.status, LoginStatus::SlowDown));
                }
                let wait = if name == "poll-provider-slow-down" {
                    10
                } else {
                    5
                };
                assert_eq!(outcome.retry_after, Some(Duration::from_secs(wait)));
            }
            "poll-complete" | "verify-complete" => {
                let outcome = if name == "poll-complete" {
                    client.poll(HANDLE).await
                } else {
                    client.verify(HANDLE, CODE).await
                }
                .unwrap();
                let LoginStatus::Complete(signin) = outcome.status else {
                    panic!("expected completed sign-in, got {outcome:?}");
                };
                assert_credentials(&signin);
                assert_eq!(outcome.retry_after, None);
            }
            "poll-unknown-handle" | "poll-provider-error" | "poll-denied" => {
                let handle = if name == "poll-unknown-handle" {
                    UNKNOWN_HANDLE
                } else {
                    HANDLE
                };
                let outcome = client.poll(handle).await.unwrap();
                assert!(matches!(
                    (name.as_str(), outcome.status),
                    ("poll-unknown-handle", LoginStatus::Expired)
                        | ("poll-provider-error", LoginStatus::ProviderError)
                        | ("poll-denied", LoginStatus::Denied)
                ));
                assert_eq!(outcome.retry_after, None);
            }
            "poll-ip-rate-limited" => assert_rate_limit(client.poll(UNKNOWN_HANDLE).await, 900),
            "email-start" | "email-address-rate-limited" => {
                let expected = if name == "email-start" {
                    EmailStatus::Sent
                } else {
                    EmailStatus::RateLimited
                };
                let start = client.start_email(EMAIL).await.unwrap();
                assert_eq!(start.status, expected);
                assert_eq!(start.login_handle, HANDLE);
                assert_eq!(start.expires_in, Duration::from_secs(600));
            }
            "email-invalid-address" => {
                assert_refusal(client.start_email("invalid").await, 400, "bad_request")
            }
            "email-ip-rate-limited" => assert_rate_limit(client.start_email(EMAIL).await, 900),
            "apple-start" => {
                let start = client.start_apple().await.unwrap();
                assert_eq!(start.login_handle, HANDLE);
                let url = Url::parse(&start.authorize_url).unwrap();
                assert_eq!(
                    url.origin().ascii_serialization(),
                    "https://appleid.apple.com"
                );
                assert_eq!(url.path(), "/auth/authorize");
                assert_eq!(
                    url.query_pairs().find(|(key, _)| key == "state").unwrap().1,
                    HANDLE
                );
            }
            "apple-ip-rate-limited" => assert_rate_limit(client.start_apple().await, 900),
            "verify-wrong-code" | "verify-too-many-attempts" | "verify-expired-handle" => {
                let code = if name == "verify-expired-handle" {
                    CODE
                } else {
                    WRONG_CODE
                };
                let outcome = client.verify(HANDLE, code).await.unwrap();
                assert!(matches!(
                    (name.as_str(), outcome.status),
                    ("verify-wrong-code", LoginStatus::Invalid)
                        | ("verify-too-many-attempts", LoginStatus::TooManyAttempts)
                        | ("verify-expired-handle", LoginStatus::Expired)
                ));
                assert_eq!(outcome.retry_after, None);
            }
            "verify-ip-rate-limited" => {
                assert_rate_limit(client.verify(UNKNOWN_HANDLE, WRONG_CODE).await, 900)
            }
            // These requests cannot be made by the ordinary sign-in API. Build them at
            // its private request boundary to exercise the same HTTP and refusal decoder.
            "start-wrong-http-method"
            | "poll-wrong-http-method"
            | "email-wrong-http-method"
            | "apple-wrong-http-method"
            | "verify-wrong-http-method" => {
                assert_refusal(
                    client.send(client.request(Method::GET, &path)).await,
                    404,
                    "not_found",
                );
            }
            "start-unknown-method"
            | "start-malformed-json"
            | "poll-missing-handle"
            | "verify-missing-code"
            | "start-unsupported-intent"
            | "email-unsupported-intent"
            | "apple-unsupported-intent" => {
                let request = client
                    .post(&path)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body.unwrap());
                let (status, code) = if name.ends_with("unsupported-intent") {
                    (403, "enrollment_method_unsupported")
                } else {
                    (400, "bad_request")
                };
                assert_refusal(client.send(request).await, status, code);
            }
            other => panic!("no assertions written for {other}"),
        }
        server.await.unwrap();
    }
}

fn post_reply(path: &str, request_body: &str, status: u16, body: &str) -> Vector {
    Vector {
        name: path.into(),
        request: Request {
            method: "POST".into(),
            path: path.into(),
            body: Some(request_body.into()),
        },
        status,
        headers: BTreeMap::from([("content-type".into(), "application/json".into())]),
        body: body.into(),
    }
}

#[tokio::test]
async fn unknown_poll_status_preserves_the_status_and_wait() {
    let (client, server) = replay(post_reply(
        "/v1/login/poll",
        r#"{"login_handle":"<login_handle>"}"#,
        200,
        r#"{"status":"awaiting_provider","retry_after":17,"account_jwt":{"next":"provider"}}"#,
    ))
    .await;
    let outcome = client.poll(HANDLE).await.unwrap();
    server.await.unwrap();
    assert!(
        matches!(outcome.status, LoginStatus::Unknown(ref status) if status == "awaiting_provider")
    );
    assert_eq!(outcome.retry_after, Some(Duration::from_secs(17)));
}

#[tokio::test]
async fn retry_after_header_is_the_429_wait() {
    let mut vector = post_reply(
        "/v1/login/poll",
        r#"{"login_handle":"<login_handle>"}"#,
        429,
        r#"{"error":"rate_limited","retry_after":4}"#,
    );
    vector.headers.insert("retry-after".into(), "123".into());
    let (client, server) = replay(vector).await;
    assert_rate_limit(client.poll(HANDLE).await, 123);
    server.await.unwrap();
}

#[tokio::test]
async fn passkey_prepares_authentication_and_redeems_with_the_same_handle() {
    let handle = "A".repeat(43);
    let browser_url = format!("https://account.cortexkit.io/login/passkey#{handle}");
    let (client, server) = replay(post_reply(
        "/v1/login/passkey/prepare",
        r#"{"mode":"authenticate"}"#,
        200,
        &format!(r#"{{"login_handle":"{handle}","browser_url":"{browser_url}","mode":"authenticate","expires_in":600}}"#),
    ))
    .await;
    let started = client.start_passkey_authentication().await.unwrap();
    server.await.unwrap();
    assert_eq!(started.login_handle, handle);
    assert_eq!(started.browser_url, browser_url);
    assert_eq!(started.mode, PasskeyMode::Authenticate);
    assert_eq!(started.expires_in, Duration::from_secs(600));

    let (client, server) = replay(post_reply(
        "/v1/login/verify",
        &format!(r#"{{"login_handle":"{handle}","code":"01234567"}}"#),
        200,
        r#"{"status":"complete","account_jwt":"<account_jwt>","signin_context":"<signin_context>"}"#,
    ))
    .await;
    let reply = client
        .verify(&started.login_handle, "01234567")
        .await
        .unwrap();
    server.await.unwrap();
    let LoginStatus::Complete(signin) = reply.status else {
        panic!("expected a completed passkey sign-in, got {reply:?}");
    };
    assert_credentials(&signin);
}

#[tokio::test]
async fn does_not_follow_a_redirect_that_would_resend_the_code() {
    let mut vector = post_reply(
        "/v1/login/verify",
        r#"{"login_handle":"<login_handle>","code":"<email_code>"}"#,
        307,
        r#"{"error":"redirect"}"#,
    );
    vector
        .headers
        .insert("location".into(), "/v1/login/verify".into());
    let (client, server) = replay(vector).await;
    assert_refusal(client.verify(HANDLE, CODE).await, 307, "redirect");
    server.await.unwrap();
}

#[test]
fn signin_debug_omits_both_credentials() {
    let signin = SignIn {
        secrets: SignInSecrets {
            account_jwt: Zeroizing::new(JWT.into()),
            signin_context: Zeroizing::new(CONTEXT.into()),
        },
        received_at: Instant::now(),
    };
    let debug = format!("{signin:?}");
    assert!(!debug.contains(JWT));
    assert!(!debug.contains(CONTEXT));
}
