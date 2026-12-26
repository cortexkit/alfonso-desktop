use alfonso_core::panes::flows::{Card, Chip, Group, OriginKind};
use alfonso_core::wire::flows::Scope;
use rune::{Cursor, El, col, row, text};

use super::{
    App, ListItem, Palette, REGULAR, SEMIBOLD, caption, code, dot, line, note, rules,
    toggle_removed,
};
use crate::icons;
use crate::ui::icon;
use crate::ui::scale::{FLOW_GROUP_PLACE, S4, S6, S8, S10, S16};

/// Item `item` of the list in pane `pane`, which shows the overview read
/// for `scope`. `room` is the width and height an empty list's look may
/// fill.
pub(super) fn draw(
    s: &App,
    pane: u64,
    scope: &Scope,
    item: &ListItem,
    room: Option<[f32; 2]>,
) -> El {
    let p = &s.palette;
    match item {
        ListItem::Warning(words) => line(*words, 12., REGULAR, p.page_warning).wrap(),
        ListItem::Note(words) | ListItem::RemovedEnd(words) | ListItem::Behind { words, .. } => {
            note(words, p)
        }
        ListItem::Empty(empty) => {
            crate::panes::empty(p, &icons::WORKFLOW, empty, room, |short| note(short, p))
        }
        ListItem::Flow(flow) => card(s, pane, flow),
        ListItem::Group(group) => disclosure(pane, item, group, p),
        ListItem::Removed { count, open } => {
            let (action, label) = if *open {
                ("Hide", "Hide removed flows")
            } else {
                ("Show", "Show removed flows")
            };
            let scope = scope.clone();
            row()
                .key(format!("flows-{pane}-removed"))
                .role("button")
                .label(label)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .min_w(0.)
                .px(S4)
                .py(7.)
                .center_y()
                .justify_between()
                .child(caption(&format!("Removed · {count}"), p))
                .child(line(action, 12., REGULAR, p.ink_2))
                .on_press(move |s: &mut App| toggle_removed(s, &scope))
        }
    }
}

pub(super) fn surface(picked: bool, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .px(S10)
        .py(9.)
        .radius(8.)
        .fill(p.sheet)
        .border(1., if picked { p.control_ring } else { p.rule })
        .border_layout()
}

pub(super) fn title(words: &str, small: bool, p: &Palette) -> El {
    if small {
        code(words, p).shrink()
    } else {
        line(words, 13., SEMIBOLD, p.ink)
            .min_w(0.)
            .shrink()
            .wrap_anywhere()
    }
}

fn names(words: &str, small: bool, chip: Option<&Chip>, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S6)
        .center_y()
        .flex_wrap()
        .child(title(words, small, p))
        .children(chip.map(|which| chip_view(which, p)))
}

fn chip_view(chip: &Chip, p: &Palette) -> El {
    let symbol = match chip.kind {
        OriginKind::Persona => &icons::USER,
        OriginKind::Template => &icons::WORKFLOW,
        OriginKind::Installed => &icons::PACKAGE_CHECK,
    };
    row()
        .min_w(0.)
        .shrink()
        .gap(3.)
        .center_y()
        .px(5.)
        .radius(7.)
        .fill(p.neutral_wash)
        .child(icon(symbol, 10., p.ink_3).a11y_hidden())
        .child(
            line(&chip.label, 11., REGULAR, p.ink_2)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// A group's or template's mark: the icon Basal names, or Lucide's
/// `workflow` when it names none or one this app doesn't bundle, drawn the
/// same size and colour, so every row's words start at the same place. Its
/// key is the row's with the icon's name after it.
pub(super) fn glyph(name: Option<&str>, row: &str, p: &Palette) -> El {
    let glyph = name
        .and_then(super::glyphs::named)
        .unwrap_or(&icons::WORKFLOW);
    icon(glyph, 16., p.ink)
        .key(format!("{row}-icon-{}", glyph.name))
        .a11y_hidden()
}

fn disclosure(pane: u64, item: &ListItem, group: &Group, p: &Palette) -> El {
    let arrow = if group.open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let key = group.key.clone();
    let spoken = [
        Some(group.title.as_str()),
        Some(group.chip.label.as_str()),
        group.purpose.as_deref(),
        Some(group.count.as_str()),
        group.failed.as_deref(),
        group.place.as_deref(),
        Some(if group.open { "Expanded" } else { "Collapsed" }),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(". ");
    let row_key = format!("flows-{pane}-{}", item.key());
    let row = surface(false, p)
        .key(row_key.clone())
        .center_y()
        .role(if group.can_toggle {
            "button"
        } else {
            "heading"
        })
        .label(spoken)
        .child(icon(arrow, 12., p.ink_3).a11y_hidden())
        .child(glyph(group.icon.as_deref(), &row_key, p))
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(3.)
                .child(names(&group.title, group.small_title, Some(&group.chip), p))
                .children(group.purpose.as_deref().map(|words| purpose(words, p)))
                .children(group.place.as_deref().map(|on| {
                    text(rules::sentence(on))
                        .font(FLOW_GROUP_PLACE)
                        .color(p.ink_3)
                        .min_w(0.)
                        .truncate()
                })),
        )
        .child(
            row()
                .min_w(0.)
                .shrink()
                .center_y()
                .flex_wrap()
                .gap(S6)
                .child(line(&group.count, 11.5, REGULAR, p.ink_3).wrap())
                .children(group.failed.as_deref().map(|words| {
                    row()
                        .min_w(0.)
                        .center_y()
                        .radius(8.)
                        .px(S6)
                        .fill(p.danger.alpha(0.10))
                        .child(line(words, 11.5, REGULAR, p.danger).wrap())
                })),
        );
    if group.can_toggle {
        row.focusable(true)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App| {
                let opened = &mut s.data.flows.opened;
                if !opened.remove(&key) {
                    opened.insert(key.clone());
                }
            })
    } else {
        row
    }
}

pub(super) fn avatar(s: &App, agent: Option<&str>, size: f32) -> Option<El> {
    Some(crate::ui::avatar(s, s.agent(agent?)?, size).a11y_hidden())
}

/// What a group or a flow does, in the narrow list: at most three lines,
/// the last ending in "…" when there is more. The details show it whole.
fn purpose(words: &str, p: &Palette) -> El {
    line(words, 12., REGULAR, p.ink_2)
        .min_w(0.)
        .wrap_anywhere()
        .max_lines(3)
}

fn card(s: &App, pane: u64, card: &Card) -> El {
    let p = &s.palette;
    let (computer, id) = (card.computer.clone(), card.id.clone());
    let key = rules::flow_key(computer.as_deref(), &id);
    row()
        .w_full()
        .min_w(0.)
        .pl(if card.nested { S16 } else { 0. })
        .child(
            surface(card.picked, p)
                .key(format!("flow-{pane}{key}"))
                .role("button")
                .label(card.spoken())
                .focusable(true)
                .focus_selected(card.picked)
                .cursor(Cursor::Pointer)
                .children(avatar(s, card.avatar.as_deref(), 18.))
                .child(
                    col()
                        .w_full()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .gap(3.)
                        .child(names(&card.title, card.small_title, card.chip.as_ref(), p))
                        .children(card.purpose.as_deref().map(|words| purpose(words, p)))
                        .child(
                            row()
                                .min_w(0.)
                                .items_start()
                                .gap(5.)
                                .child(row().pt(5.).child(dot(card.tone, p.ink_4, 5., p)))
                                .child(
                                    line(card.quiet(), 11., REGULAR, p.ink_3)
                                        .min_w(0.)
                                        .shrink()
                                        .wrap_anywhere(),
                                ),
                        )
                        .children(
                            [card.hold.as_deref(), card.update.as_deref()]
                                .into_iter()
                                .flatten()
                                .map(|words| {
                                    line(words, 11., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()
                                }),
                        ),
                )
                .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                    if computer.is_none() {
                        crate::panes::sign_ins::flow_row_selected(s, &id, tx);
                    }
                    let held = &s.data.flows;
                    if (held.picked.as_deref(), held.picked_on.as_deref())
                        != (Some(&id), computer.as_deref())
                    {
                        super::pick(s, computer.as_deref(), id.clone());
                    }
                    crate::ui::focus(tx, crate::holder::pane_key(pane));
                }),
        )
}
