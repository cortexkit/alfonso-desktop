//! A module's live log in its details: each line's time, level in its
//! colour and words, oldest at the top. Chips pick the levels and a field
//! takes words to look for; both go to the daemon, which does the
//! filtering. Scrolling to the top asks for older lines; the list builds
//! only the lines near sight, and a line the daemon cut short says so.

use alfonso_core::status_page::details::{self as says, Levels, Tone};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, Mods, ScrollSpec, Span, TextEdit, TextStyle, col, el, rich,
    row, text, text_input,
};

use super::details::{caption, note, scrolled_by_keys, section_key, wash};
use super::{READING, close_details, words};
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::status_page::{LogScroll, WindowReads};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{S4, S6, S8, S10, S16};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, pressable};

/// A line's height when its words fit on one line.
const LINE: f32 = 17.;

/// The scrolling log's key.
pub(super) fn viewport(pane: u64) -> String {
    format!("status-log-{pane}")
}

/// The log's controls in the order drawn: its level chips and its filter,
/// unless there is no log to filter, then its lines.
pub(super) fn stops(pane: u64, reads: Option<&WindowReads<WindowId>>) -> Vec<String> {
    if reads.is_some_and(|reads| reads.log_notice.is_some()) {
        return Vec::new();
    }
    let mut keys: Vec<String> = Levels::EVERY.into_iter().map(chip_key).collect();
    keys.push(filter_key(pane));
    let log = reads.map(|reads| &reads.log);
    let shown = log.and_then(|log| Some(!log.lines()?.is_empty() || log.newer_hidden()));
    if shown == Some(true) {
        keys.push(viewport(pane));
    }
    keys
}

fn chip_key(levels: Levels) -> String {
    format!("status-log-levels-{}", levels.label())
}

/// What the list holds at index `at`: a line by its place in the held
/// lines, or one of the notes at its ends.
#[derive(Clone, Copy)]
enum Item {
    OlderNotKept,
    Line(usize),
    NewerHidden,
}

/// The log's rows: the held lines, with a note above them once older lines
/// were let go and one below once newer lines are hidden.
#[derive(Clone, Copy)]
struct Rows {
    older_not_kept: bool,
    lines: usize,
    newer_hidden: bool,
}

impl Rows {
    fn count(self) -> usize {
        usize::from(self.older_not_kept) + self.lines + usize::from(self.newer_hidden)
    }

    fn item(self, at: usize) -> Item {
        let top = usize::from(self.older_not_kept);
        if at < top {
            Item::OlderNotKept
        } else if at - top < self.lines {
            Item::Line(at - top)
        } else {
            Item::NewerHidden
        }
    }
}

/// The log section, from the window's reads of the open module.
pub(super) fn draw(
    s: &InWindow,
    pane: u64,
    reads: Option<&WindowReads<WindowId>>,
    narrow: bool,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let own = &s.window().panes.status_page;
    let notice = reads.and_then(|reads| reads.log_notice);
    let log = reads.map(|reads| &reads.log);
    let lines = log.and_then(|log| log.lines()).filter(|_| notice.is_none());
    let live = lines.is_some()
        && log.is_some_and(|log| !log.newer_hidden())
        && reads.is_some_and(|reads| reads.log_watch_failed.is_none());
    let filtered = own.log_levels != Levels::All || !own.log_filter.text.is_empty();
    let head = row()
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S8)
        .gap(S8)
        .center_y()
        .child(caption(says::LOG, p))
        .children(live.then(|| live_mark(p)));
    // A Subconscious that doesn't report the log, or a module removed,
    // leaves nothing to filter.
    let head = if notice.is_some() {
        head
    } else {
        head.child(chips(own.log_levels, window, p))
            .child(el().grow(1.))
            .child(filter(&own.log_filter, window, pane, narrow, p))
    };
    let section = col()
        .key(section_key("log", pane))
        .role("region")
        .label("Its log")
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .child(head);
    let body = match (notice, lines) {
        (Some(notice), _) => vec![note(notice.line(), p)],
        (None, None) => {
            let failed = reads.and_then(|reads| reads.log_failed.as_deref());
            vec![note(failed.unwrap_or(READING), p)]
        }
        (None, Some(held)) if held.is_empty() && !log.is_some_and(|log| log.newer_hidden()) => {
            vec![note(says::empty_log(filtered), p)]
        }
        (None, Some(held)) => {
            let log = log.expect("lines come from a log");
            let rows = Rows {
                older_not_kept: log.older_not_kept(),
                lines: held.len(),
                newer_hidden: log.newer_hidden(),
            };
            let version = (
                log.session().map(|session| session.generation),
                log.first_place(),
                rows.older_not_kept,
                rows.newer_hidden,
            );
            vec![list(s, pane, rows, log.first_place(), version)]
        }
    };
    // A failed read keeps the lines already held and says why beside them.
    let failures = reads
        .filter(|_| notice.is_none() && lines.is_some())
        .into_iter()
        .flat_map(|reads| {
            [
                reads.log_failed.as_deref(),
                reads.log_watch_failed.as_deref(),
            ]
        })
        .flatten()
        .map(|why| note(why, p));
    section.child(
        col()
            .w_full()
            .min_w(0.)
            .grow(1.)
            .min_h(0.)
            .px(S16)
            .children(body)
            .children(failures),
    )
}

/// The mark that new lines are added as they come.
fn live_mark(p: &Palette) -> El {
    row()
        .gap(5.)
        .center_y()
        .child(el().size(6., 6.).radius(3.).fill(p.ok))
        .child(words(says::LIVE, 11., MEDIUM, p.ok))
}

/// The level chips. One is picked; picking another sends the log's reads
/// again with its levels.
fn chips(picked: Levels, window: WindowId, p: &Palette) -> El {
    row()
        .role("radiogroup")
        .label("Which lines to show")
        .gap(S4)
        .children(Levels::EVERY.into_iter().map(|levels| {
            let on = levels == picked;
            let chip = row()
                .key(chip_key(levels))
                .role("radio")
                .label(levels.label())
                .checked(on)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .h(22.)
                .px(S8)
                .center_y()
                .radius(6.)
                .child(
                    words(
                        levels.label(),
                        11.5,
                        REGULAR,
                        if on { p.sheet } else { p.ink_2 },
                    )
                    .a11y_hidden(),
                );
            let chip = if on {
                chip.fill(p.ink)
            } else {
                chip.border(1., p.rule_2).border_layout().hover(p.sheet_2)
            };
            pressable(chip, move |s: &mut App, _| {
                if let Some(state) = s.windows.live_mut(window)
                    && Shown::peek(&state.panes.status_page).log_levels != levels
                {
                    state.panes.status_page.log_levels = levels;
                }
            })
        }))
}

/// The log filter's key.
fn filter_key(pane: u64) -> String {
    format!("status-log-filter-{pane}")
}

/// The field for words to look for in the log. Esc empties it, or, empty,
/// closes the details.
fn filter(held: &TextEdit, window: WindowId, pane: u64, narrow: bool, p: &Palette) -> El {
    let field = text_input(held, TextStyle::new(11.5, REGULAR))
        .key(filter_key(pane))
        .label(says::FILTER)
        .single_line()
        .placeholder(says::FILTER, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .no_focus_ring()
        .on_edit(move |s: &mut App| &mut s.windows.get_mut(window).panes.status_page.log_filter)
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key != Key::Escape || ev.mods != Mods::default() {
                return false;
            }
            let typed = s.windows.find(window).is_some_and(|state| {
                !Shown::peek(&state.panes.status_page)
                    .log_filter
                    .text
                    .is_empty()
            });
            if typed {
                s.windows.get_mut(window).panes.status_page.log_filter = TextEdit::new("");
                // The emptied field keeps the keyboard, for the next Esc.
                crate::ui::focus(tx, filter_key(pane));
            } else {
                close_details(s, window, pane, tx);
            }
            true
        });
    row()
        .w(if narrow { 110. } else { 120. })
        .h(22.)
        .px(7.)
        .gap(5.)
        .center_y()
        .radius(6.)
        .fill(p.sheet_2)
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(icon(&icons::SEARCH, 11., p.ink_3).a11y_hidden())
        .child(field)
}

/// The held lines in a list that keeps to its bottom while new lines come,
/// building only the lines near sight. Each line is keyed by its place
/// number, which it keeps while lines come and go at either end, so the
/// lines under the reader stay put. Reaching the top asks for older lines;
/// reaching the bottom while newer lines are hidden starts the log over
/// from the newest.
fn list(
    s: &InWindow,
    pane: u64,
    rows: Rows,
    first_place: i64,
    version: (Option<u64>, i64, bool, bool),
) -> El {
    let window = s.id();
    let key = viewport(pane);
    let count = rows.count();
    let wants_older = rows.lines > 0 && !rows.older_not_kept;
    let lines = col()
        .key(format!("status-log-rows-{pane}"))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            LINE,
            move |_: &App, at| match rows.item(at) {
                Item::OlderNotKept => format!("status-log-older-{pane}").into(),
                Item::NewerHidden => format!("status-log-newer-{pane}").into(),
                Item::Line(index) => {
                    format!("status-log-line-{pane}-{}", first_place + index as i64).into()
                }
            },
            move |s: &App, at| build(s, window, rows.item(at)),
        )
        .virtual_rows_version(version)
        .virtual_rows_append_only()
        .virtual_overscan(1., 0.5)
        .on_visible_rows(move |s: &mut App, visible| {
            if wants_older && visible.start == 0 {
                ask(s, window, LogScroll::Older);
            }
            false
        });
    let newer_hidden = rows.newer_hidden;
    let viewport = col()
        .key(key.clone())
        .role("list")
        .label("Its log")
        .w_full()
        .min_w(0.)
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::stick_bottom())
        .on_at_bottom_if(move |s: &mut App, at| {
            if at && newer_hidden {
                ask(s, window, LogScroll::Newest);
            }
            false
        })
        .child(col().w_full().min_w(0.).pb(S10).child(lines));
    scrolled_by_keys(viewport, key, LINE)
}

/// Records a scroll to one of the log's ends for the window's next poll,
/// which passes it on to the reads.
fn ask(s: &mut App, window: WindowId, scroll: LogScroll) {
    let Some(state) = s.windows.live_mut(window) else {
        return;
    };
    let own = Shown::quiet(&mut state.panes.status_page);
    if own.details.is_some() && own.log_scroll != Some(scroll) {
        own.log_scroll = Some(scroll);
        s.wake_for_poll();
    }
}

fn build(s: &App, window: WindowId, item: Item) -> El {
    let p = &s.palette;
    let edge = |said: &str| {
        text(said.to_owned())
            .font(TextStyle::new(11., REGULAR).lh(LINE))
            .color(p.ink_3)
            .w_full()
            .py(S4)
    };
    match item {
        Item::OlderNotKept => edge(says::OLDER_NOT_KEPT),
        Item::NewerHidden => edge(says::NEWER_HIDDEN),
        Item::Line(index) => {
            let line = s
                .data
                .status_page
                .window(&window)
                .and_then(|reads| reads.log.lines()?.get(index));
            match line {
                Some(line) => draw_line(line, s.zone(), p),
                None => el(),
            }
        }
    }
}

fn draw_line(
    line: &alfonso_core::status_page::log_buffer::LogLine,
    zone: alfonso_core::clock::Zone,
    p: &Palette,
) -> El {
    let mono = |size: f32, weight: f32| TextStyle::new(size, weight).lh(LINE).mono();
    let tone = says::level_tone(line.level.as_deref());
    let mut said = line.text.clone();
    let mut spans = Vec::new();
    if line.cut {
        let start = said.len();
        said.push_str(says::CUT);
        spans.push(Span::new(start, said.len()).color(p.ink_3));
    }
    let mut shown = row()
        .w_full()
        .min_w(0.)
        .px(S6)
        .gap(S8)
        .radius(4.)
        .child(
            text(says::line_time(line.at_ms, zone))
                .font(mono(11., REGULAR))
                .color(p.ink_3)
                .nowrap(),
        )
        .child(
            text(says::level_word(line.level.as_deref()))
                .font(mono(11., SEMIBOLD))
                .color(level_ink(tone, p))
                .nowrap()
                .w(38.),
        )
        .child(
            rich(said, spans)
                .font(mono(11., REGULAR))
                .color(p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap()
                .wrap_anywhere(),
        );
    if let Some(fill) = wash(tone, p) {
        shown = shown.fill(fill);
    }
    shown
}

fn level_ink(tone: Tone, p: &Palette) -> Color {
    match tone {
        Tone::Quiet | Tone::Faint => p.ink_3,
        Tone::Warn => p.page_warning,
        Tone::Danger => p.danger,
    }
}
