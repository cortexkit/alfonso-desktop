use alfonso_core::panes::{backup::recovery as rules, computer_check};
use alfonso_desktop::area::{self, Computers, Go};
use alfonso_desktop::icons::SHIELD_CHECK;
use alfonso_desktop::state::{App, InWindow, Which};
use alfonso_desktop::ui::action::{self, Size, Weight};
use alfonso_desktop::ui::scale::{BODY, S8};
use rune::{Cursor, El, Tx, row, text};

use super::super::{cannot_ask, draw, own, own_mut};
use rules::LockCard::{self, NoPair, NotMe, Question, WrongEntry};
use rules::LockQuestion;

pub(super) fn face(s: &App, which: impl Which) -> Option<LockCard> {
    let not_me = own(s, which).recovery_lock_not_me.as_ref();
    if let Some(waiting) = area::confirming_vault_lock(s) {
        return Some(if Some(waiting) == not_me {
            NotMe(waiting.clone())
        } else {
            Question(waiting.clone())
        });
    }
    rules::lock_card(super::backup_overview(s), area::vault_recovery(s), not_me)
}

pub(super) fn draw(s: &InWindow, pane: u64, face: LockCard) -> El {
    let p = &s.palette;
    let (lead, detail, reassure) = match &face {
        Question(question) => (rules::LOCK_QUESTION, Some(question.detail()), false),
        NotMe(_) => (
            rules::LOCK_NOT_ME_LINE,
            Some(rules::LOCK_NOT_ME_DETAILS),
            false,
        ),
        NoPair => (rules::LOCK_NO_PAIR, None, false),
        WrongEntry { still_opens } => (
            rules::LOCK_WRONG,
            Some(rules::LOCK_WRONG_DETAILS),
            *still_opens,
        ),
    };
    let line = |words, ink| text(words).font(BODY).color(ink).w_full().min_w(0.).wrap();
    let lead_ink = if matches!(face, WrongEntry { .. }) {
        p.danger
    } else {
        p.page_warning
    };
    let commands = match &face {
        Question(waiting) => Some(question(s, pane, waiting)),
        NotMe(waiting) => Some(
            row()
                .gap(S8)
                .child(open_computers(s, pane))
                .child(back(s, pane, waiting)),
        ),
        WrongEntry { .. } => Some(row().child(open_computers(s, pane))),
        NoPair => None,
    };
    let notice = match &face {
        Question(waiting) => area::vault_lock_notice(s, s.id(), waiting),
        _ => None,
    };
    draw::card("recovery")
        .role("group")
        .label(rules::TITLE)
        .gap(S8)
        .child(draw::title(rules::TITLE, p))
        .child(line(lead, lead_ink))
        .children(detail.map(|words| line(words, p.ink_2)))
        .children(reassure.then(|| line(rules::LOCK_STILL_OPENS, p.ink_2)))
        .children(notice.map(|notice| {
            cannot_ask::refusal(
                s,
                &control(pane, YES),
                &notice.words,
                notice.cannot_ask,
                |words| {
                    text(words.to_owned())
                        .font(BODY)
                        .color(p.ink_2)
                        .w_full()
                        .min_w(0.)
                        .wrap()
                        .role("status")
                },
            )
        }))
        .children(commands)
}

const YES: &str = "button:recovery-lock-confirm";
const NOT_ME: &str = "button:recovery-lock-not-me";
const COMPUTERS: &str = "button:recovery-lock-computers";
const BACK: &str = "button:recovery-lock-back";

fn control(pane: u64, id: &str) -> String {
    format!("backup-{pane}-{id}")
}

pub(in super::super) fn stops(
    s: &InWindow,
    pane: u64,
) -> Option<impl Iterator<Item = String> + use<>> {
    let face = face(s, s.id())?;
    let ids: &'static [&'static str] = match face {
        Question(_) => &[YES, NOT_ME],
        NotMe(_) => &[COMPUTERS, BACK],
        WrongEntry { .. } => &[COMPUTERS],
        NoPair => &[],
    };
    Some(
        super::set_up(s, pane)
            .into_iter()
            .chain(ids.iter().map(move |id| control(pane, id))),
    )
}

pub(super) fn setup_key(s: &InWindow, pane: u64, question: &LockQuestion) -> Option<String> {
    let notice = area::vault_lock_notice(s, s.id(), question)?;
    cannot_ask::shown(s, &control(pane, YES), notice.cannot_ask)
}

fn question(s: &InWindow, pane: u64, waiting: &LockQuestion) -> El {
    let pending = area::confirming_vault_lock(s).is_some();
    let key = control(pane, YES);
    let spoken_question = format!("{} {}", rules::LOCK_QUESTION, waiting.detail());
    let yes = action::draw(
        &s.palette,
        rules::LOCK_CONFIRM,
        Weight::Plain,
        Size::Compact,
        Some(&SHIELD_CHECK),
        f32::INFINITY,
    )
    .0
    .label(format!(
        "{}, {}",
        rules::LOCK_CONFIRM,
        computer_check::badge_spoken(computer_check::badge())
    ))
    .description(spoken_question.clone())
    .focusable(true)
    .focus_on_press()
    .press_on_return()
    .test_id(YES)
    .key(key.clone());
    let not_me = action::button(
        &s.palette,
        rules::LOCK_NOT_ME,
        Weight::Plain,
        Size::Compact,
        true,
    )
    .description(spoken_question)
    .focus_on_press()
    .press_on_return()
    .test_id(NOT_ME)
    .key(control(pane, NOT_ME));
    let (yes, not_me) =
        if pending {
            (action::dim_waiting(yes), action::dim_waiting(not_me))
        } else {
            let pair = waiting.clone();
            let yes = yes.cursor(Cursor::Pointer).on_press(move |s: &mut App, tx: &mut Tx| {
            if matches!(face(s, tx.window_key()), Some(Question(current)) if current == pair) {
                area::confirm_vault_lock(s, &pair, &key, tx);
            }
        });
            let pair = waiting.clone();
            let not_me = not_me.on_press(move |s: &mut App, tx: &mut Tx| {
            if area::confirming_vault_lock(s).is_none()
                && matches!(face(s, tx.window_key()), Some(Question(current)) if current == pair)
            {
                area::clear_vault_lock_notice(s, tx.window_key());
                show_advice(s, tx.window_key(), pair.clone());
                alfonso_desktop::ui::focus_when_shown(tx, control(pane, COMPUTERS));
            }
        });
            (yes, not_me)
        };
    // Keep the focus key when the button dims but discard a pointer press
    // held across a new entry or a change to which earlier words still work.
    let operation = waiting.operation();
    row()
        .key(format!(
            "recovery-lock-{}-{}",
            operation.target, operation.choice
        ))
        .gap(S8)
        .child(yes)
        .child(not_me)
}

pub(in super::super) fn show_advice(s: &mut App, which: impl Which, waiting: LockQuestion) {
    own_mut(s, which).recovery_lock_not_me = Some(waiting);
}

fn open_computers(s: &InWindow, pane: u64) -> El {
    draw::command(
        s,
        rules::OPEN_COMPUTERS,
        Weight::Plain,
        Size::Compact,
        true,
        |s, tx| {
            area::go(
                s,
                Go::Computers {
                    on: Computers::List,
                },
                tx,
            );
        },
    )
    .test_id(COMPUTERS)
    .key(control(pane, COMPUTERS))
}

fn back(s: &InWindow, pane: u64, waiting: &LockQuestion) -> El {
    let pair = waiting.clone();
    draw::command(
        s,
        rules::LOCK_BACK,
        Weight::Plain,
        Size::Compact,
        true,
        move |s, tx: &mut Tx| {
            if matches!(face(s, tx.window_key()), Some(NotMe(current)) if current == pair) {
                own_mut(s, tx.window_key()).recovery_lock_not_me = None;
                alfonso_desktop::ui::focus_when_shown(tx, control(pane, NOT_ME));
            }
        },
    )
    .test_id(BACK)
    .key(control(pane, BACK))
}
