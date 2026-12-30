//! The lines a Spending Tracker card adds above its question, from the ids
//! in its `scope`: whose spend it is ("For" and the Alfonso's creature and
//! name), and for a project's or a sign-in's limit, which one. An id this
//! app can't name draws nothing.

use alfonso_core::model::Agent;
use alfonso_core::panes::ask_dialog::approval::media;
use alfonso_core::wire::consent::{Card, Spending};
use rune::{El, col, row};

use super::BODY;
use crate::icons;
use crate::state::App;
use crate::ui::scale::{S4, S6};
use crate::ui::{avatar, icon};

fn words(s: &App, text: &str) -> El {
    rune::text(text.to_owned())
        .font(BODY)
        .color(s.palette.ink_2)
        .min_w(0.)
        .shrink()
        .truncate()
}

/// The project a card names, by its id, from Projects.
pub(super) fn project_name(s: &App, id: &str) -> Option<String> {
    s.data
        .projects
        .registry
        .as_ref()
        .and_then(|list| list.project(id))
        .map(|project| project.name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

/// The sign-in a card names, by its vault id, from the vault's list as
/// Settings last read it.
pub(super) fn sign_in_name(s: &App, id: &str) -> Option<String> {
    let (_, every) =
        alfonso_core::panes::spending::sign_ins(s.data.settings.credential_keys.list()?);
    every
        .into_iter()
        .find(|row| row.id == id)
        .map(|row| row.name)
}

/// Spending Tracker names the requesting Fonso in the quote's scope,
/// not in the usual asker field.
pub(super) fn media_agent<'a>(s: &'a App, card: &Card) -> Option<&'a Agent> {
    s.model.agent(media::scope(card)?.agent_id.as_deref()?)
}

pub(super) fn media_quote(s: &App, card: &Card) -> Option<media::Quote> {
    media::show(media::scope(card)?, |what, id| match what {
        "alfonso" => s.model.agent(id).map(|agent| agent.name.clone()),
        "project" => project_name(s, id),
        "workspace" => s
            .data
            .projects
            .registry
            .as_ref()?
            .workspaces
            .as_ref()?
            .iter()
            .find(|space| space.workspace_id.as_deref() == Some(id))
            .map(|space| space.name.trim().to_owned()),
        "sign_in" => sign_in_name(s, id),
        _ => None,
    })
}

/// The card's own lines, before its question; none on other cards.
pub(super) fn lines(s: &App, card: Option<&Card>) -> Option<El> {
    let scope = card.and_then(|card| card.spend_scope.as_ref())?;
    let p = &s.palette;
    let mut lines = Vec::new();
    if let Some(agent) = scope.agent_id.as_deref().and_then(|id| s.model.agent(id)) {
        super::spoken::line(&format!("For {}", agent.name));
        lines.push(
            row()
                .key("approval-spend-for")
                .min_w(0.)
                .gap(S6)
                .center_y()
                .role("text")
                .label(format!("For {}", agent.name))
                .child(words(s, "For"))
                .child(avatar(s, agent, 20.))
                .child(words(s, &agent.name)),
        );
    }
    let named = match &scope.kind {
        Spending::Limit(limit) if limit == "project" => scope
            .project_id
            .as_deref()
            .and_then(|id| project_name(s, id))
            .map(|name| (&icons::FOLDER, name)),
        Spending::Limit(limit) if limit == "sign_in" => scope
            .credential_id
            .as_deref()
            .and_then(|id| sign_in_name(s, id))
            .map(|name| (&icons::KEY_ROUND, name)),
        _ => None,
    };
    if let Some((glyph, name)) = named {
        super::spoken::line(&name);
        lines.push(
            row()
                .key("approval-spend-limit")
                .min_w(0.)
                .gap(S6)
                .center_y()
                .role("text")
                .label(name.clone())
                .child(icon(glyph, 14., p.ink_3))
                .child(words(s, &name)),
        );
    }
    (!lines.is_empty()).then(|| col().min_w(0.).gap(S4).children(lines))
}
