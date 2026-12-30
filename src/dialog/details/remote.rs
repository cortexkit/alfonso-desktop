//! The checks every action on an Alfonso held on a paired computer shares:
//! what its control shows, what a press must still find, and which replies
//! still belong to the dialog. Each action's row adopts these explicitly;
//! until a row does, it keeps its own rules (`elsewhere.rs`).
//!
//! The rules are core's (`remote_actions`, `shown_source`): this file feeds
//! them what the app holds now, the offers each paired computer shares, the
//! approval facts and the changes in flight in every window.

use std::collections::BTreeSet;

use alfonso_core::gate::{Awaiting, Operation, Press};
use alfonso_core::panes::details_dialog::elsewhere::{Away, Control};
use alfonso_core::panes::details_dialog::remote_actions::{
    self as rules, Action, Approval, Catalog, Conflict, Inputs, Lapse, Link, Offer, Reads, Review,
};
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, ShownSource};
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::DetailsCatalog;

use super::{Opened, opened};
use crate::shown::Shown;
use crate::source::agent_dialogs::details::change::Pressed;
use crate::source::approval_key::presence_ui;
use crate::source::reach::WritePlace;
use crate::state::{App, WindowId};

/// The dialog as the person sees it now in `which`: what a press, a
/// finished hold and a send are each checked against.
pub(crate) fn review(s: &App, which: WindowId) -> Option<Review<WindowId>> {
    // A window that closed shows nothing, whatever was reviewed in it.
    if !s.windows.has(which) {
        return None;
    }
    let opened = opened(s, which)?;
    let agent = s.agent(opened.agent())?;
    Some(Review {
        window: which,
        opening: opened.opening.clone(),
        phase: opened.phase,
        epoch: opened.epoch,
        agent: agent.id.clone(),
        source: s.data.shown_source(&agent.id),
        project: agent.project_id.clone(),
    })
}

/// What a paired action's control reads beside the offers, approvals and
/// changes in flight, which this file finds itself.
#[derive(Clone, Copy, Default)]
pub(crate) struct Subject<'a> {
    pub(crate) reads: Reads<'a>,
    /// The exact root the holder lists, for Remove.
    pub(crate) root: Option<&'a str>,
    /// The attempt the control follows (Stop, Try again, Cancel) or repeats
    /// (an explicit retry of an unanswered change).
    pub(crate) own: Option<&'a str>,
    /// Where the followed operation started, for the actions that go there.
    pub(crate) origin: Option<&'a ComputerLink>,
}

/// One paired computer's own link as a control sees it.
struct Side<'a> {
    computer: &'a str,
    link: Option<&'a Binding>,
}

impl<'a> Side<'a> {
    fn holder(s: &'a App, computer: &'a str) -> Self {
        Self {
            computer,
            link: s.data.computer_bindings.get(computer),
        }
    }

    /// The operation's starting computer, while its link is the one it was
    /// captured on and the pairing is the same one.
    fn origin(s: &'a App, origin: Option<&'a ComputerLink>) -> Option<Self> {
        let origin = origin?;
        let computer = origin.pair.fingerprint.as_str();
        let repaired = origin.pair.pairing_id.is_some()
            && s.data.approval_keys.pairing_id(computer) != origin.pair.pairing_id.as_deref();
        Some(Self {
            computer,
            link: s
                .data
                .computer_bindings
                .get(computer)
                .filter(|link| link.number == origin.generation && !repaired),
        })
    }

    fn approval(&self, s: &App) -> Approval {
        s.data
            .approval_keys
            .details_readiness(self.computer, self.link.map(|link| link.number))
    }

    fn offer(&self, s: &App, op: Op) -> Offer {
        s.data
            .details_actions
            .offers
            .offer(self.computer, self.link, op)
    }

    fn catalog(&self, s: &App) -> Option<DetailsCatalog> {
        let link = self.link?;
        Shown::peek(&s.data.details_actions)
            .offers
            .catalog(self.computer, link)
            .cloned()
    }
}

/// The note and the controls use the same approval facts for this link.
pub(super) fn holder_approval(s: &App, source: &ShownSource) -> Approval {
    match source {
        ShownSource::Paired(holder) => Side::holder(s, &holder.fingerprint).approval(s),
        _ => Approval::Unknown,
    }
}

/// What the paired holder of `source` shares of `op` over its current
/// link, as the controls read it; unknown for any other source.
pub(super) fn holder_offer(s: &App, source: &ShownSource, op: Op) -> Offer {
    match source {
        ShownSource::Paired(holder) => Side::holder(s, &holder.fingerprint).offer(s, op),
        _ => Offer::Unknown,
    }
}

/// What the control of `action` shows on the dialog `opened`. A control
/// for the holder shows none for an Alfonso on this computer, whose rows
/// keep their own rules, and a disabled button for one whose holder can't
/// be named. Stop, Try again, Cancel and a check at an operation's starting
/// computer depend on that computer alone, whoever holds the Alfonso now.
/// The same answer decides a press.
pub(crate) fn control(
    s: &App,
    opened: &Opened,
    action: Action,
    subject: &Subject<'_>,
) -> Option<Control> {
    control_for(s, opened.agent(), action, subject)
}

/// The same eligibility rule for a command that has not opened the details yet.
pub(super) fn control_for(
    s: &App,
    agent: &str,
    action: Action,
    subject: &Subject<'_>,
) -> Option<Control> {
    const DISABLED: Control = Control::Button { enabled: false };
    let catalog = action.requirements().map(|required| required.catalog);
    let source = s.data.shown_source(agent);
    let holder = match (&source, catalog) {
        (_, Some(Catalog::Origin)) => None,
        (ShownSource::Paired(holder), _) => Some(holder),
        (ShownSource::Local, _) => return None,
        (ShownSource::Unavailable(_), _) => return Some(DISABLED),
    };
    let away = Away::new(holder.and_then(|holder| holder.name.as_deref()), false);
    let near = holder.map(|holder| Side::holder(s, &holder.fingerprint));
    let far = Side::origin(s, subject.origin);
    let near_offer = |op| {
        near.as_ref()
            .map_or(Offer::Unknown, |near| near.offer(s, op))
    };
    let far_offer = |op| far.as_ref().map_or(Offer::Unknown, |far| far.offer(s, op));
    let holder_link = Link {
        waiting: near.as_ref().is_none_or(|near| near.link.is_none()),
        approval: near
            .as_ref()
            .map_or(Approval::Unknown, |near| near.approval(s)),
        offer: &near_offer,
    };
    let origin_link = Link {
        waiting: far.as_ref().is_none_or(|far| far.link.is_none()),
        approval: far
            .as_ref()
            .map_or(Approval::Unknown, |far| far.approval(s)),
        offer: &far_offer,
    };
    let pair = match catalog {
        Some(Catalog::Origin) => subject.origin.map(|origin| origin.pair.clone()),
        _ => holder.map(|holder| holder.pair()),
    };
    let project = s.agent(agent).and_then(|agent| agent.project_id.as_deref());
    let key = pair.and_then(|pair| action.conflict_key(&pair, agent, project.zip(subject.root)));
    let conflict = key.map_or(Conflict::Clear, |key| {
        s.data.details_actions.in_flight.conflict(&key, subject.own)
    });
    Some(rules::control(
        action,
        &away,
        &Inputs {
            holder: holder_link,
            origin: origin_link,
            reads: subject.reads,
            conflict,
        },
    ))
}

/// A press on the control of `action` in the window `which`, which was
/// drawn for `drawn`. It goes ahead only while the dialog still shows what
/// was drawn and `eligible` (the same rule the draw used) still enables the
/// control; the input gate then spends the press on `operation`, named for
/// the computer it goes to: the holder, or for Stop, Try again and Cancel
/// the operation's starting computer on the link it was captured on. A
/// press whose change that computer confirms with the person here first
/// also waits for its presence request, as Approve on its card does.
/// Returns what the send is checked against.
#[allow(clippy::too_many_arguments)]
pub(crate) fn press(
    s: &mut App,
    which: WindowId,
    control: &str,
    drawn: &Review<WindowId>,
    action: Action,
    origin: Option<&ComputerLink>,
    eligible: impl FnOnce(&App, &Opened) -> Option<Control>,
    operation: Operation,
    press: Press,
) -> Option<Pressed> {
    let (computer, catalog, operation) = reviewed(
        s, which, control, drawn, action, origin, eligible, operation,
    )?;
    let mut presence = None;
    let allowed = if action.asks_presence() {
        let number = Shown::quiet(&mut s.data.details_actions).next_press();
        let awaiting = Awaiting::Details(number);
        match presence_ui::press_expecting(
            s, which, control, &operation, press, &computer, awaiting,
        ) {
            Some(allowed) => {
                presence = Some(number);
                allowed
            }
            // Not set up to answer that computer: nothing waits, and its
            // request, if it comes, is approved in the dialog.
            None => s.allows_press(which, control, &operation, press),
        }
    } else {
        s.allows_press(which, control, &operation, press)
    };
    if !allowed {
        return None;
    }
    Some(Pressed {
        review: drawn.clone(),
        action,
        catalog,
        presence,
    })
}

/// A hold starting on the control of `action` in `which`, drawn for
/// `drawn`: the same checks as a press, without the input gate, which the
/// hold passes itself with the operation returned here, named for the
/// holder. What the hold's finish is checked against comes with it. Only
/// an action that waits for no presence request is held.
pub(crate) fn hold(
    s: &App,
    which: WindowId,
    control: &str,
    drawn: &Review<WindowId>,
    action: Action,
    eligible: impl FnOnce(&App, &Opened) -> Option<Control>,
    operation: Operation,
) -> Option<(Operation, Pressed)> {
    if action.asks_presence() {
        return None;
    }
    let (_, catalog, operation) =
        reviewed(s, which, control, drawn, action, None, eligible, operation)?;
    let pressed = Pressed {
        review: drawn.clone(),
        action,
        catalog,
        presence: None,
    };
    Some((operation, pressed))
}

/// What a press or a hold on the control of `action` must still find: the
/// dialog as it was drawn, the control enabled by `eligible`, and the
/// offers of the computer it goes to. Gives that computer, its offers and
/// `operation` named for it.
#[allow(clippy::too_many_arguments)]
fn reviewed(
    s: &App,
    which: WindowId,
    control: &str,
    drawn: &Review<WindowId>,
    action: Action,
    origin: Option<&ComputerLink>,
    eligible: impl FnOnce(&App, &Opened) -> Option<Control>,
    operation: Operation,
) -> Option<(String, DetailsCatalog, Operation)> {
    if let Some(lapse) = drawn.lapse(review(s, which).as_ref()) {
        alfonso_core::log_line!("details: the press on {control} did nothing: {lapse:?}");
        return None;
    }
    let enabled = opened(s, which)
        .and_then(|opened| eligible(s, opened))
        .is_some_and(|control| control.button() == Some(true));
    if !enabled {
        return None;
    }
    let (side, place) = match action.requirements()?.catalog {
        Catalog::Holder => {
            let ShownSource::Paired(holder) = &drawn.source else {
                return None;
            };
            (
                Side::holder(s, &holder.fingerprint),
                s.data.write_place(&drawn.agent),
            )
        }
        Catalog::Origin => {
            let side = Side::origin(s, origin)?;
            let place = WritePlace::Paired {
                fingerprint: side.computer.to_owned(),
                number: side.link?.number,
            };
            (side, place)
        }
    };
    let catalog = side.catalog(s)?;
    Some((
        side.computer.to_owned(),
        catalog,
        place.operation(None, operation),
    ))
}

/// Whether the dialog still shows what `review` was made on, as a finished
/// hold and the moment of sending must find.
pub(crate) fn still(s: &App, review: &Review<WindowId>) -> bool {
    review
        .lapse(self::review(s, review.window).as_ref())
        .is_none()
}

/// Whether a paired change's outcome still belongs to the dialog in
/// `which`: the same opening, Alfonso, holder connection and project. Its
/// page may have changed; what the outcome means for it is the action's.
pub(crate) fn accepts(s: &App, which: WindowId, review: &Review<WindowId>) -> bool {
    matches!(
        review.lapse(self::review(s, which).as_ref()),
        None | Some(Lapse::Page)
    )
}

/// Observes the offers of every paired computer that holds an Alfonso whose
/// details a window holds open, shown or covered, of every computer a move
/// those windows follow started on, of every computer an operation this
/// app started is still on its way to, of every computer a Projects page
/// in sight needs, and of paired computers whose permissions or command
/// list entries are wanted; of no other. Each stops when the last of these
/// lets it go. Observing reads the offers a link already holds: it asks
/// the computer for nothing, its projects least of all.
pub(crate) fn observe_offers(s: &mut App) -> bool {
    let held: BTreeSet<String> = s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| super::held_agents(s, window))
        .map(str::to_owned)
        .collect();
    let mut needed: BTreeSet<String> = held
        .iter()
        .filter_map(|agent| match s.data.shown_source(agent) {
            ShownSource::Paired(holder) => Some(holder.fingerprint),
            ShownSource::Local | ShownSource::Unavailable(_) => None,
        })
        .collect();
    needed.extend(
        Shown::peek(&s.data.details_actions)
            .origins()
            .map(|origin| origin.pair.fingerprint.clone()),
    );
    for window in s.windows.ids() {
        if let Some(agent) = crate::panes::commands::review_agent(s, window)
            && let ShownSource::Paired(holder) = s.data.shown_source(agent)
        {
            needed.insert(holder.fingerprint);
        }
        needed.extend(
            super::followed_origins(s, window)
                .into_iter()
                .map(|origin| origin.pair.fingerprint),
        );
        if let Some(worker) = crate::dialog::work::opened(s, window)
            && let ShownSource::Paired(holder) = s.data.shown_source(&worker.agent)
        {
            needed.insert(holder.fingerprint);
        }
    }
    needed.extend(Shown::peek(&s.data.project_computers).offers().cloned());
    // A paired computer's permissions are read and revoked only through
    // the offers its own link gives.
    needed.extend(crate::source::permission_reads::paired::offers_needed(
        &s.data,
    ));
    needed.extend(crate::source::quick_sessions::readiness::offers_needed(
        &s.data,
    ));
    // A login that a paired computer keeps is changed from Sign-ins & keys
    // here only while that computer shares the changes.
    needed.extend(crate::panes::sign_ins::offers_needed(s));
    match s.live.as_ref() {
        Some(live) => live.observe_offers(&mut s.data, &needed),
        None => false,
    }
}

/// The control of `action` on the details open in `which`, for a test.
#[cfg(test)]
pub(crate) fn control_in(
    s: &App,
    which: WindowId,
    action: Action,
    subject: &Subject<'_>,
) -> Option<Control> {
    control(s, opened(s, which)?, action, subject)
}

/// The details open in `which` go to their rows, a page visit of its own,
/// as any move to another page is, for a test.
#[cfg(test)]
pub(crate) fn turn_page(s: &mut App, which: impl crate::state::Which) {
    if let Some(opened) = super::opened_mut(s, which) {
        opened.change_page(alfonso_core::panes::details_dialog::Page::Rows);
    }
}
