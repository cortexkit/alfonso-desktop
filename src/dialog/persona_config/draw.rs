//! The configuration page: a head naming the Alfonso and its persona; the strip
//! of tabs; the shown tab's panel, scrolled, of sections, each a heading over a
//! card of rows; and a foot with the keys, a note counting the changes or
//! saying why Save waits, Cancel and Save. After a read that failed, a line
//! between the strip and the panel says why, with Check again, on every tab and
//! also before any read answered. The head, the strip and the foot stand still
//! and the dialog keeps one height, whichever tab is shown.

use std::ops::Range;
use std::rc::Rc;

use alfonso_core::panes::details_dialog::Memory;
use alfonso_core::panes::persona_config::abilities;
use alfonso_core::panes::persona_config::workers::{self, WorkerRow};
use alfonso_core::panes::persona_config::{
    self as rules, Check, Context, DELIVERIES, Item, Mode, Row, Section, Tab, Tag, Tone,
};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, LiveRegion, Mods, ScrollSpec, Span, TextStyle, col, el,
    row, text,
};
use rune_kit::SegmentedControl;

use super::flows::Place;
use super::grant_batch::CHECK_AGAIN;
use super::{
    BACK, CANCEL, CHECK_READ, DEFAULTS, FAILED, Opened, SAVE, control_key, install, list_key,
    open_served_by, pick_delivery, toggle, toggle_open, toggle_tool, tool_key, use_defaults,
};
use crate::dialog::{BODY_TAB, Foot, Frame, Ground, Head, Hint, Weight, foot_action, frame_text};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::scale::{
    CONTROL_REGULAR, RADIUS_CHIP, RADIUS_CONTROL, RADIUS_PANEL, S2, S4, S6, S8, S10, S12, S16, S24,
    TEXT,
};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon};

/// Save's keys: Command and Return on macOS, Control and Enter elsewhere.
const SAVE_KEYS: &[&str] = if cfg!(target_os = "macos") {
    &["\u{2318}", "Return"]
} else {
    &["Ctrl", "Enter"]
};
/// The room between a row's check and its words, which the rule between two
/// rows and an opened row's tools start after.
pub(super) const CHECK_ROOM: f32 = 30.;
const CHECK_SIZE: f32 = 18.;
/// How strongly a control shows while it takes no press ([`held`]): faint
/// enough to look off, and clear enough to read what is picked.
const HELD: f32 = 0.6;
/// The line over the shown tab's rows, as the one in place of them is set.
const LINE_SIZE: f32 = 12.5;
const LINE_HEIGHT: f32 = 18.;
/// The words of a small button, as beside an ability that is off but not
/// confirmed yet.
const BUTTON_SIZE: f32 = 12.;
/// The room after that line's button, which ends where the panel's cards do.
/// The line itself starts where the tabs and the panel's headings do.
const SIDES: f32 = 20.;
/// The most a worker row's role takes: a catalog role's long name gives way
/// rather than the row's own words.
const ROLE_WIDTH: f32 = 260.;
/// The most the page's frame stands tall, head and foot included, so on a large
/// display it doesn't fill the window. A shorter window, or a page stacked over
/// another dialog, keeps the frame's own smaller bound.
const TALLEST: f32 = 820.;

pub(super) fn words(value: impl Into<String>, size: f32, line: f32, weight: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(line))
        .color(ink)
        .min_w(0.)
        .wrap()
}

fn mono(value: impl Into<String>, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(11.5, REGULAR).mono().lh(16.))
        .color(ink)
        .min_w(0.)
        .shrink()
        .truncate()
}

/// A control over what the Alfonso is made of, dimmed while `on`: it takes
/// no press then, and keeps the keyboard, so a read that fails or is made
/// again never moves the person from where they are.
pub(super) fn held(control: El, on: bool) -> El {
    if on {
        control
            .aria_disabled(true)
            .cursor(Cursor::Default)
            .opacity(HELD)
    } else {
        control
    }
}

/// Choices like Direct, Pinned and Search have no explicit Tab index. Let
/// their tabs and footers follow the order they are drawn in too, so no
/// footer button comes between a row's controls.
pub(super) fn tab_place(opened: &Opened) -> i32 {
    if matches!(opened.tab, Tab::Tools | Tab::Skills | Tab::Plugins) {
        0
    } else {
        BODY_TAB
    }
}

pub(super) fn frame(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let agent = opened.agent.as_deref().and_then(|id| s.agent(id));
    let name = agent
        .map(|agent| agent.name.as_str())
        .or(opened.name.as_deref())
        .unwrap_or_default();
    let title = rules::title(name);
    let hire = opened.mode == Mode::Hire;
    // Both open from the hire form, before the Alfonso exists, and go back
    // to it.
    let from_form = matches!(opened.mode, Mode::Hire | Mode::Preview);
    let preview = opened.mode == Mode::Preview;
    let mut head = Head::new(s, title.clone());
    head.tile = Some(match agent {
        Some(agent) => crate::ui::avatar(s, agent, 32.).a11y_hidden(),
        None => crate::dialog::head_tile(&icons::USER_PLUS, p.picked_wash, p.picked_mark),
    });
    head.subtitle = rules::persona_line(opened.persona.as_deref(), from_form);
    if from_form {
        head.commands.push(back_button(s));
    }
    let failed = super::read_failed(s, opened);
    let panel = match (&opened.draft, failed) {
        (Some(_), _) => Some(panel(s, opened, name)),
        (None, None) => Some(notice(opened.tab, rules::READING, p.ink_3)),
        (None, Some(_)) => None,
    };
    let at = tab_place(opened);
    let failed = failed.map(|reason| read_failed(s, reason, super::checking_read(s, opened), at));
    let done = if hire { rules::DONE } else { rules::SAVE };
    let checking = opened
        .grant
        .as_ref()
        .is_some_and(super::grant_batch::Progress::unresolved);
    // Nothing is checked on an existing Alfonso's skills: Space picks one of
    // a skill's three choices there, and presses the rest.
    let check_hint = if opened.tab == Tab::Skills && opened.mode == Mode::Alfonso {
        super::skills::CHOOSE_HINT
    } else {
        rules::CHECK_HINT
    };
    let hints: Vec<Hint> = if preview {
        vec![(&["Tab"], rules::NEXT_HINT)]
    } else if checking {
        vec![(&["Tab"], rules::NEXT_HINT), (&["Space"], check_hint)]
    } else {
        vec![
            (&["Tab"], rules::NEXT_HINT),
            (&["Space"], check_hint),
            (SAVE_KEYS, done),
        ]
    };
    let mut foot = Foot::new(hints);
    foot.escape_action(if from_form {
        rules::BACK_HINT
    } else {
        rules::CLOSE_HINT
    });
    if let Some(draft) = &opened.draft {
        let plugins = super::plugin_pending(s, opened);
        let abilities = super::abilities_now(s, opened).pending;
        let shown = abilities::foot(opened.mode, draft, &opened.save, plugins, &abilities);
        if let Some((note, warning)) = shown.note {
            foot.note = Some(note.into_owned());
            foot.note_ink = Some(if warning { p.danger } else { p.ink_3 });
            foot.note_key = Some("persona-config-note");
        }
        if let Some(why) = super::not_shared(s, opened) {
            foot.note = Some(why);
            foot.note_ink = Some(p.danger);
            foot.note_key = Some("persona-config-note");
        }
        if let Some(note) = opened
            .grant
            .as_ref()
            .and_then(|grant| grant.note(s, opened))
        {
            foot.note = Some(note);
            foot.note_ink = Some(p.danger);
            foot.note_key = Some("persona-config-note");
        }
        let sending = opened.save.sending() || plugins.sending || abilities.sending;
        let done = if hire {
            rules::DONE
        } else {
            shown.label.as_ref()
        };
        let first = if hire {
            foot_button(
                s,
                DEFAULTS,
                rules::USE_DEFAULTS,
                Weight::Plain,
                true,
                at,
                use_defaults,
            )
        } else {
            foot_button(
                s,
                CANCEL,
                rules::CANCEL,
                Weight::Plain,
                true,
                at,
                crate::dialog::close,
            )
        };
        // The preview changes nothing: the head's way back to the hire
        // form, or Esc, is all it offers.
        if !preview {
            if checking {
                let ready = matches!(opened.grant, Some(super::grant_batch::Progress::Unknown(_)));
                let check = foot_button(
                    s,
                    "persona-config-check-grant",
                    super::grant_batch::CHECK_AGAIN,
                    Weight::Primary,
                    ready,
                    at,
                    super::grant_batch::check_again,
                );
                foot.actions = vec![first, check];
            } else {
                // Save acts only on the batch its button shows: a pointer held
                // on it while that batch changes, even back again, ends on a
                // retired button and does nothing.
                let page = crate::shown::Shown::version(&s.window().dialog);
                let drawn = super::save_drawn(s, opened, page);
                let (rect, revision) = (drawn.rect.clone(), drawn.revision);
                // A picture reads nothing, so it has no read to wait for: its
                // Save looks as it does after one, or after one that failed.
                // A press on it still sends nothing.
                let pictured = super::source::pictured(s) && failed.is_none();
                let can_save = drawn.action.can_save || (shown.can_save && pictured);
                let save_button = foot_button(
                    s,
                    SAVE,
                    if sending { rules::SAVING } else { done },
                    Weight::Primary,
                    can_save,
                    at,
                    move |s, tx| super::press_save(s, &drawn, tx),
                )
                .bind(|el| el.drawn_rect_into(&rect))
                .for_review(page, revision, None, None, can_save);
                foot.actions = vec![first, save_button];
            }
        }
    }
    // The head, the strip of tabs and the foot keep their places whatever the
    // shown tab holds: the dialog stands as tall as the window lets a
    // dialog be, up to `TALLEST`, and the panel takes what the others leave.
    let width = rules::WIDTH.min((window[0] - 2. * crate::dialog::MARGIN).max(0.));
    let tallest = (window[1] - 2. * crate::dialog::MARGIN).clamp(0., TALLEST);
    let height = (tallest - head.height(width) - foot.standard_height()).max(0.);
    let body = col()
        .key(super::BODY)
        .w_full()
        .min_w(0.)
        .h(height)
        .min_h(0.)
        .child(super::tab_strip::strip(s, opened, &title))
        .children(failed)
        .children(panel);
    Frame {
        width: rules::WIDTH,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head,
        body,
        foot,
    }
}

fn foot_button(
    s: &App,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    at: i32,
    action: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> crate::dialog::FootAction {
    foot_action(
        s,
        key,
        label,
        if enabled { weight } else { Weight::Preparing },
    )
    .bind(|el| {
        el.focusable(enabled)
            .disabled(!enabled)
            .tab_index(at)
            .keyboard_focus_only()
            .press_on_return()
            .cursor(if enabled {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .on_press(action)
    })
}

/// The head's way back to the hire form, which keeps what it held.
fn back_button(s: &App) -> El {
    let p = &s.palette;
    crate::ui::pressable(
        row()
            .key(BACK)
            .h(CONTROL_REGULAR)
            .px(S8)
            .gap(S4)
            .center_y()
            .radius(RADIUS_CONTROL)
            .role("button")
            .label(rules::HIRE_FORM)
            .focusable(true)
            .keyboard_focus_only()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(icon(&icons::CHEVRON_LEFT, 14., p.ink_2).a11y_hidden())
            .child(frame_text(rules::HIRE_FORM, 12., 16., MEDIUM, p.ink_2)),
        crate::dialog::close,
    )
}

/// Over the shown tab's rows, whichever tab it is: why the last read of what
/// the Alfonso is made of failed, with Check again. While a read is on its
/// way (`checking`) the button takes no press but keeps the keyboard, so it
/// is still there if that read fails too. `at` is its [`tab_place`].
fn read_failed(s: &App, reason: &str, checking: bool, at: i32) -> El {
    let p = &s.palette;
    let button = if checking {
        row().cursor(Cursor::Default)
    } else {
        row().hover(p.sheet_3).cursor(Cursor::Pointer)
    };
    let again = crate::ui::pressable(
        button
            .key(CHECK_READ)
            .h(CONTROL_REGULAR)
            .px(S12)
            .center_y()
            .radius(RADIUS_CONTROL)
            .role("button")
            .label(CHECK_AGAIN)
            .focusable(true)
            .aria_disabled(checking)
            .tab_index(at)
            .keyboard_focus_only()
            .press_on_return()
            .fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
            .child(frame_text(
                CHECK_AGAIN,
                BUTTON_SIZE,
                S16,
                MEDIUM,
                if checking { p.ink_3 } else { p.ink },
            )),
        super::check_read_again,
    );
    row()
        .w_full()
        .min_w(0.)
        .pl(S24)
        .pr(SIDES)
        .py(S12)
        .gap(S12)
        .center_y()
        .child(
            words(reason, LINE_SIZE, LINE_HEIGHT, REGULAR, p.danger)
                .key(FAILED)
                .role("status")
                .live_region(LiveRegion::Polite)
                .label(reason.to_owned())
                .wrap_anywhere()
                .grow(1.)
                .shrink(),
        )
        .child(again)
}

/// A line in place of the shown tab's sections, while the first read is on
/// its way.
fn notice(tab: Tab, line: impl Into<String>, ink: Color) -> El {
    col()
        .key(list_key(tab))
        .w_full()
        .min_w(0.)
        .px(20.)
        .py(S16)
        .child(words(line, 12.5, 18., REGULAR, ink))
}

/// The shown tab's panel, the only part of the page that scrolls. It takes
/// back where it was last scrolled when its tab is shown again.
fn panel(s: &InWindow, opened: &Opened, name: &str) -> El {
    let p = &s.palette;
    let tab = opened.tab;
    let key = list_key(tab);
    let scrolled = opened.scrolls[tab.index()].clone();
    let top = scrolled.get();
    // The Flows and the Skills list come back to the item that was at their
    // top, since their rows' heights are measured afresh each time they are
    // drawn.
    let anchor = match tab {
        Tab::Flows => opened.flows.anchor(),
        Tab::Skills => opened.skills_at.borrow().clone(),
        _ => None,
    };
    let back = key.clone();
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .grow(1.)
        .shrink()
        .fill(p.sheet_2)
        .px(20.)
        .py(20.)
        .gap(S24)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at| {
            let top = at.offset[1];
            if scrolled.get() != top {
                scrolled.set(top);
            }
        })
        .on_mount(move |_: &mut App, tx| {
            if let Some((row, at)) = &anchor {
                tx.scroll_key_to(row.clone(), *at);
            } else if top > 0. {
                tx.scroll_to_instant(back.clone(), 0., top);
            }
        })
        .children(tab_content(s, opened, name))
}

/// What the shown tab holds. `name` is the Alfonso's, or the one the hire
/// form gives it.
fn tab_content(s: &InWindow, opened: &Opened, name: &str) -> Vec<El> {
    match opened.tab {
        Tab::Flows => vec![super::flows::list(s, opened)],
        Tab::Skills if opened.mode == Mode::Alfonso => super::skills::section(s, opened, name),
        Tab::Tools | Tab::Skills => item_sections(s, opened, name),
        Tab::Workers => worker_roles(s, opened).into_iter().collect(),
        Tab::Plugins => super::plugin_draw::section(s, opened, name)
            .into_iter()
            .collect(),
        Tab::Abilities => super::ability_draw::section(s, opened)
            .into_iter()
            .collect(),
        Tab::Memory => memory(s, opened).into_iter().collect(),
    }
}

/// The Tools tab's sections, or before a hire the Skills tab's too, or, once
/// the read has none at all for it, the line that says so.
fn item_sections(s: &InWindow, opened: &Opened, name: &str) -> Vec<El> {
    let draft = opened.draft.as_ref().expect("drawn with a draft");
    let runs = |module: &str| s.data.health.runs(module);
    let templates = match &s.data.flows.templates {
        Some(Ok(templates)) => templates.as_slice(),
        _ => &[],
    };
    let shown = rules::sections(
        opened.tab,
        draft,
        &Context {
            name,
            names: &s.data.module_names,
            runs: &runs,
            templates,
            opened: &opened.opened,
            save: &opened.save,
        },
    );
    let shown = if opened.mode == Mode::Preview {
        rules::read_only(shown)
    } else {
        shown
    };
    if shown.is_empty() {
        // Before a hire, the line speaks of the persona.
        let alfonso = (opened.mode == Mode::Alfonso).then_some(name);
        return rules::nothing_in(opened.tab, alfonso)
            .map(|line| {
                card(
                    s,
                    [super::ability_draw::quiet(
                        s,
                        "persona-config-nothing",
                        &line,
                    )],
                )
            })
            .into_iter()
            .collect();
    }
    let frozen = super::frozen(s, opened);
    shown
        .into_iter()
        .map(|section| section_card(s, section, frozen))
        .collect()
}

pub(super) fn heading(s: &App, title: &str, count: Option<&str>, about: Option<&str>) -> El {
    titled(
        s,
        title,
        count,
        about.map(|about| about_line(s, about, &[])),
    )
}

/// A heading's title and count, over the line `about` under it. A long
/// title gives way before the count does.
fn titled(s: &App, title: &str, count: Option<&str>, about: Option<El>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .px(S4)
        .child(
            row()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(
                    frame_text(title, 14., 20., SEMIBOLD, p.ink)
                        .role("heading")
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(count.map(|count| frame_text(count, 12., 16., REGULAR, p.ink_3))),
        )
        .children(about)
}

/// The line under a heading, with the words at the byte ranges `strong`
/// set in a stronger weight and ink.
pub(super) fn about_line(s: &App, about: &str, strong: &[Range<usize>]) -> El {
    let p = &s.palette;
    let spans: Vec<Span> = strong
        .iter()
        .map(|range| Span {
            color: Some(p.ink_2),
            weight: Some(MEDIUM),
            ..Span::new(range.start, range.end)
        })
        .collect();
    words(about, 12., 17., REGULAR, p.ink_3).spans(spans)
}

/// The part of a card one row covers, for a list that builds its rows one
/// by one: its side edges, and its top or bottom edge and corners where it
/// starts or ends the card, a rule over it after another row, `inset` in
/// from the card's edge, and the room under the card before what follows.
pub(super) fn card_slice(s: &App, place: Place, inset: f32, fill: Option<Color>, inner: El) -> El {
    let p = &s.palette;
    let top = if place.first { RADIUS_PANEL } else { 0. };
    let bottom = if place.last { RADIUS_PANEL } else { 0. };
    let edge = |on: bool| if on { 1. } else { 0. };
    let part = col()
        .w_full()
        .min_w(0.)
        .fill(fill.unwrap_or(p.sheet))
        .border_sides([edge(place.first), 1., edge(place.last), 1.], p.rule)
        .border_layout()
        .corners([top, top, bottom, bottom])
        .children(
            place
                .rule
                .then(|| el().h(1.).ml(inset).fill(p.rule).a11y_hidden()),
        )
        .child(inner);
    col()
        .w_full()
        .min_w(0.)
        .pb(if place.end { S24 } else { 0. })
        .child(part)
}

pub(super) fn card(s: &App, rows: impl IntoIterator<Item = El>) -> El {
    let p = &s.palette;
    let mut card = col()
        .w_full()
        .min_w(0.)
        .radius(12.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout();
    for (at, drawn) in rows.into_iter().enumerate() {
        if at > 0 {
            card = card.child(el().h(1.).ml(16. + CHECK_ROOM).fill(p.rule).a11y_hidden());
        }
        card = card.child(drawn);
    }
    card
}

fn section_card(s: &InWindow, section: Section, frozen: bool) -> El {
    let rows = Rc::new(section.rows);
    let keys = rows.clone();
    let count = rows.len();
    let window = s.id();
    col()
        .key(format!("persona-config-section-{}", section.key))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(titled(
            s,
            &section.title,
            section.count.as_deref(),
            section
                .about
                .as_ref()
                .map(|about| about_line(s, &about.words, &about.strong)),
        ))
        .child(nearby_rows(
            count,
            move |_, at| control_key(&keys[at].item, "slice"),
            move |s, at| {
                let window = InWindow::new(s, window);
                item_row(&window, &rows[at], frozen)
            },
        ))
}

/// Tab can only land on a row that has already been built. Keep more than the
/// visible rows, so a tall row does not send Tab straight to the footer.
pub(super) fn nearby_rows(
    count: usize,
    key: impl Fn(&App, usize) -> String + 'static,
    draw: impl Fn(&App, usize) -> El + 'static,
) -> El {
    col()
        .key("nearby-rows")
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            70.,
            move |s, at| key(s, at).into(),
            move |s, at| {
                let place = Place {
                    first: at == 0,
                    last: at + 1 == count,
                    end: false,
                    rule: at > 0,
                };
                card_slice(s, place, S16 + CHECK_ROOM, None, draw(s, at))
            },
        )
        .virtual_overscan(1., 0.75)
}

/// The chip after a row's title, saying how much the persona wants it.
fn tag(s: &App, tag: Tag) -> El {
    let p = &s.palette;
    let (fill, ink) = match tag {
        Tag::Mandatory => (p.sheet_3, p.ink_2),
        Tag::Recommended => (p.picked_wash, p.picked_mark),
        Tag::Optional | Tag::NotInPersona => (p.sheet_3, p.ink_3),
    };
    row()
        .h(18.)
        .px(S6)
        .center_y()
        .radius(RADIUS_CHIP)
        .fill(fill)
        .child(frame_text(tag.words(), 11., 14., MEDIUM, ink))
}

/// The square at a row's start: locked, checked, empty, or greyed.
pub(super) fn check_glyph(s: &App, check: Check) -> El {
    let p = &s.palette;
    let square = row()
        .size(CHECK_SIZE, CHECK_SIZE)
        .center()
        .radius(5.)
        .a11y_hidden();
    match check {
        Check::Locked => square.fill(p.ink_4).child(icon(&icons::LOCK, 10., p.sheet)),
        Check::On => square
            .fill(p.picked_mark)
            .child(icon(&icons::CHECK, 12., p.sheet)),
        Check::Off => square
            .fill(p.sheet)
            .border(1.5, p.control_rule)
            .border_layout(),
        Check::Greyed => square
            .fill(p.sheet)
            .border(1.5, p.control_rule)
            .border_layout()
            .opacity(0.4),
    }
}

/// A check the person presses, or Space while it holds the keyboard.
pub(super) fn checkbox(
    s: &App,
    key: String,
    label: String,
    check: Check,
    enabled: bool,
    press: impl Fn(&mut App, &mut rune::Tx) + Clone + 'static,
) -> El {
    let control = row()
        .key(key)
        .role("checkbox")
        .label(label)
        .checked(matches!(check, Check::On | Check::Locked))
        .focusable(enabled)
        .disabled(!enabled)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .child(check_glyph(s, check));
    if enabled {
        crate::ui::pressable(control, press)
    } else {
        control
    }
}

/// One capability or skill. While the page is `frozen`, nothing on it that
/// would change the Alfonso takes a press.
fn item_row(s: &InWindow, shown: &Row, frozen: bool) -> El {
    let p = &s.palette;
    let item = shown.item.clone();
    let check = {
        let item = item.clone();
        checkbox(
            s,
            control_key(&shown.item, "check"),
            shown.title.clone(),
            shown.check,
            shown.checkable,
            move |s, tx| toggle(s, &item, tx),
        )
        .tab_index(0)
    };
    let check = held(check, frozen && shown.checkable);
    let greyed = shown.check == Check::Greyed;
    let note = shown.note.as_ref().map(|note| {
        let (ink, glyph) = match note.tone {
            Tone::Danger => (p.danger, &icons::CIRCLE_ALERT),
            Tone::Warn => (p.warn, &icons::PLUG),
        };
        row()
            .key(control_key(&shown.item, "note"))
            .w_full()
            .min_w(0.)
            .gap(S4)
            .pt(S2)
            .items_start()
            .child(el().pt(S2).child(icon(glyph, 12., ink).a11y_hidden()))
            .child(
                words(note.text.clone(), 12., 17., REGULAR, ink)
                    .grow(1.)
                    .shrink(),
            )
    });
    // The row's words keep room to read, however much its choices take.
    let text_side = col()
        .grow(1.)
        .min_w(200.)
        .shrink()
        .gap(S2)
        .opacity(if greyed { 0.6 } else { 1. })
        .child(
            row()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(
                    frame_text(shown.title.clone(), 13., 18., MEDIUM, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(shown.tag.map(|need| tag(s, need))),
        )
        .children(
            shown
                .summary
                .clone()
                .map(|summary| words(summary, 12., 17., REGULAR, p.ink_3)),
        )
        .children(shown.tools.clone().map(|tools| mono(tools, p.ink_3)));
    // A greyed row's note says why it can't be checked, so it stands at
    // full strength under the dimmed words rather than among them.
    let (note_inline, note_below) = if greyed { (None, note) } else { (note, None) };
    let text_side = text_side.children(note_inline);
    let controls = row()
        .gap(S12)
        .center_y()
        .children(
            shown
                .served_by
                .as_ref()
                .map(|served| served_by(s, shown, served, frozen)),
        )
        .children(
            shown
                .delivery
                .as_ref()
                .map(|choice| held(delivery(s, shown, choice), frozen)),
        )
        .children(
            shown
                .fixed
                .map(|fixed| frame_text(fixed, 12., 16., REGULAR, p.ink_3)),
        )
        .children(
            shown
                .install
                .as_ref()
                .map(|_| install_button(s, &shown.item)),
        )
        .child(if shown.opens {
            opener(s, shown)
        } else {
            el().w(16.).a11y_hidden()
        });
    let fill = if shown.refused {
        p.danger.alpha(0.08)
    } else if shown.changed {
        p.picked_wash
    } else {
        p.sheet
    };
    col()
        .key(control_key(&shown.item, "row"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S16)
        .py(S12)
        .fill(fill)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .items_start()
                .child(el().pt(1.).child(check))
                .child(text_side)
                .child(controls),
        )
        .children(note_below.map(|note| note.pl(CHECK_ROOM)))
        .children(
            (!shown.tool_rows.is_empty() || shown.tools_unread).then(|| tools(s, shown, frozen)),
        )
}

/// Direct, Pinned and Search; those the item doesn't allow can't be picked.
fn delivery(s: &App, shown: &Row, choice: &rules::DeliveryChoice) -> El {
    let labels: Vec<&str> = DELIVERIES.iter().map(rules::delivery_words).collect();
    let mut control = SegmentedControl::new(&labels, choice.picked)
        .label(format!("How {} reaches the model", shown.title))
        .hug();
    for (at, allowed) in choice.allowed.iter().enumerate() {
        if !allowed {
            control = control.segment_state(at, rune_kit::State::Disabled);
        }
    }
    let item = shown.item.clone();
    control
        .on_pick(move |s: &mut App, at, tx| pick_delivery(s, &item, at, tx))
        .build(&s.kit)
        .key(control_key(&shown.item, "delivery"))
}

/// "Served by" and the module that serves the capability, which opens the
/// menu of the others that could.
fn served_by(s: &InWindow, shown: &Row, served: &rules::ServedBy, frozen: bool) -> El {
    let p = &s.palette;
    let anchor = control_key(&shown.item, "served");
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&anchor));
    let item = shown.item.clone();
    let by_key = item.clone();
    let enabled = served.enabled;
    let picker = crate::panes::settings::dropdown(&served.shown, p)
        .key(anchor)
        .label(format!(
            "{} {}, {}",
            rules::SERVED_BY,
            shown.title,
            served.shown
        ))
        .min_w(150.)
        // A module's name may run long; it gives way rather than the row's
        // words or its other choices.
        .max_w(220.)
        .h(CONTROL_REGULAR)
        .justify_between()
        .focusable(enabled)
        .disabled(!enabled)
        .cursor(crate::ui::hand_if(enabled))
        .tab_index(0)
        .keyboard_focus_only()
        .on_press(move |s: &mut App, tx: &mut rune::Tx| open_served_by(s, &item, tx))
        .on_key(move |s: &mut App, ev, tx| {
            let opens = matches!(&ev.key, Key::Enter | Key::Down)
                || matches!(&ev.key, Key::Text(text) if text == " ");
            if !opens || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                open_served_by(s, &by_key, tx);
            }
            true
        });
    row()
        .gap(S6)
        .center_y()
        .child(frame_text(rules::SERVED_BY, 12., 16., REGULAR, p.ink_3))
        .child(crate::menu::trigger(
            held(picker, frozen && enabled),
            menu_open,
        ))
}

/// The arrow that opens a capability to list its single tools.
fn opener(s: &App, shown: &Row) -> El {
    let p = &s.palette;
    let item = shown.item.clone();
    crate::ui::pressable(
        row()
            .key(control_key(&shown.item, "open"))
            .size(20., 20.)
            .center()
            .radius(4.)
            .role("button")
            .label(format!("Tools of {}", shown.title))
            .expanded(shown.open)
            .focusable(true)
            .tab_index(0)
            .keyboard_focus_only()
            .press_on_return()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(icon(
                if shown.open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                14.,
                p.ink_4,
            )),
        move |s, tx| toggle_open(s, &item, tx),
    )
}

fn install_button(s: &App, item: &Item) -> El {
    let p = &s.palette;
    let from = super::tab_of(item);
    crate::ui::pressable(
        row()
            .key(control_key(item, "install"))
            .h(CONTROL_REGULAR)
            .px(S12)
            .center_y()
            .radius(RADIUS_CONTROL)
            .role("button")
            .label(rules::INSTALL)
            .focusable(true)
            .tab_index(0)
            .keyboard_focus_only()
            .press_on_return()
            .fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(frame_text(rules::INSTALL, 12., 16., MEDIUM, p.ink)),
        move |s, tx| install(s, from, tx),
    )
}

/// An opened capability's single tools, each with its own check, or the
/// line saying the picked module's tools can't be read, in the quiet words
/// a tool's own note takes.
fn tools(s: &App, shown: &Row, frozen: bool) -> El {
    let p = &s.palette;
    col()
        .key(control_key(&shown.item, "tools"))
        .ml(CHECK_ROOM)
        .min_w(0.)
        .px(S12)
        .py(S6)
        .radius(8.)
        .fill(p.sheet_2)
        .children(shown.tools_unread.then(|| {
            row().min_w(0.).py(S4).child(
                text(rules::TOOLS_UNREAD)
                    .font(TEXT)
                    .color(p.ink_3)
                    .min_w(0.)
                    .wrap()
                    .grow(1.)
                    .shrink(),
            )
        }))
        .children(shown.tool_rows.iter().map(|tool| {
            let (item, name) = (shown.item.clone(), tool.name.clone());
            row()
                .min_w(0.)
                .gap(S10)
                .py(S4)
                .center_y()
                .child(held(
                    checkbox(
                        s,
                        tool_key(&shown.item, &tool.name),
                        tool.name.clone(),
                        if tool.on { Check::On } else { Check::Off },
                        tool.enabled,
                        move |s, tx| toggle_tool(s, &item, &name, tx),
                    )
                    .tab_index(0),
                    frozen && tool.enabled,
                ))
                .child(
                    text(tool.name.clone())
                        .font(TextStyle::new(12., REGULAR).mono().lh(16.))
                        .color(p.ink),
                )
                .children(tool.note.clone().map(|note| {
                    frame_text(note, 12., 16., REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                }))
        }))
}
/// The Workers it starts section: the role each kind of worker the Alfonso
/// starts runs, which the page only shows; a role is picked in the Catalog.
/// The hire form, before the Alfonso exists, has no section.
fn worker_roles(s: &InWindow, opened: &Opened) -> Option<El> {
    let agent = opened.agent.as_deref()?;
    let read = s
        .data
        .configurations
        .of(agent)
        .and_then(|held| held.roles.as_deref());
    let rows = workers::worker_rows(read, s.data.elsewhere(agent));
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(heading(
                s,
                workers::WORKERS,
                None,
                Some(workers::WORKERS_ABOUT),
            ))
            .child(card(s, rows.iter().map(|shown| worker_row(s, shown)))),
    )
}

/// One kind of worker: what it is, and on its right the role it runs and
/// where that was picked. A role that failed its check stands on a faint
/// danger-coloured fill, with the line saying no worker of its kind starts.
fn worker_row(s: &App, shown: &WorkerRow) -> El {
    let p = &s.palette;
    let fill = if shown.failed.is_some() {
        p.danger.alpha(0.08)
    } else {
        p.sheet
    };
    col()
        .key(format!("persona-config-worker-{}", shown.contract))
        .w_full()
        .min_w(0.)
        .gap(S4)
        .px(S16)
        .py(S12)
        .fill(fill)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .items_start()
                .child(
                    col()
                        .grow(1.)
                        .min_w(200.)
                        .shrink()
                        .gap(S2)
                        .child(frame_text(shown.title, 13., 18., MEDIUM, p.ink))
                        .child(words(shown.summary, 12., 17., REGULAR, p.ink_3)),
                )
                .child(
                    col()
                        .items_end()
                        .min_w(0.)
                        .max_w(ROLE_WIDTH)
                        .shrink()
                        .gap(S2)
                        .child(
                            frame_text(shown.role.clone(), 13., 18., REGULAR, p.ink)
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        )
                        .children(
                            shown
                                .source
                                .map(|source| frame_text(source, 12., 16., REGULAR, p.ink_3)),
                        ),
                ),
        )
        .children(
            shown
                .failed
                .clone()
                .map(|line| words(line, 12., 17., REGULAR, p.danger)),
        )
}

/// The Memory section: the memory profile the project gives the Alfonso,
/// which only the project changes. Drawn from the read the Alfonso's
/// details made of the project's pack.
fn memory(s: &InWindow, opened: &Opened) -> Option<El> {
    let p = &s.palette;
    let agent = opened.agent.as_deref()?;
    let (memory, package) = crate::dialog::details::memory_of(s, agent)?;
    let (title, summary) = match memory {
        Memory::Notice(notice) => (None, Some(notice.to_owned())),
        Memory::Pack { words, .. } => (Some(words.title), words.detail),
    };
    // The pack's name and version, unless the words above already say them.
    let package = package.filter(|line| {
        summary.as_deref() != Some(line.as_str()) && title.as_deref() != Some(line.as_str())
    });
    let shown = row()
        .key("persona-config-memory")
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S16)
        .py(S12)
        .items_start()
        .child(el().pt(1.).child(check_glyph(s, Check::Locked)))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .children(title.map(|title| {
                    frame_text(title, 13., 18., MEDIUM, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                }))
                .children(summary.map(|summary| words(summary, 12., 17., REGULAR, p.ink_3)))
                .children(package.map(|package| mono(package, p.ink_3))),
        )
        .child(frame_text(rules::FROM_PROJECT, 12., 16., REGULAR, p.ink_3))
        .child(el().w(16.).a11y_hidden());
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(heading(s, rules::MEMORY_PROFILE, None, None))
            .child(card(s, [shown])),
    )
}
