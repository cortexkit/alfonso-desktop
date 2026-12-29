//! The review of a new version (Save a new version of Reviewer?): what
//! changed in the instructions and the tool groups, and which Fonsos and
//! quick-session slots take the new version. Opening it reserves the edit
//! in the editor's core opening and sends nothing; Save new version sends
//! exactly that reservation, once, through the input gate.
//!
//! Create and Save copy have no review: their press in the editor sends
//! the save at once ([`send_now`]), through the same reservation and gate.

use alfonso_core::panes::persona_authoring::{NotReserved, OpeningToken, Reservation};
use alfonso_core::panes::persona_editor::Start;
use alfonso_core::panes::persona_editor::save::{self as rules, Asked, Stage};
use alfonso_core::panes::persona_template::preview::{Unknown, flat_draft};
use alfonso_core::wire::persona_authoring::Base;
use alfonso_core::wire::persona_authoring::private::{EditDraft, FlatDraft, UsedBy};
use rune::{El, TextStyle, Tx, col};

use super::{
    INSET, LINE, LINE_SIZE, Opened, View, blocked, button, cover, dialog_mut, dialog_of, editor_of,
    editor_title, fresh_key, key, source, words,
};
use crate::dialog::FootAction;
use crate::dialog::persona_editor::{ACTION_KEY, Opened as Editor, held_mut};
use crate::panes::catalog::personas::base_title;
use crate::source::persona_list::with_owner;
use crate::state::{App, InWindow, WindowId};
use crate::ui::SEMIBOLD;
use crate::ui::action::Weight;

/// The review's body: its least height (it grows for longer words), the room
/// above its first line and between its parts, and the widest its last
/// paragraph runs.
const BODY_HEIGHT: f32 = 257.;
const BODY_ABOVE: f32 = 18.;
const SUBJECT_SIZE: f32 = 15.;
const SUBJECT: TextStyle = TextStyle::new(SUBJECT_SIZE, SEMIBOLD).lh(20.);
const HEADING: TextStyle = TextStyle::new(LINE_SIZE, SEMIBOLD).lh(18.);
const SECTION_ABOVE: f32 = 19.;
const UNDER_HEADING: f32 = 4.;
const WHO_ABOVE: f32 = 23.;
const WHO_WIDTH: f32 = 430.;

/// Who the service says uses the persona the editor's opening edits, from
/// the list it holds: the row of the version edited.
fn used_by(editor: &Editor) -> Option<&UsedBy> {
    let slot = editor.opening.selection()?;
    editor
        .opening
        .list()?
        .rows()
        .iter()
        .find(|row| row.slot() == slot)?
        .used_by()
}

/// What a save can't go without, in words, when parts of the persona
/// aren't known.
fn unknown_words(unknown: &[Unknown]) -> &'static str {
    if unknown == [Unknown::Name] {
        rules::NO_NAME
    } else {
        rules::NOT_READ
    }
}

/// The editor's persona as a flat draft, or why it isn't known.
pub(super) fn flat(editor: &Editor) -> Result<FlatDraft, &'static str> {
    flat_draft(
        editor.draft(),
        &editor.lists,
        &editor.options,
        &editor.instructions.rules,
    )
    .map_err(|unknown| unknown_words(&unknown))
}

/// What opening the review found: the review, its reservation, and what it
/// shows of the editor.
enum Reviewed {
    Ready(rules::Review, Reservation, Option<super::Carried>),
    Unknown(&'static str),
    NotReserved(NotReserved),
}

/// Review changes…: covers the editor of opening `token` with the review
/// of saving what it holds as a new version. The editor's parts are given
/// to its core opening as the text to save, and the opening reserves that
/// edit; nothing is sent.
pub(crate) fn open_review(s: &mut App, window: WindowId, token: OpeningToken) {
    // A connection change the window has heard of but not yet followed
    // drops what the editor read before a review can rest on it.
    source::follow_connection(s);
    source::give_installed(s, window, token);
    if editor_of(s, window, token).is_some_and(|editor| editor.duplicate_name(s)) {
        return;
    }
    let Some(title) = editor_of(s, window, token).map(editor_title) else {
        return;
    };
    let computer = editor_of(s, window, token).and_then(|editor| editor.computer.clone());
    let base_title = editor_of(s, window, token)
        .and_then(|editor| match editor.draft().builds_on()? {
            Some(Base::Catalog(name)) => base_title(s, name),
            Some(Base::Builtin) | None => None,
        })
        .map(str::to_owned);
    let reviewed = with_owner(s, |s, owner| {
        let editor = held_mut(s, window, token)?;
        let draft = match flat(editor) {
            Ok(draft) => draft,
            Err(said) => return Some(Reviewed::Unknown(said)),
        };
        let taken_base = editor.draft().taken_base().cloned();
        editor.opening.edit(|text| {
            text.base_version = taken_base;
            text.capabilities = draft.capabilities.clone();
            text.flows = draft.flows.clone();
            text.options = draft.options.clone();
            text.prompt = draft.prompt.clone();
            text.skills = draft.skills.clone();
            text.summary = draft.summary.clone();
            text.title = draft.title.clone();
        });
        Some(match editor.opening.reserve_edit(owner, fresh_key()) {
            Ok(reservation) => {
                let replaces = editor.opening.may_edit(owner).ok()?.replaces();
                let opening = &editor.opening;
                let (Some(before), Some(after)) = (opening.loaded(), opening.text()) else {
                    return None;
                };
                let review = rules::review(
                    before,
                    after,
                    &editor.inputs.names,
                    used_by(editor),
                    replaces,
                    base_title.as_deref(),
                );
                Reviewed::Ready(review, reservation, super::carried_by(editor))
            }
            Err(reason) => Reviewed::NotReserved(reason),
        })
    });
    let (view, carried) = match reviewed {
        Some(Reviewed::Ready(review, reservation, carried)) => (
            View::Review {
                review,
                reservation: Some(reservation),
                problem: None,
            },
            carried,
        ),
        Some(Reviewed::Unknown(said)) => (
            View::Blocked {
                asked: Asked::NewVersion,
                said: said.into(),
                check: None,
            },
            None,
        ),
        Some(Reviewed::NotReserved(reason)) => (
            blocked(s, Asked::NewVersion, &reason, &title, computer.as_deref()),
            None,
        ),
        None => return,
    };
    let serial = cover(s, window, token, view);
    if let Some(opened) = dialog_mut(s, window, serial) {
        opened.carried = carried;
    }
}

/// What a copy has now, once its source was read. Before that, the copy is
/// the source as it is.
fn changed(editor: &Editor) -> Option<EditDraft> {
    let source = source::source_of(editor)?;
    let draft = flat(editor).ok()?;
    let title = draft.title.trim();
    Some(EditDraft {
        capabilities: draft.capabilities,
        extends: draft.extends,
        base_version: None,
        flows: draft.flows,
        options: draft.options,
        prompt: draft.prompt,
        skills: draft.skills,
        summary: draft.summary,
        title: if title.is_empty() {
            source.title().to_owned()
        } else {
            title.to_owned()
        },
    })
}

/// Create or Save copy in the editor of opening `token`: reserves the save
/// of what the editor holds, passes the gate with exactly that write, and
/// sends it once. Whatever stops it sends nothing and says why.
pub(super) fn send_now(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    asked: Asked,
    tx: &mut Tx,
) {
    source::follow_connection(s);
    source::give_installed(s, window, token);
    let Some(editor) = editor_of(s, window, token) else {
        return;
    };
    if editor.duplicate_name(s) {
        return;
    }
    let (title, computer_name) = (editor_title(editor), editor.computer.clone());
    let computer = editor.entry.computer.clone();
    if !source::can_send(s, &computer) {
        let said = rules::NOT_CONNECTED.into();
        let check = None;
        cover(s, window, token, View::Blocked { asked, said, check });
        return;
    }
    let reserved = with_owner(s, |s, owner| {
        let editor = held_mut(s, window, token)?;
        let key = fresh_key();
        let reserved = match (&editor.entry.start.clone(), asked) {
            (Start::New, _) => match flat(editor) {
                Ok(mut draft) => {
                    let Some(slug) = editor.save_slug() else {
                        return Some(Err(Err(rules::NO_NAME)));
                    };
                    draft.slug = slug;
                    draft.title = draft.title.trim().to_owned();
                    editor.opening.reserve_create(owner, draft, key)
                }
                Err(said) => return Some(Err(Err(said))),
            },
            (Start::ForkCatalog { release, .. }, _) => {
                let Some(slug) = editor.save_slug() else {
                    return Some(Err(Err(rules::NO_NAME)));
                };
                let retitle = editor.draft().retitled().map(str::to_owned);
                let changed = changed(editor);
                editor.opening.reserve_catalog_fork(
                    owner,
                    slug,
                    release.name.clone(),
                    release.version.clone(),
                    retitle,
                    changed,
                    key,
                )
            }
            (Start::ForkPrivate { slot, .. }, _) => {
                let Some(slug) = editor.save_slug() else {
                    return Some(Err(Err(rules::NO_NAME)));
                };
                let retitle = editor.draft().retitled().map(str::to_owned);
                let changed = changed(editor);
                editor.opening.reserve_private_fork(
                    owner,
                    slug,
                    slot.clone(),
                    retitle,
                    changed,
                    key,
                )
            }
            (Start::Edit { .. }, _) => return None,
        };
        Some(match reserved {
            Ok(reservation) => {
                let write = editor.opening.reserved(&reservation).cloned()?;
                Ok((reservation, write))
            }
            Err(reason) => Err(Ok(reason)),
        })
    });
    let (reservation, write) = match reserved {
        None => return,
        Some(Ok(held)) => held,
        Some(Err(why)) => {
            let view = match why {
                Ok(reason) => blocked(s, asked, &reason, &title, computer_name.as_deref()),
                Err(said) => View::Blocked {
                    asked,
                    said: said.into(),
                    check: None,
                },
            };
            cover(s, window, token, view);
            return;
        }
    };
    // What the write carries, which the editor must still hold when its
    // receipt closes the editor.
    let carried = editor_of(s, window, token).and_then(super::carried_by);
    let operation = rules::operation(&computer, &write);
    if !s.allows(ACTION_KEY, &operation, tx) {
        if let Some(editor) = held_mut(s, window, token) {
            editor.opening.cancel(&reservation);
        }
        return;
    }
    let released = with_owner(s, |s, owner| {
        held_mut(s, window, token).map(|editor| editor.opening.release(owner, &reservation))
    });
    match released {
        Some(Ok(dispatch)) => {
            let stage = Stage::Sent(dispatch.ticket().clone());
            let view = View::Write {
                asked,
                persona: title,
                stage,
                earlier: false,
            };
            let serial = cover(s, window, token, view);
            if let Some(opened) = dialog_mut(s, window, serial) {
                opened.carried = carried;
            }
            source::send_write(s, window, serial, dispatch);
        }
        Some(Err(reason)) => {
            let view = blocked(s, asked, &reason, &title, computer_name.as_deref());
            cover(s, window, token, view);
        }
        None => {}
    }
}

/// Save new version: sends the edit review `serial` reserved, once,
/// through the input gate. A press on a review that was replaced, or whose
/// reservation is spent or no longer holds, sends nothing, and leaves the
/// gate's authorization unused: everything the review rests on is checked
/// before the press passes the gate.
fn save(s: &mut App, window: WindowId, serial: u64, tx: &mut Tx) {
    // A connection change the window has heard of but not yet followed
    // retires the review's reservation first.
    source::follow_connection(s);
    let Some(opened) = dialog_of(s, window, serial) else {
        return;
    };
    let View::Review {
        reservation: Some(reservation),
        ..
    } = &opened.view
    else {
        return;
    };
    let (reservation, token) = (reservation.clone(), opened.token);
    let (title, computer_name) = (opened.title.clone(), opened.computer.clone());
    let carried = opened.carried.clone();
    // What is installed now: a selection newer than the review's makes the
    // reviewed write another one, which the check below finds.
    source::give_installed(s, window, token);
    let say = |s: &mut App, said: String| {
        if let Some(opened) = dialog_mut(s, window, serial)
            && let View::Review { problem, .. } = &mut opened.view
        {
            *problem = Some(said);
        }
    };
    let changed = rules::not_sent(&NotReserved::Changed, &title, computer_name.as_deref());
    let Some(editor) = editor_of(s, window, token) else {
        return;
    };
    let computer = editor.entry.computer.clone();
    // The editor must still hold exactly what the review shows. Text that
    // reached it since retires the review for good, so the person reviews
    // it again.
    if !super::still_carries(editor, carried.as_ref()) {
        if let Some(editor) = held_mut(s, window, token) {
            editor.opening.cancel(&reservation);
        }
        say(s, changed);
        return;
    }
    let held = {
        let owner = &crate::shown::Shown::peek(&s.data.persona_list).owner;
        editor.opening.holds(owner, &reservation).cloned()
    };
    let write = match held {
        Ok(write) => write,
        Err(NotReserved::Retired) => {
            say(s, changed);
            return;
        }
        // Releasing it would send nothing, for the same reason: the step
        // says so as it would have once released.
        Err(reason) => {
            if let Some(editor) = held_mut(s, window, token) {
                editor.opening.cancel(&reservation);
            }
            let view = super::blocked(
                s,
                Asked::NewVersion,
                &reason,
                &title,
                computer_name.as_deref(),
            );
            if let Some(opened) = dialog_mut(s, window, serial) {
                opened.view = view;
            }
            return;
        }
    };
    if !source::can_send(s, &computer) {
        say(s, rules::NOT_CONNECTED.into());
        return;
    }
    let operation = rules::operation(&computer, &write);
    if !s.allows(&key(serial, "save"), &operation, tx) {
        return;
    }
    let released = with_owner(s, |s, owner| {
        held_mut(s, window, token).map(|editor| editor.opening.release(owner, &reservation))
    });
    let Some(released) = released else {
        return;
    };
    let view = match &released {
        Ok(dispatch) => View::Write {
            asked: Asked::NewVersion,
            persona: title.clone(),
            stage: Stage::Sent(dispatch.ticket().clone()),
            earlier: false,
        },
        Err(reason) => super::blocked(
            s,
            Asked::NewVersion,
            reason,
            &title,
            computer_name.as_deref(),
        ),
    };
    if let Some(opened) = dialog_mut(s, window, serial) {
        opened.view = view;
    }
    if let Ok(dispatch) = released {
        source::send_write(s, window, serial, dispatch);
    }
}

#[cfg(test)]
pub(crate) fn save_as_drawn(s: &mut App, window: WindowId, serial: u64, tx: &mut Tx) {
    save(s, window, serial, tx);
}

/// Cancel: lets go of the review's reservation, unsent, and closes it.
fn cancel(s: &mut App, window: WindowId, serial: u64, tx: &mut Tx) {
    let Some(opened) = dialog_of(s, window, serial) else {
        return;
    };
    let token = opened.token;
    if let View::Review {
        reservation: Some(reservation),
        ..
    } = &opened.view
    {
        let reservation = reservation.clone();
        if let Some(editor) = held_mut(s, window, token) {
            editor.opening.cancel(&reservation);
        }
    }
    crate::dialog::close(s, tx);
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let (window, serial) = (s.id(), opened.serial);
    let View::Review {
        review,
        reservation,
        problem,
    } = &opened.view
    else {
        return (col(), Vec::new());
    };
    let sections = review.sections.iter().map(|section| {
        col()
            .w_full()
            .min_w(0.)
            .pt(SECTION_ABOVE)
            .gap(UNDER_HEADING)
            .child(words(section.heading, HEADING, p.ink))
            .child(words(section.words.clone(), LINE, p.ink).shrink().wrap())
    });
    let body = col()
        .key(key(serial, "review"))
        .w_full()
        .min_w(0.)
        .min_h(BODY_HEIGHT)
        .px(INSET)
        .pt(BODY_ABOVE)
        .child(
            words(
                rules::subject(&opened.title, opened.computer.as_deref()),
                SUBJECT,
                p.ink,
            )
            .wrap_anywhere(),
        )
        .children(sections)
        .children(review.sections.is_empty().then(|| {
            col()
                .pt(SECTION_ABOVE)
                .child(words(rules::NOTHING_CHANGED, LINE, p.ink).shrink().wrap())
        }))
        .child(
            col().pt(WHO_ABOVE).w_full().min_w(0.).child(
                words(review.who.clone(), LINE, p.ink)
                    .max_w(WHO_WIDTH)
                    .shrink()
                    .wrap(),
            ),
        )
        .children(problem.as_ref().map(|problem| {
            col().pt(SECTION_ABOVE).w_full().min_w(0.).child(
                words(problem.clone(), LINE, p.danger)
                    .role("alert")
                    .shrink()
                    .wrap(),
            )
        }));
    let actions = vec![
        button(
            s,
            serial,
            "cancel",
            rules::CANCEL,
            Weight::Plain,
            true,
            move |s: &mut App, tx: &mut Tx| cancel(s, window, serial, tx),
        ),
        button(
            s,
            serial,
            "save",
            rules::SAVE_NEW_VERSION,
            Weight::Primary,
            reservation.is_some(),
            move |s: &mut App, tx: &mut Tx| save(s, window, serial, tx),
        ),
    ];
    (body, actions)
}

// --- Sample state ---

/// The review over Reviewer's editor: the list and the read of Reviewer's
/// version 1 stand in for the service's answers, and the editor adds a sentence
/// and the Ask questions tool to what was read. Nothing is sent.
pub(crate) fn changes_scene(s: &mut App) {
    let window = s.windows.first_id();
    let token = match s.windows.get(window).dialog.as_ref() {
        Some(crate::dialog::Dialog::PersonaEditor(editor)) => editor.token(),
        _ => return,
    };
    source::land_scene_reads(s, window, token);
    if let Some(editor) = held_mut(s, window, token) {
        let edited = format!(
            "{}\n{}",
            crate::dialog::persona_instructions::REVIEWER_PROMPT,
            source::ADDED_SENTENCE
        );
        editor.instructions.type_for_scene(&edited, 0..0);
    }
    open_review(s, window, token);
}
