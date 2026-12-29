use std::borrow::Cow;

use super::names::plain_name;
use super::{PageLink, provider_name};
use crate::clock::Zone;
use crate::vault_view::Names;
use crate::wire::connectors::{Condition, ConditionReason, Connector, Kind, SetupState, State};
use crate::wire::login::server::{self, Stored};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowStatus {
    pub line: Option<Cow<'static, str>>,
    pub opened_note: Option<Cow<'static, str>>,
}

/// The vault's group for an Antigravity sign-in, which Google runs.
const ANTIGRAVITY_GROUP: &str = "antigravity-native";

/// Whether the vault groups this entry as an Antigravity sign-in.
pub fn is_antigravity(row: &Connector) -> bool {
    row.groups.iter().any(|group| group == ANTIGRAVITY_GROUP)
}

/// The reason a condition is worded and offered by. The vault reports a
/// suspension for Antigravity sign-ins, whose words name Google; on any
/// other row it reads as a reason this app doesn't know, so no other
/// provider is ever called Google.
pub(crate) fn worded_reason(reason: ConditionReason, antigravity: bool) -> ConditionReason {
    match reason {
        ConditionReason::ProviderSuspended if !antigravity => ConditionReason::Unknown,
        reason => reason,
    }
}

/// The words on the control that clears a condition of `reason` (as
/// [`worded_reason`] gives it). The input gate is told the same words as
/// the choice pressed.
pub(crate) fn clear_label(reason: ConditionReason) -> &'static str {
    match reason {
        ConditionReason::ProviderVerificationRequired => "I’ve confirmed it",
        ConditionReason::ProviderSuspended => "Google restored access",
        ConditionReason::ProviderIneligible | ConditionReason::Unknown => "Try it again",
    }
}

pub fn row_status(row: &Connector, catalog_name: Option<&str>) -> RowStatus {
    if let Some(condition) = shown_condition(row) {
        let provider = provider_name(row, catalog_name);
        let reason = worded_reason(condition.reason, is_antigravity(row));
        let (line, note) = match reason {
            ConditionReason::ProviderVerificationRequired => (
                format!("{provider} wants you to confirm this account").into(),
                format!(
                    "Nothing uses this sign-in until you confirm the account on {provider}’s page."
                )
                .into(),
            ),
            ConditionReason::ProviderIneligible => (
                format!("{provider} says this account can’t use {}", plain_name(row)).into(),
                format!(
                    "Nothing uses this sign-in. {provider} gives no page to fix this from here."
                )
                .into(),
            ),
            ConditionReason::ProviderSuspended => (
                "Google suspended Antigravity access for this account.".into(),
                "Appeal to Google. Once Google restores access, choose ‘Google restored access’ so CortexKit can try this account again.".into(),
            ),
            ConditionReason::Unknown => (
                "There’s a problem with this sign-in".into(),
                "Nothing uses this sign-in until the problem is fixed.".into(),
            ),
        };
        // A copy offers no control here to clear a suspension: its note, from
        // [`copy_facts`], names the computer that keeps it instead.
        let copied_suspension =
            reason == ConditionReason::ProviderSuspended && row.home_computer.is_some();
        return RowStatus {
            line: Some(line),
            opened_note: (!copied_suspension).then_some(note),
        };
    }

    let (line, note) = match row.status.state {
        State::Ok => return RowStatus::default(),
        State::NeedsSignIn => (
            "Needs a new sign-in",
            "This sign-in stopped working. Nothing can use it until you sign in again.",
        ),
        State::KeyRefused => (
            "The provider refused this key",
            "The provider refused this key. Nothing can use it until you replace it.",
        ),
        State::SignedOut => (
            "Signed out",
            "Signed out here. Nothing can use it until you turn it back on.",
        ),
        State::Damaged => (
            "The vault can’t read this",
            "The vault can’t read this. Remove it, then sign in or add the key again.",
        ),
        State::Unknown => ("Not working", super::words::UNKNOWN_STATE),
    };
    RowStatus {
        line: Some(line.into()),
        opened_note: Some(note.into()),
    }
}

/// The condition a row shows in place of its state. A condition shows on a
/// working row only, except Google's suspension of an Antigravity sign-in:
/// signing in again or turning it back on can't help while it lasts, so it
/// shows on a row that needs a new sign-in or is signed out too.
pub fn shown_condition(row: &Connector) -> Option<&Condition> {
    let condition = row.condition.as_ref()?;
    match row.status.state {
        State::Ok => Some(condition),
        State::NeedsSignIn | State::SignedOut if google_suspends(row, condition) => Some(condition),
        State::NeedsSignIn
        | State::SignedOut
        | State::KeyRefused
        | State::Damaged
        | State::Unknown => None,
    }
}

fn google_suspends(row: &Connector, condition: &Condition) -> bool {
    worded_reason(condition.reason, is_antigravity(row)) == ConditionReason::ProviderSuspended
}

/// Whether the row shows Google's suspension of an Antigravity sign-in.
pub fn shows_suspension(row: &Connector) -> bool {
    shown_condition(row).is_some_and(|condition| google_suspends(row, condition))
}

/// What a row says under its name about whose it is: the account a sign-in
/// is for, or that a key's row is an API key.
pub fn identity(row: &Connector) -> Option<&str> {
    match row.kind {
        Kind::Account => row.identity.as_deref(),
        Kind::ApiKey => Some("API key"),
        Kind::Unknown => None,
    }
}

/// The muted words beside the name say what an embeddings key is for.
pub fn caption(row: &Connector) -> Option<&str> {
    if row.category.as_deref() == Some("embeddings") {
        Some("Embeddings and reranking")
    } else {
        identity(row)
    }
}

pub fn label(row: &Connector) -> Option<&str> {
    row.label
        .as_deref()
        .filter(|label| !label.trim().is_empty())
}

pub fn added(ms: i64, now_ms: i64, zone: Zone) -> Option<String> {
    let day = super::short_day(ms, now_ms, zone)?;
    Some(format!("added {day}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowAction {
    OpenPage(PageLink),
    ClearCondition,
    TurnBackOn,
    SetPlan,
    SignInAgain,
    ReplaceKey,
    SignOut,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowButton {
    pub label: Cow<'static, str>,
    pub action: RowAction,
}

pub fn row_buttons(row: &Connector, opened: bool, catalog_name: Option<&str>) -> Vec<RowButton> {
    use RowAction::*;

    // A name whose computers saved different values takes no change until
    // the person keeps one: its row offers the choice instead.
    if row.kind == Kind::Unknown || row.home_computer.is_some() || row.sync_conflict.is_some() {
        return Vec::new();
    }
    let mut buttons = Vec::new();
    // The destination may already have the old plan and condition. Only a
    // fresh sign-in can replace the record while it moves, ending the move.
    let on_its_way = row.moving.is_some();
    let condition = shown_condition(row);
    // While Google suspends an Antigravity sign-in, signing in again can't
    // bring it back: only Google can, so the row offers no sign-in.
    let suspended = shows_suspension(row);
    // A generic MCP server's record is signed in to again only with its own
    // address; one without a usable address offers no sign-in at all.
    let resignable = server::stored(row) != Stored::Unusable;
    if let Some(condition) = condition {
        let reason = worded_reason(condition.reason, is_antigravity(row));
        let page = match reason {
            ConditionReason::ProviderVerificationRequired => {
                Some(format!("Open {}’s page", provider_name(row, catalog_name)).into())
            }
            ConditionReason::ProviderIneligible | ConditionReason::ProviderSuspended => None,
            ConditionReason::Unknown => Some(Cow::Borrowed("Open the page")),
        };
        if let Some((label, link)) = page.zip(
            condition
                .action_url
                .as_deref()
                .and_then(PageLink::condition),
        ) {
            buttons.push(RowButton {
                label,
                action: OpenPage(link),
            });
        }
        if !on_its_way {
            push(&mut buttons, clear_label(reason), ClearCondition);
        }
    } else {
        match row.status.state {
            State::NeedsSignIn if resignable => push(&mut buttons, "Sign in again", SignInAgain),
            State::NeedsSignIn => {}
            State::KeyRefused if row.gateway.is_none() => {
                push(&mut buttons, "Replace the key", ReplaceKey)
            }
            State::SignedOut if on_its_way => {}
            State::SignedOut => push(&mut buttons, "Turn back on", TurnBackOn),
            State::Ok | State::KeyRefused | State::Damaged | State::Unknown => {}
        }
    }

    if opened {
        if row.status.state != State::Damaged {
            if can_set_plan(row) {
                push(&mut buttons, "Set a plan…", SetPlan);
            }
            match row.kind {
                Kind::Account => {
                    if !suspended && resignable {
                        push(&mut buttons, "Sign in again", SignInAgain);
                    }
                    if row.status.state != State::SignedOut && !on_its_way {
                        push(&mut buttons, "Sign out", SignOut);
                    }
                }
                // A gateway's key and settings can't be changed once added (the
                // vault refuses with `gateway_fixed`): to change one, the
                // person removes it and adds it again.
                Kind::ApiKey if row.gateway.is_none() => {
                    push(&mut buttons, "Replace the key", ReplaceKey)
                }
                Kind::ApiKey | Kind::Unknown => {}
            }
        }
        if !on_its_way {
            push(&mut buttons, "Remove…", Remove);
        }
    }

    buttons
}

fn push(buttons: &mut Vec<RowButton>, label: &'static str, action: RowAction) {
    if !buttons.iter().any(|button| button.label == label) {
        buttons.push(RowButton {
            label: label.into(),
            action,
        });
    }
}

pub(super) fn can_set_plan(row: &Connector) -> bool {
    row.moving.is_none()
        && row.fusiform_provider_id.is_some()
        && row.sync_conflict.is_none()
        && row.sync.as_ref().is_none_or(|sync| !sync.items.is_empty())
        && row.home_computer.is_none()
        && row.status.state != State::Damaged
        && row.kind != Kind::Unknown
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyFacts {
    pub line: Cow<'static, str>,
    pub home_step: Option<&'static str>,
    pub opened_note: Cow<'static, str>,
}

pub fn copy_facts(row: &Connector, names: &impl Names) -> Option<CopyFacts> {
    let home = row.home_computer.as_deref()?;
    let computer = names
        .computer(home)
        .filter(|name| !name.trim().is_empty() && name != home);
    let home_step = match row
        .setup
        .iter()
        .find(|step| step.step == "home")
        .map(|step| step.state)
    {
        Some(SetupState::Done) => None,
        Some(SetupState::Needed) => Some("The last check didn\u{2019}t work"),
        Some(SetupState::Unknown) | None => Some("Not checked with that computer yet"),
    };
    // While Google suspends the account, signing in again can't help, and
    // Google restored access is offered only on the computer that keeps it.
    let suspension_note = shows_suspension(row).then(|| {
        let place = computer
            .as_deref()
            .unwrap_or("the computer that keeps this account");
        Cow::Owned(format!(
            "Appeal to Google. Once Google restores access, choose ‘Google restored access’ on {place}."
        ))
    });
    let (line, opened_note) = match computer {
        Some(name) => (
            format!("Kept on {name}").into(),
            format!("Manage this sign-in on {name}.").into(),
        ),
        None => (
            "Kept on another computer".into(),
            "Manage this sign-in on the computer that keeps it.".into(),
        ),
    };
    Some(CopyFacts {
        line,
        home_step,
        opened_note: suspension_note.unwrap_or(opened_note),
    })
}
