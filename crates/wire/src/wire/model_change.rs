//! The cost read goes to the same computer and names the same chat and
//! selection as a model change. It cannot itself change the model.

use super::{Op, head_model::Selection};
pub use model_change::ModelFrom;
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};

/// Distinguishes an older service (or a pairing that does not share this
/// read) from a read that may work but did not answer this time.
pub fn costs_not_offered(error: &subc_client_rs::CallError) -> bool {
    use subc_client_rs::CallError;
    super::conn::not_offered_code(error).is_some()
        || matches!(error, CallError::Module(refusal) if refusal.code == "unsupported")
        || matches!(error, CallError::NotSent(cause) if cause.is::<super::conn::details_catalog::DetailsUnavailable>())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target<'a> {
    Fonso(&'a str),
    QuickSession(&'a str),
}

impl Target<'_> {
    /// The same target and selection are sent whether or not its runner
    /// supports choosing the moment of the change.
    pub fn write(self, model: &Selection, moment: &Moment) -> (Op, Value) {
        let (_, mut params) = self.costs(model);
        let op = match self {
            Self::Fonso(_) => Op::CoreRunnerHeadSetModel,
            Self::QuickSession(_) => Op::CoreSessionSetModel,
        };
        if let Some(from) = moment.model_from() {
            params["model_from"] = json!(from);
        }
        if let Moment::NextStep(basis) = moment {
            params["model_basis"] = json!(basis);
        }
        (op, params)
    }

    pub fn costs(self, model: &Selection) -> (Op, Value) {
        match self {
            Self::Fonso(id) => (
                Op::CoreRunnerHeadModelChangeCosts,
                json!({"agent_id":id,"model":model}),
            ),
            Self::QuickSession(id) => (
                Op::CoreSessionModelChangeCosts,
                json!({"id":id,"model":model}),
            ),
        }
    }

    /// Check the target before handing the original result to the common
    /// reader. A session id and a Fonso id are different namespaces, even
    /// when the strings happen to match.
    pub fn result(self, body: &[u8]) -> Option<&[u8]> {
        #[derive(Deserialize)]
        struct Reply<'a> {
            #[serde(borrow)]
            result: &'a RawValue,
        }
        #[derive(Deserialize)]
        struct Identity {
            agent_id: Option<String>,
            id: Option<String>,
        }
        let raw = match serde_json::from_slice::<Reply<'_>>(body) {
            Ok(reply) => reply.result.get().as_bytes(),
            Err(_) => body,
        };
        let at: Identity = serde_json::from_slice(raw).ok()?;
        let (expected, actual) = match self {
            Self::Fonso(expected) if at.id.is_none() => (expected, at.agent_id?),
            Self::QuickSession(expected) if at.agent_id.is_none() => (expected, at.id?),
            _ => return None,
        };
        (!expected.trim().is_empty() && actual == expected).then_some(raw)
    }
}

/// A request always carries the basis for the next step, and never carries
/// one with any other moment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Moment {
    #[default]
    Unspecified,
    NextRun,
    NextStep(String),
}

impl Moment {
    pub fn model_from(&self) -> Option<ModelFrom> {
        match self {
            Self::Unspecified => None,
            Self::NextRun => Some(ModelFrom::NextRun),
            Self::NextStep(_) => Some(ModelFrom::NextStep),
        }
    }

    pub fn from_parts(from: Option<ModelFrom>, basis: Option<String>) -> Option<Self> {
        Some(match (from, basis) {
            (None, None) => Self::Unspecified,
            (Some(ModelFrom::NextRun), None) => Self::NextRun,
            (Some(ModelFrom::NextStep), Some(basis)) if !basis.is_empty() => Self::NextStep(basis),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_cost_reads_name_the_selected_chat_effort_and_speed() {
        let picked = Selection {
            variant: Some("high".into()),
            service_tier: Some("fast".into()),
            ..Selection::plain("provider", "model")
        };
        for (target, key, name, write) in [
            (
                Target::Fonso("example"),
                "agent_id",
                "runner_head.model_change_costs",
                Op::CoreRunnerHeadSetModel,
            ),
            (
                Target::QuickSession("example"),
                "id",
                "session.model_change_costs",
                Op::CoreSessionSetModel,
            ),
        ] {
            let (op, params) = target.costs(&picked);
            assert_ne!(op, write);
            assert_eq!(op.name(), name);
            assert_eq!(op.module(), write.module());
            assert_eq!(op.reach(), write.reach());
            assert_eq!(op.far_module(), write.far_module());
            assert_eq!(
                params,
                json!({(key): "example", "model":{"provider":"provider","model":"model","variant":"high","service_tier":"fast"}})
            );
        }
    }

    #[test]
    fn the_cost_reader_gets_only_the_original_result_for_its_chat() {
        let a = Target::Fonso("abc");
        let b = Target::QuickSession("abc");
        for (target, wrong, value) in [
            (
                a,
                b,
                r#"{"agent_id":"abc", "ask":false,"next_step":[],"next_run":[]}"#,
            ),
            (b, a, r#"{"id":"abc", "ask":true,"basis":"opaque"}"#),
        ] {
            let body = format!(r#"{{"result":{value}}}"#);
            assert_eq!(target.result(body.as_bytes()), Some(value.as_bytes()));
            assert!(wrong.result(body.as_bytes()).is_none());
            assert!(
                target
                    .result(body.replace("abc", "def").as_bytes())
                    .is_none()
            );
            assert!(
                target
                    .result(br#"{"result":{"id":"abc","agent_id":"abc"}}"#)
                    .is_none()
            );
            assert!(
                target
                    .result(br#"{"error":{"code":"unavailable"}}"#)
                    .is_none()
            );
        }
        assert!(
            a.result(br#"{"result":{"agent_id":"def","agent_id":"abc"}}"#)
                .is_none()
        );
    }
}
