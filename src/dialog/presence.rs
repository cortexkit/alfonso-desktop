//! "Confirm it's you": a paired computer asks this computer to confirm the
//! person is here, for something they did on it from here. The phone app's
//! sheet, as a dialog of the window the person is in, with "this computer"
//! where the phone says "this phone". Its words are core's
//! (`panes::approval_key`).

use alfonso_core::computer_labels::Called;
use std::{cell::RefCell, rc::Weak};

use alfonso_core::approval_registration::Ticket;
use alfonso_core::gate::Operation;
use alfonso_core::panes::approval_key::{self as words, Facts};
use alfonso_core::presence_approval::Availability;
use rune::{Color, El, Key, KeyEvent, Mods, TextStyle, Tx, col, row};

use super::{
    Dialog, Foot, Frame, Ground, Head, Hint, Weight, foot_action, foot_action_with_icon, head_tile,
};
use crate::icons;
use crate::source::approval_key::owner::{self, Chain, Seat, Surface};
use crate::source::approval_key::presence_ui::{self, Phase};
use crate::source::approval_key::presses;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Painted;
use crate::ui::scale::{BODY, CODE_SMALL, RADIUS_CARD, S2, S4, S6, S10, S12, S16, TEXT};
use crate::ui::{MEDIUM, SEMIBOLD, icon};

pub(crate) const APPROVE: &str = "presence-approve";
pub(crate) const DECLINE: &str = "presence-decline";
const CANCEL: &str = "presence-cancel";
const DETAILS: &str = "presence-details";

/// Which request the dialog shows: its computer and request id.
pub struct Opened {
    pub(crate) key: (String, String),
    primary: RefCell<PrimaryButton>,
    /// A full review shown in place of the short request: every change it
    /// makes, drawn by `presence_review`.
    pub(super) review: Option<Box<super::presence_review::Opened>>,
}

#[derive(Default)]
struct PrimaryButton {
    last: Weak<Painted<Choice>>,
    revision: u64,
}

/// Opens the dialog for request `key` in the window `by` names, above
/// whatever is open there, since it follows a press the person just made.
/// One window at most holds it: opened from another window by the
/// person's press it is brought forward or moved, and offered by itself
/// it stays where it is.
pub(crate) fn open(s: &mut App, by: super::one_holder::By<'_>, key: (String, String)) {
    use super::one_holder::{Handed, Held};
    let held = Held::Presence(key.0.clone(), key.1.clone());
    let (here, dialog) = match s.hand_over(&held, by) {
        Handed::Here(here) => (here, dialog_for(key)),
        Handed::Moved(here, dialog) => (here, dialog),
        Handed::There(_) => return,
    };
    if s.windows.get(here).dialog.is_some() {
        s.cover_with_reader(here, dialog, None);
    } else {
        s.open_dialog(here, dialog);
    }
}

/// The dialog for request `key`, before it is put in a window.
pub(super) fn dialog_for(key: (String, String)) -> Dialog {
    Dialog::Presence(Box::new(Opened {
        key,
        primary: RefCell::default(),
        review: None,
    }))
}

/// Whether a dialog shows a request that has gone: no longer held (its
/// ended words were shown for ten seconds, or it was answered), or dropped
/// because this computer no longer answers for its computer.
fn shows_gone(s: &App, dialog: &Dialog) -> bool {
    // A full review ends by its own source, not by the short requests here.
    if let Dialog::Presence(opened) = dialog
        && opened.review.is_some()
    {
        return presence_ui::review_gate::gone(s, &opened.key);
    }
    matches!(dialog, Dialog::Presence(opened) if s.data.approval_keys.requests.get(&opened.key)
        .is_none_or(|held| held.phase == Phase::Dropped))
}

/// Closes every window's dialog whose request has gone, on top or under
/// another dialog, so none is left to come back asking.
pub(crate) fn close_gone(s: &mut App) {
    for window in s.windows.ids() {
        let covered = s
            .windows
            .get(window)
            .covered_dialogs
            .iter()
            .any(|(under, _)| shows_gone(s, under));
        if covered {
            let gone: Vec<bool> = s
                .windows
                .get(window)
                .covered_dialogs
                .iter()
                .map(|(under, _)| shows_gone(s, under))
                .collect();
            let mut gone = gone.into_iter();
            s.windows
                .get_mut(window)
                .covered_dialogs
                .retain(|_| !gone.next().unwrap_or(false));
        }
        let on_top = s
            .windows
            .get(window)
            .dialog
            .as_ref()
            .is_some_and(|dialog| shows_gone(s, dialog));
        if on_top {
            s.close_dialog(window);
        }
    }
}

/// The fingerprint glyph, under the name this Lucide release gives it.
pub(crate) fn fingerprint() -> &'static rune::Icon {
    let new = icons::module_icon(Some("fingerprint-pattern"));
    if new.name == "fingerprint-pattern" {
        new
    } else {
        icons::module_icon(Some("fingerprint"))
    }
}

pub(super) fn line(words: impl Into<String>, style: TextStyle, ink: Color) -> El {
    rune::text(words.into())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

/// What the dialog's main button does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Primary {
    Approve,
    /// Set up approvals, or Confirm the typed confirmation Connected
    /// Devices asked for; both go through set-up's one press.
    SetUp,
}

/// Set up, Confirm and Approve share one button so keyboard focus stays
/// put. Changing the action needs a new press; a countdown tick does not.
#[derive(PartialEq)]
struct Choice {
    kind: Primary,
    label: String,
    computer: String,
    attempt: Option<Ticket>,
    operation: Operation,
}

impl Shown {
    fn choice(&self, s: &App, key: &(String, String)) -> Option<Choice> {
        let (label, action, true) = self.primary.as_ref()? else {
            return None;
        };
        let operation = match action {
            Primary::Approve => presence_ui::approve_operation(s, key)?,
            Primary::SetUp => s
                .data
                .approval_keys
                .registration
                .prepare_setup(&key.0)?
                .operation(),
        };
        Some(Choice {
            kind: *action,
            label: label.clone(),
            computer: self.other.clone(),
            attempt: self.cancel.clone(),
            operation,
        })
    }
}

/// What the dialog shows for its request now. Every button's state comes
/// from here, at draw and again at the press, so a press does only what
/// the dialog shows as live.
struct Shown {
    shared: bool,
    live: bool,
    not_counted: bool,
    other: String,
    asked_by: String,
    summary: String,
    /// The countdown, or the reason it can no longer be answered.
    when: String,
    /// Why the last press or set-up didn't go through.
    refusal: Option<words::Refusal>,
    /// Where things stand: set-up's progress, the typed confirmation's own
    /// words, a closed watch, or an answer whose result never came.
    status: Option<String>,
    details_open: bool,
    /// The main button's words, what it does, and whether it is live. It is
    /// drawn but off while it can't act, and absent only while set-up has
    /// no button to offer (its state is being checked).
    primary: Option<(String, Primary, bool)>,
    decline: (&'static str, bool),
    /// Cancel beside a typed confirmation's Confirm: the attempt it is drawn
    /// for, which this dialog's own set-up started.
    cancel: Option<Ticket>,
    glyph: bool,
}

fn shown(s: &App, which: WindowId, key: &(String, String)) -> Option<Shown> {
    use alfonso_core::panes::approval_key::{CardStage, Line};
    let keys = &s.data.approval_keys;
    let _ = keys.seen();
    let held = keys.requests.get(key)?;
    let local_now = *keys.cells.clock;
    let approvals = &*s.data.approvals;
    let now = approvals.clock_on(Some(&key.0)).their_time(local_now);
    use alfonso_core::visible_text::confirmation;
    let other = confirmation(&s.data.confirmation_name(&key.0, &held.request));
    let here = confirmation(&local_name(s));
    let view = keys.view(&key.0);
    let facts = view.facts(&other, &here, keys.system);
    let check = Facts::check(&facts);
    let row = keys
        .presence
        .rows(&keys.registration, |computer| {
            approvals
                .clock_on(Some(computer))
                .their_time(local_now)
                .max(0) as u64
        })
        .find(|row| row.computer == key.0 && row.request.request_id == key.1);
    let availability = row.as_ref().map(|row| row.availability);
    let ended = match held.phase {
        Phase::Ended { words, .. } => Some(words.to_owned()),
        Phase::NotCounted(failure) => Some(failure.words(&other)),
        _ if now.max(0) as u64 >= held.request.expires_at_ms
            || availability == Some(Availability::Expired) =>
        {
            Some(words::EXPIRED.into())
        }
        _ => None,
    };
    let live = ended.is_none() && held.phase != Phase::Dropped;
    let approving = matches!(
        held.phase,
        Phase::Checking { .. } | Phase::Sending { decline: false }
    ) || (availability == Some(Availability::Reserved)
        && !matches!(held.phase, Phase::Sending { decline: true }));
    let declining = matches!(held.phase, Phase::Sending { decline: true });
    let busy = approving || declining;
    let mut refusal = held.refusal.clone().or_else(|| {
        row.as_ref()
            .and_then(|row| row.refusal)
            .map(|refusal| words::answer_refusal(&other, refusal))
    });
    let mut status = None;
    let mut cancel = None;
    // With no row in the rules (a request that just ended, or a picture),
    // this computer's state for the computer says whether it is set up.
    let missing = match availability {
        Some(availability) => matches!(
            availability,
            Availability::SetupRequired | Availability::WrongFacts
        ),
        None => !facts.set_up(),
    };
    let mut primary = Some((
        if approving {
            words::APPROVING.to_owned()
        } else {
            words::VERIFY_TO_APPROVE.to_owned()
        },
        Primary::Approve,
        live && !busy && availability == Some(Availability::Answerable),
    ));
    match availability {
        Some(Availability::WatchClosed) if live => status = Some(words::watch_closed(&other)),
        Some(Availability::OutcomeUnknown) if live => {
            status = Some(words::outcome_unknown(&other, keys.watch_open(&key.0)));
        }
        Some(Availability::BadStatement) if live => status = Some(words::BAD_STATEMENT.into()),
        _ => {}
    }
    if missing && live {
        // This computer's set-up for that computer, as the Computers row
        // and the card show it: its progress, its refusal, or the words a
        // typed confirmation confirms, beside the one set-up button. One that
        // another surface started is finished there: this dialog says where,
        // with nothing to press for it.
        let stage = match (
            owner::dialog_observer(s, which, key),
            CardStage::of(&facts, false),
        ) {
            (Some(observer), _) => CardStage::Observer(observer),
            (None, CardStage::Ready | CardStage::Waiting) => CardStage::NotSetUp,
            (None, stage) => stage,
        };
        let face = words::card(&facts, stage, true);
        match face.notice {
            Some((words, Line::Refusal)) => {
                refusal = Some(words::Refusal {
                    words,
                    code: None,
                    waits: false,
                });
            }
            Some((words, Line::Guidance | Line::Summary | Line::Observer)) => status = Some(words),
            None => {}
        }
        if stage == CardStage::Typed {
            cancel = owner::owned_setup(s, which, &key.0, &Surface::Dialog(key.clone()));
        }
        primary = face.button.map(|label| {
            let ready = matches!(stage, CardStage::NotSetUp | CardStage::Typed);
            (label, Primary::SetUp, ready && !busy)
        });
    }
    // The audience doesn't change when a request expires or is withdrawn.
    let shared = held.request.broadcast_name().is_some();
    let not_counted = matches!(held.phase, Phase::NotCounted(_));
    Some(Shown {
        shared,
        live,
        not_counted,
        asked_by: confirmation(&held.request.asked_by),
        summary: confirmation(&held.request.summary),
        when: ended.unwrap_or_else(|| {
            if shared {
                words::time_left(held.request.expires_at_ms, now)
            } else {
                words::expires_in(held.request.expires_at_ms, now)
            }
        }),
        refusal,
        status,
        details_open: held.details_open,
        decline: (
            if declining {
                words::DECLINING
            } else {
                words::DECLINE
            },
            live && !busy
                && matches!(
                    availability,
                    Some(Availability::Answerable | Availability::BadStatement)
                ),
        ),
        glyph: !missing && !check.password_only,
        primary: if not_counted { None } else { primary },
        cancel,
        other,
    })
}

/// What this computer is called, or "this computer" while it has no name.
pub(crate) fn local_name(s: &App) -> String {
    let here = s.data.computer_names().here();
    here.map_or("this computer", Called::label).to_owned()
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    if let Some(review) = &opened.review {
        return super::presence_review::draw(s, review);
    }
    let p = &s.palette;
    let title = words::DIALOG_TITLE;
    let mut head = Head::new(s, title);
    head.tile = Some(head_tile(fingerprint(), p.sheet_3, p.ink_2));
    let Some(shown) = shown(s, s.id(), &opened.key) else {
        return Frame {
            width: 460.,
            label: title.into(),
            ground: Ground::Flat(p.sheet),
            focus_surface: true,
            scroll: false,
            head,
            body: col().pb(S16),
            foot: Foot::new([]),
        };
    };
    let summary = shown.summary.clone();
    let whole = summary.len();
    let timed = shown.shared && shown.live;
    let source = if timed {
        let label = words::shared_source(&shown.asked_by, &shown.other);
        let end = label.len();
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S6)
            .child(line(label, TEXT, p.ink_2).grow(1.).shrink().spans(vec![
                rune::Span::new(end - shown.other.len(), end).weight(SEMIBOLD),
            ]))
            .child(icon(&icons::CLOCK, S12, p.ink_2).a11y_hidden())
            .child(line(shown.when.clone(), TEXT, p.ink_2))
    } else {
        line(words::asks(&shown.asked_by, &shown.other), BODY, p.ink)
    };
    let mut body = col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(S16)
        .pt(S4)
        .pb(S16)
        .child(source)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .px(S12)
                .py(S12)
                .radius(RADIUS_CARD)
                .fill(p.sheet_2)
                .child(
                    line(summary, BODY, p.ink)
                        .spans(vec![rune::Span::new(0, whole).weight(MEDIUM)]),
                ),
        )
        .children((!timed).then(|| line(shown.when.clone(), TEXT, p.ink_3)));
    if let Some(refusal) = &shown.refusal {
        let key = opened.key.clone();
        body = body.child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(alert(p, refusal.words.clone()))
                .children(refusal.code.as_ref().map(|code| {
                    col()
                        .gap(S4)
                        .child(
                            row()
                                .key(DETAILS)
                                .role("button")
                                .label(words::DETAILS)
                                .focusable(true)
                                .gap(S4)
                                .center_y()
                                .child(icon(
                                    if shown.details_open {
                                        &icons::CHEVRON_DOWN
                                    } else {
                                        &icons::CHEVRON_RIGHT
                                    },
                                    12.,
                                    p.ink_3,
                                ))
                                .child(line(words::DETAILS, TEXT, p.ink_3))
                                .on_press(move |s: &mut App, tx: &mut Tx| {
                                    presence_ui::toggle_details(s, &key);
                                    tx.instant();
                                }),
                        )
                        .children(shown.details_open.then(|| {
                            rune::text(code.clone())
                                .font(CODE_SMALL)
                                .color(p.ink_3)
                                .pl(S16)
                        }))
                })),
        );
    }
    if let Some(status) = &shown.status {
        body = body.child(line(status.clone(), TEXT, p.ink_2));
    }
    if timed {
        let actions = ["Close", words::DECLINE].into_iter().filter_map(|action| {
            let start = words::SHARED_GUIDE.find(action)?;
            Some(rune::Span::new(start, start + action.len()).weight(SEMIBOLD))
        });
        body =
            body.child(line(words::SHARED_GUIDE, TEXT, p.ink_2).spans(actions.collect::<Vec<_>>()));
    } else if !shown.shared && !shown.not_counted {
        body = body.child(line(words::FOOT, TEXT, p.ink_3));
    }

    let primary_live = shown.primary.as_ref().filter(|(_, _, live)| *live);
    let hints: Vec<Hint> = match primary_live {
        Some((_, Primary::Approve, _)) => vec![(&["Return"], "Approve")],
        Some((_, Primary::SetUp, _)) if shown.cancel.is_some() => {
            vec![(&["Return"], words::CONFIRM)]
        }
        Some((_, Primary::SetUp, _)) => vec![(&["Return"], "Set up")],
        None => Vec::new(),
    };
    let mut foot = Foot::new(hints);
    foot.escape_action("Close");
    let (decline, decline_live) = shown.decline;
    let key = opened.key.clone();
    if !shown.not_counted {
        foot.actions.push(
            foot_action(
                s,
                DECLINE,
                decline,
                if decline_live {
                    Weight::Plain
                } else {
                    Weight::Preparing
                },
            )
            .bind(|control| {
                live_control(control, decline_live, move |s, tx| {
                    press_decline(s, &key, tx)
                })
            }),
        );
    }
    if let Some(attempt) = shown.cancel.clone() {
        let key = opened.key.clone();
        foot.actions.push(
            foot_action(s, CANCEL, words::CANCEL, Weight::Plain).bind(|control| {
                live_control(control, true, move |s, tx| {
                    press_cancel(s, &key, &attempt, tx)
                })
            }),
        );
    }
    if let Some((label, _, live)) = &shown.primary {
        let key = opened.key.clone();
        let mut button = opened.primary.borrow_mut();
        let PrimaryButton { last, revision } = &mut *button;
        let drawn = shown
            .choice(s, &key)
            .map(|choice| Painted::bind(last, revision, choice, APPROVE));
        let revision = match &drawn {
            Some(button) => button.revision,
            None => {
                *last = Weak::new();
                0
            }
        };
        let opening = crate::shown::Shown::version(&s.window().dialog);
        let glyph = shown.glyph.then(fingerprint);
        foot.actions.push(
            foot_action_with_icon(
                s,
                APPROVE,
                label,
                if *live {
                    Weight::Primary
                } else {
                    Weight::Preparing
                },
                glyph,
            )
            .bind(|control| match drawn {
                Some(drawn) => {
                    live_control(control.drawn_rect_into(&drawn.rect), true, move |s, tx| {
                        press_primary(s, &key, &drawn, tx);
                    })
                }
                None => control.disabled(true).focusable(false),
            })
            .for_review(opening, revision, None, None, *live),
        );
    }
    Frame {
        width: 460.,
        label: title.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: shown.shared,
        head,
        body,
        foot,
    }
}

/// Why an answer didn't go, beside the warning sign.
pub(super) fn alert(p: &crate::palette::Palette, words: String) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .items_start()
        .child(
            col()
                .pt(S2)
                .child(icon(&icons::TRIANGLE_ALERT, 14., p.danger)),
        )
        .child(line(words, TEXT, p.danger).shrink())
}

/// A foot button that acts only while live. One that isn't takes no focus
/// and no press, so no ring or key reaches a button that can't act.
pub(super) fn live_control(
    control: El,
    live: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    if live {
        control
            .focusable(true)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                press(s, tx);
                tx.instant();
            })
    } else {
        control.disabled(true).focusable(false)
    }
}

/// Decline, as the dialog shows it now: only while it is live.
fn press_decline(s: &mut App, key: &(String, String), tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if !shown(s, which, key).is_some_and(|shown| shown.decline.1) {
        return;
    }
    let press = s.press_kind(DECLINE, tx);
    presence_ui::decline(s, tx.window_key(), key, DECLINE, press);
}

/// The main button, as the dialog shows it now: Approve, or set-up (with
/// Confirm for a typed confirmation this dialog's set-up led to), only
/// while it is live.
fn press_primary(s: &mut App, key: &(String, String), drawn: &Painted<Choice>, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if !drawn.painted()
        || !matches!(&*s.windows.get(which).dialog, Some(Dialog::Presence(opened)) if &opened.key == key)
        || shown(s, which, key)
            .and_then(|shown| shown.choice(s, key))
            .as_ref()
            != Some(&drawn.action)
    {
        return;
    }
    let press = s.press_kind(APPROVE, tx);
    match drawn.action.kind {
        Primary::SetUp => presses::set_up(s, seat(which, key, APPROVE), &key.0, press),
        Primary::Approve => presence_ui::approve(s, tx.window_key(), key, APPROVE, press),
    }
}

/// Cancel beside the typed confirmation that answered `attempt`, which this
/// dialog's set-up led to: nothing is sent, and set-up is offered again.
fn press_cancel(s: &mut App, key: &(String, String), attempt: &Ticket, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let press = s.press_kind(CANCEL, tx);
    let chain = Chain::SetUp(key.0.clone());
    presses::cancel(s, seat(which, key, CANCEL), &chain, attempt, press);
}

/// The dialog for request `key` in `which`, as the seat of its `control`.
fn seat(which: WindowId, key: &(String, String), control: &str) -> Seat {
    Seat {
        window: which,
        surface: Surface::Dialog(key.clone()),
        control: control.to_owned(),
    }
}

/// Return presses the main button while it is live, and does nothing on
/// Decline, Cancel or Details, which take it themselves, nor on the × once
/// its ring shows. Without a ring the × only has the keyboard because
/// nothing else had it.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(Dialog::Presence(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    if opened.review.is_some() {
        return super::presence_review::key(s, ev, tx);
    }
    if ev.key != Key::Enter || ev.mods != Mods::default() || tx.key_repeat() {
        return false;
    }
    if tx.focused().is_some_and(|focused| {
        [DECLINE, DETAILS, CANCEL].contains(&focused)
            || (focused == super::CLOSE_BUTTON && tx.focus_visible())
    }) {
        return false;
    }
    let key = opened.key.clone();
    let drawn = opened.primary.borrow().last.upgrade();
    if let Some(drawn) = drawn {
        press_primary(s, &key, &drawn, tx);
    }
    tx.instant();
    true
}
