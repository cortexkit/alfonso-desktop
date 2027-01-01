use std::borrow::Cow;

use alfonso_core::{
    gate::Press,
    model::AskOption,
    panes::{
        approval_key,
        ask_dialog::approval::{recovery_transfer as words, sheet},
    },
    recovery_transfer_card::{self as transfer, Outcome, Time},
    wire::consent::Card,
};
use rune::{El, Tx, col};

use super::super::recovery_transfer_scenes::Picture;
use super::{BODY, Dialog, INSET, SMALL, WIDTH, header, question, sections, spoken, surface};
use crate::{
    icons,
    panes::ask_dialog::{Opened, send, sight},
    source::approval_key::recovery_transfer::{self as driver, Readiness},
    state::{App, InWindow},
    ui::scale::{S4, S8, S12},
};

const GIVE: usize = 0;
const DECLINE: usize = 1;

pub(in crate::panes::ask_dialog) type Drawn = driver::Painted;

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    window: [f32; 2],
    held: &Card,
    gone: bool,
) -> crate::dialog::Drawing {
    let _ = s.data.approval_keys.seen();
    let transfers = &s.data.approval_keys.recovery_transfers;
    let picture = opened.recovery_transfer_picture.filter(|_| s.sample());
    let card = transfers.latest(held).unwrap_or(held);
    let finished = transfers.finished(held);
    let live =
        !gone && send::can_act(s, s.id()) && !transfers.checking(&card.id) && finished.is_none();
    let ready = if opened.opened_here() {
        driver::readiness(s, held)
    } else {
        Readiness::Unreadable
    };
    let mut foot = sections::divide(sections::footer_shell(), &s.palette).gap(S8);
    let p = &s.palette;
    let receiver = held
        .recovery_transfer
        .as_ref()
        .map(|filing| filing.transfer().receiver.name.as_str())
        .unwrap_or_default();
    let settled = match picture {
        Some(Picture::Allowed | Picture::Delivered) => Some(words::outcome(
            Outcome::Ours,
            receiver,
            None,
            picture == Some(Picture::Delivered),
        )),
        _ => None,
    }
    .or_else(|| {
        finished.map(|done| {
            words::outcome(
                done.outcome,
                receiver,
                done.choice.as_deref(),
                done.delivered,
            )
        })
    })
    .or_else(|| match card.state.as_str() {
        "expired" => Some(words::EXPIRED.into()),
        "withdrawn" => Some(words::WITHDRAWN.into()),
        "answered" => Some(words::outcome(Outcome::Elsewhere, receiver, None, false)),
        _ => opened.exchange.over.clone(),
    });
    let guidance = match (&ready, picture) {
        (_, Some(Picture::Ready)) => None,
        (ready, _) => match ready {
            Readiness::Unreadable => Some(words::UNREADABLE),
            Readiness::Time(Time::ClockSetBack) => Some(words::CLOCK_BACK),
            Readiness::Time(Time::Ended) => Some(words::EXPIRED),
            Readiness::Time(_) => Some(words::READING),
            Readiness::Ready(_) => None,
        },
    };
    let line = settled
        .as_deref()
        .or_else(|| {
            transfers
                .checking(&card.id)
                .then_some(approval_key::HERE_VERIFY)
        })
        .or(transfers.failure(&card.id))
        .or(opened.exchange.failure.as_deref())
        .or(guidance);
    foot = foot.children(line.map(|line| super::words(s, line, SMALL, p.ink_2).role("status")));
    let mut painted = None;
    let silence = words::silence(card);
    if (live || picture.is_some()) && card.state == "pending" && settled.is_none() {
        if matches!(ready, Readiness::Ready(_)) || picture == Some(Picture::Ready) {
            let unread = opened.sight.waits();
            if unread && picture.is_none() {
                opened.sight.waits_at(GIVE);
            } else if let Readiness::Ready(review) = ready {
                painted = Some(review);
            }
            foot = foot
                .child(super::caption(s, sheet::YOUR_ANSWER))
                .child(button(
                    s,
                    opened,
                    GIVE,
                    words::answer(card, transfer::ALLOW),
                    sheet::Effect::Grant,
                    unread,
                    painted.clone(),
                ));
        }
        if card
            .options
            .iter()
            .any(|option| option.id == transfer::DECLINE && option.effect == "decline")
        {
            foot = foot.child(button(
                s,
                opened,
                DECLINE,
                words::answer(card, transfer::DECLINE),
                sheet::Effect::Decline,
                false,
                None,
            ));
        }
        foot = foot.child(sections::silence_line(s, &silence));
    }
    if *opened.recovery_transfer_drawn.borrow() != painted {
        *opened.recovery_transfer_drawn.borrow_mut() = painted;
    }

    let question_view = sheet::Question {
        title: None,
        prompt: &card.prompt,
        body: None,
        target: None,
        module: None,
        explanation: None,
        extra: None,
        quiet: None,
        warnings: &[],
    };
    let facts = if picture.is_some()
        || (opened.opened_here() && s.data.approval_declarations().recovery_epoch.is_some())
    {
        words::rows(card)
    } else {
        Vec::new()
    };
    let asker = format!("{} asks", card.requester);
    let recording = spoken::Scope::begin(s, opened, &card.prompt, &asker);
    let body = col()
        .key("approval-sections")
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pt(S4)
        .pb(INSET)
        .gap(INSET)
        .child(question(s, &question_view))
        .children((!facts.is_empty()).then(|| {
            super::panel(p)
                .px(INSET)
                .py(S12)
                .gap(S8)
                .children(facts.iter().map(|fact| {
                    if let Some(id) = &fact.fingerprint {
                        spoken::fact(fact.label, &format!("{} ({id})", fact.value));
                    } else {
                        spoken::fact(fact.label, &fact.value);
                    }
                    sections::fact_row(s, fact.label, || {
                        col()
                            .w_full()
                            .min_w(0.)
                            .gap(S4)
                            .child(super::words(s, &fact.value, BODY, p.ink))
                            .children(
                                fact.fingerprint
                                    .as_deref()
                                    .map(|id| super::words(s, id, BODY, p.ink)),
                            )
                    })
                }))
        }));
    let deadline = if card.state == "pending" && settled.is_none() {
        transfers
            .remaining(held)
            .map(words::deadline)
            .or_else(|| picture.map(|_| words::deadline(2_400_000)))
    } else {
        None
    };
    let head = header(s, &asker, deadline.as_ref(), None, &icons::SHIELD_CHECK);
    recording.keep_expiry(s, opened, held.round, held.expires_at, deadline.as_ref());
    // The request’s default does not stop being a fact when its buttons go away.
    let default = card
        .options
        .iter()
        .any(|option| option.id == transfer::DECLINE);
    let description = recording.finish(
        s,
        opened,
        deadline.as_ref(),
        default.then_some(silence.as_str()),
    );
    surface(
        s,
        opened,
        window,
        ([head, body, foot], description),
        WIDTH,
        &card.prompt,
        p.paper,
    )
}

fn button(
    s: &App,
    opened: &Opened,
    index: usize,
    label: &str,
    effect: sheet::Effect,
    unread: bool,
    drawn: Option<Drawn>,
) -> El {
    let grant = matches!(effect, sheet::Effect::Grant);
    let option = AskOption {
        label: label.into(),
        grant,
        rec: false,
        id: None,
        danger: false,
        detail: None,
    };
    let look = sections::answer_look(
        s,
        opened,
        sheet::Choice {
            index,
            option: &option,
            effect,
            state: if unread {
                sheet::ChoiceState::Quiet
            } else {
                sheet::ChoiceState::Ready
            },
            label: Cow::Borrowed(label),
            check: grant.then(alfonso_core::panes::computer_check::badge),
            wait: None,
            unread,
            lasting: None,
        },
        0,
        true,
    );
    if unread {
        return look;
    }
    look.on_press(move |s: &mut App, tx: &mut Tx| {
        let control = send::option_key(index);
        let press = s.press_kind(&control, tx);
        answer(s, index, drawn.as_ref(), press, tx);
    })
}

pub(in crate::panes::ask_dialog) fn pressed(s: &mut App, index: usize, press: Press, tx: &mut Tx) {
    let drawn = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => opened.recovery_transfer_drawn.borrow().clone(),
        _ => None,
    };
    answer(s, index, drawn.as_ref(), press, tx);
}

fn answer(s: &mut App, index: usize, drawn: Option<&Drawn>, press: Press, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if s.sample() || press == Press::Refused || !send::can_act(s, which) {
        return;
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let Some(card) = opened.approval_card.borrow().clone() else {
        return;
    };
    if s.data.approvals.cards.get(&opened.id) != Some(&card)
        || s.data.approval_keys.recovery_transfers.checking(&card.id)
        || s.data
            .approval_keys
            .recovery_transfers
            .finished(&card)
            .is_some()
    {
        return;
    }
    let control = send::option_key(index);
    match index {
        GIVE => {
            if !opened.opened_here() || drawn != opened.recovery_transfer_drawn.borrow().as_ref() {
                return;
            }
            if let Some(painted) = drawn.cloned().filter(|_| sight::whole(s, which, opened)) {
                driver::allow(s, which, &control, &card, painted, press);
            }
        }
        DECLINE => {
            let Some(option) = opened
                .taken
                .options
                .iter()
                .find(|option| option.id.as_deref() == Some(transfer::DECLINE) && !option.grant)
                .cloned()
            else {
                return;
            };
            send::give_approval(s, option, &control, press, tx);
        }
        _ => {}
    }
}
