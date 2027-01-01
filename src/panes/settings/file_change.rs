//! A change someone made in a module's settings file outside this app, as
//! Settings shows it: the note on the module's page with its Review…, the
//! line under each setting the change touches, and the review dialog with
//! Undo the changes and Approve. The words and what each press authorizes
//! are core's (`alfonso_core::panes::settings::file_change`); the reads and
//! writes are the source's (`source::settings_waiting`).

use std::collections::BTreeSet;

use alfonso_core::panes::computer_check;
use alfonso_core::panes::settings::file_change::{self as rules, Act, Group, Reason, ReviewView};
use alfonso_core::panes::settings::{Page, module_row, module_title, words as settings_words};
use alfonso_core::wire::settings::DraftKey;
use rune::{Color, Cursor, El, HasPopup, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

use super::{fields, line};
use crate::dialog::{
    BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint, Weight, foot_action, frame_text,
    head_tile, line_width,
};
use crate::icons;
use crate::palette::Palette;
use crate::panes::ask_dialog::approval_view::spoken;
use crate::shown::Shown;
use crate::source::settings_waiting;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{self, BORDER_LINE, PLAN_INSET, RADIUS_CARD, S2, S4, S6, S8, S10, S12, S16};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon};

mod programs;
mod writers;
pub(crate) use programs::{ProgramSight, frame_drawn, review_read, viewport};

/// The dialog's Approve button.
pub(crate) const APPROVE: &str = "settings-change-approve";
/// The dialog's Undo the changes button.
pub(crate) const UNDO: &str = "settings-change-undo";
/// The dialog's Review again button.
pub(crate) const REVIEW_AGAIN: &str = "settings-change-review-again";
/// The note's Review… button on a module's page.
pub(crate) const REVIEW: &str = "settings-change-review";
/// The note about a project's waiting settings file.
pub(crate) const PROJECT_NOTE: &str = "settings-project-change";
pub(crate) const PROJECT_REVIEW: &str = "settings-project-change-review";
/// The line in the foot while Approve waits for the computer's check.
pub(crate) const WAITING: &str = "settings-change-waiting";
/// The line over a list that grew while it was open.
pub(crate) const CAME_IN: &str = "settings-change-came-in";
/// The dialog's width.
const WIDTH: f32 = 640.;
/// What the head keeps beside its title: the mark, the close button and the
/// room around them.
const BESIDE_TITLE: f32 = 110.;
/// The creature beside the title, as large as the mark it stands in for.
const CREATURE: f32 = 32.;
/// The room at each side of the body.
const GUTTER: f32 = 18.;

/// Approve's keys: Command and Return on macOS, Control and Enter elsewhere.
const APPROVE_KEYS: &[&str] = if cfg!(target_os = "macos") {
    &["\u{2318}", "Return"]
} else {
    &["Ctrl", "Enter"]
};

/// Opens the review over the window, on the change as it was last read.
pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    show(s, None, tx);
}

/// [`open`], from the button `opener`, which has the keyboard again once the
/// review closes.
pub(crate) fn open_from(s: &mut App, opener: String, tx: &mut Tx) {
    show(s, Some(opener), tx);
}

/// The button window `which`'s review was opened from.
pub(crate) fn opener(s: &App, which: impl Which) -> Option<String> {
    s.windows.get(which).panes.settings.change_opener.clone()
}

fn show(s: &mut App, opener: Option<String>, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).dialog.is_some()
        || s.data.settings_waiting.waiting.capture_open()
        || s.forward_to_holder(&crate::dialog::one_holder::Held::SettingsChange, tx)
    {
        return;
    }
    if let Some(rules::Decision::Card(id)) = settings_waiting::decision(s)
        && !s
            .data
            .settings_waiting
            .waiting
            .change()
            .is_some_and(rules::Change::reviews_programs)
    {
        let id = id.to_owned();
        settings_waiting::recheck(s);
        crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
        return;
    }
    let has_service = settings_waiting::wanted(s);
    Shown::apply(&mut s.data.settings_waiting, |inbox| {
        inbox.waiting.open_review();
        // A command may have finished since the list was read. The service
        // adds its note to the existing plan without notifying the watch.
        if has_service && inbox.waiting.change().is_some() && !inbox.waiting.reading() {
            inbox.waiting.recheck();
        }
        true
    });
    show_dialog(s, opener, tx);
}

fn show_dialog(s: &mut App, opener: Option<String>, tx: &mut Tx) {
    let own = &mut s.windows.get_mut(tx.window_key()).panes.settings;
    own.change_opener = opener;
    own.whole_reasons.clear();
    own.shown_program_values.clear();
    own.program_review = ProgramSight::default();
    s.open_dialog(tx.window_key(), Dialog::SettingsChange);
    crate::ui::focus(tx, crate::dialog::SURFACE);
    tx.instant();
    s.wake_for_poll();
}

pub(super) fn project_review_button(p: &Palette, key: &'static str) -> El {
    fields::activate(
        fields::action(rules::BANNER_REVIEW, p).has_popup(HasPopup::Dialog),
        key,
        move |s: &mut App, tx| {
            if tx.key_repeat() || s.windows.get(tx.window_key()).dialog.is_some() {
                return;
            }
            let mut opened = false;
            Shown::apply(&mut s.data.settings_waiting, |inbox| {
                opened = inbox.waiting.open_capture();
                opened
            });
            if opened {
                settings_waiting::capture(s, tx);
                show_dialog(s, Some(key.into()), tx);
            }
        },
    )
}

/// Opens Settings on the first module the waiting change touches, with the
/// review over it, as the title bar's Approvals list's row does.
pub(crate) fn open_in_settings(s: &mut App, tx: &mut Tx) {
    let waiting = &s.data.settings_waiting.waiting;
    let page = if waiting
        .change()
        .is_some_and(rules::Change::reviews_programs)
    {
        Page::Approval
    } else if let Some(module) = s
        .data
        .settings_waiting
        .waiting
        .modules_in_order()
        .into_iter()
        .next()
    {
        Page::Module(module)
    } else {
        return;
    };
    super::open(s, page, tx);
    open(s, tx);
}

/// The dialog was closed: by Esc, its close button or a press outside.
/// A write already sent goes on.
pub(crate) fn leave(s: &mut App) {
    Shown::apply(&mut s.data.settings_waiting, |inbox| {
        inbox.waiting.close_review()
    });
}

fn press(act: Act, control: &'static str) -> impl Fn(&mut App, &mut Tx) + Clone + 'static {
    move |s: &mut App, tx: &mut Tx| settings_waiting::press(s, act, control, tx)
}

fn review_again(s: &mut App, tx: &mut Tx) {
    let mut changed = false;
    Shown::apply(&mut s.data.settings_waiting, |inbox| {
        changed = inbox.waiting.review_again();
        changed
    });
    if changed {
        if !settings_waiting::capture(s, tx) {
            settings_waiting::recheck(s);
        }
        crate::ui::focus(tx, crate::dialog::SURFACE);
        tx.scroll_to_instant("dialog-content", 0., 0.);
        tx.instant();
    }
}

/// Command and Return (Control and Enter elsewhere) is Approve from
/// anywhere in the dialog; Return is Review again while the review offers
/// it.
pub(crate) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(
        s.windows.get(tx.window_key()).dialog.as_ref(),
        Some(Dialog::SettingsChange)
    ) {
        return false;
    }
    if ev.mods == Mods::default()
        && s.data.settings_waiting.waiting.applies_programs()
        && programs::scroll(&ev.key, tx)
    {
        tx.live_only();
        return true;
    }
    if ev.key != Key::Enter || ev.mods.alt || ev.mods.shift {
        return false;
    }
    if ev.mods.cmd {
        if !tx.key_repeat() {
            settings_waiting::press(s, Act::Approve, APPROVE, tx);
        }
        return true;
    }
    // While the review offers only Review again, Return is that, wherever
    // the keyboard is in the dialog: the button that had it may have gone
    // with the refused write. The close button keeps its own Return.
    if ev.mods == Mods::default()
        && tx.focused() != Some(crate::dialog::CLOSE_BUTTON)
        && view(s).is_some_and(|view| view.review_again)
    {
        if !tx.key_repeat() {
            review_again(s, tx);
        }
        return true;
    }
    false
}

fn view(s: &App) -> Option<ReviewView> {
    let mut review = s.data.settings_waiting.waiting.review(
        &s.data.settings,
        &s.data.module_names,
        &|project| super::project_name(s, project),
    )?;
    if review.program_review && settings_waiting::program_card_busy(s) {
        for button in [&mut review.approve, &mut review.undo]
            .into_iter()
            .flatten()
        {
            button.operation = None;
        }
    }
    Some(review)
}

fn words(value: impl Into<String>, size: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, REGULAR).lh(size * crate::panes::LINE_HEIGHT))
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

pub(crate) fn draw(s: &InWindow, width_for: impl FnOnce(f32) -> f32) -> Frame {
    let p = &s.palette;
    let view = view(s);
    let title = view
        .as_ref()
        .map_or(rules::ROW_KIND, |view| view.title.as_str())
        .to_owned();
    let title_width = rune::text::measure(&title, &[], scale::TITLE, None).0;
    let mut head = Head::new(s, title.as_str())
        .wrap_title()
        .title_on_two_lines(title_width > WIDTH - BESIDE_TITLE);
    let creature = view
        .as_ref()
        .and_then(|view| s.model.agent(view.agent.as_deref()?));
    head.tile = Some(match creature {
        Some(agent) => crate::ui::avatar(s, agent, CREATURE).a11y_hidden(),
        None => head_tile(
            crate::icons::module_icon(Some("file-pen-line")),
            p.ask_wash,
            p.ask_ink,
        ),
    });
    head.subtitle = view.as_ref().and_then(|view| view.about).map(str::to_owned);
    head.fill = Some(p.raised);
    let Some(view) = view else {
        // The review just closed; the window's poll closes the dialog.
        let mut foot = Foot::new([]);
        foot.fill = Some(p.raised);
        return frame(p, &title, head, el(), foot);
    };
    let group_width = width_for(WIDTH) - 2. * GUTTER;
    let body = col()
        .key("settings-change-body")
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pt(S16)
        .pb(S16)
        .gap(S16)
        .children(view.no_card.map(|sentence| {
            text(sentence)
                .font(scale::PROGRAM_NOTE)
                .color(p.ink_3)
                .min_w(0.)
                .wrap_anywhere()
                .key("settings-change-no-card")
        }))
        .children(
            view.reasons
                .iter()
                .enumerate()
                .map(|(at, reason)| self::reason(s, at, reason)),
        )
        .children(
            view.came_in
                .as_deref()
                .map(|line| super::approval_review::marked(CAME_IN, line, p.ask_ink, p.ink)),
        )
        .children(
            view.notice
                .as_deref()
                .map(|notice| words(notice, 12.5, p.ink_3).key("settings-change-notice")),
        )
        .children(
            view.program_writers
                .as_ref()
                .map(|notes| writers::draw(s, notes).0),
        )
        .children((!view.program_blocks.is_empty()).then(|| programs::blocks(s, &view)))
        .children(
            view.groups
                .iter()
                .map(|group| group_card(s, group, group_width)),
        )
        .children((!view.waiting_parts.is_empty()).then(|| {
            // Parts whose settings wait because they don't run stand below
            // the approvable cards, outside them, so they never read as
            // changes this review's Approve covers.
            col()
                .key("settings-change-waiting-parts")
                .w_full()
                .min_w(0.)
                .gap(S4)
                .children(view.waiting_parts.iter().enumerate().map(|(at, line)| {
                    text(line.clone())
                        .font(scale::TEXT)
                        .color(p.ink_3)
                        .key(format!("settings-change-waiting-part-{at}"))
                        .min_w(0.)
                        .wrap_anywhere()
                }))
        }))
        .children(view.untold.map(|why| words(why, 12., p.ink_3)))
        .children(view.failures.iter().map(|why| failure(why, p)))
        .children(view.read_to_end.then(|| programs::end(s, view.list)));
    let scroll_hint = programs::needs_scroll(s, view.list);
    let foot = foot(s, &view, scroll_hint);
    frame(p, &title, head, body, foot)
}

/// Why a Fonso made its changes, cut after a few lines until the person asks
/// for the whole of it.
fn reason(s: &InWindow, at: usize, reason: &Reason) -> El {
    let p = &s.palette;
    let whole = s.window().panes.settings.whole_reasons.contains(&at);
    let window = s.window().placed.map_or(WIDTH, |[_, _, width, _]| width);
    let room = WIDTH.min(window - 2. * crate::dialog::MARGIN) - 2. * (GUTTER + S12);
    let height = rune::text::measure_with(
        &reason.words,
        &[],
        scale::BODY,
        Some(room.max(1.)),
        rune::text::RichLayoutOptions::new().wrap_anywhere(),
    )
    .1;
    let line = scale::BODY.line_height;
    let cut = !whole && height > (rules::REASON_LINES as f32 + 0.5) * line;
    let said = text(reason.words.clone())
        .font(scale::BODY)
        .color(p.ink)
        .min_w(0.)
        .wrap_anywhere();
    col()
        .key(format!("settings-change-reason-{at}"))
        .role("group")
        .label(reason.heading.clone())
        .w_full()
        .min_w(0.)
        .gap(S4)
        .padding(S12)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .child(
            text(reason.heading.clone())
                .font(scale::ACTION_LABEL)
                .color(p.ink_2)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(if cut {
            said.max_lines(rules::REASON_LINES)
        } else {
            said
        })
        .children(cut.then(|| {
            fields::activate(
                row()
                    .self_start()
                    .role("button")
                    .label(rules::SHOW_ALL)
                    .focusable(true)
                    .tab_index(BODY_TAB)
                    .cursor(Cursor::Pointer)
                    .child(
                        text(rules::SHOW_ALL)
                            .font(scale::ACTION_LABEL)
                            .color(p.ink)
                            .selectable(false),
                    ),
                format!("settings-change-reason-{at}-all"),
                move |s: &mut App, tx| {
                    let window = tx.window_key();
                    let own = &mut s.windows.get_mut(window).panes.settings;
                    own.whole_reasons.insert(at);
                    // The button goes with the press.
                    crate::ui::focus(tx, crate::dialog::SURFACE);
                },
            )
        }))
}

fn frame(p: &Palette, title: &str, head: Head, body: El, foot: Foot) -> Frame {
    Frame {
        width: WIDTH,
        label: title.to_owned(),
        ground: Ground::Flat(p.paper),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// A line saying why a write did nothing, in the danger colour.
fn failure(why: &str, p: &Palette) -> El {
    row()
        .key("settings-change-failed")
        .w_full()
        .min_w(0.)
        .gap(S6)
        .items_start()
        .child(
            row()
                .pt(1.)
                .child(icon(&icons::CIRCLE_ALERT, 14., p.danger).a11y_hidden()),
        )
        .child(words(why, 12.5, p.danger).label(why).grow(1.).shrink())
}

/// One module's changes: its mark, name and file over a card of rows. An
/// approval card's settings plan draws its changes the same way.
pub(crate) fn group_card(s: &App, group: &Group, width: f32) -> El {
    changes_card(s, group, !group.file_lines.is_empty(), None, width)
}

/// [`group_card`] on a card the person approves right there: every path
/// shows whole, however long.
pub(crate) fn plan_card(s: &App, group: &Group, width: f32) -> El {
    changes_card(s, group, true, None, width)
}

/// [`plan_card`] on a card that may say its changes in words: such a row
/// shows the words, and `behind` them, once pressed, what the settings file
/// holds, which is what the person approves.
pub(crate) fn worded_card(s: &App, group: &Group, behind: Behind<'_>, width: f32) -> El {
    changes_card(s, group, true, Some(behind), width)
}

/// What a row in words shows when it is pressed.
#[derive(Clone, Copy)]
pub(crate) struct Behind<'a> {
    /// The rows that show it, by their change's place in the plan.
    pub(crate) open: &'a BTreeSet<usize>,
    pub(crate) tab: i32,
    /// Shows or hides it for the change at a place.
    pub(crate) toggle: fn(&mut App, usize, &mut Tx),
}

/// The key of the row in words of the change at `at`.
pub(crate) fn exact_key(at: usize) -> String {
    format!("settings-change-exact-{at}")
}

/// A change's value before and after, `code` where one keeps the file's own
/// spelling.
fn old_and_new(p: &Palette, old: &str, new: &str, code: [bool; 2], width: f32) -> El {
    let old_style = if code[0] { scale::CODE } else { scale::BODY };
    let new_style = if code[1] {
        scale::SETTING_CHANGE_CODE_AFTER
    } else {
        scale::ANSWER
    };
    let box_width = (width - scale::TOOL_MARK - 2. * S8) / 2.;
    let value_width = box_width - 2. * (S12 + BORDER_LINE);
    // Measure the same wrap and line height the value uses to draw. The
    // dialog supplies the width up front, so no frame has to guess from
    // the height of the last layout.
    let needs_more = |value, style: TextStyle| {
        rune::text::measure_with(
            value,
            &[],
            style,
            Some(value_width),
            rune::text::RichLayoutOptions::new().wrap_anywhere(),
        )
        .1 > 2.5 * style.line_height
    };
    let stacked = box_width < scale::SETTING_CHANGE_MIN_BOX
        || needs_more(old, old_style)
        || needs_more(new, new_style);
    let arrow = icon(&icons::ARROW_RIGHT, scale::TOOL_MARK, p.ink_3).a11y_hidden();
    let (boxes, arrow) = if stacked {
        (
            col().gap(S4),
            arrow.self_center().rotate(std::f32::consts::FRAC_PI_2),
        )
    } else {
        (row().gap(S8).items_stretch(), arrow.self_center())
    };
    let value_box = |after, value: &str, style| {
        let (key, label, fill, label_ink, ink) = if after {
            (
                "settings-change-after",
                rules::AFTER,
                p.ask_wash_quiet,
                p.ask_ink,
                p.ink,
            )
        } else {
            (
                "settings-change-before",
                rules::BEFORE,
                p.sheet_2,
                p.page_note,
                p.ink_2,
            )
        };
        let card = col().key(key).min_w(0.).radius(RADIUS_CARD).fill(fill);
        let card = if stacked {
            card.w_full()
        } else {
            card.w(box_width)
        };
        // Keep both text edges aligned. The quiet box uses padding where
        // the attention box has its border.
        let card = if after {
            card.px(S12)
                .py(S8)
                .border(BORDER_LINE, p.ask_rule)
                .border_layout()
        } else {
            card.px(S12 + BORDER_LINE).py(S8 + BORDER_LINE)
        };
        card.child(
            text(label)
                .font(scale::FILE_OPEN_LABEL)
                .color(label_ink)
                .min_w(0.)
                .wrap_anywhere()
                .a11y_hidden(),
        )
        .child(
            text(value.to_owned())
                .key("settings-change-value")
                .font(style)
                .color(ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
    };
    boxes
        .w_full()
        .min_w(0.)
        .child(value_box(false, old, old_style))
        .child(arrow)
        .child(value_box(true, new, new_style))
}

/// A setting's place in the settings file.
fn path_line(path: &str, ink: Color) -> El {
    text(path.to_owned())
        .font(TextStyle::new(11.5, REGULAR).lh(18.).mono())
        .color(ink)
        .min_w(0.)
        .shrink()
}

/// The title of a change that shows its words, whose press shows what the
/// settings file holds under them.
fn worded_title(s: &App, title: &str, open: bool, at: usize, behind: Behind<'_>) -> El {
    let p = &s.palette;
    let toggle = behind.toggle;
    let face = row()
        .key(exact_key(at))
        .w_full()
        .min_w(0.)
        .min_h(24.)
        .gap(S8)
        .center_y()
        .role("button")
        .label(format!("{}: {title}", settings_words::show_exact(1)))
        .expanded(open)
        .focusable(true)
        .tab_index(behind.tab)
        .cursor(Cursor::Pointer)
        .child(
            text(title.to_owned())
                .font(scale::BODY)
                .color(p.ink)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap_anywhere(),
        )
        .child(
            icon(
                if open {
                    &icons::CHEVRON_UP
                } else {
                    &icons::CHEVRON_DOWN
                },
                14.,
                p.ink_3,
            )
            .a11y_hidden(),
        );
    crate::ui::pressable(face, move |s: &mut App, tx: &mut Tx| toggle(s, at, tx))
}

fn changes_card(s: &App, group: &Group, whole: bool, behind: Option<Behind<'_>>, width: f32) -> El {
    let p = &s.palette;
    let value_room = width - 2. * (BORDER_LINE + PLAN_INSET);
    // Changes in words are what the person came to read, so the module's name
    // over them steps back.
    let quiet = group.rows.iter().any(|change| change.worded.is_some());
    let rows = group.rows.iter().enumerate().map(|(at, change)| {
        let authors = change
            .writers
            .as_ref()
            .map(|writers| writers::draw(s, writers));
        let mut spoken = change.spoken.clone();
        if let Some((_, words)) = &authors {
            spoken.push_str(". ");
            spoken.push_str(words);
        }
        let worded = change.worded.as_ref().zip(behind);
        let held = || old_and_new(p, &change.old, &change.new, change.code, value_room);
        let (values, exact) = match worded {
            Some((words, behind)) => (
                old_and_new(p, &words.from, &words.to, [false; 2], value_room),
                behind.open.contains(&words.at).then(|| {
                    col()
                        .w_full()
                        .min_w(0.)
                        .pt(S4)
                        .child(path_line(&change.path, p.ink_3).wrap_anywhere())
                        .child(held())
                }),
            ),
            None => (held(), None),
        };
        // One setting can change for several projects, so the path alone
        // doesn't name a row.
        let item = col()
            .key(format!(
                "settings-change-row-{}-{at}-{}",
                group.module_id, change.path
            ))
            .role("group")
            .label(spoken)
            .w_full()
            .min_w(0.)
            .px(PLAN_INSET)
            .py(S10)
            .gap(S4)
            .child(match worded {
                Some((words, behind)) => {
                    spoken::line(&change.label);
                    spoken::fact(rules::BEFORE, &words.from);
                    spoken::fact(rules::AFTER, &words.to);
                    let open = behind.open.contains(&words.at);
                    worded_title(s, &change.label, open, words.at, behind)
                }
                None => row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .items_start()
                    .children(change.title().map(|title| {
                        spoken::line(title);
                        text(title.to_owned())
                            .font(scale::BODY)
                            .color(p.ink)
                            .min_w(0.)
                            .shrink()
                            .wrap_anywhere()
                    }))
                    .child({
                        // A setting without a title goes by its path, which
                        // then stands alone in the title's color.
                        let ink = change.title().map_or(p.ink, |_| p.ink_3);
                        spoken::line(&change.path);
                        let path = path_line(&change.path, ink);
                        if whole {
                            path.wrap_anywhere()
                        } else {
                            path.nowrap().truncate()
                        }
                    })
                    .children(change.by.as_ref().map(|by| {
                        spoken::line(by);
                        row().grow(1.).min_w(0.).shrink().justify_end().child(
                            frame_text(
                                by.clone(),
                                scale::TEXT.size,
                                scale::BODY.line_height,
                                REGULAR,
                                p.ink_3,
                            )
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                        )
                    })),
            })
            .child({
                if worded.is_none() {
                    spoken::fact(rules::BEFORE, &change.old);
                    spoken::fact(rules::AFTER, &change.new);
                }
                values
            })
            .children(change.loosens.then(|| {
                spoken::warning(rules::LOOSENS);
                row()
                    .min_w(0.)
                    .gap(S4)
                    .center_y()
                    .child(icon(&icons::TRIANGLE_ALERT, 13., p.ask_ink).a11y_hidden())
                    .child(
                        text(rules::LOOSENS)
                            .font(scale::ACTION_LABEL)
                            .color(p.ask_ink)
                            .min_w(0.)
                            .shrink()
                            .wrap_anywhere(),
                    )
            }))
            .children(change.tightens.then(|| {
                spoken::line(rules::TIGHTENS);
                text(rules::TIGHTENS)
                    .font(scale::TEXT)
                    .color(p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere()
            }))
            .children(match (&change.place, &change.takes_effect) {
                (Some(place), Some(when)) => {
                    let line = format!("{place} \u{b7} {when}");
                    spoken::line(&line);
                    Some(fields::applies_note(&line, p))
                }
                (None, Some(when)) => {
                    spoken::line(when);
                    Some(fields::applies_note(when, p))
                }
                (Some(place), None) => {
                    spoken::line(place);
                    Some(
                        text(place.clone())
                            .font(scale::TEXT)
                            .color(p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .wrap_anywhere(),
                    )
                }
                (None, None) => None,
            })
            .children(exact.inspect(|_| {
                spoken::line(&change.path);
                spoken::fact(rules::BEFORE, &change.old);
                spoken::fact(rules::AFTER, &change.new);
            }))
            .children(authors.map(|(lines, words)| {
                spoken::line(&words);
                lines
            }));
        if at == 0 {
            item
        } else {
            item.border_sides([1., 0., 0., 0.], p.rule).border_layout()
        }
    });
    col()
        .key(format!("settings-change-module-{}", group.module_id))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .gap(S8)
                .center_y()
                .child(
                    icon(
                        crate::icons::module_icon(group.icon.as_deref()),
                        14.,
                        if quiet { p.page_note } else { p.ink_2 },
                    )
                    .a11y_hidden(),
                )
                .child({
                    spoken::line(&group.name);
                    let name = if quiet {
                        text(group.name.clone())
                            .font(scale::PLAN_SAYS)
                            .color(p.page_note)
                            .nowrap()
                    } else {
                        frame_text(group.name.clone(), 13., 18., SEMIBOLD, p.ink)
                    }
                    .role("heading")
                    .min_w(0.)
                    .shrink();
                    if group.file_lines.is_empty() {
                        name.truncate()
                    } else {
                        name.wrap_anywhere()
                    }
                })
                .children(
                    (group.file_lines.is_empty() || !group.files.is_empty()).then(|| {
                        spoken::line(&group.files);
                        frame_text(group.files.clone(), 12., 16., REGULAR, p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    }),
                ),
        )
        .children(group.file_lines.iter().enumerate().map(|(at, file)| {
            spoken::line(file);
            words(file, scale::TEXT.size, p.ink_3)
                .key(format!("settings-change-file-{}-{at}", group.module_id))
        }))
        .children(
            (group.file_lines.is_empty() || !group.rows.is_empty()).then(|| {
                col()
                    .w_full()
                    .min_w(0.)
                    .fill(p.raised)
                    .radius(10.)
                    .border(BORDER_LINE, p.rule)
                    .border_layout()
                    .children(rows)
            }),
        )
}

/// The mark beside a foot's button whose press runs this computer's own
/// check of the person. The button's spoken label says it
/// ([`with_check`]), so the mark itself is silent.
pub(super) fn verify_mark(p: &Palette) -> FootAction {
    const GLYPH: f32 = 13.;
    let words = computer_check::badge();
    let glyph = computer_check::badge_has_fingerprint();
    let width = rune::text::measure(words, &[], scale::TEXT, None).0.ceil()
        + if glyph { GLYPH + S4 } else { 0. };
    FootAction::fixed(
        row()
            .w(width)
            .gap(S4)
            .center_y()
            .a11y_hidden()
            .children(glyph.then(|| icon(crate::dialog::presence::fingerprint(), GLYPH, p.ink_3)))
            .child(text(words).font(scale::TEXT).color(p.ink_3).nowrap()),
        width,
    )
}

/// The spoken label of the button `label` that [`verify_mark`] stands beside.
pub(super) fn with_check(label: &str) -> String {
    format!(
        "{label}, {}",
        computer_check::badge_spoken(computer_check::badge())
    )
}

fn foot(s: &App, view: &ReviewView, scroll_hint: bool) -> Foot {
    const RETURN: &[&str] = &["Return"];
    let p = &s.palette;
    let hints: Vec<Hint> = if view.review_again {
        vec![(RETURN, rules::REVIEW_AGAIN)]
    } else if view
        .approve
        .as_ref()
        .is_some_and(|approve| approve.operation.is_some())
    {
        vec![(APPROVE_KEYS, rules::APPROVE)]
    } else {
        Vec::new()
    };
    let mut foot = Foot::new(hints);
    foot.fill = Some(p.raised);
    foot.under = view.told.clone();
    if view.program_review {
        foot.escape_action("Close");
        if view.read_to_end && scroll_hint {
            foot.hide_escape_hint();
            foot.note = Some(rules::program_review::READ_TO_END.into());
            foot.note_wraps = true;
        }
        if let Some(note) = view.undo_note {
            foot.under = Some(
                view.told
                    .as_ref()
                    .map_or_else(|| note.to_owned(), |told| format!("{note}\n{told}")),
            );
        }
        if view.undo.is_none() {
            foot.hide_escape_hint();
            foot.actions.push(button(
                s,
                "settings-program-close",
                "Close",
                Weight::Plain,
                true,
                |s, tx| {
                    s.close_dialog(tx.window_key());
                },
            ));
        }
    }
    if cfg!(target_os = "linux")
        && (view.waiting.is_some()
            || view
                .approve
                .as_ref()
                .is_some_and(|approve| approve.operation.is_some()))
    {
        foot.over = Some(super::approval_review::checking_line(
            s,
            WAITING,
            view.waiting.is_some(),
        ));
    } else if let Some(waiting) = view.waiting {
        let width = (line_width(waiting, 12., 16., REGULAR) + 20.).min(240.);
        foot.actions.push(FootAction::fixed(
            row()
                .key(WAITING)
                .w(width)
                .min_w(0.)
                .gap(S6)
                .center_y()
                .label(waiting)
                .child(icon(&icons::LOADER_CIRCLE, 14., p.ink_3).a11y_hidden())
                .child(
                    frame_text(waiting, 12., 16., REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
            width,
        ));
    }
    if view.review_again {
        foot.actions.push(
            foot_action(s, REVIEW_AGAIN, rules::REVIEW_AGAIN, Weight::Primary).bind(|control| {
                crate::ui::pressable(
                    control.cursor(Cursor::Pointer).tab_index(BODY_TAB),
                    review_again,
                )
            }),
        );
    }
    if let Some(undo) = &view.undo {
        let button = button(
            s,
            UNDO,
            undo.label,
            Weight::Plain,
            undo.operation.is_some(),
            press(Act::Undo, UNDO),
        );
        foot.actions.push(for_list(button, view, "review-undo"));
    }
    if let Some(approve) = &view.approve {
        let enabled = approve.operation.is_some();
        let weight = if enabled {
            Weight::Primary
        } else {
            Weight::Preparing
        };
        if enabled {
            foot.actions.push(verify_mark(p));
        }
        let button = button(
            s,
            APPROVE,
            approve.label,
            weight,
            enabled,
            press(Act::Approve, APPROVE),
        )
        .bind(|control| {
            control.label(with_check(
                view.approve_name.as_deref().unwrap_or(approve.label),
            ))
        });
        foot.actions.push(for_list(button, view, "review-approve"));
    }
    foot
}

/// `button` for the list that shows now. When the list changes, a pointer
/// that went down on the last list's button lets go over another button, so
/// that press does nothing: only one begun on this list answers it.
fn for_list(button: FootAction, view: &ReviewView, holder: &'static str) -> FootAction {
    button
        .for_review(view.list, 0, None, None, true)
        .bind(|held| row().key(holder).child(held))
}

/// A foot button, which takes no press while it can't act.
fn button(
    s: &App,
    key: &'static str,
    label: &'static str,
    weight: Weight,
    enabled: bool,
    action: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> FootAction {
    foot_action(s, key, label, weight).bind(|control| {
        let control = control
            .focusable(enabled)
            .disabled(!enabled)
            .tab_index(BODY_TAB)
            .opacity(if enabled || weight != Weight::Plain {
                1.
            } else {
                0.5
            });
        if enabled {
            crate::ui::pressable(control.cursor(Cursor::Pointer), action)
        } else {
            control
        }
    })
}

/// The note over a module's page while a change to its settings file waits.
pub(super) fn banner(s: &App, module: &str) -> Option<El> {
    let state = &s.data.settings;
    let name = module_row(state, module).map_or_else(
        || module.to_owned(),
        |row| module_title(row, &s.data.module_names),
    );
    let banner = s.data.settings_waiting.waiting.banner(module, &name)?;
    Some(
        waits(
            "settings-change-banner",
            banner.title,
            &banner.body,
            &s.palette,
        )
        .child(fields::activate(
            fields::button(banner.review, false, &s.palette).label(banner.review),
            REVIEW,
            |s: &mut App, tx| open_from(s, REVIEW.to_owned(), tx),
        )),
    )
}

/// The note over a module's page while the settings file of a project holds a
/// change nobody approved. Only a service that names the file can review it.
pub(super) fn project_banner(s: &App, key: &DraftKey) -> Option<El> {
    let name_of = |project: &str| super::project_name(s, project);
    let files = s.data.settings_waiting.waiting.project_files();
    let note = rules::project_note(
        &s.data.settings,
        files,
        &key.module_id,
        &key.level,
        &name_of,
    )?;
    Some(
        waits(PROJECT_NOTE, &note.title, note.body, &s.palette).children(
            note.review
                .then(|| project_review_button(&s.palette, PROJECT_REVIEW)),
        ),
    )
}

/// The frame of a note about a change that waits, without a button.
fn waits(key: &'static str, title: &str, body: &str, p: &Palette) -> El {
    row()
        .key(key)
        .role("group")
        .label(title)
        .w_full()
        .min_w(0.)
        .gap(S10)
        .padding(S12)
        .items_start()
        .radius(10.)
        .fill(p.ask_wash)
        .border(1., p.ask_rule)
        .border_layout()
        .child(
            row().pt(1.).child(
                icon(
                    crate::icons::module_icon(Some("triangle-alert")),
                    15.,
                    p.ask_ink,
                )
                .a11y_hidden(),
            ),
        )
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(line(title, 13., MEDIUM, p.ink).min_w(0.).wrap_anywhere())
                .child(line(body, 12., REGULAR, p.ink_2).min_w(0.).wrap_anywhere()),
        )
}

/// The line under a setting the waiting change touches, saying what its
/// file holds now.
pub(super) fn mark(words: &str, p: &Palette) -> El {
    row()
        .min_w(0.)
        .gap(S4)
        .pt(S2)
        .center_y()
        .child(
            icon(
                crate::icons::module_icon(Some("file-pen-line")),
                12.,
                p.ask_ink,
            )
            .a11y_hidden(),
        )
        .child(
            line(words, 12., REGULAR, p.ask_ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}
