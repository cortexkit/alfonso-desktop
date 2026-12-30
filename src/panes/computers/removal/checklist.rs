use alfonso_core::panes::computers::removal::flow::checklist::{
    self as rules, Checklist, Row, Where,
};
use rune::{El, Tx, col, el, row, text};

use super::drawing::{heading, paragraph, warning};
use super::{Opened, opened, opened_mut};
use crate::dialog::{self, BODY_TAB, Dialog};
use crate::source::computer_removal as source;
use crate::state::{App, InWindow};
use crate::ui::{
    action::{self, Size, Weight},
    pressable,
    scale::{BORDER_LINE, QUESTION, S4, S6, S8, S12},
};

pub(super) fn list<'a>(s: &'a App, id: &str) -> Option<&'a Checklist> {
    s.data
        .device_removal
        .keys
        .lists
        .iter()
        .find(|list| list.removal == id)
}

pub(super) fn card(s: &InWindow, id: &str) -> El {
    let p = &s.palette;
    let (words, label) = match list(s, id) {
        Some(_) => (rules::WHY, "Open the list"),
        None => (rules::UNKNOWN, "Open Sign-ins & keys"),
    };
    let mut body = col()
        .min_w(0.)
        .gap(S8)
        .child(heading(rules::TITLE, p))
        .child(paragraph(words, p.ink_2));
    if let Some(list) = list(s, id) {
        body = body
            .children(
                list.rows
                    .iter()
                    .take(3)
                    .map(|row| paragraph(format!("{} · {}", row.name, row.kind_words()), p.ink_2)),
            )
            .children(
                (list.rows.len() > 3)
                    .then(|| paragraph(format!("{} more", list.rows.len() - 3), p.ink_3)),
            )
            .child(paragraph(rules::INCOMPLETE, p.ink_3));
    }
    let id = id.to_owned();
    body = body.child(button(
        s,
        label,
        "account-removal-open-checklist",
        move |s, tx| {
            if list(s, &id).is_some() {
                let window = s.windows.id_of(tx.window_key());
                if let Some(opened) = opened_mut(s, window) {
                    opened.checklist = Some(id.clone());
                }
                crate::ui::focus_when_shown(tx, "account-removal-checklist-back");
                tx.instant();
            } else {
                dialog::close(s, tx);
                s.press_view(alfonso_core::views::SIGN_INS_PLACE, tx);
            }
        },
    ));
    warning(s, body)
}

pub(super) fn contents(s: &InWindow, id: &str) -> Vec<El> {
    let Some(list) = list(s, id) else {
        return Vec::new();
    };
    let rows = list
        .rows
        .iter()
        .enumerate()
        .map(|(at, row)| list_row(s, &list.removal, at, row));
    let id = id.to_owned();
    rows.chain(list.more.then(|| paragraph(rules::MORE, s.palette.ink_3)))
        .chain([button(
            s,
            "Delete this list",
            "account-removal-delete-checklist",
            move |s, tx| {
                let window = s.windows.id_of(tx.window_key());
                if s.windows.get(window).gate.looks_only() || crate::gate::strays(s, tx) {
                    return;
                }
                if opened(s, window).and_then(|o| o.checklist.as_deref()) != Some(&id) {
                    return;
                }
                if source::delete_checklist(s, &id) {
                    back(s, tx);
                }
            },
        )])
        .collect()
}

pub(super) fn back(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window) else {
        return;
    };
    if super::followed(s, opened.device()).is_some() {
        if let Some(opened) = opened_mut(s, window) {
            opened.checklist = None;
        }
        crate::ui::focus_when_shown(tx, "account-removal-open-checklist");
        tx.instant();
    } else {
        dialog::close(s, tx);
    }
}

fn list_row(s: &InWindow, id: &str, at: usize, item: &Row) -> El {
    let p = &s.palette;
    let ink = if item.done { p.ink_3 } else { p.ink };
    let words = row()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S4)
        .child(
            text(item.name.clone())
                .font(QUESTION)
                .color(ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            text(format!("· {}", item.kind_words()))
                .font(QUESTION)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    let words = if item.done {
        words.child(
            el().absolute(0., S8)
                .w_full()
                .h(BORDER_LINE)
                .fill(p.ink_3)
                .a11y_hidden(),
        )
    } else {
        words
    };
    let check = row()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .center_y()
        .gap(S8)
        .key(format!("account-removal-check-{at}"))
        .role("checkbox")
        .label(format!("{}, {}", item.name, item.kind_words()))
        .checked(item.done)
        .focusable(true)
        .focus_on_press()
        .tab_index(BODY_TAB)
        .cursor(rune::Cursor::Pointer)
        .child(crate::ui::tick::tick_box(p, item.done, true))
        .child(words.a11y_hidden());
    let drawn = item.clone();
    let removal = id.to_owned();
    let check = pressable(check, move |s, tx| {
        let window = s.windows.id_of(tx.window_key());
        if !s.windows.get(window).gate.looks_only()
            && !crate::gate::strays(s, tx)
            && opened(s, window).and_then(|o| o.checklist.as_deref()) == Some(&removal)
        {
            source::tick_checklist(s, &removal, at, &drawn);
        }
    });
    let opened = item.clone();
    let go = button(
        s,
        "Open",
        &format!("account-removal-key-open-{at}"),
        move |s, tx| {
            dialog::close(s, tx);
            match opened.domain {
                Where::Credential => {
                    crate::panes::sign_ins::open_removal_credential(s, opened.id.as_deref(), tx)
                }
                Where::Secret => crate::panes::sign_ins::open_secret_named(s, &opened.name, tx),
            }
        },
    )
    .label(format!("Open {} in Sign-ins & keys", item.name));
    let mark = item
        .id
        .as_deref()
        .filter(|_| item.domain == Where::Credential)
        .map(|id| {
            crate::panes::sign_ins::key_face(s, id, item.provider.as_deref(), &item.name)
                .0
                .a11y_hidden()
        });
    let provider = item.provider.as_deref().map(|id| {
        s.panes.sign_ins.vault.catalog_name(id).unwrap_or(match id {
            "anthropic" => "Anthropic",
            "openai" => "OpenAI",
            "google" => "Google",
            "github" => "GitHub",
            other => other,
        })
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .py(S6)
        .child(el().h(BORDER_LINE).w_full().fill(p.rule).a11y_hidden())
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .center_y()
                .children(mark)
                .child(check)
                .child(go),
        )
        .child(paragraph(item.instructions(provider), p.ink_3))
}

fn button(
    s: &InWindow,
    label: &str,
    key: &str,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(
        action::button(&s.palette, label, Weight::Plain, Size::Compact, true)
            .key(key.to_owned())
            .tab_index(BODY_TAB),
        press,
    )
}

pub(crate) fn keys_lines(s: &InWindow) -> Vec<El> {
    s.data
        .device_removal
        .keys
        .lists
        .iter()
        .filter_map(|list| {
            let line = list.line()?;
            let name = list.device.clone();
            let target = list.target.clone();
            let id = list.removal.clone();
            let key = format!("sign-ins-keys-to-change-{id}");
            let back = key.clone();
            Some(pressable(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .padding(S8)
                    .key(key)
                    .role("button")
                    .label(line.clone())
                    .focusable(true)
                    .focus_on_press()
                    .cursor(rune::Cursor::Pointer)
                    .hover_fill(s.palette.sheet_2)
                    .child(paragraph(line, s.palette.link_ink)),
                move |s, tx| {
                    if crate::gate::strays(s, tx) {
                        return;
                    }
                    let window = s.windows.id_of(tx.window_key());
                    let device = super::Device {
                        fingerprint: target.clone(),
                        name: name.clone(),
                        kind: super::Kind::Computer,
                        fonsos: Vec::new(),
                    };
                    let mut opened =
                        Opened::new(device, super::Way::GitHub, false, Some(back.clone()));
                    opened.checklist = Some(id.clone());
                    s.place_dialog(window, Dialog::AccountRemoval(Box::new(opened)));
                    crate::ui::focus_when_shown(tx, "account-removal-checklist-back");
                    tx.instant();
                },
            ))
        })
        .collect()
}
