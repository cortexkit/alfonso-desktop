//! The answer rows of an approval card as its foot draws them, settled by
//! the card's rules: which choices show, in what order and words, and which
//! the person can press now. A press reads the same rows
//! ([`answerable`]), so a choice that is hidden, disabled or out of date
//! never answers, whether by pointer, key or a screen reader.

use alfonso_core::fleet_secret_card::Action;
use alfonso_core::fleet_secret_card::{Refusal, paired::ready::State};
use alfonso_core::model::Ask;
use alfonso_core::panes::approval_key::{CardFace, CardStage};
use alfonso_core::panes::ask_dialog::answer::Armed;
use alfonso_core::panes::ask_dialog::approval::{self, sheet};
use alfonso_core::wire::consent::Card;

use super::{Opened, allow_withheld, allows_vault, must_retry};
use crate::panes::ask_dialog::{
    Dialog, lasting, preview, send, settings_card, shown, sight, vault_home,
};
use crate::state::{App, WindowId};

/// The card's sheet for window `which`, before its rows are settled.
#[allow(
    clippy::too_many_arguments,
    reason = "the sheet’s own inputs, named once"
)]
pub(super) fn sheet_for<'a>(
    s: &'a App,
    which: WindowId,
    opened: &'a Opened,
    q: &'a Ask,
    held: Option<&'a Card>,
    gone: bool,
    notice: Option<sheet::Notice<'a>>,
    computer: Option<&'a str>,
) -> sheet::Sheet<'a> {
    let exchange = &opened.exchange;
    sheet::show(
        held,
        q,
        held.and_then(|card| super::spend::media_agent(s, card))
            .or_else(|| s.model.agent(&q.agent))
            .map(|agent| agent.name.as_str()),
        sheet::State {
            now: opened.card_now(s),
            clock: opened.card_clock(s),
            folds: &opened.approval_folds,
            vault: &opened.vault,
            vault_stop: opened.vault_stop(&s.panes.ask_dialog),
            hide_decline: opened.hides_decline(&s.panes.ask_dialog),
            armed: opened.current_arm().and_then(|(armed, _)| match armed {
                Armed::Option(at) => Some(at),
                _ => None,
            }),
            sending: exchange
                .sending
                .then_some(opened.approval_sending)
                .flatten()
                .filter(|(_, round)| Some(*round) == opened.approval_round)
                .map(|(index, _)| index),
            can_act: !gone && send::can_act(s, which),
            danger_open: opened.danger_open,
            secret_field: opened.secret.is_some(),
            notice,
            computer,
            connect_here: opened.connects_here(s),
            settings_here: opened.change.waits()
                || settings_card::approvable_here(s, Some(which), &opened.id),
            picks: Some(&opened.card_picks),
            flow_keys: opened.flow_keys.as_ref(),
            headline_lines: &super::headline_lines,
        },
    )
}

/// Hide grants this computer cannot give. When it can confirm for a paired
/// computer but isn't registered there yet, offer registration instead.
/// Setup never approves the request. The next press must still match the
/// pairing drawn on the card.
pub(super) fn settle(
    s: &App,
    which: WindowId,
    opened: &Opened,
    q: &Ask,
    can_act: bool,
    foot: &mut sheet::Foot<'_>,
) {
    let target = opened.paired_target.borrow();
    if target.is_none() && allow_withheld(s, &opened.id) {
        if s.data
            .approvals
            .computer_of(&opened.id)
            .is_some_and(|computer| {
                s.data.approval_keys.routed(computer) && !s.data.approval_keys.known(computer)
            })
        {
            quiet_grants(foot);
        } else {
            drop_grants(foot);
        }
    }
    // Allow of a card with a temporary preview waits until its text is
    // shown whole in this window; Decline never waits for it.
    if s.data
        .approvals
        .cards
        .get(&opened.id)
        .is_some_and(|card| preview::withholds_allow(s, which, opened, card))
    {
        for choice in rows_mut(foot).filter(|row| row.option.grant) {
            choice.state = sheet::ChoiceState::Quiet;
        }
    }
    // A fleet card keeps its Allow only while its own route's checks hold
    // there. On this computer's list: who it is, its vault's authority on
    // the current connection and the card's own times. On a paired
    // computer's list: the link that served it, who that computer is, this
    // desktop's readiness there and the card's own times; no vault is
    // asked anything for it. Where that computer holds no approval key for
    // this desktop, the shared setup step stands in Allow's place.
    let fleet = s
        .data
        .approvals
        .cards
        .get(&opened.id)
        .map_or_else(|| opened.drawn_fleet(), |card| card.fleet.is_some());
    let paired_fleet = fleet && s.data.approvals.computer_of(&opened.id).is_some();
    // The row this opening is sending stays, as it is being sent.
    let sending = opened
        .exchange
        .sending
        .then_some(opened.approval_sending)
        .flatten()
        .filter(|(_, round)| Some(*round) == opened.approval_round)
        .map(|(index, _)| index);
    let attempts = &s.panes.ask_dialog.fleet_attempts;
    // Nor while any press's Allow of the same filing, in any window, is
    // on its way, was granted, ended or can't be known, or a Decline went:
    // only a wait the person's check asked for keeps it shown, refusing a
    // press until the wait is over.
    let fleet_review = (fleet && !paired_fleet)
        .then(|| vault_home::fleet_review(s, opened, s.model.now).map(|review| review.key()));
    let held = if paired_fleet {
        send::paired_fleet_review(s, which, opened, s.model.now).map(|review| {
            // On a paired computer's list, while a press anywhere holds the
            // filing, from its check of the person on, or handed it on.
            !s.panes.ask_dialog.fleet_paired.allows(&review.key())
        })
    } else {
        match &fleet_review {
            Some(Ok(key)) => Ok(!attempts.shows_allow(key)),
            Some(Err(refusal)) => Err(*refusal),
            None => Ok(false),
        }
    };
    // A card that offers a choice of signed records can still be allowed with
    // one of them, whatever its short durations wait for, unless its answer
    // is on its way or was given.
    let offers = s
        .data
        .approvals
        .cards
        .get(&opened.id)
        .is_some_and(|card| card.offers_records() && !send::answers_otherwise(s, card));
    let drops = match &held {
        Err(_) => true,
        Ok(_) => !paired_fleet && (!allows_vault(s, opened) || must_retry(s, opened)),
    };
    let home_pending = opened.vault_home.settled().is_none();
    let pending = match held {
        Err(refusal @ (Refusal::Home | Refusal::Machine)) if fleet && !paired_fleet => {
            // A Decline is held for the filing even before its machine is
            // known. A late read cannot offer Allow in its place.
            let held = s.data.approvals.cards.get(&opened.id).is_some_and(|card| {
                alfonso_core::fleet_secret_card::local::AttemptKey::decline(
                    card,
                    vault_home::trusted_machine(s),
                )
                .is_some_and(|key| !attempts.shows_allow(&key))
            });
            !held && vault_home::fleet_read_pending(s, which, opened, refusal)
        }
        Err(Refusal::Machine) => vault_home::holder(s, &opened.id).is_none(),
        Err(Refusal::Readiness) if paired_fleet => {
            matches!(
                send::paired_fleet_readiness(s, which, opened, s.model.now),
                Ok(State::Unread)
            ) || s.data.approval_keys.key_lookup_pending()
        }
        Ok(false) if !fleet => home_pending && !allows_vault(s, opened),
        _ => false,
    };
    // A paired fleet card's setup step stands in Allow's place, and only
    // where this window can act: it answers nothing, and a surface that
    // can't act shows no control it couldn't take.
    let fleet_setup = paired_fleet
        && can_act
        && target.as_ref().is_some_and(|there| {
            matches!(
                there.stage,
                CardStage::NotSetUp | CardStage::SettingUp | CardStage::Typed
            )
        });
    if drops && pending && !fleet_setup && !must_retry(s, opened) {
        quiet_grants(foot);
    } else if drops {
        if !fleet_setup {
            drop_grants(foot);
        }
        if !offers {
            foot.durations.clear();
            foot.no_duration = false;
        }
    } else if held == Ok(true) {
        let held = |row: &sheet::Choice<'_>| row.option.grant && Some(row.index) != sending;
        foot.ordinary.retain(|row| !held(row));
        if let Some(danger) = &mut foot.danger {
            danger.choices.retain(|row| !held(row));
        }
        if sending.is_none() {
            foot.durations.clear();
            foot.no_duration = false;
        }
    }
    // A fleet card's one Decline shows, on either route, only while it may
    // still go for the whole app, before the filing's own deadline.
    if fleet
        && let Some(card) = s.data.approvals.cards.get(&opened.id)
        && send::fleet_decline::review(s, opened, s.model.now).is_none()
    {
        let declines = |index: usize| {
            card.options
                .get(index)
                .and_then(|option| Action::of(&option.id, &option.effect))
                == Some(Action::Decline)
                && sending != Some(index)
        };
        foot.ordinary.retain(|row| !declines(row.index));
        if let Some(danger) = &mut foot.danger {
            danger.choices.retain(|row| !declines(row.index));
        }
    }
    if !opened.vault_check_ready(&s.panes.ask_dialog, s.model.now) {
        for choice in rows_mut(foot) {
            if approval::route(q, choice.option) == approval::Route::Vault {
                choice.state = sheet::ChoiceState::Quiet;
            }
        }
    }
    if let Some(there) = &*target {
        paired(opened, q, can_act, there.stage, &there.face, foot);
    }
    lasting::settle(s, opened, foot);
    // An answer that allows something waits until the end of the card was in
    // sight in this window, after every other reason it may wait for.
    if opened.sight.waits() && !sets_up(opened) {
        for row in rows_mut(foot).filter(|row| row.option.grant) {
            if matches!(
                row.state,
                sheet::ChoiceState::Ready | sheet::ChoiceState::Readied
            ) {
                row.state = sheet::ChoiceState::Quiet;
                row.unread = true;
                opened.sight.waits_at(row.index);
            }
        }
    }
}

/// Whether the card shows a step that sets this computer up in place of its
/// grants. That step allows nothing, so it waits for no reading.
fn sets_up(opened: &Opened) -> bool {
    opened.paired_target.borrow().as_ref().is_some_and(|there| {
        matches!(
            there.stage,
            CardStage::NotSetUp | CardStage::Typed | CardStage::SettingUp
        )
    })
}

/// The option that offers set-up while this computer isn't set up for the
/// card's computer: the card's first ordinary grant, in its place. The
/// card's other grants are hidden meanwhile, so one set-up action shows.
pub(in crate::panes::ask_dialog) fn set_up_choice(q: &Ask) -> Option<usize> {
    q.options
        .iter()
        .position(|option| option.grant && !option.danger)
}

/// A paired card's rows at `stage`. Set up for the card's computer, its
/// grants stay as the card names and orders them, and a card with one
/// ordinary grant usually reads Approve. A spending grant keeps the amount
/// and scope, and a settings change keeps its action, even on first use.
/// Before setup, one row replaces the first ordinary grant and the others
/// are hidden. Grants stay hidden while the app checks whether the paired
/// computer has registered this desktop's approval key. None can be pressed
/// while the computer is verifying the person's identity.
fn paired(
    opened: &Opened,
    q: &Ask,
    can_act: bool,
    stage: CardStage,
    face: &CardFace,
    foot: &mut sheet::Foot<'_>,
) {
    let grants = q.options.iter().filter(|option| option.grant).count();
    let keeps_action =
        opened.approval_card.borrow().as_ref().is_some_and(|card| {
            card.spend_scope.is_some() || approval::names_settings_action(card)
        }) || q
            .vault
            .as_ref()
            .is_some_and(|vault| vault.items.iter().any(|item| item.program_input.is_some()));
    // Set-up uses the same slot as a grant but does not approve the card.
    for row in rows_mut(foot).filter(|row| row.option.grant) {
        row.check = face
            .check_badge
            .then(alfonso_core::panes::computer_check::badge);
    }
    match stage {
        // A first Approve is the card's own, as once this computer is set
        // up; while it runs nothing on the card takes a press.
        CardStage::First(step) => {
            if grants == 1
                && (!keeps_action
                    || matches!(
                        step,
                        Some(alfonso_core::panes::approval_key::first_allow::Step::Key { .. })
                    ))
                && let Some(button) = &face.button
                && let Some(row) = foot.ordinary.iter_mut().find(|row| row.option.grant)
            {
                row.label = button.clone().into();
            }
            if step.is_some() {
                for row in rows_mut(foot) {
                    row.state = sheet::ChoiceState::Quiet;
                }
            }
        }
        CardStage::Ready => {
            // A preview names its own action, such as Send.
            let specific = keeps_action
                || opened
                    .approval_card
                    .borrow()
                    .as_ref()
                    .is_some_and(|card| card.transient_preview.is_some());
            if grants == 1
                && !specific
                && let Some(button) = &face.button
                && let Some(row) = foot.ordinary.iter_mut().find(|row| row.option.grant)
            {
                row.label = button.clone().into();
            }
        }
        CardStage::NotSetUp | CardStage::Typed | CardStage::SettingUp => {
            let at = set_up_choice(q);
            foot.ordinary
                .retain(|row| !row.option.grant || Some(row.index) == at);
            if let Some(danger) = &mut foot.danger {
                danger.choices.retain(|row| !row.option.grant);
            }
            let armed = opened.current_arm().and_then(|(armed, _)| match armed {
                Armed::Option(at) => Some(at),
                _ => None,
            });
            if let (Some(row), Some(button)) = (
                foot.ordinary.iter_mut().find(|row| row.option.grant),
                &face.button,
            ) {
                // Set-up answers nothing, so it waits for no pick.
                row.label = button.clone().into();
                row.wait = None;
                row.state = if stage == CardStage::SettingUp || !can_act {
                    sheet::ChoiceState::Quiet
                } else if armed == Some(row.index) {
                    sheet::ChoiceState::Readied
                } else {
                    sheet::ChoiceState::Ready
                };
            }
        }
        CardStage::Checking => quiet_grants(foot),
        CardStage::Observer(_) | CardStage::Phone => drop_grants(foot),
        CardStage::Waiting => {
            // The row pressed reads "Waiting for ‹check›…"; with one grant,
            // that grant's.
            let pressed = opened
                .approval_sending
                .filter(|(_, round)| Some(*round) == opened.approval_round)
                .map(|(index, _)| index);
            for row in rows_mut(foot).filter(|row| row.option.grant) {
                if (Some(row.index) == pressed || grants == 1)
                    && let Some(button) = &face.button
                {
                    row.label = button.clone().into();
                }
                row.state = sheet::ChoiceState::Quiet;
            }
        }
    }
}

fn drop_grants(foot: &mut sheet::Foot<'_>) {
    foot.ordinary.retain(|row| !row.option.grant);
    if let Some(danger) = &mut foot.danger {
        danger.choices.retain(|row| !row.option.grant);
    }
}

fn quiet_grants(foot: &mut sheet::Foot<'_>) {
    for row in rows_mut(foot).filter(|row| row.option.grant) {
        if !matches!(row.state, sheet::ChoiceState::Sending) {
            row.state = sheet::ChoiceState::Quiet;
        }
    }
}

/// Keeps, for a press, the fleet Allow and Decline this draw shows on
/// `held` as ones that can be pressed now, each with the review it was
/// drawn from; none for one not so drawn. When what is drawn changes, a
/// choice readied before no longer counts as readied.
pub(super) fn keep_fleet_drawn(
    s: &App,
    which: WindowId,
    opened: &Opened,
    held: Option<&Card>,
    foot: &sheet::Foot<'_>,
) {
    let fleet = held.filter(|card| card.fleet.is_some());
    let row = |card: &Card, action: Action| {
        foot.ordinary.iter().find(|row| {
            matches!(
                row.state,
                sheet::ChoiceState::Ready | sheet::ChoiceState::Readied
            ) && card
                .options
                .get(row.index)
                .and_then(|option| Action::of(&option.id, &option.effect))
                == Some(action)
        })
    };
    let paired = fleet.is_some_and(|card| s.data.approvals.computer_of(&card.id).is_some());
    let drawn = fleet.filter(|_| !paired).and_then(|card| {
        let row = row(card, Action::Allow)?;
        let review = vault_home::fleet_review(s, opened, s.model.now).ok()?;
        Some((row.index, review))
    });
    let paired_drawn = fleet.filter(|_| paired).and_then(|card| {
        let row = row(card, Action::Allow)?;
        let review = send::paired_fleet_review(s, which, opened, s.model.now).ok()?;
        Some((row.index, review))
    });
    let declining = fleet.and_then(|card| {
        let row = row(card, Action::Decline)?;
        let review = send::fleet_decline::review(s, opened, s.model.now)?;
        Some((row.index, review))
    });
    let changed = *opened.fleet_drawn.borrow() != drawn
        || *opened.fleet_paired_drawn.borrow() != paired_drawn
        || *opened.fleet_decline_drawn.borrow() != declining;
    if changed {
        opened
            .approval_revision
            .set(opened.approval_revision.get() + 1);
        *opened.fleet_drawn.borrow_mut() = drawn;
        *opened.fleet_paired_drawn.borrow_mut() = paired_drawn;
        *opened.fleet_decline_drawn.borrow_mut() = declining;
    }
}

pub(in crate::panes::ask_dialog) fn rows_mut<'f, 'a>(
    foot: &'f mut sheet::Foot<'a>,
) -> impl Iterator<Item = &'f mut sheet::Choice<'a>> {
    foot.ordinary.iter_mut().chain(
        foot.danger
            .iter_mut()
            .flat_map(|danger| &mut danger.choices),
    )
}

/// Whether option `index` is drawn on the card open in window `which` as an
/// answer that can be pressed now: shown, in the danger zone only while it
/// is open, and neither quiet nor on its way.
pub(in crate::panes::ask_dialog) fn answerable(s: &App, which: WindowId, index: usize) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let (q, _, _, gone) = shown(s, opened);
    let held = opened.approval_card.borrow();
    let card = s.data.approvals.cards.get(&opened.id).or(held.as_ref());
    let computer = super::computer_name(s, &opened.id);
    let can_act = !gone && send::can_act(s, which);
    let mut sheet = sheet_for(s, which, opened, &q, card, gone, None, computer.as_deref());
    settle(s, which, opened, &q, can_act, &mut sheet.foot);
    // Also before a frame laid the card out, which draws it as one that fits.
    let unread = !sets_up(opened) && !sight::whole(s, which, opened);
    let foot = &sheet.foot;
    foot.ordinary
        .iter()
        .chain(
            foot.danger
                .iter()
                .filter(|danger| danger.open)
                .flat_map(|danger| &danger.choices),
        )
        .any(|row| {
            row.index == index
                && !(unread && row.option.grant)
                && matches!(
                    row.state,
                    sheet::ChoiceState::Ready | sheet::ChoiceState::Readied
                )
        })
}
