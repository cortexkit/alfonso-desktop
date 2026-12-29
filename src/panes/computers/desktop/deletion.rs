//! Deleting the CortexKit account, in the account area of the Computers
//! pane: the row that offers it, the cards of its steps, and the hold that
//! asks this computer to confirm. The steps and their words come from core's
//! `panes::computers::deletion`; this file only draws them.

use alfonso_core::gate::Press;
use alfonso_core::panes::computers::deletion::{
    self as rules, Activation, Card, Choice, Control, Item, Step,
};
use alfonso_core::panes::computers::desktop::Joining;
use rune::{El, Key, Mods, Phase, PhysicalInput, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::{Part, big_code, button_el, field, group, sheet, words};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale;

/// What a named scene shows of the deletion: its step, the sign-in's own
/// state while one runs, and how far a hold has got.
pub(crate) struct Preview {
    pub(crate) step: Step,
    pub(crate) sign_in: Option<Joining>,
    pub(crate) progress: Option<f32>,
    pub(crate) ready: bool,
}

/// Words in the given type style and colour.
fn styled(words: impl Into<String>, style: rune::TextStyle, colour: rune::Color) -> El {
    rune::text(words.into()).font(style).color(colour)
}

/// The deletion step shown, with the sign-in's own state while one runs.
fn shown(s: &App) -> (Step, Option<Joining>) {
    if let Some(preview) = &s.panes.computers.desktop.preview {
        return preview
            .deletion
            .as_ref()
            .map_or((Step::Unknown, None), |deletion| {
                (deletion.step.clone(), deletion.sign_in.clone())
            });
    }
    let account = &s.panes.computers.account;
    (account.deletion.step.clone(), account.deletion_sign_in())
}

/// The deletion sign-in's own state while one runs, which the account
/// card's sign-in presses act on in place of joining's.
pub(super) fn signing_in(s: &App) -> Option<Joining> {
    if s.panes.computers.desktop.preview.is_some() {
        return None;
    }
    s.panes.computers.account.deletion_sign_in()
}

/// Whether a deletion card stands in for the account line, so the line's
/// own controls (such as leaving the account) aren't there to act on.
pub(super) fn replaces_account_line(s: &App) -> bool {
    shown(s).0.replaces_account_line()
}

fn confirmation_advertised(s: &App) -> Option<bool> {
    if s.panes.computers.desktop.preview.is_some() {
        return Some(true);
    }
    *s.data.app_confirm_advertised
}

/// Whether the hold that asks this computer to confirm may be held.
pub(crate) fn holding(s: &App) -> bool {
    s.panes.computers.desktop.preview.is_none()
        && confirmation_advertised(s) == Some(true)
        && s.panes
            .computers
            .account
            .deletion
            .step
            .hold_offered(s.model.now)
}

pub(crate) fn hold_key(pane: u64) -> String {
    format!("computers-{pane}-{}", rules::HOLD_ID)
}

/// The deletion's part of the account area. `Instead` stands in for the
/// account line and everything with it; `After` goes under the account line.
pub(super) enum Drawn {
    Instead(El),
    After(El),
}

pub(super) fn draw(s: &InWindow, pane: u64, joined: bool) -> Option<Drawn> {
    let p = &s.palette;
    let (step, sign_in) = shown(s);
    if !joined && step != Step::Deleted {
        return None;
    }
    let now_ms = s.model.now;
    match &step {
        Step::Unknown => None,
        Step::Offered { cancelled } => Some(Drawn::After(
            col()
                .min_w(0.)
                .gap(scale::S8)
                .child(offer_row(s, pane))
                .children(
                    cancelled
                        .then(|| styled(rules::CANCELLED, scale::TEXT, p.ink_3).wrap_anywhere()),
                ),
        )),
        Step::Waiting { .. } => {
            let card = rules::card(&step, None, now_ms, s.zone())?;
            Some(Drawn::After(waiting_card(s, pane, card)))
        }
        _ => {
            let card = rules::card(&step, sign_in.as_ref(), now_ms, s.zone())?;
            Some(Drawn::Instead(step_card(s, pane, card, sign_in.as_ref())))
        }
    }
}

/// Under the account line: what deleting does, and the button that starts.
fn offer_row(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let words = if confirmation_advertised(s) == Some(false) {
        rules::NEEDS_UPDATE
    } else {
        rules::ROW
    };
    row()
        .min_w(0.)
        .center_y()
        .gap(scale::S12)
        .px(scale::S4)
        .child(
            styled(words, scale::TEXT, p.ink_3)
                .min_w(0.)
                .shrink()
                .grow(1.)
                .wrap_anywhere(),
        )
        .child(button(s, pane, rules::OPEN, Size::Compact))
}

/// The card that stands in for the account line during a step.
fn step_card(s: &InWindow, pane: u64, card: Card, sign_in: Option<&Joining>) -> El {
    let p = &s.palette;
    sheet(false, p)
        .key(format!("computers-{pane}-delete-card"))
        .child(styled(card.title, scale::HEADING, p.ink).wrap_anywhere())
        .child(
            col().min_w(0.).gap(scale::S10).pt(scale::S4).children(
                card.items
                    .into_iter()
                    .map(|item| item_el(s, pane, item, sign_in)),
            ),
        )
}

/// The waiting card, under the account line.
fn waiting_card(s: &InWindow, pane: u64, card: Card) -> El {
    let p = &s.palette;
    sheet(false, p)
        .key(format!("computers-{pane}-delete-waiting"))
        .child(styled(card.title, scale::TITLE, p.ink).wrap_anywhere())
        .children(
            card.items
                .into_iter()
                .map(|item| item_el(s, pane, item, None)),
        )
}

fn item_el(s: &InWindow, pane: u64, item: Item, sign_in: Option<&Joining>) -> El {
    let p = &s.palette;
    match item {
        Item::Text(words) => styled(words, scale::TEXT, p.ink_2)
            .min_w(0.)
            .wrap_anywhere(),
        Item::Quiet(words) => styled(words, scale::META, p.ink_3)
            .min_w(0.)
            .wrap_anywhere(),
        Item::Danger(words) => {
            let ink = p.write_failure(&words);
            styled(words, scale::TEXT, ink).min_w(0.).wrap_anywhere()
        }
        Item::Buttons(controls) => row()
            .min_w(0.)
            .center_y()
            .gap(scale::S8)
            .flex_wrap()
            .children(
                controls
                    .into_iter()
                    .map(|control| button(s, pane, control, Size::Form)),
            ),
        Item::SignIn => sign_in_steps(s, pane, sign_in),
    }
}

/// The deletion sign-in's own steps: the ways to sign in while choosing,
/// then the code, field and buttons joining's sign-in shows at each step.
fn sign_in_steps(s: &InWindow, pane: u64, sign_in: Option<&Joining>) -> El {
    use alfonso_core::panes::computers::desktop::{self as desktop_rules, Action, Way};
    let p = &s.palette;
    let preview = s.panes.computers.desktop.preview.is_some();
    match sign_in {
        None | Some(Joining::Choosing) => {
            row()
                .min_w(0.)
                .gap(scale::S8)
                .flex_wrap()
                .children(Way::ALL.into_iter().map(|way| {
                    kit_button(way.name(), rules::Look::Plain)
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            super::act(s, pane, Action::Way(way), None, false, tx)
                        })
                        .build(&s.kit)
                        .key(format!("computers-{pane}-delete-way-{}", way.name()))
                }))
        }
        Some(joining) => {
            let account = &s.panes.computers.account;
            let parts = desktop_rules::deletion_sign_in_steps(
                joining,
                account.refusal.as_deref(),
                account.page.is_some() || (preview && matches!(joining, Joining::Browser { .. })),
                s.panes.computers.desktop.copied_until.is_some(),
                (s.model.now, s.zone()),
            );
            col()
                .min_w(0.)
                .gap(scale::S8)
                .children(parts.into_iter().map(|part| {
                    match part {
                        Part::Line(message) => words(s, message),
                        Part::Code(code) => big_code(code, p),
                        Part::Command(command) => super::waiting_command(s, pane, command),
                        Part::Field(asks) => field(s, pane, asks),
                        Part::Buttons(buttons) => group().children(
                            buttons
                                .into_iter()
                                .map(|button| button_el(pane, button, None, p, !preview)),
                        ),
                    }
                }))
        }
    }
}

fn kit_button(label: &str, look: rules::Look) -> Button {
    let variant = match look {
        rules::Look::Primary => ButtonVariant::Submit,
        rules::Look::Plain | rules::Look::Danger => ButtonVariant::Neutral,
        rules::Look::Quiet => ButtonVariant::Ghost,
    };
    Button::new(label.to_owned())
        .variant(variant)
        .control_size(ControlSize::Regular)
}

/// A deletion card's button; the hold is its own control. The row that
/// offers deleting holds a compact one; a step's card answers at the form
/// height.
fn button(s: &InWindow, pane: u64, control: Control, size: Size) -> El {
    if control.choice == Choice::Hold {
        return hold(s, pane, control);
    }
    let key = format!("computers-{pane}-{}", control.id);
    let disabled = matches!(
        control.choice,
        Choice::Open | Choice::Continue | Choice::SignInAgain
    ) && confirmation_advertised(s) != Some(true);
    let weight = match control.look {
        rules::Look::Primary => Weight::Primary,
        rules::Look::Plain | rules::Look::Quiet => Weight::Plain,
        rules::Look::Danger => Weight::PlainDanger,
    };
    // A click focuses it, as the other controls in this pane are focused.
    let built = action::button(&s.palette, control.label, weight, size, !disabled)
        .focus_on_press()
        .key(key);
    if disabled {
        built
    } else {
        built.on_press(move |s: &mut App, tx: &mut Tx| act(s, pane, control, tx))
    }
}

/// "Hold to delete account": held by pointer or key, or
/// activated twice by a screen reader, it asks this computer to confirm.
fn hold(s: &InWindow, pane: u64, control: Control) -> El {
    let p = &s.palette;
    let preview = s
        .panes
        .computers
        .desktop
        .preview
        .as_ref()
        .and_then(|preview| preview.deletion.as_ref());
    let progress = s
        .window()
        .holds
        .progress(rules::HOLD_ID)
        .or_else(|| preview.and_then(|preview| preview.progress));
    let ready = preview.map_or_else(
        || {
            s.panes
                .computers
                .account
                .deletion
                .assistive
                .ready(crate::gate::now(s))
        },
        |preview| preview.ready,
    );
    let label = if ready {
        rules::ASSISTIVE_READY
    } else if progress.is_some() {
        rules::KEEP_HOLDING
    } else {
        control.label
    };
    let ink = p.danger;
    let shown = label.to_owned();
    let key = hold_key(pane);
    let button = kit_button(label, control.look)
        .disabled(confirmation_advertised(s) != Some(true))
        .label_with(move |font, _| rune::text(shown.clone()).font(font).color(ink))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            // A screen reader sends no release and cannot hold.
            if tx.assistive_press() {
                assistive(s, tx);
            } else {
                tx.live_only();
            }
        })
        .build(&s.kit)
        .key(key)
        .label(label);
    // The fill that shows the hold's progress is cut to the button's corners
    // only while it shows, so the button keeps its edge and shadow at rest.
    let button = match progress {
        Some(progress) => button.clip_rounded(scale::RADIUS_CONTROL).child(
            row()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .a11y_hidden()
                .children([
                    el().grow(progress.max(0.001))
                        .h_full()
                        .fill(p.danger.alpha(0.22)),
                    el().grow((1. - progress).max(0.001)).h_full(),
                ]),
        ),
        None => button,
    };
    button
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down => begin(
                s,
                pane,
                None,
                Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                s.release_account_delete(None, tx);
            }
            Phase::Move => {}
        })
        .on_key(move |s: &mut App, event, tx| {
            let Some(input) = held_input(&event.key) else {
                return false;
            };
            if event.mods == Mods::default() && !tx.key_repeat() {
                let press = s.key_press(tx);
                begin(s, pane, Some(input.to_owned()), press, tx);
            }
            true
        })
        .on_key_up(|s: &mut App, event, tx| {
            held_input(&event.key).is_some_and(|key| s.release_account_delete(Some(key), tx))
        })
        .on_physical_input(|s: &mut App, input, tx| {
            if matches!(input, PhysicalInput::FocusLost) {
                s.reset_focus_lost(tx);
            }
            false
        })
}

fn held_input(key: &Key) -> Option<&'static str> {
    match key {
        Key::Enter => Some("Enter"),
        Key::Text(letter) if letter == " " => Some("Space"),
        _ => None,
    }
}

/// Begins the hold, unless the sign-in's five minutes are already up: then
/// the card asks for a new sign-in at once.
fn begin(s: &mut App, pane: u64, by_key: Option<String>, press: Press, tx: &mut Tx) {
    if !holding(s) || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let now = crate::gate::now(s);
    if !s.panes.computers.account.can_send(now) {
        s.panes.computers.account.held(now);
        tx.instant();
        return;
    }
    s.begin_account_delete(pane, by_key, press, tx);
}

/// A screen reader's activation: the first readies the hold, a second in
/// time passes the gate and sends.
fn assistive(s: &mut App, tx: &mut Tx) {
    if !holding(s)
        || s.windows.get(tx.window_key()).gate.looks_only()
        || s.windows.get(tx.window_key()).holds.is_holding()
    {
        tx.live_only();
        return;
    }
    crate::source::screen_reader::settle(s, tx.window_key());
    let now = crate::gate::now(s);
    let can_send = s.panes.computers.account.can_send(now);
    let gate = &mut s.windows.get_mut(tx.window_key()).gate;
    match s
        .panes
        .computers
        .account
        .deletion
        .assistive
        .activate(can_send, gate, now)
    {
        Activation::Ignored => {
            if !can_send {
                // The sign-in ran out: ask for a new one.
                s.panes.computers.account.held(now);
                tx.instant();
            } else {
                tx.live_only();
            }
        }
        Activation::Ready => {
            tx.wake_at(tx.clock() + rules::READY_FOR.as_secs_f64());
            tx.instant();
        }
        Activation::Send => {
            s.panes.computers.account.held(now);
            tx.instant();
        }
    }
}

fn act(s: &mut App, pane: u64, control: Control, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).gate.looks_only()
        || s.panes.computers.desktop.preview.is_some()
        || (matches!(
            control.choice,
            Choice::Open | Choice::Continue | Choice::SignInAgain
        ) && confirmation_advertised(s) != Some(true))
    {
        return;
    }
    let press = s.press_kind(control.id, tx);
    if press == Press::Refused {
        return;
    }
    if let Some(operation) = rules::operation(control.choice)
        && !s.allows_press(tx.window_key(), control.id, &operation, press)
    {
        return;
    }
    let account = &mut s.panes.computers.account;
    match control.choice {
        Choice::Open => account.open_deletion(),
        Choice::Continue | Choice::SignInAgain => account.confirm_deletion(),
        Choice::Close | Choice::Done => {
            account.close_deletion();
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        }
        Choice::AppleSignIn => account.apple_sign_in(),
        Choice::SkipApple => account.skip_apple(),
        Choice::CancelDeletion => account.cancel_deletion(),
        Choice::Join => account.join_after_deletion(),
        Choice::Hold => {}
    }
    tx.instant();
}

/// Lets a screen reader's readiness go once its time is up. It reads first
/// and changes the account only when there is something to change: a change
/// has every pane that reads the account built again.
pub(super) fn poll(s: &mut App) -> bool {
    let now = crate::gate::now(s);
    if !s.panes.computers.account.deletion.assistive.expired(now) {
        return false;
    }
    s.panes.computers.account.deletion.assistive.clear();
    true
}
