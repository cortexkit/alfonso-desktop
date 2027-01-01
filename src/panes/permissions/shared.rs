//! Controls and notices for permissions shared across computers. Their keys
//! name the permission, so a row that replaces another never inherits its focus.

use alfonso_core::panes::permissions::everywhere::{Asks, ConfirmAll, RowId, Standing};
use alfonso_core::panes::permissions::{Notice, Row};
use alfonso_core::wire::permissions::Identity;
use rune::{Color, Cursor, El, TextStyle, Tx, col, el, row, text};

use super::elsewhere;
use crate::icons;
use crate::palette::Palette;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{META, RADIUS_PANEL, S2, S6, S8, S12, TEXT, TITLE};

/// The corner of a card and of the last line under it.
pub(super) const RADIUS: f32 = RADIUS_PANEL;

/// Each value as its length in bytes, a colon and the value, one after
/// another, so no two different lists of values read alike.
fn framed<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    values
        .into_iter()
        .map(|value| format!("{}:{value}", value.len()))
        .collect()
}

/// The part of an element key that names a shared row by its identity.
pub(super) fn identity_key(identity: &Identity) -> String {
    let occurrence = identity.occurrence.to_string();
    framed([
        identity.module.as_str(),
        &identity.id,
        &identity.grant_id,
        &identity.record_digest,
        &identity.row_key,
        &occurrence,
    ])
}

/// The list row of a shared permission's card in pane `pane`.
pub(super) fn row_key(pane: u64, identity: &Identity) -> String {
    format!("permission-shared-row-{pane}-{}", identity_key(identity))
}

/// The card of a shared permission in pane `pane`.
pub(super) fn card_key(pane: u64, identity: &Identity) -> String {
    format!("permission-shared-{pane}-{}", identity_key(identity))
}

/// Identifies the old disclosure so the window tests can assert it is absent.
#[cfg(test)]
pub(crate) fn disclosure_key(pane: u64, identity: &Identity) -> String {
    format!("permission-disclosure-{pane}-{}", identity_key(identity))
}

/// The list row of a removal's notice.
pub(crate) fn notice_key(pane: u64, identity: &Identity) -> String {
    format!("permission-notice-{pane}-{}", identity_key(identity))
}

/// The Revoke… of a shared permission's card in pane `pane`.
pub(crate) fn review_key(pane: u64, identity: &Identity) -> String {
    format!("permission-review-row-{pane}-{}", identity_key(identity))
}

/// Opens the existing removal review, without sending.
pub(super) fn review_control(
    identity: &Identity,
    machine: Option<&str>,
    enabled: bool,
    caption: &'static str,
    spoken: String,
    pane: u64,
    p: &Palette,
) -> El {
    let key = elsewhere::on(review_key(pane, identity), machine);
    if !enabled {
        return super::cards::disabled(p, key, caption, spoken);
    }
    let opens = identity.clone();
    let machine = machine.map(str::to_owned);
    crate::ui::pressable(
        el().key(key)
            .role("button")
            .label(spoken)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .child(super::button_face(caption, false, p).a11y_hidden()),
        move |s: &mut App, tx: &mut Tx| {
            crate::dialog::permission_review::open(s, pane, machine.as_deref(), &opens, tx);
        },
    )
}
pub(crate) fn ask_key(pane: u64, identity: &Identity) -> String {
    format!("permission-ask-{pane}-{}", identity_key(identity))
}

/// Confirm all… over pane `pane`'s list.
pub(crate) fn ask_all_key(pane: u64) -> String {
    format!("permission-ask-all-{pane}")
}

/// The line on a stopped permission's card that leads to the "no".
pub(crate) fn stopped_key(pane: u64, row: &RowId) -> String {
    format!(
        "permission-stopped-{pane}-{}",
        framed([row.module.as_str(), &row.id])
    )
}

/// The button that opens the dialog `asks` for `rows`. It is always in
/// sight, unlike Revoke…: a permission that waits for the person needs them
/// to find it. The press sends nothing.
pub(super) fn ask_control(
    key: String,
    words: &str,
    asks: Asks,
    rows: Vec<RowId>,
    pane: u64,
    p: &Palette,
) -> El {
    crate::ui::pressable(
        action::button(p, words, Weight::Plain, Size::Form, true).key(key),
        move |s: &mut App, tx: &mut Tx| {
            crate::dialog::permission_confirm::open(s, pane, asks, &rows, tx);
        },
    )
}

/// How many permissions wait for the person, and the button for all of
/// them, over the list's first holder.
pub(super) fn confirm_all(confirm: &ConfirmAll, pane: u64, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .px(S12)
        .py(S8)
        .radius(RADIUS)
        .fill(p.ask_wash)
        .child(icon(&icons::CLOCK, 14., p.warn).a11y_hidden())
        .child(
            styled(&confirm.line, TITLE, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
        .child(ask_control(
            ask_all_key(pane),
            &confirm.button,
            Asks::Confirm,
            confirm.rows.clone(),
            pane,
            p,
        ))
}

/// A rule that stops another permission can be reached from its warning.
pub(super) fn stopped(item: &Row, pane: u64, p: &Palette) -> Option<El> {
    let Standing::Stopped { line: words, by } = item.standing.as_ref()? else {
        return None;
    };
    let by = by.clone();
    let machine = item.there.as_ref().map(|place| place.machine.clone());
    Some(crate::ui::pressable(
        styled(words, META, p.page_warning)
            .min_w(0.)
            .wrap_anywhere()
            .key(elsewhere::on(
                stopped_key(pane, &item.id),
                machine.as_deref(),
            ))
            .self_start()
            .role("button")
            .label(item.stopped(words))
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer),
        move |s: &mut App, tx: &mut Tx| super::go_to(s, pane, machine.as_deref(), &by, tx),
    ))
}

fn line_words(words: &str, ink: Color) -> El {
    styled(words, META, ink).min_w(0.).wrap_anywhere()
}

fn styled(words: &str, style: TextStyle, ink: Color) -> El {
    text(words.to_owned()).font(style).color(ink)
}

/// A removal whose row left the list before every computer confirmed it:
/// what the permission was and that it may still be in effect. It is not a
/// card: the keyboard doesn't stop on it.
pub(super) fn notice(notice: &Notice, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S6)
        .px(S12)
        .py(S8)
        .child(
            el().pt(S2)
                .child(icon(&icons::INFO, 12., p.ink_3))
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .child(
                    styled(&notice.subject, TITLE, p.ink_2)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(
                    styled(&notice.scope, TEXT, p.ink_3)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(line_words(notice.sentence, p.ink_2)),
        )
}
