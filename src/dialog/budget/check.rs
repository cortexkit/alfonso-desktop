//! Check an Alfonso: which media rules and spending limits are in force on
//! this computer for one Alfonso and, when one is picked, one project, as
//! `spend.limits.media_check` says. It shows the rules in force, never the
//! draft, and makes, reserves and changes nothing.
//!
//! The check is read once when the choice is complete (an Alfonso, and a
//! project or none), again when the choice changes, and on Check again or
//! Try again; nothing reads it on a timer. A choice naming an Alfonso or a
//! project this computer no longer lists reads nothing, and stays as the
//! person left it. Only the answer to this dialog's latest request is
//! taken, even while another dialog covers it: one for an earlier choice,
//! an earlier dialog or another window is dropped, even when the choice
//! has come back to what that request asked. A check stops being current
//! when the status reports a new revision, a reset it shows passes, the
//! accepted settings change generation, any window saves Budgets' draft,
//! or the connection changes: its amounts and decisions go, a request
//! still out is forgotten (its answer, read or failed, is dropped), and
//! Check again is offered.

use alfonso_core::panes::spending::media::RuleTarget;
use alfonso_core::panes::spending::media::check::{CheckView, view};
use alfonso_core::panes::spending::media::view::{self as names, name_of};
use alfonso_core::panes::spending::{self as rules, review as budget_words, settings as limits};
use alfonso_core::phrases::Sentences as _;
use alfonso_core::wire::spend_limits::{CheckParams, MediaCheck, RuleMode, Unread};
use rune::{El, Tx, col, el, row};

use super::super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, form_button};
use super::Opened;
use crate::icons;
use crate::panes::analytics::budget_media;
use crate::shown::Shown;
use crate::source::spending_reads::media_check::{self as source, Call};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size};
use crate::ui::scale::{
    BODY, BUDGETS_DIALOG, CONTROL_REGULAR, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12,
    S16, TEXT, TITLE,
};
use crate::ui::{avatar, icon, picker};

/// What window keeps of the Check an Alfonso dialog it shows.
pub struct Form {
    pub(crate) pane: u64,
    /// This dialog among every Check an Alfonso dialog, which its answers
    /// name.
    pub(crate) dialog: u64,
    pub(crate) agent: Option<String>,
    pub(crate) project: Option<String>,
    pub(crate) state: State,
}

/// Where the dialog's check is.
#[derive(Debug, PartialEq)]
pub(crate) enum State {
    /// No Alfonso is picked yet.
    Choose,
    /// The request out for the choice, and what it was made over.
    Waiting { request: u64, basis: Basis },
    Shown {
        check: Box<MediaCheck>,
        basis: Basis,
    },
    /// Why no check is shown, with Try again.
    Failed(String),
    /// The choice names an Alfonso or a project this computer no longer
    /// lists, by its neutral name: nothing is read until the choice
    /// changes, and the choice is never changed or dropped for the person.
    Unlisted(&'static str),
    /// The check shown or asked for is no longer current: Check again.
    Stale,
}

/// What a check was made over: when any of it changes, the check is no
/// longer current.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Basis {
    /// The status's revision, when it has been read.
    revision: Option<u64>,
    /// The accepted settings' generation, when they have been read.
    generation: Option<u64>,
    applied: u64,
    connection: u64,
}

impl Basis {
    pub(crate) fn now(s: &App) -> Self {
        Self {
            revision: match s.data.spending.read.as_ref() {
                Some(Ok(read)) => Some(read.status.revision),
                _ => None,
            },
            generation: s
                .data
                .settings
                .show_pairs
                .get(&limits::key())
                .map(|pair| pair.shown.base_generation),
            applied: s.data.media_check.applied(),
            connection: s.data.media_check.connection(),
        }
    }

    /// Whether a check made over `self` still holds over `now`. A status
    /// that hasn't answered since keeps it; one with another revision
    /// doesn't.
    fn holds(&self, now: &Self) -> bool {
        (now.revision.is_none() || now.revision == self.revision)
            && now.generation == self.generation
            && now.applied == self.applied
            && now.connection == self.connection
    }
}

/// The dialog's controls.
/// The avatar on the button that picks a Fonso.
const FACE: f32 = 18.;
pub(crate) const AGENT: &str = "budget-check-agent";
pub(crate) const PROJECT: &str = "budget-check-project";
pub(crate) const AGAIN: &str = "budget-check-again";
pub(crate) const DONE: &str = "budget-check-done";

/// The width of a choice's or a kind's name, beside it.
const LABEL_WIDTH: f32 = 100.;

fn words_in(value: impl Into<String>, style: rune::TextStyle, ink: rune::Color) -> El {
    rune::text(value.into()).font(style).color(ink)
}

/// The earliest reset an allowance in `check` reports: once it passes,
/// the check is no longer current.
fn first_reset(check: &MediaCheck) -> Option<i64> {
    let media = check.kinds.values().flat_map(|kind| &kind.limits);
    let media = media.filter_map(|limit| match &limit.mode {
        RuleMode::Limit(allowance) => allowance.resets_at_ms,
        RuleMode::Ask => None,
    });
    let ordinary = match &check.ordinary {
        alfonso_core::wire::spend_limits::Sent::Read(listed) => listed.items.as_slice(),
        _ => &[],
    };
    media
        .chain(
            ordinary
                .iter()
                .filter_map(|limit| limit.allowance.resets_at_ms),
        )
        .min()
}

/// The next reset a check open in any window shows, on top or under
/// another dialog, for Budgets' one wake at the next time its words change
/// with the clock.
pub(crate) fn next_reset(s: &App, now: i64) -> Option<i64> {
    s.windows
        .ids()
        .into_iter()
        .flat_map(|window| {
            dialogs(s, window).into_iter().filter_map(move |dialog| {
                match &held(s, window, dialog)?.state {
                    State::Shown { check, .. } => first_reset(check),
                    _ => None,
                }
            })
        })
        .filter(|&at| at > now)
        .min()
}

/// The Check an Alfonso dialog window `window` shows on top.
fn top(s: &App, window: WindowId) -> Option<&Form> {
    match &*s.windows.get(window).dialog {
        Some(Dialog::Budget(opened)) => match &**opened {
            Opened::Check(form) => Some(form),
            _ => None,
        },
        _ => None,
    }
}

fn form_mut(s: &mut App, window: WindowId, dialog: u64) -> Option<&mut Form> {
    match &mut *s.windows.get_mut(window).dialog {
        Some(Dialog::Budget(opened)) => match &mut **opened {
            Opened::Check(form) if form.dialog == dialog => Some(form),
            _ => None,
        },
        _ => None,
    }
}

fn check_of(dialog: &Dialog) -> Option<&Form> {
    match dialog {
        Dialog::Budget(opened) => match &**opened {
            Opened::Check(form) => Some(form),
            _ => None,
        },
        _ => None,
    }
}

/// The Check an Alfonso dialogs window `window` holds, on top or under
/// another dialog.
fn dialogs(s: &App, window: WindowId) -> Vec<u64> {
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(check_of)
        .map(|form| form.dialog)
        .collect()
}

/// The Check an Alfonso dialog `dialog` in window `window`, on top or under
/// another dialog: an answer reaches it either way, so one covered while it
/// waits never waits forever.
fn held(s: &App, window: WindowId, dialog: u64) -> Option<&Form> {
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(check_of)
        .find(|form| form.dialog == dialog)
}

fn held_mut(s: &mut App, window: WindowId, dialog: u64) -> Option<&mut Form> {
    if top(s, window).is_some_and(|form| form.dialog == dialog) {
        return form_mut(s, window, dialog);
    }
    s.windows
        .get_mut(window)
        .covered_dialogs
        .iter_mut()
        .find_map(|(covered, _)| match covered {
            Dialog::Budget(opened) => match &mut **opened {
                Opened::Check(form) if form.dialog == dialog => Some(&mut **form),
                _ => None,
            },
            _ => None,
        })
}

/// Check an Alfonso…: the dialog opens in this window with nothing picked,
/// while the status says this computer's Spending Tracker can check.
pub(crate) fn open(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).dialog.is_some() || budget_media::shown(s).section.check.is_err() {
        return;
    }
    let dialog = Shown::quiet(&mut s.data.media_check).next();
    s.open_dialog(
        window,
        Dialog::Budget(Box::new(Opened::Check(Box::new(Form {
            pane,
            dialog,
            agent: None,
            project: None,
            state: State::Choose,
        })))),
    );
}

/// The words for a check that couldn't be read, as Budgets says its
/// status couldn't be.
fn unread_words(unread: Unread) -> String {
    rules::Page::Unread(unread)
        .notice()
        .unwrap_or(rules::LIST_UNREAD)
        .to_owned()
}

/// Why the dialog's choice can't be checked now: its Alfonso, or its
/// project, is no longer one this computer lists. The reason is the name
/// shown for such a target ("Unavailable Alfonso", "Unavailable
/// project"), never another target's name. None while both are listed,
/// and while no Alfonso is picked.
fn unlisted(s: &App, form: &Form) -> Option<&'static str> {
    use alfonso_core::panes::spending::media::{UNKNOWN_ALFONSO, UNKNOWN_PROJECT};
    let agent = form.agent.as_deref()?;
    if !budget_media::alfonso_listed(s, agent) {
        return Some(UNKNOWN_ALFONSO);
    }
    form.project
        .as_deref()
        .filter(|id| !budget_media::project_listed(s, id))
        .map(|_| UNKNOWN_PROJECT)
}

/// What the dialog's state becomes as the lists it picks from change: a
/// read, check or failure for a choice no longer listed goes, keeping the
/// choice; once both are listed again Check again is offered, with no read
/// of its own. A change to the lists that leaves the choice listed changes
/// nothing.
fn relisted(state: &State, unlisted: Option<&'static str>) -> Option<State> {
    match (state, unlisted) {
        (State::Choose, _) => None,
        (State::Unlisted(_), None) => Some(State::Stale),
        (State::Unlisted(was), Some(now)) if *was == now => None,
        (_, Some(now)) => Some(State::Unlisted(now)),
        (_, None) => None,
    }
}

/// Reads the check for the dialog's choice, once: nothing while no
/// Alfonso is picked, and why not in place of a check this window can't
/// make now. Every earlier request is forgotten.
fn start(s: &mut App, window: WindowId, dialog: u64) {
    let Some(form) = top(s, window).filter(|form| form.dialog == dialog) else {
        return;
    };
    let Some(agent) = form.agent.clone() else {
        if let Some(form) = form_mut(s, window, dialog) {
            form.state = State::Choose;
        }
        return;
    };
    let project = form.project.clone();
    // A choice made from a menu drawn before the Alfonso or the project left
    // this computer's lists reads nothing; the choice stays as it is.
    if let Some(words) = unlisted(s, form) {
        if let Some(form) = form_mut(s, window, dialog) {
            form.state = State::Unlisted(words);
        }
        return;
    }
    let refused = if let Err(why) = budget_media::shown(s).section.check {
        Some(why.to_owned())
    } else if s.windows.get(window).gate.looks_only() {
        Some(budget_words::LOOK_ONLY.to_owned())
    } else if !source::can_send(s, window) {
        Some(alfonso_core::panes::model_dialog::DISCONNECTED.to_owned())
    } else {
        None
    };
    let asked = CheckParams::new(&agent, project.as_deref());
    let (Some(asked), None) = (asked, refused.clone()) else {
        if let Some(form) = form_mut(s, window, dialog) {
            form.state = State::Failed(refused.unwrap_or_else(|| rules::LIST_UNREAD.to_owned()));
        }
        return;
    };
    let request = Shown::quiet(&mut s.data.media_check).next();
    let basis = Basis::now(s);
    if let Some(form) = form_mut(s, window, dialog) {
        form.state = State::Waiting { request, basis };
    }
    source::send(
        s,
        Call {
            window,
            dialog,
            request,
            asked,
        },
    );
}

/// A choice changed in the dialog `dialog` on top in this window: the
/// check shown goes and the new choice is read once. Picking what is
/// already picked changes nothing.
fn choose(s: &mut App, dialog: u64, tx: &Tx, change: impl FnOnce(&mut Form) -> bool) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = form_mut(s, window, dialog) else {
        return;
    };
    if change(form) {
        start(s, window, dialog);
    }
}

fn open_agent(s: &mut App, dialog: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(current) = top(s, window).filter(|form| form.dialog == dialog) else {
        return;
    };
    let current = current.agent.clone();
    let people = budget_media::people(s);
    let roster = people.roster();
    let ids: Vec<String> = roster.agents.iter().map(|named| named.id.clone()).collect();
    let rows = ids
        .iter()
        .map(|id| {
            let name = name_of(&RuleTarget::Alfonso(id.clone()), &roster);
            picker::Row::fonso(id.clone(), name)
        })
        .collect();
    let picked = ids.iter().position(|id| current.as_deref() == Some(id));
    let opened = picker::Opened::new(AGENT, picker::FONSOS, rows, picked, move |s, at, tx| {
        let Some(id) = ids.get(at).cloned() else {
            return;
        };
        choose(s, dialog, tx, |form| {
            let changed = form.agent.as_deref() != Some(&id);
            form.agent = Some(id);
            changed
        });
    });
    picker::open(s, opened.align_start(), tx);
}

fn open_project(s: &mut App, dialog: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(current) = top(s, window).filter(|form| form.dialog == dialog) else {
        return;
    };
    let current = current.project.clone();
    let people = budget_media::people(s);
    let roster = people.roster();
    let mut choices: Vec<(Option<String>, String)> = vec![(None, names::NO_PROJECT.to_owned())];
    choices.extend(roster.projects.iter().map(|named| {
        let target = RuleTarget::Project(named.id.clone());
        (Some(named.id.clone()), name_of(&target, &roster))
    }));
    let checked = choices.iter().position(|(id, _)| *id == current);
    let items = choices
        .into_iter()
        .map(|(id, name)| {
            crate::menu::Item::action(name, move |s, tx| {
                choose(s, dialog, tx, |form| {
                    let changed = form.project != id;
                    form.project = id;
                    changed
                });
                tx.instant();
            })
        })
        .collect();
    crate::menu::Opened::new(PROJECT.into(), names::PROJECT, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// Check again, or Try again, in the dialog `dialog` on top in this
/// window: the choice is read once more.
fn again(s: &mut App, dialog: u64, tx: &Tx) {
    let window = s.windows.id_of(tx.window_key());
    if top(s, window).is_some_and(|form| {
        form.dialog == dialog && matches!(form.state, State::Stale | State::Failed(_))
    }) {
        start(s, window, dialog);
    }
}

/// At window `tx`'s poll: hands each answer to the dialog that waits for
/// exactly it, drops the others, and lets go of a check that is no longer
/// current. Answers for another window wait for that window's poll. Says
/// whether anything this window draws changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let mut changed = false;
    let checks = dialogs(s, window);
    // First the lists: a read for a choice that has just left them is
    // retired before its answer can be taken, even in this same poll.
    for &dialog in &checks {
        let next =
            held(s, window, dialog).and_then(|form| relisted(&form.state, unlisted(s, form)));
        if let Some(next) = next
            && let Some(form) = held_mut(s, window, dialog)
        {
            form.state = next;
            changed = true;
        }
    }
    if s.data.media_check.has_answers() {
        let answers = Shown::quiet(&mut s.data.media_check).take();
        let open = s.windows.ids();
        let mut later = Vec::new();
        for answer in answers {
            if answer.window != window {
                // Another window's answer waits for its poll; one for a
                // window that closed goes.
                if open.contains(&answer.window) {
                    later.push(answer);
                }
                continue;
            }
            // The dialog that waits for exactly this request, on top or
            // under another dialog, and what its request was made over.
            let basis = held(s, window, answer.dialog).and_then(|form| match form.state {
                State::Waiting { request, basis } if request == answer.request => Some(basis),
                _ => None,
            });
            let Some(basis) = basis else {
                continue;
            };
            // An answer, read or failed, made over what no longer holds
            // (another connection, a newer status or settings, a save)
            // belongs to that past: it is dropped, and Check again offered.
            let state = if !basis.holds(&Basis::now(s)) {
                State::Stale
            } else {
                match answer.reply {
                    Ok(check) => State::Shown {
                        check: Box::new(check),
                        basis,
                    },
                    Err(unread) => State::Failed(unread_words(unread)),
                }
            };
            if let Some(form) = held_mut(s, window, answer.dialog) {
                form.state = state;
                changed = true;
            }
        }
        if !later.is_empty() {
            Shown::quiet(&mut s.data.media_check).put_back(later);
        }
    }
    if checks.is_empty() {
        return changed;
    }
    let now = Basis::now(s);
    let clock = s.model.now;
    for dialog in checks {
        let stale = held(s, window, dialog).is_some_and(|form| match &form.state {
            State::Waiting { basis, .. } => !basis.holds(&now),
            State::Shown { check, basis } => {
                !basis.holds(&now) || first_reset(check).is_some_and(|at| at <= clock)
            }
            _ => false,
        });
        if stale && let Some(form) = held_mut(s, window, dialog) {
            form.state = State::Stale;
            changed = true;
        }
    }
    changed
}

/// A menu button's face and press, as the rule dialog draws them.
fn dropdown(
    s: &InWindow,
    key: &'static str,
    label: &str,
    lead: Option<El>,
    shown: Option<String>,
    open: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let p = &s.palette;
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(key));
    let words = shown.clone().unwrap_or_else(|| names::CHOOSE.to_owned());
    let face = row()
        .grow(1.)
        .min_w(0.)
        .h(CONTROL_REGULAR)
        .px(S10)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .children(lead.map(El::a11y_hidden))
        .child(
            words_in(
                words.clone(),
                BODY,
                if shown.is_some() { p.ink } else { p.ink_3 },
            )
            .grow(1.)
            .min_w(0.)
            .shrink()
            .truncate(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 13., p.ink_3).a11y_hidden());
    crate::menu::trigger(
        face.key(key)
            .role("button")
            .label(format!("{label}: {words}"))
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| open(s, tx)),
        menu_open,
    )
}

fn field(s: &App, label: &str, control: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(
            words_in(label, TEXT, s.palette.ink_2)
                .w(LABEL_WIDTH)
                .a11y_hidden(),
        )
        .child(control.grow(1.).min_w(0.))
}

/// The check as the dialog shows it: the shared allowances' captions, a
/// row for each kind with the rule that decides it and every other
/// allowance that also counts it, then the ordinary limits.
fn shown_check(s: &App, view: &CheckView) -> El {
    let p = &s.palette;
    let rows = view.rows.iter().map(|kind| {
        let decision = kind
            .decision
            .clone()
            .unwrap_or_else(|| "\u{2014}".to_owned());
        let spoken = std::iter::once(format!("{}: {decision}", kind.label))
            .chain(kind.also.iter().cloned())
            .collect::<Vec<_>>()
            .sentences();
        row()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .items_baseline()
            .role("text")
            .label(spoken)
            .child(
                words_in(kind.label, TEXT, p.ink_2)
                    .w(LABEL_WIDTH)
                    .a11y_hidden(),
            )
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(S2)
                    .a11y_hidden()
                    .child(words_in(decision, TITLE, p.ink).min_w(0.).wrap())
                    .children(
                        kind.also
                            .iter()
                            .map(|also| words_in(also, TEXT, p.ink_3).min_w(0.).wrap()),
                    ),
            )
    });
    let ordinary: Vec<String> = view
        .ordinary
        .iter()
        .map(|limit| match &limit.left {
            Some(left) => format!("{}: {left}", limit.label),
            None => limit.label.clone(),
        })
        .collect();
    col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .children(
            view.captions
                .iter()
                .map(|caption| words_in(caption, TEXT, p.ink_3).min_w(0.).wrap()),
        )
        .child(col().w_full().min_w(0.).gap(S8).children(rows))
        .children((!view.complete).then(|| {
            words_in(names::INCOMPLETE, TEXT, p.page_warning)
                .role("status")
                .label(names::INCOMPLETE)
                .min_w(0.)
                .wrap()
        }))
        .children((!ordinary.is_empty()).then(|| {
            el().w_full()
                .min_w(0.)
                .px(S12)
                .py(S10)
                .radius(RADIUS_CARD)
                .fill(p.sheet_2)
                .child(
                    col().w_full().min_w(0.).gap(S4).children(
                        ordinary
                            .into_iter()
                            .map(|line| words_in(line, TEXT, p.ink_2).min_w(0.).wrap()),
                    ),
                )
        }))
}

/// Check again, or Try again, as an outlined command in the dialog's body.
fn again_button(s: &App, dialog: u64, words: &'static str) -> El {
    row().w_full().child(
        action::button(&s.palette, words, Weight::Plain, Size::Form, true)
            .on_press(move |s: &mut App, tx: &mut Tx| again(s, dialog, tx))
            .press_on_return()
            .key(AGAIN)
            .label(words),
    )
}

pub(super) fn draw(s: &InWindow, form: &Form) -> Frame {
    let p = &s.palette;
    let dialog = form.dialog;
    let people = budget_media::people(s);
    let roster = people.roster();
    let agent = form
        .agent
        .as_ref()
        .map(|id| name_of(&RuleTarget::Alfonso(id.clone()), &roster));
    let face = form
        .agent
        .as_ref()
        .and_then(|id| s.agent(id))
        .map(|agent| avatar(s, agent, FACE));
    let project = match &form.project {
        Some(id) => name_of(&RuleTarget::Project(id.clone()), &roster),
        None => names::NO_PROJECT.to_owned(),
    };
    let mut body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .child(field(
            s,
            names::ALFONSO,
            picker::trigger(
                dropdown(s, AGENT, names::ALFONSO, face, agent, move |s, tx| {
                    open_agent(s, dialog, tx)
                }),
                picker::open_from(s, s.id(), AGENT),
            ),
        ))
        .child(field(
            s,
            names::PROJECT,
            dropdown(
                s,
                PROJECT,
                names::PROJECT,
                None,
                Some(project),
                move |s, tx| open_project(s, dialog, tx),
            ),
        ));
    body = match &form.state {
        State::Choose => body,
        State::Waiting { .. } => body.child(
            words_in(alfonso_core::panes::reader::READING, TEXT, p.ink_3)
                .role("status")
                .label(alfonso_core::panes::reader::READING),
        ),
        State::Failed(why) => body
            .child(
                words_in(why, TEXT, p.page_warning)
                    .role("status")
                    .label(why.clone())
                    .min_w(0.)
                    .wrap(),
            )
            .child(again_button(
                s,
                dialog,
                alfonso_core::panes::settings::preview::TRY_AGAIN,
            )),
        State::Stale => body.child(again_button(
            s,
            dialog,
            alfonso_core::panes::settings::preview::CHECK_AGAIN,
        )),
        // The picker already shows the neutral name; the line says it too,
        // so a screen reader hears why nothing is checked.
        State::Unlisted(words) => body.child(
            words_in(*words, TEXT, p.page_warning)
                .role("status")
                .label(*words)
                .min_w(0.)
                .wrap(),
        ),
        State::Shown { check, .. } => {
            let saved = budget_media::saved(s);
            body.child(shown_check(s, &view(check, saved.as_ref(), &roster)))
        }
    };
    let mut foot = Foot::new([]);
    let pane = form.pane;
    foot.actions.push(form_button(
        s,
        DONE,
        rules::DONE,
        Weight::Primary,
        move |s, tx| {
            let window = s.windows.id_of(tx.window_key());
            if top(s, window).is_some_and(|form| form.dialog == dialog) {
                crate::dialog::close(s, tx);
                crate::ui::focus_when_shown(tx, budget_media::check_key(pane));
            }
        },
    ));
    Frame {
        width: BUDGETS_DIALOG,
        label: names::CHECK_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, names::CHECK_TITLE),
        body,
        foot,
    }
}

#[cfg(test)]
tests_in! { analytics:
    #[path = "check_tests.rs"]
    mod tests;
}
