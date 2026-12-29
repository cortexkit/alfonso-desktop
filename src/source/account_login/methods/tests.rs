use std::cell::RefCell;

use super::*;

const OFFERED: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/login-email-json-v1/methods.jsonl"
));

#[tokio::test]
async fn the_offline_probe_fails_closed_even_when_a_program_does_not_answer() {
    for (reply, expected) in [
        (Some((Some(0), OFFERED)), true),
        (Some((Some(said::UNKNOWN_ARGUMENTS), OFFERED)), false),
        (
            Some((Some(0), b"person@example.test: not JSON".as_slice())),
            false,
        ),
        (None, false),
    ] {
        let calls = RefCell::new(Vec::new());
        let checked = probe(None, |args: Vec<String>| {
            let version = args == ["--version"];
            calls.borrow_mut().push(args);
            async move {
                if version {
                    return Some((Some(0), b"ck 2.0\n".to_vec()));
                }
                match reply {
                    Some((exit, stdout)) => Some((exit, stdout.to_vec())),
                    None => std::future::pending().await,
                }
            }
        })
        .await;
        assert_eq!(checked.email, expected);
        let calls = calls.into_inner();
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().any(|args| args == &["--version"]));
        assert!(calls.contains(&said::methods_args()));
    }
}

#[tokio::test]
async fn an_unchanged_ck_keeps_the_first_answer_and_a_new_version_probes_again() {
    let calls = RefCell::new(Vec::new());
    let answer = |version: &'static [u8], methods_exit| {
        let calls = &calls;
        move |args: Vec<String>| {
            let is_version = args == ["--version"];
            calls.borrow_mut().push(args);
            std::future::ready(if is_version {
                Some((Some(0), version.to_vec()))
            } else {
                Some((Some(methods_exit), OFFERED.to_vec()))
            })
        }
    };
    let previous = probe(None, answer(b"ck 1\n", said::UNKNOWN_ARGUMENTS)).await;
    assert!(!previous.email);
    let previous = probe(Some(previous), answer(b"ck 1\r\n", 0)).await;
    assert!(!previous.email);
    let new = probe(Some(previous), answer(b"ck 2\n", 0)).await;
    assert!(new.email);
    assert_eq!(
        calls
            .into_inner()
            .iter()
            .filter(|args| **args == said::methods_args())
            .count(),
        2
    );
}
