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
    accept_language: Option<String>,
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
            let mut accept_language = None;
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
                if key.eq_ignore_ascii_case("accept-language") {
                    assert!(accept_language.replace(value.trim().to_owned()).is_none());
                }
            }
            let mut body = vec![0; length];
            socket.read_exact(&mut body).await.unwrap();
            let body = (!body.is_empty()).then(|| String::from_utf8(body).unwrap());
            assert_eq!(
                Request {
                    method,
                    path,
                    body,
                    accept_language,
                },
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
    let mut client = LoginClient::with_origin(origin).unwrap();
    client.start_language = || accept_language(std::iter::empty::<&str>());
    (client, server)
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
                let outcome = client.poll(HANDLE, SecondAccount::No).await.unwrap();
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
                    client.poll(HANDLE, SecondAccount::No).await
                } else {
                    client.verify(HANDLE, CODE, SecondAccount::No).await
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
                let outcome = client.poll(handle, SecondAccount::No).await.unwrap();
                assert!(matches!(
                    (name.as_str(), outcome.status),
                    ("poll-unknown-handle", LoginStatus::Expired)
                        | ("poll-provider-error", LoginStatus::ProviderError)
                        | ("poll-denied", LoginStatus::Denied)
                ));
                assert_eq!(outcome.retry_after, None);
            }
            "poll-ip-rate-limited" => {
                assert_rate_limit(client.poll(UNKNOWN_HANDLE, SecondAccount::No).await, 900)
            }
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
                let outcome = client
                    .verify(HANDLE, code, SecondAccount::No)
                    .await
                    .unwrap();
                assert!(matches!(
                    (name.as_str(), outcome.status),
                    ("verify-wrong-code", LoginStatus::Invalid)
                        | ("verify-too-many-attempts", LoginStatus::TooManyAttempts)
                        | ("verify-expired-handle", LoginStatus::Expired)
                ));
                assert_eq!(outcome.retry_after, None);
            }
            "verify-ip-rate-limited" => assert_rate_limit(
                client
                    .verify(UNKNOWN_HANDLE, WRONG_CODE, SecondAccount::No)
                    .await,
                900,
            ),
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
            accept_language: None,
        },
        status,
        headers: BTreeMap::from([("content-type".into(), "application/json".into())]),
        body: body.into(),
    }
}

#[test]
fn language_header_uses_up_to_five_distinct_valid_tags_in_order() {
    for (languages, expected) in [
        (&["tr-TR"][..], Some("tr-TR")),
        (
            &["tr-TR", "tr", "en-US", "en"],
            Some("tr-TR,tr;q=0.9,en-US;q=0.8,en;q=0.7"),
        ),
        (&["en-US", "EN-us", "fr", "fr"], Some("en-US,fr;q=0.9")),
        (
            &["fr", "en", "de", "es", "tr", "it"],
            Some("fr,en;q=0.9,de;q=0.8,es;q=0.7,tr;q=0.6"),
        ),
        (
            &["en--US", "tr;q=0.9", "it\r\nX: y", "zh-Hant-TW", "fr"],
            Some("zh-Hant-TW,fr;q=0.9"),
        ),
        (&["C", "C-UTF-8", "POSIX"], None),
        (&[], None),
    ] {
        let value = accept_language(languages.iter().copied());
        assert_eq!(
            value.as_ref().map(|value| value.to_str().unwrap()),
            expected,
            "{languages:?}"
        );
    }
}

#[tokio::test]
async fn every_start_sends_preferred_languages_for_sign_in_and_deletion() {
    for intent in [None, Some(crate::deletion::ACCOUNT_DELETE_INTENT)] {
        for (path, mut body) in [
            ("/v1/login/start", serde_json::json!({ "method": "github" })),
            (
                "/v1/login/email/start",
                serde_json::json!({ "email": EMAIL }),
            ),
            ("/v1/login/apple/start", serde_json::json!({})),
            (
                "/v1/login/passkey/prepare",
                serde_json::json!({ "mode": "authenticate" }),
            ),
        ] {
            if let Some(intent) = intent {
                body["intent"] = intent.into();
            }
            let mut vector = post_reply(path, &body.to_string(), 400, r#"{"error":"bad_request"}"#);
            if path == "/v1/login/apple/start" && intent.is_none() {
                vector.request.body = None;
            }
            vector.request.accept_language = Some("tr-TR,tr;q=0.9,en-US;q=0.8,en;q=0.7".into());
            let (mut client, server) = replay(vector).await;
            client.intent = intent;
            client.start_language = || accept_language(["tr-TR", "tr", "en-US", "en"]);
            match path {
                "/v1/login/start" => assert_refusal(
                    client.start_device(DeviceProvider::GitHub).await,
                    400,
                    "bad_request",
                ),
                "/v1/login/email/start" => {
                    assert_refusal(client.start_email(EMAIL).await, 400, "bad_request")
                }
                "/v1/login/apple/start" => {
                    assert_refusal(client.start_apple().await, 400, "bad_request")
                }
                "/v1/login/passkey/prepare" => assert_refusal(
                    client.start_passkey_authentication().await,
                    400,
                    "bad_request",
                ),
                _ => unreachable!(),
            }
            server.await.unwrap();
        }
    }
}

#[tokio::test]
async fn finishing_sign_in_does_not_read_or_send_preferred_languages() {
    let (mut client, server) = replay(post_reply(
        "/v1/login/poll",
        r#"{"login_handle":"<login_handle>"}"#,
        200,
        r#"{"status":"pending"}"#,
    ))
    .await;
    client.start_language = || panic!("poll must not read preferred languages");
    client.poll(HANDLE, SecondAccount::No).await.unwrap();
    server.await.unwrap();

    let (mut client, server) = replay(post_reply(
        "/v1/login/verify",
        r#"{"login_handle":"<login_handle>","code":"<email_code>"}"#,
        200,
        r#"{"status":"pending"}"#,
    ))
    .await;
    client.start_language = || panic!("verify must not read preferred languages");
    client
        .verify(HANDLE, CODE, SecondAccount::No)
        .await
        .unwrap();
    server.await.unwrap();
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
    let outcome = client.poll(HANDLE, SecondAccount::No).await.unwrap();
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
    assert_rate_limit(client.poll(HANDLE, SecondAccount::No).await, 123);
    server.await.unwrap();
}

/// A typing mistake says so: before anything is sent where the app can tell,
/// and by the same words where only the service could.
#[tokio::test]
async fn a_mistyped_address_is_named_as_the_reason() {
    let (client, server) = replay(post_reply(
        "/v1/login/email/start",
        &format!(r#"{{"email":"{EMAIL}"}}"#),
        400,
        r#"{"error":"bad_request"}"#,
    ))
    .await;
    // The replay answers one request, so these must not have sent any.
    for typed in [
        "",
        "ada",
        "ada@",
        "@example.com",
        "a@b@c",
        "ada b@example.com",
    ] {
        let error = client.start_typed_email(typed).await.unwrap_err();
        assert!(matches!(error, LoginError::NotAnAddress), "{typed}");
    }
    let refused = client
        .start_typed_email(&format!(" {EMAIL} "))
        .await
        .unwrap_err();
    server.await.unwrap();
    assert_eq!(
        crate::desktop::login_words(&refused),
        "That doesn’t look like an email address."
    );
}

/// An earlier mail to the address came back, so no code can be sent there.
#[tokio::test]
async fn an_address_that_mail_cant_reach_is_named_as_the_reason() {
    let (client, server) = replay(post_reply(
        "/v1/login/email/start",
        &format!(r#"{{"email":"{EMAIL}"}}"#),
        422,
        r#"{"error":"email_undeliverable"}"#,
    ))
    .await;
    let refused = client.start_email(EMAIL).await.unwrap_err();
    server.await.unwrap();
    assert_eq!(
        crate::desktop::login_words(&refused),
        "We can\u{2019}t send email to this address. Check the spelling, or sign in another way."
    );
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
        .verify(&started.login_handle, "01234567", SecondAccount::No)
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
    assert_refusal(
        client.verify(HANDLE, CODE, SecondAccount::No).await,
        307,
        "redirect",
    );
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

async fn replay_deletion(vector: Vector) -> (LoginClient, JoinHandle<()>) {
    let (client, server) = replay(vector).await;
    let client = LoginClient {
        intent: Some(crate::deletion::ACCOUNT_DELETE_INTENT),
        ..client
    };
    (client, server)
}

#[tokio::test]
async fn address_has_account_is_only_409_with_that_code_and_reads_methods_tolerantly() {
    use LoginMethod::{Apple, GitHub, Passkey};
    let cases: Vec<(u16, &str, Option<Vec<LoginMethod>>)> = vec![
        (
            409,
            r#"{"error":"address_has_account","methods":["github"]}"#,
            Some(vec![GitHub]),
        ),
        (
            409,
            r#"{"error":"address_has_account","methods":["github","passkey"]}"#,
            Some(vec![GitHub, Passkey]),
        ),
        (
            409,
            r#"{"error":"address_has_account","methods":["passkey","future-way","github","github",7,null,"apple"]}"#,
            Some(vec![Passkey, GitHub, Apple]),
        ),
        (409, r#"{"error":"address_has_account"}"#, Some(Vec::new())),
        (
            409,
            r#"{"error":"address_has_account","methods":"github"}"#,
            Some(Vec::new()),
        ),
        (
            409,
            r#"{"error":"address_has_account","methods":null}"#,
            Some(Vec::new()),
        ),
        (
            409,
            r#"{"error":"address_has_account","methods":{"github":true}}"#,
            Some(Vec::new()),
        ),
        (
            409,
            r#"{"error":"other_conflict","methods":["github"]}"#,
            None,
        ),
        (
            409,
            r#"{"error":"address_has_account_extra","methods":["github"]}"#,
            None,
        ),
        (409, "not json", None),
        (
            400,
            r#"{"error":"address_has_account","methods":["github"]}"#,
            None,
        ),
    ];
    for (status, body, expected) in &cases {
        for via_verify in [false, true] {
            let reply = post_reply(
                if via_verify {
                    "/v1/login/verify"
                } else {
                    "/v1/login/poll"
                },
                if via_verify {
                    r#"{"login_handle":"<login_handle>","code":"<email_code>"}"#
                } else {
                    r#"{"login_handle":"<login_handle>"}"#
                },
                *status,
                body,
            );
            let (client, server) = replay(reply).await;
            let result = if via_verify {
                client.verify(HANDLE, CODE, SecondAccount::No).await
            } else {
                client.poll(HANDLE, SecondAccount::No).await
            };
            server.await.unwrap();
            let error = result.unwrap_err();
            match expected {
                Some(methods) => match &error {
                    LoginError::AddressHasAccount { methods: actual } => {
                        assert_eq!(actual, methods, "status {status}, body {body}")
                    }
                    other => {
                        panic!("expected address_has_account for {status} {body}, got {other:?}")
                    }
                },
                None => match &error {
                    LoginError::Refused { status: s, .. } => {
                        assert_eq!(*s, *status, "{body}")
                    }
                    other => panic!("expected refusal for {status} {body}, got {other:?}"),
                },
            }
        }
    }

    // A deletion's sign-in gets the same answer and decodes it the same way.
    for via_verify in [false, true] {
        let body = if via_verify {
            r#"{"error":"address_has_account","methods":["passkey"]}"#
        } else {
            r#"{"error":"address_has_account"}"#
        };
        let (client, server) = replay_deletion(post_reply(
            if via_verify {
                "/v1/login/verify"
            } else {
                "/v1/login/poll"
            },
            if via_verify {
                r#"{"login_handle":"<login_handle>","code":"<email_code>"}"#
            } else {
                r#"{"login_handle":"<login_handle>"}"#
            },
            409,
            body,
        ))
        .await;
        let error = if via_verify {
            client.verify_deletion(HANDLE, CODE).await.unwrap_err()
        } else {
            client.poll_deletion(HANDLE).await.unwrap_err()
        };
        server.await.unwrap();
        let expected = if via_verify {
            vec![Passkey]
        } else {
            Vec::new()
        };
        assert!(
            matches!(&error, LoginError::AddressHasAccount { methods: actual } if *actual == expected),
            "expected AddressHasAccount {expected:?}, got {error:?}"
        );
    }
}

#[tokio::test]
async fn second_account_is_in_finishing_bodies_only_when_asked_and_never_for_a_deletion() {
    let pending = r#"{"status":"pending"}"#;
    for (second, expected_body) in [
        (SecondAccount::No, r#"{"login_handle":"<login_handle>"}"#),
        (
            SecondAccount::Yes,
            r#"{"login_handle":"<login_handle>","second_account":true}"#,
        ),
    ] {
        let (client, server) =
            replay(post_reply("/v1/login/poll", expected_body, 200, pending)).await;
        assert!(matches!(
            client.poll(HANDLE, second).await.unwrap().status,
            LoginStatus::Pending
        ));
        server.await.unwrap();

        let verify_body = if second == SecondAccount::Yes {
            r#"{"login_handle":"<login_handle>","code":"<email_code>","second_account":true}"#
        } else {
            r#"{"login_handle":"<login_handle>","code":"<email_code>"}"#
        };
        let (client, server) =
            replay(post_reply("/v1/login/verify", verify_body, 200, pending)).await;
        assert!(matches!(
            client.verify(HANDLE, CODE, second).await.unwrap().status,
            LoginStatus::Pending
        ));
        server.await.unwrap();
    }

    // Deletion calls never send it, even on a client asked for it directly.
    let poll_body = r#"{"login_handle":"<login_handle>"}"#;
    let verify_body = r#"{"login_handle":"<login_handle>","code":"<email_code>"}"#;
    let (client, server) =
        replay_deletion(post_reply("/v1/login/poll", poll_body, 200, pending)).await;
    assert!(matches!(
        client.poll_deletion(HANDLE).await.unwrap().status,
        LoginStatus::Pending
    ));
    server.await.unwrap();

    let (client, server) =
        replay_deletion(post_reply("/v1/login/verify", verify_body, 200, pending)).await;
    assert!(matches!(
        client.verify_deletion(HANDLE, CODE).await.unwrap().status,
        LoginStatus::Pending
    ));
    server.await.unwrap();

    let (client, server) =
        replay_deletion(post_reply("/v1/login/poll", poll_body, 200, pending)).await;
    assert!(matches!(
        client
            .poll(HANDLE, SecondAccount::Yes)
            .await
            .unwrap()
            .status,
        LoginStatus::Pending
    ));
    server.await.unwrap();

    let (client, server) =
        replay_deletion(post_reply("/v1/login/verify", verify_body, 200, pending)).await;
    assert!(matches!(
        client
            .verify(HANDLE, CODE, SecondAccount::Yes)
            .await
            .unwrap()
            .status,
        LoginStatus::Pending
    ));
    server.await.unwrap();
}

const ADDRESS_REPLIES: &str =
    include_str!("../../../../fixtures/account-login-vectors-v3/replies.json");

#[tokio::test]
async fn replays_recorded_address_has_account_replies() {
    use LoginMethod::{Email, GitHub};

    let vectors: Vec<Vector> = serde_json::from_str(ADDRESS_REPLIES).unwrap();
    assert_eq!(vectors.len(), 9);
    for vector in vectors {
        assert_eq!(
            vector.headers.get("cache-control").map(String::as_str),
            Some("no-store")
        );
        let name = vector.name.clone();
        let path = vector.request.path.clone();
        let body = vector.request.body.clone();
        match name.as_str() {
            "verify-address-has-account" => {
                let (client, server) = replay(vector).await;
                let error = client
                    .verify(HANDLE, CODE, SecondAccount::No)
                    .await
                    .unwrap_err();
                server.await.unwrap();
                assert!(
                    matches!(error, LoginError::AddressHasAccount { methods } if methods == [GitHub])
                );
            }
            "email-start-account-delete" => {
                let (client, server) = replay_deletion(vector).await;
                let start = client
                    .start_email("known-address@example.com")
                    .await
                    .unwrap();
                server.await.unwrap();
                assert_eq!(start.status, EmailStatus::Sent);
                assert_eq!(start.login_handle, HANDLE);
            }
            "verify-account-delete-address-has-account" => {
                let (client, server) = replay_deletion(vector).await;
                let error = client.verify_deletion(HANDLE, CODE).await.unwrap_err();
                server.await.unwrap();
                assert!(
                    matches!(error, LoginError::AddressHasAccount { methods } if methods == [GitHub])
                );
            }
            "poll-address-has-account" | "poll-address-has-account-again" => {
                let (client, server) = replay(vector).await;
                let error = client.poll(HANDLE, SecondAccount::No).await.unwrap_err();
                server.await.unwrap();
                assert!(
                    matches!(error, LoginError::AddressHasAccount { methods } if methods == [GitHub])
                );
            }
            "apple-native-address-has-account" | "google-native-address-has-account" => {
                // Native complete routes belong to phone clients; build the
                // request at the boundary to exercise the shared decoder.
                let (client, server) = replay(vector).await;
                let request = client
                    .post(&path)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body.unwrap());
                let error = client.send(request).await.unwrap_err();
                server.await.unwrap();
                if name == "google-native-address-has-account" {
                    assert!(
                        matches!(error, LoginError::AddressHasAccount { methods } if methods == [GitHub, Email])
                    );
                } else {
                    assert!(
                        matches!(error, LoginError::AddressHasAccount { methods } if methods == [GitHub])
                    );
                }
            }
            "verify-second-account-not-a-boolean" => {
                // Never built by the client; replay the recorded 400 answer.
                let (client, server) = replay(vector).await;
                let request = client
                    .post(&path)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body.unwrap());
                let result = client.send(request).await;
                server.await.unwrap();
                assert_refusal(result, 400, "bad_request");
            }
            "verify-second-account" => {
                let (client, server) = replay(vector).await;
                let outcome = client
                    .verify(HANDLE, CODE, SecondAccount::Yes)
                    .await
                    .unwrap();
                server.await.unwrap();
                let LoginStatus::Complete(signin) = outcome.status else {
                    panic!("expected completed sign-in with second_account");
                };
                assert_credentials(&signin);
            }
            other => panic!("no assertions written for {other}"),
        }
    }
}
