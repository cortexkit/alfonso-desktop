//! The Runs tab's six filters as one window draws them: a button for each
//! group, the chips of what is applied, and the picker each button opens.
//!
//! A picker works on a draft of the window's filters: its checks change
//! only the draft, Apply makes the draft the window's filters, and Cancel,
//! Escape or a press outside leave every filter as it was. Typing in its
//! search narrows the choices shown and nothing else. Its choices come from
//! core ([`filters::choices`]) over what is already known: nothing is read
//! to fill them. The picker is the window's own; another window's tab
//! change closes it unapplied, and it never opens again by itself.

use std::rc::Rc;

use alfonso_core::analytics::runs::filters::{self, Check, Choice, GROUPS, Group, Pick, Sources};
use alfonso_core::analytics::runs::live::Window;
use alfonso_core::analytics::runs::words::{Labels, Registry};
use alfonso_core::analytics::{Tab, spend};
use alfonso_core::panes::card_picks::ticked_first;
use alfonso_core::wire::runs::v2::Filter;
use rune::{
    Align, Cursor, El, GrowthSpec, HasPopup, Key, KeyEvent, Mods, ScrollSpec, Side, TextEdit, Tx,
    col, el, row, text, text_input,
};
use rune_kit::Checkbox;

use crate::icons;
use crate::source::runs_tab;
use crate::state::{App, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    BODY, CAPTION, CONTROL_REGULAR, CONTROL_SMALL, LABEL, META, RADIUS_CONTROL, RADIUS_DIALOG, S4,
    S6, S8, S10, S12, S24, TITLE, pill,
};
use crate::views::Component;

/// The picker's width: room for a long name beside its check and the
/// arrow that opens a parent's children.
const WIDTH: f32 = 280.;
/// One choice's line.
const LINE: f32 = 32.;
/// How many lines show before the list scrolls.
const LINES_SHOWN: usize = 8;

const PANEL: &str = "analytics-runs-filter-panel";
const FIND: &str = "analytics-runs-filter-find";
const OUTSIDE: &str = "analytics-runs-filter-outside";

/// A window's filter picker: the one open, if any, and its search field's
/// words. The words live outside the open picker so the field's edit
/// handler always has them to change, even while the picker closes.
#[derive(Default)]
pub(crate) struct Picker {
    opened: Option<Opened>,
    find: TextEdit,
    /// How many pickers this window has opened: each is numbered, so a
    /// press drawn for one that has since closed or been replaced is not
    /// taken for the one open now.
    opened_count: u64,
}

/// An open picker: the group it chooses in, over which Analytics pane, and
/// the draft its checks change.
pub(crate) struct Opened {
    number: u64,
    pane: u64,
    group: Group,
    draft: Filter,
    /// The parents shown with their children.
    open: Vec<Pick>,
    /// What the window's filters held as the picker opened.
    ticked: Vec<Pick>,
}

impl Picker {
    /// The group whose picker is open over `pane`, if any.
    pub(crate) fn group(&self, pane: u64) -> Option<Group> {
        self.opened
            .as_ref()
            .filter(|opened| opened.pane == pane)
            .map(|opened| opened.group)
    }

    /// The draft of the open picker, if any.
    #[cfg(test)]
    pub(crate) fn draft(&self) -> Option<&Filter> {
        self.opened.as_ref().map(|opened| &opened.draft)
    }

    /// The words typed in the picker's search.
    #[cfg(test)]
    pub(crate) fn typed(&self) -> &str {
        &self.find.text
    }

    /// Opens `opened` as the window's picker, numbered after every one
    /// before it, with nothing typed in its search.
    fn open(&mut self, mut opened: Opened, typed: &str) {
        self.opened_count += 1;
        opened.number = self.opened_count;
        self.opened = Some(opened);
        self.find = TextEdit::new(typed);
    }
}

/// Whether window `window` shows the Runs tab's filters in `pane`: the tab
/// is shown there, and no blocked entry from Explore stands in place of
/// the filters. A press on a filter control drawn before then counts for
/// nothing, and neither does a press on a row of the list.
pub(crate) fn shown(s: &App, window: WindowId, pane: u64) -> bool {
    s.data.analytics.tab == Tab::Runs
        && s.shown_panes(window)
            .contains(&(pane, Component::Analytics))
        && runs_tab::window(s, window).is_none_or(|runs| runs.blocked().is_none())
}

/// Drops every window's picker unapplied, as when the shared tab leaves
/// Runs: a draft never comes back when Runs shows again, in any window,
/// whether or not that window has drawn since.
pub(crate) fn drop_drafts(s: &mut App) {
    for window in s.windows.ids() {
        dismiss(s, window);
    }
}

pub(crate) fn dismiss(s: &mut App, which: impl crate::state::Which) {
    if s.windows.get(which).runs_filter.opened.is_some() {
        s.windows.get_mut(which).runs_filter.opened = None;
    }
}

/// The key of `group`'s button in `pane`.
pub(crate) fn button_key(pane: u64, group: Group) -> String {
    format!("analytics-{pane}-runs-filter-{}", group.label())
}

/// The key of Clear all in `pane`.
pub(crate) fn clear_key(pane: u64) -> String {
    format!("analytics-{pane}-runs-clear-filters")
}

/// The key of the remove button on the chip of `pick` in `pane`.
pub(crate) fn chip_key(pane: u64, pick: &Pick) -> String {
    format!("analytics-{pane}-runs-chip-{pick:?}")
}

/// The key of `pick`'s check in the open picker.
pub(crate) fn choice_key(pick: &Pick) -> String {
    format!("analytics-runs-choice-{pick:?}")
}

/// The key of the arrow that shows or hides `pick`'s children.
pub(crate) fn fold_key(pick: &Pick) -> String {
    format!("analytics-runs-fold-{pick:?}")
}

pub(crate) const APPLY_KEY: &str = "analytics-runs-filter-apply";
pub(crate) const CANCEL_KEY: &str = "analytics-runs-filter-cancel";

/// The names the choices and chips are labelled with: the fleet's, then
/// the projects registry already read.
fn named<T>(s: &App, with: impl FnOnce(Labels) -> T) -> T {
    let names = spend::Names::of(&s.data.fleet);
    let registry = Registry::of(s.data.projects.registry.as_ref());
    with(Labels {
        names: &names,
        registry: &registry,
    })
}

/// `group`'s choices for window `window`, over the filters it applied.
fn choices(s: &App, window: WindowId, group: Group) -> Vec<Choice> {
    let held = runs_tab::window(s, window);
    let empty = Window::default();
    let held = held.unwrap_or(&empty);
    let declared = filters::declared();
    named(s, |labels| {
        filters::choices(
            group,
            &Sources {
                labels,
                declared: &declared,
                observed: held.seen(),
                applied: held.filter(),
            },
        )
    })
}

/// The six buttons, with Clear all at the line's end while any filter is
/// applied, and under them a chip for each applied choice.
pub(super) fn bar(s: &App, window: WindowId, pane: u64) -> El {
    let applied = runs_tab::window(s, window)
        .map(|runs| runs.filter().clone())
        .unwrap_or_default();
    let open = s.windows.get(window).runs_filter.group(pane);
    let picks = filters::applied(&applied);
    let clear = (!picks.is_empty()).then(|| {
        crate::ui::action::compact(s, filters::CLEAR_ALL, None, true, move |s, tx| {
            if !shown(s, window, pane) {
                return;
            }
            runs_tab::edit(s, window, Window::clear_filters);
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        })
        .key(clear_key(pane))
    });
    let buttons = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S8)
        .children(GROUPS.map(|group| {
            button(
                s,
                pane,
                group,
                filters::count(&applied, group),
                open == Some(group),
            )
        }))
        .child(el().grow(1.).min_w(0.))
        .children(clear);
    let chips = (!picks.is_empty()).then(|| {
        row()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .center_y()
            .gap(S6)
            .children(
                named(s, |labels| {
                    picks
                        .into_iter()
                        .map(|pick| (filters::pick_label(&pick, labels), pick))
                        .collect::<Vec<_>>()
                })
                .into_iter()
                .map(|(label, pick)| chip(s, window, pane, label, pick)),
            )
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(buttons)
        .children(chips)
}

/// A group's button, which opens its picker: its name, how many of its
/// choices are applied, and the arrow down.
fn button(s: &App, pane: u64, group: Group, count: usize, open: bool) -> El {
    let p = &s.palette;
    let active = count > 0;
    let spoken = if active {
        format!("{}, {count} chosen", group.label())
    } else {
        group.label().to_owned()
    };
    let count = active.then(|| {
        row()
            .h(CONTROL_SMALL - S8)
            .px(S6)
            .center_y()
            .radius(pill(CONTROL_SMALL - S8))
            .fill(p.neutral_wash)
            .a11y_hidden()
            .child(text(count.to_string()).font(CAPTION).color(p.link_ink))
    });
    row()
        .key(button_key(pane, group))
        .role("button")
        .label(spoken)
        .has_popup(HasPopup::Dialog)
        .expanded(open)
        .controls(PANEL)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(CONTROL_REGULAR)
        .px(S10)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(if active || open {
            p.picked_wash
        } else {
            p.raised
        })
        .border(
            1.,
            if active || open {
                p.active_filter_rule
            } else {
                p.rule
            },
        )
        .border_layout()
        .hover_fill(p.sheet_2)
        .child(
            text(group.label())
                .font(LABEL)
                .color(if active { p.link_ink } else { p.ink })
                .a11y_hidden(),
        )
        .children(count)
        .child(crate::ui::icon(&icons::CHEVRON_DOWN, 10., p.ink_2).a11y_hidden())
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            open_picker(s, window, pane, group, tx);
        })
}

/// One applied choice, with the button that removes it alone.
fn chip(s: &App, window: WindowId, pane: u64, label: String, pick: Pick) -> El {
    let p = &s.palette;
    let key = chip_key(pane, &pick);
    let remove = crate::ui::kit::icon_button(
        s,
        format!("Remove {label}"),
        &icons::X,
        false,
        true,
        move |s: &mut App, tx: &mut Tx| {
            if !shown(s, window, pane) {
                return;
            }
            runs_tab::edit(s, window, |runs| {
                let mut filter = runs.filter().clone();
                filters::remove(&mut filter, &pick) && runs.apply(filter)
            });
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        },
    )
    .key(key)
    .size(CONTROL_SMALL - S6, CONTROL_SMALL - S6);
    crate::ui::filter_chip(
        row()
            .min_w(0.)
            .gap(S4)
            .pr(S4)
            .child(
                text(label)
                    .font(META)
                    .color(p.ink)
                    .truncate()
                    .min_w(0.)
                    .shrink(),
            )
            .child(remove),
        true,
        p,
    )
}

/// Opens `group`'s picker over `pane` in window `window`, on a draft of
/// the window's filters, and gives the keyboard to its search or first
/// choice. Pressing the button of the picker that is open closes it.
pub(crate) fn open_picker(s: &mut App, window: WindowId, pane: u64, group: Group, tx: &mut Tx) {
    if !shown(s, window, pane) {
        return;
    }
    if let Some(number) = s
        .windows
        .get(window)
        .runs_filter
        .opened
        .as_ref()
        .filter(|opened| opened.pane == pane && opened.group == group)
        .map(|opened| opened.number)
    {
        close(s, number, tx, false);
        return;
    }
    let opened = opened(s, window, pane, group);
    s.windows.get_mut(window).runs_filter.open(opened, "");
    tx.instant();
    let first = match group.find() {
        Some(_) => FIND.to_owned(),
        None => lines(s, window)
            .first()
            .map_or_else(|| APPLY_KEY.to_owned(), |line| choice_key(&line.pick)),
    };
    crate::ui::focus_when_shown(tx, first);
}

/// `group`'s picker as it opens, on a draft of window `window`'s filters.
fn opened(s: &App, window: WindowId, pane: u64, group: Group) -> Opened {
    let draft = runs_tab::window(s, window)
        .map(|runs| runs.filter().clone())
        .unwrap_or_default();
    // A parent opens with its children when some of them are chosen; the
    // ended statuses always show under Completed.
    let open = choices(s, window, group)
        .into_iter()
        .filter(|choice| {
            !choice.children.is_empty()
                && (group == Group::Status
                    || filters::check(&draft, &choice.pick) == Check::Partial)
        })
        .map(|choice| choice.pick)
        .collect();
    Opened {
        number: 0,
        pane,
        group,
        ticked: filters::applied(&draft),
        draft,
        open,
    }
}

/// Opens `group`'s picker in the first window for a picture, with `typed`
/// in its search and `checked` chosen in its draft, as presses would.
pub(crate) fn scene(s: &mut App, group: Group, typed: &str, checked: &[Pick]) {
    let window = s.windows.first_id();
    let Some((pane, _)) = s
        .view_of(window)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
    else {
        return;
    };
    let mut opened = opened(s, window, pane, group);
    for pick in checked {
        filters::toggle(&mut opened.draft, pick);
        if let Some(parent) = choices(s, window, group)
            .into_iter()
            .find(|choice| choice.children.iter().any(|child| child.pick == *pick))
            .filter(|parent| !opened.open.contains(&parent.pick))
        {
            opened.open.push(parent.pick);
        }
    }
    s.windows.get_mut(window).runs_filter.open(opened, typed);
}

/// Closes the window's picker numbered `number`, applying its draft when
/// `apply` says so, and gives the keyboard back to the group's button. A
/// press drawn for a picker since closed or replaced does nothing.
fn close(s: &mut App, number: u64, tx: &mut Tx, apply: bool) {
    let window = s.windows.id_of(tx.window_key());
    let picker = &s.windows.get(window).runs_filter;
    if picker.opened.as_ref().map(|opened| opened.number) != Some(number) {
        return;
    }
    let Some(opened) = s.windows.get_mut(window).runs_filter.opened.take() else {
        return;
    };
    if apply && shown(s, window, opened.pane) {
        runs_tab::edit(s, window, |runs| runs.apply(opened.draft));
    }
    crate::ui::focus(tx, button_key(opened.pane, opened.group));
}

/// Drops pickers that can no longer show, in the poll of the window whose
/// frame this is: every window's once the shared tab has left Runs, and
/// this window's once its pane is gone. A draft dropped is never applied,
/// and doesn't open again when Runs shows again. Returns whether this
/// window's picker closed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(pane) = s
        .windows
        .get(window)
        .runs_filter
        .opened
        .as_ref()
        .map(|o| o.pane)
    else {
        if s.data.analytics.tab != Tab::Runs {
            drop_drafts(s);
        }
        return false;
    };
    if shown(s, window, pane) {
        return false;
    }
    if s.data.analytics.tab == Tab::Runs {
        s.windows.get_mut(window).runs_filter.opened = None;
    } else {
        drop_drafts(s);
    }
    true
}

/// One line of the open picker: a choice, under its parent or not.
struct Line {
    pick: Pick,
    label: String,
    check: Check,
    child: bool,
    /// For a parent, whether its children show.
    fold: Option<bool>,
}

/// The lines the open picker shows: every parent with the children of the
/// open ones, or with words typed in a searchable group, the choices that
/// hold them, best first. The Fonsos ticked as the picker opened stand
/// first, with or without words typed.
fn lines(s: &App, window: WindowId) -> Vec<Line> {
    let picker = &s.windows.get(window).runs_filter;
    let Some(opened) = &picker.opened else {
        return Vec::new();
    };
    // Only the Fonsos are ordered by who was ticked when the picker opened;
    // the other groups keep the order their choices come in.
    let fonsos = opened.group == Group::Alfonso;
    let choices = ticked_first(choices(s, window, opened.group), |choice| {
        fonsos && opened.ticked.contains(&choice.pick)
    });
    let line = |choice: &Choice, child: bool, fold: Option<bool>| Line {
        pick: choice.pick.clone(),
        label: choice.label.clone(),
        check: filters::check(&opened.draft, &choice.pick),
        child,
        fold,
    };
    let query = picker.find.text.as_str();
    if opened.group.find().is_some() && !query.trim().is_empty() {
        let labels: Vec<&str> = choices.iter().map(|choice| choice.label.as_str()).collect();
        let mut found = alfonso_core::picker::matches(&labels, query);
        if fonsos {
            found.sort_unstable();
        }
        return found
            .into_iter()
            .map(|at| line(&choices[at], false, None))
            .collect();
    }
    let mut lines = Vec::new();
    for choice in &choices {
        let fold = (!choice.children.is_empty()).then(|| opened.open.contains(&choice.pick));
        lines.push(line(choice, false, fold));
        if fold == Some(true) {
            lines.extend(choice.children.iter().map(|child| line(child, true, None)));
        }
    }
    lines
}

/// Changes the draft of the window's picker numbered `number`; a press
/// drawn for a picker since closed or replaced changes nothing.
fn edit_draft(s: &mut App, window: WindowId, number: u64, edit: impl FnOnce(&mut Opened)) {
    let picker = &s.windows.get(window).runs_filter;
    if picker.opened.as_ref().map(|opened| opened.number) != Some(number) {
        return;
    }
    if let Some(opened) = s.windows.get_mut(window).runs_filter.opened.as_mut() {
        edit(opened);
    }
}

/// Draws window `window`'s open picker under its button: a press-catcher
/// over the window that cancels it, and the panel with its title, search,
/// choices, Cancel and Apply.
pub(crate) fn draw(s: &App, window: WindowId, layer: &mut Vec<El>) {
    let picker = &s.windows.get(window).runs_filter;
    let Some(opened) = &picker.opened else {
        return;
    };
    if !shown(s, window, opened.pane) {
        return;
    }
    let p = &s.palette;
    let group = opened.group;
    let number = opened.number;
    let search = group.find().map(|find| {
        let field = text_input(&picker.find, BODY)
            .key(FIND)
            .label(find)
            .single_line()
            .placeholder(find, p.ink_3)
            .color(p.ink)
            .caret(p.ink, p.text_selection)
            .grow(1.)
            .min_w(0.)
            .on_edit(move |s: &mut App| &mut s.windows.get_mut(window).runs_filter.find)
            .on_input_key(keys);
        crate::ui::field(
            row()
                .w_full()
                .h(CONTROL_REGULAR)
                .px(S8)
                .gap(S8)
                .center_y()
                .child(crate::ui::icon(&icons::SEARCH, 14., p.ink_3).a11y_hidden())
                .child(field),
            p,
        )
    });
    let lines = Rc::new(lines(s, window));
    let count = lines.len();
    let list = if count == 0 {
        text(filters::NO_MATCH)
            .font(META)
            .color(p.ink_3)
            .role("status")
            .label(filters::NO_MATCH)
            .py(S8)
    } else {
        let keyed = lines.clone();
        let built = lines.clone();
        col()
            .key("analytics-runs-filter-list")
            .role("group")
            .label(group.title())
            .w_full()
            .h(count.min(LINES_SHOWN) as f32 * LINE)
            .min_h(0.)
            .shrink()
            .scroll(ScrollSpec::default())
            .child(col().w_full().growth(GrowthSpec::default()).virtual_rows(
                count,
                LINE,
                move |_: &App, at| {
                    keyed
                        .get(at)
                        .map_or_else(String::new, |line| choice_key(&line.pick))
                        .into()
                },
                move |s: &App, at| {
                    built
                        .get(at)
                        .map_or_else(el, |line| choice_line(s, window, number, line))
                },
            ))
    };
    let footer = row()
        .w_full()
        .gap(S8)
        .justify_end()
        .center_y()
        .child(action(
            s,
            filters::CANCEL,
            false,
            CANCEL_KEY,
            move |s, tx| close(s, number, tx, false),
        ))
        .child(action(s, filters::APPLY, true, APPLY_KEY, move |s, tx| {
            close(s, number, tx, true)
        }));
    let contents = col()
        .w_full()
        .min_w(0.)
        .padding(S12)
        .gap(S8)
        .child(
            text(group.title())
                .font(TITLE)
                .color(p.ink)
                .truncate()
                .min_w(0.),
        )
        .children(search)
        .child(list);
    layer.push(
        rune_kit::scrim_tx(OUTSIDE, move |s: &mut App, tx| close(s, number, tx, false))
            .preserve_focus_on_press(true)
            .cursor(Cursor::Default),
    );
    let panel = col()
        .key(PANEL)
        .role("dialog")
        .label(group.title())
        .on_key_preview(keys)
        // A press on a choice keeps the keyboard where it was, in the
        // search or on a choice, so Escape still reaches the picker.
        .preserve_focus_on_press(true)
        .anchored_fit(
            button_key(opened.pane, group),
            Side::Bottom,
            Align::Start,
            S6,
        )
        .w(WIDTH)
        .min_h(0.)
        .shrink()
        .instant_changes()
        .child(contents)
        .child(el().w_full().h(1.).fill(p.rule))
        .child(row().w_full().padding(S10).child(footer));
    layer.push(crate::ui::floating(panel, p, RADIUS_DIALOG));
}

/// Cancel or Apply at the picker's foot. Return presses either as Space
/// does.
fn action(
    s: &App,
    words: &str,
    submit: bool,
    key: &'static str,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let weight = if submit {
        Weight::Primary
    } else {
        Weight::Plain
    };
    action::button(&s.palette, words, weight, Size::Form, true)
        .on_press(press)
        .press_on_return()
        .key(key)
}

/// One choice: its check with its name, and for a parent the arrow that
/// shows or hides its children. The name stands inside the check's own
/// control, so a press on it checks the box as a press on the box does,
/// and a screen reader and Tab reach the two as one checkbox.
fn choice_line(s: &App, window: WindowId, number: u64, line: &Line) -> El {
    let p = &s.palette;
    let toggle = {
        let pick = line.pick.clone();
        move |s: &mut App, _: &mut Tx| {
            edit_draft(s, window, number, |opened| {
                filters::toggle(&mut opened.draft, &pick)
            });
        }
    };
    let name = text(line.label.clone())
        .font(BODY)
        .color(p.ink)
        .truncate()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .a11y_hidden();
    // The kit draws only the box: the control's name is given to it
    // directly, and the drawn name is added to the same control after the
    // box, where it can be cut short. The kit's gap after the box and the
    // line's own gap keep the room the name had beside it.
    let check = Checkbox::new(line.check == Check::On)
        .indeterminate(line.check == Check::Partial)
        .on_toggle_tx(toggle)
        .build(&s.kit)
        .label(line.label.clone())
        .key(choice_key(&line.pick))
        .min_w(0.)
        .shrink()
        .grow(1.)
        .child(row().min_w(0.).shrink().grow(1.).pl(S8).child(name));
    let fold = line.fold.map(|open| {
        let pick = line.pick.clone();
        crate::ui::kit::icon_button(
            s,
            line.label.clone(),
            if open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            false,
            true,
            move |s: &mut App, _: &mut Tx| {
                edit_draft(s, window, number, |opened| {
                    match opened.open.iter().position(|held| *held == pick) {
                        Some(at) => {
                            opened.open.remove(at);
                        }
                        None => opened.open.push(pick.clone()),
                    }
                });
            },
        )
        .key(fold_key(&line.pick))
        .expanded(open)
    });
    row()
        .w_full()
        .min_w(0.)
        .h(LINE)
        .pl(if line.child { S24 } else { 0. })
        .gap(S8)
        .center_y()
        .child(check)
        .children(fold)
}

/// Escape cancels the picker open in the window now, leaving every filter
/// as it was: a key reaches the picker that holds the keyboard.
fn keys(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let open = s.windows.get(window).runs_filter.opened.as_ref();
    if let Some(number) = open.map(|opened| opened.number) {
        close(s, number, tx, false);
    }
    true
}

/// Whether window `which` has a filter picker open.
pub(crate) fn is_open(s: &App, which: impl crate::state::Which) -> bool {
    s.windows.get(which).runs_filter.opened.is_some()
}
