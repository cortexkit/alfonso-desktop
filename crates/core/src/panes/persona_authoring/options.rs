//! What a save may do to a persona's options, as far as this app can tell
//! by itself.
//!
//! An option is never removed or moved once the persona is kept, its id
//! never changes, and it always declares usable choices with a default among
//! them. The tools a choice names (`message_tool`) are the service's: none is
//! added, changed or dropped here. A change that breaks any of this builds no
//! request.
//!
//! Whether an option is the persona's own or one its base declares is the
//! service's to say, when the save is sent. It refuses a change to an option
//! of the base and a second option that names tools, and the refusal says so.

use std::collections::BTreeSet;

use super::{NotEligible, Opening};
use crate::wire::persona_authoring::{OptionDef, private::FlatDraft};

/// Why a change to a persona's options builds no request. Nothing is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionsBlocked {
    /// An option declares no usable choices: its id or a choice's id is
    /// empty, a choice id is given twice, or its default isn't one of its
    /// choices.
    Malformed { id: String },
    /// An option the kept version has is gone from the draft. Options are
    /// never removed, and an option's id never changes.
    Removed { id: String },
    /// The kept version's options are in another order in the draft.
    Reordered,
    /// A choice's tool would be added, changed or dropped.
    MessageTool { id: String },
    /// Two options of the draft have this id.
    Repeated { id: String },
}

impl Opening {
    /// Whether the edit of the loaded version may save its typed options.
    /// Options left as the version has them are never in the way.
    pub(super) fn may_change_options(&self) -> Result<(), NotEligible> {
        let (Some(loaded), Some(text)) = (self.loaded(), self.text()) else {
            return Ok(());
        };
        edited(&loaded.body().options, &text.options).map_err(NotEligible::Options)
    }
}

/// Whether a new persona may be saved with `draft`'s options: each is new,
/// so none names a tool.
pub(super) fn may_declare_options(draft: &FlatDraft) -> Result<(), NotEligible> {
    well_formed(&draft.options)
        .and_then(|()| {
            draft
                .options
                .iter()
                .try_for_each(|option| same_tools(None, option))
        })
        .map_err(NotEligible::Options)
}

/// Whether the options `kept` in a version may become `options`.
fn edited(kept: &[OptionDef], options: &[OptionDef]) -> Result<(), OptionsBlocked> {
    if kept == options {
        return Ok(());
    }
    well_formed(options)?;
    let kept_ids: Vec<&str> = kept.iter().map(|option| option.id.as_str()).collect();
    let kept_order: Vec<&str> = options
        .iter()
        .map(|option| option.id.as_str())
        .filter(|id| kept_ids.contains(id))
        .collect();
    if let Some(gone) = kept_ids.iter().find(|id| !kept_order.contains(id)) {
        return Err(OptionsBlocked::Removed {
            id: (*gone).to_owned(),
        });
    }
    if kept_order != kept_ids {
        return Err(OptionsBlocked::Reordered);
    }
    options.iter().try_for_each(|option| {
        let before = kept.iter().find(|kept| kept.id == option.id);
        same_tools(before, option)
    })
}

/// Each option has a nonempty id no other option has, nonempty choice ids
/// none given twice, and a default among them.
fn well_formed(options: &[OptionDef]) -> Result<(), OptionsBlocked> {
    let mut ids = BTreeSet::new();
    for option in options {
        if !ids.insert(option.id.as_str()) {
            return Err(OptionsBlocked::Repeated {
                id: option.id.clone(),
            });
        }
        let mut choices = BTreeSet::new();
        let usable = !option.id.is_empty()
            && option
                .values
                .iter()
                .all(|choice| !choice.id.is_empty() && choices.insert(choice.id.as_str()))
            && choices.contains(option.default.as_str());
        if !usable {
            return Err(OptionsBlocked::Malformed {
                id: option.id.clone(),
            });
        }
    }
    Ok(())
}

/// `option` names exactly the tools `before` (the kept version's option of
/// the same id, if any) names, choice by choice: a new choice names none,
/// a kept choice names the same one, and no choice naming one is dropped.
fn same_tools(before: Option<&OptionDef>, option: &OptionDef) -> Result<(), OptionsBlocked> {
    let changed = || OptionsBlocked::MessageTool {
        id: option.id.clone(),
    };
    let kept =
        |id: &str| before.and_then(|before| before.values.iter().find(|choice| choice.id == id));
    for choice in &option.values {
        let tool = kept(&choice.id).and_then(|kept| kept.message_tool.as_ref());
        if choice.message_tool.as_ref() != tool {
            return Err(changed());
        }
    }
    let dropped = before.is_some_and(|before| {
        before.values.iter().any(|choice| {
            choice.message_tool.is_some() && !option.values.iter().any(|now| now.id == choice.id)
        })
    });
    if dropped {
        return Err(changed());
    }
    Ok(())
}
