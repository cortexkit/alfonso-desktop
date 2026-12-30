//! What a permission shared across computers adds to its card: the
//! disclosure that folds the list of computers, a line per computer while
//! it is unfolded, and the notice a removal leaves once its row is gone.
//! Each is keyed by the row's identity, never by its place in the list, so
//! a row that replaces another inherits neither its fold nor its focus.

use alfonso_core::clock::Zone;
use alfonso_core::panes::permissions::everywhere::{
    Asks, ConfirmAll, NOT_ALLOWED, NOT_ALLOWED_LOCKED, RowId, Standing,
};
use alfonso_core::panes::permissions::{
    Card, ComputerLine, INCOMPLETE, Notice, REVOKE_PENDING, Row, answered_line,
};
use alfonso_core::spoken;
use alfonso_core::wire::permissions::Identity;
use rune::{Color, Cursor, El, Icon, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

use super::elsewhere;
use crate::icons;
use crate::palette::Palette;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    CONTROL_REGULAR, LABEL, META, RADIUS_CARD, RADIUS_PANEL, S2, S4, S6, S8, S12, S16, TEXT, TITLE,
};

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

/// The disclosure that folds a shared permission's computers.
pub(crate) fn disclosure_key(pane: u64, identity: &Identity) -> String {
    format!("permission-disclosure-{pane}-{}", identity_key(identity))
}

/// The list row of one computer under an unfolded card.
pub(crate) fn computer_key(pane: u64, identity: &Identity, machine: &str) -> String {
    format!(
        "permission-computer-{pane}-{}{}",
        identity_key(identity),
        framed([machine])
    )
}

/// The list row of a removal's notice.
pub(crate) fn notice_key(pane: u64, identity: &Identity) -> String {
    format!("permission-notice-{pane}-{}", identity_key(identity))
}

/// The Revoke… of a shared permission's card in pane `pane`.
pub(crate) fn review_key(pane: u64, identity: &Identity) -> String {
    format!("permission-review-row-{pane}-{}", identity_key(identity))
}

/// What the control that opens a shared permission's review says.
pub(crate) const REVIEW: &str = "Revoke\u{2026}";

/// Revoke… on a shared permission's card: a press opens the review of
/// that permission and sends nothing. Like the single-target Revoke, it
/// keeps its place and its spoken label while its face shows only on the
/// card the arrows reached or the pointer is over.
///
/// `machine` is the other computer the row comes from, and `off` why
/// nothing can be revoked there now.
pub(super) fn review_control(
    identity: &Identity,
    machine: Option<&str>,
    off: Option<&str>,
    item: &Row,
    pane: u64,
    p: &Palette,
) -> El {
    let caption = review_caption(item);
    let github = caption != REVIEW;
    let reached = item.reached || github || item.has_dependents;
    let mut face = review_face(caption, p);
    if !reached {
        face = face.group_opacity(0., 1.);
    }
    let opens = identity.clone();
    let button = el()
        .key(elsewhere::on(review_key(pane, identity), machine))
        .role("button")
        .label(spoken::on(
            caption,
            &item.called(),
            sentences::Language::English,
        ));
    if let Some(why) = off {
        return super::turned_off(button, caption, why, reached, p);
    }
    let machine = machine.map(str::to_owned);
    button
        .cursor(Cursor::Pointer)
        .child(face)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            crate::dialog::permission_review::open(s, pane, machine.as_deref(), &opens, tx);
        })
}

pub(super) fn review_caption(item: &Row) -> &'static str {
    if item.service_id.as_deref() == Some("github") && item.id.module == "claustrum" {
        "Revoke access…"
    } else {
        REVIEW
    }
}

pub(super) fn review_face(caption: &str, p: &Palette) -> El {
    row()
        .h(CONTROL_REGULAR)
        .px(S12)
        .radius(RADIUS_CARD)
        .center_y()
        .border(1., p.control_rule)
        .border_layout()
        .child(styled(caption, LABEL, p.danger).nowrap())
}

/// Confirm… or Allow again… on a shared permission's card in pane `pane`.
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

/// The line on a card about its standing: that it waits for the person, that
/// it is a "no", or which "no" stops it, which leads to that row. The line of
/// one that waits also counts its computers and unfolds them, so it needs the
/// shared `card`. A permission of this computer alone can be stopped, too.
pub(super) fn standing_line(
    standing: &Standing,
    item: &Row,
    card: Option<&Card>,
    confirms_here_together: bool,
    open: bool,
    pane: u64,
    p: &Palette,
) -> Option<El> {
    let line = |glyph: &'static Icon, mark: Color, words: &str, style: TextStyle, ink: Color| {
        row()
            .min_w(0.)
            .pt(S2)
            .gap(S4)
            .items_start()
            // The sign stands in the middle of the words' first line.
            .child(
                row()
                    .h(style.line_height)
                    .center_y()
                    .child(icon(glyph, 12., mark))
                    .a11y_hidden(),
            )
            .child(styled(words, style, ink).min_w(0.).shrink().wrap_anywhere())
    };
    Some(match standing {
        Standing::Waiting {
            line: words,
            computers,
            asks,
        } => {
            // The banner counts only permissions that can be confirmed here.
            let covered = confirms_here_together && item.there.is_none() && *asks;
            let count = if covered {
                computers.clone()
            } else {
                format!("\u{b7} {computers}")
            };
            let counted = row()
                .gap(S4)
                .center_y()
                .child(styled(&count, LABEL, p.ink_2).nowrap())
                .child(chevron(open, p));
            let words_spoken = if covered {
                computers.clone()
            } else {
                standing.counted().unwrap_or_default()
            };
            let spoken = item.unfolds(&words_spoken, open);
            folding(
                row()
                    .flex_wrap()
                    .gaps(0., S4)
                    .self_start()
                    .center_y()
                    .children((!covered).then(|| {
                        line(&icons::CLOCK, p.warn, words, LABEL, p.page_warning).shrink()
                    }))
                    .child(counted.pt(S2)),
                card?,
                item.there.as_ref().map(|place| &*place.machine),
                spoken,
                open,
                pane,
            )
        }
        Standing::Stopped { line: words, by } => {
            let by = by.clone();
            let machine = item.there.as_ref().map(|place| place.machine.clone());
            crate::ui::pressable(
                line(&icons::OCTAGON_X, p.ink_3, words, META, p.ink_2)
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
            )
        }
        Standing::NoThere { line: words } => {
            line(&icons::OCTAGON_X, p.ink_3, words, LABEL, p.ink_2)
        }
        Standing::No => line(&icons::OCTAGON_X, p.ink_2, NOT_ALLOWED, LABEL, p.ink_2),
        Standing::NoLocked => line(
            &icons::OCTAGON_X,
            p.ink_2,
            NOT_ALLOWED_LOCKED,
            LABEL,
            p.ink_2,
        ),
    })
}

/// The lines a shared card adds under its own: that it couldn't be read
/// completely, the disclosure, the note that not every computer could be
/// checked, and the sentence about the last send for it. While the card
/// `waits` for the person, its standing line is the disclosure.
pub(super) fn card_lines(
    item: &Row,
    card: &Card,
    waits: bool,
    open: bool,
    pane: u64,
    p: &Palette,
) -> Vec<El> {
    let mut lines = Vec::new();
    if card.incomplete {
        lines.push(line_words(INCOMPLETE, p.ink_2));
    }
    if !waits {
        lines.push(disclosure(item, card, open, pane, p));
    }
    lines.extend(card.note.map(|note| line_words(note, p.ink_2)));
    lines.extend(card.message.map(|message| line_words(message, p.ink_2)));
    lines
}

fn line_words(words_: &str, ink: Color) -> El {
    styled(words_, META, ink).min_w(0.).wrap_anywhere()
}

/// `words` in one of the app's named text styles.
fn styled(words: &str, style: TextStyle, ink: Color) -> El {
    text(words.to_owned()).font(style).color(ink)
}

/// The control that unfolds the computers. It reads the card's summary,
/// and a screen reader hears whether it is folded after it.
fn disclosure(item: &Row, card: &Card, open: bool, pane: u64, p: &Palette) -> El {
    let line = row()
        .shrink()
        .gap(S4)
        .center_y()
        .child(chevron(open, p))
        .child(
            styled(&card.summary, TEXT, p.link_ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        );
    let machine = item.there.as_ref().map(|place| &*place.machine);
    let spoken = item.unfolds(&card.summary, open);
    folding(line, card, machine, spoken, open, pane)
}

/// The arrow that says whether a card's computers are unfolded.
fn chevron(open: bool, p: &Palette) -> El {
    let glyph = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    icon(glyph, 12., p.link_ink).a11y_hidden()
}

/// `line` as the control that folds the card's computers, which a screen
/// reader hears as `spoken`.
fn folding(
    line: El,
    card: &Card,
    machine: Option<&str>,
    spoken: String,
    open: bool,
    pane: u64,
) -> El {
    let identity = card.identity.clone();
    let keyed = card.identity.clone();
    let starts_unfolded = card.starts_unfolded;
    line.key(elsewhere::on(disclosure_key(pane, &card.identity), machine))
        .role("button")
        .label(spoken)
        .expanded(open)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let own = &mut s.windows.get_mut(tx.window_key()).panes.permissions;
            own.toggle(pane, identity.clone(), starts_unfolded);
        })
        // Focused itself, it takes Enter and Space as the pane does.
        .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::default() || !super::unfolds(&ev.key) {
                return false;
            }
            if !tx.key_repeat() {
                let own = &mut s.windows.get_mut(tx.window_key()).panes.permissions;
                own.toggle(pane, keyed.clone(), starts_unfolded);
            }
            true
        })
}

/// The icon and ink of a computer's word. Only an answer that the grant
/// was applied, or a removal confirmed, reads as done; a refusal reads as
/// one, and a removal not yet confirmed as waiting. Every other word,
/// whatever its answer, reads as not confirmed.
fn word_look(word: &str, p: &Palette) -> (&'static Icon, Color) {
    match word {
        "Applied" | "Removed" => (&icons::CIRCLE_CHECK, p.ok),
        "Refused" => (&icons::CIRCLE_X, p.danger),
        REVOKE_PENDING => (&icons::CLOCK, p.page_warning),
        _ => (&icons::CIRCLE_DASHED, p.ink_3),
    }
}

/// The part of a computer's line that holds its answer and the time it gave
/// it, at the card's end: 369 points in from the card's outer edge, less
/// the card's 1 point border and 12 point padding. Every line keeps the
/// same width there, so the answers stand in one column.
const ANSWERS: f32 = 369. - 1. - S12;

/// One computer under an unfolded card, drawn as the card's continuation:
/// its sides, and on the last line its foot, with the sentences under the
/// computers. `border` is the card's own border colour.
///
/// Its answer stands in a column of its own at the card's end, aligned
/// from one line to the next whether or not a time follows it. Where the
/// card is too narrow for the name and that column side by side, the
/// answer moves under the name, and a long name wraps, so every name and the
/// id behind it stays whole.
pub(super) fn computer_line(card: &Card, at: usize, zone: Zone, border: Color, p: &Palette) -> El {
    let computer = &card.computers[at];
    let last = at + 1 == card.computers.len();
    let label = row()
        .min_w(0.)
        .shrink()
        .flex_wrap()
        .gaps(S2, S6)
        .center_y()
        .child(
            styled(&computer_name(computer), TITLE, p.ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        );
    let name = row()
        .min_w(0.)
        .shrink()
        .items_start()
        .gap(S6)
        .child(
            el().pt(S2)
                .child(icon(&icons::MONITOR, 13., p.ink_3))
                .a11y_hidden(),
        )
        .child(label);
    let (glyph, ink) = word_look(computer.word, p);
    let answer = row()
        .gap(S4)
        .center_y()
        .child(icon(glyph, 12., ink).a11y_hidden())
        .child(styled(computer.word, TEXT, ink).nowrap());
    // The time keeps to the column's end, on the answer's line or, where
    // the column is too narrow for both, under it.
    let answers = row()
        .w(ANSWERS)
        .min_w(0.)
        .shrink()
        .flex_wrap()
        .gaps(S2, 0.)
        .center_y()
        .justify_end()
        .child(answer)
        .child(el().grow(1.).min_w(S12))
        .children(
            answered_line(computer.answered_at, zone).map(|at| styled(&at, META, p.ink_3).nowrap()),
        );
    let mut item = col()
        .w_full()
        .min_w(0.)
        .pl(S12 + super::MARKED)
        .pr(S12)
        .fill(p.sheet)
        .border_sides([0., 1., if last { 1. } else { 0. }, 1.], border)
        .border_layout()
        .child(el().h(1.).w_full().fill(p.rule).a11y_hidden())
        .child(
            row()
                .w_full()
                .min_w(0.)
                .pt(S8)
                .pb(S2)
                .flex_wrap()
                .gaps(S4, 0.)
                .center_y()
                // An answer moved under its name still keeps to the end.
                .justify_end()
                // The name keeps its own width, so the answer, not the name,
                // gives way first; the space between them takes the rest.
                .child(name)
                .child(el().grow(1.).min_w(S12))
                .child(answers),
        )
        .children(
            computer
                .reason
                .as_deref()
                .map(|reason| line_words(reason, p.ink_2).pb(S6)),
        );
    if last {
        // The card's foot, and the sentences under its computers, stand
        // well apart from the last computer, so they don't read as part of
        // its line.
        item = item
            .corners([0., 0., RADIUS, RADIUS])
            .pb(if card.notes.is_empty() { S16 } else { S4 })
            .children((!card.notes.is_empty()).then(|| {
                col()
                    .w_full()
                    .min_w(0.)
                    .pt(S16)
                    .children(card.notes.iter().map(|note| {
                        row()
                            .min_w(0.)
                            .gap(S6)
                            .items_start()
                            .pb(S4)
                            .child(
                                el().pt(S2)
                                    .child(icon(&icons::INFO, 12., p.ink_3))
                                    .a11y_hidden(),
                            )
                            .child(line_words(note, p.ink_2).grow(1.))
                    }))
            }));
    }
    item
}

/// The computer's name with "· This computer" on the one this app runs on.
fn computer_name(computer: &ComputerLine) -> String {
    match computer.this_computer {
        Some(this) => format!("{} \u{b7} {this}", computer.name),
        None => computer.name.clone(),
    }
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
