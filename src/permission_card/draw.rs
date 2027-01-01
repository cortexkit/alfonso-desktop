//! How the card looks. Every place here is in points from the card's top left
//! corner.

use alfonso_core::permission_card as rules;
use rune::{Cx, El, Icon, TextStyle, col, el, icon, row, text};

use super::{Card, dismiss, offer, pressing, show_in_finder};
use crate::icons;
use crate::palette::PermissionCard as Colours;
use crate::state::App;
use crate::ui::scale::{S6, S10};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD};

/// The keys of the card's two controls and of what stands in place of the
/// tile when the file changed.
pub(super) const TILE: &str = "permission-card-file";
pub(super) const CLOSE: &str = "permission-card-close";
pub(super) const CHANGED: &str = "permission-card-changed";

/// Every border is this wide and takes room inside what it surrounds.
const EDGE: f32 = 1.;
/// The card's corners.
pub(super) const RADIUS: f32 = 19.5;

/// Where the words start, and where what follows a question starts.
const LEFT: f32 = 18.;
const ANSWERS_LEFT: f32 = 89.;
/// How far right the words may go. The longest line, the one about
/// Reminders, comes to about 300 in the system's font.
const RIGHT: f32 = 308.;

/// The tile: its place and size with its border.
pub(super) const TILE_AT: (f32, f32) = (15.5, 49.5);
pub(super) const TILE_SIZE: (f32, f32) = (287., 51.);
const TILE_RADIUS: f32 = 11.5;
const ICON_AT: (f32, f32) = (26., 60.);
pub(super) const ICON: f32 = 30.;
/// The mark that stands in for a program's icon where the system gives none.
const PLAIN_ICON: f32 = 24.;
const NAME_LEFT: f32 = 65.;
/// The grip: two columns of three dots.
const DOTS_AT: (f32, f32) = (279., 68.);
const DOT: f32 = 3.;
const DOT_STEP: f32 = 6.;
/// The room between the end of a long name and the grip.
const BEFORE_DOTS: f32 = 8.;
/// Rune starts a drag once the pointer is further than this from where it
/// was pressed, so 4 points already start one.
const DRAG_STARTS: f32 = 3.99;

/// The ×: the room that takes its press, and its disc within.
const CLOSE_AT: (f32, f32) = (277., 14.);
const CLOSE_ROOM: f32 = 26.;
const DISC: f32 = 22.8;
const DISC_AT: (f32, f32) = (1.6, 1.85);

const TITLE: f32 = 16.;
const NAME: f32 = 15.;
const LINE: f32 = 13.;
const LAST: f32 = 12.;
const SENTENCE_LINE: f32 = 18.;

/// The lines the words stand on.
const TITLE_BASE: f32 = 32.5;
const NAME_BASE: f32 = 80.;
const LISTED_BASE: f32 = 126.5;
const MISSING_BASE: f32 = 146.5;
const LAST_BASE: f32 = 177.;
const BEFORE_LAST_BASE: f32 = LAST_BASE - SENTENCE_LINE;

const RING: f32 = 2.;

/// The cross on the ×'s disc, in the disc's own size.
static CROSS: Icon = Icon {
    name: "permission-card-cross",
    view: DISC,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"><path d="M7.55 7.55 15.25 15.25M15.25 7.55 7.55 15.25" /></g>"#,
};

/// Puts `child` at a place counted from the outer corner of what it is in,
/// whose border takes the first point.
fn at(child: El, (x, y): (f32, f32)) -> El {
    child.absolute(x - EDGE, y - EDGE)
}

/// One line of words, standing on `base`, a height counted from the same
/// corner as `left`.
fn line(words: &str, size: f32, weight: f32, left: f32, base: f32) -> El {
    // Rune centres a font's ascent and descent in the line's box. In the
    // system's font that puts the line the letters stand on 0.356 of the size
    // below the middle of the box.
    let height = (size * 1.25).ceil();
    let top = base - height / 2. - 0.356 * size;
    let words = text(words.to_owned())
        .font(TextStyle::new(size, weight).lh(height))
        .truncate();
    at(words, (left, top))
}

pub(super) fn card(card: &Card, cx: &mut Cx<App>, palette: &crate::palette::Palette) -> El {
    let colours = Colours::colours(palette);
    cx.focus_ring(RING, RING, colours.accent);
    let handoff = &card.handoff;
    let title = card.guide.heading(handoff.feature);
    let question = |words, base| line(words, LINE, SEMIBOLD, LEFT, base).color(colours.accent);
    let answer = |words: &str, base| {
        line(words, LINE, REGULAR, ANSWERS_LEFT, base)
            .max_w(RIGHT - ANSWERS_LEFT)
            .color(colours.ink)
    };
    let body = el()
        .key("permission-card")
        .w_full()
        .h_full()
        .fill(colours.sheet)
        .radius(RADIUS)
        .border(EDGE, colours.edge)
        .border_layout()
        // The bare parts of the card move its window.
        .window_drag()
        .instant_changes()
        .child(
            line(title, TITLE, SEMIBOLD, LEFT, TITLE_BASE)
                .role("heading")
                .color(colours.ink),
        )
        .child(if card.changed {
            changed(&colours)
        } else {
            tile(card, &colours)
        });
    #[cfg(target_os = "macos")]
    let body = body.on_mount(super::carrier::mount);
    if card.guide == rules::Guide::Listed {
        let screen_recording =
            handoff.permission == subc_client_rs::PermissionSetupPermission::ScreenRecording;
        let done_base = if screen_recording {
            BEFORE_LAST_BASE
        } else {
            LAST_BASE
        };
        return body
            .children(
                (!card.changed).then(|| {
                    line(rules::TURN_ON, LINE, REGULAR, LEFT, LISTED_BASE).color(colours.ink)
                }),
            )
            .child(line(rules::DONE, LAST, REGULAR, LEFT, done_base).color(colours.ink_2))
            .children(screen_recording.then(|| {
                line(
                    "You can close macOS’s other window.",
                    LAST,
                    REGULAR,
                    LEFT,
                    LAST_BASE,
                )
                .color(colours.ink_2)
            }))
            .child(close(&colours));
    }
    if card.guide != rules::Guide::List {
        let body = if card.changed {
            body
        } else {
            let steps = col().w(rules::SIZE.0 as f32 - 2. * LEFT).gap(S10).children(
                card.guide.steps().iter().enumerate().map(|(index, step)| {
                    row()
                        .w_full()
                        .gap(S6)
                        .items_start()
                        .child(
                            text(format!("{}.", index + 1))
                                .font(TextStyle::new(LINE, SEMIBOLD).lh(SENTENCE_LINE))
                                .color(colours.accent)
                                .w(16.),
                        )
                        .child(
                            text(*step)
                                .font(TextStyle::new(LINE, REGULAR).lh(SENTENCE_LINE))
                                .color(colours.ink)
                                .grow(1.)
                                .min_w(0.)
                                .wrap(),
                        )
                }),
            );
            body.child(at(steps, (LEFT, 112.)))
        };
        return body.child(close(&colours));
    }
    let missing = rules::when_missing(handoff.feature, handoff.permission, handoff.is_app());
    body.child(question(rules::LISTED, LISTED_BASE))
        .child(answer(rules::TURN_ON, LISTED_BASE))
        // A program that changed has no file to drag any more.
        .children((!card.changed).then(|| question(rules::MISSING, MISSING_BASE)))
        .children((!card.changed).then(|| answer(&missing, MISSING_BASE)))
        .child(line(rules::DONE, LAST, REGULAR, LEFT, LAST_BASE).color(colours.ink_2))
        // After the tile, so that Tab reaches the program first.
        .child(close(&colours))
}

/// The program, to drag into the list or to press to see its file in Finder.
fn tile(card: &Card, colours: &Colours) -> El {
    let handoff = &card.handoff;
    let within = |(x, y): (f32, f32)| (x - TILE_AT.0, y - TILE_AT.1);
    let picture = match &card.icon {
        Some(pixels) => el().size(ICON, ICON).pixels(pixels),
        None => {
            let mark = icon(&icons::SQUARE_TERMINAL, PLAIN_ICON).color(colours.ink);
            col().size(ICON, ICON).center().child(mark)
        }
    };
    let draggable = card.guide.draggable(handoff.permission);
    let name = if draggable && card.guide == rules::Guide::List {
        line(
            handoff.name(),
            NAME,
            MEDIUM,
            NAME_LEFT - TILE_AT.0,
            NAME_BASE - TILE_AT.1,
        )
        .max_w(DOTS_AT.0 - BEFORE_DOTS - NAME_LEFT)
    } else {
        // The person has to match this name in System Settings, so it stands
        // whole, on two lines where it needs them.
        let room = if draggable {
            DOTS_AT.0 - BEFORE_DOTS - NAME_LEFT
        } else {
            TILE_SIZE.0 - (NAME_LEFT - TILE_AT.0) - BEFORE_DOTS
        };
        let label = text(handoff.name().to_owned())
            .font(TextStyle::new(NAME, MEDIUM).lh(SENTENCE_LINE))
            .color(colours.ink)
            .w_full()
            .wrap();
        at(
            row()
                .center_y()
                .w(room)
                .h(TILE_SIZE.1 - 2. * EDGE)
                .child(label),
            (NAME_LEFT - TILE_AT.0, EDGE),
        )
    }
    .color(colours.ink)
    .a11y_hidden();
    let tile = el()
        .key(TILE)
        .size(TILE_SIZE.0, TILE_SIZE.1)
        .fill(colours.tile)
        .radius(TILE_RADIUS)
        .border(EDGE, colours.tile_edge)
        .border_layout()
        .role("button")
        .label(rules::tile_label(
            handoff.name(),
            handoff.permission,
            card.guide,
        ))
        .help(rules::tile_help(handoff.name()))
        .focusable(true)
        .on_pressing_change(pressing)
        .on_press(show_in_finder)
        .child(at(picture.a11y_hidden(), within(ICON_AT)))
        .child(name);
    let tile = if draggable {
        let dots = (0..2).flat_map(|x| (0..3).map(move |y| (x as f32, y as f32)));
        tile.drag_out(offer)
            .drag_threshold(DRAG_STARTS)
            .children(dots.map(|(x, y)| {
                let dot = el().size(DOT, DOT).radius(DOT / 2.).fill(colours.accent);
                let (left, top) = (DOTS_AT.0 + x * DOT_STEP, DOTS_AT.1 + y * DOT_STEP);
                at(dot, within((left, top)))
            }))
    } else {
        tile
    };
    at(tile, TILE_AT)
}

/// What stands in the tile's place once the file is no longer the one that
/// was checked.
fn changed(colours: &Colours) -> El {
    let words = text(rules::CHANGED)
        .font(TextStyle::new(LINE, REGULAR).lh(SENTENCE_LINE))
        .color(colours.ink)
        .wrap()
        .w_full();
    let place = row()
        .key(CHANGED)
        .w(TILE_SIZE.0 - 2. * (LEFT - TILE_AT.0))
        .h(TILE_SIZE.1)
        .center_y()
        .child(words);
    at(place, (LEFT, TILE_AT.1))
}

fn close(colours: &Colours) -> El {
    let disc = el()
        .absolute(DISC_AT.0, DISC_AT.1)
        .size(DISC, DISC)
        .radius(DISC / 2.)
        .fill(colours.close)
        .child(icon(&CROSS, DISC).color(colours.close_mark));
    let close = el()
        .key(CLOSE)
        .size(CLOSE_ROOM, CLOSE_ROOM)
        .radius(CLOSE_ROOM / 2.)
        .role("button")
        .label(rules::CLOSE)
        .focusable(true)
        .on_press(dismiss)
        .child(disc.a11y_hidden());
    at(close, CLOSE_AT)
}
