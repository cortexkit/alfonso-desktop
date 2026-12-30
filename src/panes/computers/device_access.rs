use std::{
    cell::RefCell,
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use alfonso_core::{
    gate::Press as GatePress,
    model::Source,
    panes::computers::{
        DeviceRow, Disclosure,
        device_access::{self as rules, Control, Editor, Press, Row, Tree},
    },
    wire::device_access::{Aggregate, Target},
};
use rune::{Cursor, El, GrowthSpec, ScrollSpec, TextStyle, Tx, col, el, row, text};

use crate::state::{InWindow, Which, WindowId};
use crate::ui::action::Size;
use crate::ui::scale::{S4, S8, S10, S12, TEXT};
use crate::{
    holder::pane_key,
    icons::{CHEVRON_DOWN, CHEVRON_RIGHT, MONITOR},
    palette::Palette,
    shown::Shown,
    source::device_access as source,
    state::App,
    ui::{REGULAR, SEMIBOLD, icon, key_cap, setup_offer},
    views::Component,
};

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub(super) enum VisiblePart {
    Body,
    Uses,
    Foot,
}

/// Where an open row's body begins: under the name.
const BODY_INSET: f32 = 41.;
const DETAIL_LINE: f32 = 18.;

/// The open rows in sight: the window and pane each is in, its device, and
/// which part of it is in sight. The pages are shared, so the same pane can
/// show the same phone in two windows, and one can close its row while the
/// other's stays open.
type VisibleRows = HashSet<(WindowId, u64, String, VisiblePart)>;
pub(super) type Visibility = Rc<RefCell<VisibleRows>>;
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { computers: mod tests; }

/// Follows the devices whose rows are open and in sight in any window. Every
/// window's poll asks for the same ones: a device that only another window
/// shows would lose its watch otherwise, and with it the answer to what its
/// switches would change.
pub(super) fn poll(s: &mut App) {
    if s.model.source != Source::Live {
        return;
    }
    let wanted = visible_devices(s);
    if let Some(live) = Shown::quiet(&mut s.live).as_mut() {
        live.follow_device_access(&mut s.data, &wanted);
    }
}

fn visible_devices(s: &App) -> HashSet<String> {
    let mut visible = s.panes.computers.access_visible.borrow_mut();
    visible.retain(|(window, ..)| s.windows.has(*window));
    visible
        .iter()
        .filter(|(window, pane, id, _)| {
            s.shown_panes(*window)
                .contains(&(*pane, Component::Computers))
                && super::visible_open(s, *window, *pane) == Some(id.as_str())
        })
        .map(|(_, _, id, _)| id.clone())
        .collect()
}

fn follow(s: &InWindow, pane: u64, id: &str, part: VisiblePart, content: El) -> El {
    let visible = s.panes.computers.access_visible.clone();
    let wake = s.poll_waker();
    let mark = (s.id(), pane, id.to_owned(), part);
    content.on_visible_any(move |on, tx| {
        let changed = if on {
            visible.borrow_mut().insert(mark.clone())
        } else {
            visible.borrow_mut().remove(&mark)
        };
        if changed && let Some(wake) = &wake {
            wake();
        }
        tx.live_only();
    })
}

pub(super) fn devices(s: &InWindow, pane: u64, devices: Vec<DeviceRow>) -> El {
    let p = &s.palette;
    col()
        .role("list")
        .label("Phones and apps")
        .w_full()
        .min_w(0.)
        .radius(12.)
        .clip_rounded(12.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .children(devices.into_iter().enumerate().map(|(i, device)| {
            col()
                .min_w(0.)
                .w_full()
                .children((i != 0).then(|| el().h(1.).w_full().fill(p.rule).a11y_hidden()))
                .child(device_row(s, pane, device))
        }))
}

fn summary_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-device-summary-{id}")
}

fn device_row(s: &InWindow, pane: u64, device: DeviceRow) -> El {
    let p = &s.palette;
    let id = &device.fingerprint;
    let open = s.window().panes.computers.open(pane) == Some(id.as_str());
    let editor = s.data.device_access.get(id);
    let changed = if open {
        0
    } else {
        editor.map_or(0, Editor::changed_count)
    };
    let computer = super::local_name(s);
    let has_uses = editor
        .and_then(Editor::reported)
        .is_none_or(|body| !body.modules.is_empty());
    // A one-step pairing card past its first step stands in for the body.
    // Nothing else on the row can be pressed while the phone is being removed
    // from the account.
    // The version rides only on the resting summary, at its end, so line-end
    // truncation cuts the version away before the connection state.
    let off = super::removal::on_way(s, id);
    let summary = match open
        .then(|| super::one_step::device_view(s, &device))
        .flatten()
        .filter(super::one_step::View::alone)
    {
        _ if off => super::removal::phone_summary(s, id).unwrap_or(device.summary.clone()),
        _ if super::unpair::device_under_way(s, id) => {
            alfonso_core::panes::computers::unpair::UNPAIRING.to_owned()
        }
        Some(view) => super::one_step::summary(&view, &device.summary),
        None if open && has_uses => rules::caption(computer),
        None => super::rules::summary_with_version(&device.summary, device.version.as_deref()),
    };
    let (spoken, summary) = if changed != 0 {
        let prefix = device
            .summary_prefix
            .as_ref()
            .map(|prefix| format!("{prefix} · "));
        let warning = rules::unsaved(changed);
        // Keep the whole warning even when the name and kind need truncation.
        let warning_width = rune::text::measure(&warning, &[], TextStyle::new(12., REGULAR), None)
            .0
            .ceil();
        let spoken = format!(
            "{}, {}{warning}",
            device.spoken_name,
            prefix.as_deref().unwrap_or("")
        );
        let visible_prefix = match (&device.short_id, prefix) {
            (Some(id), prefix) => Some(format!("{id} · {}", prefix.as_deref().unwrap_or(""))),
            (None, prefix) => prefix,
        };
        (
            spoken,
            row()
                .min_w(warning_width)
                .shrink()
                .children(visible_prefix.map(|prefix| truncated(prefix, 12., REGULAR, p.ink_3)))
                .child(
                    super::line(warning, 12., REGULAR, p.page_warning)
                        .shrink_by(0.)
                        .key(summary_key(pane, id)),
                ),
        )
    } else {
        let spoken = format!("{}, {summary}", device.spoken_name);
        let summary = device
            .short_id
            .as_ref()
            .map_or_else(|| summary.clone(), |id| format!("{id} · {summary}"));
        (
            spoken,
            truncated(summary, 12., REGULAR, p.ink_3)
                .grow(1.)
                .key(summary_key(pane, id)),
        )
    };
    let click = id.clone();
    let focused = crate::panes::shows_ring(s, pane);
    let head = row()
        .key(format!("computers-{pane}-device-{id}"))
        .role("button")
        .label(spoken)
        .expanded(open)
        .focusable(false)
        .focus_selected(device.picked && !open)
        .cursor(Cursor::Pointer)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .h(44.)
        .px(14.)
        .gap(S8)
        .center_y()
        .fill(if device.picked && focused && !open {
            p.sheet_2
        } else {
            rune::Color::TRANSPARENT
        })
        .child(chevron(open, p))
        .child(if device.phone {
            phone(p)
        } else {
            icon(&MONITOR, 14., p.ink_3).a11y_hidden()
        })
        .child(truncated(device.name.clone(), 13., SEMIBOLD, p.ink))
        .child(summary)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if super::cursor(s, tx.window_key(), pane) != Some(click.as_str()) {
                let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
                own.pick(pane, click.clone());
            }
            super::disclose(s, tx.window_key(), pane, &click, Disclosure::Toggle);
            crate::ui::focus(tx, pane_key(pane));
        });
    let reset = editor
        .filter(|editor| open && !off && editor.reported().is_some_and(|access| access.customized))
        .map(|editor| write_button(s, pane, id, editor, Control::Reset));
    let head = row()
        .min_w(0.)
        .w_full()
        .h(44.)
        .pr(14.)
        .center_y()
        .child(head)
        .children(reset);
    let body = open.then(|| body(s, pane, &device, editor, computer));
    let remove = open
        .then(|| super::removal::row_button_alone(s, pane, id))
        .flatten()
        .map(|button| row().min_w(0.).pl(BODY_INSET).pr(S12).pb(S12).child(button));
    let unproven = device
        .unproven
        .as_ref()
        .filter(|_| !off)
        .filter(|unproven| !unproven.silent || crate::dialog::add_phone::offered(s))
        .map(|unproven| {
            super::unproven(s, pane, &device.fingerprint, &device.spoken_name, unproven)
        });
    col()
        .w_full()
        .min_w(0.)
        .child(head)
        .children(
            (!off)
                .then(|| super::unpair::device_failure(s, pane, &device))
                .flatten(),
        )
        .children(unproven)
        .children(
            (!off)
                .then(|| super::device_vault(s, pane, device))
                .flatten(),
        )
        .children(body)
        .children(remove)
}

fn phone(p: &Palette) -> El {
    // The device outline uses the same stroke and corners as the other row glyphs.
    row().w(14.).h(14.).center().a11y_hidden().child(
        col()
            .w(9.)
            .h(13.)
            .radius(2.)
            .border(1., p.ink_3)
            .border_layout()
            .child(el().absolute(3., 9.).w(1.).h(1.).fill(p.ink_3)),
    )
}

fn chevron(open: bool, p: &Palette) -> El {
    icon(
        if open { &CHEVRON_DOWN } else { &CHEVRON_RIGHT },
        14.,
        p.ink_3,
    )
    .a11y_hidden()
}

fn truncated(words: impl Into<String>, size: f32, weight: f32, ink: rune::Color) -> El {
    super::line(words, size, weight, ink)
        .min_w(0.)
        .shrink()
        .truncate()
}

fn body(
    s: &InWindow,
    pane: u64,
    device: &DeviceRow,
    editor: Option<&Editor>,
    computer: &str,
) -> El {
    let p = &s.palette;
    let id = &device.fingerprint;
    let body = col()
        .w_full()
        .min_w(0.)
        .pl(BODY_INSET)
        .pr(13.)
        .pb(S10)
        .gap(S8)
        .key(format!("computers-{pane}-device-access-{id}"));
    let body = follow(s, pane, id, VisiblePart::Body, body);
    let off = super::removal::on_way(s, id);
    // The version stands as one fact line at the top of the row's details,
    // as Connection stands at the top of a computer's open row, and is there
    // also while the access list is still loading.
    let body = body.children(
        device
            .version
            .as_ref()
            .map(|version| super::list::fact(super::rules::VERSION, version.clone(), false, p)),
    );
    let card = super::one_step::device_view(s, device).filter(|_| !off);
    let alone = card.as_ref().is_some_and(super::one_step::View::alone);
    let body = body.children(card.map(|view| super::one_step::draw(s, pane, &view, true)));
    if alone {
        return body;
    }
    let Some(editor) = editor else {
        return body.child(super::line(rules::LOADING, 12., REGULAR, p.ink_3));
    };
    let body = body.children(
        editor
            .read_problem()
            .map(|line| super::line(line, 12., REGULAR, p.danger).wrap()),
    );
    let Some(access) = editor.shown() else {
        return body.children(
            editor
                .read_problem()
                .is_none()
                .then(|| super::line(rules::LOADING, 12., REGULAR, p.ink_3)),
        );
    };
    if access.modules.is_empty() {
        let (heading, empty) = rules::empty(&device.spoken_name, computer);
        return body
            .child(super::heading(&heading, p))
            .child(super::line(empty, 12., REGULAR, p.ink_3).wrap());
    }
    let pick = s.window().panes.computers.panes.get(&pane);
    let default = Tree::default();
    let tree = pick.map_or(&default, |p| &p.access);
    let mut rows = tree.rows(&access, computer);
    if let Some(story) = s.panes.computers.access_story {
        story.example_reasons(&mut rows);
    }
    let selected = tree.selected(&rows).map(|row| row.target.clone());
    let rows = Rc::new(rows);
    let keys = Rc::clone(&rows);
    let fingerprint = id.clone();
    let visible_uses = (s.id(), pane, id.clone(), VisiblePart::Uses);
    let busy = editor.busy() || off;
    let focused = crate::panes::shows_ring(s, pane);
    body.child(
        col()
            .min_w(0.)
            .w_full()
            .role("list")
            .label(rules::caption(computer))
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                32.,
                move |_: &App, i| row_key(pane, &keys[i].target).into(),
                move |s: &App, i| {
                    let row = &rows[i];
                    let picked = selected.as_ref() == Some(&row.target) && focused;
                    draw_row(s, pane, &fingerprint, row, picked, busy)
                },
            )
            // A long list can show rows without half of its whole body fitting.
            .on_visible_rows(move |s: &mut App, range| {
                let changed = if range.is_empty() {
                    s.panes
                        .computers
                        .access_visible
                        .borrow_mut()
                        .remove(&visible_uses)
                } else {
                    s.panes
                        .computers
                        .access_visible
                        .borrow_mut()
                        .insert(visible_uses.clone())
                };
                if changed {
                    s.wake_for_poll();
                }
                false
            }),
    )
    .children(
        (!has_bar(editor, editor.changed_count()))
            .then(|| problems(s, editor, computer))
            .into_iter()
            .flatten()
            .map(|line| super::line(line, 12., REGULAR, p.danger).wrap()),
    )
    .children(
        (!has_bar(editor, editor.changed_count()))
            .then(|| set_up(s, pane, id, editor))
            .flatten(),
    )
    .child(hints(p, editor.armed(pane, Control::Save)))
}

/// The refusal of a change this computer can't ask about yet, where its
/// service can set that up: the sentence with "Set up…" under it. It stands
/// in the place of the plain sentence.
fn set_up(s: &InWindow, pane: u64, id: &str, editor: &Editor) -> Option<El> {
    let line = setup_offer::confirmation(s, editor.cannot_ask()?, true);
    let danger = s.palette.danger;
    line.button.then(|| {
        setup_offer::element(s, &set_up_key(pane, id), &line, |words| {
            text(words.to_owned())
                .font(TEXT)
                .color(danger)
                .w_full()
                .min_w(0.)
                .wrap()
        })
    })
}

fn set_up_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-device-{id}-setup-operator-prompt")
}

fn row_key(pane: u64, target: &Target) -> String {
    format!("computers-{pane}-use-{target:?}")
}

fn draw_row(s: &App, pane: u64, id: &str, item: &Row, selected: bool, busy: bool) -> El {
    #[cfg(test)]
    crate::screen_tests::kept_rows::List::DeviceAccess.built();
    let p = &s.palette;
    let ink = if item.unavailable { p.ink_3 } else { p.ink };
    let style = TextStyle::new(12.5, REGULAR).lh(16.);
    let title = text(item.title.clone())
        .font(if item.code_title { style.mono() } else { style })
        .color(ink)
        .min_w(0.)
        .shrink()
        .truncate();
    let words = if let Some(line) = &item.description {
        col()
            .min_w(0.)
            .shrink()
            .gap(1.)
            .child(title)
            .child(truncated(line.clone(), 11.5, REGULAR, p.ink_3))
    } else {
        row()
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(S8)
            .child(title)
            .children(
                item.count
                    .as_ref()
                    .map(|count| super::line(count.clone(), 11.5, REGULAR, p.ink_3).nowrap()),
            )
    };
    let at = item.target.clone();
    let opened = item.open;
    let mut name = row()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .h_full()
        .center_y()
        .gap(7.)
        .pl(8. + item.depth as f32 * 15.)
        .child(
            item.open
                .map_or_else(|| el().w(14.), |open| chevron(open, p)),
        )
        .child(words);
    if let Some(open) = opened {
        name = name
            .role("button")
            .label(&item.title)
            .expanded(open)
            .focusable(false)
            .cursor(Cursor::Pointer);
    }
    let disclosure = item.clone();
    name = name.on_press(move |s: &mut App, tx: &mut Tx| {
        let mut tree = s
            .windows
            .get(tx.window_key())
            .panes
            .computers
            .panes
            .get(&pane)
            .map(|p| p.access.clone())
            .unwrap_or_default();
        if let Some(open) = opened {
            tree.disclose(&disclosure, !open);
        } else {
            tree.pick(at.clone());
        }
        set_tree(s, tx.window_key(), pane, tree);
        crate::ui::focus(tx, pane_key(pane));
    });
    let id = id.to_owned();
    let target = item.target.clone();
    let switch = switch_face(p, item.state, item.unavailable, busy)
        .label(item.switch_label())
        .focusable(false)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let own = &s.windows.get(tx.window_key()).panes.computers;
            if let Some(pick) = own.panes.get(&pane) {
                let mut tree = pick.access.clone();
                tree.pick(target.clone());
                set_tree(s, tx.window_key(), pane, tree);
            }
            toggle(s, &id, target.clone());
            crate::ui::focus(tx, pane_key(pane));
        });
    row()
        .key(row_key(pane, &item.target))
        .w_full()
        .min_w(0.)
        .h(if item.description.is_some() { 44. } else { 32. })
        .pr(S8)
        .center_y()
        .gap(S8)
        .radius(5.)
        .border(
            1.,
            if selected {
                p.ink
            } else {
                rune::Color::TRANSPARENT
            },
        )
        .border_layout()
        .fill(if selected {
            p.sheet_2
        } else {
            rune::Color::TRANSPARENT
        })
        .child(name)
        .child(switch)
}

pub(super) fn switch_face(p: &Palette, state: Aggregate, unavailable: bool, busy: bool) -> El {
    let (track, left) = match state {
        Aggregate::On => (p.ink, 16.),
        Aggregate::Mixed => (p.ink_3, 9.),
        Aggregate::Off => (p.control_rule, 2.),
    };
    row()
        .role("switch")
        .checked(state == Aggregate::On)
        .disabled(unavailable || busy)
        .cursor(crate::ui::hand_if(!(unavailable || busy)))
        .w(34.)
        .h(20.)
        .radius(10.)
        .fill(if unavailable { p.rule } else { track })
        .child(
            el().absolute(left, 2.)
                .w(16.)
                .h(16.)
                .radius(8.)
                .fill(p.sheet)
                .a11y_hidden(),
        )
}

fn set_tree(s: &mut App, which: impl Which, pane: u64, tree: Tree) {
    let own = &s.windows.get(which).panes.computers;
    if own.panes.get(&pane).is_none_or(|pick| pick.access != tree) {
        let own = &mut s.windows.get_mut(which).panes.computers;
        own.panes.entry(pane).or_default().access = tree;
    }
}

fn toggle(s: &mut App, id: &str, target: Target) {
    source::edit(&mut s.data, id, |editor| editor.toggle(target));
    s.wake_for_poll();
}

fn problems(s: &InWindow, editor: &Editor, computer: &str) -> impl Iterator<Item = String> {
    let problem = s
        .panes
        .computers
        .access_story
        .and_then(scenes::Story::example_failure)
        .map(str::to_owned)
        .or_else(|| editor.problem(computer));
    // [`set_up`] says this one, with its button.
    let offered = editor
        .cannot_ask()
        .is_some_and(|words| setup_offer::confirmation(s, words, true).button);
    problem
        .filter(|_| !offered)
        .into_iter()
        .chain(editor.preview_problem().map(str::to_owned))
}

fn details_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-device-details-{id}")
}

fn undo_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-device-undo-{id}")
}

fn details(s: &InWindow, pane: u64, id: &str, editor: &Editor) -> Option<El> {
    let computer = super::local_name(s);
    let p = &s.palette;
    let lines: Vec<_> = problems(s, editor, computer)
        .map(|line| (line, true))
        .chain(
            editor
                .preview_words(computer)
                .into_iter()
                .map(|line| (line, false)),
        )
        .collect();
    if lines.is_empty() {
        return None;
    }
    let mut stamp = DefaultHasher::new();
    lines.hash(&mut stamp);
    let key = details_key(pane, id);
    let to_top = key.clone();
    let max = crate::panes::room(pane).map_or(3. * DETAIL_LINE, |[_, height]| {
        (height / 3.).max(3. * DETAIL_LINE)
    });
    let danger = p.danger;
    let quiet = p.ink_3;
    let list = col()
        .key(format!("{key}-{}", stamp.finish()))
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .growth(GrowthSpec::default())
        // Scroll to the first problem or refusal when the displayed lines change.
        // Redrawing the same lines leaves the scroll position alone.
        .on_mount(move |_: &mut App, tx| tx.scroll_to_instant(&to_top, 0., 0.))
        .virtual_rows(
            lines.len(),
            DETAIL_LINE,
            |_: &App, i| format!("permission-detail-{i}").into(),
            move |_: &App, i| {
                let (line, warning) = &lines[i];
                super::line(
                    line.clone(),
                    12.,
                    REGULAR,
                    if *warning { danger } else { quiet },
                )
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
            },
        );
    let viewport = crate::ui::scroll_fade(
        col()
            .key(key.clone())
            .w_full()
            .min_w(0.)
            .max_h(max)
            .role("group")
            .label("What changes when you save:")
            .scroll(ScrollSpec::default())
            .child(list),
        S4,
    );
    Some(crate::ui::scrolled_by_keys(viewport, key, DETAIL_LINE).keyboard_focus_only())
}

fn has_bar(editor: &Editor, changed: usize) -> bool {
    changed != 0 || editor.retrying(Control::Save) || editor.preview_refused()
}

fn open_draft<'a>(s: &'a InWindow<'_>, pane: u64) -> Option<(&'a str, &'a Editor, usize)> {
    let id = s.window().panes.computers.open(pane)?;
    let editor = s.data.device_access.get(id)?;
    let changed = editor.changed_count();
    if !has_bar(editor, changed)
        || super::rules::picked_device(&s.data.computers, Some(id)).is_none()
    {
        return None;
    }
    Some((id, editor, changed))
}

pub(super) fn offers_save(s: &InWindow, pane: u64) -> bool {
    open_draft(s, pane)
        .is_some_and(|(_, editor, changed)| changed != 0 || editor.retrying(Control::Save))
}

pub(super) fn foot_controls(s: &InWindow, pane: u64, keys: &mut Vec<String>) {
    let Some((id, editor, _)) = open_draft(s, pane) else {
        return;
    };
    let computer = super::local_name(s);
    if problems(s, editor, computer).next().is_some() || !editor.preview_words(computer).is_empty()
    {
        keys.push(details_key(pane, id));
    }
    if set_up(s, pane, id, editor).is_some() {
        keys.push(set_up_key(pane, id));
    }
    if !editor.busy() {
        keys.push(undo_key(pane, id));
    }
    if can_write(s, s.id(), id, editor, Control::Save) {
        keys.push(write_key(pane, id, Control::Save));
    }
}

pub(super) fn footer(s: &InWindow, pane: u64, width: f32) -> Option<El> {
    use crate::panes::settings::review::{bar, frame_page_foot};

    let (id, editor, changed) = open_draft(s, pane)?;
    let p = &s.palette;
    let undo_id = id.to_owned();
    let controls = bar()
        .child(
            row().grow(1.).shrink().min_w(0.).children(
                (changed != 0)
                    .then(|| super::line(rules::unsaved(changed), 12., REGULAR, p.ink_2).wrap()),
            ),
        )
        .child(
            super::control_if(
                rules::UNDO,
                &super::Control::Plain,
                Size::Form,
                !editor.busy(),
                p,
            )
            .key(undo_key(pane, id))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                source::edit(&mut s.data, &undo_id, Editor::undo);
                s.wake_for_poll();
                crate::ui::focus(tx, pane_key(pane));
            }),
        )
        .children(
            (changed != 0 || editor.retrying(Control::Save))
                .then(|| write_button(s, pane, id, editor, Control::Save)),
        );
    let content = col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .children(details(s, pane, id, editor))
        .children(set_up(s, pane, id, editor))
        .child(controls);
    let frame = frame_page_foot(content, super::GUTTER, width, p)
        .key(format!("computers-{pane}-device-edits-{id}"));
    // Saving still needs the device's preview when its switches scroll out of sight.
    Some(follow(s, pane, id, VisiblePart::Foot, frame))
}

fn write_button(s: &InWindow, pane: u64, id: &str, editor: &Editor, control: Control) -> El {
    let window = s.id();
    let access = editor
        .reported()
        .expect("only a reported device offers a write");
    let title = rules::button(
        control,
        access.class,
        editor.armed(pane, control),
        editor.retrying(control),
    );
    // Save keeps the edits made in the list above it, at a form's height;
    // Reset stands beside the device's row.
    let (look, size) = if control == Control::Save {
        (super::Control::Primary, Size::Form)
    } else {
        (super::Control::Plain, Size::Compact)
    };
    let enabled = can_write(s, window, id, editor, control);
    let id = id.to_owned();
    super::control_if(title, &look, size, enabled, &s.palette)
        .key(write_key(pane, &id, control))
        .on_press(move |s: &mut App, tx: &mut Tx| press(s, pane, &id, control, tx))
}

fn can_write(s: &App, window: WindowId, id: &str, editor: &Editor, control: Control) -> bool {
    editor.can_press(control)
        && !s.windows.get(window).gate.looks_only()
        && !super::removal::on_way(s, id)
}

fn write_key(pane: u64, id: &str, control: Control) -> String {
    format!("computers-{pane}-device-{id}-{control:?}")
}

fn press(s: &mut App, pane: u64, id: &str, control: Control, tx: &Tx) {
    if super::visible_open(s, tx.window_key(), pane) != Some(id) {
        return;
    }
    let key = write_key(pane, id, control);
    let input = super::actions::press_kind(s, &key, tx);
    if input == GatePress::Refused {
        return;
    }
    let asks = |s: &App| {
        s.data
            .device_access
            .get(id)
            .map_or(Press::Ignore, |editor| editor.press(pane, control))
    };
    let mut press = asks(s);
    if let Press::Arm = press
        && input == GatePress::Assistive
        && s.windows.get(tx.window_key()).gate.holds_confirmation()
    {
        // The person confirmed something to the computer. If it was this very
        // change, the press is the last one, and needs none before it.
        source::edit(&mut s.data, id, |editor| {
            editor.arm(pane, control, alfonso_core::wire::outbox::new_id)
        });
        press = match asks(s) {
            Press::Send(write, operation) if s.confirmed(tx.window_key(), &operation, input) => {
                Press::Send(write, operation)
            }
            _ => return,
        };
    }
    match press {
        Press::Arm
            if s.windows
                .get(tx.window_key())
                .gate
                .check_press(input, crate::gate::now(s))
                .is_ok() =>
        {
            source::edit(&mut s.data, id, |editor| {
                editor.arm(pane, control, alfonso_core::wire::outbox::new_id)
            });
        }
        Press::Send(write, operation) => {
            source::edit(&mut s.data, id, |editor| {
                editor.disarm();
            });
            if s.allows_press(tx.window_key(), &key, &operation, input) {
                source::send(s, write);
            }
        }
        _ => {}
    }
}

fn hints(p: &Palette, armed: bool) -> El {
    row()
        .min_w(0.)
        .w_full()
        .px(7.)
        .gap(S12)
        .center_y()
        .children(
            rules::KEYS
                .iter()
                .copied()
                .chain(armed.then_some(rules::SAVE_KEY))
                .map(|(key, words)| {
                    row()
                        .min_w(0.)
                        .shrink()
                        .gap(S4)
                        .center_y()
                        .child(key_cap(key, p))
                        .child(truncated(words, 11., REGULAR, p.ink_3))
                }),
        )
}

pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(id) = s
        .windows
        .get(window)
        .panes
        .computers
        .open(pane)
        .filter(|id| {
            alfonso_core::panes::computers::picked_device(&s.data.computers, Some(id)).is_some()
        })
        .map(str::to_owned)
    else {
        return false;
    };
    if key == "escape" {
        if s.data.device_access.get(&id).is_some_and(|editor| {
            editor.armed(pane, Control::Save) || editor.armed(pane, Control::Reset)
        }) {
            source::edit(&mut s.data, &id, |editor| {
                editor.disarm();
            });
        } else {
            super::disclose(s, window, pane, &id, Disclosure::Close);
        }
        return true;
    }
    let editor = s.data.device_access.get(&id);
    if key == "enter" {
        if editor.is_some_and(|editor| editor.armed(pane, Control::Save)) {
            press(s, pane, &id, Control::Save, tx);
        }
        return true;
    }
    if !matches!(key, "up" | "down" | "left" | "right" | " ") {
        return false;
    }
    let mut tree = s
        .windows
        .get(window)
        .panes
        .computers
        .panes
        .get(&pane)
        .map(|p| p.access.clone())
        .unwrap_or_default();
    let shown = editor.and_then(Editor::shown);
    let rows = shown
        .as_ref()
        .map_or_else(Vec::new, |access| tree.rows(access, super::local_name(s)));
    if matches!(key, "up" | "down") {
        if let Some(next) = tree.step(&rows, if key == "down" { 1 } else { -1 }) {
            set_tree(s, window, pane, tree);
            tx.scroll_into_view_in(format!("computers-{pane}"), row_key(pane, &next));
        }
    } else if !tx.key_repeat() {
        let at = tree.selected(&rows);
        match key {
            " " => {
                if let Some(item) = at {
                    toggle(s, &id, item.target.clone());
                }
            }
            direction => {
                if at.is_some_and(|item| tree.disclose(item, direction == "right")) {
                    set_tree(s, window, pane, tree);
                } else if direction == "left" {
                    super::disclose(s, window, pane, &id, Disclosure::Close);
                }
            }
        }
    }
    true
}
