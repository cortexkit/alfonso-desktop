//! Rendering and input for the account area of the Computers pane.

use alfonso_core::account_login::Standing;
use alfonso_core::gate::Press;
use alfonso_core::panes::computers::add_here::with_sign_in as rules_too;
use alfonso_core::panes::computers::remote::{self, AddStep, Adding, CancelPress, Line, Tone};
use alfonso_core::panes::computers::{self as cards, actions, desktop as rules};
use alfonso_core::panes::device_approvals::{self, OwnRequest};
use alfonso_core::wire::computers::Candidate;
use alfonso_core::wire::remote_pairing::{Class, Decision, State as RemoteState, Write};
use alfonso_fed::AccountEnded;
use rules::{Action, Asks, Button, GainAction, Joining, Look, PairKeys, PairPart, Part};
use rune::{
    El, Key, KeyEvent, Mods, Phase, PhysicalInput, TextEdit, TextStyle, Tx, col, el, row, text,
    text_input,
};

use super::{
    Control, control, control_with_glyph, control_with_mark, gain_line, line, local_name,
    member_line, other_names, pane_key, sheet,
};
use crate::palette::Palette;
use crate::shared_clock;
use crate::source::computer_actions as wire;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{CONTROL_SMALL, RADIUS_CONTROL, S2, S4, S8, S12, TEXT, TITLE};
use crate::ui::{REGULAR, SEMIBOLD, key_cap, pressable};
use crate::views::Component;

pub(super) mod add_here;
pub(crate) mod add_here_scenes;
pub(crate) mod deletion;
pub(crate) mod deletion_scenes;
pub(crate) mod scenes;
mod sign_in;
pub(super) use add_here::large;
pub(crate) use sign_in::GOOGLE;
#[cfg(test)]
tests_in! { computers: mod tests; }

#[derive(Default)]
pub(super) struct State {
    field: TextEdit,
    /// The address the last code was asked for, which the field has again when
    /// the person tries once more: most often only a letter of it is wrong.
    address: String,
    asks: Option<Asks>,
    armed: Option<f64>,
    copied_until: Option<f64>,
    joining_again: Option<WindowId>,
    pub(super) preview: Option<scenes::Preview>,
}

pub(super) fn joining(s: &App) -> Option<Joining> {
    let here = s
        .data
        .computers
        .inventory
        .as_ref()
        .and_then(|i| i.fingerprint.as_deref());
    let mut joining = s.panes.computers.account.joining(here)?;
    if let Joining::Approving { terminal_here, .. } = &mut joining {
        *terminal_here = same_account_here(s);
    }
    Some(joining)
}

pub(super) fn opening_ready(s: &App) -> bool {
    let account = &s.panes.computers.account;
    if account.ended.is_some() || !account.expects_opening_state() {
        return true;
    }
    match joining(s) {
        None | Some(Joining::Sending | Joining::Installing) => false,
        Some(Joining::Joined { computers }) => computers.is_some(),
        Some(Joining::Approving { own: Some(_), .. }) => super::approvals_answered(s),
        Some(_) => true,
    }
}

fn same_account_here(s: &App) -> bool {
    let Some(wanted) = s.panes.computers.account.pending_account_id() else {
        return false;
    };
    matches!(s.panes.computers.add_here.here(), Some(Standing::In(here)) if here.as_str() == wanted)
}

fn waiting_command(s: &InWindow, pane: u64, command: &'static str) -> El {
    let copy = control("Copy", &Control::Plain, Size::Form, &s.palette)
        .key(format!("computers-{pane}-copy-account-devices"))
        .label("Copy command")
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if same_account_here(s) {
                crate::panes::document::outside::copy_text(s, command.into(), tx);
            }
        });
    add_here::command_row(s, command, copy)
}

/// This app's own request to join while it waits, from a named scene's
/// stand-in account state or else the account library, so Device approvals
/// can know its card.
pub(crate) fn own_request(s: &App) -> Option<OwnRequest> {
    if let Some(preview) = &s.panes.computers.desktop.preview {
        return own(&preview.joining).cloned();
    }
    // The local fingerprint filters the list after joining; a pending
    // request does not need to watch the Computers inventory or list.
    s.panes.computers.account.own_request()
}

fn own(joining: &Joining) -> Option<&OwnRequest> {
    match joining {
        Joining::Approving { own, .. } => own.as_ref(),
        _ => None,
    }
}

pub(super) fn area(s: &InWindow, pane: u64, list: &[Candidate]) -> Option<El> {
    let p = &s.palette;
    let preview = s.panes.computers.desktop.preview.as_ref();
    if preview.is_none()
        && let Some(reason) = s.panes.computers.account.ended
    {
        return Some(ended_card(s, pane, reason));
    }
    let joining = preview
        .map(|preview| preview.joining.clone())
        .or_else(|| joining(s))?;
    let continue_in_setup = preview.map_or_else(
        || s.panes.computers.account.waits_for_setup_continue(),
        scenes::Preview::continue_in_setup,
    );
    let can_continue = preview.map_or_else(
        || crate::source::setup::enrollment::resume::available(s),
        scenes::Preview::can_continue_in_setup,
    );
    let step = sign_in_step(&joining);
    if step.is_none() {
        super::sight::gone(s, s.id(), pane, super::sight::ACCOUNT);
    }
    // A deletion card stands in for the whole area while the person is in
    // one of its steps; the row offering it, or a waiting deletion, goes
    // under the account line.
    let deletion = match deletion::draw(s, pane, matches!(joining, Joining::Joined { .. })) {
        Some(deletion::Drawn::Instead(card)) => {
            return Some(col().min_w(0.).gap(crate::ui::scale::S8).child(card));
        }
        Some(deletion::Drawn::After(drawn)) => Some(drawn),
        None => None,
    };
    let account_refusal = s.panes.computers.account.card_refusal();
    let refusal = preview
        .and_then(|preview| preview.refusal.as_deref())
        .or(account_refusal);
    let (title, mut parts) = if let Some((attempt, address)) = email_challenge(s) {
        rules::email_code_steps(address, attempt, refusal)
    } else {
        rules::steps(
            &joining,
            device_approvals::standing(&s.data.device_approvals, own(&joining)),
            s.panes.computers.account.busy,
            refusal,
            s.panes.computers.account.page.is_some()
                || (preview.is_some() && matches!(joining, Joining::Browser { .. })),
            s.panes.computers.desktop.copied_until.is_some()
                || preview.is_some_and(scenes::Preview::copied),
            (s.model.now, s.zone()),
        )
    };
    if add_here::joins_too(s, &joining) {
        parts.push(Part::Line(rules_too::sentence()));
    }
    let pair = active_pair(s, list);
    let (targets, first) = if pair.is_none() {
        (addable(s, list), unpaired(s, list))
    } else {
        (vec![], vec![])
    };
    let gain = rules::gain(
        &joining,
        local_name(s),
        add_here::in_an_account(s),
        &other_names(s, list),
        &targets,
        &first,
        &s.data.computers,
    )
    .or_else(|| {
        let mut closed = pair.is_none().then(|| pairable(s, list))?.into_iter();
        let only = closed.next().filter(|_| closed.next().is_none())?;
        Some(rules::gain_after_allowing(
            super::called(s, &only.fingerprint),
            local_name(s),
        ))
    });
    // The one-step card, when offered, replaces the offer to pair with a
    // single computer; each computer's row still offers that.
    let one_step = pair
        .is_none()
        .then(|| super::one_step::this_app_card(s, pane))
        .flatten();
    let may_be_listed = s.panes.computers.account.may_be_listed()
        || preview.is_some_and(scenes::Preview::may_be_listed);
    let gain = gain
        .filter(|_| one_step.is_none())
        .filter(|gain| {
            !matches!(gain.action, Some(GainAction::SignIn))
                || preview.is_some()
                || s.panes.computers.add_here.here().is_some()
        })
        .map(|gain| gain.after_leaving(may_be_listed));
    // The row that goes on from pairing its computer shows this itself.
    let pair = pair.filter(|(id, ..)| !super::onward::shows(s, s.id(), pane, id));
    let steps = (title.is_some() || !parts.is_empty() || continue_in_setup).then(|| {
        sheet(false, p)
            .key(steps_key(pane))
            .children(title.map(|title| text(title).font(TITLE).color(p.ink).wrap_anywhere()))
            .child(
                col()
                    .min_w(0.)
                    .gap(S8)
                    .pt(S2)
                    .children(continue_in_setup.then(|| {
                        if can_continue {
                            let button = control(
                                crate::dialog::setup::CONTINUE_ADDED,
                                &Control::Plain,
                                Size::Compact,
                                p,
                            )
                            .key(continue_key(pane));
                            let button = pressable(button, |s, tx| {
                                if may_continue(s) {
                                    crate::dialog::setup::open_added_computer(s, tx);
                                }
                            });
                            let words = words(s, rules::continue_here()).grow(1.).shrink();
                            return row()
                                .w_full()
                                .center_y()
                                .gap(S12)
                                .child(words)
                                .child(button);
                        }
                        let message = rules::continue_in_setup();
                        let spoken = message.words.clone();
                        words(s, message)
                            .key(continue_key(pane))
                            .role("status")
                            .label(spoken)
                            .live_region(rune::LiveRegion::Polite)
                    }))
                    .children(parts.into_iter().map(|part| {
                        match part {
                            Part::Line(message) => words(s, message),
                            Part::Code(code) => big_code(code, p),
                            Part::Command(command) => waiting_command(s, pane, command),
                            Part::Field(asks) => field(s, pane, asks),
                            Part::Buttons(buttons) => {
                                // One button of a row is the one to press first.
                                let first = buttons.iter().any(|b| matches!(b.look, Look::Primary));
                                let face = if first {
                                    HoldFace::Plain
                                } else {
                                    HoldFace::Filled
                                };
                                let buttons = group().children(buttons.into_iter().map(|button| {
                                    if matches!(button.look, Look::Hold) {
                                        hold_control(s, pane, button, face)
                                    } else {
                                        button_el(pane, button, None, p, true)
                                    }
                                }));
                                if matches!(joining, Joining::Choosing) {
                                    col()
                                        .min_w(0.)
                                        .child(buttons)
                                        .child(sign_in::legal(s, pane, "account"))
                                } else {
                                    buttons
                                }
                            }
                        }
                    })),
            )
    });
    let steps = steps.map(|el| match step {
        Some(step) => {
            let drawn = super::sight::Drawn {
                place: super::sight::ACCOUNT,
                step: step.to_owned(),
                key: steps_key(pane),
                main: None,
            };
            super::sight::step(s, s.id(), pane, drawn, el)
        }
        None => el,
    });
    let (above_sign_in, steps) = if continue_in_setup {
        (steps, None)
    } else {
        (None, steps)
    };
    Some(
        col()
            .min_w(0.)
            .gap(S8)
            .children(above_sign_in)
            .children(add_here::card(s, pane))
            .children(
                gain.map(|gain| gain_line(s, pane, gain, |action| gain_button(s, pane, action))),
            )
            .children(one_step.map(|view| super::one_step::draw(s, pane, &view, false)))
            .children(steps)
            .children(pair.map(|(id, name, pair)| pairing(s, pane, id, name, pair)))
            .children(matches!(joining, Joining::Joined { .. }).then(|| {
                let words = add_here::member_words(s);
                member_line(
                    s,
                    words,
                    hold_control(s, pane, rules::LEAVE, HoldFace::Quiet),
                )
            }))
            .children(deletion),
    )
}

fn ended_card(s: &InWindow, pane: u64, reason: AccountEnded) -> El {
    let p = &s.palette;
    let rejoining = s.panes.computers.desktop.joining_again == Some(s.id());
    let (title, why) = if rejoining {
        (rules::JOIN_AGAIN, rules::REMOVE_BEFORE_JOIN)
    } else {
        let why = match reason {
            AccountEnded::Removed
                if matches!(
                    s.panes.computers.add_here.here(),
                    Some(
                        alfonso_core::account_login::Standing::NotIn
                            | alfonso_core::account_login::Standing::Removed(_)
                    )
                ) =>
            {
                rules::COMPUTER_REMOVED_REASON
            }
            AccountEnded::Removed => rules::APP_REMOVED_REASON,
            AccountEnded::SignInEnded => rules::SIGN_IN_ENDED_REASON,
        };
        (rules::ACCOUNT_ENDED, why)
    };
    let label = if rejoining {
        "Cancel"
    } else {
        rules::JOIN_AGAIN
    };
    let next = control(label, &Control::Plain, Size::Compact, p)
        .key(format!("computers-{pane}-account-rejoin-{rejoining}"))
        .label(label)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            if s.panes.computers.account.ended == Some(reason)
                && !s.panes.computers.account.busy
                && (s.panes.computers.desktop.joining_again == Some(window)) == rejoining
            {
                s.panes.computers.desktop.joining_again = (!rejoining).then_some(window);
                crate::ui::focus(tx, pane_key(pane));
            }
        });
    sheet(false, p)
        .key(steps_key(pane))
        .child(text(title).font(TITLE).color(p.ink).wrap_anywhere())
        .child(line(why, 12.5, REGULAR, p.ink_2).wrap_anywhere())
        .children(
            s.panes
                .computers
                .account
                .card_refusal()
                .map(|why| line(why, 12.5, REGULAR, p.ink_2).wrap_anywhere()),
        )
        .children((!s.panes.computers.account.busy).then(|| {
            group().child(next).child(hold_control(
                s,
                pane,
                rules::REMOVE_SAVED_ACCOUNT,
                HoldFace::Plain,
            ))
        }))
}

/// The step of signing in the account card shows, by name; none for what it
/// shows without a press of the person's.
fn sign_in_step(joining: &Joining) -> Option<&'static str> {
    match joining {
        Joining::Choosing => Some("ways"),
        Joining::NoKeyStore(_) => Some("key-store"),
        Joining::EmailAddress => Some("address"),
        Joining::Browser { .. } => Some("browser"),
        Joining::TypeCode { .. } => Some("code"),
        Joining::HasAccount { .. } => Some("has-account"),
        _ => None,
    }
}

/// The key of the account card's sign-in steps.
pub(super) fn steps_key(pane: u64) -> String {
    format!("computers-{pane}-account-steps")
}

fn gain_button(s: &App, pane: u64, gain: GainAction<'_>) -> El {
    let label = gain.label(&s.data.computers);
    let (key, action, target) = match gain {
        GainAction::PairComputers(target) => {
            let target = target.clone();
            let key = format!("computers-{pane}-area-pair-{}", target.fingerprint);
            return control(label, &cards::Control::Primary, Size::Form, &s.palette)
                .key(key.clone())
                .max_w(320.)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    super::pairing::open_from_card(s, pane, &target, &key, tx);
                    crate::ui::focus(tx, pane_key(pane));
                });
        }
        GainAction::Join | GainAction::SignIn => ("desktop-join".to_owned(), Action::Choose, None),
        GainAction::Pair(target) => (
            format!("desktop-area-pair-{}", target.fingerprint),
            Action::Pair,
            Some(target.fingerprint.clone()),
        ),
    };
    control(label, &cards::Control::Primary, Size::Form, &s.palette)
        .key(format!("computers-{pane}-{key}"))
        .max_w(320.)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            act(s, pane, action, target.as_deref(), false, tx)
        })
}

pub(super) fn pairable<'a>(s: &App, list: &'a [Candidate]) -> Vec<&'a Candidate> {
    list.iter()
        .filter(|c| {
            c.state == "paired"
                && !super::onward::on_way(s, &c.fingerprint)
                && !s
                    .panes
                    .computers
                    .account
                    .pairings_ended
                    .contains(&c.fingerprint)
                && cards::connected(cards::details(
                    s.data.computers.inventory.as_ref(),
                    &c.fingerprint,
                ))
                && offer_pair(s, &c.fingerprint)
        })
        .collect()
}

/// Those of [`pairable`] that a press can pair this app with: the others said
/// that they take no apps from this computer.
pub(super) fn addable<'a>(s: &App, list: &'a [Candidate]) -> Vec<&'a Candidate> {
    let mut computers = pairable(s, list);
    computers.retain(|computer| !takes_no_apps(s, &computer.fingerprint));
    computers
}

/// Whether the computer `id` said that it takes no apps from this one.
fn takes_no_apps(s: &App, id: &str) -> bool {
    cards::details(s.data.computers.inventory.as_ref(), id)
        .is_some_and(|device| device.refuses_to_add(Class::App))
}

/// The Computers card's pairing targets once the app is in its account and
/// the account list has been read.
pub(in crate::panes) fn pairable_in_account(s: &App) -> Vec<&Candidate> {
    let preview = s.panes.computers.desktop.preview.as_ref();
    let joined = if let Some(preview) = preview {
        matches!(
            preview.joining,
            Joining::Joined {
                computers: Some(Ok(_))
            }
        )
    } else {
        let account = &s.panes.computers.account;
        account.ended.is_none()
            && matches!(
                account.joining(None),
                Some(Joining::Joined {
                    computers: Some(Ok(_))
                })
            )
    };
    // Without an account, changes to the computer list cannot change the notice.
    // Don't read it here: such changes would rebuild Permissions for no reason.
    if !joined {
        return Vec::new();
    }
    let Some(Ok(list)) = s.data.computers.read.as_ref() else {
        return Vec::new();
    };
    pairable(s, &list.devices)
}

/// The computers this one has to be paired with before the app can show their
/// Fonsos. None while the app already shows another computer's, and none while
/// a pairing is under way, which its row shows.
fn unpaired<'a>(s: &App, list: &'a [Candidate]) -> Vec<&'a Candidate> {
    let session = s.data.computer_pairing.session.as_ref();
    if s.panes.computers.account.any_paired()
        || session.is_some_and(|session| !session.step.ended())
    {
        return Vec::new();
    }
    list.iter()
        .filter(|c| {
            c.state == "available"
                && c.online != Some(false)
                && !super::onward::on_way(s, &c.fingerprint)
        })
        .collect()
}

fn offer_pair(s: &App, id: &str) -> bool {
    if let Some(preview) = &s.panes.computers.desktop.preview {
        return preview.pairing(id).is_some_and(|state| !state.paired);
    }
    let account = &s.panes.computers.account;
    account.target(id) && (!account.paired(id) || account.pairings_ended.contains(id))
}

fn active_pair<'a>(
    s: &'a App,
    list: &'a [Candidate],
) -> Option<(&'a str, &'a str, rules::PairState<'a>)> {
    if let Some(preview) = &s.panes.computers.desktop.preview {
        let id = preview.target.as_deref()?;
        list.iter().find(|c| c.fingerprint == id)?;
        return Some((id, super::called(s, id), preview.pairing(id)?.panel?));
    }
    let pair = s.panes.computers.account.pairing.as_ref()?;
    Some((&pair.target, super::called(s, &pair.target), pair_state(s)?))
}

/// How the app's own pairing stands, while there is one.
pub(super) fn pair_state(s: &App) -> Option<rules::PairState<'_>> {
    let account = &s.panes.computers.account;
    account.pair_panel(here_code(s), s.panes.computers.desktop.armed.is_some())
}

/// Whether the app's own pairing with the computer `id` has ended, well or
/// not, and is still shown.
pub(super) fn pair_ended(s: &App, id: &str) -> bool {
    let account = &s.panes.computers.account;
    let pair = account.pairing.as_ref();
    pair.is_some_and(|pair| pair.target == id)
        && matches!(account.pair_keys(), Some(PairKeys::Ended))
}

/// Puts away the app's own pairing once it has ended. Nothing is sent.
pub(super) fn put_pair_away(s: &mut App) {
    let pair = s.panes.computers.account.pairing.as_ref();
    if pair.is_some_and(|pair| pair.here) {
        s.panes.computers.adding = None;
        wire::put_away(&mut s.data);
    }
    s.panes.computers.desktop.armed = None;
    s.panes.computers.account.pairing = None;
}

/// The glyph of a Copy button, before and after it was pressed.
pub(super) fn copy_glyph(mark: rules::Mark) -> &'static rune::Icon {
    sign_in::glyph(mark)
}

fn words(s: &InWindow, message: Line) -> El {
    let p = &s.palette;
    let ink = match message.tone {
        Tone::Main => p.ink,
        Tone::Soft => p.ink_2,
        Tone::Quiet => p.ink_3,
        Tone::Danger => p.write_failure(&message.words),
    };
    super::pairing::quoting(s, &message.words, |words| {
        line(words, 12., REGULAR, ink).min_w(0.).wrap_anywhere()
    })
}

fn big_code(code: String, p: &Palette) -> El {
    let label = rules::code_label(&code);
    line(code, 30., SEMIBOLD, p.ink).role("label").label(label)
}

fn field(s: &App, pane: u64, asks: Asks) -> El {
    let p = &s.palette;
    let label = asks.label();
    let name = format!("desktop-{pane}-field-{asks:?}");
    let own = name.clone();
    row()
        .key(format!("{name}-box"))
        // The field comes some time after the press that leads to it. Until it
        // has the keyboard, what the person types are the list's keys. It
        // takes the keyboard only from its own pane, so nothing is taken from
        // somebody who has gone on elsewhere, or from another window that
        // shows the same step.
        .on_mount(move |_: &mut App, tx: &mut Tx| {
            if tx.focus_within(&pane_key(pane)) {
                crate::ui::focus_when_shown(tx, own.clone());
            }
        })
        .w_full()
        .max_w(320.)
        .min_w(0.)
        .center_y()
        .px(S8)
        .py(S4)
        .radius(RADIUS_CONTROL)
        .border(1., p.rule_2)
        .border_layout()
        .child(
            text_input(
                &s.panes.computers.desktop.field,
                TextStyle::new(13., REGULAR).lh(13. * crate::panes::LINE_HEIGHT),
            )
            .key(name)
            .label(label)
            .single_line()
            .placeholder(label, p.ink_3)
            .color(p.ink)
            .caret(p.ink, p.text_selection)
            .min_w(0.)
            .grow(1.)
            .no_focus_ring()
            .on_edit(|s: &mut App| &mut s.panes.computers.desktop.field)
            .on_input_key(move |s: &mut App, event: &KeyEvent, tx: &mut Tx| {
                if event.mods != Mods::default() {
                    return false;
                }
                let action = match event.key {
                    Key::Enter => Action::Submit(asks),
                    Key::Escape => Action::Stop,
                    _ => return false,
                };
                act(s, pane, action, None, true, tx);
                true
            }),
        )
}

fn group() -> El {
    row().min_w(0.).shrink().center_y().gap(S8).flex_wrap()
}

fn button_el(pane: u64, shown: Button, target: Option<&str>, p: &Palette, keys: bool) -> El {
    let id = match shown.action {
        Action::Way(way) => format!("{}-{}", shown.id, way.name()),
        Action::Pair => format!("{}-{}", shown.id, target.unwrap_or_default()),
        _ => shown.id.into(),
    };
    let target = target.map(str::to_owned);
    if matches!(shown.look, Look::Quiet) {
        // Words only, quiet and link-like: no key letter, reached by Tab, and
        // spoken by its own words.
        let label = shown.label;
        let face = row()
            .h(CONTROL_SMALL)
            .px(S8)
            .center_y()
            .min_w(0.)
            .shrink()
            .radius(RADIUS_CONTROL)
            .role("button")
            .label(label.clone())
            .focusable(true)
            .keyboard_focus_only()
            .cursor(rune::Cursor::Pointer)
            .hover_fill(p.sheet_2)
            .press_fill(p.sheet_3)
            .child(
                rune::text(label)
                    .font(TEXT)
                    .color(p.quiet_link_ink())
                    .min_w(0.)
                    .shrink()
                    .nowrap(),
            );
        return pressable(face, move |s: &mut App, tx: &mut Tx| {
            act(s, pane, shown.action, target.as_deref(), false, tx);
        })
        .key(format!("computers-{pane}-{id}"));
    }
    let look = match shown.look {
        Look::Plain | Look::Quiet => cards::Control::Plain,
        Look::Primary | Look::Armed => cards::Control::Primary,
        Look::Hold => cards::Control::Hold,
        Look::Disabled => {
            return action::button(p, &shown.label, Weight::Primary, Size::Form, false)
                .key(format!("computers-{pane}-{id}"));
        }
    };
    let button = if matches!(shown.action, Action::Way(_)) {
        // A way to sign in is one choice among several, drawn with its own
        // mark; it is not a command.
        let mark = shown.mark.map(|mark| sign_in::mark(mark, p));
        control_with_mark(shown.label, &look, p, mark).press_fill(p.sheet_2)
    } else if let Some(mark) = shown.mark {
        control_with_glyph(shown.label, &look, Size::Form, sign_in::glyph(mark), p)
    } else {
        control(shown.label, &look, Size::Form, p)
    };
    let button = if matches!(shown.look, Look::Armed) {
        button.fill(p.main_fill)
    } else {
        button
    };
    row()
        .center_y()
        .gap(5.)
        .child(button.key(format!("computers-{pane}-{id}")).on_press(
            move |s: &mut App, tx: &mut Tx| {
                act(s, pane, shown.action, target.as_deref(), false, tx);
            },
        ))
        .children(
            shown
                .action
                .key()
                .filter(|_| keys)
                .map(|key| key_cap(key, p)),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leaving {
    Joined,
    Cleanup,
    Unavailable,
    Ended(AccountEnded),
}

pub(crate) fn leaving(s: &App) -> Option<Leaving> {
    if s.panes.computers.account.busy
        || s.panes.computers.desktop.preview.is_some()
        || deletion::replaces_account_line(s)
    {
        return None;
    }
    if let Some(reason) = s.panes.computers.account.ended {
        return Some(Leaving::Ended(reason));
    }
    match joining(s)? {
        Joining::Joined { .. } => Some(Leaving::Joined),
        Joining::CleanupRequired => Some(Leaving::Cleanup),
        Joining::Unavailable { .. } => Some(Leaving::Unavailable),
        _ => None,
    }
}

pub(crate) fn leave_key(pane: u64) -> String {
    format!("computers-{pane}-{}", rules::LEAVE_ID)
}

/// The weight of the button held to leave the account.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HoldFace {
    /// The one thing its card offers.
    Filled,
    /// Beside a button that comes first.
    Plain,
    /// Words at the end of the line about the account, with no key shown.
    Quiet,
}

fn hold_control(s: &InWindow, pane: u64, shown: Button, face: HoldFace) -> El {
    let p = &s.palette;
    let drawn = leaving(s);
    let (fill, ink, done) = match face {
        HoldFace::Filled => (p.ink, p.sheet, p.sheet.alpha(0.25)),
        HoldFace::Plain => (p.sheet, p.ink, p.sheet_2),
        HoldFace::Quiet => (rune::Color::TRANSPARENT, p.ink_2, p.sheet_2),
    };
    let progress = s.window().holds.progress(rules::LEAVE_ID).or_else(|| {
        s.panes
            .computers
            .desktop
            .preview
            .as_ref()
            .and_then(|preview| preview.progress)
    });
    let label = if progress.is_some() {
        actions::KEEP_HOLDING
    } else {
        shown.label.as_ref()
    };
    let hold = row()
        .key(leave_key(pane))
        .role("button")
        .label(label)
        .focusable(true)
        .no_focus_ring()
        .cursor(rune::Cursor::Pointer)
        .h(26.)
        .px(S12)
        .center_y()
        .radius(7.)
        .fill(fill)
        .clip_rounded(7.)
        .children(progress.map(|progress| {
            row()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .a11y_hidden()
                .children([
                    el().grow(progress.max(0.001)).h_full().fill(done),
                    el().grow((1. - progress).max(0.001)).h_full(),
                ])
        }))
        .child(line(label, 12., SEMIBOLD, ink).nowrap())
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down if drawn.is_some() && drawn == leaving(s) => s.begin_account_leave(
                pane,
                false,
                Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                s.release_account_leave(None, tx);
            }
            Phase::Move | Phase::Down => {}
        })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            // Assistive input has no down/up pair; the full timer still runs,
            // once the person has confirmed it to the computer.
            if tx.assistive_press() && drawn.is_some() && drawn == leaving(s) {
                let press = s.press_kind(rules::LEAVE_ID, tx);
                s.begin_account_leave(pane, false, press, tx);
            }
        })
        .on_key_up(|s: &mut App, event, tx| {
            let Key::Text(key) = &event.key else {
                return false;
            };
            s.release_account_leave(Some(key), tx)
        })
        .on_physical_input(|s: &mut App, input, tx| {
            if matches!(input, PhysicalInput::FocusLost) {
                s.reset_focus_lost(tx);
            }
            false
        });
    let hold = if face == HoldFace::Plain {
        hold.border(1., p.action_rule).border_layout()
    } else {
        hold
    };
    row()
        .center_y()
        .gap(5.)
        .child(hold)
        .children((face != HoldFace::Quiet).then(|| key_cap(Action::Leave.key().unwrap(), p)))
}

pub(super) fn confirms_here(s: &App, id: &str) -> bool {
    s.panes
        .computers
        .account
        .pairing
        .as_ref()
        .is_some_and(|pair| pair.here && pair.target == id)
}

pub(super) fn on_computer(s: &InWindow, pane: u64, id: &str, name: &str) -> Option<El> {
    let p = &s.palette;
    let preview = s.panes.computers.desktop.preview.as_ref();
    let account = &s.panes.computers.account;
    if let Some(line) = outside_account(s, pane, id, name) {
        return Some(line);
    }
    let pairing = if let Some(preview) = preview {
        preview.pairing(id).is_some_and(|pair| pair.panel.is_some())
    } else {
        if !matches!(joining(s), Some(Joining::Joined { .. })) {
            return None;
        }
        account
            .pairing
            .as_ref()
            .is_some_and(|pair| pair.target == id)
            || account.companion_pairing() == Some(id)
    };
    if pairing {
        return Some(line(rules::pairing_row(name), 12., REGULAR, p.ink_3).wrap_anywhere());
    }
    offer_pair(s, id).then(|| {
        let closed = takes_no_apps(s, id);
        let words = if closed {
            let how = rules::takes_no_apps(name, local_name(s));
            format!("{} {how}", rules::not_paired(name))
        } else {
            rules::not_paired(name)
        };
        group().child(row_words(words, p)).children(
            (account.pairing.is_none() && account.companion_pairing().is_none() && !closed)
                .then(|| button_el(pane, rules::PAIR, Some(id), p, preview.is_none())),
        )
    })
}

/// What a computer's row says of this app, which gives way to the button
/// beside it.
fn row_words(words: String, p: &Palette) -> El {
    line(words, 12., REGULAR, p.ink_3)
        .min_w(0.)
        .shrink()
        .wrap_anywhere()
}

/// The line of a paired computer while this app is in no account, with the
/// account card's own way in: the card then shows the steps.
fn outside_account(s: &App, pane: u64, id: &str, name: &str) -> Option<El> {
    let p = &s.palette;
    let joining = match &s.panes.computers.desktop.preview {
        Some(preview) => preview.joining.clone(),
        None => joining(s)?,
    };
    let local = local_name(s);
    let words = rules::outside_account(&joining, local, name)?;
    let read = s.data.computers.read.as_ref()?.as_ref().ok()?;
    let list = read.devices.as_slice();
    list.iter()
        .find(|c| c.fingerprint == id && c.state == "paired")?;
    let gain = rules::gain(
        &joining,
        local,
        add_here::in_an_account(s),
        &other_names(s, list),
        &[],
        &[],
        &s.data.computers,
    );
    let label = gain?.action?.label(&s.data.computers);
    let button = control(label, &cards::Control::Primary, Size::Form, p)
        .key(format!("computers-{pane}-row-join-{id}"))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            act(s, pane, Action::Choose, None, false, tx);
            tx.scroll_into_view_in(format!("computers-{pane}"), steps_key(pane));
        });
    Some(group().child(row_words(words, p)).child(button))
}

fn pairing(s: &InWindow, pane: u64, id: &str, name: &str, pair: rules::PairState<'_>) -> El {
    let p = &s.palette;
    let keys = s.panes.computers.desktop.preview.is_none();
    let item = |button| button_el(pane, button, Some(id), p, keys);
    let joined_again = s.panes.computers.account.joined_again(id);
    let joined_again = joined_again.then(|| rules::joined_again(name, &pair));
    sheet(false, p)
        .key(format!("computers-{pane}-desktop-pair-panel"))
        .children(
            rules::pairing_title(name, &pair)
                .map(|title| text(title).font(TITLE).color(p.ink).wrap_anywhere()),
        )
        .children(joined_again.flatten().map(|message| words(s, message)))
        .children(
            rules::pairing(name, pair)
                .into_iter()
                .map(|part| match part {
                    PairPart::Buttons(buttons) => group().children(buttons.into_iter().map(item)),
                    part => pair_part(s, part),
                }),
        )
}

/// A line or the codes of the app's own pairing. Its buttons are drawn where
/// they are pressed.
pub(super) fn pair_part(s: &InWindow, part: PairPart) -> El {
    let p = &s.palette;
    match part {
        PairPart::Line(message) => words(s, message),
        PairPart::Buttons(_) => el(),
        PairPart::Codes(codes) => {
            row()
                .min_w(0.)
                .gap(28.)
                .flex_wrap()
                .children(codes.into_iter().map(|(label, code)| {
                    col()
                        .gap(S2)
                        .child(line(label, 11., REGULAR, p.ink_3))
                        .child(match code {
                            Some(code) => big_code(code, p),
                            None => line(rules::WAIT_CODE, 12., REGULAR, p.ink_3),
                        })
                }))
        }
    }
}

fn here_code(s: &App) -> Option<&str> {
    let state = &s.data.remote_pairing;
    let notice = state.notice.as_ref()?;
    match &notice.state {
        RemoteState::Code { code, .. }
            if notice.attempt_id.is_some() && notice.attempt_id == state.attempt_id =>
        {
            Some(code)
        }
        _ => None,
    }
}

fn email_challenge(s: &App) -> Option<(u64, &str)> {
    let desktop = &s.panes.computers.desktop;
    let address = desktop.address.trim();
    let attempt = s.panes.computers.account.email_attempt()?;
    (desktop.preview.is_none() && !address.is_empty()).then_some((attempt, address))
}

/// The keys Tab steps through on the account cards, for controls without
/// letter or number shortcuts.
fn continue_key(pane: u64) -> String {
    format!("computers-{pane}-continue-in-setup")
}

/// Whether this computer's approval can be opened again from here.
fn may_continue(s: &App) -> bool {
    s.panes.computers.account.waits_for_setup_continue()
        && crate::source::setup::enrollment::resume::available(s)
}

pub(super) fn controls(s: &App, pane: u64) -> Vec<String> {
    let offered = deletion::signing_in(s).is_none()
        && s.panes.computers.desktop.preview.is_none()
        && matches!(joining(s), Some(Joining::HasAccount { .. }));
    let mut keys: Vec<_> = offered
        .then(|| format!("computers-{pane}-{}", rules::SECOND_ACCOUNT_ID))
        .into_iter()
        .collect();
    if email_challenge(s).is_some() {
        keys.extend(
            [rules::CHANGE_ADDRESS, rules::SEND_AGAIN].map(|id| format!("computers-{pane}-{id}")),
        );
    }
    keys.extend(may_continue(s).then(|| continue_key(pane)));
    keys.extend(add_here::legal_keys(s, pane));
    let account = s
        .panes
        .computers
        .desktop
        .preview
        .as_ref()
        .map(|preview| &preview.joining);
    if deletion::signing_in(s).is_none()
        && account.cloned().or_else(|| joining(s)) == Some(Joining::Choosing)
    {
        keys.extend(sign_in::legal_keys(pane, "account"));
    }
    keys
}

/// The account's keys run before the other controls in the Computers pane.
pub(super) fn key(s: &mut App, pane: u64, name: &str, tx: &mut Tx) -> bool {
    if s.panes.computers.account.ended.is_some() {
        let window = s.windows.id_of(tx.window_key());
        if name == "escape" && s.panes.computers.desktop.joining_again == Some(window) {
            s.panes.computers.desktop.joining_again = None;
            crate::ui::focus(tx, pane_key(pane));
            return true;
        }
        if Some(name) == Action::Leave.key() {
            let press = s.key_press(tx);
            s.begin_account_leave(pane, true, press, tx);
            return true;
        }
        return false;
    }
    // While a deletion card stands in for the account line, only its own
    // sign-in takes the account's keys.
    let deleting = deletion::signing_in(s);
    if deleting.is_none() && deletion::replaces_account_line(s) {
        return false;
    }
    let Some(joining) = deleting.or_else(|| joining(s)) else {
        return false;
    };
    // A pairing's own prompt comes before every other key of the area.
    if s.panes.computers.account.pair_keys().is_none() && add_here::key(s, pane, name, tx) {
        return true;
    }
    let list = s
        .data
        .computers
        .read
        .as_ref()
        .and_then(|list| list.as_ref().ok())
        .map_or(&[][..], |list| list.devices.as_slice());
    let can_choose = !matches!(joining, Joining::NotJoined { .. })
        || list.iter().any(|c| c.state != "unavailable");
    let Some(action) = rules::key(
        name,
        &joining,
        can_choose,
        s.panes.computers.account.pair_keys(),
    ) else {
        return false;
    };
    if action == Action::Leave {
        let press = s.key_press(tx);
        s.begin_account_leave(pane, true, press, tx);
    } else {
        let target = if action == Action::Pair {
            let targets = addable(s, list);
            let target = match targets.as_slice() {
                [only] => Some(only.fingerprint.as_str()),
                _ => super::cursor_computer(s, tx.window_key(), pane)
                    // The two computers are paired first, in the same row.
                    .filter(|c| c.state == "paired")
                    .map(|c| c.fingerprint.as_str())
                    .filter(|id| {
                        super::visible_open(s, tx.window_key(), pane) == Some(*id)
                            && offer_pair(s, id)
                            && !takes_no_apps(s, id)
                    }),
            };
            let Some(target) = target else {
                return false;
            };
            Some(target.to_owned())
        } else {
            None
        };
        act(s, pane, action, target.as_deref(), true, tx);
    }
    true
}

/// Shows the ways to sign in where nobody has begun yet. It changes nothing
/// outside this app.
pub(super) fn start_choosing(s: &mut App, window: impl Which) -> bool {
    let begins = !s.windows.get(window).gate.looks_only() && offers_sign_in(s);
    if begins {
        s.panes.computers.account.choose();
    }
    begins
}

pub(super) fn offers_sign_in(s: &App) -> bool {
    s.panes.computers.desktop.preview.is_none()
        && s.panes.computers.account.ended.is_none()
        && !s.panes.computers.account.checking_key_store()
        && deletion::signing_in(s).is_none()
        && matches!(joining(s), Some(Joining::NotJoined { .. }))
}

/// A press of `action`, by pointer or (`key`) by its pane key, for the
/// computer `target` where it names one.
pub(super) fn act(
    s: &mut App,
    pane: u64,
    action: Action,
    target: Option<&str>,
    key: bool,
    tx: &mut Tx,
) {
    if s.windows.get(tx.window_key()).gate.looks_only()
        || s.panes.computers.desktop.preview.is_some()
        || s.panes.computers.account.ended.is_some()
    {
        return;
    }
    let deleting = deletion::signing_in(s);
    let Some(joining) = deleting.clone().or_else(|| joining(s)) else {
        return;
    };
    // A press in the deletion's sign-in names the deletion to the gate.
    let operation = |action: Action| match deleting {
        Some(_) => alfonso_core::panes::computers::deletion::sign_in_operation(action),
        None => action.operation(""),
    };
    let control = match action {
        Action::Copy => "desktop-copy-code",
        Action::CopyAndOpen => "desktop-copy-open",
        Action::Open => "desktop-open-again",
        Action::SecondAccount => rules::SECOND_ACCOUNT_ID,
        Action::ChangeAddress(_) => rules::CHANGE_ADDRESS,
        Action::SendAgain(_) => rules::SEND_AGAIN,
        _ => action.key().unwrap_or("desktop-action"),
    };
    let press = if key {
        s.key_press(tx)
    } else {
        s.press_kind(control, tx)
    };
    if press == Press::Refused {
        return;
    }
    match action {
        Action::Choose
            if matches!(
                joining,
                Joining::NotJoined { .. }
                    | Joining::Failed(_)
                    | Joining::HasAccount { .. }
                    | Joining::Browser { silent: true, .. }
            ) && !s.panes.computers.account.checking_key_store() =>
        {
            s.panes.computers.account.choose();
            crate::ui::focus(tx, pane_key(pane));
        }
        Action::TryKeyStore => {
            // This press goes on with the earlier one that the failed check
            // stopped, so the gate is asked for that one's operation.
            let too = s.panes.computers.account.for_computer_too();
            let operation = |stopped: Action| match stopped {
                Action::Way(way) => rules_too::sign_in(way, too),
                Action::SecondAccount => {
                    let tried = s.panes.computers.account.key_store_way();
                    stopped.operation(tried.map_or("", |way| way.name()))
                }
                stopped => operation(stopped),
            };
            if let Some(stopped) = s.panes.computers.account.key_store_press()
                && matches!(joining, Joining::NoKeyStore(_))
                && operation(stopped).is_none_or(|operation| {
                    s.allows_press(tx.window_key(), control, &operation, press)
                })
            {
                s.panes.computers.account.try_key_store();
                crate::ui::focus(tx, pane_key(pane));
            }
        }
        Action::Reopen
            if matches!(joining, Joining::NotOpened(_) | Joining::Unavailable { .. }) =>
        {
            s.panes.computers.account.reopen();
            crate::ui::focus(tx, pane_key(pane));
        }
        Action::Collect if matches!(joining, Joining::Unproven(_)) => {
            s.panes.computers.account.collect();
            crate::ui::focus(tx, pane_key(pane));
        }
        Action::Stop if rules::key("escape", &joining, true, None) == Some(Action::Stop) => {
            if joining == Joining::AddingComputer {
                crate::source::account_login::cancel(s);
            } else {
                crate::source::account_login::retire_sign_in(s);
            }
            s.panes.computers.account.stop();
            crate::ui::focus(tx, pane_key(pane));
        }
        Action::SecondAccount if deleting.is_none() => {
            if let Joining::HasAccount { tried, .. } = &joining {
                let operation = action.operation(tried.name()).unwrap();
                if s.allows_press(tx.window_key(), control, &operation, press) {
                    crate::source::account_login::retire_sign_in(s);
                    s.panes.computers.account.sign_in_second();
                    crate::ui::focus(tx, pane_key(pane));
                }
            }
        }
        Action::Way(way)
            if (joining == Joining::Choosing || matches!(joining, Joining::HasAccount { .. }))
                && !s.panes.computers.account.checking_key_store() =>
        {
            // A sign-in to delete the account adds nothing to it.
            let too = deleting.is_none() && add_here::joins_too(s, &joining);
            let operation = if too {
                rules_too::sign_in(way, too)
            } else {
                operation(action)
            };
            if s.allows_press(tx.window_key(), control, &operation.unwrap(), press) {
                crate::source::account_login::retire_sign_in(s);
                s.panes.computers.account.sign_in_for(too);
                s.panes.computers.account.sign_in(way, None);
                crate::ui::focus(tx, pane_key(pane));
            }
        }
        Action::ChangeAddress(drawn) | Action::SendAgain(drawn) if deleting.is_none() => {
            let Some((current, address)) = email_challenge(s) else {
                return;
            };
            if current != drawn {
                return;
            }
            if matches!(action, Action::ChangeAddress(_)) {
                s.panes.computers.account.change_address();
            } else {
                let address = address.to_owned();
                let request = action.operation(&current.to_string()).unwrap();
                if !s.allows_press(tx.window_key(), control, &request, press) {
                    return;
                }
                // A fast reply can skip the frame with no field. Never leave
                // the previous code in the box for a new challenge.
                s.panes.computers.desktop.field = TextEdit::new("");
                s.panes.computers.account.send_again(address);
            }
            crate::ui::focus(tx, pane_key(pane));
        }
        Action::Submit(asks) if joining.asks() == Some(asks) => {
            let text = s.panes.computers.desktop.field.text.clone();
            if !text.trim().is_empty()
                && let Some(operation) = operation(action)
                && s.allows_press(tx.window_key(), control, &operation, press)
            {
                match asks {
                    Asks::Address => {
                        s.panes.computers.desktop.address.clone_from(&text);
                        s.panes
                            .computers
                            .account
                            .sign_in(rules::Way::Email, Some(text));
                    }
                    Asks::Code => s.panes.computers.account.verify(text),
                }
                crate::ui::focus(tx, pane_key(pane));
            }
        }
        Action::CancelJoin
            if matches!(joining, Joining::Approving { .. } | Joining::Unproven(_)) =>
        {
            if !s.panes.computers.account.busy
                && s.allows_press(
                    tx.window_key(),
                    control,
                    &action.operation("").unwrap(),
                    press,
                )
            {
                crate::source::account_login::cancel(s);
                s.panes.computers.account.change_account(false);
            }
        }
        Action::Copy | Action::CopyAndOpen | Action::Open => {
            sign_in::act(s, joining, action, control, press, tx);
        }
        Action::Pair if matches!(joining, Joining::Joined { .. }) => {
            if let Some(id) = target {
                start_pair(s, tx.window_key(), pane, id, press);
            }
        }
        Action::Answer(matches)
            if matches!(
                s.panes.computers.account.pair_keys(),
                Some(PairKeys::Prompt)
            ) =>
        {
            let clock = shared_clock::now(s, tx);
            let armed = s
                .panes
                .computers
                .desktop
                .armed
                .is_some_and(|until| until > clock.seconds());
            let here = s
                .panes
                .computers
                .account
                .pairing
                .as_ref()
                .is_some_and(|pair| pair.here);
            if rules::arm_match(matches, armed, here, press) {
                if s.windows
                    .get(tx.window_key())
                    .gate
                    .check_press(press, crate::gate::now(s))
                    .is_ok()
                {
                    let until = clock.seconds() + actions::ARMED_FOR.as_secs_f64();
                    s.panes.computers.desktop.armed = Some(until);
                    tx.wake_at(clock.wake(until));
                }
                return;
            }
            s.panes.computers.desktop.armed = None;
            if s.allows_press(
                tx.window_key(),
                control,
                &action.operation("").unwrap(),
                press,
            ) {
                if s.panes
                    .computers
                    .account
                    .pairing
                    .as_ref()
                    .is_some_and(|pair| pair.here)
                    && let Some(attempt_id) = s.data.remote_pairing.attempt_id.clone()
                {
                    wire::send(
                        s,
                        Write::Confirm {
                            attempt_id,
                            decision: if matches {
                                Decision::Confirm
                            } else {
                                Decision::Decline
                            },
                        },
                    );
                }
                s.panes.computers.account.answer(matches);
            }
        }
        Action::CancelPair
            if matches!(
                s.panes.computers.account.pair_keys(),
                Some(PairKeys::Working | PairKeys::Prompt)
            ) =>
        {
            if s.windows
                .get(tx.window_key())
                .gate
                .check_press(press, crate::gate::now(s))
                .is_ok()
            {
                if s.panes
                    .computers
                    .account
                    .pairing
                    .as_ref()
                    .is_some_and(|pair| pair.here)
                    && let CancelPress::Send(send) = remote::cancel_press(
                        s.panes
                            .computers
                            .adding
                            .as_ref()
                            .map(|(_, _, adding)| adding),
                        &s.data.remote_pairing,
                    )
                {
                    // Not while the person is still to confirm it: the app's
                    // side and the computer's end together.
                    if !s.allows_press(tx.window_key(), control, &send.operation, press) {
                        return;
                    }
                    wire::send(s, send.write);
                }
                s.panes.computers.desktop.armed = None;
                s.panes.computers.account.cancel_pair();
            }
        }
        Action::Check if matches!(s.panes.computers.account.pair_keys(), Some(PairKeys::Ended)) => {
            s.panes.computers.account.check()
        }
        Action::Done if matches!(s.panes.computers.account.pair_keys(), Some(PairKeys::Ended)) => {
            put_pair_away(s);
        }
        _ => {}
    }
}

fn start_pair(s: &mut App, which: impl Which, pane: u64, id: &str, press: Press) {
    if s.panes.computers.account.pairings_ended.contains(id)
        && s.windows
            .get(which)
            .panes
            .computers
            .panes
            .get(&pane)
            .and_then(|pick| pick.pair_again.as_deref())
            != Some(id)
    {
        return;
    }
    let Some(computer) = s
        .data
        .computers
        .read
        .as_ref()
        .and_then(|list| list.as_ref().ok())
        .and_then(|list| {
            list.devices
                .iter()
                .find(|computer| computer.fingerprint == id)
        })
    else {
        alfonso_core::log_line!("pairing: Pair pressed for a computer no longer listed");
        return;
    };
    let name = computer.name.clone();
    alfonso_core::log_line!("pairing: Pair pressed for {name}");
    if let Some(why) = s.panes.computers.account.cant_pair(id) {
        alfonso_core::log_line!("pairing: nothing started with {name}: {why}");
        return;
    }
    // This app's side alone never pairs: the target opens an attempt only
    // when a computer paired with it asks, and this computer asks only when
    // the app asks it to, for the app's own key. Without that ask the
    // attempt could only wait until it ran out, so nothing starts.
    let cant_ask = if s.panes.computers.account.own.is_none() {
        Some("the account library gave no key for this app".to_owned())
    } else if computer.state != "paired" {
        Some(format!(
            "this computer isn’t paired with it (its state is {:?})",
            computer.state
        ))
    } else if s.panes.computers.adding_open(&s.data.remote_pairing) {
        Some("another attempt to add a device here is still open".to_owned())
    } else {
        None
    };
    if let Some(why) = cant_ask {
        alfonso_core::log_line!(
            "pairing: nothing started with {name}: this computer can't be asked to confirm, as {why}"
        );
        let words = rules::cant_ask(local_name(s), super::called(s, id));
        s.panes
            .computers
            .account
            .refuse_pair(id.into(), name, words);
        return;
    }
    if !s.allows_press(
        which,
        "desktop-pair",
        &Action::Pair.operation(id).unwrap(),
        press,
    ) {
        alfonso_core::log_line!("pairing: the press for {name} wasn't let through");
        return;
    }
    let Some(device) = s.panes.computers.account.own.clone() else {
        return;
    };
    wire::put_away(&mut s.data);
    s.panes.computers.match_armed = None;
    let window = s.windows.id_of(which);
    s.panes.computers.adding = Some((
        window,
        pane,
        Adding {
            target: id.into(),
            step: AddStep::Started {
                device: rules::APP_NAME.into(),
                class: Class::App,
            },
        },
    ));
    alfonso_core::log_line!("pairing: asking this computer to open an attempt with {name}");
    wire::send(
        s,
        Write::Open {
            target: id.into(),
            device,
            class: Class::App,
        },
    );
    s.panes.computers.account.pair(id.into(), name);
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if let Some(window) = s.panes.computers.desktop.joining_again {
        let showing = s.windows.ids().contains(&window)
            && s.shown_panes(window)
                .iter()
                .any(|(_, component)| *component == Component::Computers);
        if !showing {
            s.panes.computers.desktop.joining_again = None;
        } else if s.panes.computers.account.ended.is_none()
            && s.panes.computers.account.is_in_none()
        {
            s.panes.computers.desktop.joining_again = None;
            s.panes.computers.account.choose();
        }
    }
    let added = add_here::poll(s, tx);
    let joining = deletion::signing_in(s).or_else(|| joining(s));
    let asks = joining.as_ref().and_then(Joining::asks);
    let mut changed = deletion::poll(s);
    if s.panes.computers.desktop.preview.is_none() && s.panes.computers.desktop.asks != asks {
        let state = &mut s.panes.computers.desktop;
        state.asks = asks;
        state.field = match asks {
            // The address of the last try stands there to be corrected, and is
            // selected, so that typing another one replaces it.
            Some(Asks::Address) => {
                let mut address = TextEdit::new(&state.address);
                address.set_selection(0, state.address.len());
                address
            }
            _ => TextEdit::new(""),
        };
        changed = true;
    }
    let now = shared_clock::now(s, tx).seconds();
    if let Some(until) = s.panes.computers.desktop.armed
        && (now >= until
            || !matches!(
                s.panes.computers.account.pair_keys(),
                Some(PairKeys::Prompt)
            ))
    {
        s.panes.computers.desktop.armed = None;
        changed = true;
    }
    if let Some(until) = s.panes.computers.desktop.copied_until
        && (now >= until || !matches!(joining, Some(Joining::Browser { .. })))
    {
        s.panes.computers.desktop.copied_until = None;
        changed = true;
    }
    changed |= confirming_ended(s) || added;
    note_page_left(s);
    if s.panes.computers.account.unreadable_unseen() && computers_shown(s) {
        s.panes.computers.account.unreadable_seen();
    }
    // First the pairing that takes this app along, which looks at the end of
    // the computers' pairing before the row's way takes it over.
    let together = crate::source::computer_pairing::together::poll(s);
    super::onward::poll(s) || together || changed
}

/// The line saying that the account may still list this app stays until the
/// person leaves the page it is on: until no window shows a Computers pane
/// any more, after one did.
fn note_page_left(s: &mut App) {
    if !s.panes.computers.account.says_listed() {
        return;
    }
    let shown = computers_shown(s);
    if let Some(listed) = s.panes.computers.account.listed_after_page(shown) {
        s.panes.computers.account.set_may_be_listed(listed);
    }
}

/// Whether some window shows a Computers pane, with the account's card in it.
pub(super) fn computers_shown(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        s.shown_panes(window)
            .iter()
            .any(|(_, component)| *component == Component::Computers)
    })
}

/// If the confirming computer could not open the attempt or saw it fail,
/// ends the app's pairing. Update the account only once: each change marks
/// the attempt's panel to be drawn again.
fn confirming_ended(s: &mut App) -> bool {
    let Some(pair) = s.panes.computers.account.pairing.as_ref() else {
        return false;
    };
    if !pair.here || matches!(s.panes.computers.account.pair_keys(), Some(PairKeys::Ended)) {
        return false;
    }
    let here = remote::this_computer_in_a_command(s.data.computers.inventory.as_ref());
    let Some(words) = remote::confirming_failed(
        &s.data.remote_pairing,
        (super::called(s, &pair.target), here.as_deref()),
    ) else {
        return false;
    };
    alfonso_core::log_line!(
        "pairing: this computer's side of the attempt with {} ended: {words}",
        pair.name
    );
    if s.panes.computers.desktop.armed.is_some() {
        s.panes.computers.desktop.armed = None;
    }
    let not_allowed = remote::not_allowed(&s.data.remote_pairing);
    let account = &mut s.panes.computers.account;
    account.confirming_failed(words, not_allowed);
    true
}
