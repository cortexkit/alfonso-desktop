//! What a look-only picture of an automation install's key uses may stand in
//! for on the real approval sheet. This build can't know whether a fleet
//! install's connection still lacks its key, how the vault's catalog names a
//! provider it never described, or offer the install's answers. A picture needs
//! all three, so the scene supplies them here and the sheet draws them with its
//! own parts:
//! - right after the checked uses, a "Connect what it needs" row for each
//!   connection this computer would need a key for, or, for a paired computer's
//!   card, one sentence for each key to add on that computer;
//! - the answers as they stand before any press, the install's grant among them
//!   with this computer's check, and the Tab hint where a row offers a button.
//!
//! Everything else comes from the card as the dialog checked it against the
//! route that holds it, and nothing is drawn unless that check lists the uses.
//! Nothing here is read when the person presses: which answers can be pressed
//! is worked out without it (`rows::answerable`), and a pictured row acts only
//! on a need the window's own card shows, so the picture's controls open and
//! send nothing.

use std::borrow::Cow;

use alfonso_core::connect::{self, End, Need, Row};
use alfonso_core::model::Ask;
use alfonso_core::panes::ask_dialog::approval::{ANOTHER_COMPUTER, sheet};
use alfonso_core::panes::computer_check;
use alfonso_core::wire::vault_cards::flow_review::FlowKeyKind;
use rune::El;

use super::super::{Dialog, Opened};
use crate::state::{App, InWindow, WindowId};

/// What a picture stands in for: the connections whose key is known to be
/// missing, each by its provider and the name the vault's description of
/// that provider gives it.
pub(crate) struct Study {
    missing: Vec<(String, String)>,
}

impl Study {
    /// A picture where each `(provider, name)` of `missing` still needs its
    /// key, named so.
    pub(crate) fn missing(missing: &[(&str, &str)]) -> Self {
        Self {
            missing: missing
                .iter()
                .map(|&(provider, name)| (provider.to_owned(), name.to_owned()))
                .collect(),
        }
    }

    fn name(&self, provider: &str) -> Option<&str> {
        self.missing
            .iter()
            .find(|(missing, _)| missing == provider)
            .map(|(_, name)| name.as_str())
    }
}

/// Draws the approval dialog open in window `which` with `study`'s
/// stand-ins. Says whether an approval dialog was open.
pub(crate) fn show(s: &mut App, which: WindowId, study: Study) -> bool {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Ask(opened)) if opened.is_approval() => {
            opened.flow_key_study = Some(study);
            true
        }
        _ => false,
    }
}

/// The sentence a paired computer's card shows for a key to add there.
pub(crate) fn add_on(name: &str, computer: &str) -> String {
    format!("Add the {name} key on {computer}.")
}

/// The stand-ins `opened`'s picture puts on `sheet`: the answers as before
/// any press, and the Connect section with where it goes among the
/// sheet's sections, right after the checked uses. `computer` names the
/// paired computer whose list holds the card; `hint` turns on where a row
/// offers a button. Nothing when the sheet lists no checked uses.
pub(super) fn apply<'a>(
    s: &InWindow,
    opened: &Opened,
    q: &'a Ask,
    computer: Option<&str>,
    sheet: &mut sheet::Sheet<'a>,
    tab: i32,
    hint: &mut bool,
) -> Option<(usize, El)> {
    let study = opened.flow_key_study.as_ref()?;
    let at = sheet
        .sections
        .iter()
        .position(|section| matches!(section, sheet::Section::KeyAccess { .. }))?;
    let keys = opened.flow_keys.as_ref()?;
    answers(q, &mut sheet.foot);
    let connections = keys.review().uses.iter().filter_map(|one| match &one.kind {
        FlowKeyKind::Connection {
            provider,
            connect_ref,
            ..
        } => Some((provider, connect_ref, study.name(provider)?)),
        _ => None,
    });
    let section = match computer {
        None => {
            let mut rows: Vec<Row> = Vec::new();
            for (provider, connect_ref, name) in connections {
                let need = Need {
                    provider: provider.clone(),
                    connect_ref: connect_ref.clone(),
                    resource: None,
                };
                // Only identical needs share a row.
                if rows.iter().any(|row| row.need == need) {
                    continue;
                }
                rows.push(Row {
                    need,
                    initial: name.chars().take(1).collect(),
                    name: name.to_owned(),
                    address: None,
                    line: Some(connect::NEEDS_KEY.to_owned()),
                    end: End::AddKey {
                        fields: Vec::new(),
                        media: false,
                    },
                });
            }
            *hint |= !rows.is_empty();
            (!rows.is_empty())
                .then(|| crate::panes::sign_ins::connect_pictured_section(s, &rows, tab))
        }
        // A computer the app can't name gets no sentence: its name is never
        // guessed.
        Some(computer) if computer != ANOTHER_COMPUTER => {
            let mut lines: Vec<String> = Vec::new();
            for (_, _, name) in connections {
                let line = add_on(name, computer);
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
            (!lines.is_empty())
                .then(|| crate::panes::sign_ins::connect_elsewhere_section(s, &lines))
        }
        Some(_) => None,
    };
    section.map(|section| (at + 1, section))
}

/// `parts` with the picture's Connect section, if any, at its place.
pub(super) fn placed(mut parts: Vec<El>, pictured: Option<(usize, El)>) -> Vec<El> {
    if let Some((at, section)) = pictured {
        parts.insert(at.min(parts.len()), section);
    }
    parts
}

/// The answers as they stand before any press: each of the card's ordinary
/// answers, its grant with this computer's check, the line saying what
/// silence answers, and no notice under them.
fn answers<'a>(q: &'a Ask, foot: &mut sheet::Foot<'a>) {
    for (index, option) in q.options.iter().enumerate() {
        if option.danger || foot.ordinary.iter().any(|choice| choice.index == index) {
            continue;
        }
        if option.grant {
            foot.ordinary.push(sheet::Choice {
                index,
                option,
                effect: sheet::Effect::Grant,
                state: sheet::ChoiceState::Ready,
                label: Cow::Borrowed(option.label.as_str()),
                check: None,
                wait: None,
                unread: false,
                lasting: None,
            });
        }
    }
    foot.ordinary.sort_by_key(|choice| choice.index);
    for choice in &mut foot.ordinary {
        choice.state = sheet::ChoiceState::Ready;
        choice.check = choice.option.grant.then(computer_check::badge);
    }
    foot.notice = None;
    if foot.no_answer.is_none() {
        foot.no_answer = q
            .default
            .as_deref()
            .map(|label| Cow::Owned(format!("If you don’t answer: {label}")));
    }
}
