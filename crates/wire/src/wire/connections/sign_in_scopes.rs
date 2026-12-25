//! The permissions the installed plugins of one service need, all together.
//! A saved Google or Slack sign-in covers only what was asked for when it was
//! made, so a plugin installed later has none of its own. Signing in again
//! with this list brings them along.

use serde_json::{Value, json};

use super::{Op, Request, request as wire_request, result_or_bare};

/// The most permissions the vault takes for one sign-in.
const MOST: usize = 64;

pub fn request(provider: &str) -> Request {
    wire_request(
        Op::ConnectionsSignInScopes,
        &json!({ "provider": provider }),
    )
}

/// The permissions for `provider`, each once; empty when no plugin needs
/// any. None for a reply about another service, one that can't be read, and
/// one with more permissions than a sign-in may ask for.
pub fn decode(provider: &str, body: &[u8]) -> Option<Vec<String>> {
    let reply = result_or_bare(body).ok()?;
    if reply.get("provider")?.as_str()? != provider {
        return None;
    }
    distinct(reply.get("scopes")?)
}

/// The permissions `listed` names, each once and in its order. None for
/// anything but a list of names, and for more than a sign-in may ask for.
pub(super) fn distinct(listed: &Value) -> Option<Vec<String>> {
    let mut scopes: Vec<String> = Vec::new();
    for scope in listed.as_array()? {
        let scope = scope.as_str().filter(|scope| !scope.trim().is_empty())?;
        if !scopes.iter().any(|kept| kept == scope) {
            scopes.push(scope.to_owned());
        }
    }
    (scopes.len() <= MOST).then_some(scopes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The body of a recorded exchange's reply.
    fn recorded(exchange: &Value) -> Vec<u8> {
        serde_json::to_vec(&exchange["reply"]["body"]).unwrap()
    }

    fn sample(name: &str) -> Value {
        let path = format!(
            "{}/../../fixtures/connections-app-v1.17/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn the_recorded_replies_give_the_union_and_an_empty_list() {
        let union = sample("sign-in-scopes-union");
        let (_, _, sent) = request("google-workspace");
        assert_eq!(
            serde_json::from_slice::<Value>(&sent).unwrap(),
            union["request"]
        );
        assert_eq!(
            decode("google-workspace", &recorded(&union)).unwrap(),
            [
                "https://www.googleapis.com/auth/documents.readonly",
                "https://www.googleapis.com/auth/drive.file",
                "https://www.googleapis.com/auth/drive.readonly",
            ]
        );
        let empty = sample("sign-in-scopes-empty");
        assert_eq!(decode("google-workspace", &recorded(&empty)), Some(vec![]));
        assert_eq!(
            decode("slack", &recorded(&union)),
            None,
            "a reply about another service is no answer"
        );
        let refused = sample("sign-in-scopes-invalid");
        assert_eq!(decode("google-workspace", &recorded(&refused)), None);
    }

    #[test]
    fn a_list_that_a_sign_in_could_not_ask_for_is_no_answer() {
        let reply = |scopes: Vec<String>| {
            serde_json::to_vec(&json!({"provider": "slack", "scopes": scopes})).unwrap()
        };
        let many = |n: usize| (0..n).map(|n| format!("scope-{n}")).collect::<Vec<_>>();
        assert_eq!(decode("slack", &reply(many(64))).unwrap().len(), 64);
        assert_eq!(decode("slack", &reply(many(65))), None);
        let twice = vec!["chat:write".to_owned(), "chat:write".to_owned()];
        assert_eq!(decode("slack", &reply(twice)).unwrap(), ["chat:write"]);
        assert_eq!(decode("slack", &reply(vec![" ".into()])), None);
        assert_eq!(decode("slack", b"{}"), None);
        assert_eq!(decode("slack", b"no"), None);
    }
}
