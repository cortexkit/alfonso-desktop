use alfonso_core::panes::flows::{Card, Chip, Group, OriginKind};
use alfonso_core::phrases::Sentences as _;
use alfonso_core::wire::flows::Scope;
use rune::{Cursor, El, col, row, text};

use super::{
    App, ListItem, Palette, REGULAR, SEMIBOLD, caption, code, dot, line, note, rules,
    toggle_removed,
};
use crate::icons;
use crate::ui::icon;
use crate::ui::scale::{FLOW_GROUP_PLACE, S6, S8, S10, S16};

/// The room before every row's words: a group's arrow, then the row's mark, so
/// all titles start at one edge. Beside groups, a flow that stands alone keeps
/// the arrow's place empty, and its mark stands under the groups' icons.
const LEAD: f32 = ARROW + S8 + MARK;
const ARROW: f32 = 12.;
/// A row's mark is the avatar of the one Fonso a flow reaches, or an icon.
const MARK: f32 = 18.;
pub(super) const GLYPH: f32 = 16.;
/// How far the flows of an open group are set in. Their room before the words
/// is smaller by as much.
const INSET: f32 = S16;
/// The height of a title's line, in whose middle the arrow, the icon, the
/// avatar and the count stand.
const TITLE_LINE: f32 = 13. * super::super::LINE_HEIGHT;

/// Item `item` of the list in pane `pane`, which shows the overview read
/// for `scope`. `groups` is whether the list has any group, whose arrow the
/// other rows leave room for. `room` is the width and height an empty list's
/// look may fill.
pub(super) fn draw(
    s: &App,
    pane: u64,
    scope: &Scope,
    item: &ListItem,
    groups: bool,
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
        ListItem::Flow(flow) => card(s, pane, flow, groups),
        ListItem::Group(group) => disclosure(pane, item, group, p),
        ListItem::Removed { count, open } => {
            let (action, label) = if *open {
                ("Hide", "Hide removed automations")
            } else {
                ("Show", "Show removed automations")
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
                .py(7.)
                .items_baseline()
                .justify_between()
                .child(caption(&format!("Removed · {count}"), p))
                .child(line(action, 12., REGULAR, p.ink_2))
                .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                    if !super::flow_scope_blocks(s, tx.window_key(), pane) {
                        toggle_removed(s, &scope);
                    }
                })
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
        .min_h(TITLE_LINE)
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
    crate::ui::kit::card_mark(
        &chip.label,
        Some((symbol, p.ink_3)),
        p.ink_2,
        p.neutral_wash,
    )
}

/// What stands before a row's words, `width` wide and as high as the title's
/// line.
pub(super) fn lead(width: f32, marks: impl IntoIterator<Item = El>) -> El {
    row()
        .w(width)
        .h(TITLE_LINE)
        .shrink_by(0.)
        .gap(S8)
        .center_y()
        .children(marks)
}

/// `inside` in the middle of a mark's place, so that icons and avatars, which
/// differ in size, stand under each other.
fn mark(inside: El) -> El {
    row().size(MARK, MARK).shrink_by(0.).center().child(inside)
}

/// A row's title with what stands at the row's end on the same line. The words
/// under it have the row's whole width.
pub(super) fn heading(title: El, end: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .child(
            row()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .min_h(TITLE_LINE)
                .center_y()
                .child(title),
        )
        .child(end)
}

/// What stands at a row's end, on the line of its title.
pub(super) fn tail(words: &str, p: &Palette) -> El {
    row()
        .min_h(TITLE_LINE)
        .shrink_by(0.)
        .center_y()
        .child(line(words, 11.5, REGULAR, p.ink_3).nowrap())
}

/// A group's or template's mark: the icon Basal names, or Lucide's
/// `workflow` when it names none or one this app doesn't bundle, drawn the
/// same size and colour, so every row's words start at the same place. Its
/// key is the row's with the icon's name after it.
pub(super) fn glyph(name: Option<&str>, row: &str, p: &Palette) -> El {
    let glyph = name
        .and_then(super::glyphs::named)
        .unwrap_or(&icons::WORKFLOW);
    icon(glyph, GLYPH, p.ink)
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
    .sentences();
    let row_key = format!("flows-{pane}-{}", item.key());
    let row = surface(false, p)
        .key(row_key.clone())
        .role(if group.can_toggle {
            "button"
        } else {
            "heading"
        })
        .label(spoken)
        .child(lead(
            LEAD,
            [
                icon(arrow, ARROW, p.ink_3).a11y_hidden(),
                mark(glyph(group.icon.as_deref(), &row_key, p)),
            ],
        ))
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(3.)
                .child(heading(
                    names(&group.title, group.small_title, Some(&group.chip), p),
                    row()
                        .min_w(0.)
                        .shrink()
                        .center_y()
                        .justify_end()
                        .flex_wrap()
                        .gap(S6)
                        .child(tail(&group.count, p))
                        .children(group.failed.as_deref().map(|words| {
                            row()
                                .min_w(0.)
                                .center_y()
                                .radius(8.)
                                .px(S6)
                                .fill(p.danger.alpha(0.10))
                                .child(line(words, 11.5, REGULAR, p.danger).nowrap())
                        })),
                ))
                .children(group.purpose.as_deref().map(|words| purpose(words, p)))
                .children(group.place.as_deref().map(|on| {
                    text(rules::sentence(on))
                        .font(FLOW_GROUP_PLACE)
                        .color(p.ink_3)
                        .min_w(0.)
                        .truncate()
                })),
        );
    if group.can_toggle {
        row.focusable(true).cursor(Cursor::Pointer).on_press(
            move |s: &mut App, tx: &mut rune::Tx| {
                if super::flow_scope_blocks(s, tx.window_key(), pane) {
                    return;
                }
                let opened = &mut s.data.flows.opened;
                if !opened.remove(&key) {
                    opened.insert(key.clone());
                }
            },
        )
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

fn card(s: &App, pane: u64, card: &Card, groups: bool) -> El {
    let p = &s.palette;
    let (computer, id) = (card.computer.clone(), card.id.clone());
    let key = rules::flow_key(computer.as_deref(), &id);
    let face = avatar(s, card.avatar.as_deref(), MARK)
        .unwrap_or_else(|| glyph(None, &format!("flow-{pane}{key}"), p));
    row()
        .w_full()
        .min_w(0.)
        .pl(if card.nested { INSET } else { 0. })
        .child(
            surface(card.picked, p)
                .key(format!("flow-{pane}{key}"))
                .role("button")
                .label(card.spoken())
                .focusable(true)
                .focus_selected(card.picked)
                .cursor(Cursor::Pointer)
                .child(if card.nested {
                    lead(LEAD - INSET, [mark(face)])
                } else if !groups {
                    lead(MARK, [mark(face)])
                } else {
                    lead(LEAD, [row().w(ARROW).shrink_by(0.), mark(face)])
                })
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
                            [
                                card.hold.as_deref(),
                                card.update.as_deref(),
                                card.over_reason.as_deref(),
                            ]
                            .into_iter()
                            .flatten()
                            .map(|words| {
                                line(words, 11., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()
                            }),
                        ),
                )
                .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                    if super::flow_scope_blocks(s, tx.window_key(), pane) {
                        return;
                    }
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
