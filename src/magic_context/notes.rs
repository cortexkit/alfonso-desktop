//! Notes in an Alfonso group. A row opens its note in a dialog, which holds
//! the same command controls as Magic Context for that note.

use std::{collections::HashMap, ops::Range};

use alfonso_core::{
    model::Agent,
    panes::notes::{self, Home, List, Selection},
    views::Component,
    wire::memories::Note,
};
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Tx, col, el, row};

use crate::source::reach::WritePlace;
use crate::state::{InWindow, Which};
use crate::ui::scale::{META, S2, S8};
use crate::{
    panes::Drawn,
    shown::Shown,
    state::App,
    ui::{REGULAR, label, pressable},
    views::NodeView as _,
};

pub(crate) mod dialog;
pub(crate) mod preview;

const ROW: f32 = 34.;
const SIDE: f32 = 14.;

#[derive(Default)]
pub(crate) struct State {
    pub(crate) lists: HashMap<Home, List>,
}

#[derive(Default)]
pub(crate) struct Views {
    pub(crate) by_pane: HashMap<u64, View>,
    pub(crate) page: String,
}

impl Views {
    pub(crate) fn for_pane(&self, page: &str, pane: u64) -> Option<&View> {
        (self.page == page)
            .then(|| self.by_pane.get(&pane))
            .flatten()
    }
}

pub(crate) struct View {
    pub(crate) home: Home,
    pub(crate) sight: Range<usize>,
    pub(crate) selection: Selection,
}

impl View {
    pub(crate) fn new(home: Home) -> Self {
        Self {
            home,
            sight: 0..0,
            selection: Selection::default(),
        }
    }
}

/// The home chat whose notes the Alfonso's Notes pane shows, read from the
/// computer that holds the Alfonso.
pub(crate) fn home(s: &App, agent: &Agent) -> Option<Home> {
    let project = agent
        .project_id
        .as_ref()
        .filter(|id| !id.is_empty())?
        .clone();
    let session = s.data.runners.context_ref(s.data.chat_of(&agent.id)?)?;
    Some(Home {
        project,
        session,
        place: place(&s.data, &agent.id),
        computer: s.data.write_place(&agent.id).computer().map(str::to_owned),
    })
}

/// Where the Alfonso's notes are read from: none for this computer, or
/// the paired computer and the link to it, named so that a new link is a
/// new name. While that computer has no link, the name is its own alone.
pub(crate) fn place(data: &crate::source::Data, agent: &str) -> Option<String> {
    match data.write_place(agent) {
        WritePlace::Here => None,
        WritePlace::Waiting(computer) => Some(computer),
        paired @ WritePlace::Paired { .. } => Some(format!("{paired:?}")),
    }
}

/// The notes of `home`: those read over its own link, or else the ones last
/// read from the same computer.
pub(crate) fn list<'a>(s: &'a App, home: &Home) -> Option<&'a List> {
    let lists = &s.panes.notes.lists;
    lists.get(home).or_else(|| {
        let mut held = lists.iter();
        held.find(|(held, _)| held.same_notes(home))
            .map(|(_, list)| list)
    })
}

/// Whether any note of the Fonso's was read.
pub(crate) fn lists_any(s: &App, agent: &Agent) -> bool {
    home(s, agent)
        .and_then(|home| list(s, &home))
        .is_some_and(|list| !list.rows().is_empty())
}

pub(crate) fn shown(s: &App, which: impl Which) -> Vec<(u64, Home)> {
    s.shown_panes(which)
        .into_iter()
        .filter_map(|(pane, component)| {
            if component != Component::Notes {
                return None;
            }
            let (_, agent) = s.view_of(which).root.pane_subject(pane)?;
            Some((pane, home(s, s.agent(agent)?)?))
        })
        .collect()
}

fn viewport(pane: u64) -> String {
    format!("notes-{pane}")
}

fn row_key(pane: u64, id: u64) -> String {
    format!("notes-{pane}-row-{id}")
}

/// The part of a note's row that takes a press and the keyboard.
pub(crate) fn head_key(pane: u64, id: u64) -> String {
    format!("{}-head", row_key(pane, id))
}

/// Brings a note's row into sight and gives it the keyboard, as when the
/// note's dialog closes.
pub(crate) fn focus_row(pane: u64, id: u64, tx: &mut Tx) {
    tx.scroll_into_view_in(viewport(pane), row_key(pane, id));
    crate::ui::focus_when_shown(tx, head_key(pane, id));
}

/// Whether `words`, drawn at the given size, weight and line height, fit in
/// `room` points across within `lines` lines, so a head that shows them can
/// show them whole.
fn fits(words: &str, size: f32, weight: f32, line: f32, room: f32, lines: usize) -> bool {
    if words.is_empty() || room <= 0. {
        return false;
    }
    let style = rune::TextStyle::new(size, weight).lh(line);
    let (wide, high) = rune::text::measure(words, &[], style, Some(room));
    wide <= room + 0.5 && high <= line * lines as f32 + 0.5
}

fn quiet(s: &App, words: &str) -> El {
    label(words, 12., REGULAR, s.palette.ink_3)
        .wrap()
        .px(SIDE)
        .py(7.)
}

pub(crate) fn pane(s: &InWindow, pane: u64, agent: &Agent) -> Drawn {
    let window = s.id();
    let mut drawn = Drawn {
        body: el(),
        count: None,
        bare: false,
        trailing: None,
        recessed: false,
        column: None,
    };
    let held = &s.panes.notes;
    let Some((home, list)) = home(s, agent).and_then(|home| {
        let list = list(s, &home)?;
        Some((home, list))
    }) else {
        drawn.body = quiet(s, "Reading…");
        return drawn;
    };
    let mut selection = s
        .window()
        .panes
        .notes
        .for_pane(&s.view().id, pane)
        .filter(|view| view.home.same_notes(&home))
        .map_or_else(Selection::default, |view| view.selection);
    // The rows see the note the arrows reached only while the pane holds the
    // keyboard, so its wash shows only there.
    selection.picked = crate::panes::ringed(s, pane, selection.picked);
    let now = s.fleet_model().now;
    let keys = list.clone();
    let rows = list.clone();
    let render_home = home.clone();
    let shown_home = home.clone();
    let shown_page = s.view().id.clone();
    drawn.count = list.count();
    let lists = !list.rows().is_empty();
    drawn.body = col()
        .key(viewport(pane))
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .grow(1.)
        .scroll(ScrollSpec::default())
        .children(match list.empty(&agent.name) {
            Some(empty) => {
                let room = crate::panes::empty_room(pane, &viewport(pane), [0., 0.]);
                let glyph = &crate::icons::BOOKMARK;
                Some(crate::panes::empty(
                    &s.palette,
                    glyph,
                    &empty,
                    room,
                    |short| quiet(s, short),
                ))
            }
            None => list
                .words()
                .filter(|_| !lists)
                .map(|message| quiet(s, message)),
        })
        .child(
            col()
                .w_full()
                .min_w(0.)
                .role("list")
                .label("Notes")
                .growth(GrowthSpec::default())
                .virtual_rows(
                    list.rows().len(),
                    ROW,
                    move |_: &App, at| row_key(pane, keys.rows()[at].id).into(),
                    move |s: &App, at| {
                        // Rune builds the rows in sight later, handing each the app.
                        let s = &InWindow::new(s, window);
                        note_row(s, pane, &render_home, &rows.rows()[at], selection, now)
                    },
                )
                .virtual_rows_version((home, Shown::version(held), selection.picked, now))
                .virtual_overscan(0., 0.)
                .on_visible_rows(move |s: &mut App, range| {
                    let Some(state) = s.windows.find_mut(window) else {
                        return false;
                    };
                    let held = Shown::quiet(&mut state.panes.notes);
                    if held.page == shown_page
                        && let Some(view) = held.by_pane.get_mut(&pane)
                        && view.home == shown_home
                        && view.sight != range
                    {
                        view.sight = range;
                        s.wake_for_poll();
                    }
                    false
                }),
        )
        // Notes that couldn't be read again stay where they are, and the line
        // that says so stands under the last of them.
        .children(
            list.words()
                .filter(|_| lists)
                .map(|message| quiet(s, message)),
        );
    drawn
}

/// A note's line in a list, without what a press on it does: its title, the
/// quiet words of `about` under that, and at its end how long ago it changed.
pub(super) fn row_face(s: &App, key: String, note: &Note, about: Option<String>, now: i64) -> El {
    let p = &s.palette;
    let title = match notes::title(note) {
        title if title.is_empty() => "Note".into(),
        title => title,
    };
    let control = row()
        .key(key)
        .role("button")
        .label(title.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S8)
        .px(SIDE)
        .min_h(ROW - 1.)
        .py(7.)
        .center_y();
    let control = match &about {
        Some(about) => control.description(about),
        None => control,
    };
    let title = label(title, 12.5, REGULAR, p.ink).min_w(0.).truncate();
    control
        .child(match about {
            None => title.grow(1.).shrink(),
            Some(about) => col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .child(title.w_full())
                .child(
                    rune::text(about)
                        .font(META)
                        .color(p.ink_3)
                        .w_full()
                        .min_w(0.)
                        .truncate(),
                ),
        })
        .child(label(notes::age(now, note), 11., REGULAR, p.ink_3))
}

/// A note's own text, drawn from its Markdown. Its links are looked up from
/// the chat it was written in, where that is known.
pub(super) fn text(s: &InWindow, words: String, chat: Option<(String, String)>) -> El {
    let origin = alfonso_core::panes::words::LinkOrigin {
        chat,
        ..Default::default()
    };
    crate::panes::document::markdown(s, words, move |s, href, tx| {
        crate::panes::document::open_link(s, href, origin.clone(), None, tx)
    })
}

fn note_row(
    s: &InWindow,
    pane: u64,
    home: &Home,
    note: &Note,
    selection: Selection,
    now: i64,
) -> El {
    let p = &s.palette;
    let id = note.id;
    let source = home.clone();
    let head = row_face(s, head_key(pane, id), note, None, now).hover_fill(p.sheet_2);
    let head = pressable(preview::watch(head, pane, id), move |s, tx| {
        dialog::open(s, pane, &source, id, tx);
    });
    let fill = if selection.picked == Some(id) {
        p.sheet_2
    } else {
        p.sheet
    };
    col()
        .key(row_key(pane, id))
        .w_full()
        .min_w(0.)
        .fill(fill)
        .child(head)
        .child(el().w_full().h(1.).fill(p.rule))
}

/// Marks the row this window's keyboard has reached, writing only when it moves.
fn pick(s: &mut App, which: impl Which, pane: u64, home: &Home, id: u64) {
    let window = s.windows.get(which);
    let reached = Shown::peek(&window.panes.notes)
        .for_pane(&window.view.id, pane)
        .is_some_and(|view| &view.home == home && view.selection.picked != Some(id));
    if reached && let Some(view) = s.windows.get_mut(which).panes.notes.by_pane.get_mut(&pane) {
        view.selection.picked = Some(id);
    }
}

pub(crate) fn key(s: &mut App, pane: u64, agent: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(home) = s.agent(agent).and_then(|agent| home(s, agent)) else {
        return false;
    };
    let window = s.windows.get(tx.window_key());
    let Some(view) = window
        .panes
        .notes
        .for_pane(&window.view.id, pane)
        .filter(|view| view.home == home)
    else {
        return false;
    };
    let Some(list) = list(s, &home) else {
        return false;
    };
    let selection = view.selection;
    match ev.key {
        Key::Up | Key::Down => {
            let by = if ev.key == Key::Up { -1 } else { 1 };
            let Some((_, id)) = list.step(selection.picked, by) else {
                return false;
            };
            pick(s, tx.window_key(), pane, &home, id);
            crate::ui::focus(tx, crate::holder::pane_key(pane));
            tx.scroll_into_view_in(viewport(pane), row_key(pane, id));
            true
        }
        Key::Enter if tx.focused() == Some(&crate::holder::pane_key(pane)) => {
            let id = selection
                .picked
                .filter(|id| list.rows().iter().any(|row| row.id == *id))
                .or_else(|| list.rows().first().map(|row| row.id));
            if !tx.key_repeat()
                && let Some(id) = id
            {
                tx.scroll_into_view_in(viewport(pane), row_key(pane, id));
                dialog::open(s, pane, &home, id, tx);
            }
            id.is_some()
        }
        _ => false,
    }
}
