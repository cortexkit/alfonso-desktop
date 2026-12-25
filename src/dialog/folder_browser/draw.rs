//! How a folder browser looks: the computer's crumbs over a list of its
//! folders, then the open folder's full path. Every size is named here or
//! comes from the scale.

use std::rc::Rc;

use alfonso_core::panes::details_dialog::folder_browser::{
    self as rules, Browser, Load, Reading, Row, View,
};
use alfonso_core::visible_text::{folder, spoken};
use alfonso_core::wire::folder_browse::Failure;
use rune::{Color, El, GrowthSpec, ScrollSpec, Tx, col, el, row};

use super::{Host, Move, Seen, list_key, press_crumb, press_row, row_key};
use crate::dialog::{BODY_TAB, Hint};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{CONTROL_LARGE, RADIUS_CONTROL, S2, S8, S10};
use crate::ui::{REGULAR, icon};

/// The type size of a folder's name, the open folder's path and the words
/// that take the list's place.
pub(crate) const NAME_SIZE: f32 = 13.;
/// The type size of the words beside a name, the crumbs and a refusal.
pub(crate) const DETAIL_SIZE: f32 = 12.;
/// The height of the list, which keeps the browser the same size whatever
/// a folder holds.
const LIST_HEIGHT: f32 = 276.;
/// A row's height, and the room from one row's top to the next.
const ROW_HEIGHT: f32 = CONTROL_LARGE;
const ROW_PITCH: f32 = ROW_HEIGHT + S2;
/// More rows than this are built only while in sight.
const SHORT_LIST: usize = 8;
/// The widest the words beside a name may be, so a long destination path
/// gives way before the name does.
const DETAIL_WIDTH: f32 = 260.;
/// Icon sides: a row's folder, the chevron at a row's end, the crumbs' up
/// arrow and chevrons, and the folder over the words that take the list's
/// place.
const ROW_ICON: f32 = 16.;
const ROW_CHEVRON: f32 = 13.;
const UP_ICON: f32 = 16.;
const CRUMB_CHEVRON: f32 = 12.;
const PLACEHOLDER_ICON: f32 = 26.;

/// The browser's key hints: the arrows move, open and go up.
pub(crate) const HINTS: [Hint; 3] = [
    (&["\u{2191}", "\u{2193}"], rules::FOLDER_HINT),
    (&["\u{2192}"], rules::OPEN_HINT),
    (&["\u{2190}"], rules::UP_HINT),
];

/// What the dialog holding a browser says of it now, for its drawing.
pub(crate) struct Status {
    /// What it shows still stands: it may read and open folders.
    pub(crate) current: bool,
    /// What it showed is gone: no crumb and no path is drawn.
    pub(crate) cleared: bool,
    /// A change made from it is on its way: none of its crumbs opens.
    pub(crate) held: bool,
    /// The words that take the list's place once what it shows no longer
    /// stands.
    pub(crate) ended: Option<String>,
}

/// One line of words that gives way at its end.
fn line(value: impl Into<String>, size: f32, ink: Color) -> El {
    crate::dialog::words(value, size, REGULAR, ink)
        .min_w(0.)
        .shrink()
        .truncate()
}

/// Words that wrap, anywhere in a long path.
fn wrap(value: impl Into<String>, size: f32, ink: Color) -> El {
    crate::dialog::words(value, size, REGULAR, ink)
        .min_w(0.)
        .wrap_anywhere()
}

/// Scrolls the list keyed `list` so its row at `index` is in sight.
pub(super) fn scroll_to(tx: &mut Tx, list: &str, index: usize) {
    let top = index as f32 * ROW_PITCH - (LIST_HEIGHT - ROW_PITCH) / 2.;
    tx.scroll_to_instant(list, 0., top.max(0.));
}

/// The crumbs: up, the computer's name for its first page, then the
/// folders down to the open one. A press on one opens it.
pub(crate) fn trail<H: Host>(s: &App, browser: &Browser, computer: &str, status: &Status) -> El {
    let p = &s.palette;
    let key = H::KEY;
    let visit = browser.visit();
    // A lost permission or a replaced link leaves nothing of what the
    // browser showed, even in the moment before the browser itself is
    // cleared.
    let crumbs = if status.cleared {
        Vec::new()
    } else {
        browser.crumbs()
    };
    let top = matches!(browser.view(), View::Places(_));
    let can_go = |enabled: bool| status.current && enabled && !status.held;
    let up = can_go(!top);
    let mut trail = row()
        .key(format!("{key}-trail"))
        .min_w(0.)
        .w_full()
        .gap(S8)
        .center_y()
        .child(crumb_control(
            format!("{key}-up"),
            rules::UP_HINT,
            up,
            icon(
                &icons::ARROW_UP,
                UP_ICON,
                if up { p.ink_2 } else { p.ink_4 },
            ),
            move |s, tx| press_crumb::<H>(s, tx, Move::Up, visit),
        ));
    let count = crumbs.len();
    trail = trail.child(crumb_control(
        format!("{key}-crumb-holder"),
        computer,
        up,
        line(
            computer.to_owned(),
            DETAIL_SIZE,
            if count == 0 { p.ink } else { p.ink_2 },
        ),
        move |s, tx| press_crumb::<H>(s, tx, Move::Crumb(None), visit),
    ));
    for (index, crumb) in crumbs.into_iter().enumerate() {
        let last = index + 1 == count;
        let name = folder(&crumb.name);
        trail = trail
            .child(icon(&icons::CHEVRON_RIGHT, CRUMB_CHEVRON, p.ink_4).a11y_hidden())
            .child(crumb_control(
                format!("{key}-crumb-{index}"),
                &spoken(&name),
                can_go(!last),
                line(name, DETAIL_SIZE, if last { p.ink } else { p.ink_2 }),
                move |s, tx| press_crumb::<H>(s, tx, Move::Crumb(Some(index)), visit),
            ));
    }
    trail
}

/// A crumb or the up arrow: a control that acts while `enabled`.
fn crumb_control(
    key: String,
    label: &str,
    enabled: bool,
    content: El,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let control = row()
        .key(key)
        .min_w(0.)
        .shrink()
        .center_y()
        .role("button")
        .label(label)
        .disabled(!enabled)
        .focusable(enabled)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .child(content);
    if enabled {
        control.on_press(action)
    } else {
        control
    }
}

/// The words for a failed read: the link's own when it gave any, else
/// that the first page or the folder couldn't be read.
fn failure_words(failure: &Failure, computer: &str, first: bool) -> String {
    failure.words().map(str::to_owned).unwrap_or_else(|| {
        if first {
            rules::places_failed(computer)
        } else {
            rules::folder_failed(computer)
        }
    })
}

/// The list, or the words that take its place, with the dialog's Try
/// again, `again`, under a read that failed.
pub(crate) fn list<H: Host>(
    s: &InWindow,
    seen: &Seen<'_>,
    computer: &str,
    status: &Status,
    again: &dyn Fn() -> El,
) -> El {
    let p = &s.palette;
    let key = H::KEY;
    let frame = || {
        col()
            .key(format!("{key}-area"))
            .w_full()
            .min_w(0.)
            .h(LIST_HEIGHT)
            .min_h(LIST_HEIGHT)
    };
    let placeholder = |words: String, retry: bool| {
        frame().child(
            col()
                .key(format!("{key}-placeholder"))
                .w_full()
                .grow(1.)
                .center()
                .gap(S10)
                .child(icon(&icons::FOLDER, PLACEHOLDER_ICON, p.ink_4).a11y_hidden())
                .child(wrap(words, NAME_SIZE, p.ink_2).role("status"))
                .children(retry.then(again)),
        )
    };
    if let Some(words) = &status.ended {
        return placeholder(words.clone(), false);
    }
    match seen.browser.view() {
        View::Places(Load::Due | Load::Reading) => {
            return placeholder(rules::reading(computer), false);
        }
        View::Places(Load::Failed(failure)) => {
            return placeholder(failure_words(failure, computer, true), true);
        }
        View::Folder(open) if open.listed.is_none() => {
            return match &open.reading {
                Reading::Failed(Failure::Denied) => placeholder(rules::denied(computer), false),
                Reading::Failed(failure) => {
                    placeholder(failure_words(failure, computer, false), true)
                }
                _ => placeholder(rules::reading(computer), false),
            };
        }
        View::Folder(open) => {
            if open
                .listed
                .as_ref()
                .is_some_and(|listed| listed.folders.is_empty())
            {
                return match &open.reading {
                    Reading::Complete => placeholder(rules::EMPTY.into(), false),
                    Reading::Failed(failure) => {
                        placeholder(failure_words(failure, computer, false), true)
                    }
                    _ => placeholder(rules::reading(computer), false),
                };
            }
        }
        View::Places(Load::Read(_)) => {}
    }
    let count = seen.browser.row_count(seen.lead.as_ref());
    frame().child(rows::<H>(s, s.id(), count))
}

/// The rows: all of a short list, only those in sight of a long one.
fn rows<H: Host>(s: &App, which: WindowId, count: usize) -> El {
    let build = move |s: &App, index: usize| -> El {
        let Some(seen) = H::seen(s, which) else {
            return el();
        };
        let Some(row) = seen.browser.row_at(seen.lead.as_ref(), index) else {
            return el();
        };
        let highlighted = seen.browser.highlight() == Some(row.path.as_str());
        row_el::<H>(
            s,
            &row,
            index,
            highlighted,
            seen.roots,
            seen.browser.visit(),
        )
    };
    let list = col().min_w(0.).w_full().gap(S2);
    if count <= SHORT_LIST {
        return list
            .key(list_key::<H>())
            .children((0..count).map(|index| build(s, index)));
    }
    let version = crate::shown::Shown::version(&s.windows.get(which).dialog);
    let build = Rc::new(build);
    col()
        .key(list_key::<H>())
        .w_full()
        .min_w(0.)
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .min_w(0.)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    ROW_PITCH,
                    move |_: &App, index| row_key::<H>(index).into(),
                    move |s: &App, index| col().w_full().h(ROW_PITCH).child(build(s, index)),
                )
                .virtual_rows_version(version),
        )
}

/// One folder's row: a press, or Return while it holds the keyboard,
/// opens it.
fn row_el<H: Host>(
    s: &App,
    row_data: &Row,
    index: usize,
    highlighted: bool,
    roots: &[String],
    visit: u64,
) -> El {
    let p = &s.palette;
    let detail = row_data.detail(roots);
    let path = row_data.path.clone();
    row()
        .key(row_key::<H>(index))
        .w_full()
        .min_w(0.)
        .h(ROW_HEIGHT)
        .center_y()
        .gap(S10)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(if highlighted { p.sheet_2 } else { p.sheet })
        .hover(p.sheet_2)
        .role("button")
        .label(row_data.spoken(roots))
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .on_press(move |s: &mut App, tx: &mut Tx| press_row::<H>(s, tx, &path, visit))
        .child(icon(&icons::FOLDER, ROW_ICON, p.folder_ink()).a11y_hidden())
        .child(line(folder(&row_data.name), NAME_SIZE, p.ink).grow(1.))
        .children(detail.map(|detail| {
            line(detail, DETAIL_SIZE, p.ink_3)
                .max_w(DETAIL_WIDTH)
                .a11y_hidden()
        }))
        .child(icon(&icons::CHEVRON_RIGHT, ROW_CHEVRON, p.ink_4).a11y_hidden())
}

/// What stands under the list while a folder is open: its full path, then
/// why not all of it could be read, with the dialog's Try again, `again`.
/// Nothing on the first page.
pub(crate) fn folder_lines<H: Host>(
    s: &App,
    browser: &Browser,
    computer: &str,
    status: &Status,
    again: &dyn Fn() -> El,
) -> Vec<El> {
    let p = &s.palette;
    let mut lines = Vec::new();
    let View::Folder(open) = browser.view() else {
        return lines;
    };
    if let Some(path) = browser.shown_path().filter(|_| !status.cleared) {
        let shown = rules::open_folder(path);
        lines.push(
            wrap(shown.clone(), NAME_SIZE, p.ink)
                .label(spoken(&shown))
                .key(format!("{}-path", H::KEY)),
        );
    }
    // Rows shown, but not all of the folder: say so, with Try again.
    let partial = open
        .listed
        .as_ref()
        .is_some_and(|listed| !listed.folders.is_empty());
    if let (true, true, Reading::Failed(failure)) = (status.current, partial, &open.reading) {
        let words = failure
            .words()
            .map_or_else(|| rules::folder_failed(computer), str::to_owned);
        lines.push(
            row()
                .min_w(0.)
                .w_full()
                .gap(S8)
                .center_y()
                .child(wrap(words, DETAIL_SIZE, p.ink_3).grow(1.).shrink())
                .child(again()),
        );
    }
    lines
}
