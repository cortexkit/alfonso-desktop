//! Retire on an Alfonso a paired computer holds. The page previews that
//! computer's open work before a hold can start, and reads how it would
//! protect an archive, for Archive instead, only while it could archive
//! the Alfonso at all. The retirement itself goes to this computer's own
//! registry, once, as a change that still depends on the holder's offers
//! (`change`); it needs no approval key. What is still being cancelled
//! afterwards is read back on the computer it was retired from, over that
//! computer's own link, whoever holds the Alfonso by then. The rules are
//! core's (`retire`, `remote_actions`); an Alfonso on this computer keeps
//! its own page as before.

use std::time::Instant;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::details_dialog::computer::{At, Link, Origin};
use alfonso_core::panes::details_dialog::elsewhere::{ANOTHER_COMPUTER, Change, Control};
use alfonso_core::panes::details_dialog::remote_actions::{
    Action, Check, Outcome, Pair, Reads, Review,
};
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, ShownSource};
use alfonso_core::panes::details_dialog::{Cleanup, Page, Reading, RetireResult, Retirement};
use alfonso_core::wire::agent_details::{self as wire, Request};
use alfonso_core::wire::{Op, agent_move};
use rune::Tx;

use super::remote::{self, Subject};
use super::{Call, Opened, hold::HOLD, local_agent, opened, opened_mut};
use crate::source::agent_dialogs::details::change::{
    Change as PairedChange, Changed, Destination, Pressed,
};
use crate::state::{App, WindowId};

const ENABLED: Control = Control::Button { enabled: true };

/// Whether the Retire page reads and sends for an Alfonso a paired
/// computer holds now.
pub(super) fn paired(s: &App, opened: &Opened) -> bool {
    holder_pair(s, opened).is_some()
}

/// The pairing of the paired computer that holds the Alfonso now.
pub(super) fn holder_pair(s: &App, opened: &Opened) -> Option<Pair> {
    match s.data.shown_source(opened.agent()) {
        ShownSource::Paired(holder) => Some(holder.pair()),
        ShownSource::Local | ShownSource::Unavailable(_) => None,
    }
}

/// The Retire row's control: the shared rule for an Alfonso a paired
/// computer holds, the row's own rule otherwise.
pub(super) fn row_control(s: &App, agent: &str) -> Control {
    remote::control_for(s, agent, Action::OpenRetire, &Subject::default())
        .unwrap_or_else(|| super::elsewhere::holder_control(s, agent, Change::Retire))
}

/// The control of the hold on a paired holder's confirmation: that
/// computer's offers, its preview of the open work and the changes in
/// flight decide it. A retry of a retirement whose answer was lost follows
/// its own request key; which pairing it may go to is the retirement's
/// own rule (`Retirement::can_send_paired`).
fn hold_control(s: &App, opened: &Opened) -> Option<Control> {
    let Page::Retire(retire) = &opened.page else {
        return None;
    };
    let subject = Subject {
        reads: Reads {
            work: retire.preview(),
            ..Reads::default()
        },
        own: retire.unanswered_key(),
        ..Subject::default()
    };
    remote::control(s, opened, Action::RetireHold, &subject)
}

/// Whether the hold, or its two assistive activations, can retire the
/// Alfonso now.
pub(super) fn ready(s: &App, opened: &Opened, retire: &Retirement) -> bool {
    if let Some(pair) = holder_pair(s, opened) {
        return retire.can_send_paired(&pair) && hold_control(s, opened) == Some(ENABLED);
    }
    // A retirement sent for a paired holder whose answer is lost or awaited
    // is only tried again for that holder.
    retire.pinned().is_none() && retire.can_send(local_agent(s, opened.agent()))
}

/// A hold starting on the paired holder's confirmation in `which`: what it
/// is checked against when it finishes, and `operation` named for the
/// holder, for the input gate the hold passes.
pub(super) fn hold(s: &App, which: WindowId, operation: Operation) -> Option<(Operation, Pressed)> {
    let drawn = remote::review(s, which)?;
    remote::hold(
        s,
        which,
        HOLD,
        &drawn,
        Action::RetireHold,
        hold_control,
        operation,
    )
}

/// The second assistive activation on the paired holder's confirmation in
/// `which`, through the input gate. It goes ahead only while the dialog
/// still shows `drawn`, as the first activation found it.
pub(super) fn press(
    s: &mut App,
    which: WindowId,
    drawn: &Review<WindowId>,
    operation: Operation,
) -> Option<Pressed> {
    remote::press(
        s,
        which,
        HOLD,
        drawn,
        Action::RetireHold,
        None,
        hold_control,
        operation,
        Press::Assistive,
    )
}

/// Retires the Alfonso a paired computer holds, after a finished hold or a
/// second assistive activation made as `pressed`: one change to this
/// computer's own registry, sent only while the dialog, its holder, its
/// offers and its preview are still what was reviewed. The holder, on the
/// link it was reviewed on, is where the cleanup is read afterwards.
pub(super) fn send_there(
    s: &mut App,
    which: WindowId,
    pressed: Pressed,
    request: Request,
    tx: &mut Tx,
) {
    if !remote::still(s, &pressed.review) {
        alfonso_core::log_line!("details: the dialog changed during the hold, so nothing was done");
        return;
    }
    let ShownSource::Paired(holder) = &pressed.review.source else {
        return;
    };
    let Some(opened) = opened(s, which) else {
        return;
    };
    let Page::Retire(retire) = &opened.page else {
        return;
    };
    if !retire.can_send_paired(&holder.pair())
        || hold_control(s, opened) != Some(ENABLED)
        || request.agent() != pressed.review.agent
    {
        return;
    }
    let agent = pressed.review.agent.clone();
    let Some(key) = Action::RetireHold.conflict_key(&holder.pair(), &agent, None) else {
        return;
    };
    let Some(attempt) = request.params()["request_key"].as_str().map(str::to_owned) else {
        return;
    };
    let origin = Origin {
        link: ComputerLink {
            pair: holder.pair(),
            generation: pressed.catalog.binding_number(),
        },
        name: holder.name.clone(),
    };
    let change = PairedChange {
        pressed,
        destination: Destination::Here,
        op: Op::AgentDispose,
        params: request.params().clone(),
        options: request.options(),
        key,
        attempt,
        reads: still_holds,
    };
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    let Page::Retire(retire) = &mut opened.page else {
        return;
    };
    if !retire.start_there(request, origin) {
        return;
    }
    opened.assistive_ready = false;
    opened.assistive_review = None;
    super::send(s, Call::Change(Box::new(change)), tx);
}

/// Whether a paired retirement still stands as it was reviewed: the page
/// it was pressed on still shows the holder's valid preview.
fn still_holds(s: &App, review: &Review<WindowId>) -> bool {
    opened(s, review.window).is_some_and(
        |opened| matches!(&opened.page, Page::Retire(retire) if retire.preview().is_some()),
    )
}

/// How a paired retirement pressed in `which` ended, for the page it was
/// pressed on.
pub(super) fn finished(
    s: &mut App,
    which: WindowId,
    changed: Changed,
    now: Instant,
    tx: &mut Tx,
) -> bool {
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    if opened.phase != changed.review.phase {
        return false;
    }
    let Page::Retire(retire) = &mut opened.page else {
        return false;
    };
    let request = wire::dispose(&changed.review.agent, &changed.attempt);
    let unsent = matches!(changed.outcome, Outcome::Unsent(_));
    if !retire.finish_there(&request, changed.outcome, now) {
        return false;
    }
    if let Some(due) = retire.deadline() {
        tx.wake_after(due.saturating_duration_since(now));
    }
    if !unsent {
        crate::ui::focus_when_shown(tx, crate::dialog::CLOSE_BUTTON);
    }
    true
}

/// What the Retire page reads now.
pub(super) enum Plan {
    /// This computer's own reads, as for every Alfonso it holds.
    Here,
    /// The paired holder's preview of the open work while it shares that
    /// read and, while it could archive the Alfonso, its protection; only
    /// once its offers are known.
    Holder { preview: bool, protection: bool },
    /// The cleanup at the computer the Alfonso was retired from, over its
    /// link as it stands now.
    Origin(Link),
    /// Nothing can be read now.
    Wait,
}

/// What the Retire page on `opened` reads now; none on another page.
pub(super) fn plan(s: &App, opened: &Opened) -> Option<Plan> {
    let Page::Retire(retire) = &opened.page else {
        return None;
    };
    if let (Some(origin), RetireResult::Retired(_)) = (retire.origin(), retire.result()) {
        return Some(Plan::Origin(super::computer::origin_link(s, origin)));
    }
    Some(match s.data.shown_source(opened.agent()) {
        ShownSource::Local if retire.pinned().is_none() => Plan::Here,
        ShownSource::Paired(_) if super::archive::holder_offers_known(s, opened.agent()) => {
            let archives = remote::control(s, opened, Action::OpenArchive, &Subject::default());
            Plan::Holder {
                preview: preview_again_enabled(s, opened),
                protection: archives == Some(ENABLED),
            }
        }
        _ => Plan::Wait,
    })
}

/// Whether `plan` starts a read, or moves the cleanup to a new link, now.
pub(super) fn due(plan: &Plan, retire: &Retirement, now: Instant) -> bool {
    match plan {
        Plan::Here => retire.work == Reading::Queued || retire.check_due(now),
        Plan::Holder {
            preview,
            protection,
        } => {
            reviewing(retire)
                && ((*preview && retire.work == Reading::Queued)
                    || (*protection && retire.protection == Reading::Queued))
        }
        Plan::Origin(Link::Same) => retire.check_due(now),
        Plan::Origin(Link::New(_)) => true,
        Plan::Origin(Link::Waiting | Link::Gone) | Plan::Wait => false,
    }
}

/// Whether the confirmation is shown for a press, rather than a
/// retirement on its way or done.
fn reviewing(retire: &Retirement) -> bool {
    !matches!(
        retire.result(),
        RetireResult::Sending | RetireResult::Retired(_)
    )
}

/// Starts the reads `plan` makes now on `opened`.
pub(super) fn begin_reads(
    opened: &mut Opened,
    plan: &Plan,
    calls: &mut Vec<(Call, usize)>,
    now: Instant,
) {
    let phase = opened.phase;
    let id = opened.original.id.clone();
    let Page::Retire(retire) = &mut opened.page else {
        return;
    };
    match plan {
        Plan::Here => {
            if retire.start_preview(false) {
                calls.push((Call::Agent(wire::open_work(&id)), phase));
            }
            if retire.start_check(now) {
                calls.push((Call::Check(wire::open_work(&id)), phase));
            }
        }
        Plan::Holder {
            preview,
            protection,
        } if reviewing(retire) => {
            if *preview && retire.start_preview(true) {
                calls.push((Call::RetireRead(wire::open_work(&id), At::Holder), phase));
            }
            if *protection && retire.protection.start() {
                calls.push((Call::ArchiveRead(agent_move::targets(&id)), phase));
            }
        }
        Plan::Origin(Link::Same) => {
            let link = retire.origin().map(|origin| origin.link.clone());
            if let Some(link) = link
                && retire.start_check(now)
            {
                calls.push((
                    Call::RetireRead(wire::open_work(&id), At::Origin(link)),
                    phase,
                ));
            }
        }
        Plan::Origin(Link::New(generation)) => {
            retire.relink(*generation);
        }
        Plan::Holder { .. } | Plan::Origin(Link::Waiting | Link::Gone) | Plan::Wait => {}
    }
}

/// The paired computer the Retire page names: the one the Alfonso was
/// retired from, or a retirement on its way or whose answer was lost was
/// sent for; otherwise the one that holds it now; none for an Alfonso on
/// this computer.
pub(super) fn holder_name(s: &App, opened: &Opened, retire: &Retirement) -> Option<String> {
    let sent_for = match retire.result() {
        RetireResult::Retired(_) => retire.origin(),
        _ => retire.pinned(),
    };
    if let Some(origin) = sent_for {
        return Some(origin.named().to_owned());
    }
    match s.data.shown_source(opened.agent()) {
        ShownSource::Paired(holder) => Some(
            holder
                .name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| ANOTHER_COMPUTER.into()),
        ),
        ShownSource::Local | ShownSource::Unavailable(_) => None,
    }
}

/// Whether the confirmation offers Archive instead: always for an Alfonso
/// on this computer; for one a paired computer holds, only while every
/// prerequisite of archiving it there holds, its offers, approvals, its
/// account-keys protection and no open work. Whether it shows never
/// changes what the hold may do.
pub(super) fn instead_shows(s: &App, opened: &Opened, retire: &Retirement) -> bool {
    match s.data.shown_source(opened.agent()) {
        ShownSource::Local => true,
        ShownSource::Paired(_) => {
            let subject = Subject {
                reads: Reads {
                    protection: retire.read_protection(),
                    work: retire.preview(),
                    ..Reads::default()
                },
                ..Subject::default()
            };
            remote::control(s, opened, Action::ArchiveInstead, &subject) == Some(ENABLED)
        }
        ShownSource::Unavailable(_) => false,
    }
}

/// Archive instead on the Retire page. For an Alfonso a paired computer
/// holds, it opens the archive form only while every prerequisite the
/// draw checked still holds; for one on this computer, as before.
pub(super) fn press_instead(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let allowed = opened(s, which).is_some_and(|opened| {
        matches!(&opened.page, Page::Retire(retire)
            if !retire.sent() && instead_shows(s, opened, retire))
    });
    if allowed {
        super::archive::enter(s, tx);
    }
}

/// The holder's protection read on the Retire page in `which` fails, with
/// nothing drawn since. This lets a test press a control drawn before the
/// read failed.
#[cfg(test)]
pub(crate) fn protection_failed(s: &mut App, which: WindowId) {
    if let Some(opened) = opened_mut(s, which)
        && let Page::Retire(retire) = &mut opened.page
    {
        retire.protection = Reading::Failed;
    }
}

/// How many asks wait on the person for the Alfonso a paired computer
/// holds, as that computer's own list says: none while that list hasn't
/// been read in full over its current link, or its watch failed, so the
/// page says the asks can't be read rather than count them as none. An ask
/// this computer lists too counts once, and only if the holder lists it.
pub(super) fn asks_there(s: &App, opened: &Opened) -> Option<usize> {
    let ShownSource::Paired(holder) = s.data.shown_source(opened.agent()) else {
        return None;
    };
    let computer = holder.fingerprint.as_str();
    let asks = &s.data.asks;
    if !asks.known_on(Some(computer)) || s.data.computer_bindings.get(computer).is_none() {
        return None;
    }
    let open = s.agent_model(opened.agent()).asks().open;
    let there: std::collections::HashSet<&str> = open
        .iter()
        .filter(|ask| asks.waiting_there(computer, &ask.id))
        .map(|ask| ask.id.as_str())
        .collect();
    Some(there.len())
}

/// Whether the paired holder shares its preview of the open work now, so
/// the preview, or Check again under a failed one, can read it.
pub(super) fn preview_again_enabled(s: &App, opened: &Opened) -> bool {
    let action = Action::CheckAgain(Check::WorkPreview);
    remote::control(s, opened, action, &Subject::default()) == Some(ENABLED)
}

/// Check again under a failed preview of the paired holder's open work.
pub(super) fn preview_again(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if !opened(s, which).is_some_and(|opened| preview_again_enabled(s, opened)) {
        return;
    }
    if let Some(opened) = opened_mut(s, which)
        && let Page::Retire(retire) = &mut opened.page
        && retire.preview_again()
    {
        tx.instant();
    }
}

/// The line under the words that the Alfonso is retired, for a retirement
/// sent for a paired holder: its words, and whether Check again is drawn
/// and can act. None once the work there is clear.
pub(super) fn cleanup_line(
    s: &App,
    opened: &Opened,
    origin: &Origin,
    cleanup: &Cleanup,
) -> Option<(String, Option<bool>)> {
    use alfonso_core::panes::details_dialog as rules;
    if super::computer::origin_link(s, origin) == Link::Gone {
        return Some((
            alfonso_core::panes::approval_key::watch_closed(origin.named()),
            None,
        ));
    }
    let again = Some(cleanup_again_enabled(s, opened, origin));
    match cleanup {
        Cleanup::Due(_) | Cleanup::Check(Reading::Read(0)) => None,
        Cleanup::Check(Reading::Failed) => Some((rules::WORK_FAILED.into(), again)),
        Cleanup::Check(Reading::Read(total)) => Some((rules::cancelling(*total), again)),
        Cleanup::Check(_) => Some((rules::CHECKING.into(), None)),
    }
}

/// Whether Check again under the cleanup can read the computer the
/// Alfonso was retired from again, over the link it is followed on.
fn cleanup_again_enabled(s: &App, opened: &Opened, origin: &Origin) -> bool {
    let subject = Subject {
        origin: Some(&origin.link),
        ..Subject::default()
    };
    let action = Action::CheckAgain(Check::Cleanup);
    remote::control(s, opened, action, &subject) == Some(ENABLED)
}

/// Check again under the cleanup of a retirement sent for a paired holder.
pub(super) fn cleanup_again(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let enabled = opened(s, which).is_some_and(|opened| match &opened.page {
        Page::Retire(retire) => retire
            .origin()
            .is_some_and(|origin| cleanup_again_enabled(s, opened, origin)),
        _ => false,
    });
    if enabled
        && let Some(opened) = opened_mut(s, which)
        && let Page::Retire(retire) = &mut opened.page
        && retire.check_again()
    {
        tx.instant();
    }
}
