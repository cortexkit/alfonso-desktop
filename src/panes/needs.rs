//! Draws the fleet's Asks pane from the cards and navigation core supplies.

use std::{cell::RefCell, collections::HashMap, path::Path};

mod seen;

use alfonso_core::panes::asks::CardFit;
use alfonso_core::panes::needs::{
    self as rules, Body, Card, Counts, Form, Group, Heading, Item, NeedsSettings, ReadState, Room,
    Switch, View,
};
use rune::{Cursor, El, Key, KeyEvent, Mods, ScrollFade, ScrollSpec, Tx, col, el, row};

use super::Drawn;
use crate::holder::pane_key;
use crate::palette::Palette;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{S4, S8};
use crate::ui::{BOLD, REGULAR, SEMIBOLD, avatar, kit, label};
use crate::views::Component;

const HEAD: f32 = 32.;
const GUTTER: f32 = 14.;
const END: f32 = 14.;
const CARD_GAP: f32 = 10.;
const CARD_Y: f32 = 10.;
const STRIP_GAP: f32 = 12.;
const FADE: f32 = 18.;

/// The saved choices, shared by every window and saved from the first
/// window's run; each pane keeps its own cursor and size in each window
/// ([`Views`]).
#[derive(Default)]
pub struct State {
    settings: NeedsSettings,
    /// Where the two choices are kept across launches. None in a window
    /// that saves nothing: a test, a run that only draws a screenshot, or
    /// a window a script drives.
    pub(crate) settings_file: Option<std::path::PathBuf>,
    pub(super) seen_replies: seen::SeenReplies,
}

/// Each pane's cursor and drawn size in one window, kept in the window's
/// `PaneViews`, so moving through the cards in one window leaves another
/// window's cursor where it was.
#[derive(Default)]
pub struct Views {
    cursors: HashMap<u64, rules::State>,
    /// Each pane's last-drawn size, which determines how arrow keys move.
    sizes: RefCell<HashMap<u64, [f32; 2]>>,
}

impl State {
    pub(crate) fn reply_seen(&self, id: &str, at: i64) -> bool {
        self.seen_replies.get(id).is_some_and(|seen| seen >= at)
    }

    #[cfg(test)]
    pub(crate) fn settings(&self) -> NeedsSettings {
        self.settings
    }

    /// The saved order of waiting asks, also used by the command list.
    pub(super) fn order(&self) -> alfonso_core::model::NeedsOrder {
        self.settings.order
    }

    pub fn load(&mut self, config: Option<&Path>) {
        self.seen_replies = seen::SeenReplies::load(config);
        let Some(config) = config else { return };
        let read = |name| std::fs::read(config.join(name)).ok();
        self.settings = read(rules::SETTINGS_FILE)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
    }
}

impl Views {
    /// The card pane `pane`'s keys or a press reached, for tests of what
    /// reaches the pane.
    #[cfg(test)]
    pub(crate) fn picked(&self, pane: u64) -> Option<usize> {
        self.cursors.get(&pane).and_then(rules::State::index)
    }

    /// The size `pane` was last drawn at, or a short pane's before its
    /// first layout.
    fn size(&self, pane: u64) -> [f32; 2] {
        self.sizes
            .borrow()
            .get(&pane)
            .copied()
            .unwrap_or([0., 300.])
    }
}

fn room(size: [f32; 2]) -> Room {
    Room {
        size,
        head: HEAD,
        end: END,
        gutter: GUTTER,
        gap: CARD_GAP,
        card_y: CARD_Y,
    }
}

fn shown(s: &App, which: impl Which, pane: u64, size: [f32; 2]) -> View {
    let cursors = &s.windows.get(which).panes.needs.cursors;
    rules::shown(
        &s.model,
        s.panes.needs.settings,
        cursors.get(&pane).unwrap_or(&rules::State::default()),
        room(size),
        ReadState::asks(&s.data.asks),
    )
}

pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let own = &s.window().panes.needs;
    if let Some(size) = super::room(pane) {
        own.sizes.borrow_mut().insert(pane, size);
    }
    let view = shown(s, s.id(), pane, own.size(pane));
    if let Some(notice) = view.notice {
        return Some(super::notice(s, pane, Component::Needs, &notice));
    }
    let p = &s.palette;
    let viewport = viewport(pane);
    let body = match (view.empty, view.body) {
        (_, Body::Counts(counts)) => return Some(counts_strip(s, counts)),
        // Nothing waits on the person: the empty look in place of the
        // cards, inside the pane's gutters and its padding at the end, or
        // its one line where the pane is too short for it.
        (Some(empty), _) => {
            let room = super::empty_room(pane, &viewport, [2. * GUTTER, END]);
            col()
                .key(viewport)
                .w_full()
                .grow(1.)
                .min_h(0.)
                .px(GUTTER)
                .pb(END)
                .child(super::empty(
                    p,
                    &crate::icons::CIRCLE_CHECK,
                    &empty,
                    room,
                    |short| super::note(short, p),
                ))
        }
        (None, Body::Strip { width, fit, cards }) => {
            let list = row().h_full().items_stretch().gap(CARD_GAP).children(
                cards
                    .into_iter()
                    .map(|item| draw_card(s, pane, item, fit).w(width)),
            );
            col().w_full().grow(1.).min_h(0.).px(GUTTER).pb(END).child(
                el().key(viewport)
                    .w_full()
                    .grow(1.)
                    .min_h(0.)
                    .scroll_x()
                    .scroll_fade(fade(2. * FADE))
                    .child(list),
            )
        }
        (
            None,
            Body::Tall {
                form: Form::Columns,
                width,
                fit,
                groups,
            },
        ) => {
            let columns = row().h_full().gap(CARD_GAP).items_stretch().children(
                groups
                    .into_iter()
                    .map(|group| column(s, pane, group, width, fit)),
            );
            col().w_full().grow(1.).min_h(0.).px(GUTTER).child(
                el().key(viewport)
                    .w_full()
                    .grow(1.)
                    .min_h(0.)
                    .scroll_x()
                    .scroll_fade(fade(2. * FADE))
                    .child(columns),
            )
        }
        (
            None,
            Body::Tall {
                width, fit, groups, ..
            },
        ) => {
            // How many cards core sized a row for: its width makes a whole
            // number of cards and their gaps fill the room between the gutters.
            let [wide, _] = s.window().panes.needs.size(pane);
            let across = ((wide - 2. * GUTTER + CARD_GAP) / (width + CARD_GAP)).round();
            let across = (across as usize).max(1);
            let groups = col().w_full().px(GUTTER).pb(END).gap(18.).children(
                groups
                    .into_iter()
                    .map(|group| section(s, pane, group, width, across, fit)),
            );
            col()
                .key(viewport)
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .scroll_fade(fade(FADE))
                .child(groups)
        }
    };
    let switches = row()
        .gap(S8)
        .child(switch(s, pane, Switch::Layout))
        .child(switch(s, pane, Switch::Order));
    Some(Drawn {
        recessed: false,
        column: None,
        body,
        count: view.count,
        bare: false,
        trailing: Some(switches),
    })
}

fn caption(words: impl Into<String>, p: &Palette) -> El {
    label(words.into().to_uppercase(), 10.5, SEMIBOLD, p.ink_3)
}

fn counts_strip(s: &App, counts: Counts) -> Drawn {
    let p = &s.palette;
    let body = row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center_y()
        .gap(STRIP_GAP)
        .px(GUTTER)
        .child(caption(rules::TITLE, p))
        .child(label(counts.total, 16., SEMIBOLD, p.ink))
        .children(counts.by_alfonso.into_iter().map(|(agent, count)| {
            row()
                .center_y()
                .gap(S4)
                .child(avatar(s, &agent, 24.))
                .child(label(count, 11., BOLD, p.ink_2))
        }))
        .child(el().grow(1.))
        .children(
            counts
                .oldest
                .map(|words| label(words, 11.5, REGULAR, p.ink_3)),
        );
    Drawn {
        recessed: false,
        column: None,
        body,
        count: None,
        bare: true,
        trailing: None,
    }
}

fn viewport(pane: u64) -> String {
    format!("needs-scroll-{pane}")
}

fn card_key(pane: u64, at: usize) -> String {
    format!("needs-card-{pane}-{at}")
}

fn column_key(pane: u64, group: &str) -> String {
    format!("needs-column-{pane}-{group}")
}

fn fade(size: f32) -> ScrollFade {
    ScrollFade::strength(size).linear().full_at(0.5)
}

fn column(s: &InWindow, pane: u64, group: Group, width: f32, fit: CardFit) -> El {
    let scroller = column_key(pane, &group.key);
    col()
        .w(width)
        .h_full()
        .gap(S8)
        .child(heading(s, group.heading))
        .child(
            col()
                .key(scroller)
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .scroll_fade(fade(FADE))
                .child(
                    col().w_full().gap(CARD_GAP).pb(END).children(
                        group
                            .cards
                            .into_iter()
                            .map(|item| draw_card(s, pane, item, fit)),
                    ),
                ),
        )
}

/// One group of the grouped layout: its heading over rows of `across` cards.
///
/// The rows are made here and not left to a wrapping row, for two reasons
/// seen on screen. A wrapping row inside a column was measured one line
/// tall, so the next group was drawn over this group's second line. And
/// the pane's measured width includes its border, which the cards cannot
/// use, so the last card core sized a row for did not fit and wrapped.
/// Every row holds `across` places of the same width that give way
/// together, so a short last row lines up under the rows above it.
fn section(s: &InWindow, pane: u64, group: Group, width: f32, across: usize, fit: CardFit) -> El {
    let place = |card: El| card.w(width).min_w(0.).shrink();
    let mut rows = Vec::new();
    let mut cards = group.cards.into_iter().peekable();
    while cards.peek().is_some() {
        let line: Vec<El> = cards
            .by_ref()
            .take(across)
            .map(|item| place(draw_card(s, pane, item, fit)))
            .collect();
        let empty = across - line.len();
        rows.push(
            row()
                .w_full()
                .gap(CARD_GAP)
                .items_stretch()
                .children(line)
                .children((0..empty).map(|_| place(el()))),
        );
    }
    col()
        .w_full()
        .gap(S8)
        .child(heading(s, group.heading))
        .child(col().w_full().gap(CARD_GAP).children(rows))
}

fn heading(s: &App, head: Heading) -> El {
    let p = &s.palette;
    match head {
        Heading::Caption(words) => caption(words, p),
        Heading::Alfonso {
            agent,
            count,
            open,
            label: spoken,
        } => {
            let id = agent.id.clone();
            row()
                .key(format!("needs-open-{id}"))
                .center_y()
                .gap(S8)
                .role("button")
                .label(spoken)
                .focusable(true)
                .keyboard_focus_only()
                .cursor(Cursor::Pointer)
                .child(avatar(s, &agent, 22.))
                .child(label(agent.name, 13., SEMIBOLD, p.ink))
                .child(label(count, 12., SEMIBOLD, p.ink_2))
                .child(label(open, 11.5, REGULAR, p.ink_3))
                .on_press(move |s: &mut App, tx: &mut Tx| s.show_alfonso(&id, tx))
        }
    }
}

fn draw_card(s: &InWindow, pane: u64, item: Item, fit: CardFit) -> El {
    let Card::Ask { ask, who } = item.card else {
        unreachable!("the Asks page only lists asks")
    };
    let seen = s.panes.needs.seen_replies.get(&ask.id);
    let thread = ask.thread_state(seen);
    let opens = ask.id.clone();
    // The card the arrows or a press reached shows its ring only while the
    // pane holds the keyboard.
    let reached = item.reached && super::shows_ring(s, pane);
    let body = super::asks::ask_card(s, &ask, &thread, who, reached, fit);
    body.key(card_key(pane, item.index))
        .focusable(true)
        .keyboard_focus_only()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            s.windows
                .get_mut(tx.window_key())
                .panes
                .needs
                .cursors
                .entry(pane)
                .or_default()
                .pick(item.index);
            // The pane holds the keyboard, as after any pick, so it is where
            // the keyboard goes back to when the dialog closes.
            crate::ui::focus(tx, pane_key(pane));
            super::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &opens);
        })
}

fn switch(s: &App, pane: u64, which: Switch) -> El {
    let options = s.panes.needs.settings.options(which);
    let picked = options
        .iter()
        .position(|(_, on)| *on)
        .expect("one option is selected");
    let choices = options.map(|(title, _)| kit::Choice::text(title));
    let (key, name) = match which {
        Switch::Layout => ("layout", "Card layout"),
        Switch::Order => ("order", "Card order"),
    };
    kit::choice(
        s,
        format!("needs-{key}-{pane}"),
        name,
        &choices,
        picked,
        move |s, index, tx| {
            if index != picked {
                toggle(s, which, tx);
            }
            if tx.press_point().is_some() {
                crate::ui::focus(tx, pane_key(pane));
            }
        },
    )
}

fn toggle(s: &mut App, which: Switch, tx: &mut Tx) {
    for (pane, component) in s.view_of(tx.window_key()).root.panes() {
        if component == Component::Needs {
            let size = s.windows.get(tx.window_key()).panes.needs.size(pane);
            if let Body::Tall { groups, .. } = shown(s, tx.window_key(), pane, size).body {
                for group in groups {
                    tx.scroll_to_instant(column_key(pane, &group.key), 0., 0.);
                }
            }
            tx.scroll_to_instant(viewport(pane), 0., 0.);
        }
    }
    s.panes.needs.settings.toggle(which);
    // The choices are shared, so every window's cards move: no cursor
    // stays on the card it reached.
    for window in s.windows.iter_mut() {
        window.panes.needs.cursors.clear();
    }
    keep_settings(s, tx.window_key());
}

/// Writes the two choices to their file, so the next launch opens with them.
pub(crate) fn keep_settings(s: &App, which: impl Which) {
    if s.windows.get(which).gate.looks_only() {
        return;
    }
    let Some(file) = s.panes.needs.settings_file.as_ref() else {
        return;
    };
    let text =
        serde_json::to_vec_pretty(&s.panes.needs.settings).expect("the Asks choices serialize");
    s.saves.save(file, text);
}

/// Keys while the pane holds the keyboard: moving through the cards, its
/// two switches, and Return to open the ask reached.
pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let (by, vertical) = match &ev.key {
        Key::Up => (-1, true),
        Key::Down => (1, true),
        Key::Left => (-1, false),
        Key::Right => (1, false),
        Key::Home => (isize::MIN, false),
        Key::End => (isize::MAX, false),
        Key::Text(letter) => match letter.as_str() {
            "h" => (-1, false),
            "j" => (1, true),
            "k" => (-1, true),
            "l" => (1, false),
            rules::LAYOUT_KEY => {
                toggle(s, Switch::Layout, tx);
                return true;
            }
            rules::ORDER_KEY => {
                toggle(s, Switch::Order, tx);
                return true;
            }
            _ => return false,
        },
        // Return opens the reached ask in its dialog.
        Key::Enter => {
            let own = &s.windows.get(tx.window_key()).panes.needs;
            let view = shown(s, tx.window_key(), pane, own.size(pane));
            let order = s.panes.needs.settings.order;
            let picked = own.cursors.get(&pane).and_then(|state| {
                match state.picked(&s.model, order, &view.navigation) {
                    Some(rules::Pick::Ask(id)) => Some(id.to_owned()),
                    _ => None,
                }
            });
            if let Some(id) = picked {
                super::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
            }
            return true;
        }
        _ => return false,
    };
    let size = s.windows.get(tx.window_key()).panes.needs.size(pane);
    let view = shown(s, tx.window_key(), pane, size);
    let order = s.panes.needs.settings.order;
    let count = rules::item_count(&s.model, order, &view.navigation);
    let own = &mut s.windows.get_mut(tx.window_key()).panes.needs;
    let state = own.cursors.entry(pane).or_default();
    if let Some(reached) = state.step(&view.navigation, count, by, vertical) {
        tx.instant();
        tx.scroll_into_view_in(viewport(pane), card_key(pane, reached.index));
    }
    true
}

#[cfg(test)]
mod tests;
