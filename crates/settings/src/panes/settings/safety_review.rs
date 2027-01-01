//! The Safety level review when the service saves values even if the current
//! defaults already match the level.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::{Check, Entry, PlanView, SafetyLevel};
use crate::wire::settings::digest;

#[derive(Clone, Debug, Deserialize)]
pub struct ReviewField {
    pub module_id: String,
    pub module_name: String,
    pub path: String,
    pub title: String,
    pub from: String,
    pub to: String,
    #[serde(skip)]
    pub loosens: bool,
    #[serde(skip)]
    pub old: Option<serde_json::Value>,
    #[serde(skip)]
    pub new: Option<serde_json::Value>,
}

#[derive(Clone, Debug)]
pub struct RefusedPart {
    pub module_id: String,
    pub display_name: Option<String>,
    pub sentences: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Review {
    pub(super) plans: Vec<PlanView>,
    pub changes: Vec<ReviewField>,
    pub written: Vec<ReviewField>,
    pub refused: Vec<RefusedPart>,
    pub check: Check,
}

impl Review {
    /// Only plans the page can show completely may reach Apply. Equal old and
    /// new values mean the service saves a setting without changing what it
    /// does; the service's descriptions are only for display.
    /// The service leaves out policy-fixed values before it makes these plans.
    pub(super) fn new(
        level: SafetyLevel,
        entries: &[Entry],
        mut plans: Vec<PlanView>,
    ) -> Option<Self> {
        let mut changes = Vec::new();
        let mut written = Vec::new();
        let mut refused: Vec<RefusedPart> = Vec::new();
        let mut digests = BTreeSet::new();
        let mut fields = BTreeSet::new();
        let mut looser = 0;
        let mut all_tighten = true;
        for plan in &plans {
            if !digests.insert(&plan.digest) {
                return None;
            }
            if !plan.can_apply() {
                // A separate view can explain what's left out, but a view
                // that both changes and refuses fields can't be applied.
                if !plan.fields.is_empty() || !refused.is_empty() {
                    return None;
                }
                for refusal in &plan.refusals {
                    if let Some(part) = refused
                        .iter_mut()
                        .find(|p| p.module_id == refusal.module_id)
                    {
                        if !part.sentences.contains(&refusal.message) {
                            part.sentences.push(refusal.message.clone());
                        }
                    } else {
                        let display_name = entries
                            .iter()
                            .find(|entry| {
                                entry.module_id == refusal.module_id
                                    && !entry.display_name.trim().is_empty()
                                    && entry.display_name != entry.module_id
                            })
                            .map(|entry| entry.display_name.clone());
                        refused.push(RefusedPart {
                            module_id: refusal.module_id.clone(),
                            display_name,
                            sentences: vec![refusal.message.clone()],
                        });
                    }
                }
                continue;
            }
            if plan.nothing_to_approve
                || !plan.waiting_modules.is_empty()
                || plan.fields.is_empty()
                || digest(&plan.digest).is_err()
                || plan
                    .raw
                    .pointer("/plan/changeset/apply_plan/level_plan")?
                    .as_str()
                    != Some(level.id())
            {
                return None;
            }
            let texts: Vec<ReviewField> =
                serde_json::from_value(plan.raw.get("field_texts")?.clone()).ok()?;
            for field in &plan.fields {
                if field.project_id.is_some()
                    || field.new_source.as_deref() != Some("user")
                    || matches!(field.old_source.as_deref(), Some("project" | "workspace"))
                    || field.new.is_none()
                    || !fields.insert((&field.module_id, &field.path))
                {
                    return None;
                }
                let mut words = texts
                    .iter()
                    .find(|text| text.module_id == field.module_id && text.path == field.path)?
                    .clone();
                if field.old == field.new {
                    written.push(words);
                } else {
                    let direction = plan
                        .raw
                        .get("field_directions")
                        .and_then(serde_json::Value::as_array)
                        .and_then(|rows| {
                            rows.iter().find(|row| {
                                row.get("module_id").and_then(serde_json::Value::as_str)
                                    == Some(field.module_id.as_str())
                                    && row.get("path").and_then(serde_json::Value::as_str)
                                        == Some(field.path.as_str())
                            })
                        })
                        .and_then(|row| row.get("direction"))
                        .and_then(serde_json::Value::as_str);
                    words.loosens = direction == Some("loosens");
                    words.old = field.old.clone();
                    words.new = field.new.clone();
                    looser += usize::from(words.loosens);
                    all_tighten &= direction == Some("tightens");
                    changes.push(words);
                }
            }
        }
        plans.retain(PlanView::can_apply);
        let check = if looser > 0 {
            Check::Asks(looser)
        } else if all_tighten && !plans.iter().any(PlanView::asks) {
            Check::None
        } else {
            Check::MayAsk
        };
        Some(Self {
            plans,
            changes,
            written,
            refused,
            check,
        })
    }

    pub fn has_writes(&self) -> bool {
        !self.plans.is_empty()
    }
}
