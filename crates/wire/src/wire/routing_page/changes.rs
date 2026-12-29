//! What a draft would change, as routing works it out: always the whole
//! list of edits against the saved settings, never the last press alone.

use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::StrDeserializer;
use serde_json::Value;

use super::{LeftOutReason, NoticeCode, Number, Range, Refused, Share, UnknownReason};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Changes {
    /// Whether routing knows every effect. While it doesn't, `unknown` says
    /// why and the draft can't be saved on this page.
    pub complete: bool,
    pub unknown: Vec<UnknownReason>,
    /// The tasks whose jobs would get other models.
    pub tasks: Vec<TaskChange>,
    /// The panels that would seat other models.
    pub panels: Vec<PanelChange>,
    pub chat: ChatChange,
    pub rules: Vec<RuleChange>,
    /// Every other setting of this page that would change, whichever press
    /// caused it. Empty when left out: the draft samples come from before
    /// routing named them.
    #[serde(default)]
    pub settings: Vec<SettingChange>,
    /// Changed settings that this page doesn't show, one row each as it
    /// came.
    pub other: Vec<Value>,
    pub warnings: Vec<Warning>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TaskChange {
    pub id: String,
    pub before: Outcome,
    pub after: Outcome,
}

/// Who does a task's recent jobs under one version of the settings.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Outcome {
    pub mix: Option<Vec<Share>>,
    pub refused: Option<Refused>,
    pub ranges: Option<Vec<Range>>,
}

/// The models one group of reviewers has before and after, by id.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PanelChange {
    pub task: String,
    pub class: String,
    pub before: Vec<String>,
    pub after: Vec<String>,
}

/// The models that join and leave the list a person picks from in a chat,
/// by id.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ChatChange {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// One setting that would change. Its members differ with its kind, so the
/// row is kept whole: two rows are equal only when everything in them is.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct RuleChange(Value);

impl RuleChange {
    /// The task the setting belongs to, if it belongs to one.
    pub fn task(&self) -> Option<&str> {
        self.0.get("task")?.as_str()
    }

    /// The model the rule is for. None for a rule about a whole plan.
    pub fn model(&self) -> Option<&str> {
        self.0.get("target")?.get("model")?.as_str()
    }

    /// The plan the rule is for. None for a rule about one model.
    pub fn plan(&self) -> Option<&str> {
        self.0.get("target")?.get("plan")?.as_str()
    }

    /// Whether the change lets the task pick the model by itself where it
    /// ran only when somebody named it.
    pub fn starts_automatic(&self) -> bool {
        let is = |member: &str, state| self.0.get(member).and_then(Value::as_str) == Some(state);
        is("before", "named") && is("after", "automatic")
    }
}

/// A setting of this page other than a rule that would change. Kept whole,
/// for the same reason as [`RuleChange`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct SettingChange(Value);

impl SettingChange {
    /// The `kind` of the change that sets it.
    pub fn kind(&self) -> Option<&str> {
        self.text("kind")
    }

    /// What it belongs to: a task, a plan, or a panel of a task. None of
    /// them for a setting of the whole page.
    pub fn task(&self) -> Option<&str> {
        self.text("task")
    }

    pub fn plan(&self) -> Option<&str> {
        self.text("plan")
    }

    pub fn class(&self) -> Option<&str> {
        self.text("class")
    }

    /// The value that applied before, in the form of the change that sets
    /// it.
    pub fn before(&self) -> Option<&Value> {
        self.0.get("before")
    }

    /// The value that would apply after.
    pub fn after(&self) -> Option<&Value> {
        self.0.get("after")
    }

    fn text(&self, member: &str) -> Option<&str> {
        self.0.get(member)?.as_str()
    }
}

/// Something the person should know before saving.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Warning {
    pub code: NoticeCode,
    pub task: Option<String>,
    pub from_iq: Option<Number>,
    /// The plan it is about, where it is about a plan.
    pub plan: Option<String>,
    /// Why, as it came. Each kind of warning has reasons of its own.
    pub reason: Option<String>,
}

impl Warning {
    /// Why nothing is kept free of its plan, where it is about that.
    pub fn left_out(&self) -> Option<LeftOutReason> {
        let reason = self
            .reason
            .as_deref()
            .filter(|_| self.code == NoticeCode::KeepFreeLeftOut)?;
        let reason: StrDeserializer<'_, serde::de::value::Error> = reason.into_deserializer();
        LeftOutReason::deserialize(reason).ok()
    }
}
