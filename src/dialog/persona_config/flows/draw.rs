//! The Flows tab uses one virtual list for all sections. Each row paints its
//! own slice of the card so Rune can build just the rows near the viewport.

use std::borrow::Cow;
use std::rc::Rc;

use alfonso_core::panes::details_dialog::flows::{TURN_OFF, TURN_ON, switch_label};
use alfonso_core::panes::persona_config::Check;
use alfonso_core::panes::persona_config::copies::words::Glyph;
use alfonso_core::panes::persona_config::copies::{Home, SwitchState};
use rune::{Color, Cursor, El, GrowthSpec, KeyEvent, TextStyle, Tx, col, el, row, text};

use super::{
    CopyLine, Declaration, Entry, GroupHead, Heading, Kind, OPEN_IN_FLOWS, Part, Place, ROWS,
    SAVE_FIRST, Shared, Toggle, arrow_key, check_key, check_label, copy_key, copy_label, count_key,
    group_count_key, install_key, listed, open_in_flows, open_key, outcome_key, outcome_words,
    press_key, press_switch, show_copy, switch_identity_key, switch_key, turn_copy, turn_group,
    turn_section,
};
use crate::dialog::BODY_TAB;
use crate::dialog::details::window::cards::{TITLE_LINE, marked};
use crate::dialog::persona_config::draw::{CHECK_ROOM, card_slice, check_glyph, checkbox, held};
use crate::dialog::persona_config::{Opened, frozen, install, toggle};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    FLOW_CHEVRON, FLOW_DISCLOSURE_INSET, FLOW_FACT_LABEL_WIDTH, FLOW_GLYPH_ICON, FLOW_GLYPH_TILE,
    FLOW_HEADING, FLOW_ITEM_GAP, FLOW_ITEM_PAD_Y, FLOW_KIND_INSET, FLOW_KIND_NAME_WIDTH,
    FLOW_KIND_PAD_Y, FLOW_SECONDARY, FLOW_TITLE, FLOW_TRIGGER, FLOW_WHEN_WIDTH, RADIUS_CARD, S2,
    S4, S6, S8, S10, S12, S16, S24,
};

/// A flow row approximates the average height with disclosures open.
/// Too low an estimate makes Rune build rows beyond the overscan area.
const ESTIMATE: f32 = 60.;
/// How far beyond the panel's viewport Rune keeps items built, in
/// viewports, and how near the viewport may come to the end of those before
/// it builds more.
pub(crate) const OVERSCAN: f32 = 0.5;
const EDGE: f32 = 0.25;

/// Words that wrap to as many lines as they take.
fn words(value: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(value.into()).font(style).color(ink).min_w(0.).wrap()
}

/// The shown tab's list for the page `opened`: every item Rune builds near
/// sight from what the draw gathered, the arrows moving among the rows.
pub(in crate::dialog::persona_config) fn list(s: &InWindow, opened: &Opened) -> El {
    let listed = listed(s, opened);
    let window = s.id();
    let entries = listed.entries;
    let (keys, keyed) = (entries.clone(), entries.clone());
    let focus = listed.focus;
    let name: Rc<str> = listed.name.into();
    let opening: Rc<str> = listed.opening.into();
    let frozen = frozen(s, opened);
    let inside = opened.inside();
    col()
        .key(ROWS)
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| arrow_key(s, &keyed, ev, tx))
        .virtual_rows(
            entries.len(),
            ESTIMATE,
            move |_: &App, i| Cow::Owned(keys[i].key.clone()),
            // Rune builds the items in sight later, handing each the app.
            move |s: &App, i| {
                let drawn = Drawn {
                    focus: &focus,
                    name: &name,
                    opening: &opening,
                    frozen,
                    inside,
                };
                item(&InWindow::new(s, window), &entries[i], &drawn)
            },
        )
        .virtual_overscan(OVERSCAN, EDGE)
}

/// What every item of one list is drawn with besides its entry.
struct Drawn<'a> {
    /// Which control of the list last held the keyboard.
    focus: &'a Shared<Option<String>>,
    /// The Alfonso's name.
    name: &'a Rc<str>,
    /// The page's opening, which a press on a copy's link to the Flows
    /// place keeps.
    opening: &'a Rc<str>,
    /// Whether the last read of what the Alfonso is made of failed, so no
    /// check takes a press.
    frozen: bool,
    /// The list stands on a page of the details' window.
    inside: bool,
}

/// One item: a heading, or the part of a card one row covers. The control
/// in it that takes the keyboard is remembered, so Tab from the strip goes
/// back to it after another tab was shown.
fn item(s: &InWindow, entry: &Entry, drawn: &Drawn<'_>) -> El {
    let name = &**drawn.name;
    let drawn_el = match &entry.part {
        Part::Heading(heading) => heading_item(s, heading, entry.place),
        Part::Group(head) => piece(s, entry.place, None, group(s, &entry.key, head)),
        Part::Copy(copy) => piece(s, entry.place, None, copy_row(s, &entry.key, copy, name)),
        Part::Facts(copy) => piece(s, entry.place, None, facts(s, copy, name, drawn.opening)),
        Part::Kind(kind) => {
            let row = changed(s, kind, drawn, kind_row(s, kind, drawn), KIND_LINE);
            piece(s, entry.place, fill(s, kind), row)
        }
        Part::Choice(kind) => {
            let row = changed(s, kind, drawn, choice_row(s, kind, drawn), TITLE_LINE);
            piece(s, entry.place, fill(s, kind), row)
        }
        Part::Declaration(declared) => {
            piece(s, entry.place, None, declaration_row(s, declared, name))
        }
        Part::Notice {
            words: line,
            danger,
            ..
        } => {
            let ink = if *danger {
                s.palette.danger
            } else {
                s.palette.ink_3
            };
            piece(
                s,
                entry.place,
                None,
                col().w_full().min_w(0.).px(S16).py(S12).child(words(
                    line.clone(),
                    FLOW_SECONDARY,
                    ink,
                )),
            )
        }
    };
    let controls = entry.controls();
    if controls.is_empty() {
        return drawn_el;
    }
    let focus = drawn.focus.clone();
    drawn_el.on_focus_within_change(move |_: &mut App, within, tx: &mut Tx| {
        let Some(focused) = tx.focused() else { return };
        if within && controls.iter().any(|control| control == focused) {
            focus.replace(Some(focused.to_owned()));
        }
    })
}

/// The middle of the first line of a kind's row inside its group.
const KIND_LINE: f32 = FLOW_KIND_PAD_Y + 9.;

/// `row` with the dot of a changed one, in the details' window; `line` is the
/// middle of its first line.
fn changed(s: &App, kind: &Kind, drawn: &Drawn<'_>, row: El, line: f32) -> El {
    if drawn.inside && kind.row.changed {
        marked(s, row, line)
    } else {
        row
    }
}

/// The fill of a row the person changed: the changed rows of the other
/// tabs' look.
fn fill(s: &App, kind: &Kind) -> Option<Color> {
    let p = &s.palette;
    if kind.row.refused {
        Some(p.danger.alpha(0.08))
    } else if kind.row.changed {
        Some(p.picked_wash)
    } else {
        None
    }
}

/// The part of a section's card one row covers, its rule starting where
/// the rows' words do, after the room for their checks.
fn piece(s: &App, place: Place, fill: Option<Color>, inner: El) -> El {
    card_slice(s, place, S16 + CHECK_ROOM, fill, inner)
}

/// The arrow beside what opens and closes.
fn chevron(s: &App, open: bool) -> El {
    icon(
        if open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        },
        FLOW_CHEVRON,
        s.palette.ink_3,
    )
    .a11y_hidden()
}

/// A section's heading: its arrow, title and count, and for Active the
/// split of its count. A press opens or closes the section.
fn heading_item(s: &App, heading: &Heading, place: Place) -> El {
    let p = &s.palette;
    let section = heading.section;
    let mut label = heading.title.clone();
    if let Some(count) = &heading.count {
        label = format!("{label}, {count}");
    }
    if let Some(split) = &heading.split {
        label = format!("{label}, {split}");
    }
    let control = row()
        .key(press_key(&super::section_key(section)))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S4)
        .center_y()
        .role("button")
        .label(label)
        .expanded(heading.open)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .child(chevron(s, heading.open))
        .child(
            text(heading.title.clone())
                .font(FLOW_HEADING)
                .color(p.ink)
                .a11y_hidden()
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(heading.count.clone().map(|count| {
            text(count)
                .font(FLOW_SECONDARY)
                .color(p.ink_3)
                .a11y_hidden()
        }))
        .children(heading.split.clone().map(|split| {
            row().grow(1.).min_w(0.).justify_end().child(
                text(split)
                    .font(FLOW_SECONDARY)
                    .color(p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            )
        }));
    col()
        .w_full()
        .min_w(0.)
        .pb(if heading.open {
            S8
        } else if place.end {
            S24
        } else {
            0.
        })
        .child(crate::ui::pressable(control, move |s, tx| {
            turn_section(s, section, tx);
        }))
}

/// A count of active copies, in the colour of what is on; a press shows
/// the first of them.
fn count_control(s: &App, key: String, of: &str, count: &super::Count) -> El {
    let p = &s.palette;
    let words_el = text(count.words.clone())
        .font(FLOW_SECONDARY)
        .color(p.ok)
        .nowrap();
    let Some(first) = count.first.clone() else {
        return words_el.key(key);
    };
    let words_el = words_el.a11y_hidden();
    crate::ui::pressable(
        row()
            .key(key)
            .role("button")
            .label(format!("{of}, {}", count.words))
            .focusable(true)
            .tab_index(BODY_TAB)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .child(words_el),
        move |s, tx| show_copy(s, &first, tx),
    )
}

/// A kind group's heading in Available: its arrow, title, count of kinds
/// and the line under it, a press opening or closing it; and while it is
/// closed, its active copies, a press on which shows the first.
fn group(s: &App, key: &str, head: &GroupHead) -> El {
    let p = &s.palette;
    let which = head.group;
    let mut label = format!("{}, {}", head.title, head.count);
    if let Some(about) = &head.about {
        label = format!("{label}, {about}");
    }
    let toggle_area = row()
        .key(press_key(key))
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(FLOW_ITEM_GAP)
        .center_y()
        .role("button")
        .label(label)
        .expanded(head.open)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .child(chevron(s, head.open))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .child(
                    row()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(text(head.title).font(FLOW_TITLE).color(p.ink).nowrap())
                        .child(
                            text(head.count.clone())
                                .font(FLOW_SECONDARY)
                                .color(p.ink_3)
                                .nowrap(),
                        ),
                )
                .children(
                    head.about
                        .clone()
                        .map(|about| words(about, FLOW_SECONDARY, p.ink_3)),
                ),
        );
    row()
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S12)
        .gap(FLOW_ITEM_GAP)
        .center_y()
        .child(crate::ui::pressable(toggle_area, move |s, tx| {
            turn_group(s, which, tx);
        }))
        .children(
            head.active
                .as_ref()
                .map(|count| count_control(s, group_count_key(which), head.title, count)),
        )
}

/// The tile and sign before a copy: a clock for a schedule, a bell for a
/// reminder, a pulse for events, a neutral ring where nothing says; a
/// paused copy shows the pause sign, and a copy that isn't active shows
/// its sign quieter. The words beside it say the same.
fn glyph_tile(s: &App, copy: &CopyLine) -> El {
    let p = &s.palette;
    let (sign, hue) = match copy.words.glyph {
        Glyph::Clock => (&icons::CLOCK, p.info),
        Glyph::Bell => (&icons::BELL, p.warn),
        Glyph::Pulse => (&icons::ACTIVITY, p.hues.magenta.color()),
        Glyph::Neutral => (&icons::CIRCLE_DASHED, p.ink_3),
    };
    let (sign, ink) = match copy.home {
        Home::Active => (sign, hue),
        Home::Paused => (&icons::CIRCLE_PAUSE, p.ink_3),
        Home::Approval | Home::OnHold | Home::Off | Home::Attention | Home::History => {
            (sign, p.ink_3)
        }
    };
    row()
        .size(FLOW_GLYPH_TILE, FLOW_GLYPH_TILE)
        .center()
        .radius(RADIUS_CARD)
        .fill(ink.alpha(0.10))
        .a11y_hidden()
        .child(icon(sign, FLOW_GLYPH_ICON, ink))
}

/// A copy's row: its sign, its title and where it comes from, when it runs
/// and how often (or, needing attention, why), and the arrow that opens
/// its disclosure. A press opens or closes it.
fn copy_row(s: &InWindow, key: &str, copy: &CopyLine, name: &str) -> El {
    let p = &s.palette;
    let words_of = &copy.words;
    let active = copy.home == Home::Active;
    let title_ink = if active { p.ink } else { p.ink_2 };
    let title = if words_of.id_title {
        words(words_of.title.clone(), FLOW_SECONDARY, title_ink).wrap_anywhere()
    } else {
        words(words_of.title.clone(), FLOW_TITLE, title_ink)
    };
    let (second, second_ink) = match copy.reason {
        Some(reason) if copy.home == Home::History => (Some(reason), p.ink_2),
        Some(reason) => (Some(reason), p.page_warning),
        None => (words_of.cadence.or(words_of.ends), p.ink_3),
    };
    let when_ink = if active { p.ink } else { p.ink_2 };
    let when = col()
        .w(FLOW_WHEN_WIDTH)
        .min_w(0.)
        .shrink()
        .gap(S2)
        .children(words_of.when.clone().map(|when| {
            if active {
                words(when, FLOW_TRIGGER, when_ink)
            } else {
                words(when, FLOW_SECONDARY, when_ink)
            }
        }))
        .children(second.map(|second| words(second, FLOW_SECONDARY, second_ink)));
    let id = copy.id.clone();
    let padding = if copy.home == Home::Paused {
        S12
    } else {
        FLOW_ITEM_PAD_Y
    };
    let mut before;
    let spoken = if let Some(face) = super::copy_face(s, &copy.id) {
        before = copy.clone();
        if let Some(toggle) = &mut before.toggle {
            toggle.switch.state = face.drawn.switch.state;
        }
        before.outcome = Some(face.drawn.switch.state);
        copy_label(&before, name)
    } else {
        copy_label(copy, name)
    };
    let control = row()
        .key(press_key(key))
        .w_full()
        .min_w(0.)
        .px(S16)
        .pt(padding)
        .pb(if copy.open { S12 } else { padding })
        .gap(FLOW_ITEM_GAP)
        .center_y()
        .role("button")
        .label(spoken)
        .expanded(copy.open)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .child(glyph_tile(s, copy))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .child(title)
                .children(
                    words_of
                        .source
                        .clone()
                        .map(|source| words(source, FLOW_SECONDARY, p.ink_3)),
                )
                .children(
                    copy.catalog_words
                        .map(|status| words(status, FLOW_SECONDARY, p.ink_3)),
                ),
        )
        .child(when)
        .child(chevron(s, copy.open));
    crate::ui::pressable(control, move |s, tx| turn_copy(s, &id, tx))
}

/// Show the selected copy's details and link to Flows. Several copies can
/// share a switch; show it and its last result only on the designated row.
fn facts(s: &InWindow, copy: &CopyLine, name: &str, opening: &Rc<str>) -> El {
    let p = &s.palette;
    let mut shown = col()
        .ml(FLOW_DISCLOSURE_INSET)
        .min_w(0.)
        .gap(S6)
        .child(el().h(1.).fill(p.rule).a11y_hidden());
    for fact in &copy.words.facts {
        shown = shown.child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .child(
                    text(fact.label)
                        .font(FLOW_SECONDARY)
                        .color(p.ink_3)
                        .w(FLOW_FACT_LABEL_WIDTH)
                        .wrap(),
                )
                .child(
                    words(fact.value.clone(), FLOW_SECONDARY, p.ink)
                        .grow(1.)
                        .shrink()
                        .wrap_anywhere(),
                ),
        );
    }
    let controls = row()
        .w_full()
        .min_w(0.)
        .pt(S4)
        .gap(S12)
        .center_y()
        .children(
            copy.toggle
                .as_ref()
                .map(|toggle| switch_control(s, toggle, &copy.words.title)),
        )
        .child(open_link(s, copy, opening));
    let outcome = copy.switch_state().and_then(|(state, carries)| {
        let face = super::copy_face(s, &copy.id);
        let state = face.map_or(state, |face| face.drawn.switch.state);
        outcome_line(s, state, carries, name, outcome_key(&copy_key(&copy.id)))
            .map(|line| line.opacity(if face.is_some() { 0.55 } else { 1. }))
    });
    col()
        .w_full()
        .min_w(0.)
        .px(S16)
        .pb(FLOW_ITEM_PAD_Y)
        .child(shown.child(controls).children(outcome))
}

/// A declaration's Turn off or Turn on: a press sends it, while core says
/// it may; greyed while its last press is on its way or waits for the
/// persona list. A screen reader hears what it does to which flow. The
/// switch stands inside an element keyed by its whole identity
/// ([`switch_identity_key`]), so a pointer held on it while that changes
/// lets go on nothing.
fn switch_control(s: &InWindow, toggle: &Toggle, title: &str) -> El {
    let p = &s.palette;
    let switch = &toggle.switch;
    let rest = if switch.request.clear {
        TURN_ON
    } else {
        TURN_OFF
    };
    let face = super::switch_face(s, toggle);
    let on = switch.pressable && face.is_none();
    let pending = "Saving…";
    let reserve = action::longer_label(rest, pending, Weight::Plain, Size::Compact);
    let words = face.map_or(rest, |face| face.wait.words(rest, pending));
    let control = if face.is_some() {
        action::waiting_face(p, reserve, words, Weight::Plain, Size::Compact, 240.).0
    } else {
        action::reserved_face(p, words, reserve, Weight::Plain, Size::Compact, 240., on)
            .0
            .focusable(on)
            .disabled(!on)
            .keyboard_focus_only()
            .press_on_return()
    };
    let control = control
        .key(switch_key(&switch.host))
        .label(switch_label(words, title))
        .focus_on_press()
        .tab_index(BODY_TAB);
    let control = if on {
        let drawn = toggle.clone();
        crate::ui::pressable(control, move |s, tx| {
            press_switch(s, &drawn, tx);
        })
    } else {
        control
    };
    let drawn = face.map_or(toggle, |face| &face.drawn);
    row().key(switch_identity_key(drawn)).child(control)
}

/// How a declaration's switch's last press went, on a row of the
/// declaration, where there is something to say.
fn outcome_line(s: &App, state: SwitchState, carries: bool, name: &str, key: String) -> Option<El> {
    let (said, failed) = outcome_words(state, carries, name)?;
    let ink = if failed {
        s.palette.danger
    } else {
        s.palette.ink_3
    };
    Some(words(said, FLOW_SECONDARY, ink).key(key))
}

/// The link that opens the copy in the Flows place, closing the page.
/// While the page holds something unsaved it takes no press and says why;
/// it stays a stop for the keyboard, so a screen reader hears that too.
fn open_link(s: &App, copy: &CopyLine, opening: &Rc<str>) -> El {
    let p = &s.palette;
    let blocked = copy.unsaved;
    let mut link = row()
        .key(open_key(&copy.id))
        .role("link")
        .label(OPEN_IN_FLOWS)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .center_y()
        .cursor(if blocked {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .child(
            text(OPEN_IN_FLOWS)
                .font(FLOW_SECONDARY)
                .color(if blocked { p.ink_3 } else { p.link_ink })
                .nowrap(),
        );
    if blocked {
        link = link.aria_disabled(true).description(SAVE_FIRST);
    }
    let (opening, id) = (opening.clone(), copy.id.clone());
    crate::ui::pressable(link, move |s, tx| open_in_flows(s, &opening, &id, tx))
}

/// The check at the end of a kind's row: the lock of a kind the persona
/// requires, or the check the person presses. Either says its state to a
/// screen reader.
fn kind_check(s: &App, kind: &Kind, frozen: bool) -> El {
    let label = check_label(kind);
    if kind.row.check == Check::Locked {
        return row()
            .key(check_key(kind))
            .role("checkbox")
            .label(label)
            .checked(true)
            .disabled(true)
            .child(check_glyph(s, Check::Locked));
    }
    let item = kind.row.item.clone();
    let check = checkbox(
        s,
        check_key(kind),
        label,
        kind.row.check,
        kind.row.checkable,
        move |s, tx| toggle(s, &item, tx),
    );
    held(check, frozen && kind.row.checkable)
}

/// The Catalog's install for the module a flow needs.
fn install_control(s: &App, kind: &Kind) -> Option<El> {
    kind.row.install.as_ref()?;
    let p = &s.palette;
    Some(crate::ui::pressable(
        action::button(
            p,
            alfonso_core::panes::persona_config::INSTALL,
            Weight::Plain,
            Size::Compact,
            true,
        )
        .key(install_key(kind))
        .tab_index(BODY_TAB),
        move |s, tx| install(s, alfonso_core::panes::persona_config::Tab::Flows, tx),
    ))
}

/// The ability a row's automation comes with, which is why its check is
/// locked.
fn comes_with(s: &App, kind: &Kind) -> Option<El> {
    let ability = kind.comes_with.clone()?;
    Some(words(ability, FLOW_SECONDARY, s.palette.ink_3))
}

/// Why a row can't be checked here, under its words.
fn note(s: &App, kind: &Kind) -> Option<El> {
    let note = kind.row.note.as_ref()?;
    Some(words(
        note.text.clone(),
        FLOW_SECONDARY,
        s.palette.page_warning,
    ))
}

/// A kind inside its group, or in Off: its name, its package where that
/// differs, its active copies, its declaration's switch where this row
/// carries it, and its check or lock.
fn kind_row(s: &InWindow, kind: &Kind, drawn: &Drawn<'_>) -> El {
    let p = &s.palette;
    let title = kind.row.title.clone();
    col()
        .w_full()
        .min_w(0.)
        .pl(FLOW_KIND_INSET)
        .pr(S16)
        .py(FLOW_KIND_PAD_Y)
        .gap(S2)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .center_y()
                .child(
                    words(title.clone(), FLOW_TRIGGER, p.ink)
                        .w(FLOW_KIND_NAME_WIDTH)
                        .shrink(),
                )
                .child(
                    words(
                        kind.package.clone().unwrap_or_default(),
                        FLOW_SECONDARY,
                        p.ink_3,
                    )
                    .grow(1.)
                    .shrink()
                    .wrap_anywhere()
                    .a11y_hidden(),
                )
                .children(
                    kind.active
                        .as_ref()
                        .map(|count| count_control(s, count_key(kind), &title, count)),
                )
                .children(install_control(s, kind))
                .children(
                    kind.toggle
                        .as_ref()
                        .map(|toggle| switch_control(s, toggle, &title)),
                )
                .children((!kind.catalog).then(|| kind_check(s, kind, drawn.frozen))),
        )
        .children(comes_with(s, kind))
        .children(note(s, kind))
        .children(
            kind.catalog_words
                .map(|status| words(status, FLOW_SECONDARY, p.ink_3)),
        )
        .children(toggle_outcome(s, kind.toggle.as_ref(), drawn.name))
}

/// How the switch `toggle` a row carries last went, where there is
/// something to say.
fn toggle_outcome(s: &InWindow, toggle: Option<&Toggle>, name: &str) -> Option<El> {
    let toggle = toggle?;
    let key = outcome_key(&switch_key(&toggle.switch.host));
    let face = super::switch_face(s, toggle);
    let state = face.map_or(toggle.switch.state, |face| face.drawn.switch.state);
    outcome_line(s, state, true, name, key)
        .map(|line| line.opacity(if face.is_some() { 0.55 } else { 1. }))
}

/// A choice the person may check: a Catalog flow ready to add, another
/// choice, or one this computer can't serve. Its check, its title with
/// its package and what it does, why it can't be checked, and the
/// Catalog's install.
fn choice_row(s: &InWindow, kind: &Kind, drawn: &Drawn<'_>) -> El {
    let p = &s.palette;
    let greyed = kind.row.check == Check::Greyed;
    let check = (!kind.catalog).then(|| {
        let item = kind.row.item.clone();
        let check = checkbox(
            s,
            check_key(kind),
            check_label(kind),
            kind.row.check,
            kind.row.checkable,
            move |s, tx| toggle(s, &item, tx),
        );
        held(check, drawn.frozen && kind.row.checkable)
    });
    let text_side = col()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(S2)
        .child(words(
            kind.row.title.clone(),
            FLOW_TITLE,
            if greyed { p.ink_3 } else { p.ink },
        ))
        .children(
            kind.package
                .clone()
                .map(|package| words(package, FLOW_SECONDARY, p.ink_3).wrap_anywhere()),
        )
        .children(
            kind.row
                .summary
                .clone()
                .map(|summary| words(summary, FLOW_SECONDARY, p.ink_3)),
        )
        .children(comes_with(s, kind))
        .children(
            kind.catalog_words
                .map(|status| words(status, FLOW_SECONDARY, p.ink_3)),
        );
    col()
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S12)
        .gap(S4)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(FLOW_ITEM_GAP)
                .center_y()
                .children(check)
                .child(text_side)
                .children(install_control(s, kind))
                .children(
                    kind.toggle
                        .as_ref()
                        .map(|toggle| switch_control(s, toggle, &kind.row.title)),
                ),
        )
        .children(note(s, kind).map(|note| note.pl(CHECK_ROOM)))
        .children(toggle_outcome(s, kind.toggle.as_ref(), drawn.name))
}

/// A declaration's own row: its title, its package where that differs,
/// where it stands, and its switch where this row carries it.
fn declaration_row(s: &InWindow, declared: &Declaration, name: &str) -> El {
    let p = &s.palette;
    let line = row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(
            words(declared.title.clone(), FLOW_TRIGGER, p.ink_2)
                .w(FLOW_KIND_NAME_WIDTH)
                .shrink(),
        )
        .child(
            words(
                if declared.title == declared.package {
                    String::new()
                } else {
                    declared.package.clone()
                },
                FLOW_SECONDARY,
                p.ink_3,
            )
            .grow(1.)
            .shrink()
            .wrap_anywhere(),
        )
        .child(
            text(declared.state)
                .font(FLOW_SECONDARY)
                .color(p.ink_3)
                .nowrap(),
        )
        .children(
            declared
                .toggle
                .as_ref()
                .map(|toggle| switch_control(s, toggle, &declared.title)),
        );
    col()
        .w_full()
        .min_w(0.)
        .pl(FLOW_KIND_INSET)
        .pr(S16)
        .py(FLOW_KIND_PAD_Y)
        .gap(S2)
        .child(line)
        .children(toggle_outcome(s, declared.toggle.as_ref(), name))
}
