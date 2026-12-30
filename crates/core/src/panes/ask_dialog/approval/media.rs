//! One decision covers one quoted output, including every allowance and
//! spending limit the request would cross. Look up current names by id,
//! but take amounts only from the approval, never from today's budget.

use crate::panes::spending::money;
use crate::wire::consent::media::{Balance, Period, Subject};
use crate::wire::consent::{Card, SpendScope, Spending};

pub(super) const DECLINE: &str = "Don’t allow";

/// Only a recognized one-time request can replace the card's filed prose
/// with the structured quote. Other requests keep their full wording.
pub fn scope(card: &Card) -> Option<&SpendScope> {
    let scope = card.spend_scope.as_ref()?;
    let [allow, deny] = card.options.as_slice() else {
        return None;
    };
    (matches!(scope.kind, Spending::Media(_))
        && scope.agent_id.is_some()
        && allow.id == "allow_once"
        && allow.effect == "grant"
        && allow.label == "Allow once"
        && deny.id == "deny"
        && deny.effect == "decline"
        && deny.label == "Don't allow"
        && card
            .options
            .iter()
            .all(|choice| choice.detail.is_none() && !choice.danger))
    .then_some(scope)
}

pub struct Quote {
    pub headline: String,
    pub project: Option<String>,
    pub model: String,
    pub cost: String,
    pub reserve: Option<String>,
    pub crossings: Option<Crossings>,
}

pub struct Crossings {
    pub heading: &'static str,
    pub lines: Vec<String>,
}

/// Keep every quoted digit. Even a fraction of a cent can distinguish the
/// amount reserved from the estimate, or a small price from free.
fn price(nanos: u64) -> String {
    let mut value = money::of_nanos(nanos);
    let tail = nanos % money::NANOS_PER_CENT;
    if tail != 0 {
        value.push_str(format!("{tail:07}").trim_end_matches('0'));
    }
    value
}

fn amount(nanos: u64) -> String {
    let value = price(nanos);
    value.strip_suffix(".00").unwrap_or(&value).to_owned()
}

pub fn kind(value: &str) -> &str {
    match value {
        "media" => "All generated media",
        "image" => "Images",
        "video" => "Video",
        "speech" => "Speech",
        "transcription" => "Transcription",
        "music" => "Music",
        _ => "Unknown media type",
    }
}

fn left(balance: &Balance) -> String {
    let when = match balance.period {
        Period::Once => "",
        Period::Day => " today",
        Period::Month => " this month",
    };
    format!(
        "{} left of {}{when}.",
        price(balance.remaining_nanos),
        amount(balance.limit_nanos)
    )
}

/// `lookup` reads a name by subject kind and exact id. A missing name is
/// not evidence that the charge belongs to the person or another Alfonso.
pub fn show(scope: &SpendScope, lookup: impl Fn(&str, &str) -> Option<String>) -> Option<Quote> {
    let Spending::Media(request) = &scope.kind else {
        return None;
    };
    let media = &request.media;
    let resolved = |what: &str, id: &str| lookup(what, id).filter(|name| !name.trim().is_empty());
    let agent = resolved("alfonso", scope.agent_id.as_deref()?).unwrap_or_else(|| "A Fonso".into());
    let project = scope
        .project_id
        .as_deref()
        .map(|id| resolved("project", id).unwrap_or_else(|| "Unknown project".into()));
    let name = |subject: &Subject| {
        let fallback = match subject.scope.as_str() {
            "overall" => return "Everyone".into(),
            "alfonso" => "Unknown Fonso",
            "project" => "Unknown project",
            "workspace" => "Unknown workspace",
            "sign_in" => "Unknown sign-in",
            _ => return "Unknown scope".into(),
        };
        subject
            .id
            .as_deref()
            .and_then(|id| resolved(&subject.scope, id))
            .unwrap_or_else(|| fallback.into())
    };
    let mut lines = Vec::new();
    for allowance in &media.allowances {
        let balance = &allowance.balance;
        lines.push(format!(
            "{} · {}: {}",
            name(&balance.subject),
            kind(&allowance.covers),
            left(balance)
        ));
    }
    for limit in &media.limits {
        let balance = &limit.balance;
        let whose = if balance.subject.scope == "overall" {
            "All paid usage".into()
        } else {
            name(&balance.subject)
        };
        lines.push(format!("{whose}: {}", left(balance)));
    }
    let crossings = (!lines.is_empty()).then(|| {
        let heading = match (media.allowances.len(), media.limits.len()) {
            (1, 0) => "This goes over a media allowance.",
            (_, 0) => "This goes over several media allowances.",
            (0, 1) => "This goes over a spending limit.",
            (0, _) => "This goes over several spending limits.",
            (1, 1) => "This goes over a media allowance and a spending limit.",
            _ => "This goes over several allowances and limits.",
        };
        Crossings { heading, lines }
    });
    // The tracker reserves the quoted amount at approval. A provider
    // that bills for actual output can charge more than that amount.
    let reserve = media
        .max_cost_nanos
        .filter(|hold| *hold > media.est_cost_nanos);
    let cost = price(media.est_cost_nanos);
    Some(Quote {
        headline: format!("{agent} wants to make {}", media.output),
        project,
        model: format!("{} · {}", media.model, media.provider),
        cost: if reserve.is_some() {
            format!("About {cost}")
        } else {
            cost
        },
        reserve: reserve
            .map(|hold| format!("{} is reserved. The provider may charge more.", price(hold))),
        crossings,
    })
}

#[cfg(test)]
mod tests;
