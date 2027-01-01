//! What the page draws. On the details' pages: the shown tab's panel, scrolled,
//! of sections, each a heading over a card of rows, and after a read that
//! failed, a line over it that says why, with Check again, on every tab and also
//! before any read answered. Before a hire the page is a dialog of its own: a
//! head naming the hire and its persona, the strip of tabs, the same panel, and
//! a foot with the keys, a note counting the changes, Use the defaults and Done.
//! Its head, strip and foot stand still and it keeps one height, whichever tab
//! is shown.

use std::ops::Range;
use std::rc::Rc;

use alfonso_core::panes::persona_config::abilities;
use alfonso_core::panes::persona_config::workers::{self, WorkerRow};
use alfonso_core::panes::persona_config::{
    self as rules, Check, Context, DELIVERIES, Item, Mode, Row, Section, Tab, Tag, Tone,
};
use alfonso_core::wire::agent_configuration::Kind;
use rune::{
    Color, Cursor, El, GrowthSpec, Key, LiveRegion, Mods, ScrollSpec, Span, TextStyle, col, el,
    row, text,
};
use rune_kit::SegmentedControl;

use super::check_wait::For;
use super::flows::Place;
use super::grant_batch::CHECK_AGAIN;
use super::{
    BACK, CHECK_READ, DEFAULTS, FAILED, Opened, SAVE, control_key, install, list_key,
    open_served_by, pick_delivery, toggle, toggle_open, toggle_tool, tool_key, use_defaults,
};
use crate::dialog::details::window::cards::{TITLE_LINE, marked};
use crate::dialog::{BODY_TAB, Foot, Frame, Ground, Head, Hint, Weight, foot_action, frame_text};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::scale::{
    CONTROL_REGULAR, DETAILS_PAGE_END, RADIUS_CARD, RADIUS_CHIP, RADIUS_CONTROL, RADIUS_PANEL, S2,
    S4, S6, S8, S10, S12, S16, S24, STATE_TAG_HEIGHT, TEXT,
};
use crate::ui::tick::{MARK, Tick, tick_box};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon};

/// Save's keys: Command and Return on macOS, Control and Enter elsewhere.
pub(in crate::dialog) const SAVE_KEYS: &[&str] = if cfg!(target_os = "macos") {
    &["\u{2318}", "Return"]
} else {
    &["Ctrl", "Enter"]
};
/// The words beside Save.
pub(in crate::dialog) const NOTE: &str = "persona-config-note";
/// The room between a row's check and its words, which the rule between two
/// rows and an opened row's tools start after.
pub(super) const CHECK_ROOM: f32 = MARK + S12;
/// How strongly a control shows while it takes no press ([`held`]): faint
/// enough to look off, and clear enough to read what is picked.
const HELD: f32 = 0.6;
/// The line over the shown tab's rows, as the one in place of them is set.
const LINE_SIZE: f32 = 12.5;
const LINE_HEIGHT: f32 = 18.;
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
pub(in crate::dialog) fn tab_place(opened: &Opened) -> i32 {
    if matches!(opened.tab, Tab::Tools | Tab::Skills) {
        0
    } else {
        BODY_TAB
    }
}

/// The page before a hire, which opens from the hire form and goes back to it:
/// nothing exists yet, so what a hire would get is all it shows.
pub(super) fn frame(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let name = opened.name.as_deref().unwrap_or_default();
    let title = rules::title(name);
    let hire = opened.mode == Mode::Hire;
    let mut head = Head::new(s, title.clone());
    head.tile = Some(crate::dialog::head_tile(
        &icons::USER_PLUS,
        p.picked_wash,
        p.picked_mark,
    ));
    head.subtitle = opened.persona.as_deref().map(rules::persona_line);
    head.commands.push(back_button(s));
    let at = tab_place(opened);
    let mut hints: Vec<Hint> = vec![(&["Tab"], rules::NEXT_HINT)];
    if hire {
        hints.push((&["Space"], rules::CHECK_HINT));
        hints.push((SAVE_KEYS, rules::DONE));
    }
    let mut foot = Foot::new(hints);
    foot.escape_action(rules::BACK_HINT);
    if let Some((note, warning)) = note(s, opened) {
        foot.note = Some(note);
        foot.note_ink = Some(if warning { p.danger } else { p.ink_3 });
        foot.note_key = Some(NOTE);
    }
    // The preview changes nothing: the head's way back to the hire form, or
    // Esc, is all it offers.
    if hire {
        foot.actions = vec![foot_button(
            s,
            DEFAULTS,
            rules::USE_DEFAULTS,
            Weight::Plain,
            true,
            at,
            use_defaults,
        )];
        foot.actions.extend(save_action(s, opened, at));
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
        .children(opened.draft.is_some().then(|| panel(s, opened, name)));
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

/// Whether nobody knows yet what the last Save's grant of several abilities
/// came to.
fn unresolved(opened: &Opened) -> bool {
    opened
        .grant
        .as_ref()
        .is_some_and(super::grant_batch::Progress::unresolved)
}

/// What stands beside Save, and whether it warns: how many changes wait, or
/// why they can't be saved.
pub(super) fn note(s: &App, opened: &Opened) -> Option<(String, bool)> {
    if opened.check_wait.get(For::Grant).busy() {
        return Some((super::grant_batch::UNKNOWN.into(), true));
    }
    if let Some(wait) = &opened.save_wait
        && wait.pending()
    {
        return wait.note.clone();
    }
    note_now(s, opened)
}

pub(super) fn note_now(s: &App, opened: &Opened) -> Option<(String, bool)> {
    let draft = opened.draft.as_ref()?;
    let grant = opened
        .grant
        .as_ref()
        .and_then(|grant| grant.note(s, opened));
    if let Some(why) = grant.or_else(|| super::not_shared(s, opened)) {
        return Some((why, true));
    }
    let plugins = super::plugin_pending(s, opened);
    let abilities = super::abilities_now(s, opened).pending;
    abilities::foot(opened.mode, draft, &opened.save, plugins, &abilities)
        .note
        .map(|(note, warning)| (note.into_owned(), warning))
}

/// Save, or Check again while nobody knows what the last Save came to. None
/// before what the Alfonso is made of was read.
pub(in crate::dialog) fn save_action(
    s: &InWindow,
    opened: &Opened,
    at: i32,
) -> Option<crate::dialog::FootAction> {
    let draft = opened.draft.as_ref()?;
    if let Some(wait) = &opened.save_wait {
        use crate::ui::action::{Size, longer_label, waiting_face};
        let label = wait.feedback.words(&wait.label, rules::SAVING);
        let reserve = longer_label(&wait.label, rules::SAVING, Weight::Primary, Size::Form);
        let (face, width) = waiting_face(
            &s.palette,
            reserve,
            label,
            Weight::Primary,
            Size::Form,
            240.,
        );
        return Some(
            crate::dialog::FootAction::fixed(face.key(SAVE).tab_index(at).focus_on_press(), width)
                .for_review(wait.page, wait.revision, None, None, true),
        );
    }
    if unresolved(opened) {
        let ready = matches!(opened.grant, Some(super::grant_batch::Progress::Unknown(_)));
        let (control, width) = check_action(
            s,
            "persona-config-check-grant",
            Weight::Primary,
            ready,
            at,
            opened.check_wait.get(For::Grant),
            super::grant_batch::check_again,
        );
        return Some(crate::dialog::FootAction::fixed(control, width));
    }
    // Where something still has to be chosen, Save leads to it.
    if super::missing(s, opened).is_some() {
        return Some(foot_button(
            s,
            SAVE,
            rules::SAVE,
            Weight::Primary,
            true,
            at,
            super::show_missing,
        ));
    }
    let plugins = super::plugin_pending(s, opened);
    let abilities = super::abilities_now(s, opened).pending;
    let shown = abilities::foot(opened.mode, draft, &opened.save, plugins, &abilities);
    let sending = opened.save.sending() || plugins.sending || abilities.sending;
    let done = if opened.mode == Mode::Hire {
        rules::DONE
    } else {
        shown.label.as_ref()
    };
    // Save acts only on the batch its button shows: a pointer held on it
    // while that batch changes, even back again, ends on a retired button
    // and does nothing.
    let page = crate::shown::Shown::version(&s.window().dialog);
    let drawn = super::save_drawn(s, opened, page);
    let (rect, revision) = (drawn.rect.clone(), drawn.revision);
    // A picture reads nothing, so it has no read to wait for: its Save
    // looks as it does after one, or after one that failed. A press on it
    // still sends nothing.
    let pictured = super::source::pictured(s) && super::read_failed(s, opened).is_none();
    let can_save = drawn.action.can_save || (shown.can_save && pictured);
    let label = if sending { rules::SAVING } else { done };
    let face = if opened.inside() {
        use crate::ui::action::{Size, longer_label, reserved_face};
        let weight = if can_save {
            Weight::Primary
        } else {
            Weight::Preparing
        };
        let reserve = longer_label(done, rules::SAVING, weight, Size::Form);
        let (face, width) = reserved_face(
            &s.palette,
            label,
            reserve,
            weight,
            Size::Form,
            240.,
            can_save,
        );
        crate::dialog::FootAction::fixed(face.key(SAVE), width)
    } else {
        foot_action(
            s,
            SAVE,
            label,
            if can_save {
                Weight::Primary
            } else {
                Weight::Preparing
            },
        )
    };
    let button = bind_foot_button(face, can_save, at, move |s, tx| {
        super::press_save(s, &drawn, tx)
    });
    let button = if opened.inside() {
        button.bind(rune::El::focus_on_press)
    } else {
        button
    };
    Some(
        button
            .bind(|el| el.drawn_rect_into(&rect))
            .for_review(page, revision, None, None, can_save),
    )
}

/// The shown tab's rows for the details' window, under the line that says
/// why the last read failed.
pub(in crate::dialog) fn in_details(s: &InWindow, opened: &Opened) -> Vec<El> {
    let name = super::flows::name(s, opened).to_owned();
    let failed = super::read_failed(s, opened);
    let panel = match (&opened.draft, failed) {
        (Some(_), _) => Some(panel(s, opened, &name)),
        (None, None) => Some(notice(opened.tab, rules::READING, s.palette.ink_3)),
        (None, Some(_)) => None,
    };
    let at = tab_place(opened);
    let search = (opened.tab == Tab::Abilities && panel.is_some())
        .then(|| super::one_list::search_field(s, opened))
        .flatten();
    let waiting = matches!(opened.tab, Tab::Tools | Tab::Skills | Tab::Flows)
        .then(|| rules::waiting_persona(opened.draft.as_ref()?.read()))
        .flatten()
        .map(|line| {
            col().w_full().px(S24).pb(S8).child(
                words(line, LINE_SIZE, LINE_HEIGHT, REGULAR, s.palette.ink_2).wrap_anywhere(),
            )
        });
    failed
        .map(|reason| {
            read_failed(
                s,
                reason,
                super::checking_read(s, opened),
                at,
                opened.check_wait.get(For::Configuration),
            )
        })
        .into_iter()
        .chain(waiting)
        .chain(search)
        .chain(panel)
        .collect()
}

pub(super) fn foot_button(
    s: &App,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    at: i32,
    action: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> crate::dialog::FootAction {
    let face = foot_action(
        s,
        key,
        label,
        if enabled { weight } else { Weight::Preparing },
    );
    bind_foot_button(face, enabled, at, action)
}

fn bind_foot_button(
    face: crate::dialog::FootAction,
    enabled: bool,
    at: i32,
    action: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> crate::dialog::FootAction {
    face.bind(|el| {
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
        crate::dialog::close_pressed,
    )
}

/// Over the shown tab's rows, whichever tab it is: why the last read of what
/// the Alfonso is made of failed, with Check again. While a read is on its
/// way (`checking`) the button takes no press but keeps the keyboard, so it
/// is still there if that read fails too. `at` is its [`tab_place`].
fn read_failed(
    s: &App,
    reason: &str,
    checking: bool,
    at: i32,
    wait: crate::ui::action::Waiting,
) -> El {
    let p = &s.palette;
    let (again, _) = check_action(
        s,
        CHECK_READ,
        Weight::Plain,
        !checking,
        at,
        wait,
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
                .opacity(if wait.busy() { 0.55 } else { 1. })
                .wrap_anywhere()
                .grow(1.)
                .shrink(),
        )
        .child(again)
}

pub(super) fn check_action(
    s: &App,
    key: impl Into<String>,
    weight: Weight,
    enabled: bool,
    at: i32,
    wait: crate::ui::action::Waiting,
    press: impl Fn(&mut App, &mut rune::Tx) + Clone + 'static,
) -> (El, f32) {
    use crate::ui::action::{Size, longer_label, reserved_face, waiting_face};
    const CHECKING: &str = "Checking…";
    let reserve = longer_label(CHECK_AGAIN, CHECKING, weight, Size::Form);
    let (button, width) = if wait.busy() {
        waiting_face(
            &s.palette,
            reserve,
            wait.words(CHECK_AGAIN, CHECKING),
            weight,
            Size::Form,
            240.,
        )
    } else {
        reserved_face(
            &s.palette,
            CHECK_AGAIN,
            reserve,
            weight,
            Size::Form,
            240.,
            enabled,
        )
    };
    let button = button.key(key.into()).tab_index(at);
    let button = if !wait.busy() {
        let button = button
            .focusable(enabled)
            .disabled(!enabled)
            .keyboard_focus_only()
            .focus_on_press()
            .press_on_return();
        if enabled {
            crate::ui::pressable(button, press)
        } else {
            button
        }
    } else {
        button
    };
    (button, width)
}

/// A line in place of the shown tab's sections, while the first read is on
/// its way.
fn notice(tab: Tab, line: impl Into<String>, ink: Color) -> El {
    col()
        .key(list_key(tab))
        .w_full()
        .min_w(0.)
        .px(SIDES)
        .py(S16)
        .child(words(line, LINE_SIZE, LINE_HEIGHT, REGULAR, ink))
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
        .fill(if opened.inside() {
            Color::TRANSPARENT
        } else {
            p.sheet_2
        })
        .px(if opened.inside() { S24 } else { SIDES })
        .pt(if opened.inside() { S2 } else { SIDES })
        .pb(DETAILS_PAGE_END)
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
        Tab::Abilities => super::one_list::sections(s, opened),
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
        .map(|section| section_card(s, section, frozen, opened.inside()))
        .collect()
}

pub(super) fn heading(s: &App, title: &str, count: Option<&str>, about: Option<&str>) -> El {
    titled(
        s,
        title,
        count,
        about.map(|about| about_line(s, about, &[])),
        None,
    )
}

/// A heading's title and count, over the line `about` under it. A long
/// title gives way before the count does.
fn titled(
    s: &App,
    title: &str,
    count: Option<&str>,
    about: Option<El>,
    info: Option<(&InWindow, &crate::ui::more_info::Info)>,
) -> El {
    let p = &s.palette;
    let title = frame_text(title, 14., 20., SEMIBOLD, p.ink)
        .role("heading")
        .min_w(0.)
        .shrink()
        .truncate();
    let title = match info {
        Some((window, info)) => info.heading(window, title),
        None => title,
    };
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
                .child(title)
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
        .radius(RADIUS_PANEL)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout();
    for (at, drawn) in rows.into_iter().enumerate() {
        if at > 0 {
            card = card.child(el().h(1.).ml(S16).fill(p.rule).a11y_hidden());
        }
        card = card.child(drawn);
    }
    card
}

fn section_card(s: &InWindow, section: Section, frozen: bool, inside: bool) -> El {
    let rows = Rc::new(section.rows);
    let keys = rows.clone();
    let count = rows.len();
    let window = s.id();
    let info = section
        .about
        .as_ref()
        .filter(|about| !about.details.is_empty())
        .map(|about| crate::ui::more_info::Info {
            id: format!("persona-config-{}-about", section.key),
            label: "About From the persona",
            paragraphs: about.details.clone(),
        });
    let about = section.about.as_ref().map(|about| {
        let line = about_line(s, &about.words, &about.strong);
        if let Some(info) = &info {
            line.key(info.line_key())
        } else {
            line
        }
    });
    col()
        .key(format!("persona-config-section-{}", section.key))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(titled(
            s,
            &section.title,
            section.count.as_deref(),
            about,
            info.as_ref().map(|info| (s, info)),
        ))
        .child(nearby_rows(
            count,
            move |_, at| control_key(&keys[at].item, "slice"),
            move |s, at| {
                let window = InWindow::new(s, window);
                item_row(&window, &rows[at], frozen, inside)
            },
            inside,
        ))
}

/// Tab can only land on a row that has already been built. Keep more than the
/// visible rows, so a tall row does not send Tab straight to the footer.
fn nearby_rows(
    count: usize,
    key: impl Fn(&App, usize) -> String + 'static,
    draw: impl Fn(&App, usize) -> El + 'static,
    inside: bool,
) -> El {
    let rows = col()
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
        .virtual_overscan(1., 0.75);
    rounded(rows, inside)
}

/// `card` inside the details' window, whose cards are round at every corner,
/// also where a row paints its own ground.
pub(super) fn rounded(card: El, inside: bool) -> El {
    if inside {
        col()
            .w_full()
            .min_w(0.)
            .shrink_by(0.)
            .radius(RADIUS_PANEL)
            .clip_rounded(RADIUS_PANEL)
            .child(card)
    } else {
        card
    }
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
        .h(STATE_TAG_HEIGHT)
        .px(S6)
        .center_y()
        .radius(RADIUS_CHIP)
        .fill(fill)
        .child(frame_text(tag.words(), 11., 14., MEDIUM, ink))
}

/// The tick box at a row's start: locked, checked, empty, or greyed.
pub(super) fn check_glyph(s: &App, check: Check) -> El {
    let tick = match check {
        Check::Absent => return el().w(MARK).a11y_hidden(),
        Check::Locked => Tick::Locked,
        Check::On => Tick::On,
        Check::Off | Check::Greyed => Tick::Off,
    };
    tick_box(&s.palette, tick, check != Check::Greyed)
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
/// would change the Alfonso takes a press. The details' window is narrower than
/// the page of its own, so there the module that serves a capability stands on
/// a line under the words.
fn item_row(s: &InWindow, shown: &Row, frozen: bool, inside: bool) -> El {
    let p = &s.palette;
    let item = shown.item.clone();
    let check = if shown.check == Check::Absent {
        check_glyph(s, shown.check)
    } else {
        let item = item.clone();
        held(
            checkbox(
                s,
                control_key(&shown.item, "check"),
                shown.title.clone(),
                shown.check,
                shown.checkable,
                move |s, tx| toggle(s, &item, tx),
            )
            .tab_index(0),
            frozen && shown.checkable,
        )
    };
    let greyed = shown.check == Check::Greyed;
    let note = shown.note.as_ref().map(|note| {
        let (ink, glyph) = match note.tone {
            Tone::Danger => (p.danger, &icons::CIRCLE_ALERT),
            Tone::Warn => (p.page_warning, &icons::PLUG),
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
        .child(
            row()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(
                    frame_text(
                        shown.title.clone(),
                        13.,
                        18.,
                        MEDIUM,
                        if greyed { p.ink_3 } else { p.ink },
                    )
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
    // full strength on its own line rather than among the row's words.
    let (note_inline, note_below) = if greyed { (None, note) } else { (note, None) };
    let details = [
        shown.summary.is_some(),
        shown.tools.is_some(),
        note_inline.is_some(),
    ]
    .into_iter()
    .filter(|shown| *shown)
    .count();
    let text_side = text_side.children(note_inline);
    let served = shown
        .served_by
        .as_ref()
        .map(|served| served_by(s, shown, served, frozen));
    let (served_beside, served_below) = if inside {
        (None, served)
    } else {
        (served, None)
    };
    let controls = row()
        .gap(S12)
        .center_y()
        .children(served_beside)
        .children(
            shown
                .delivery
                .as_ref()
                .map(|choice| held(delivery(s, shown, choice), frozen)),
        )
        .children(delivery_room(s, shown).filter(|_| inside))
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
    // Keep the choices by the title of a long stack, but centre them on a
    // short stack. A title without any details reads across to the controls.
    let face = row().w_full().min_w(0.).gap(S12);
    let face = match details {
        0 => face.items_baseline(),
        1 | 2 => face.center_y(),
        _ => face.items_start(),
    };
    let drawn = col()
        .key(control_key(&shown.item, "row"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S16)
        .py(S12)
        .fill(fill)
        .child(
            face.child(el().self_start().pt(1.).child(check))
                .child(text_side)
                .child(controls),
        )
        .children(served_below.map(|served| served.pl(CHECK_ROOM)))
        .children(note_below.map(|note| note.pl(CHECK_ROOM)))
        .children(
            (!shown.tool_rows.is_empty() || shown.tools_unread).then(|| tools(s, shown, frozen)),
        );
    if shown.check == Check::Absent {
        drawn
            .role("group")
            .label(format!("{}, always on", shown.title))
    } else if inside && shown.changed {
        marked(s, drawn, TITLE_LINE)
    } else {
        drawn
    }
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

/// The room those choices will take beside a capability that is off, which has
/// none yet. Left out, they would push its words into another line as it is
/// switched on, and every row under it down.
fn delivery_room(s: &App, shown: &Row) -> Option<El> {
    let gets_one =
        shown.item.kind == Kind::Capability && shown.checkable && shown.delivery.is_none();
    gets_one.then(|| {
        let choice = rules::DeliveryChoice {
            picked: None,
            allowed: [true; DELIVERIES.len()],
        };
        delivery(s, shown, &choice)
            .key(control_key(&shown.item, "delivery-room"))
            .inert()
            .a11y_hidden()
            .opacity(0.)
    })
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
            .radius(RADIUS_CHIP)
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
        .radius(RADIUS_CARD)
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
/// Before a hire there is no section.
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
            .child(rounded(
                card(s, rows.iter().map(|shown| worker_row(s, shown))),
                true,
            )),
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
