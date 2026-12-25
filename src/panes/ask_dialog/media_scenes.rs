//! Pictures of the generated media approval card over Budgets, one for each
//! of the four media cards Spending Tracker serves in
//! `fixtures/consent-requester-astrocyte-media-v1.2`: the default ask, a rule
//! that asks, two allowances and a spending limit crossed at once, and a
//! spending limit alone. A last picture puts a long name in every place a
//! name goes. The recorded cards name their Alfonso, project and workspace
//! by made-up ids, so each picture puts in their place the ids of an
//! Alfonso, project and workspace the app's own design sample holds before
//! the card is read.

use alfonso_core::wire::consent::{self, Card};
use serde_json::Value;

use super::{Dialog, open};
use crate::panes::analytics::budgets_scenes::{State, approved};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-media-default-ask", |s| show(s, Case::DefaultAsk)),
    ("approval-media-rule-ask", |s| show(s, Case::RuleAsk)),
    ("approval-media-allowance-exhausted", |s| {
        show(s, Case::AllowanceExhausted)
    }),
    ("approval-media-ordinary-limit-only", |s| {
        show(s, Case::OrdinaryLimitOnly)
    }),
    ("approval-media-long-names", long_names),
];

/// The four media cards in the samples, by their file names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Case {
    DefaultAsk,
    RuleAsk,
    AllowanceExhausted,
    OrdinaryLimitOnly,
}

impl Case {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 4] = [
        Self::DefaultAsk,
        Self::RuleAsk,
        Self::AllowanceExhausted,
        Self::OrdinaryLimitOnly,
    ];

    /// The card as the local desktop's `consent.get` returned it.
    pub(crate) fn reply(self) -> Value {
        let bytes: &[u8] = match self {
            Self::DefaultAsk => include_bytes!(
                "../../../fixtures/consent-requester-astrocyte-media-v1.2/default-ask-desktop-get-reply.json"
            ),
            Self::RuleAsk => include_bytes!(
                "../../../fixtures/consent-requester-astrocyte-media-v1.2/rule-ask-desktop-get-reply.json"
            ),
            Self::AllowanceExhausted => include_bytes!(
                "../../../fixtures/consent-requester-astrocyte-media-v1.2/allowance-exhausted-desktop-get-reply.json"
            ),
            Self::OrdinaryLimitOnly => include_bytes!(
                "../../../fixtures/consent-requester-astrocyte-media-v1.2/ordinary-limit-only-desktop-get-reply.json"
            ),
        };
        serde_json::from_slice(bytes).expect("a recorded media card")
    }
}

/// The made-up ids the samples use, as filed.
const SAMPLE_AGENT: &str = "example-agent";
const SAMPLE_PROJECT: &str = "example-project";
const SAMPLE_WORKSPACE: &str = "example-workspace";

/// Puts the ids of the first Alfonso, project and workspace the app holds
/// (the design sample's, in a picture) where the recorded card has its
/// made-up ids.
pub(crate) fn bind(s: &App, reply: &mut Value) {
    let registry = s.data.projects.registry.as_ref();
    let project = registry
        .and_then(|listing| listing.projects.as_ref())
        .and_then(|projects| projects.iter().find_map(|project| project.id()))
        .map(str::to_owned);
    let workspace = registry
        .and_then(|listing| listing.workspaces.as_ref())
        .and_then(|spaces| spaces.iter().find_map(|space| space.workspace_id.clone()));
    let agent = s.model.agents.first().map(|agent| agent.id.clone());
    for (from, to) in [
        (SAMPLE_AGENT, agent),
        (SAMPLE_PROJECT, project),
        (SAMPLE_WORKSPACE, workspace),
    ] {
        if let Some(to) = to {
            replace(reply, from, &to);
        }
    }
}

fn replace(value: &mut Value, from: &str, to: &str) {
    match value {
        Value::String(text) if text == from => *text = to.to_owned(),
        Value::Array(items) => items.iter_mut().for_each(|item| replace(item, from, to)),
        Value::Object(members) => members
            .values_mut()
            .for_each(|member| replace(member, from, to)),
        _ => {}
    }
}

/// The card `reply` holds, asked two minutes ago and open for 26 more, so
/// its deadline reads the same in every picture.
pub(crate) fn card(s: &App, mut reply: Value) -> Card {
    let now = s.model.now;
    let result = &mut reply["result"];
    result["createdAtMs"] = (now - 2 * 60_000).into();
    result["expiresAtMs"] = (now + 26 * 60_000).into();
    consent::card(&reply).expect("a readable media card")
}

/// Puts `card` before the person over the page shown, with nothing able to
/// leave the window.
pub(crate) fn install(s: &mut App, card: Card) {
    let id = card.id.clone();
    s.data.approvals.cards.clear();
    s.data.approvals.cards.insert(id.clone(), card);
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
    assert!(matches!(
        &*s.windows.scene_mut().dialog,
        Some(Dialog::Ask(_))
    ));
}

fn show(s: &mut App, case: Case) {
    if !s.sample() {
        return;
    }
    approved(s, State::Home);
    s.windows.scene_mut().gate.look_only();
    let mut reply = case.reply();
    bind(s, &mut reply);
    let card = card(s, reply);
    install(s, card);
}

/// A name longer than any line has room for, in every place one goes: the
/// Alfonso, the project, each crossed allowance's and limit's owner, the
/// model and its provider.
pub(crate) const LONG: &str = "Continuous Integration Release Verification and Nightly Regression";

fn long_names(s: &mut App) {
    if !s.sample() {
        return;
    }
    crate::panes::analytics::budgets_scenes::long_names(s);
    s.windows.scene_mut().gate.look_only();
    let mut reply = Case::AllowanceExhausted.reply();
    let media = &mut reply["result"]["scope"]["media"];
    media["model"] = format!("{LONG} Model").into();
    media["provider"] = format!("{LONG} Provider").into();
    bind(s, &mut reply);
    let card = card(s, reply);
    install(s, card);
}
