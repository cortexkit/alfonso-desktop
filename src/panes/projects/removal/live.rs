//! The review that also deletes a project's records, run on the daemon. It
//! starts as the registration's own review (`super::Opened`) while the
//! first reads are out, then takes its place in the same dialog as a
//! [`Hosted`] whose reads and one write go to the daemon.
//!
//! The app's poll keeps an open review current: it passes in the
//! connection, the projects list, the project's members, whether another
//! dialog covers the review, whether its window can be seen, and the time.
//! A press brings the same facts up to date before it counts.
//!
//! What the review asks for waits in its [`Outbox`] until the press or the
//! poll that caused it hands it to the source. The outbox goes with the
//! dialog, so closing the review ends its reads; the removal itself goes
//! out during the very press that let it through.

use std::{cell::RefCell, mem, rc::Rc, time::Duration};

use alfonso_core::{
    panes::projects::{
        placement::{Computers, directory_name},
        removal::{
            self as rules,
            editor::{self, Member, Opening, Read, Shown as Drawn, Stop, Write},
        },
    },
    wire::{
        outbox,
        projects::removal::{
            Failure, Plan, Target as Subject,
            roster::{self, ThisComputer},
        },
    },
};
use rune::{Tx, WakeKey};
use subc_client_rs::CallError;

use super::{
    Opened, Stage, held, owner,
    review::{Hosted, Port},
    show,
};
use crate::{
    dialog::Dialog,
    panes::projects::Target,
    shown::Shown,
    source::projects::{
        Link,
        removal_review::{self as source, Event},
    },
    state::{App, WindowId},
};

/// The poll the next status read waits for: one per window, which holds
/// one review at most.
const WAKE: WakeKey = WakeKey::new(0x5245_4d4f_5641_4c52);

/// An epoch no connection has, for telling an open review that its own
/// connection is gone.
const GONE: u64 = u64::MAX;

/// What the review asked for since the last hand-over, in order.
#[derive(Clone, Default)]
struct Outbox(Rc<RefCell<Vec<Asked>>>);

enum Asked {
    Read(Read),
    Write(Write),
}

impl Port for Outbox {
    fn read(&mut self, read: Read) {
        self.0.borrow_mut().push(Asked::Read(read));
    }

    fn write(&mut self, write: Write) {
        self.0.borrow_mut().push(Asked::Write(write));
    }
}

/// The first reads of a review, while its dialog still reads.
pub(super) struct Start {
    /// Whether this computer listed a shared project's computers when
    /// Remove project… was pressed. A later change of the catalog can't
    /// turn the review the person asked for into the other one.
    members_served: bool,
    /// Try again must open a new records review, not a registration-only one.
    required: bool,
    plan: Option<Box<Plan>>,
    here: Option<ThisComputer>,
    /// The membership reply of a project shared between computers.
    members: Option<Vec<u8>>,
}

/// What an open review follows between two polls.
pub(super) struct Live {
    outbox: Outbox,
    /// The daemon connection the review was opened on.
    link: Link,
    /// `link` was replaced or lost, for good.
    gone: bool,
    here: ThisComputer,
    pub(super) plan: Plan,
    pub(super) view: String,
    pub(super) project: Option<super::Project>,
    /// The members the review was opened with.
    named: Vec<Member>,
    /// The projects lists already passed in ([`Held::lists`]).
    ///
    /// [`Held::lists`]: crate::source::projects::Held::lists
    lists: u64,
    covered: bool,
    visible: bool,
    members: Members,
}

/// The reads of a shared project's members after the first.
#[derive(Default)]
struct Members {
    due: bool,
    /// The number of the read that is out.
    out: Option<u64>,
    made: u64,
}

/// The start of the review that also deletes records, when a press on
/// Remove project… for `subject` opens it: the switch is on, a project was
/// picked, and this computer is known to serve what the review needs. A
/// shared project also needs its member list, and only the preview says
/// whether the project is shared.
pub(super) fn offered(
    s: &App,
    window: WindowId,
    subject: &Subject,
    required: bool,
) -> Option<Start> {
    let on = required || super::records_review() || s.windows.get(window).gate.looks_only();
    if !on || !matches!(subject, Subject::Project(_)) {
        return None;
    }
    let served = source::served(s, &Link::current(s)?)?;
    served.review().then(|| Start {
        members_served: served.members(),
        required,
        plan: None,
        here: None,
        members: None,
    })
}

/// The registration's preview answered for the opening `number`, which
/// waits to become the wider review.
pub(super) fn previewed(
    s: &mut App,
    window: WindowId,
    number: u64,
    result: Result<Box<Plan>, Failure>,
) {
    let plan = match result {
        Ok(plan) => plan,
        Err(failure) => {
            let fonso = one_fonso(s, &failure);
            let computer = s
                .data
                .computers
                .inventory
                .as_ref()
                .and_then(|inventory| inventory.name.as_deref())
                .map(|name| s.data.display_computer_name(name))
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let stop = Stop::unopened(failure, computer, fonso);
            return stopped(s, window, number, stop);
        }
    };
    let agrees = s
        .data
        .projects
        .registry
        .as_ref()
        .is_some_and(|list| rules::agrees(&plan, list));
    if !agrees {
        Shown::quiet(&mut s.data.projects).refresh_due = true;
        return stopped(s, window, number, Stop::Changed);
    }
    let Some(link) = held(s, window).and_then(|opened| opened.link.clone()) else {
        return;
    };
    if plan.shared {
        // A computer that can't list the project's members never served
        // the wider review of a shared project, so this is the
        // registration's own review after all.
        let start = held(s, window).and_then(|opened| opened.start.as_ref());
        if !start.is_some_and(|start| start.members_served) {
            if start.is_some_and(|start| start.required) {
                return stopped(s, window, number, Stop::Roster);
            }
            if let Some(opened) = opened_mut(s, window, number) {
                opened.start = None;
                opened.stage = Stage::Ready(plan);
            }
            return;
        }
        source::members(s, &link, number, 0, &plan);
    }
    if let Some(start) = start_mut(s, window, number) {
        start.plan = Some(plan);
    }
    begin(s, window, number);
}

/// The verified name of the one Fonso that still works on the project.
fn one_fonso(s: &App, failure: &Failure) -> Option<String> {
    let Failure::InUse(ids) = failure else {
        return None;
    };
    let [id] = ids.as_slice() else {
        return None;
    };
    s.data
        .fleet
        .agents
        .get(id.as_str())
        .map(|agent| agent.display_name.clone())
        .filter(|name| !name.trim().is_empty())
}

fn stopped(s: &mut App, window: WindowId, number: u64, stop: Stop) {
    show(s, window, number, Stage::ReviewStopped(stop));
}

fn opened_mut(s: &mut App, window: WindowId, number: u64) -> Option<&mut Opened> {
    let state = s.windows.get_mut(window);
    state
        .dialog
        .iter_mut()
        .chain(state.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::RemoveRegistration(opened) if opened.number == number => Some(&mut **opened),
            _ => None,
        })
}

fn start_mut(s: &mut App, window: WindowId, number: u64) -> Option<&mut Start> {
    opened_mut(s, window, number)?.start.as_mut()
}

pub(super) fn start_plan(opened: &Opened) -> Option<&Plan> {
    opened.start.as_ref()?.plan.as_deref()
}

/// Turns the dialog into the review once every first read is in. Nothing
/// is chosen or offered before.
fn begin(s: &mut App, window: WindowId, number: u64) {
    let Some(opened) = held(s, window).filter(|opened| opened.number == number) else {
        return;
    };
    let (Some(start), Some(link)) = (&opened.start, &opened.link) else {
        return;
    };
    let (Some(plan), Some(here)) = (&start.plan, &start.here) else {
        return;
    };
    if plan.shared && start.members.is_none() {
        return;
    }
    let (pane, link) = (opened.pane, link.clone());
    let (view, project) = (opened.view.clone(), opened.project.clone());
    let (plan, here) = ((**plan).clone(), here.clone());
    let roster = match members_of(s, &plan, &here, start.members.as_deref(), &link, &[]) {
        Ok(roster) => roster,
        Err(problem) => return stopped(s, window, number, Stop::unlisted(problem)),
    };
    let covered = !matches!(
        Shown::peek(&s.windows.get(window).dialog),
        Some(Dialog::RemoveRegistration(opened)) if opened.number == number
    );
    let outbox = Outbox::default();
    let named = roster.members.clone();
    let mut review = Hosted::open(
        Opening {
            id: number,
            plan: plan.clone(),
            link: roster.link.clone(),
            roster,
            keys: Box::new(outbox::new_id),
        },
        pane,
        app_time(s),
        Box::new(outbox.clone()),
    );
    if covered {
        // Covering hands the first reads out anew; those already handed
        // out never left.
        outbox.0.borrow_mut().clear();
        review.update(|editor| editor.cover());
    }
    review.live = Some(Box::new(Live {
        outbox,
        link,
        gone: false,
        here,
        plan,
        view,
        project,
        named,
        lists: Shown::peek(&s.data.projects).lists,
        covered,
        visible: true,
        members: Members::default(),
    }));
    let state = s.windows.get_mut(window);
    let place = state
        .dialog
        .iter_mut()
        .chain(state.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
        .find(
            |dialog| matches!(dialog, Dialog::RemoveRegistration(opened) if opened.number == number),
        );
    if let Some(place) = place {
        *place = Dialog::RemovalReview(Box::new(review));
    }
    hand_over(s, window);
}

/// The members to review, each with the name the Projects page knows it
/// by. A name that can't be found any more, as when the project that gave
/// it is gone from the list, stays the one the review opened with: only
/// another name is a change. A computer that never had one ends the review.
fn members_of(
    s: &App,
    plan: &Plan,
    here: &ThisComputer,
    members: Option<&[u8]>,
    link: &Link,
    named_before: &[Member],
) -> Result<editor::Roster, roster::Problem> {
    let listed = roster::roster(plan, &here.id, members)?;
    let computers = Computers::new(Some(&here.id), s.data.links.paired_entries());
    let directory = Shown::peek(&s.data.project_computers).directory();
    let named = |name: Option<&str>| {
        name.map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    };
    let members = listed
        .computers()
        .iter()
        .map(|id| {
            let own = if *id == here.id {
                let inventory = s.data.computers.inventory.as_ref();
                named(
                    inventory
                        .and_then(|inventory| inventory.name.as_deref())
                        .map(|name| s.data.display_computer_name(name)),
                )
                .or_else(|| named(here.name.as_deref()))
            } else {
                computers
                    .candidate(id)
                    .and_then(|candidate| named(s.data.display_paired_name(candidate.fingerprint)))
            };
            let name = own
                .or_else(|| directory.and_then(|list| named(directory_name(list, id))))
                .or_else(|| {
                    let listed = plan.computers.iter().find(|pc| pc.machine_id == *id);
                    named(listed.and_then(|pc| pc.name.as_deref()))
                })
                .or_else(|| named_before.iter().find(|m| m.id == *id)?.name.clone());
            Member {
                id: id.clone(),
                name,
            }
        })
        .collect();
    Ok(editor::Roster {
        link: editor::Link {
            computer: here.id.clone(),
            epoch: link.epoch(),
        },
        members,
    })
}

fn app_time(s: &App) -> u64 {
    u64::try_from(s.app_clock_ms()).unwrap_or(0)
}

/// The windows with a live review open, on top or covered.
fn reviews(s: &App) -> Vec<WindowId> {
    s.windows
        .ids()
        .into_iter()
        .filter(|&window| peek(s, window).is_some())
        .collect()
}

/// The window that holds the live review of the opening `number`.
fn window_of(s: &App, number: u64) -> Option<WindowId> {
    reviews(s)
        .into_iter()
        .find(|&window| peek(s, window).is_some_and(|open| open.hosted.opening() == number))
}

struct Open<'a> {
    hosted: &'a Hosted,
    live: &'a Live,
    /// Another dialog lies over it.
    covered: bool,
}

/// The live review in `window`, on top or covered. A review a test hosts
/// itself has nothing live.
fn peek(s: &App, window: WindowId) -> Option<Open<'_>> {
    fn open(dialog: &Dialog, covered: bool) -> Option<Open<'_>> {
        let Dialog::RemovalReview(hosted) = dialog else {
            return None;
        };
        Some(Open {
            hosted,
            live: hosted.live.as_deref()?,
            covered,
        })
    }
    let state = s.windows.get(window);
    Shown::peek(&state.dialog)
        .iter()
        .find_map(|dialog| open(dialog, false))
        .or_else(|| {
            Shown::peek(&state.covered_dialogs)
                .iter()
                .find_map(|(dialog, _)| open(dialog, true))
        })
}

/// Runs `act` on the live review in `window`. The window is built again
/// only when what the review shows changed, which this returns.
fn act(s: &mut App, window: WindowId, act: impl FnOnce(&mut Hosted)) -> bool {
    let Some(covered) = peek(s, window).map(|open| open.covered) else {
        return false;
    };
    let mut changed = false;
    let run = |hosted: &mut Hosted| {
        let before = hosted.picture();
        act(hosted);
        changed = hosted.picture() != before;
        changed
    };
    fn live(dialog: &mut Dialog) -> Option<&mut Hosted> {
        match dialog {
            Dialog::RemovalReview(hosted) if hosted.live.is_some() => Some(&mut **hosted),
            _ => None,
        }
    }
    let state = s.windows.get_mut(window);
    if covered {
        Shown::apply(&mut state.covered_dialogs, |under| {
            under
                .iter_mut()
                .find_map(|(dialog, _)| live(dialog))
                .is_some_and(run)
        });
    } else {
        Shown::apply(&mut state.dialog, |top| {
            top.as_mut().and_then(live).is_some_and(run)
        });
    }
    changed
}

/// Passes the review in `window` the time, the connection, the projects
/// list and whether a dialog covers it, as they are now. A press that was
/// drawn before any of them ended the review then no longer counts.
/// Returns whether what the review shows changed.
pub(super) fn catch_up(s: &mut App, window: WindowId) -> bool {
    let Some(open) = peek(s, window) else {
        return false;
    };
    let gone = !open.live.gone && Link::current(s).as_ref() != Some(&open.live.link);
    let cover = (open.covered != open.live.covered).then_some(open.covered);
    let held = Shown::peek(&s.data.projects);
    let lists = held.lists;
    let list = (lists != open.live.lists)
        .then(|| held.registry.clone())
        .flatten();
    let now = app_time(s);
    act(s, window, |hosted| {
        if gone && let Some(live) = &mut hosted.live {
            live.gone = true;
            let computer = live.here.id.clone();
            hosted.update(|editor| {
                editor.link(editor::Link {
                    computer,
                    epoch: GONE,
                });
            });
        }
        if let (Some(list), Some(live)) = (&list, &mut hosted.live) {
            live.lists = lists;
            live.members.due |= live.plan.shared;
            hosted.update(|editor| editor.registry(list));
        }
        if let (Some(cover), Some(live)) = (cover, &mut hosted.live) {
            live.covered = cover;
            hosted.update(|editor| {
                if cover {
                    editor.cover();
                } else {
                    editor.uncover();
                }
            });
        }
        hosted.tick(now);
    })
}

/// Keeps every open review current and sends what it asked for. The time
/// and whether the window can be seen come from the window this poll runs
/// in. Returns whether anything a window shows changed.
pub(in crate::panes::projects) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    let mut changed = false;
    for window in reviews(s) {
        if window == here {
            let visible = tx.window_visible();
            changed |= act(s, window, |hosted| {
                if let Some(live) = &mut hosted.live
                    && live.visible != visible
                {
                    live.visible = visible;
                    hosted.update(|editor| editor.visible(visible));
                }
            });
        }
        changed |= catch_up(s, window);
        read_members(s, window);
        hand_over(s, window);
    }
    arm(s, here, tx);
    changed
}

/// Asks for one poll of this window when its review's next status read
/// falls due, and for none once nothing is due or the review is gone.
fn arm(s: &mut App, here: WindowId, tx: &mut Tx) {
    let next = peek(s, here).and_then(|open| open.hosted.next_read_ms());
    let armed = Shown::peek(&s.panes.projects)
        .removal_timers
        .contains(&here);
    match next {
        Some(at) => {
            let wait = at.saturating_sub(app_time(s)).max(1);
            tx.wake_after_key(WAKE, Duration::from_millis(wait));
            if !armed {
                Shown::quiet(&mut s.panes.projects)
                    .removal_timers
                    .insert(here);
            }
        }
        None if armed => {
            tx.cancel_wake(WAKE);
            Shown::quiet(&mut s.panes.projects)
                .removal_timers
                .remove(&here);
        }
        None => {}
    }
    let windows = s.windows.ids();
    let timers = &mut Shown::quiet(&mut s.panes.projects).removal_timers;
    if !timers.is_empty() {
        timers.retain(|window| windows.contains(window));
    }
}

/// Reads a shared project's members again after the projects list
/// changed. While the removal's answer is awaited the read waits too: what
/// it would find only matters once the outcome is known. Nothing is read
/// for a review that ended, or whose connection is gone.
fn read_members(s: &mut App, window: WindowId) {
    let Some(open) = peek(s, window) else {
        return;
    };
    let live = open.live;
    if !live.members.due || live.members.out.is_some() {
        return;
    }
    let wanted = !live.gone
        && match open.hosted.picture().shown {
            Drawn::Sending => return,
            Drawn::Reading | Drawn::Review { .. } | Drawn::Unknown { retry: Some(_), .. } => true,
            Drawn::Removed(_) => open.hosted.following(),
            Drawn::Unknown { retry: None, .. } | Drawn::Refused { .. } | Drawn::Stopped { .. } => {
                false
            }
        };
    let (opening, read) = (open.hosted.opening(), live.members.made + 1);
    let (link, plan) = (live.link.clone(), live.plan.clone());
    act(s, window, |hosted| {
        if let Some(live) = &mut hosted.live {
            live.members.due = false;
            if wanted {
                live.members.made = read;
                live.members.out = Some(read);
            }
        }
    });
    if wanted {
        source::members(s, &link, opening, read, &plan);
    }
}

/// Sends what the review in `window` asked for since the last time, each
/// request once. A removal in it was let through by the input gate during
/// the press this runs in, and holds back every other change of the
/// Projects place until it is answered.
pub(super) fn hand_over(s: &mut App, window: WindowId) {
    let Some(open) = peek(s, window) else {
        return;
    };
    let asked = mem::take(&mut *open.live.outbox.0.borrow_mut());
    if asked.is_empty() {
        return;
    }
    let opening = open.hosted.opening();
    let (link, computer) = (open.live.link.clone(), open.live.here.id.clone());
    for asked in asked {
        match asked {
            Asked::Read(read) => source::read(s, &link, opening, &computer, read),
            Asked::Write(write) => {
                s.panes.projects.sending = Some(Target::Removal(opening));
                source::remove(s, &link, opening, write);
            }
        }
    }
}

/// Takes one answer to the opening it belongs to, wherever that is now. An
/// answer to a closed review changes nothing but what the whole place
/// waited for.
pub(in crate::panes::projects) fn arrived(s: &mut App, event: Event) {
    match event {
        Event::ThisComputer(number, reply) => {
            starting(s, number, |start| {
                let node = reply.map_err(|_| ())?;
                start.here = Some(roster::this_computer(&node).map_err(|_| ())?);
                Ok(())
            });
        }
        Event::Members(number, 0, reply) => {
            starting(s, number, |start| {
                start.members = Some(reply.map_err(|_| ())?);
                Ok(())
            });
        }
        Event::Members(number, read, reply) => members_again(s, number, read, reply),
        Event::Read(number, ticket, reply) => {
            let Some(window) = window_of(s, number) else {
                return;
            };
            catch_up(s, window);
            let now = app_time(s);
            act(s, window, |hosted| {
                hosted.answer(ticket, reply, now);
            });
            hand_over(s, window);
        }
        Event::Removed(number, ticket, reply) => {
            if s.panes.projects.sending == Some(Target::Removal(number)) {
                s.panes.projects.sending = None;
            }
            Shown::quiet(&mut s.data.projects).refresh_due = true;
            let Some(window) = window_of(s, number) else {
                return;
            };
            // A connection replaced since the send makes the answer one
            // that is no longer taken.
            catch_up(s, window);
            let cannot_ask = matches!(&reply, Err(subc_client_rs::CallError::Module(refusal))
                if alfonso_core::wire::projects::cannot_ask(&refusal.code, refusal.detail.as_ref()));
            let prompt = s.data.operator_prompt_after_refusal(cannot_ask).cloned();
            if cannot_ask {
                s.wake_for_poll();
            }
            act(s, window, |hosted| {
                hosted.complete(ticket, reply, prompt);
            });
            hand_over(s, window);
        }
    }
}

/// Hands one of the first answers to the opening `number` while it still
/// reads. An answer that fails, or can't be read, leaves the computers to
/// review unknown, which ends the review.
fn starting(s: &mut App, number: u64, take: impl FnOnce(&mut Start) -> Result<(), ()>) {
    let Some((window, opened)) = owner(s, number) else {
        return;
    };
    if !matches!(opened.stage, Stage::Reading) || !opened.current(s, window) {
        return;
    }
    let Some(start) = start_mut(s, window, number) else {
        return;
    };
    match take(start) {
        Ok(()) => begin(s, window, number),
        Err(()) => stopped(s, window, number, Stop::Roster),
    }
}

/// The members as read again. A read that failed can't say they are the
/// ones reviewed, so it ends a review nothing was sent for, and Try removal
/// again. While the removal is on its way, the members are read once more
/// after its answer instead. It doesn't stop the reads that follow a
/// confirmed removal: no answer is no sign that a computer left.
fn members_again(s: &mut App, number: u64, read: u64, reply: Result<Vec<u8>, CallError>) {
    let Some(window) = window_of(s, number) else {
        return;
    };
    catch_up(s, window);
    let Some(open) = peek(s, window).filter(|open| open.live.members.out == Some(read)) else {
        return;
    };
    let live = open.live;
    let now = reply.ok().and_then(|bytes| {
        members_of(
            s,
            &live.plan,
            &live.here,
            Some(&bytes),
            &live.link,
            &live.named,
        )
        .ok()
    });
    act(s, window, |hosted| {
        let removed = hosted.following();
        let sending = matches!(hosted.picture().shown, Drawn::Sending);
        let Some(live) = &mut hosted.live else {
            return;
        };
        live.members.out = None;
        let unknown = editor::Roster {
            link: editor::Link {
                computer: live.here.id.clone(),
                epoch: live.link.epoch(),
            },
            members: Vec::new(),
        };
        match now {
            Some(roster) => hosted.update(|editor| editor.roster(roster)),
            None if removed => {}
            None if sending => live.members.due = true,
            None => hosted.update(|editor| editor.roster(unknown)),
        }
    });
    hand_over(s, window);
}
