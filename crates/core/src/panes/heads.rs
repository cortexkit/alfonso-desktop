//! Workspace heads and whom they report to, as a workspace's page and an
//! Alfonso's details draw them.
//!
//! A workspace head leads a whole workspace rather than one project. It
//! reports to the person, or to another workspace head of the same workspace,
//! and a project's head may report to one too. Prefrontal's fleet row names
//! that link (`reports_to`) for every Alfonso, so both trees here are built
//! from those links alone and say the same thing wherever they are drawn. The
//! person can still talk to every head directly, whoever it reports to.

use std::collections::HashSet;

use super::details_dialog::{NOT_SENT, UNANSWERED, persona_subtitle, persona_title};
use crate::gate::Operation;
use crate::wire::agent_details::{Failure, Persona, Request};
use crate::wire::reporting::{SupervisorSet, set_supervisor};

/// The section's title on a workspace's page.
pub const TITLE: &str = "Workspace heads";
/// The section's line under its title.
pub const ABOUT: &str =
    "Each reports to you, or to another workspace head. Project heads may report to one too.";
/// What the section says while the workspace has no head.
pub const NONE_YET: &str = "No workspace head yet.";
/// The button that ends the section.
pub const HIRE: &str = "Hire a workspace head…";
/// The details row that draws an Alfonso's place among the heads.
pub const PLACE: &str = "Place";
/// The person, at the top of every tree.
pub const YOU: &str = "You";
/// What Place says while Prefrontal waits for the person to pass this
/// computer's check (Touch ID or the password) before it changes whom a
/// head reports to.
pub const CONFIRMING: &str = crate::vault_view::CONFIRMATION_WAITING;

/// An Alfonso's seat, as the trees name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat<'a> {
    /// Leads a workspace, named when its name is known.
    Workspace(Option<&'a str>),
    /// Leads one project, by the project's name.
    Project(&'a str),
    /// Any other Alfonso, such as one hired into a project under its head.
    Other,
}

/// One Alfonso as the trees need it, from its fleet row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub seat: Seat<'a>,
    /// The workspace head it reports to, by id and by the name Prefrontal
    /// gave with the link; none when it reports to the person.
    pub reports_to: Option<(&'a str, &'a str)>,
}

impl Member<'_> {
    fn reports_to_id(&self) -> Option<&str> {
        self.reports_to.map(|(id, _)| id)
    }
}

/// What a seat is called under an Alfonso's name: "Workspace head of
/// ‹workspace›" or "Head of ‹project›"; none for any other Alfonso.
pub fn seat_words(seat: Seat<'_>) -> Option<String> {
    match seat {
        Seat::Workspace(Some(name)) if !name.is_empty() => {
            Some(format!("Workspace head of {name}"))
        }
        Seat::Workspace(_) => Some("A workspace head".into()),
        Seat::Project(name) if !name.is_empty() => Some(super::hire::head_of(name)),
        _ => None,
    }
}

/// Workspace heads first, then project heads, then anyone else, each by
/// name as the person reads it, so every list of heads keeps one order.
fn order(a: &Member<'_>, b: &Member<'_>) -> std::cmp::Ordering {
    let rank = |member: &Member<'_>| match member.seat {
        Seat::Workspace(_) => 0,
        Seat::Project(_) => 1,
        Seat::Other => 2,
    };
    rank(a)
        .cmp(&rank(b))
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        .then_with(|| a.name.cmp(b.name))
        .then_with(|| a.id.cmp(b.id))
}

/// The Alfonsos among `members` that report directly to `head`, in the
/// order every list of heads shows them.
fn reports_of<'m, 'a>(members: &'m [Member<'a>], head: &str) -> Vec<&'m Member<'a>> {
    let mut reports: Vec<_> = members
        .iter()
        .filter(|member| member.reports_to_id() == Some(head) && member.id != head)
        .collect();
    reports.sort_by(|a, b| order(a, b));
    reports
}

/// One line of the heads a workspace's page lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadLine<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub seat: Seat<'a>,
    /// How many heads it sits under on the page.
    pub depth: usize,
    /// No head is above it: it reports to the person.
    pub top: bool,
}

/// The heads of one workspace as its page lists them. `members` holds the
/// workspace's own workspace heads and any Alfonso that may report to one;
/// only those that do are listed. Each workspace head no other head here is
/// above comes first, by name, with the heads that report to it under it:
/// workspace heads, then project heads. A link Prefrontal names to a head
/// that isn't listed, or a loop in the links, still lists the head, at the
/// left.
pub fn workspace_lines<'a>(members: &[Member<'a>]) -> Vec<HeadLine<'a>> {
    let heads: Vec<&Member<'a>> = members
        .iter()
        .filter(|member| matches!(member.seat, Seat::Workspace(_)))
        .collect();
    let listed = |id: &str| heads.iter().any(|head| head.id == id);
    let mut roots: Vec<&Member<'a>> = heads
        .iter()
        .copied()
        .filter(|head| !head.reports_to_id().is_some_and(listed))
        .collect();
    roots.sort_by(|a, b| order(a, b));
    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    for root in &roots {
        walk(members, root, 0, &mut seen, &mut lines);
    }
    // Heads only a loop reaches have no root above them; they still show.
    let mut left: Vec<&Member<'a>> = heads
        .iter()
        .copied()
        .filter(|head| !seen.contains(head.id))
        .collect();
    left.sort_by(|a, b| order(a, b));
    for head in left {
        if !seen.contains(head.id) {
            walk(members, head, 0, &mut seen, &mut lines);
        }
    }
    lines
}

fn walk<'a>(
    members: &[Member<'a>],
    member: &Member<'a>,
    depth: usize,
    seen: &mut HashSet<&'a str>,
    lines: &mut Vec<HeadLine<'a>>,
) {
    if !seen.insert(member.id) {
        return;
    }
    lines.push(HeadLine {
        id: member.id,
        name: member.name,
        seat: member.seat,
        depth,
        top: member.reports_to.is_none(),
    });
    // Only a workspace head has heads under it; a project head's own hires
    // are listed with its project.
    if !matches!(member.seat, Seat::Workspace(_)) {
        return;
    }
    for report in reports_of(members, member.id) {
        if matches!(report.seat, Seat::Workspace(_) | Seat::Project(_)) {
            walk(members, report, depth + 1, seen, lines);
        }
    }
}

/// What a workspace's page says under a workspace head's name: its persona's
/// title and where the persona comes from, in the words its details use,
/// then "reports to you" when no head is above it. Until its details have said
/// which persona it is, only whom it reports to, or a dash where nothing is
/// known.
pub fn head_words(persona: Option<&Persona>, top: bool) -> String {
    let Some(title) = persona_title(persona).filter(|title| !title.is_empty()) else {
        return if top { "Reports to you" } else { "—" }.to_owned();
    };
    std::iter::once(title.to_owned())
        .chain(persona_subtitle(persona).map(|source| source.into_owned()))
        .chain(top.then(|| "reports to you".to_owned()))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// One line of the Place row in an Alfonso's details: the person, the heads
/// above the Alfonso, the Alfonso itself, and the Alfonsos that report to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceLine<'a> {
    /// The person, at the top. `change` when it is directly above the
    /// Alfonso, whose Change… then moves it under a head.
    You { change: bool },
    /// A head above the Alfonso. `known` when the app holds that head, so
    /// Open can show it; Prefrontal may name a head this computer doesn't
    /// hold, by the name it gave with the link.
    Above {
        id: &'a str,
        name: &'a str,
        words: Option<String>,
        depth: usize,
        change: bool,
        known: bool,
    },
    /// The Alfonso whose details these are.
    This {
        name: &'a str,
        words: String,
        depth: usize,
    },
    /// An Alfonso that reports to it, with how many report to that one in
    /// turn (`more`), which "+ N" shows.
    Report {
        id: &'a str,
        name: &'a str,
        words: Option<String>,
        depth: usize,
        more: usize,
    },
}

/// The Place row of `this`, from every Alfonso the app holds (`members`):
/// "You" when the top of the chain is known to report to the person, the
/// chain of heads above it from the top down, the Alfonso itself, then the
/// Alfonsos that report to it. The line directly above it carries Change….
/// Empty when it has no head above it and none report to it: then it has no
/// Place row.
pub fn place<'a>(this: &str, members: &[Member<'a>]) -> Vec<PlaceLine<'a>> {
    let Some(me) = members.iter().find(|member| member.id == this) else {
        return Vec::new();
    };
    let reports = reports_of(members, this);
    // Walk up from the Alfonso. A head this computer doesn't hold ends the
    // chain by the name the link gave; a loop ends it where it closes.
    let mut chain: Vec<(&'a str, &'a str, Option<String>, bool)> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::from([me.id]);
    let mut link = me.reports_to;
    let mut reaches_you = true;
    while let Some((id, name)) = link {
        if !seen.insert(id) {
            reaches_you = false;
            break;
        }
        match members.iter().find(|member| member.id == id) {
            Some(head) => {
                chain.push((head.id, head.name, seat_words(head.seat), true));
                link = head.reports_to;
            }
            None => {
                chain.push((id, name, None, false));
                reaches_you = false;
                break;
            }
        }
    }
    if chain.is_empty() && reports.is_empty() {
        return Vec::new();
    }
    chain.reverse();
    let mut lines = Vec::new();
    let mut depth = 0;
    if reaches_you {
        lines.push(PlaceLine::You {
            change: chain.is_empty(),
        });
        depth = 1;
    }
    let above = chain.len();
    for (at, (id, name, words, known)) in chain.into_iter().enumerate() {
        lines.push(PlaceLine::Above {
            id,
            name,
            words,
            depth,
            change: at + 1 == above,
            known,
        });
        depth += 1;
    }
    lines.push(PlaceLine::This {
        name: me.name,
        words: std::iter::once("This Fonso".to_owned())
            .chain(seat_words(me.seat))
            .collect::<Vec<_>>()
            .join(" · "),
        depth,
    });
    for report in reports {
        lines.push(PlaceLine::Report {
            id: report.id,
            name: report.name,
            words: seat_words(report.seat),
            depth: depth + 1,
            more: reports_of(members, report.id).len(),
        });
    }
    lines
}

/// "+ N", for a report that has `more` reports of its own.
pub fn more_words(more: usize) -> String {
    format!("+ {more}")
}

/// The workspace heads `this` may be put under, in the order every list of
/// heads keeps: those of its workspace (`heads`) but itself and every head
/// under it, through any number of links in `members`, which would close a
/// loop.
pub fn supervisor_choices<'a>(
    this: &str,
    heads: &[Member<'a>],
    members: &[Member<'a>],
) -> Vec<Member<'a>> {
    let mut under: HashSet<&str> = HashSet::new();
    let mut next = vec![this];
    while let Some(head) = next.pop() {
        for report in reports_of(members, head) {
            if under.insert(report.id) {
                next.push(report.id);
            }
        }
    }
    let mut choices: Vec<Member<'a>> = heads
        .iter()
        .filter(|head| {
            matches!(head.seat, Seat::Workspace(_)) && head.id != this && !under.contains(head.id)
        })
        .copied()
        .collect();
    choices.sort_by(order);
    choices
}

/// A change of whom a head reports to, made from Place's Change…: the one on
/// its way, the last one that got no answer, and the words for how the last
/// one ended. Prefrontal answers a request key it has seen with its first
/// reply, so a change that got no answer goes again under its own key, and
/// any other under a new one: a declined check must not answer the next try.
#[derive(Debug, Default)]
pub struct SupervisorChange {
    sending: Option<Request>,
    unanswered: Option<Request>,
    refused: Option<std::borrow::Cow<'static, str>>,
    refused_cannot_ask: bool,
}

impl SupervisorChange {
    /// The change that puts `agent` under `to`, or under the person with
    /// none, that one press on that choice authorises; none while a change
    /// is on its way.
    pub fn request(
        &self,
        agent: &str,
        to: Option<&str>,
        key: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        if self.sending.is_some() {
            return None;
        }
        let request = self
            .unanswered
            .clone()
            .filter(|sent| {
                sent.params()["agent_id"] == agent
                    && sent.params()["supervisor_agent_id"].as_str() == to
            })
            .unwrap_or_else(|| set_supervisor(agent, to, &key()));
        Some((request.operation(), request))
    }

    pub fn start(&mut self, request: Request) {
        self.sending = Some(request);
        self.refused = None;
        self.refused_cannot_ask = false;
    }

    /// Takes Prefrontal's answer to `request`. False for an answer to any
    /// change but the one on its way.
    pub fn finish(&mut self, request: &Request, result: Result<SupervisorSet, Failure>) -> bool {
        self.finish_with_prompt(request, result, None)
    }

    pub fn finish_with_prompt(
        &mut self,
        request: &Request,
        result: Result<SupervisorSet, Failure>,
        prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
    ) -> bool {
        if self.sending.as_ref() != Some(request) {
            return false;
        }
        self.sending = None;
        let uncertain = self.unanswered.take().as_ref() == Some(request);
        self.refused_cannot_ask = false;
        self.refused = match result.map_err(|failure| failure.after(uncertain)) {
            Ok(_) => None,
            Err(Failure::Unanswered) => {
                self.unanswered = Some(request.clone());
                Some(UNANSWERED.into())
            }
            Err(failure) => {
                if failure.presence_code() == Some(crate::wire::projects::PRESENCE_UNAVAILABLE) {
                    self.refused_cannot_ask = true;
                }
                Some(match failure.presence_code() {
                    Some(code) => crate::wire::projects::presence_refusal(code, prompt)
                        .unwrap_or_else(|| change_refusal(&failure).into()),
                    None => change_refusal(&failure).into(),
                })
            }
        };
        true
    }

    pub fn sending(&self) -> bool {
        self.sending.is_some()
    }

    /// What Place says under its tree: to confirm on this computer while the
    /// change waits, or why the last one didn't happen; and whether that is
    /// a refusal.
    pub fn notice(&self) -> Option<(&str, bool)> {
        if self.sending() {
            return Some((CONFIRMING, false));
        }
        self.refused.as_deref().map(|words| (words, true))
    }

    /// Whether that refusal said this computer couldn't check the person.
    pub fn cannot_ask(&self) -> bool {
        self.refused_cannot_ask
    }

    /// Drops that cannot-ask refusal once the service can ask again.
    pub fn clear_cannot_ask(&mut self) -> bool {
        if !self.refused_cannot_ask {
            return false;
        }
        self.refused = None;
        self.refused_cannot_ask = false;
        true
    }
}

/// Why Prefrontal didn't change whom a head reports to, in words.
pub fn change_refusal(failure: &Failure) -> &'static str {
    let code: &str = match failure {
        Failure::CannotAsk => crate::wire::projects::PRESENCE_UNAVAILABLE,
        Failure::Refused(code) => code.as_str(),
        Failure::Unanswered => return UNANSWERED,
        Failure::Unsent => return NOT_SENT,
    };
    if let Some(words) = crate::wire::projects::presence_words(code) {
        return words;
    }
    match code {
        "invalid_supervisor" => {
            "It can’t report to that Fonso: it reports only to a workspace head in its own \
             workspace."
        }
        "supervisor_cycle" => {
            "It can’t report to that Fonso: that would make a loop in who reports to whom."
        }
        "invalid_params" => "The details of this change weren’t accepted.",
        "caller_not_admitted" => {
            "Only the Alfonso app on this computer can change whom a Fonso reports to."
        }
        _ => "The change wasn’t taken, so nothing changed.",
    }
}

#[cfg(test)]
mod tests;
