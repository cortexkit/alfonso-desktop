//! The Recovery card on the right of Backup & Restore. The vault's question
//! about letting the account key open this backup takes the place of the usual
//! coverage card; its yes and the older Move each pass the input gate once.

mod lock;

pub(super) use lock::{show_advice, stops as lock_stops};

use alfonso_core::panes::backup::Tone;
use alfonso_core::panes::backup::recovery::{self as rules, Button as Offer, Card, LocalKey, Read};
use alfonso_core::sign_ins::key_import::Target;
use alfonso_core::wire::backup as wire;
use rune::{El, Tx, col, row, text};

use super::{cannot_ask, draw};
use alfonso_desktop::area::{self, Go, Recovery};
use alfonso_desktop::source::backup as source;
use alfonso_desktop::state::{App, InWindow};
use alfonso_desktop::ui::action::{Size, Weight, dim_waiting};
use alfonso_desktop::ui::scale::{BODY, S8};

/// The card for what the place holds now.
pub(super) fn face(s: &App) -> Card {
    let held = &s.data.backup;
    let moving = held.recovery.as_ref();
    rules::card(
        held.overview.as_ref(),
        local_key(s),
        moving.is_some_and(|moving| moving.out),
        moving.and_then(|moving| moving.after.as_ref()),
    )
}

pub(super) fn local_key(s: &App) -> LocalKey {
    LocalKey::compare(backup_overview(s), area::vault_recovery(s))
}

pub(super) fn more_info(face: &Card, pane: u64) -> Option<alfonso_desktop::ui::more_info::Info> {
    let details = match face.line.as_str() {
        rules::READY => rules::READY_DETAILS,
        rules::NO_KEY => rules::NO_KEY_DETAILS,
        _ => return None,
    };
    Some(alfonso_desktop::ui::more_info::Info {
        id: format!("backup-{pane}-recovery-about"),
        label: "About Recovery",
        paragraphs: vec![details.into()],
    })
}

fn backup_overview(s: &App) -> Read<&wire::Overview> {
    let held = &s.data.backup;
    if held.overview_failure.is_some() || held.overview_damage.is_some() {
        Read::Failed
    } else {
        held.overview.as_ref().map_or(Read::Pending, Read::Answered)
    }
}

pub(super) fn card(s: &InWindow, pane: u64) -> El {
    if let Some(face) = lock::face(s, s.id()) {
        return lock::draw(s, pane, face);
    }
    let p = &s.palette;
    let moving = s.data.backup.recovery.as_ref().filter(|moving| moving.out);
    let sending = moving.is_some();
    let face = moving
        .and_then(|moving| moving.drawn.clone())
        .unwrap_or_else(|| {
            let mut face = face(s);
            if sending {
                face.note = None;
            }
            face
        });
    let line = |words: String, ink| text(words).font(BODY).color(ink).w_full().min_w(0.).wrap();
    let button = face.button.map(|offer| button(s, pane, offer, sending));
    let info = more_info(&face, pane);
    let title = draw::title(rules::TITLE, p);
    let title = match &info {
        Some(info) => info.heading(s, title),
        None => title,
    };
    draw::card("recovery")
        .gap(S8)
        .child(title)
        .child(alfonso_desktop::ui::refusal_text(
            &face.line,
            !s.windows.get(s.id()).looks_only(),
            |words| {
                let element = line(
                    words.to_owned(),
                    if face.warn { p.page_warning } else { p.ink_2 },
                );
                if let Some(info) = &info {
                    element.key(info.line_key())
                } else {
                    element
                }
            },
        ))
        .children(button)
        .children(face.note.map(|(words, tone)| {
            let ink = if tone == Tone::Danger {
                p.danger
            } else {
                p.ink_3
            };
            cannot_ask::refusal(s, &control(pane), &words, move_cannot_ask(s), |words| {
                line(words.to_owned(), ink).role("status")
            })
        }))
}

pub(super) fn setup_warning(s: &InWindow, pane: u64) -> Option<El> {
    let (line, offer) = local_key(s).warning()?;
    Some(
        col()
            .gap(S8)
            .child(
                text(line)
                    .font(BODY)
                    .color(s.palette.page_warning)
                    .min_w(0.)
                    .wrap(),
            )
            .child(button(s, pane, offer, false)),
    )
}

fn button(s: &InWindow, pane: u64, offer: Offer, sending: bool) -> El {
    let (label, weight, id) = match offer {
        Offer::Move => (rules::MOVE, Weight::Primary, "button:recovery-move"),
        Offer::OpenSignIns => (rules::OPEN_SIGN_INS, Weight::Plain, "button:open-sign-ins"),
        Offer::SetUp => (rules::SET_UP, Weight::Plain, "button:setup-recovery-key"),
        Offer::TryAgain => (
            alfonso_core::panes::backup::TRY_AGAIN,
            Weight::Plain,
            "button:retry-recovery-key",
        ),
    };
    let control = draw::command(
        s,
        label,
        weight,
        Size::Compact,
        true,
        move |s, tx| match offer {
            Offer::Move => move_pressed(s, tx),
            Offer::OpenSignIns => area::go(
                s,
                Go::Recovery {
                    on: Recovery::Strip,
                },
                tx,
            ),
            Offer::SetUp => open_import(s, tx),
            Offer::TryAgain => try_again(s, tx),
        },
    )
    .key(control(pane))
    .test_id(id);
    let waiting = offer == Offer::Move && sending;
    row()
        .child(if waiting {
            dim_waiting(control)
        } else {
            control
        })
        .children(waiting.then(|| draw::waiting_status(format!("backup-{pane}-move-status"))))
}

fn try_again(s: &mut App, tx: &mut Tx) {
    if local_key(s) != LocalKey::CouldNotCheck || tx.key_repeat() {
        return;
    }
    let reread_overview = match backup_overview(s) {
        Read::Failed => true,
        Read::Answered(overview) => overview
            .recovery_key
            .as_ref()
            .is_some_and(|key| key.set && key.id.is_none()),
        Read::Pending => false,
    };
    let reread_vault = match area::vault_recovery(s) {
        Read::Failed => true,
        Read::Answered(status) => status.recovery_key_unreadable,
        Read::Pending => false,
    };
    if reread_overview {
        source::read_overview(s);
    }
    if reread_vault {
        area::reread_vault_recovery(s, tx);
    }
}

fn open_import(s: &mut App, tx: &mut Tx) {
    if local_key(s) != LocalKey::NeedsSetup {
        return;
    }
    let Read::Answered(status) = area::vault_recovery(s) else {
        return;
    };
    let Some(id) = s
        .data
        .backup
        .overview
        .as_ref()
        .and_then(|overview| overview.recovery_key.as_ref())
        .and_then(|key| key.id.clone())
    else {
        return;
    };
    let target = Target {
        expect_id: id,
        joining: status.recovery_key_id.is_none(),
    };
    area::go(
        s,
        Go::Recovery {
            on: Recovery::Import(target),
        },
        tx,
    );
}

/// The key of the card's button.
fn control(pane: u64) -> String {
    format!("backup-{pane}-recovery")
}

/// Whether this computer couldn't ask the person about the last Move.
fn move_cannot_ask(s: &App) -> bool {
    let moving = s.data.backup.recovery.as_ref();
    moving.is_some_and(|moving| moving.cannot_ask)
}

/// The key of the Set up… under the card's note, while it stands there.
pub(super) fn set_up(s: &InWindow, pane: u64) -> Option<String> {
    if let Some(lock) = lock::face(s, s.id()) {
        return match lock {
            rules::LockCard::Question(question) => lock::setup_key(s, pane, &question),
            _ => None,
        };
    }
    face(s).note?;
    cannot_ask::shown(s, &control(pane), move_cannot_ask(s))
}

/// A press of Move to my recovery key…: the move, once, if the card offers
/// it and the input gate lets the press through. engram then asks this
/// computer's check.
fn move_pressed(s: &mut App, tx: &mut Tx) {
    let sending = s
        .data
        .backup
        .recovery
        .as_ref()
        .is_some_and(|moving| moving.out);
    let drawn = face(s);
    if sending || lock::face(s, tx.window_key()).is_some() || drawn.button != Some(Offer::Move) {
        return;
    }
    let operation = wire::recovery_move_operation();
    if !source::can_call(s) || !s.allows(super::MOVE, &operation, tx) {
        return;
    }
    source::recovery_move(s, drawn);
}
