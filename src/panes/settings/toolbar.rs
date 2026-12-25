//! Settings' bar over every page: the button that opens the list of pages
//! when the pane is too narrow to show it, the search over every setting,
//! the switch of how far pages go, and the mark that says file changes
//! apply immediately. Narrow panes wrap the bar onto a second line rather
//! than cut any of it off.

use alfonso_core::panes::settings::depth::{DEPTHS, Depth};
use alfonso_core::panes::settings::{Page, words};
use rune::{Align, Color, Cursor, El, HasPopup, Icon, Key, KeyEvent, Tx, el, row, text};

use super::{Fit, go, scroll, search_key, views, views_mut};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::picker::{self, Lead, Opened, Words};
use crate::ui::scale::{
    CONTROL_LARGE, CONTROL_REGULAR, CONTROL_SMALL, LABEL, META, RADIUS_CARD, RADIUS_CHIP,
    RADIUS_CONTROL, S2, S6, S8, S10, S12, S16, S24, SETTINGS_BAR_HEIGHT, SETTINGS_LIST_WIDTH,
    SETTINGS_PAGES_WIDTH, TEXT,
};

/// The search box's narrowest, before the bar wraps, and its widest.
const SEARCH_MIN: f32 = 212.;
const SEARCH_MAX: f32 = 390.;
/// A folded pane's box stops sooner, leaving the switch its room.
const SEARCH_MAX_FOLDED: f32 = 260.;
/// The box's usual width, before it takes half the room the bar's other
/// parts leave; a folded pane's is smaller.
const SEARCH_BASIS: f32 = 270.;
const SEARCH_BASIS_FOLDED: f32 = 190.;
/// Combined width of the depth switch and file-change notice in the full
/// toolbar, excluding the gap. A narrower system font should give the
/// notice more breathing room, not stretch the search field.
const FULL_CONTROLS: f32 = 394.;
/// The lock's glyph and the Settings button's glyph.
const GLYPH: f32 = 15.;

/// The shortcut that puts the keyboard in the search box, as the box shows
/// it: ⌘F on macOS, Ctrl+F on Windows and Linux.
const FIND_KEYS: &str = if cfg!(target_os = "macos") {
    "\u{2318}F"
} else {
    "Ctrl+F"
};

/// Words in one of the scale's type styles.
pub(super) fn styled(words: impl Into<String>, style: rune::TextStyle, ink: Color) -> El {
    text(words.into()).font(style).color(ink)
}

/// A bordered button with a glyph before its words, as the bar's and a
/// page title's buttons are drawn. The caller gives it a key, a press and
/// a spoken label.
pub(super) fn outline(glyph: &'static Icon, words: &str, p: &Palette) -> El {
    row()
        .role("button")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(CONTROL_REGULAR)
        .min_w(0.)
        .shrink()
        .px(S10)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .hover_fill(p.sheet_2)
        .child(icon(glyph, 15., p.ink_2).a11y_hidden())
        .child(
            styled(words, LABEL, p.ink)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}

/// The bar across the top of Settings' page column.
pub(super) fn bar(s: &InWindow, pane: u64, fit: Fit) -> El {
    let p = &s.palette;
    // AI Model Routing's pages show every setting while it has a page of
    // its own, so there the switch would change nothing.
    let switch = switched(s, s.id()).then(|| show_switch(s, pane, fit.folded));
    row()
        .key(format!("settings-bar-{pane}"))
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_BAR_HEIGHT)
        .px(if fit.wide { S24 } else { S16 })
        .py(S8)
        .gap(if fit.folded { S10 } else { S12 })
        .center_y()
        .flex_wrap()
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .children(fit.folded.then(|| pages_button(s, pane)))
        .child(search_box(s, pane, search_width(s, pane, fit)))
        .child(el().grow(1.).a11y_hidden())
        .children(switch)
        .children(super::protection::indicator(s, pane, fit.folded))
}

/// Whether window `window`'s page follows the switch of how far pages go.
fn switched(s: &App, window: WindowId) -> bool {
    !super::routing_page::shows_everything(s, window)
}

pub(super) fn pages_key(pane: u64) -> String {
    format!("settings-pages-{pane}")
}

/// The search box around its words.
pub(super) fn search_box_key(pane: u64) -> String {
    format!("settings-search-box-{pane}")
}

/// The button that stands in for the list of pages in a narrow pane.
fn pages_button(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let key = pages_key(pane);
    let open = picker::open_from(s, s.id(), &key);
    let face = outline(&icons::PANEL_LEFT_OPEN, words::PAGES_BUTTON, p)
        .label(words::PAGES_BUTTON)
        .has_popup(HasPopup::Listbox)
        .expanded(open)
        .controls(picker::PANEL);
    super::fields::activate_with(
        face,
        key,
        move |s, tx| open_pages(s, pane, tx),
        move |s, ev, tx| {
            if ev.key != Key::Down || ev.mods != rune::Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                open_pages(s, pane, tx);
            }
            true
        },
    )
}

/// Opens the list of pages under the Settings button, the shown page
/// checked. Picking one opens it; however the list closes, the keyboard
/// goes back to the button.
fn open_pages(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let opened = pages_picker(s, window, pane);
    picker::open(s, opened, tx);
}

/// A scene's list of pages, open under the Settings button. Nothing shows
/// while the pane is wide enough for the list itself, since the picker
/// draws only under a button that is drawn.
pub(super) fn scene_pages(s: &mut App) {
    let window = s.windows.first_id();
    let Some(pane) = super::settings_pane(s, window) else {
        return;
    };
    let opened = pages_picker(s, window, pane);
    *s.windows.get_mut(window).picker = picker::Window::scene(opened, "");
}

/// The list of pages window `window` opens under pane `pane`'s Settings
/// button, its shown page checked.
fn pages_picker(s: &App, window: WindowId, pane: u64) -> Opened {
    let page = super::shown_page(s, window);
    let entry = page.entry();
    let pages = super::nav_pages(s);
    let picked = pages.iter().position(|item| item.page == entry);
    let rows = pages
        .iter()
        .map(|item| picker::Row {
            line: None,
            label: if item.page == Page::Spending {
                format!(
                    "{} · {} \u{2197}",
                    item.label,
                    alfonso_core::analytics::TITLE
                )
            } else {
                item.label.clone()
            },
            lead: Lead::Mark(super::nav::glyph(s, &item.page).unwrap_or(&super::nav::NO_GLYPH)),
            mark: None,
        })
        .collect();
    let targets: Vec<Page> = pages.into_iter().map(|item| item.page).collect();
    Opened::new(
        pages_key(pane),
        Words {
            list: words::PAGES_LIST,
            find: words::FIND_PAGE,
            none: words::NO_PAGE_MATCHES,
        },
        rows,
        picked,
        move |s, at, tx| {
            if let Some(page) = targets.get(at) {
                go(s, pane, page.clone(), tx);
            }
        },
    )
    .panel(SETTINGS_PAGES_WIDTH, Align::Start)
}

/// The search box's width in the bar: its usual width and half of the room
/// the bar's other parts leave, the gap after it taking the other half,
/// kept between its narrowest and widest. The other parts are as wide as
/// they were last laid out; before that, as wide as their words measure.
/// Until the pane has been laid out once, the box takes its usual width.
fn search_width(s: &InWindow, pane: u64, fit: Fit) -> f32 {
    let (basis, widest) = if fit.folded {
        (SEARCH_BASIS_FOLDED, SEARCH_MAX_FOLDED)
    } else {
        (SEARCH_BASIS, SEARCH_MAX)
    };
    let Some([pane_width, _]) = crate::panes::room(pane) else {
        return basis.clamp(SEARCH_MIN, widest);
    };
    let laid_out = |key: &str| rune::memo::layout_size(key).map(|[width, _]| width);
    let wide_as = |text: &str, style| rune::text::measure(text, &[], style, None).0;
    let at = super::depth(s);
    let pad = if fit.folded { S8 } else { S10 };
    let switch = DEPTHS
        .iter()
        .map(|depth| {
            laid_out(&depth_key(pane, *depth)).unwrap_or_else(|| {
                wide_as(depth.name(), if *depth == at { LABEL } else { TEXT }) + 2. * pad
            })
        })
        .sum::<f32>()
        + S2 * (DEPTHS.len() + 1) as f32;
    let unstamped = super::protection::marked(s, s.id());
    let switched = switched(s, s.id());
    let mut parts = Vec::from_iter(switched.then_some(switch));
    if unstamped {
        parts.push(laid_out(&super::protection::key(pane)).unwrap_or_else(|| {
            if fit.folded {
                GLYPH
            } else {
                GLYPH + S8 + wide_as(words::FILE_CHANGES_APPLY, META)
            }
        }));
    }
    if fit.folded {
        // The Settings button: its border, its room inside, glyph and words.
        parts.push(
            laid_out(&pages_key(pane)).unwrap_or_else(|| {
                2. + 2. * S10 + GLYPH + S8 + wide_as(words::PAGES_BUTTON, LABEL)
            }),
        );
    }
    let column = pane_width - if fit.folded { 0. } else { SETTINGS_LIST_WIDTH };
    let side = if fit.wide { S24 } else { S16 };
    let gap = if fit.folded { S10 } else { S12 };
    // The box and the growing gap after it are the row's other two parts.
    let inner = column - 2. * side - gap * (parts.len() + 1) as f32;
    let room = inner - parts.iter().sum::<f32>();
    let preferred = if !fit.folded && unstamped && switched {
        inner - FULL_CONTROLS
    } else {
        room
    };
    // Let wider text take the gap first, then shrink the box before wrapping.
    ((basis + preferred) / 2.)
        .min(room)
        .clamp(SEARCH_MIN, widest)
}

/// The search box: what it holds searches every module's settings in the
/// window it is typed in; Escape or its x clears it. Typing more replaces
/// the search the window holds: only beginning a search is a step in the
/// window's history. While empty it shows the shortcut that reaches it.
fn search_box(s: &InWindow, pane: u64, width: f32) -> El {
    let p = &s.palette;
    let window = s.id();
    let name = search_key(pane);
    let held = views(s, window).search.clone();
    let input = super::editor::Input {
        name,
        label: words::SEARCH_ALL.into(),
        text: held.clone(),
        invalid: false,
    };
    let editor = input
        .editor(s, move |s: &mut App, text| {
            if s.windows.has(window) && views(s, window).search != text {
                let own = views_mut(s, window);
                own.search = text;
                own.picked = None;
                own.anchor = None;
            }
        })
        .placeholder(words::SEARCH_ALL, p.ink_3)
        .single_line();
    let end = if held.is_empty() {
        styled(FIND_KEYS, META, p.ink_3)
            .px(S6)
            .py(S2)
            .radius(RADIUS_CHIP)
            .fill(p.sheet_2)
            .a11y_hidden()
    } else {
        super::fields::activate(
            row()
                .role("button")
                .label(words::CLEAR_SEARCH)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .size(18., 18.)
                .center()
                .radius(RADIUS_CHIP)
                .hover_fill(p.sheet_2)
                .child(icon(&icons::X, 13., p.ink_3).a11y_hidden()),
            format!("settings-search-clear-{pane}"),
            move |s, tx| clear_search(s, pane, tx),
        )
    };
    row()
        .key(search_box_key(pane))
        .w(width)
        .min_w(SEARCH_MIN)
        .h(CONTROL_LARGE)
        .px(S10)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CARD)
        .fill(p.raised)
        .border(1., p.rule)
        .border_layout()
        .focus_border(p.item_ring)
        .child(icon(&icons::SEARCH, 14., p.ink_3).a11y_hidden())
        .child(editor)
        .child(end)
}

/// Ends the search in the window the press was made in: the box empties,
/// the page that was shown comes back, and the keyboard returns to the
/// pane. Emptying the box where the search began takes back its step.
pub(super) fn clear_search(s: &mut App, pane: u64, tx: &mut Tx) {
    let own = views_mut(s, tx.window_key());
    own.search.clear();
    own.picked = None;
    own.anchor = None;
    s.panes.settings.editors.forget(&search_key(pane));
    tx.scroll_to_instant(scroll(pane, "page"), 0., 0.);
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

/// ⌘F on macOS, Ctrl+F on Windows and Linux, while Settings has the
/// keyboard: the search box takes it. Only a fresh press counts.
pub(super) fn find_key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = ev.mods;
    let other = if cfg!(target_os = "macos") {
        mods.ctrl
    } else {
        mods.logo
    };
    if !matches!(ev.key, Key::Command(key) if key.eq_ignore_ascii_case(&'f'))
        || mods.shift
        || mods.alt
        || other
    {
        return false;
    }
    if !tx.key_repeat() && s.windows.get(tx.window_key()).dialog.is_none() {
        crate::ui::focus(tx, search_key(pane));
    }
    true
}

/// The switch of how far every page goes: Simple, Advanced or Expert.
fn show_switch(s: &App, pane: u64, folded: bool) -> El {
    let p = &s.palette;
    let at = super::depth(s);
    let choices = DEPTHS.map(|depth| {
        let picked = depth == at;
        let face = row()
            .role("radio")
            .label(depth.name())
            .checked(picked)
            .focusable(true)
            .cursor(Cursor::Pointer)
            .h(CONTROL_SMALL)
            .px(if folded { S8 } else { S10 })
            .center()
            .radius(RADIUS_CONTROL)
            .fill(if picked { p.raised } else { Color::TRANSPARENT })
            .hover_fill(if picked { p.raised } else { p.sheet_3 })
            .child(styled(
                depth.name(),
                if picked { LABEL } else { TEXT },
                if picked { p.ink } else { p.ink_2 },
            ));
        super::fields::activate(face, depth_key(pane, depth), move |s, tx| {
            super::pick_depth(s, pane, depth, tx)
        })
    });
    row()
        .role("radiogroup")
        .label(words::SHOW_LABEL)
        .focus_group()
        .padding(S2)
        .gap(S2)
        .center_y()
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .children(choices)
}

pub(super) fn depth_key(pane: u64, depth: Depth) -> String {
    format!("settings-depth-{pane}-{}", depth.name())
}
