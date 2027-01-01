//! The title bar's Notices panel, drawn over the panes and under dialogs.

use std::collections::BTreeMap;
use std::rc::Rc;

use alfonso_core::model::day;
use alfonso_core::panes::empty::Quiet;
use alfonso_core::panes::notices_panel::{self as rules, AttachmentGlyph, Input, SenderMark, Tag};
use alfonso_core::wire::user_notices::{Attachment, Mute, Notice};
use rune::{
    Color, Cursor, Cx, El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text,
};
use rune_kit::Markdown;

use crate::chat::draw::reply;
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::state::{App, InWindow, Which, WindowId};
use crate::title_panel::{self, Focus};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{CLEAR, GROUP_ABOVE, GROUP_BELOW, RADIUS_CARD, S2, S4, S6, S8, S10, S12};
use crate::ui::{BOLD, REGULAR, SEMIBOLD, avatar, icon, measured_paragraph};

pub(crate) mod chat;
pub(crate) mod scenes;
mod waiting;

use waiting::UnreadWait;

pub(crate) use chat::{said_place, show_said};

/// The title bar control left available while the panel is open.
pub const TRIGGER: &str = "notices";
pub(crate) const SURFACE: &str = "notices-panel";
const LIST: &str = "notices-list";
// The panel's header, its foot, and the line under the list saying why a
// write failed.
const HEAD: &str = "notices-head";
const FOOT: &str = "notices-foot";
const NOTE: &str = "notices-note";
const BODY_LINE: f32 = 17.;
const BODY_TOP: f32 = 2.;
const BODY_LINES: usize = 2;
const TITLE_LINE: f32 = 18.;
/// The height of a row's first line, with its sender and its date.
const SENDER_LINE: f32 = 12.5 * crate::panes::LINE_HEIGHT;
/// A list with more notices than this is always taller than the panel, and
/// builds only those near sight.
const BUILT_WHOLE: usize = 40;
/// Heights a row is estimated at until it is built: the least a closed notice
/// takes, less its title and body, and a day's heading.
const ROW_LEAST: f32 = 9. + SENDER_LINE + S10;
const HEADING_HEIGHT: f32 = 37.;
/// How much sooner a notice's kind gives way than its sender's name.
const KIND_GIVES_WAY: f32 = 1000.;
/// Lines a said message shows before its fold: it fills the title's place as
/// well as the body's.
const ONCE_LINES: usize = 3;

/// What this window keeps for the Notices panel, apart from its notices.
#[derive(Default)]
pub struct Window {
    open: Option<Opened>,
    showing: u64,
}

#[derive(Default)]
struct Opened {
    panel: rules::Panel,
    unread_wait: Option<UnreadWait>,
    focus: Focus,
    failure: Option<String>,
    hovered: Option<u64>,
    body_heights: BTreeMap<u64, f32>,
    /// The whole height of a Markdown body's plain preview, by notice: whether
    /// a closed row that shows the preview cuts any of its words.
    preview_heights: BTreeMap<u64, f32>,
}

impl Window {
    /// Whether the title bar's button has opened the panel.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Names this showing so an overdue refusal can't appear in a new one.
    pub fn showing(&self) -> u64 {
        self.showing
    }

    /// Puts a refused action's reason at the foot of the panel that sent it.
    pub fn failed(&mut self, showing: u64, reason: String) {
        if self.showing == showing
            && let Some(open) = &mut self.open
        {
            open.failure = Some(reason);
        }
    }

    /// A new allowed press clears the last refusal, as it tries a new action.
    pub fn clear_failure(&mut self) {
        if let Some(open) = &mut self.open {
            open.failure = None;
        }
    }
}

/// Toggles the panel from its button or from the window-wide shortcut.
pub fn toggle(s: &mut App, tx: &mut Tx) {
    tx.instant();
    if s.windows.get(tx.window_key()).notices_panel.is_open() {
        close(s, tx);
    } else if s.data.notices.read() && s.windows.get(tx.window_key()).dialog.is_none() {
        s.windows.get_mut(tx.window_key()).work_search.leave();
        let focus = crate::approvals_panel::dismiss(s, tx.window_key())
            .unwrap_or_else(|| Focus::capture(tx));
        s.windows.get_mut(tx.window_key()).notices_panel.showing += 1;
        s.windows.get_mut(tx.window_key()).notices_panel.open = Some(Opened {
            focus,
            ..Opened::default()
        });
        crate::ui::focus(tx, SURFACE);
        tx.scroll_to_instant(LIST, 0., 0.);
        s.older_notices();
    }
}

/// Shows a notice without treating the notification click as a press on its
/// row: opening the panel must not mark the notice read.
///
/// A dialog open over the window stays open and keeps the keyboard: the
/// person may be writing in it, and a click on a notification is no reason
/// to throw that away. The panel then opens beneath the dialog.
pub(crate) fn reveal(s: &mut App, id: u64, tx: &mut Tx) {
    s.windows.get_mut(tx.window_key()).work_search.leave();
    let under_dialog = s.windows.get(tx.window_key()).dialog.is_some();
    let focus = dismiss(s, tx.window_key())
        .or_else(|| crate::approvals_panel::dismiss(s, tx.window_key()))
        .unwrap_or_else(|| {
            // Under a dialog the keyboard is in the dialog, and Rune gives it
            // back to where it was when the dialog closes. That is not a
            // place for the panel to return it to.
            if under_dialog {
                Focus::default()
            } else {
                Focus::capture(tx)
            }
        });
    s.windows.get_mut(tx.window_key()).notices_panel.showing += 1;
    s.windows.get_mut(tx.window_key()).notices_panel.open = Some(Opened {
        panel: rules::Panel::new(Some(id)),
        focus,
        ..Opened::default()
    });
    tx.instant();
    if !under_dialog {
        crate::ui::focus(tx, SURFACE);
    }
    tx.scroll_into_view_in(LIST, row_key(id));
}

/// Lets go of the older notices while no window shows the panel, which alone
/// lists them. Returns whether any were held.
pub(crate) fn let_go_unshown(s: &mut App) -> bool {
    let held = crate::shown::Shown::peek(&s.data.notices).holds_older();
    if !held
        || s.windows
            .iter()
            .any(|window| window.notices_panel.is_open())
    {
        return false;
    }
    s.data.notices.let_go_older();
    true
}

fn close(s: &mut App, tx: &mut Tx) {
    if let Some(focus) = dismiss(s, tx.window_key()) {
        focus.restore(tx);
    }
}

pub(crate) fn dismiss(s: &mut App, which: impl Which) -> Option<Focus> {
    s.windows.get(which).notices_panel.is_open().then(|| {
        s.windows
            .get_mut(which)
            .notices_panel
            .open
            .take()
            .expect("open panel")
            .focus
    })
}

fn apply(s: &mut App, input: Input, control: &str, tx: &mut Tx) -> bool {
    let counted = service_counts_unread(s);
    let window = s.windows.get_mut(tx.window_key());
    let Some(held) = &mut window.notices_panel.open else {
        return false;
    };
    if window.dialog.is_some() {
        return false;
    }
    tx.instant();
    if let Input::Filter { unread_only } = &input {
        if held.unread_wait.is_some() {
            if !unread_only {
                held.unread_wait = None;
            }
            return true;
        }
        if *unread_only && !held.panel.unread_only && UnreadWait::needed(&s.data.notices, counted) {
            let rows = held.panel.shown(&s.data.notices);
            if !rows.is_empty() {
                held.unread_wait = Some(UnreadWait::begin(rows, s.data.notices.has_more(), tx));
                s.wake_for_poll();
                return true;
            }
        }
    } else if held.unread_wait.is_some() && UnreadWait::blocks(&input) {
        return true;
    }
    let attached_to = match &input {
        Input::Attachment(id, _) => Some(*id),
        _ => held.panel.cursor,
    };
    let response = held.panel.apply(input, &s.data.notices);
    if response.reveal
        && let Some(id) = held.panel.cursor
    {
        tx.scroll_into_view_in(LIST, row_key(id));
    }
    if response.older {
        s.older_notices();
    }
    if let Some(through) = response.read_all {
        s.read_all_notices(through, control, tx);
    }
    let mut actions = response.actions;
    if let Some((_, read)) = &response.attachment {
        actions.extend(read.clone());
    }
    s.notice_actions(actions, control, tx);
    // Only a chat this window can show closes the panel: one it can't find
    // leaves the panel as it was instead of closing on nothing.
    if let Some(place) = response
        .chat
        .as_ref()
        .and_then(|notice| said_place(s, notice))
    {
        close(s, tx);
        show_said(s, place, tx);
    }
    if let Some((attachment, _)) = response.attachment {
        close(s, tx);
        use alfonso_core::history::Document;
        let notices = s.data.notices.list();
        let notice = notices.iter().find(|notice| Some(notice.id) == attached_to);
        let origin = notice.map_or_else(Default::default, |notice| {
            s.data.fonso_words(notice.sender.agent())
        });
        match attachment {
            Attachment::Path { path, .. } => {
                crate::panes::document::open_file(s, path, (None, None), origin, tx)
            }
            Attachment::Artifact { id, .. } => {
                crate::panes::document::open(s, Document::Artifact { id }, Some(tx))
            }
            Attachment::Url { url, .. } => {
                crate::panes::document::open_link(s, &url, origin, None, tx)
            }
        }
    } else if response.close {
        close(s, tx);
    }
    response.handled
}

fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The panel's own Return opens its picked notice.
    if crate::ui::presses_a_control(ev, tx) {
        return false;
    }
    let name = match &ev.key {
        Key::Up => "up",
        Key::Down => "down",
        Key::Tab => "tab",
        Key::Escape => "escape",
        Key::Enter => "enter",
        Key::Text(name) => name.as_str(),
        _ => return false,
    };
    rules::key(&name.to_ascii_lowercase(), ev.mods.shift)
        .is_some_and(|input| apply(s, input, name, tx))
}

fn row_key(id: u64) -> String {
    format!("notice-{id}")
}

/// Which of a notice's measured heights a layout reports.
#[derive(Clone, Copy)]
enum Measured {
    /// The body as the opened row draws it.
    Body,
    /// A Markdown body's plain preview, laid out whole.
    Preview,
}

impl Opened {
    fn chose_unread(&self) -> bool {
        self.panel.unread_only || self.unread_wait.is_some()
    }

    fn heights(&mut self, which: Measured) -> &mut BTreeMap<u64, f32> {
        match which {
            Measured::Body => &mut self.body_heights,
            Measured::Preview => &mut self.preview_heights,
        }
    }
}

fn report_height(s: &mut App, showing: u64, id: u64, height: f32, which: Measured, tx: &mut Tx) {
    let panel = &s.windows.get(tx.window_key()).notices_panel;
    let held = panel.open.as_ref();
    let known = held.and_then(|held| match which {
        Measured::Body => held.body_heights.get(&id),
        Measured::Preview => held.preview_heights.get(&id),
    });
    if panel.showing == showing && held.is_some() && known != Some(&height) {
        if let Some(held) = &mut s.windows.get_mut(tx.window_key()).notices_panel.open {
            held.heights(which).insert(id, height);
        }
    } else {
        tx.live_only();
    }
}

/// Draws the open panel after the body, so none of the panes can clip it.
pub fn draw(s: &InWindow, cx: &Cx<App>, layer: &mut Vec<El>) {
    let which = s.id();
    let Some(held) = &s.windows.get(which).notices_panel.open else {
        return;
    };
    let Some([wide, high]) = title_panel::size(cx) else {
        return;
    };
    let inset = crate::shell::VIEW_INSET + crate::shell::PANE_INSET;
    let width = rules::width_in(wide, inset);
    if s.windows.get(which).dialog.is_none() {
        title_panel::outside(cx, layer, TRIGGER, [wide, high], close);
    }
    let p = &s.palette;
    let shown = held.unread_wait.as_ref().map_or_else(
        || held.panel.shown(&s.data.notices),
        |wait| wait.rows.clone(),
    );
    let additions: Vec<_> = s.data.computer_add_news.announcements().collect();
    let quiet = if !additions.is_empty() {
        None
    } else if shown.is_empty() && held.panel.unread_only && service_counts_unread(s) {
        rules::unread_search_words(s.data.notices.searching_older())
    } else {
        rules::empty_words(
            s.data.notices.read(),
            shown.is_empty(),
            held.panel.unread_only,
        )
    };
    let today = day(s.model.now, s.zone());
    let max_height = rules::max_height(high);
    // The panel grows with its list up to its tallest, so an empty list's
    // look may fill what the header, the foot, a failure's line, the
    // list's padding and the panel's border leave of that, inside the
    // list's gutters.
    let height = |key| cx.layout_size(key).map(|[_, high]| high);
    let room = height(HEAD).zip(height(FOOT)).map(|(head, foot)| {
        let note = height(NOTE).unwrap_or(0.);
        [width - 12., max_height - head - foot - note - 6. - 2.]
    });
    let more = held
        .unread_wait
        .as_ref()
        .map_or_else(|| s.data.notices.has_more(), |wait| wait.more);
    let list = col()
        .key(LIST)
        .w_full()
        .min_h(0.)
        .shrink()
        .px(S6)
        .pb(S6)
        .opacity(
            if held.unread_wait.as_ref().is_some_and(|wait| wait.faded) {
                0.55
            } else {
                1.
            },
        )
        .scroll(ScrollSpec::default())
        .children(quiet.map(|quiet| {
            let line = |words: &str| label(words, 12.5, REGULAR, p.ink_3).px(S10).py(14.);
            match quiet {
                Quiet::Empty(empty) => crate::panes::empty(p, &icons::BELL, &empty, room, line),
                Quiet::Line(words) => line(words),
            }
        }))
        .children(additions.into_iter().map(|added| {
            let (title, body, words) =
                crate::source::computer_add::news::words_of(added, s.model.now, &s.zone());
            let request = added.request.clone();
            let go = crate::ui::action::button(
                p,
                &words,
                crate::ui::action::Weight::PlainDanger,
                crate::ui::action::Size::Compact,
                true,
            );
            col()
                .key(format!("computer-added-notice-{request}"))
                .w_full()
                .min_w(0.)
                .px(S10)
                .py(S6)
                .gap(S6)
                .child(
                    rune::text(title)
                        .font(crate::ui::scale::TITLE)
                        .color(p.ink)
                        .wrap(),
                )
                .child(
                    rune::text(body)
                        .font(crate::ui::scale::TEXT)
                        .color(p.ink_2)
                        .wrap(),
                )
                .child(crate::ui::pressable(go, move |s: &mut App, tx| {
                    close(s, tx);
                    crate::source::computer_add::news::open(s, &request, tx);
                }))
        }))
        .children(notice_rows(s, held, shown, today))
        .children(more.then(|| {
            row()
                .px(S10)
                .py(S6)
                .child(command(p, "notices-more".into(), rules::OLDER, || {
                    Input::Older
                }))
        }));
    let list = if held.unread_wait.is_some() {
        list.role("group").label("Notices, busy")
    } else {
        list
    };
    layer.push(
        title_panel::surface(
            p,
            SURFACE,
            rules::TITLE,
            (wide - inset - width).max(0.),
            width,
            max_height,
        )
        .on_key(key)
        .child(header(s, held))
        .child(list)
        .children(held.failure.as_ref().map(|why| {
            label(why, 12., REGULAR, p.write_failure(why))
                .wrap()
                .px(14.)
                .py(S6)
                .key(NOTE)
                .role("status")
                .label(why.as_str())
        }))
        .child(foot(held, &s.data.notices.mutes(), p, s.zone())),
    );
}

/// The notices under their days' headings.
fn notice_rows(s: &InWindow, held: &Opened, shown: Vec<Notice>, today: String) -> Vec<El> {
    let headed = rules::rows(&shown, &today, s.zone());
    if shown.len() <= BUILT_WHOLE {
        return headed
            .flat_map(|(heading, notice)| {
                let heading = heading.map(|words| day_heading(words, &s.palette));
                let row = notice_row(s, held, notice, &today);
                heading.into_iter().chain([row])
            })
            .collect();
    }
    // One entry for each row: a notice's index in `shown`, and the day's
    // heading when the row is the heading above that notice.
    let entries: Rc<[(usize, Option<&'static str>)]> = headed
        .enumerate()
        .flat_map(|(at, (heading, _))| {
            let heading = heading.map(|words| (at, Some(words)));
            heading.into_iter().chain([(at, None)])
        })
        .collect();
    vec![virtual_rows(s.id(), entries, shown.into(), today)]
}

/// The rows `entries` names, of which only those near sight are built.
fn virtual_rows(
    window: WindowId,
    entries: Rc<[(usize, Option<&'static str>)]>,
    shown: Rc<[Notice]>,
    today: String,
) -> El {
    let order: Vec<_> = entries
        .iter()
        .map(|&(at, heading)| (shown[at].id, heading))
        .collect();
    let (named, notices) = (entries.clone(), shown.clone());
    let (heights, measured) = (entries.clone(), shown.clone());
    col()
        .key("notices-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            order.len(),
            ROW_LEAST,
            move |_: &App, i| {
                let (at, heading) = named[i];
                let key = row_key(notices[at].id);
                match heading {
                    Some(_) => format!("{key}-heading").into(),
                    None => key.into(),
                }
            },
            move |s: &App, i| {
                let s = &InWindow::new(s, window);
                match (entries[i], &s.window().notices_panel.open) {
                    ((_, Some(heading)), _) => day_heading(heading, &s.palette),
                    ((at, None), Some(held)) => notice_row(s, held, &shown[at], &today),
                    ((_, None), None) => el(),
                }
            },
        )
        .virtual_rows_version(&order)
        .virtual_row_estimates(move |_: &App, i| {
            let (at, heading) = heights[i];
            let notice = &measured[at];
            if heading.is_some() {
                HEADING_HEIGHT
            } else if notice.body.is_none() || rules::title_repeats_body(notice) {
                ROW_LEAST + TITLE_LINE
            } else {
                ROW_LEAST + TITLE_LINE + BODY_TOP + BODY_LINE
            }
        })
        .virtual_row_estimates_version(&order)
        .virtual_overscan(0.5, 0.25)
}

/// A day's heading keeps clear of the notices above and of the first one
/// under it, whose fill would otherwise run up to its words.
fn day_heading(words: &str, p: &Palette) -> El {
    label(words, 10.5, SEMIBOLD, p.ink_3)
        .px(S10)
        .pt(GROUP_ABOVE)
        .pb(GROUP_BELOW)
}

/// One line of text at the standard pane line height for its size.
fn label(words: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    lined(words, size, weight, color, size * crate::panes::LINE_HEIGHT)
}

/// One line of a notice's title or body at an explicit height in points.
fn lined(words: impl Into<String>, size: f32, weight: f32, color: Color, line: f32) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(line))
        .color(color)
        .nowrap()
}

fn disclosure(
    key: impl Into<String>,
    words: &'static str,
    input: impl Fn() -> Input + 'static,
    p: &Palette,
) -> El {
    let key = key.into();
    label(words, 12., REGULAR, p.ink_3)
        .key(key.clone())
        .role("button")
        .label(words)
        .cursor(Cursor::Pointer)
        .hover_fill(p.sheet_2)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            apply(s, input(), &key, tx);
        })
        .press_on_return()
        .preserve_focus_on_press(true)
}

fn command(
    p: &Palette,
    key: String,
    words: &'static str,
    input: impl Fn() -> Input + 'static,
) -> El {
    let button = action::button(p, words, Weight::Plain, Size::Compact, true);
    in_panel(button, key, input)
}

/// `button` as one of the panel's. It keeps the keyboard in the panel, whose
/// shortcuts act on the reached row, even when a pointer press makes one of
/// the row's commands disappear.
fn in_panel(button: El, key: String, input: impl Fn() -> Input + 'static) -> El {
    button
        .key(key.clone())
        .on_press(move |s: &mut App, tx: &mut Tx| {
            apply(s, input(), &key, tx);
        })
        .press_on_return()
        .preserve_focus_on_press(true)
}

fn service_counts_unread(s: &App) -> bool {
    s.data
        .residences
        .unread_notices
        .is_some_and(|count| count > 0)
}

pub(crate) fn mark_all_shown(s: &App) -> bool {
    rules::mark_all_shown(service_counts_unread(s), &s.data.notices)
}

/// A filtered list can be empty even while the service counts more unread
/// notices. Ask for the next page only while a window is looking for them.
pub(crate) fn poll_older(s: &mut App, tx: &mut Tx) -> bool {
    if Shown::peek(&s.data.notices).searching_older()
        && Shown::peek(&s.data.notices).has_more()
        && service_counts_unread(s)
        && !Shown::peek(&s.data.notices).has_unread(false)
        && s.windows.numbered().any(|(_, window)| {
            window.dialog.is_none()
                && Shown::peek(&window.notices_panel)
                    .open
                    .as_ref()
                    .is_some_and(Opened::chose_unread)
        })
    {
        s.older_notices();
    }
    waiting::settle(s, tx)
}

fn header(s: &App, held: &Opened) -> El {
    let p = &s.palette;
    let segment = |words, unread_only| {
        let on = held.chose_unread() == unread_only;
        label(
            words,
            12.,
            if on { SEMIBOLD } else { REGULAR },
            if on { p.ink } else { p.ink_2 },
        )
        .key(words)
        .role("tab")
        .label(words)
        .focus_selected(on)
        .px(9.)
        .py(S2)
        .fill(if on { p.sheet_3 } else { p.sheet })
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            apply(s, Input::Filter { unread_only }, words, tx);
        })
    };
    row()
        .key(HEAD)
        .center_y()
        .px(14.)
        .pt(S12)
        .pb(S8)
        .gap(S8)
        .child(label(rules::CAPTION, 11., SEMIBOLD, p.ink_3))
        .child(
            row()
                .border(1., p.rule)
                .border_layout()
                .radius(7.)
                .clip_rounded(7.)
                .child(segment(rules::ALL, false))
                .child(segment(rules::UNREAD, true)),
        )
        .child(el().grow(1.))
        .children(mark_all_shown(s).then(|| {
            if let Some(through) = s
                .data
                .notices
                .newest_update()
                .filter(|_| !*s.data.notices_reading_all)
            {
                command(p, "notices-read-all".into(), rules::MARK_ALL, move || {
                    Input::ReadAll(through)
                })
                .label(rules::MARK_ALL_SPOKEN)
            } else {
                action::button(p, rules::MARK_ALL, Weight::Plain, Size::Compact, false)
                    .key("notices-read-all")
                    .label(rules::MARK_ALL_SPOKEN)
            }
        }))
}

fn notice_row(s: &InWindow, held: &Opened, notice: &Notice, today: &str) -> El {
    let window = s.id();
    let p = &s.palette;
    let id = notice.id;
    let key = row_key(id);
    let unread = rules::unread(notice);
    let reached = held.panel.cursor == Some(id);
    let open = held.panel.open.contains(&id);
    let sender = match s.model.agent(notice.sender.agent()) {
        Some(agent) => avatar(s, agent, 26.),
        None => row()
            .size(26., 26.)
            .radius(13.)
            .fill(p.sheet_3)
            .center()
            .child(match rules::sender_mark(notice) {
                SenderMark::System => icon(&icons::SETTINGS, 13., p.ink_2),
                SenderMark::Initials(words) => label(words, 10., BOLD, p.ink_2),
            }),
    };
    let shown = reached || held.hovered == Some(id);
    let line = row()
        .gap(S6)
        .w_full()
        // The buttons are taller than the words they stand beside. The line
        // keeps the words' height, so nothing in the row moves when the
        // pointer comes to it, and the buttons end where the line ends and
        // reach into the row's empty edge above it. Their words therefore
        // stand a little higher than the sender's.
        .h(SENDER_LINE)
        .child(
            // The sender and its kind give way when the row is too narrow
            // for them, so the time keeps its place at the row's end.
            row()
                .center_y()
                .gap(S4)
                .min_w(0.)
                .shrink()
                .child(
                    label(&notice.sender.name, 12.5, SEMIBOLD, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(rules::kind_line(notice).map(|kind| {
                    label(kind, 12.5, REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink_by(KIND_GIVES_WAY)
                        .truncate()
                })),
        )
        .child(el().grow(1.));
    let line = if shown {
        line.items_end().child(actions(s, notice))
    } else {
        let line = line.center_y();
        line.children(rules::attachment_count(notice, open).map(|count| {
            label(count, 11.5, REGULAR, p.ink_3).key(format!("{key}-attachment-count"))
        }))
        .child(
            label(rules::when(notice, today, s.zone()), 11.5, REGULAR, p.ink_3)
                .key(format!("{key}-when")),
        )
    };
    let title_weight = if unread { SEMIBOLD } else { REGULAR };
    let title_ink = if notice.muted { p.ink_3 } else { p.ink };
    // A said message's title is the start of its body, so the body stands in
    // the title's place, in the title's type, and its words show once.
    let once = rules::title_repeats_body(notice);
    let mut content = col().grow(1.).min_w(0.).child(line);
    if !once {
        content =
            content.child(lined(&notice.title, 13., title_weight, title_ink, TITLE_LINE).wrap());
    }
    let mut fold = None;
    if let Some(body) = notice.body.as_ref() {
        let (size, weight, ink, line, top, lines) = if once {
            (13., title_weight, title_ink, TITLE_LINE, 0., ONCE_LINES)
        } else {
            let ink = if notice.muted { p.ink_3 } else { p.ink_2 };
            (12.5, REGULAR, ink, BODY_LINE, BODY_TOP, BODY_LINES)
        };
        let cut = held
            .body_heights
            .get(&id)
            .map(|&height| height > lines as f32 * line + top);
        let limit = (!open && cut != Some(false)).then_some(lines);
        let showing = s.windows.get(window).notices_panel.showing;
        let markdown = rules::body_is_markdown(notice);
        content = content.child(if markdown {
            let words = said_words(s, notice, body, TextStyle::new(size, weight).lh(line), ink);
            let preview = limit.map(|lines| {
                measured_paragraph(
                    format!("{key}-body"),
                    || lined(rules::said_preview(body), size, weight, ink, line).wrap(),
                    Some(lines),
                    move |s, [_, _, _, height], tx| {
                        report_height(s, showing, id, height, Measured::Preview, tx)
                    },
                )
            });
            // The room above the words is outside what they report, and
            // the cut above counts it, so it is added back.
            col().w_full().min_w(0.).pt(top).child(markdown_body(
                format!("{key}-body"),
                words,
                preview,
                move |s, [_, _, _, height], tx| {
                    report_height(s, showing, id, height + top, Measured::Body, tx)
                },
            ))
        } else {
            measured_paragraph(
                format!("{key}-body"),
                || lined(body, size, weight, ink, line).wrap().pt(top),
                limit,
                move |s, [_, _, _, height], tx| {
                    report_height(s, showing, id, height, Measured::Body, tx)
                },
            )
        });
        // A closed Markdown body that doesn't fit shows its plain preview,
        // which may still hold every word; Show all is offered only when
        // the preview itself is cut. Half a point covers rounding in a
        // preview that fills its lines exactly.
        let preview_cut = held
            .preview_heights
            .get(&id)
            .map(|&height| height > lines as f32 * line + 0.5);
        fold = match (cut, markdown && !open) {
            (Some(false), _) => None,
            (Some(true), true) => preview_cut
                .unwrap_or(true)
                .then_some(rules::fold_label(open)),
            (Some(true), false) => Some(rules::fold_label(open)),
            (None, _) => rules::fold_words(body, open),
        }
        .map(|words| disclosure(format!("{key}-more"), words, move || Input::Toggle(id), p));
    }
    if open && !notice.attachments.is_empty() {
        content = content.child(
            col().pt(S8).children(
                notice
                    .attachments
                    .iter()
                    .enumerate()
                    .map(|(at, attachment)| {
                        attachment_row(
                            p,
                            id,
                            &key,
                            at,
                            attachment,
                            reached && held.panel.attachment == Some(at),
                        )
                    }),
            ),
        );
    }
    let tags = rules::tags(notice);
    if !tags.is_empty() {
        content = content.child(
            row()
                .pt(S6)
                .gap(S6)
                .flex_wrap()
                .children(tags.into_iter().map(|tag| {
                    let (words, ink, rule, spoken) = match tag {
                        Tag::Urgent(words) => (words.into(), p.danger, p.danger.alpha(0.35), None),
                        Tag::Resolved(words) => {
                            (words.clone(), p.ok, p.ok.alpha(0.35), Some(words))
                        }
                        Tag::Quiet(words) => (words.into(), p.ink_3, p.rule, None),
                    };
                    // In a row, text that wraps keeps the width of its
                    // whole line unless it may shrink, and so ran past the
                    // row's edge. The tag shrinks to the column of the
                    // row's words instead, and its words wrap there, a word
                    // longer than the column breaking inside itself.
                    let pill = label(words, 11., REGULAR, ink)
                        .wrap_anywhere()
                        .min_w(0.)
                        .shrink()
                        .px(S6)
                        .py(1.)
                        .radius(5.)
                        .border(1., rule)
                        .border_layout();
                    match spoken {
                        Some(words) => pill.role("text").label(words),
                        None => pill,
                    }
                })),
        );
    }
    content = content.children(fold.map(|fold| row().mt(CLEAR).child(fold)));
    if held.panel.menu_for == Some(id) {
        content = content.child(
            col()
                .mt(6.)
                .padding(S4)
                .radius(9.)
                .border(1., p.rule)
                .border_layout()
                // The panel floats on white; a box inside it keeps that white.
                .fill(p.raised)
                .children(rules::mute_choices(notice).into_iter().enumerate().map(
                    |(at, (words, action))| {
                        let key = format!("{key}-mute-{at}");
                        label(&words, 12.5, REGULAR, p.ink)
                            .wrap()
                            .px(9.)
                            .py(5.)
                            .radius(6.)
                            .key(key.clone())
                            .role("menuitem")
                            .label(words)
                            // A menu's rows keep the arrow, as the
                            // system's own menus do.
                            .cursor(Cursor::Default)
                            .hover_fill(p.sheet_2)
                            .on_press(move |s: &mut App, tx: &mut Tx| {
                                apply(s, Input::ChooseMute(action.clone()), &key, tx);
                            })
                            .press_on_return()
                    },
                )),
        );
    }
    let mut card = row()
        .key(key.clone())
        .role("listitem")
        .label(rules::row_label(notice))
        .gap(S10)
        .px(S10)
        .pt(9.)
        .pb(S10)
        .radius(9.)
        .w_full()
        .fill(if reached {
            p.sheet_2
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(p.sheet_2)
        .cursor(Cursor::Pointer)
        .hover_tracks_bounds()
        .on_hover_change(move |s: &mut App, inside, _| {
            if let Some(held) = &mut s.windows.get_mut(window).notices_panel.open {
                if inside {
                    held.hovered = Some(id);
                } else if held.hovered == Some(id) {
                    held.hovered = None;
                }
            }
        })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            apply(s, Input::Toggle(id), &key, tx);
        })
        .tab_index(-1)
        .preserve_focus_on_press(true);
    if unread {
        card = card.child(el().absolute(1., 18.).size(6., 6.).radius(3.).fill(
            if rules::urgent(notice) {
                p.danger
            } else {
                p.ink
            },
        ));
    }
    card.child(sender).child(content)
}

/// What can be done with a notice, at the end of its first line in place of
/// its date, while the pointer or the keyboard is on the row.
fn actions(s: &App, notice: &Notice) -> El {
    let id = notice.id;
    let mute = format!("notice-{id}-{}", rules::MUTE);
    row()
        .key(format!("{}-actions", row_key(id)))
        .shrink_by(0.)
        .gap(S4)
        .center_y()
        .children(
            rules::opens_chat(notice)
                .then(|| row_control(s, id, rules::OPEN_CHAT, Input::OpenChat)),
        )
        .children(rules::unread(notice).then(|| row_control(s, id, rules::MARK_READ, Input::Read)))
        .child(row_control(s, id, rules::DISMISS, Input::Dismiss))
        .child(in_panel(
            action::opens_menu(&s.palette, rules::MUTE, Size::Compact),
            mute,
            move || Input::Mutes(Some(id)),
        ))
}

fn row_control(s: &App, id: u64, words: &'static str, input: fn(Option<u64>) -> Input) -> El {
    let key = format!("notice-{id}-{words}");
    command(&s.palette, key, words, move || input(Some(id)))
}

/// A body that is Markdown, drawn with the chat's Markdown style for a
/// `say` message's words (`ui::markdown_reply`), without the chat's bubble
/// or controls, in `font` and `ink`. Unlike the chat's words they can't be
/// selected: a press on them opens or closes the notice, as a press on a
/// plain body does.
fn said_words(s: &App, notice: &Notice, body: &str, font: TextStyle, ink: Color) -> El {
    let body = &*alfonso_core::own_lines::kept(body);
    // A link resolves as it would in the sender's chat, where the words were said.
    let sender = notice.sender.agent().to_owned();
    let style = crate::ui::markdown_fonts(crate::ui::markdown_style(s).text(ink), font);
    let open = move |s: &mut App, href: &str, tx: &mut Tx| {
        let origin = s.data.fonso_words(&sender);
        crate::panes::document::open_link(s, href, origin, None, tx)
    };
    let named = format!("notice-{}", notice.id);
    let markdown = |source: String, block: usize, more: reply::More<'_>| {
        let id = || format!("{named}-{block}");
        crate::ui::tables::with_tables(s, &source, id, style.clone(), |style| {
            let markdown = Markdown::new(source.clone())
                .html_as_text(true)
                .style(style)
                .wrap_anywhere(true);
            let open = open.clone();
            more(crate::ui::links::linked_alone(
                s, markdown, &source, None, open,
            ))
        })
    };
    // A notice doesn't say for which version of the display tags its words
    // were written.
    let Some(blocks) = alfonso_core::panes::reply_text::unstamped(body) else {
        return markdown(body.to_owned(), 0, Box::new(|words| words));
    };
    let of = reply::Shown {
        s,
        id: &named,
        body: font,
        width: 0.,
        live: false,
        selectable: false,
    };
    reply::draw_blocks(&of, blocks, open.clone(), |source, block, _, more| {
        markdown(source, block, more)
    })
}

/// Markdown `words` that report their whole height. Laid-out Markdown can't
/// be cut by lines as a paragraph is: paragraph gaps and code chips put its
/// lines off any fixed grid, so a cut by height slices a line in two. A
/// closed row that would cut it shows `preview` instead, the same words as
/// one plain paragraph already cut after whole lines with an ellipsis and
/// carrying its own key, and lays the Markdown out unseen beside it to keep
/// measuring the whole body.
fn markdown_body(
    key: String,
    words: El,
    preview: Option<El>,
    report: impl Fn(&mut App, [f32; 4], &mut Tx) + 'static,
) -> El {
    let whole = col().w_full().min_w(0.).child(words).on_layout_tx(report);
    let Some(preview) = preview else {
        return whole.key(key);
    };
    // Out of flow and clipped to no height, so the unseen copy can't make the
    // row or the list taller.
    col().w_full().min_w(0.).child(preview).child(
        col()
            .pin(Some(0.), Some(0.), Some(0.), None)
            .h(0.)
            .clip_rounded(0.)
            .child(
                whole
                    .key(format!("{key}-natural-markdown"))
                    .opacity(0.)
                    .inert()
                    .a11y_hidden(),
            ),
    )
}

fn attachment_row(
    p: &Palette,
    id: u64,
    notice: &str,
    at: usize,
    attachment: &Attachment,
    reached: bool,
) -> El {
    let (glyph, title, detail) = rules::attachment_words(attachment);
    let mark = match glyph {
        AttachmentGlyph::File => &icons::FILE,
        AttachmentGlyph::Link => &icons::LINK,
        AttachmentGlyph::FileText => &icons::FILE_TEXT,
    };
    let arrow = if matches!(glyph, AttachmentGlyph::Link) {
        &icons::EXTERNAL_LINK
    } else {
        &icons::CHEVRON_RIGHT
    };
    row()
        .key(format!("{notice}-attachment-{at}"))
        .role("button")
        .label(title.clone())
        .center_y()
        .gap(S8)
        .px(S10)
        .py(S8)
        .radius(RADIUS_CARD)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .fill(if reached {
            p.sheet_3
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(p.sheet_3)
        .cursor(Cursor::Pointer)
        .child(icon(mark, 16., p.ink_3))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .child(label(title, 13., REGULAR, p.ink).truncate())
                .child(label(detail, 11.5, REGULAR, p.ink_3).truncate()),
        )
        .child(icon(arrow, 13., p.ink_3))
        // The attachment press must not fall through to the notice's row.
        .on_press(move |s: &mut App, tx: &mut Tx| {
            apply(s, Input::Attachment(id, at), "notice-attachment", tx);
        })
        .tab_index(-1)
        .preserve_focus_on_press(true)
}

fn foot(held: &Opened, mutes: &[Mute], p: &Palette, zone: alfonso_core::clock::Zone) -> El {
    col()
        .key(FOOT)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(
            row()
                .center_y()
                .px(14.)
                .py(S8)
                .child(label(rules::mute_count(mutes.len()), 12., REGULAR, p.ink_3))
                .child(el().grow(1.))
                .children((!mutes.is_empty()).then(|| {
                    disclosure(
                        "notices-mutes",
                        rules::mutes_control(held.panel.show_mutes),
                        || Input::ToggleMutes,
                        p,
                    )
                })),
        )
        .children(mutes.iter().filter(|_| held.panel.show_mutes).map(|mute| {
            let id = mute.id;
            row()
                .center_y()
                .px(14.)
                .py(S6)
                .gap(S8)
                .border_sides([1., 0., 0., 0.], p.rule)
                .border_layout()
                .child(
                    label(rules::mute_words(mute, zone), 12.5, REGULAR, p.ink)
                        .min_w(0.)
                        .grow(1.)
                        .wrap(),
                )
                .child(command(
                    p,
                    format!("unmute-{id}"),
                    rules::UNMUTE,
                    move || Input::Unmute(id),
                ))
        }))
}

#[cfg(test)]
mod tests;

/// The four showings of the panel drawn from its recorded replies.
#[derive(Clone, Copy)]
pub enum Scene {
    Rest,
    Open,
    Mutes,
    Unread,
}

/// Loads recorded notices into a scene without sending an action.
pub fn scene(s: &mut App, pose: Scene) {
    use alfonso_core::wire::{
        snapshot::Update,
        user_notices::{self, FirstPage},
    };
    let file: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/notice-app-v1/notice-app.json"))
            .expect("the pinned notices samples");
    let page = |index: usize| {
        user_notices::page(&serde_json::to_vec(&file["samples"][index]["reply"]).unwrap())
            .expect("the pinned notices page")
    };
    let mut first = page(if matches!(pose, Scene::Unread) { 5 } else { 15 });
    if matches!(pose, Scene::Unread) {
        first.notices.splice(0..0, page(13).notices);
    } else {
        first.notices.extend(page(14).notices);
        first.notices.extend(page(13).notices);
        // The first watch change is the sample with text to open.
        let watch: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/notice-app-v1/notice-watch.json"))
                .expect("the pinned notice watch");
        let read =
            user_notices::watched_page(&watch["changes"][0]).expect("the pinned first change");
        first.notices.splice(0..0, read.notices);
    }
    let mut panel = rules::Panel::default();
    match pose {
        Scene::Rest => {}
        Scene::Open => panel = rules::Panel::new(first.notices.first().map(|notice| notice.id)),
        Scene::Mutes => {
            panel.cursor = first.notices.get(1).map(|notice| notice.id);
            panel.menu_for = panel.cursor;
        }
        Scene::Unread => panel.unread_only = true,
    }
    s.data.notices.apply(Update::All {
        rows: vec![FirstPage(first)],
        at: None,
    });
    s.windows.get_mut(s.windows.first_id()).notices_panel.open = Some(Opened {
        panel,
        ..Opened::default()
    });
}
