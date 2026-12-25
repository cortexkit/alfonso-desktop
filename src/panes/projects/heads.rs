//! The Workspace heads section of a workspace's page, and the fleet's
//! Alfonsos as every tree of who reports to whom is built from them: the
//! seat Entorhinal's fleet gives each one, and the head Prefrontal's fleet row
//! says it reports to.

use alfonso_core::panes::heads::{self as rules, HeadLine, Member, Seat};
use alfonso_core::wire::projects::Workspace;
use cortexkit_agent_identity::{FleetAgentIdentity, FleetAgentRole, Presence};
use rune::{El, col, row};

use super::draw::{Tone, button, caption, cto_blocked, line};
use super::{Action, Selection, selection, visible};
use crate::icons;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{S4, S6, S10};
use crate::ui::{MEDIUM, REGULAR, avatar, icon};

/// How far each level of heads stands in from the one above it.
const STEP: f32 = 26.;

fn member<'a>(s: &'a App, identity: &'a FleetAgentIdentity) -> Member<'a> {
    let seat = match (&identity.role, &identity.workspace, &identity.project) {
        (FleetAgentRole::WorkspaceHead, Presence::Present(workspace), _) => {
            Seat::Workspace(Some(workspace.name.as_str()))
        }
        (FleetAgentRole::WorkspaceHead, ..) => Seat::Workspace(None),
        (FleetAgentRole::Head, _, Presence::Present(project)) => {
            Seat::Project(project.name.as_str())
        }
        _ => Seat::Other,
    };
    let reports_to = s
        .data
        .residences
        .rows
        .get(&identity.agent_id)
        .and_then(|row| row.reporting.reports_to.as_ref())
        .map(|link| (link.agent_id.as_str(), link.name.as_str()));
    Member {
        id: &identity.agent_id,
        name: &identity.display_name,
        seat,
        reports_to,
    }
}

/// The workspace heads of the workspace `agent` is in, as the fleet lists
/// them: those it may report to, itself and the heads under it aside.
pub(crate) fn workspace_heads_of<'a>(s: &'a App, agent: &str) -> Vec<Member<'a>> {
    let Some(Presence::Present(space)) = s
        .data
        .fleet
        .agents
        .get(agent)
        .map(|identity| &identity.workspace)
    else {
        return Vec::new();
    };
    s.data
        .fleet
        .agents
        .values()
        .filter(|identity| {
            identity.role == FleetAgentRole::WorkspaceHead
                && matches!(&identity.workspace, Presence::Present(other) if other.id == space.id)
        })
        .map(|identity| member(s, identity))
        .collect()
}

/// Every Alfonso the fleet lists, as the trees of heads need it.
pub(crate) fn members(s: &App) -> Vec<Member<'_>> {
    s.data
        .fleet
        .agents
        .values()
        .map(|identity| member(s, identity))
        .collect()
}

/// The heads the page of the workspace `id` lists, in its order: the
/// workspace's own workspace heads, and the project heads that report to one.
fn lines<'a>(s: &'a App, id: &str) -> Vec<HeadLine<'a>> {
    let members: Vec<_> = s
        .data
        .fleet
        .agents
        .values()
        .filter(|identity| match identity.role {
            FleetAgentRole::WorkspaceHead => {
                matches!(&identity.workspace, Presence::Present(space) if space.id == id)
            }
            FleetAgentRole::Head => true,
            _ => false,
        })
        .map(|identity| member(s, identity))
        .collect();
    rules::workspace_lines(&members)
}

/// The workspace heads the window `which` lists on a workspace's page, whose
/// details are read for the persona each one's line names.
pub(crate) fn heads_in_sight(s: &App, which: impl Which) -> Vec<String> {
    let window = s.windows.id_of(which);
    let Some(pane) = visible(s, window) else {
        return Vec::new();
    };
    if s.panes.projects.form_in(window, pane).is_some() {
        return Vec::new();
    }
    let Some(Selection::Workspace(group)) = selection(s, window) else {
        return Vec::new();
    };
    let Some(id) = group
        .group
        .workspace
        .and_then(|space| space.workspace_id.as_deref())
    else {
        return Vec::new();
    };
    lines(s, id)
        .into_iter()
        .filter(|line| matches!(line.seat, Seat::Workspace(_)))
        .map(|line| line.id.to_owned())
        .collect()
}

/// The keys of the section's controls, in the order Tab and the arrows
/// reach them: each head's Open, then "Hire a workspace head…" while it can
/// hire.
pub(super) fn controls(s: &App, workspace: &Workspace) -> Vec<(String, Option<Action>)> {
    let Some(id) = workspace.workspace_id.as_deref() else {
        return Vec::new();
    };
    let mut keys: Vec<(String, Option<Action>)> = lines(s, id)
        .into_iter()
        .filter(|line| s.agent(line.id).is_some())
        .map(|line| {
            let action = Action::Agent(line.id.to_owned());
            (action.id(), Some(action))
        })
        .collect();
    if s.data.fleet.read && cto_blocked(workspace).is_none() {
        let action = Action::HireCto(id.into());
        keys.push((action.id(), Some(action)));
    }
    keys
}

/// What a head's line says under its name: a workspace head's persona, and
/// "reports to you" when no head is above it; a project head's project.
fn words(s: &App, line: &HeadLine<'_>) -> String {
    match line.seat {
        Seat::Workspace(_) => rules::head_words(
            s.data
                .details
                .by_agent
                .get(line.id)
                .and_then(|details| details.persona.as_ref()),
            line.top,
        ),
        seat => rules::seat_words(seat).unwrap_or_default(),
    }
}

fn head(s: &InWindow, pane: u64, line: &HeadLine<'_>, computer: Option<&str>) -> El {
    let p = &s.palette;
    let held = s.agent(line.id);
    row()
        .key(format!("projects-head:{}", line.id))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .min_h(40.)
        .pl(line.depth as f32 * STEP)
        .children(
            (line.depth > 0).then(|| icon(&icons::CORNER_DOWN_RIGHT, 14., p.ink_4).a11y_hidden()),
        )
        .children(held.map(|agent| avatar(s, agent, 24.).a11y_hidden()))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .child(line_of(line.name, 13., MEDIUM, p.ink))
                .child(line_of(words(s, line), 11.5, REGULAR, p.ink_3)),
        )
        // The computer it is on, as its own place names it.
        .children(computer.map(|computer| super::computers::badge(s, computer)))
        .children(held.map(|_| {
            button(
                s,
                pane,
                alfonso_core::panes::hire::OPEN,
                Action::Agent(line.id.to_owned()),
                Tone::Plain,
                true,
            )
            .label(format!("Open {}", line.name))
        }))
}

/// One line of words that gives way, with an ellipsis, before the Open
/// beside it does.
fn line_of(words: impl Into<String>, size: f32, weight: f32, ink: rune::Color) -> El {
    line(words, size, weight, ink).min_w(0.).shrink().truncate()
}

/// The section under a workspace's folder: what it is, each head with the
/// heads under it, then "Hire a workspace head…", which waits for the
/// workspace's folder to be set and approved on this computer. Before the
/// fleet has answered it lists nothing, rather than no head.
pub(super) fn section(s: &InWindow, pane: u64, workspace: &Workspace) -> Option<El> {
    let id = workspace.workspace_id.as_deref()?;
    let p = &s.palette;
    let read = s.data.fleet.read;
    let lines = lines(s, id);
    let blocked = cto_blocked(workspace);
    let known = super::computers::Known::new(s);
    let list = read.then(|| {
        if lines.is_empty() {
            col().child(line(rules::NONE_YET, 12., REGULAR, p.ink_3))
        } else {
            col().w_full().min_w(0.).children(
                lines
                    .iter()
                    .map(|line| head(s, pane, line, known.head(s, line.id))),
            )
        }
    });
    Some(
        col()
            .key("projects-heads")
            .w_full()
            .min_w(0.)
            .gap(S6)
            .child(caption(s, rules::TITLE, None))
            .child(
                line(rules::ABOUT, 12., REGULAR, p.ink_3)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .children(list)
            .children(read.then(|| {
                row().pt(S4).child(button(
                    s,
                    pane,
                    rules::HIRE,
                    Action::HireCto(id.into()),
                    Tone::Plain,
                    blocked.is_none(),
                ))
            }))
            .children(
                blocked
                    .filter(|_| read)
                    .map(|why| line(why, 11., REGULAR, p.ink_3)),
            ),
    )
}
