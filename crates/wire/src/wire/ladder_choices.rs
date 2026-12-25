//! Tasks and interactive chats follow different model selection rules.
//! Only Routing knows which values are allowed and unambiguous for a task.

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize};
use subc_client_rs::{CallError, SubcConsumer};

use super::{
    Op, call_options, call_routing_with_module, head_model::Billing, setting_status::Object,
};

/// The task key from the setting, not its translated name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Query {
    pub consumer: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    Refused(String),
    OtherModule,
    Malformed,
}

impl Query {
    pub async fn read(
        &self,
        client: &SubcConsumer,
        expected_module: &str,
    ) -> Result<Choices, Failure> {
        let (module, bytes) =
            call_routing_with_module(client, Op::RoutingLadderChoices, self, call_options())
                .await
                .map_err(|error| match error {
                    CallError::Module(refusal) => Failure::Refused(refusal.code),
                    _ => Failure::Unreachable,
                })?;
        Self::accept(expected_module, &module, &bytes)
    }

    /// Recheck who supplied the list. The active routing provider can
    /// change between opening the picker and sending the request.
    pub fn accept(
        expected_module: &str,
        answered_by: &str,
        bytes: &[u8],
    ) -> Result<Choices, Failure> {
        if expected_module != answered_by {
            return Err(Failure::OtherModule);
        }
        let Object(Envelope {
            result: Object(result),
        }) = serde_json::from_slice(bytes).map_err(|_| Failure::Malformed)?;
        result.validate()?;
        Ok(result)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    result: Object<Choices>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    #[serde(deserialize_with = "objects")]
    pub models: Vec<Model>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub provider: String,
    pub model: String,
    /// No account is needed when omitted. This does not quote a zero price.
    #[serde(default, deserialize_with = "billing")]
    pub billing: Billing,
    #[serde(deserialize_with = "objects")]
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// The exact setting value, never reconstructed from a display label.
    pub value: String,
    /// Only omission denotes the default. `none` is an explicit choice.
    #[serde(default, deserialize_with = "variant")]
    pub variant: Option<String>,
}

fn objects<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Vec::<Object<T>>::deserialize(d).map(|rows| rows.into_iter().map(|Object(row)| row).collect())
}

fn variant<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

fn billing<'de, D: Deserializer<'de>>(d: D) -> Result<Billing, D::Error> {
    match String::deserialize(d)?.as_str() {
        "subscription" => Ok(Billing::Subscription),
        "per_token" => Ok(Billing::PayPerToken),
        _ => Err(serde::de::Error::custom("unrecognized billing")),
    }
}

impl Choices {
    /// Match a saved entry only by the full returned value. Neither a
    /// colon nor a second slash proves that an effort was set.
    pub fn find(&self, saved: &str) -> Option<(&Model, &Choice)> {
        self.models.iter().find_map(|model| {
            model
                .choices
                .iter()
                .find(|c| c.value == saved)
                .map(|choice| (model, choice))
        })
    }

    fn validate(&self) -> Result<(), Failure> {
        let mut ids = HashSet::new();
        for row in &self.models {
            if !super::head_model::usable(&row.provider, &row.model)
                || row.choices.is_empty()
                || !ids.insert(format!("{}/{}", row.provider, row.model))
            {
                return Err(Failure::Malformed);
            }
        }
        // Even a model with no default owns its full id. Reject a suffix
        // colliding with that id regardless of which row came first.
        let mut values = HashSet::new();
        for row in &self.models {
            let id = format!("{}/{}", row.provider, row.model);
            for choice in &row.choices {
                let agrees = match &choice.variant {
                    None => choice.value == id,
                    Some(effort) => {
                        !effort.is_empty()
                            && !effort.chars().any(|c| c.is_control() || c.is_whitespace())
                            && choice
                                .value
                                .strip_prefix(&id)
                                .and_then(|rest| rest.strip_prefix(':'))
                                == Some(effort.as_str())
                            && !ids.contains(&choice.value)
                    }
                };
                if !agrees || !values.insert(&choice.value) {
                    return Err(Failure::Malformed);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
