//! Provisional rows have no paired-computer controls. A second device's
//! approval on another device is shown separately in a card above the list.

use alfonso_core::panes::computers::add_computer::{Look, words};
use alfonso_core::wire::{
    Op,
    computer_add::{Row, Step},
    computers::Candidate,
};
use rune::{El, Tx, col, el, row};
use sentences::{Language, text};

use crate::dialog::{Confirmation, Dialog};
use crate::source::computer_add::news;
use crate::state::{App, InWindow};
use crate::ui::{
    MEDIUM, REGULAR, SEMIBOLD,
    action::{self, Size, Weight},
    label, pressable,
    scale::{RADIUS_PANEL, S8, S12},
};

const NAME_SIZE: f32 = 13.;
const NOTE_SIZE: f32 = 12.;
const CARD_TITLE_SIZE: f32 = 14.;

/// The computers that are on their way into the account, by their fingerprints:
/// from the question until somebody presses Continue on the new one.
pub(super) fn arriving(s: &App) -> Vec<String> {
    let adds = s.data.computer_add.adds.as_ref();
    adds.into_iter()
        .flat_map(|adds| &adds.adds)
        .filter(|row| match row.step {
            Step::Added => row.waiting_there,
            Step::TakenBack | Step::Failed => false,
            _ => true,
        })
        .filter_map(|row| row.fingerprint.clone())
        .collect()
}

pub(super) fn entries(s: &App, shown: &[Candidate]) -> Vec<Row> {
    let Some(adds) = s.data.computer_add.adds.as_ref() else {
        return Vec::new();
    };
    let now = s.fleet_model().now;
    adds.adds
        .iter()
        .filter(|row| {
            matches!(
                row.step,
                Step::Deciding
                    | Step::Approving
                    | Step::TakingBack
                    | Step::Failed
                    | Step::InProgress
            ) || row.step == Step::Added
                && (row.waiting_there
                    || row.can_take_back
                    || row.works_at_ms.is_some_and(|at| at > now))
        })
        .filter(|row| {
            // A pairing can already be listed while this computer is still
            // waiting for somebody to press Continue on the new one.
            if row.waiting_there && row.step == Step::Added {
                return true;
            }
            row.fingerprint.as_ref().is_none_or(|id| {
                !shown
                    .iter()
                    .any(|computer| computer.state == "paired" && computer.fingerprint == *id)
                    && !s
                        .data
                        .computers
                        .inventory
                        .as_ref()
                        .is_some_and(|inventory| {
                            inventory.devices.iter().any(|device| {
                                device.fingerprint == *id
                                    && device.trust.as_deref() == Some("verified")
                            })
                        })
            })
        })
        .cloned()
        .collect()
}

fn failed(row: &Row) -> String {
    let detail = match row.reason.as_deref() {
        Some("declined") => Some("The request was declined."),
        Some("not_stored" | "interrupted") => Some("The new computer didn’t receive the approval."),
        Some("ended" | "over") => Some("The approval expired."),
        _ => row.message.as_deref(),
    };
    detail.map_or_else(
        || "Wasn’t added".into(),
        |detail| format!("Wasn’t added · {}", detail.replace('\'', "’")),
    )
}

fn standing(row: &Row, now: i64) -> String {
    match row.step {
        Step::TakingBack => "Removing…".into(),
        Step::Failed => failed(row),
        Step::Added if row.waiting_there => text(&words::press_continue_there(Language::English)),
        Step::Added => row
            .works_at_ms
            .filter(|at| *at > now)
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map_or_else(
                || "Adding…".into(),
                |at| {
                    format!(
                        "Works with your other computers from {}",
                        at.with_timezone(&chrono::Local).format("%H:%M")
                    )
                },
            ),
        _ => "Adding…".into(),
    }
}

pub(super) fn list_row(s: &InWindow, added: &Row, height: f32) -> El {
    let p = &s.palette;
    let request = added.request.clone();
    let name = format!("“{}”", added.name);
    let taking_back = s.data.computer_add_news.taking_back(&request);
    let status = if taking_back {
        "Removing…".into()
    } else {
        standing(added, s.fleet_model().now)
    };
    row()
        .w_full()
        .min_w(0.)
        .h(height)
        .gap(S8)
        .pl(super::list::NAME_INSET)
        .pr(super::list::INSET)
        .center_y()
        .role("listitem")
        .label(format!("{name}, {status}"))
        .child(
            label(name, NAME_SIZE, MEDIUM, p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(
            label(status, NOTE_SIZE, REGULAR, p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(el().grow(1.).min_w(0.))
        .children((can_remove(added) && !taking_back).then(|| {
            let current = s.data.computer_add.has_current_read();
            let face = action::button(p, "Remove…", Weight::PlainDanger, Size::Compact, current)
                .key(format!("computer-add-remove-{request}"))
                .label(format!("Remove “{}”", added.name));
            if current {
                pressable(face, move |s: &mut App, tx| ask(s, &request, tx))
            } else {
                face
            }
        }))
}

fn can_remove(row: &Row) -> bool {
    row.can_take_back && matches!(row.step, Step::Deciding | Step::Approving | Step::Added)
}

fn can_take_back<'a>(s: &'a App, request: &str) -> Option<&'a Row> {
    if !s.data.computer_add.has_current_read() || s.data.computer_add_news.taking_back(request) {
        return None;
    }
    s.data
        .computer_add
        .adds
        .as_ref()?
        .adds
        .iter()
        .find(|row| row.request == request && can_remove(row))
}

fn ask(s: &mut App, request: &str, tx: &mut Tx) {
    if crate::gate::strays(s, tx) {
        return;
    }
    let Some(row) = can_take_back(s, request) else {
        return;
    };
    let question = format!("Remove “{}”?", row.name);
    let drawn = alfonso_core::panes::computers::add_computer::operation(
        row,
        Op::CallosumComputerAddTakeBack,
        "take-back",
    );
    let request = request.to_owned();
    s.place_dialog(
        tx.window_key(),
        Dialog::Confirm(Confirmation {
            title: question,
            detail: "Nothing has happened on your computers.".into(),
            cancel: "Cancel",
            confirm: "Remove",
            action: Box::new(move |s, tx| {
                let Some(row) = can_take_back(s, &request) else {
                    return;
                };
                let current = alfonso_core::panes::computers::add_computer::operation(
                    row,
                    Op::CallosumComputerAddTakeBack,
                    "take-back",
                );
                if current == drawn && s.allows("computer-add-list-remove", &drawn, tx) {
                    let origin = s.windows.id_of(tx.window_key());
                    news::take_back(s, request, origin, None);
                }
            }),
        }),
    );
    tx.instant();
}

pub(crate) fn open_removal(s: &mut App, id: Option<&str>, tx: &mut Tx) {
    if !id.is_some_and(|id| super::removal::from_addition(s, id, tx)) {
        super::open_list(s, tx);
    }
}

pub(super) fn card(s: &InWindow) -> Option<El> {
    let card = s.data.computer_add_news.shown()?;
    let page = card.page();
    let zone = s.zone();
    let text = |line: &sentences::Sentence| {
        alfonso_core::panes::computers::add_computer::clock_text(line, &zone)
    };
    let clock = words::Clock {
        now: s.fleet_model().now,
        zone: &zone,
    };
    let words = words::page(Language::English, &page, &clock);
    let p = &s.palette;
    let title = text(&words.title);
    let request = card.request();
    let button = |button: alfonso_core::panes::computers::add_computer::Button, words: String| {
        let request = request.to_owned();
        let weight = match button.look {
            Look::Strong => Weight::Primary,
            Look::Plain => Weight::Plain,
            Look::Red => Weight::PlainDanger,
        };
        let face = action::button(p, &words, weight, Size::Compact, button.works)
            .key(format!("computer-add-news-{:?}", button.press));
        if button.works {
            pressable(face, move |s, tx| news::press(s, &request, button, tx))
        } else {
            face
        }
    };
    Some(
        col()
            .key("computer-add-news")
            .w_full()
            .min_w(0.)
            .padding(S12)
            .gap(S8)
            .radius(RADIUS_PANEL)
            .fill(p.sheet_2)
            .border(1., p.rule)
            .border_layout()
            .child(
                label(title, CARD_TITLE_SIZE, SEMIBOLD, p.ink)
                    .role("heading")
                    .wrap(),
            )
            .children(words.texts.iter().map(|line| {
                label(text(line), NAME_SIZE, REGULAR, p.ink_2)
                    .wrap()
                    .wrap_anywhere()
            }))
            .children(words.note.as_ref().map(|note| {
                label(text(note), NOTE_SIZE, REGULAR, p.page_warning)
                    .wrap()
                    .live_region(rune::LiveRegion::Polite)
            }))
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(el().grow(1.))
                    .children(
                        page.second
                            .zip(words.second.as_ref().map(text))
                            .map(|(control, words)| button(control, words)),
                    )
                    .children(
                        page.main
                            .zip(words.main.as_ref().map(text))
                            .map(|(control, words)| button(control, words)),
                    ),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computer_add_lists_press_continue_without_offering_remove_when_take_back_is_false() {
        let recording: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/computer-add-ops-v1/rows.json"
        ))
        .unwrap();
        let row: Row =
            serde_json::from_value(recording["rows"]["added_with_every_link"].clone()).unwrap();
        assert_eq!(standing(&row, 1_798_740_800_000), "Press Continue there");
        assert!(!can_remove(&row));
    }
}
