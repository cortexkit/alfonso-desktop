//! The list of every module beside the brain, grouped by where each one sits
//! in it. It is the brain's legend and the way through the page by keyboard
//! and by screen reader, so each row carries every fact the brain shows. It
//! builds only the rows near sight.

use std::rc::Rc;

use alfonso_core::status_page::Group;
use alfonso_core::status_page::HealthWord;
use alfonso_core::status_page::card::{Glance, Tint};
use rune::{Color, Cursor, El, GrowthSpec, TextStyle, col, el, row, text};

use super::{Over, dot, open_details, point, reach, word_ink};
use crate::holder::pane_key;
use crate::palette::Palette;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{GROUP_ABOVE, GROUP_BELOW, S6, S8, S10};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD};

/// Each row's height; a group's heading is taller, for the room around its
/// words.
pub(super) const ROW: f32 = 22.;
/// The list's width beside the brain, and in a narrow pane.
pub(super) const WIDTH: f32 = 284.;
pub(super) const NARROW_WIDTH: f32 = 232.;

/// One module's row, as the draw has it.
pub(super) struct Module {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) word: HealthWord,
    pub(super) group: Group,
    pub(super) glance: Glance,
    pub(super) tint: Option<Tint>,
    /// What a screen reader says for the row.
    pub(super) spoken: String,
}

/// A row of the list, in the order it is drawn.
enum Line {
    /// Subconscious, which runs the modules: the brainstem.
    Daemon,
    Heading(Group),
    /// A module, by its place in [`List::modules`].
    Module(usize),
}

/// One draw's list. Rows are built after the pane returns, as they come
/// into sight, so the draw hands them over here.
pub(super) struct List {
    lines: Vec<Line>,
    modules: Vec<Module>,
    /// The module whose row shows the keyboard's ring, while the pane does.
    pub(super) ringed: Option<String>,
    /// The module whose row reports itself selected to accessibility, while
    /// the pane holds the keyboard.
    pub(super) selected: Option<String>,
    /// The module whose details are open.
    pub(super) opened: Option<String>,
    /// The module the pointer rests on, here or on the brain.
    pub(super) lit: Option<String>,
    /// Whether the pane is too narrow for the group notes and the healthy
    /// rows' memory.
    pub(super) narrow: bool,
}

impl List {
    /// The rows for `modules`, which come in the list's order: Subconscious
    /// first, then each group with modules under its heading.
    pub(super) fn new(modules: Vec<Module>) -> List {
        let mut lines = vec![Line::Daemon];
        let mut group = None;
        for (at, module) in modules.iter().enumerate() {
            if group != Some(module.group) {
                group = Some(module.group);
                lines.push(Line::Heading(module.group));
            }
            lines.push(Line::Module(at));
        }
        List {
            lines,
            modules,
            ringed: None,
            selected: None,
            opened: None,
            lit: None,
            narrow: false,
        }
    }

    fn key(&self, pane: u64, at: usize) -> String {
        match &self.lines[at] {
            Line::Daemon => format!("status-daemon-{pane}"),
            Line::Heading(group) => format!("status-group-{pane}-{group:?}"),
            Line::Module(index) => row_key(pane, &self.modules[*index].id),
        }
    }

    fn build(&self, s: &App, window: WindowId, pane: u64, at: usize) -> El {
        let p = &s.palette;
        match &self.lines[at] {
            Line::Daemon => {
                let word = if s.data.health.link_dropped() {
                    HealthWord::LastSeenRunning
                } else {
                    HealthWord::Healthy
                };
                self.daemon(word, p)
            }
            Line::Heading(group) => self.heading(*group, p),
            Line::Module(index) => self.module(&self.modules[*index], window, pane, p),
        }
    }

    fn daemon(&self, word: HealthWord, p: &Palette) -> El {
        row()
            .role("label")
            .label("CortexKit. The part that runs every module. In the brain: the brainstem.")
            .w_full()
            .min_w(0.)
            .h(ROW)
            .px(S8)
            .gap(S8)
            .center_y()
            .child(dot(word, p))
            .child(
                words("CortexKit", 12.5, MEDIUM, p.ink)
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .children((!self.narrow).then(|| words("the brainstem", 11., REGULAR, p.ink_3)))
    }

    fn heading(&self, group: Group, p: &Palette) -> El {
        // The heading keeps clear of the row above it and of the first
        // module under it, whose fill (open, unwell, or under the pointer)
        // would otherwise run up to its words.
        row()
            .w_full()
            .min_w(0.)
            .pt(GROUP_ABOVE)
            .pb(GROUP_BELOW)
            .px(S8)
            .gap(S6)
            .center_y()
            .child(words(
                group.heading().to_uppercase(),
                10.5,
                SEMIBOLD,
                p.ink_3,
            ))
            .children(
                note(group)
                    .filter(|_| !self.narrow)
                    .map(|note| words(format!("\u{b7} {note}"), 10.5, REGULAR, p.ink_3)),
            )
    }

    fn module(&self, module: &Module, window: WindowId, pane: u64, p: &Palette) -> El {
        let is = |held: &Option<String>| held.as_deref() == Some(module.id.as_str());
        // Stacking order: an open module's wash over its health's, over the light of
        // the pointer resting on it.
        let fill = if is(&self.opened) {
            Some(p.picked_wash)
        } else {
            match module.tint {
                Some(Tint::Degraded) => Some(p.warn.alpha(0.1)),
                Some(Tint::Failing) => Some(p.danger.alpha(0.08)),
                None => is(&self.lit).then_some(p.sheet_2),
            }
        };
        let ring = if is(&self.ringed) {
            p.item_ring
        } else {
            Color::TRANSPARENT
        };
        let glance = match &module.glance {
            Glance::Word(word) => Some(words(word.label(), 11., SEMIBOLD, word_ink(*word, p))),
            Glance::Memory(_) if self.narrow => None,
            Glance::Memory(memory) => Some(words(memory.text(), 11., REGULAR, p.ink_3)),
        };
        let (hovered, pressed) = (module.id.clone(), module.id.clone());
        let mut line = row()
            .key(button_key(pane, &module.id))
            .role("button")
            .label(module.spoken.clone())
            // The pane is the list's one stop for Tab; the arrows move
            // through the rows.
            .focusable(false)
            .focus_selected(is(&self.selected))
            .cursor(Cursor::Pointer)
            .w_full()
            .min_w(0.)
            .h(ROW)
            .px(S8)
            .gap(S8)
            .center_y()
            .radius(6.)
            .border(1., ring)
            .border_layout()
            .child(dot(module.word, p))
            .child(
                text(module.name.clone())
                    .font(TextStyle::new(12.5, REGULAR))
                    .color(p.ink)
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .help_when_truncated(module.name.clone()),
            )
            .children(glance)
            .on_hover_change(move |s: &mut App, inside, tx| {
                let now = super::now(tx);
                if !point(s, window, Over::List, &hovered, inside, now) {
                    tx.live_only();
                }
            })
            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                reach(s, window, pane, &pressed, super::now(tx), tx);
                open_details(s, window, &pressed);
                crate::ui::focus(tx, pane_key(pane));
            });
        if let Some(fill) = fill {
            line = line.fill(fill);
        }
        line
    }
}

/// The words after a group's heading, where the group has a note.
fn note(group: Group) -> Option<&'static str> {
    match group {
        Group::DeepInside => Some("seen through the brain"),
        Group::Nerves => Some("not brain parts"),
        Group::SpinalCord => Some("message transport"),
        Group::OuterBrain | Group::Cells => None,
    }
}

fn words(words: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight))
        .color(ink)
        .nowrap()
}

/// The scrolling list's key, which a key that moves its ring scrolls.
pub(super) fn viewport(pane: u64) -> String {
    format!("status-list-{pane}")
}

pub(super) fn row_key(pane: u64, module: &str) -> String {
    format!("status-module-{pane}-{module}")
}

/// The row's button inside the place the list keeps for it.
pub(super) fn button_key(pane: u64, module: &str) -> String {
    format!("status-module-button-{pane}-{module}")
}

/// The list column: `height` is the pane's, for the fade at its edges.
pub(super) fn draw(s: &InWindow, pane: u64, list: List, height: f32) -> El {
    let window = s.id();
    let (width, inset) = if list.narrow {
        (NARROW_WIDTH, 10.)
    } else {
        (WIDTH, 14.)
    };
    let count = list.lines.len();
    let rows = Rc::new(list);
    let keys = rows.clone();
    col().w(width).h_full().min_h(0.).pl(inset).pr(S6).child(
        crate::panes::room_list::scroll(viewport(pane), height).child(
            col()
                .key(format!("status-rows-{pane}"))
                .role("list")
                .label("Modules")
                .w_full()
                .min_w(0.)
                .pb(S10)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    ROW,
                    move |_: &App, at| keys.key(pane, at).into(),
                    move |s: &App, at| {
                        el().w_full()
                            .min_w(0.)
                            .child(rows.build(s, window, pane, at))
                    },
                )
                .virtual_overscan(0., 0.),
        ),
    )
}
