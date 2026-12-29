//! Only Service Connections can say which repositories have permissions.
//! The setup helper finishing successfully says nothing about that.

use super::{Op, Request, body_refusal, request as wire_request, result_or_bare};
use crate::wire::bot_setup::valid_slug;
use serde::{Deserialize, Deserializer};
use serde_json::json;
use subc_client_rs::CallError;

/// Only ask on the Fonso's own computer. Another computer may answer `none`
/// even for a bot that is fully set up.
pub fn request(agent: &str) -> Request {
    wire_request(Op::GithubBot, &json!({"agent_id":agent}))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Refused {
    pub repository: String,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Waiting {
    pub repositories: Vec<String>,
    // Null while the card is being filed. Even when present, the card may
    // cover fewer repositories than the whole waiting list.
    #[serde(deserialize_with = "card")]
    pub card_id: Option<String>,
}

fn card<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(d)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum State {
    None,
    SettingUp,
    WaitingForApproval(Waiting),
    Ready {
        /// At least one permission per repository, not necessarily a write.
        repositories: Vec<String>,
        waiting: Option<Waiting>,
    },
    NoRepository,
    Disabled,
    Moving,
    Elsewhere,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Bot {
    pub slug: Option<String>,
    #[serde(flatten)]
    pub state: State,
    // The service omits this list if it has no refusals.
    #[serde(default)]
    pub refused: Vec<Refused>,
}

impl Bot {
    pub fn waiting(&self) -> Option<&Waiting> {
        match &self.state {
            State::WaitingForApproval(list) => Some(list),
            State::Ready { waiting, .. } => waiting.as_ref(),
            _ => None,
        }
    }
}

/// An unreadable reply must not offer to create a second bot.
pub fn reply(reply: Result<Vec<u8>, CallError>) -> Option<Bot> {
    let value = result_or_bare(&reply.ok()?).ok()?;
    if body_refusal(&value).is_some() {
        return None;
    }
    let bot: Bot = serde_json::from_value(value).ok()?;
    if matches!(bot.state, State::None) {
        return (bot.slug.is_none() && bot.refused.is_empty()).then_some(bot);
    }
    if !valid_slug(bot.slug.as_deref()?)
        || matches!(&bot.state, State::Ready { repositories, .. } if repositories.is_empty())
        || bot.waiting().is_some_and(|list| {
            list.repositories.is_empty()
                || list.card_id.as_ref().is_some_and(|id| id.trim().is_empty())
        })
    {
        return None;
    }
    Some(bot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn a_ready_bot_can_still_have_a_pending_card_and_a_refusal() {
        let mut count = 0;
        for line in fixture!("github-bot-state-v1/SHA256SUMS").lines() {
            let file = line.split_whitespace().last().unwrap();
            if !file.ends_with(".json") {
                continue;
            }
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/github-bot-state-v1")
                .join(file);
            let sample: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            let ask = &sample["request"];
            let sent = request(ask["params"]["agent_id"].as_str().unwrap());
            let body: Value = serde_json::from_slice(&sent.2).unwrap();
            assert_eq!(body["method"], ask["method"]);
            assert_eq!(body["params"], ask["params"]);
            let raw = &sample["reply"]["body"];
            let decode = |row: &Value| reply(Ok(serde_json::to_vec(row).unwrap()));
            let bot = decode(raw).unwrap_or_else(|| panic!("{file}"));
            assert_eq!(Some(&bot), decode(&json!({"result":raw})).as_ref());
            assert_eq!(bot.slug.as_deref(), raw["slug"].as_str());
            assert_eq!(
                bot.refused.len(),
                raw["refused"].as_array().map_or(0, Vec::len)
            );
            match file {
                "ready-and-waiting.json" => {
                    assert!(
                        matches!(&bot.state, State::Ready { repositories, .. } if repositories == &["example-org/alpha"])
                    );
                    let pending = bot.waiting().unwrap();
                    assert_eq!(pending.repositories, ["example-org/beta"]);
                    assert_eq!(pending.card_id.as_deref(), Some("card-1"));
                    assert_eq!(bot.refused[0].code, "bound_to_other_agent");
                }
                "waiting-for-approval-card-not-filed.json" => {
                    assert_eq!(bot.waiting().unwrap().card_id, None)
                }
                "waiting-for-approval.json" => {
                    assert_eq!(bot.waiting().unwrap().card_id.as_deref(), Some("card-1"))
                }
                "declined.json" => assert!(
                    matches!(bot.state, State::NoRepository)
                        && bot.refused.iter().all(|r| r.code == "declined")
                ),
                "none.json" => assert!(matches!(bot.state, State::None)),
                _ => assert!(bot.waiting().is_none()),
            }
            count += 1;
        }
        assert_eq!(count, 11);
    }

    #[test]
    fn unknown_and_incomplete_replies_do_not_mean_no_bot() {
        for row in [
            json!({"state":"later"}),
            json!({"state":"none", "slug":"saved"}),
            json!({"state":"moving"}),
            json!({"state":"ready","slug":"saved","repositories":[]}),
            json!({"state":"waiting_for_approval","slug":"saved","repositories":["a/b"]}),
            json!({"state":"none","error":{"code":"unavailable"}}),
        ] {
            assert_eq!(reply(Ok(serde_json::to_vec(&row).unwrap())), None, "{row}");
        }
    }
}
