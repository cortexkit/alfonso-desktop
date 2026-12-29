//! A new hire's Computer row: which of the person's computers takes the
//! hire into this project, and the form reading and hiring over that
//! computer's own link.
//!
//! The rules and the words are core's (`panes::hire::computers`); this file
//! feeds them what the app holds of each computer. While a form with the row
//! is open, the poll keeps this computer's directory of computers and every
//! paired computer's list of projects ([`wants_computers`]). The form starts
//! on the computer the rules name, and goes to another only when the person
//! picks it. Each choice is a new opening, so an answer to a read of an
//! earlier one changes nothing.
//!
//! A lost connection keeps the form and what is written. Once the same
//! computer, by its pairing's fingerprint, is connected again, the form is
//! read from it anew.

use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::hire::Folders;
use alfonso_core::panes::hire::computers::{self as rules, At, Computers, Listed, Paired, Reach};
use alfonso_core::panes::projects::placement::{Computers as Known, Labels};
use alfonso_core::wire::Op;
use alfonso_core::wire::outbox;
use rune::Tx;

use super::{
    Dialog, Dispatch, Opened, Page, PairedReads, Selection, There, folders_now, heads_runner,
    held_opening_mut, opened,
};
use crate::source::project_computers::{Folders as Held, offer_now, reach_for};
use crate::source::reach::WritePlace;
use crate::state::{App, WindowId};

/// The Computer row's dropdown.
pub(crate) const COMPUTER: &str = "hire-computer";

/// Whether the form may show the row at all: a new hire into a project that
/// is already made. A proposal's form stays on the computer that filed it,
/// and what New Alfonso makes with the same press is made here. So is the
/// move of a project into a workspace: another computer may learn of it only
/// later, and could refuse a hire that reaches it first.
fn may_choose(opened: &Opened) -> bool {
    opened.changed.is_none()
        && opened.form.proposal().is_none()
        && opened.place.is_none()
        && opened.form.place.in_project()
}

fn forms(s: &App, window: WindowId) -> impl Iterator<Item = &Opened> {
    let window = s.windows.get(window);
    window
        .dialog
        .as_ref()
        .into_iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::Hire(opened) => Some(&**opened),
            _ => None,
        })
}

/// Whether an open form needs to know every paired computer's folders and
/// offers. One whose hire has started needs nothing more.
pub(crate) fn wants_computers(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        forms(s, window).any(|opened| {
            may_choose(opened)
                && opened.form.place.folders != Folders::Private
                && !matches!(&opened.page, Page::Making(making) if making.started().is_some())
        })
    })
}

/// How the paired computer `fingerprint` can be reached for a hire now.
fn reach(s: &App, fingerprint: &str) -> Reach {
    reach_for(&s.data, rules::NEEDED, fingerprint)
}

/// The computers for the hire of `opened`, by what the app holds now; none
/// where the form has no such row.
pub(super) fn computers(s: &App, opened: &Opened) -> Option<Computers> {
    if !may_choose(opened) {
        return None;
    }
    let project = opened.form.place.placement.project()?;
    if opened.there.as_ref().is_some_and(|there| there.fixed) {
        return Computers::of(project, &Folders::Unread, &[], false);
    }
    let here = folders_now(s, project, &Folders::Reading).unwrap_or(Folders::Reading);
    let held = &*s.data.project_computers;
    let entries = s.data.links.paired_entries();
    let finding = !entries.is_empty() && held.finding();
    let known = Known::new(held.this_computer(), entries);
    let labels = Labels::new(&known, s.data.computer_names(), held.directory());
    let paired: Vec<Paired<'_>> = known
        .candidates()
        .iter()
        .map(|candidate| Paired {
            fingerprint: candidate.fingerprint,
            name: labels
                .peer(candidate.machine)
                .unwrap_or_default()
                .to_owned(),
            reach: reach(s, candidate.fingerprint),
            listed: match held.folders(candidate.machine) {
                Held::Current(listing) | Held::Stale(listing) => Listed::Read(listing),
                Held::Unknown if held.awaited(candidate.machine) => Listed::Reading,
                Held::Unknown => Listed::Failed,
            },
            hinted: held
                .directory()
                .and_then(|directory| directory.projects.get(project))
                .into_iter()
                .flatten()
                .any(|row| {
                    row.computer.machine == candidate.machine
                        && (row.unkeyed || row.root_keys.iter().any(|key| !key.trim().is_empty()))
                }),
            approvable: offer_now(
                &s.data,
                candidate.fingerprint,
                Op::ProjectApproveRootConfirmed,
            ) == Offer::Shared,
        })
        .collect();
    Computers::of(project, &here, &paired, finding)
}

/// The computer the form is on.
pub(super) fn at(opened: &Opened) -> At {
    opened
        .there
        .as_ref()
        .map_or(At::Here, |there| At::There(there.fingerprint.clone()))
}

/// What the form's Computer row shows; none where it has none.
pub(super) fn row(s: &App, opened: &Opened) -> Option<rules::Row> {
    let there = opened.there.as_ref();
    let reach = match there {
        Some(there) if !there.lost => Reach::Ready,
        Some(there) => match reach(s, &there.fingerprint) {
            // Connected again; the form is about to be read anew.
            Reach::Ready => Reach::Checking,
            other => other,
        },
        None => Reach::Ready,
    };
    computers(s, opened)?.row(
        &at(opened),
        there.and_then(|there| there.name.as_deref()),
        reach,
        s.data.this_label(),
    )
}

/// Why no computer can take the hire, for a Starts in row that would say
/// only that this one has no folder.
pub(super) fn nowhere(s: &App, opened: &Opened) -> Option<(String, bool)> {
    if opened.there.is_some() {
        return None;
    }
    Some(computers(s, opened)?.nowhere())
}

/// Whether the form still waits to know which computer it starts on. It
/// reads nothing until then: what this computer offers is no use to a hire
/// on another.
pub(super) fn undecided(s: &App, opened: &Opened) -> bool {
    !opened.computer_set
        && opened.there.is_none()
        && computers(s, opened).is_some_and(|computers| computers.undecided())
}

/// The link the paired computer `fingerprint` is reached over now, while it
/// can take a hire.
pub(super) fn link(s: &App, fingerprint: &str) -> Option<WritePlace> {
    (reach(s, fingerprint) == Reach::Ready).then(|| WritePlace::Paired {
        fingerprint: fingerprint.to_owned(),
        number: s
            .data
            .computer_bindings
            .get(fingerprint)
            .expect("a reached computer has a link")
            .number,
    })
}

fn there(fingerprint: &str, name: &str, place: Option<WritePlace>) -> Box<There> {
    Box::new(There {
        fingerprint: fingerprint.to_owned(),
        name: Some(name.to_owned()),
        fixed: false,
        lost: place.is_none(),
        place: place.unwrap_or_else(|| WritePlace::Waiting(fingerprint.to_owned())),
        reads: PairedReads::due(None, None),
    })
}

fn set_there(
    held: &mut Opened,
    there: Box<There>,
    harness: Option<usize>,
    model: Option<Selection>,
) {
    held.form
        .go_there(there.name.as_deref(), harness.unwrap_or(0), model);
    held.form.begin_program(harness.is_some());
    held.dispatch = Some(Box::new(Dispatch::new((held.key)())));
    held.there = Some(there);
}

/// A shortcut from a successful Add names the computer directly. If it no
/// longer shares what Hire needs, keep the form there to say why rather than
/// falling back to this computer or a different copy of the project.
pub(super) fn start_there(s: &App, held: &mut Opened, fingerprint: &str, name: &str) {
    let name = s.data.computer_label(fingerprint).unwrap_or(name);
    held.computer_set = true;
    held.picked = true;
    let (harness, model) = heads_runner(s, held.form.place.head.as_ref());
    let mut there = there(fingerprint, name, link(s, fingerprint));
    there.fixed = true;
    set_there(held, there, harness, model);
    held.sync_preview();
}

/// Whether the computer a new hire goes to can be reached now over the very
/// link its form was read from. A proposal's own review answers this for it.
pub(super) fn current(s: &App, opened: &Opened) -> bool {
    opened.changed.is_some()
        || opened.there.as_ref().is_none_or(|there| {
            !there.lost && link(s, &there.fingerprint).as_ref() == Some(&there.place)
        })
}

/// Puts the form that opened as `opening` on the computer `to`, called
/// `name`, reading everything of it anew. What the person wrote stays.
fn put(s: &mut App, which: WindowId, opening: &str, to: &At, name: &str) -> bool {
    let Some(held) = super::held_opening(s, which, opening) else {
        return false;
    };
    let place = &held.form.place;
    let (harness, model) = match held.form.chosen_program() {
        Some(at) => (Some(at), None),
        None => heads_runner(s, place.head.as_ref()),
    };
    let there = match to {
        At::Here => None,
        At::There(fingerprint) => {
            let Some(place) = link(s, fingerprint) else {
                return false;
            };
            Some(there(fingerprint, name, Some(place)))
        }
    };
    let folders = place
        .placement
        .project()
        .and_then(|project| folders_now(s, project, &place.folders))
        .unwrap_or_else(|| place.folders.clone());
    let held = held_opening_mut(s, which, opening).expect("the form just read");
    held.opening = outbox::new_id();
    held.computer_set = true;
    held.picked = true;
    if let Some(there) = there {
        set_there(held, there, harness, model);
    } else {
        held.there = None;
        held.form.come_here(folders, harness.unwrap_or(0), model);
        held.form.begin_program(harness.is_some());
        held.dispatch = None;
        if let Some(flow) = &held.steps {
            flow.personas.fill(&mut held.form);
        }
    }
    held.sync_preview();
    true
}

/// The person picked the computer `to` in the row's menu.
fn pick(s: &mut App, opening: &str, to: &At, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(held) = super::editable(s, which)
        .filter(|held| held.opening() == opening && matches!(held.page, Page::Form))
    else {
        return;
    };
    if at(held) == *to {
        return;
    }
    let Some(name) = computers(s, held).and_then(|computers| {
        let choice = computers.choices().iter().find(|choice| choice.at == *to)?;
        Some(choice.name.clone())
    }) else {
        return;
    };
    if put(s, which, opening, to, &name) {
        s.wake_for_poll();
        tx.instant();
    }
}

/// The row's menu: every computer that can take the hire, the one chosen
/// checked, with this computer's own name quiet at its row's end.
pub(super) fn open_menu(s: &mut App, tx: &mut Tx) {
    let Some(held) = super::editable(s, tx.window_key())
        .filter(|held| matches!(held.page, Page::Form) && held.choosing.is_none())
    else {
        return;
    };
    let Some(computers) = computers(s, held) else {
        return;
    };
    let chosen = at(held);
    let checked = computers
        .choices()
        .iter()
        .position(|choice| choice.at == chosen);
    let ends = computers
        .choices()
        .iter()
        .position(|choice| choice.at == At::Here)
        .zip(s.data.this_label())
        .map(|(row, name)| (row, name.to_owned()));
    let items = computers
        .choices()
        .iter()
        .map(|choice| {
            let (opening, to) = (held.opening().to_owned(), choice.at.clone());
            crate::menu::Item::action(choice.name.clone(), move |s: &mut App, tx: &mut Tx| {
                pick(s, &opening, &to, tx);
            })
            .named(crate::ui::computer_spoken(s, &choice.name))
        })
        .collect();
    crate::menu::Opened::new(COMPUTER.into(), rules::COMPUTER, items)
        .checked(checked)
        .highlight_checked()
        .ends(ends.into_iter().collect())
        .align_start()
        .show(s, tx);
}

/// What a form's computer needs now.
enum Next {
    /// The form has no computer yet, and the rules name this one.
    Start(At, String),
    Lost,
    /// Connected again, over this link.
    Back(WritePlace),
}

fn next(s: &App, opened: &Opened) -> Option<Next> {
    if !may_choose(opened) {
        return None;
    }
    let Some(there) = &opened.there else {
        if opened.computer_set || matches!(opened.page, Page::Making(_)) {
            return None;
        }
        let computers = computers(s, opened)?;
        let first = computers.first()?;
        let name = computers
            .choices()
            .iter()
            .find(|choice| choice.at == *first)
            .map(|choice| choice.name.clone())?;
        return Some(Next::Start(first.clone(), name));
    };
    match link(s, &there.fingerprint) {
        None => (!there.lost).then_some(Next::Lost),
        Some(place) => (there.lost || place != there.place).then_some(Next::Back(place)),
    }
}

/// Keeps each form of the window on its computer: starts it on the first
/// that can take the hire, and follows that computer's connection. True
/// when a form changed.
pub(super) fn maintain(s: &mut App, which: WindowId) -> bool {
    let renamed = follow_names(s, which);
    let updates: Vec<(String, Next)> = forms(s, which)
        .filter_map(|opened| Some((opened.opening().to_owned(), next(s, opened)?)))
        .collect();
    let mut changed = false;
    for (opening, next) in updates {
        let Some(held) = held_opening_mut(s, which, &opening) else {
            continue;
        };
        match next {
            // The form opened on this computer already.
            Next::Start(At::Here, _) => held.computer_set = true,
            Next::Start(to, name) => changed |= put(s, which, &opening, &to, &name),
            Next::Lost => {
                super::cancel_check(held);
                if let Some(dispatch) = &mut held.dispatch {
                    dispatch.retry_note = None;
                }
                if let Some(there) = &mut held.there {
                    there.lost = true;
                    // The computer may answer a read sent before it went,
                    // but the form is read anew once it is back.
                    there.reads.pending.clear();
                }
                changed = true;
            }
            Next::Back(place) => {
                back(held, place);
                changed = true;
            }
        }
    }
    changed | renamed
}

/// Gives each form of the window the name its paired computer has now. True
/// when one changed.
fn follow_names(s: &mut App, which: WindowId) -> bool {
    let renamed: Vec<(String, String)> = forms(s, which)
        .filter_map(|opened| {
            let name = opened.listed_computer(s)?;
            let known = opened.computer_name()?;
            (known != name).then(|| (opened.opening().to_owned(), name.to_owned()))
        })
        .collect();
    for (opening, name) in &renamed {
        let Some(held) = held_opening_mut(s, which, opening) else {
            continue;
        };
        held.form.rename_paired_computer(name);
        if let Page::Making(making) = &mut held.page {
            making.rename_computer(name);
        }
        if let Some(there) = &mut held.there {
            there.name = Some(name.clone());
        }
    }
    !renamed.is_empty()
}

/// The form's computer is connected again. A hire already sent keeps its
/// request, its key and its opening, by which its answer comes back; only
/// the link a press on Try again would use is the new one.
fn back(held: &mut Opened, place: WritePlace) {
    super::cancel_check(held);
    let there = held.there.as_mut().expect("the form's computer");
    there.lost = false;
    there.place = place;
    if matches!(held.page, Page::Making(_)) {
        return;
    }
    there.reads = PairedReads::due(None, None);
    let name = there.name.clone();
    held.opening = outbox::new_id();
    held.form.read_there_again(name.as_deref());
    held.page = Page::Form;
    held.changed_material();
    held.sync_preview();
}

/// New Alfonso ends on the new Fonso's page. One hired on another computer
/// is shown once the fleet lists it here.
pub(super) fn show_hired(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    let Some(agent) = opened(s, which)
        .filter(|opened| opened.there.is_some() && opened.steps.is_some())
        .and_then(|opened| match &opened.page {
            Page::Making(making) => making.started(),
            _ => None,
        })
        .filter(|agent| s.data.fleet.agents.contains_key(*agent))
        .map(str::to_owned)
    else {
        return false;
    };
    s.close_dialog(which);
    tx.instant();
    s.show_alfonso(&agent, tx);
    true
}

/// For a picture: the paired computer `fingerprint`, called `name`, is
/// picked in the open form.
pub(super) fn pick_for_picture(s: &mut App, fingerprint: &str, name: &str) {
    let window = s.windows.first_id();
    let Some(opening) = opened(s, window).map(|opened| opened.opening().to_owned()) else {
        return;
    };
    let label = s
        .data
        .computer_label(fingerprint)
        .unwrap_or(name)
        .to_owned();
    put(s, window, &opening, &At::There(fingerprint.into()), &label);
}
