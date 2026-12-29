//! A request to use a secret, drawn as its three parts: who asks, the key, and
//! where the key goes. Every fact the vault's statement carries is then a row
//! of its own; the card only repeats what the rows say in full.

use alfonso_core::vault_view::{AgentLine, COMPUTER, ISSUED_BY, ItemView, Place, PlaceKind};
use rune::{Align, El, Icon, col, el, row, text};

use super::super::vault_home;
use super::{Opened, SMALL, words};
use crate::icons;
use crate::state::App;
use crate::ui::scale::{
    BODY, CODE, LABEL as LABEL_TEXT, RADIUS_CARD, RADIUS_DIALOG, S4, S6, S10, S12, S16, TITLE,
};
use crate::ui::{avatar, icon};

const TILE: f32 = 56.;
/// A part's column, wide enough for a host name over two lines.
const PART: f32 = 148.;
const LABEL: f32 = 104.;
/// A fact's first line, which its label stands beside.
const BODY_LINE: f32 = 18.;
/// The label the vault's view gives a program's command.
const COMMAND: &str = "Command";
/// Who asks when a request names no Fonso.
const VAULT: &str = "Credential Vault";

/// The three parts of the request on one line, joined by arrows.
pub(super) fn path(s: &App, index: usize, item: &ItemView) -> Option<El> {
    let place = item.place.as_ref()?;
    let (key, kind) = match (&item.secret, place.kind) {
        (Some((name, kind)), _) => (name.as_str(), kind.as_str()),
        (None, PlaceKind::Server) => ("Your ssh key", "SSH key"),
        (None, _) => ("A secret", ""),
    };
    let glyph = match place.kind {
        PlaceKind::Computer => &icons::LOCK,
        PlaceKind::Site | PlaceKind::Sites | PlaceKind::Server => &icons::KEY_ROUND,
    };
    let p = &s.palette;
    let mark = |glyph, ink| tile(s).child(icon(glyph, 24., ink));
    let mut parts = Vec::new();
    parts.push(match &item.agent {
        Some(agent) => who(s, agent),
        // A request that names no Fonso is the vault's own.
        None => part(
            s,
            mark(&icons::LOCK, p.ink_2),
            text(VAULT.to_owned()),
            "Asks for itself",
        ),
    });
    parts.push(part(
        s,
        mark(glyph, p.link_ink),
        text(key.to_owned()).key(format!("vault-secret-{index}")),
        kind,
    ));
    parts.push(part(
        s,
        site(s, place),
        text(place.name.clone()),
        &place.under,
    ));
    let last = parts.len() - 1;
    Some(
        row()
            .key(format!("vault-path-{index}"))
            .w_full()
            .min_w(0.)
            .items_start()
            .justify_center()
            .children(parts.into_iter().enumerate().flat_map(|(at, part)| {
                [Some(part), (at < last).then(|| arrow(s))]
                    .into_iter()
                    .flatten()
            })),
    )
}

fn tile(s: &App) -> El {
    let p = &s.palette;
    row()
        .size(TILE, TILE)
        .center()
        .radius(RADIUS_DIALOG)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
}

fn part(s: &App, mark: El, name: El, under: &str) -> El {
    let p = &s.palette;
    col()
        .w(PART)
        .min_w(0.)
        .shrink()
        .items_center()
        .gap(S4)
        .child(mark.a11y_hidden())
        .child(
            name.font(TITLE)
                .color(p.ink)
                .align(Align::Center)
                .wrap_anywhere()
                .w_full()
                .min_w(0.)
                .mt(S4)
                .selectable(true)
                .selection_color(s.kit.selection()),
        )
        .children((!under.is_empty()).then(|| {
            words(s, under, SMALL, p.ink_2)
                .align(Align::Center)
                .w_full()
        }))
}

fn who(s: &App, line: &AgentLine) -> El {
    let p = &s.palette;
    let known = line.agent.as_deref().and_then(|id| s.model.agent(id));
    let mark = match known {
        Some(agent) => tile(s).child(avatar(s, agent, 46.)),
        None => tile(s)
            .fill(p.warn.alpha(0.14))
            .border(1., p.warn.alpha(0.45))
            .child(icon(&icons::USER, 24., p.warn)),
    };
    let under = line
        .note
        .as_deref()
        .or(known.map(|agent| agent.project.as_str()))
        .unwrap_or_default();
    part(s, mark, text(line.text.clone()), under)
}

/// The mark of the place. A website shows its icon only when the app already
/// has it: a request must not make this computer contact the site it names.
fn site(s: &App, place: &Place) -> El {
    let saved = (place.kind == PlaceKind::Site)
        .then(|| alfonso_core::site_icons::host::website(&place.name))
        .flatten()
        .and_then(|host| crate::source::site_icons::saved(s, &host));
    if let Some(saved) = saved {
        return tile(s).child(
            el().size(32., 32.)
                .radius(RADIUS_CARD)
                .pixels(saved.pixels()),
        );
    }
    let glyph = match place.kind {
        PlaceKind::Site | PlaceKind::Sites => &icons::GLOBE,
        PlaceKind::Server => &icons::SQUARE_TERMINAL,
        PlaceKind::Computer => &icons::MONITOR,
    };
    tile(s).child(icon(glyph, 24., s.palette.ink_2))
}

/// The line from one part's mark to the next's.
fn arrow(s: &App) -> El {
    let p = &s.palette;
    row()
        .h(TILE)
        .grow(1.)
        .max_w(48.)
        .min_w(16.)
        .center_y()
        .a11y_hidden()
        .child(row().h(1.).grow(1.).fill(p.ink_4))
        .child(icon(&icons::CHEVRON_RIGHT, 14., p.ink_3).ml(-9.))
}

/// The statement's facts, a row each. While a signed record is picked for the
/// request, whom it covers, what it lets them do and where it holds are the
/// record's.
pub(super) fn facts(s: &App, opened: &Opened, item: &ItemView) -> El {
    let p = &s.palette;
    let picked = opened
        .picked_record(s)
        .filter(|picked| item.records.contains(picked));
    let holder = vault_home::holder(s, &opened.id);
    let computers = picked.and_then(|record| record.computers(holder));
    let mut rows: Vec<El> = Vec::new();
    // A program's command is what the person decides on, so it leads.
    let (command, others): (Vec<_>, Vec<_>) =
        item.rows.iter().partition(|(title, _)| title == COMMAND);
    for (title, value) in command {
        rows.push(fact(
            s,
            &icons::SQUARE_TERMINAL,
            title,
            &[value.as_str()],
            true,
        ));
    }
    if let Some(from) = &item.asked_from {
        rows.push(fact(
            s,
            &icons::MONITOR,
            "Asked from",
            &[from.as_str()],
            false,
        ));
    }
    let lines: Vec<&str> = match picked.and_then(|record| record.signs_in.as_deref()) {
        Some(sentence) => vec![sentence],
        None => item.use_lines.iter().map(String::as_str).collect(),
    };
    if !lines.is_empty() {
        rows.push(fact(s, &icons::KEY_ROUND, "How", &lines, false));
    }
    for (title, value) in others {
        if title == COMPUTER
            && let Some((title, names)) = &computers
        {
            rows.push(fact(
                s,
                &icons::MONITOR,
                title,
                &[&names.join(" · ")],
                false,
            ));
            continue;
        }
        let glyph = match title.as_str() {
            COMPUTER => &icons::MONITOR,
            ISSUED_BY => &icons::SHIELD_CHECK,
            "Folder" => &icons::FOLDER,
            _ => &icons::SQUARE_TERMINAL,
        };
        rows.push(fact(s, glyph, title, &[value.as_str()], false));
    }
    let coverage = picked.map(|record| record.coverage);
    if let Some(coverage) = coverage.or(item.coverage.as_deref()) {
        rows.push(fact(s, &icons::USERS, "Who", &[coverage], false));
    }
    if !item.claims.is_empty() {
        let claims: Vec<&str> = item.claims.iter().map(String::as_str).collect();
        rows.push(fact(s, &icons::USER, "In its words", &claims, false));
    }
    let count = rows.len();
    col()
        .w_full()
        .min_w(0.)
        .children(rows.into_iter().enumerate().map(|(at, fact)| {
            if at + 1 < count {
                fact.border_sides([0., 0., 1., 0.], p.rule_2)
                    .border_layout()
            } else {
                fact
            }
        }))
}

fn fact(s: &App, glyph: &'static Icon, title: &str, lines: &[&str], mono: bool) -> El {
    let p = &s.palette;
    let face = if mono { CODE } else { BODY };
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S12)
        .py(S10)
        .child(
            row()
                .w(LABEL)
                .h(BODY_LINE)
                .center_y()
                .gap(S6)
                .child(icon(glyph, 14., p.ink_3).a11y_hidden())
                .child(
                    text(title.to_owned())
                        .font(LABEL_TEXT)
                        .color(p.ink_3)
                        .nowrap(),
                ),
        )
        .child(
            col()
                .w(0.)
                .grow(1.)
                .min_w(0.)
                .children(lines.iter().map(|line| words(s, line, face, p.ink))),
        )
}

/// Why the request is safe to read calmly: the Fonso never holds the secret.
pub(super) fn kept(s: &App, line: &str) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S6)
        .child(
            row()
                .h(S16)
                .center_y()
                .child(icon(&icons::SHIELD_CHECK, 14., p.ok).a11y_hidden()),
        )
        .child(words(s, line, SMALL, p.ink_2))
}
