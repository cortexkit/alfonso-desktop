//! Removing a computer or a phone from the account: the button on its open
//! row, the dialog that asks, follows and names the keys to change, and the
//! line in Sign-ins & keys that leads back to those keys. What each says and
//! offers is core's (`alfonso_core::panes::computers::removal`).
//!
//! The pages aren't connected yet, so people don't get them ([`offered`]).
//! Each press that would send something passes the input gate and ends in
//! [`wire::send`], which does nothing.

use std::mem::{Discriminant, discriminant};

use alfonso_core::panes::computers::desktop::Way;
use alfonso_core::panes::computers::removal::{
    self as rules, Act, Button, Device, KeyRow, Keys, Kind, Part, Removal, State,
};
use alfonso_core::panes::device_approvals as approvals;
use alfonso_core::wire::device_approvals::{Card, Decision, Kind as CardKind};
use rune::text::Span;
use rune::{El, TextStyle, Tx, col, row, text};

use super::{Control, control, pane_key, unpair, visible_open};
use crate::dialog::one_holder::{By, Handed, Held};
use crate::dialog::{self, BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, SURFACE};
use crate::icons::CHEVRON_DOWN;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::computer_removal::{self as wire, Request};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    CODE_SMALL, CONTROL_REGULAR, CONTROL_SMALL, QUESTION, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6,
    S8, S10, S12, S16, TITLE,
};
use crate::ui::{icon, key_cap, pressable};
use crate::views::Component;

pub(crate) mod scenes;
#[cfg(test)]
tests_in! { computers: mod tests; }

/// Wide enough for the sentence about signing in on one line with a service's
/// name in its menu.
const WIDTH: f32 = 512.;
/// The dialog's buttons. The gate counts the clicks on whatever starts a
/// removal under one name, so a double click on one can't press the next.
const CANCEL: &str = "account-removal-cancel";
const CLOSE: &str = "account-removal-close";
const START: &str = "account-removal-start";
const WAY: &str = "account-removal-way";

/// The dialog in one window. The removal itself is the app's
/// ([`super::State`]), so it goes on when this closes.
pub struct Opened {
    device: Device,
    way: Way,
    /// It still asks, and nothing was asked for yet.
    asks: bool,
    /// Every key to change shows, not only the first.
    all_keys: bool,
    /// The step the keyboard was last moved for.
    step: Option<Discriminant<State>>,
}

impl Opened {
    fn asking(device: Device, way: Way) -> Self {
        Self {
            device,
            way,
            asks: true,
            all_keys: false,
            step: None,
        }
    }

    fn following(removal: &Removal) -> Self {
        Self {
            device: removal.device.clone(),
            way: removal.way,
            asks: false,
            all_keys: false,
            step: Some(discriminant(&removal.state)),
        }
    }

    /// The fingerprint of the device it is about.
    pub(crate) fn device(&self) -> &str {
        &self.device.fingerprint
    }
}

/// A removal the app follows.
pub(super) struct Followed {
    removal: Removal,
    /// The dialog showed how it ended.
    seen: bool,
}

/// Whether the app shows any of this: not to people, while the pages aren't
/// connected ([`rules::OFFERED`]), but in tests and in pictures.
pub(super) fn offered(s: &App) -> bool {
    rules::OFFERED || cfg!(any(test, feature = "test-support")) || s.run().uses_sample_data()
}

fn followed<'a>(s: &'a App, id: &str) -> Option<&'a Removal> {
    s.panes
        .computers
        .removals
        .iter()
        .map(|followed| &followed.removal)
        .find(|removal| removal.device.fingerprint == id)
}

/// How the removal of the device `id` stands, if one is followed.
pub(super) fn state<'a>(s: &'a App, id: &str) -> Option<&'a State> {
    followed(s, id).map(|removal| &removal.state)
}

/// Whether the device `id` is being removed, which turns its row's other
/// buttons off.
pub(super) fn on_way(s: &App, id: &str) -> bool {
    offered(s) && state(s, id).is_some_and(State::on_way)
}

/// What the row of the phone `id` says while it is being removed.
pub(super) fn phone_summary(s: &App, id: &str) -> Option<String> {
    offered(s)
        .then(|| rules::phone_summary(&s.data.computers, id, state(s, id)))
        .flatten()
}

/// The button on the open row of the device `id`, without its key.
pub(super) fn row_button(s: &InWindow, pane: u64, id: &str) -> El {
    let device = id.to_owned();
    control(
        rules::button_label(state(s, id)),
        &Control::Plain,
        Size::Compact,
        &s.palette,
    )
    .key(format!("computers-{pane}-remove-{id}"))
    .on_press(move |s: &mut App, tx: &mut Tx| open(s, &device, tx))
}

/// The same button with its key, on a row that shows no other: a phone's,
/// and under the strip that pairs a computer.
pub(super) fn row_button_alone(s: &InWindow, pane: u64, id: &str) -> Option<El> {
    (offered(s) && rules::device(&s.data.computers, id).is_some()).then(|| {
        row().min_w(0.).child(with_cap(
            row_button(s, pane, id),
            Some(rules::KEY),
            &s.palette,
        ))
    })
}

/// A row's button with the key that presses it beside it, where it names one.
pub(super) fn with_cap(button: El, cap: Option<&'static str>, p: &Palette) -> El {
    match cap {
        None => button,
        Some(cap) => row()
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(S6)
            .child(button)
            .child(key_cap(cap, p)),
    }
}

/// The line in Unpair's question, and under a readied Unpair, whose end
/// opens the question about the account instead.
pub(super) fn from_unpair(s: &InWindow, pane: u64, id: &str) -> Option<El> {
    if !offered(s) {
        return None;
    }
    let p = &s.palette;
    let (words, way) = rules::FROM_UNPAIR;
    let device = id.to_owned();
    let way = pressable(
        text(way)
            .font(QUESTION)
            .color(p.link_ink)
            .spans(vec![Span::new(0, way.len()).underline(p.link_ink)])
            .key(from_unpair_key(pane))
            .role("button")
            .label(rules::FROM_UNPAIR_SPOKEN)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(rune::Cursor::Pointer)
            .min_w(0.)
            .shrink()
            .wrap(),
        move |s, tx| {
            unpair::put_away(s, pane, tx);
            open(s, &device, tx);
        },
    );
    Some(
        row()
            .min_w(0.)
            .flex_wrap()
            .gap(S4)
            .child(
                text(words)
                    .font(QUESTION)
                    .color(p.ink_2)
                    .min_w(0.)
                    .shrink()
                    .wrap(),
            )
            .child(way),
    )
}

pub(super) fn from_unpair_key(pane: u64) -> String {
    format!("computers-{pane}-unpair-remove-instead")
}

/// The key of the row's button, and while the open row's device is being
/// removed the keys of its other buttons, which do nothing then.
pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    if !offered(s) {
        return false;
    }
    let Some(device) =
        visible_open(s, tx.window_key(), pane).and_then(|id| rules::device(&s.data.computers, id))
    else {
        return false;
    };
    if key == rules::KEY {
        open(s, &device.fingerprint, tx);
        return true;
    }
    let of_the_row = match device.kind {
        Kind::Computer => {
            matches!(key, "a" | "p" | "m" | "n" | "c" | "r" | "o") || key.parse::<u8>().is_ok()
        }
        Kind::Phone => matches!(key, " " | "v" | "r"),
    };
    of_the_row && on_way(s, &device.fingerprint)
}

/// The Fonsos whose home is the computer `id`, by name.
fn fonsos(s: &App, id: &str) -> Vec<String> {
    s.model
        .agents
        .iter()
        .filter(|agent| s.data.links.holder(agent.place.as_ref()).as_deref() == Some(id))
        .map(|agent| agent.name.clone())
        .collect()
}

/// Opens the dialog about the device `id`: the question, or how its removal
/// stands. Opening it changes nothing.
fn open(s: &mut App, id: &str, tx: &mut Tx) {
    if tx.key_repeat() || crate::gate::strays(s, tx) {
        return;
    }
    let here = match s.hand_over(&Held::AccountRemoval(id.to_owned()), By::Press(tx)) {
        Handed::Here(here) => here,
        Handed::Moved(here, dialog) => {
            s.place_dialog(here, dialog);
            tx.instant();
            return;
        }
        Handed::There(_) => return,
    };
    let opened = if let Some(removal) = followed(s, id) {
        Opened::following(removal)
    } else {
        let Some(mut device) = rules::device(&s.data.computers, id) else {
            return;
        };
        if device.kind == Kind::Computer {
            device.fonsos = fonsos(s, id);
        }
        Opened::asking(device, ways(s)[0])
    };
    let first = if opened.asks { CANCEL } else { SURFACE };
    s.place_dialog(here, Dialog::AccountRemoval(Box::new(opened)));
    crate::ui::focus_when_shown(tx, first);
    tx.instant();
}

/// The ways to sign in that the question offers. The app doesn't read which
/// ones the account has, so it offers all of them.
fn ways(s: &App) -> Vec<Way> {
    rules::ways(None, s.panes.computers.account.signed_in_by())
}

fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    match Shown::peek(&s.windows.get(window).dialog) {
        Some(Dialog::AccountRemoval(opened)) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(window).dialog {
        Some(Dialog::AccountRemoval(opened)) => Some(opened),
        _ => None,
    }
}

/// The buttons the dialog shows now.
fn buttons(s: &App, opened: &Opened) -> Vec<Button> {
    if opened.asks {
        return rules::ASK.to_vec();
    }
    followed(s, opened.device()).map_or_else(Vec::new, |removal| {
        rules::page(removal, false, s.zone()).buttons
    })
}

/// A press on one of the dialog's buttons, which acts only while the dialog
/// still offers it.
fn act(s: &mut App, act: Act, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(shown) = opened(s, window)
        .filter(|opened| buttons(s, opened).iter().any(|button| button.act == act))
    else {
        return;
    };
    let (asks, device, way) = (shown.asks, shown.device.clone(), shown.way);
    match act {
        Act::Close => dialog::close_pressed(s, tx),
        Act::Cancel if asks => dialog::close_pressed(s, tx),
        Act::Cancel => cancel(s, &device.fingerprint, tx),
        Act::Start => start(s, window, device, way, tx),
    }
}

/// Asks for the removal, the first time or once more: each is a press of
/// its own, and the app never asks again by itself.
fn start(s: &mut App, window: WindowId, device: Device, way: Way, tx: &mut Tx) {
    let operation = rules::start(&device.fingerprint, way);
    if !s.allows(START, &operation, tx) {
        return;
    }
    let fingerprint = device.fingerprint.clone();
    follow(s, Removal::asked(device, way));
    if let Some(opened) = opened_mut(s, window) {
        opened.asks = false;
        opened.step = Some(discriminant(&State::Asking));
    }
    wire::send(s, Request::Start { fingerprint, way });
    // The button that was pressed is gone.
    crate::ui::focus(tx, SURFACE);
    tx.instant();
}

/// Follows `removal` in place of an earlier one of the same device.
fn follow(s: &mut App, removal: Removal) {
    let removals = &mut s.panes.computers.removals;
    removals.retain(|held| held.removal.device.fingerprint != removal.device.fingerprint);
    removals.push(Followed {
        removal,
        seen: false,
    });
}

/// Cancels the removal before the sign-in. Until Connected Devices has said
/// which it is there is nothing to cancel there: nothing has begun at the
/// account service, and an answer that still comes finds no removal here,
/// so its page never opens. After that the dialog waits for the answer.
fn cancel(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(removal) = followed(s, id).map(|removal| removal.id.clone()) else {
        return;
    };
    match removal {
        None => {
            if crate::gate::strays(s, tx) {
                return;
            }
            let removals = &mut s.panes.computers.removals;
            removals.retain(|held| held.removal.device.fingerprint != id);
            dialog::close(s, tx);
        }
        Some(removal) => {
            if s.allows(CANCEL, &rules::cancel(&removal), tx) {
                wire::send(s, Request::Cancel { removal });
            }
        }
    }
}

/// Moves the keyboard to the step that came, closes the dialog whose removal
/// ended without words, and lets go of removals that ended and were seen.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let shown = opened(s, window)
        .filter(|opened| !opened.asks)
        .map(|opened| (opened.device().to_owned(), opened.step));
    if shown.is_none() && s.panes.computers.removals.is_empty() {
        return false;
    }
    let mut changed = false;
    if let Some((id, was)) = shown {
        let step = state(s, &id)
            .filter(|state| !state.closes())
            .map(discriminant);
        if step.is_none() {
            dialog::close(s, tx);
            changed = true;
        } else if step != was {
            if let Some(opened) = opened_mut(s, window) {
                opened.step = step;
            }
            crate::ui::focus_when_shown(tx, SURFACE);
            changed = true;
        }
        let ended_unseen = |held: &Followed| {
            !held.seen && held.removal.device.fingerprint == id && !held.removal.state.on_way()
        };
        if let Some(at) = s.panes.computers.removals.iter().position(ended_unseen) {
            s.panes.computers.removals[at].seen = true;
        }
    }
    let now = s.model.now;
    let windows = s.windows.ids();
    let over: Vec<_> = s
        .panes
        .computers
        .removals
        .iter()
        .filter(|held| {
            let removal = &held.removal;
            let dialog = Held::AccountRemoval(removal.device.fingerprint.clone());
            // One started again somewhere else goes on there: nobody needs to
            // hear that whose dialog is closed.
            let elsewhere = removal.state == State::Refused(rules::Reason::Replaced);
            removal.state.closes()
                || (held.seen || elsewhere)
                    && !stays(removal, now)
                    && !windows.iter().any(|at| s.window_holds(&dialog, *at))
        })
        .map(|held| held.removal.device.fingerprint.clone())
        .collect();
    if !over.is_empty() {
        let removals = &mut s.panes.computers.removals;
        removals.retain(|held| !over.contains(&held.removal.device.fingerprint));
        changed = true;
    }
    changed
}

/// Whether a removal that ended still has something for the person: keys to
/// change, or the vault's answer about them.
fn stays(removal: &Removal, now: i64) -> bool {
    let gone = matches!(
        removal.state,
        State::Removed {
            both_gone: true,
            ..
        }
    );
    gone && (removal.keys == Keys::Reading || removal.has_keys_to_change(now))
}

/// The account's request for the removal `id` that this app can answer.
fn request<'a>(s: &'a App, id: Option<&str>) -> Option<&'a Card> {
    let held = &s.data.device_approvals;
    held.pending_cards().iter().find(|card| {
        card.kind == CardKind::Removal
            && Some(card.id.as_str()) == id
            && approvals::offers(card, Decision::Approve, held)
    })
}

/// Goes to the requests on the Computers page, where the person answers.
fn show_request(s: &mut App, tx: &mut Tx) {
    dialog::close(s, tx);
    s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx);
    if let Some((pane, _)) = s
        .shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, component)| *component == Component::DeviceApprovals)
    {
        crate::ui::focus_when_shown(tx, pane_key(pane));
    }
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let body = col().w_full().min_w(0.).padding(S16).gap(S12);
    let (title, body, buttons) = if opened.asks {
        let question = rules::question(&s.data.computers, &opened.device);
        let sign_ins = (opened.device.kind == rules::Kind::Computer)
            .then(|| unpair::sign_ins(s, &opened.device.fingerprint, &opened.device.name))
            .flatten();
        let body = body
            .child(paragraph(question.lead, p.ink_2))
            .children(sign_ins.map(|words| paragraph(words, p.ink_2)))
            .children(question.blocks.map(|(words, points)| {
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S2)
                    .child(heading(words, p))
                    .children(points.into_iter().map(|words| point(words, p)))
            }))
            .children(question.main.map(|words| paragraph(words, p.ink_2)))
            .child(sign_in(s, opened.way));
        (question.title, body, rules::ASK.to_vec())
    } else if let Some(removal) = followed(s, opened.device()) {
        let can_answer = request(s, removal.id.as_deref()).is_some();
        let page = rules::page(removal, can_answer, s.zone());
        let still = rules::still_paired(&s.data.computers, removal).map(Part::Quiet);
        // The keys to change are the longest part, so this stands above them.
        let (keys, lines): (Vec<_>, Vec<_>) =
            page.parts.into_iter().partition(|part| *part == Part::Keys);
        let parts = lines
            .into_iter()
            .chain(still)
            .chain(keys)
            .filter_map(|part| draw_part(s, opened, removal, part));
        (page.title, body.children(parts), page.buttons)
    } else {
        // Its removal has gone, and the next poll closes it.
        (opened.device.name.clone(), body, Vec::new())
    };
    let mut foot = Foot::new([]);
    foot.escape_action(if opened.asks { rules::CANCEL } else { "Close" });
    foot.actions.extend(
        buttons
            .into_iter()
            .map(|button| foot_button(s, &button, opened.asks)),
    );
    // The title's room: the dialog less the head's insets, its gap and its
    // close button.
    let two =
        rune::text::measure(&title, &[], TITLE, None).0 > WIDTH - S16 - S10 - S12 - CONTROL_REGULAR;
    Frame {
        width: WIDTH,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: !opened.asks,
        scroll: true,
        head: Head::new(s, title).wrap_title().title_on_two_lines(two),
        body,
        foot,
    }
}

/// One button of the dialog's foot. In the question the keyboard starts on
/// Cancel, so that a key pressed too soon removes nothing.
fn foot_button(s: &App, shown: &Button, asks: bool) -> FootAction {
    let (press, label) = (shown.act, shown.label);
    let weight = if shown.strong {
        Weight::Primary
    } else {
        Weight::Plain
    };
    let key = match press {
        Act::Start => START,
        Act::Cancel => CANCEL,
        Act::Close => CLOSE,
    };
    let (_, width) = action::draw(&s.palette, label, weight, Size::Form, None, 240.);
    let mut control = action::button(&s.palette, label, weight, Size::Form, true)
        .key(key)
        .tab_index(BODY_TAB);
    if asks && press == Act::Cancel {
        control = control.autofocus();
    }
    FootAction::fixed(pressable(control, move |s, tx| act(s, press, tx)), width)
}

fn styled(words: impl Into<String>, style: TextStyle, ink: rune::Color) -> El {
    text(words.into())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

fn paragraph(words: impl Into<String>, ink: rune::Color) -> El {
    styled(words, QUESTION, ink)
}

fn heading(words: &str, p: &Palette) -> El {
    styled(words, TITLE, p.ink).role("heading")
}

fn point(words: String, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .child(
            text("\u{b7}")
                .font(QUESTION)
                .color(p.ink_3)
                .nowrap()
                .a11y_hidden(),
        )
        .child(paragraph(words, p.ink_2).shrink())
}

/// The sentence that says how the person shows that it's them, with the
/// menu of ways to sign in inside it, or the only way's name.
fn sign_in(s: &InWindow, way: Way) -> El {
    let p = &s.palette;
    let (before, after) = rules::SIGN_IN;
    let name = rules::way_words(way);
    if ways(s).len() == 1 {
        return paragraph(format!("{before} {name} {after}"), p.ink_2);
    }
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(WAY));
    let menu = row()
        .key(WAY)
        .role("button")
        .label(format!("{}, {name}", rules::WAY_MENU))
        .h(CONTROL_SMALL)
        .px(S8)
        .gap(S4)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .hover_fill(p.sheet_2)
        .border(1., p.control_rule)
        .border_layout()
        .focusable(true)
        .keyboard_focus_only()
        .tab_index(BODY_TAB)
        .cursor(rune::Cursor::Pointer)
        .child(
            text(name)
                .font(QUESTION)
                .color(p.ink)
                .nowrap()
                .a11y_hidden(),
        )
        .child(icon(&CHEVRON_DOWN, S12, p.ink_3).a11y_hidden());
    // Word by word, so that the sentence breaks where its line is full and
    // not around the menu. A screen reader gets it whole.
    let words = |part: &'static str| {
        part.split(' ')
            .map(|word| paragraph(word, p.ink_2).nowrap().a11y_hidden())
    };
    row()
        .role("group")
        .label(format!("{before} {name} {after}"))
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S4)
        .children(words(before))
        .child(crate::menu::trigger(pressable(menu, open_ways), open))
        .children(words(after))
}

fn open_ways(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(picked) = opened(s, window).filter(|o| o.asks).map(|o| o.way) else {
        return;
    };
    let ways = ways(s);
    let at = ways.iter().position(|way| *way == picked);
    let items = ways
        .into_iter()
        .map(|way| {
            crate::menu::Item::action(rules::way_words(way), move |s: &mut App, tx: &mut Tx| {
                let window = s.windows.id_of(tx.window_key());
                if let Some(opened) = opened_mut(s, window).filter(|opened| opened.asks) {
                    opened.way = way;
                }
            })
        })
        .collect();
    crate::menu::Opened::new(WAY.into(), rules::WAY_MENU, items)
        .align_start()
        .checked(at)
        .highlight_checked()
        .show(s, tx);
}

/// A small button in the dialog's body.
fn small(
    p: &Palette,
    label: &str,
    key: &str,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(
        action::button(p, label, Weight::Plain, Size::Compact, true)
            .key(key.to_owned())
            .tab_index(BODY_TAB),
        press,
    )
}

fn draw_part(s: &InWindow, opened: &Opened, removal: &Removal, part: Part) -> Option<El> {
    let p = &s.palette;
    Some(match part {
        Part::Line(words) => paragraph(words, p.ink_2),
        Part::Compare(words) => super::desktop::large(words.expose(), p),
        Part::Quiet(words) => paragraph(words, p.ink_3),
        Part::AnswerHere(words) => row()
            .w_full()
            .min_w(0.)
            .center_y()
            .flex_wrap()
            .gap(S8)
            .child(paragraph(words, p.ink_2))
            .child(small(
                p,
                rules::SHOW_REQUEST,
                "account-removal-show-request",
                show_request,
            )),
        Part::Code(code) => styled(code, CODE_SMALL, p.ink_3),
        Part::Keys => return keys(s, opened, removal),
    })
}

/// The keys to change under a removal that is done. Nothing before the vault
/// has answered, and nothing for a device that had none.
fn keys(s: &InWindow, opened: &Opened, removal: &Removal) -> Option<El> {
    let p = &s.palette;
    let part = col().w_full().min_w(0.).gap(S8).pt(S4);
    let rows = match &removal.keys {
        Keys::Reading => return None,
        Keys::Rows(rows) if rows.is_empty() => return None,
        Keys::Unanswered => {
            return Some(
                part.child(paragraph(rules::KEYS_UNANSWERED, p.ink_2))
                    .child(row().child(small(
                        p,
                        rules::OPEN_SIGN_INS,
                        "account-removal-open-sign-ins",
                        |s, tx| {
                            dialog::close(s, tx);
                            crate::panes::sign_ins::open_key(s, None, tx);
                        },
                    ))),
            );
        }
        Keys::Rows(rows) => rows,
    };
    let (shown, more) = rules::rows_shown(rows.len(), opened.all_keys);
    let more = more.map(|words| {
        row().child(small(p, &words, "account-removal-more-keys", |s, tx| {
            let window = s.windows.id_of(tx.window_key());
            if let Some(opened) = opened_mut(s, window) {
                opened.all_keys = true;
            }
            crate::ui::focus(tx, SURFACE);
        }))
    });
    Some(
        part.child(heading(rules::KEYS_HEADING, p))
            .child(
                col().w_full().min_w(0.).gap(S8).role("list").children(
                    rows[..shown]
                        .iter()
                        .map(|row| key_row(s, opened.device(), row)),
                ),
            )
            .children(more)
            .child(paragraph(rules::only_there(&removal.device.name), p.ink_3)),
    )
}

/// One key: its logo and name as Sign-ins & keys shows them, what to do
/// about it, and the ways there and to say that it's done. A done one is
/// crossed out.
fn key_row(s: &InWindow, device: &str, shown: &KeyRow) -> El {
    let p = &s.palette;
    let provider = shown.provider.as_ref().map(|provider| provider.id.as_str());
    let (tile, name) = crate::panes::sign_ins::key_face(s, &shown.id, provider, &shown.name);
    let words = shown.words();
    let line = |words: &str, style: TextStyle, ink| {
        if shown.done {
            styled(words, style, p.ink_3).strike(0, words.len(), None)
        } else {
            styled(words, style, ink)
        }
    };
    let drawn = row()
        .role("listitem")
        .label(if shown.done {
            format!("{name}, done")
        } else {
            format!("{name}, {words}")
        })
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .child(if shown.done { tile.opacity(0.55) } else { tile })
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .child(line(&name, TITLE, p.ink))
                .child(line(&words, QUESTION, p.ink_2)),
        );
    if shown.done {
        return drawn;
    }
    let (id, device, key) = (shown.id.clone(), device.to_owned(), shown.id.clone());
    drawn
        .child(
            small(
                p,
                rules::OPEN_KEY,
                &format!("account-removal-open-{id}"),
                move |s, tx| {
                    dialog::close(s, tx);
                    crate::panes::sign_ins::open_key(s, Some(&id), tx);
                },
            )
            .label(format!("{} {name}", rules::OPEN_KEY)),
        )
        .child(
            small(
                p,
                rules::KEY_DONE,
                &format!("account-removal-done-{key}"),
                move |s, tx| key_done(s, &device, &key, tx),
            )
            .label(format!("{name}: {}", rules::KEY_DONE)),
        )
}

/// The person says that they changed the key `id`, which the removed
/// `device` had. Only a press that counts crosses the row out.
fn key_done(s: &mut App, device: &str, id: &str, tx: &mut Tx) {
    let press = super::actions::press_kind(s, &format!("account-removal-done-{id}"), tx);
    let now = crate::gate::now(s);
    let gate = &s.windows.get(tx.window_key()).gate;
    if gate.check_press(press, now).is_err() {
        return;
    }
    let rows = s
        .panes
        .computers
        .removals
        .iter_mut()
        .filter(|held| held.removal.device.fingerprint == device)
        .filter_map(|held| match &mut held.removal.keys {
            Keys::Rows(rows) => rows.iter_mut().find(|row| row.id == id),
            _ => None,
        });
    for row in rows {
        row.done = true;
    }
    wire::send(
        s,
        Request::KeyDone {
            fingerprint: device.to_owned(),
            key: id.to_owned(),
        },
    );
    crate::ui::focus(tx, SURFACE);
}

/// The lines at the top of Sign-ins & keys that lead back to the keys to
/// change, one for each removed device that still has some.
pub(crate) fn keys_lines(s: &InWindow) -> Vec<El> {
    if !offered(s) || s.panes.computers.removals.is_empty() {
        return Vec::new();
    }
    let p = &s.palette;
    let now = s.fleet_model().now;
    let line = |removal: &Removal| {
        let words = removal.keys_line(now)?;
        let id = removal.device.fingerprint.clone();
        let show = pressable(
            action::button(p, rules::SHOW_KEYS, Weight::Plain, Size::Compact, true)
                .label(format!("{}: {words}", rules::SHOW_KEYS))
                .key(format!("keys-to-change-{id}")),
            move |s, tx| open(s, &id, tx),
        );
        Some(
            row()
                .role("group")
                .label(words.clone())
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S12)
                .padding(S12)
                .radius(RADIUS_CARD)
                .fill(p.ask_wash_quiet)
                .border(1., p.ask_rule_quiet)
                .border_layout()
                .child(styled(words, TITLE, p.ink).grow(1.).shrink())
                .child(show),
        )
    };
    s.panes
        .computers
        .removals
        .iter()
        .filter_map(|held| line(&held.removal))
        .collect()
}
