//! A confirmed save can seed another form. Neither shortcut changes a Fonso.

use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::persona_editor::{Origin, Start};
use alfonso_core::wire::persona_authoring::SlotReference;
use rune::{El, Tx, col, row};

use super::{INSET, LINE, Opened, View, button, dialog_of, editor_of, key, words};
use crate::dialog::{Dialog, FootAction};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Weight;
use crate::ui::scale::{S8, S16};

const HIRE: &str = "Use for a new Fonso…";
const GIVE: &str = "Give to a Fonso…";

#[derive(Clone)]
pub(in crate::dialog) enum Page {
    New { slot: SlotReference, copy: bool },
    Edit(String),
}

impl Page {
    pub(super) fn heading(&self, title: &str) -> String {
        match self {
            Self::New { .. } => format!("{title} saved"),
            Self::Edit(words) => words.clone(),
        }
    }
}

/// A caller’s own continuation still gets control back when its editor closes.
pub(super) fn after(s: &App, window: WindowId, opened: &Opened) -> Option<Opened> {
    let editor = editor_of(s, window, opened.token)?;
    if editor.entry.origin != Origin::Catalog {
        return None;
    }
    let slot = opened.saved_slot.clone()?;
    let page = match &editor.entry.start {
        Start::Edit { slot: before, .. } => {
            let row = editor
                .opening
                .list()
                .and_then(|list| list.rows().iter().find(|row| row.slot() == before));
            Page::Edit(row.map_or_else(
                || "Saved.".to_owned(),
                |row| super::rules::saved_edit(row.used_by(), row.version()),
            ))
        }
        start => Page::New {
            slot,
            copy: *start != Start::New,
        },
    };
    let mut saved = Opened::new(
        opened.token,
        opened.title.trim(),
        opened.computer.clone(),
        View::Saved(page),
    );
    saved.return_focus = Some(editor.return_focus.clone());
    Some(saved)
}

pub(super) fn draw(s: &InWindow, opened: &Opened, page: &Page) -> (El, Vec<FootAction>) {
    let serial = opened.serial;
    let window = s.id();
    let body = col().w_full().min_w(0.);
    let body = if let Page::New { copy, .. } = page {
        let line = if *copy {
            "Your copy is saved on this computer. No Fonso uses it yet."
        } else {
            "Your persona is saved on this computer. No Fonso uses it yet."
        };
        let hire = button(
            s,
            serial,
            "hire",
            HIRE,
            Weight::Plain,
            true,
            move |s, tx| {
                let Some((slot, _)) = choice(s, window, serial) else {
                    return;
                };
                s.close_dialog(window);
                crate::panes::commands::new_alfonso::begin_with_saved_persona(s, slot, tx);
            },
        );
        let give = button(
            s,
            serial,
            "give",
            GIVE,
            Weight::Plain,
            true,
            move |s, tx| {
                pick_fonso(s, window, serial, tx);
            },
        );
        body.padding(INSET)
            .gap(S16)
            .child(words(line, LINE, s.palette.ink).wrap())
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(hire.control)
                    .child(give.control),
            )
    } else {
        body
    };
    let done = button(
        s,
        serial,
        "done",
        "Done",
        Weight::Primary,
        true,
        crate::dialog::close_pressed,
    );
    (body, vec![done])
}

fn choice(s: &App, window: WindowId, serial: u64) -> Option<(SlotReference, String)> {
    let opened = dialog_of(s, window, serial)?;
    let View::Saved(Page::New { slot, .. }) = &opened.view else {
        return None;
    };
    Some((slot.clone(), opened.title.clone()))
}

fn local_fonso(s: &App, id: &str) -> bool {
    s.agent(id).is_some()
        && s.data.shown_source(id) == ShownSource::Local
        && crate::dialog::details::can_open(s, id)
}

fn pick_fonso(s: &mut App, window: WindowId, serial: u64, tx: &mut Tx) {
    if choice(s, window, serial).is_none() {
        return;
    }
    let mut agents: Vec<_> = s
        .model
        .by_need()
        .into_iter()
        .filter(|agent| local_fonso(s, &agent.id))
        .collect();
    agents.sort_by_key(|agent| agent.name.to_lowercase());
    let mut items: Vec<_> = agents
        .into_iter()
        .map(|agent| {
            let id = agent.id.clone();
            crate::menu::Item::action(agent.name.clone(), move |s, tx| {
                let Some((slot, title)) = choice(s, window, serial) else {
                    return;
                };
                if local_fonso(s, &id) {
                    s.close_dialog(window);
                    crate::dialog::details::open_for_saved(s, &id, &slot, &title, tx);
                }
            })
        })
        .collect();
    if items.is_empty() {
        let mut empty = crate::menu::Item::action("No Fonsos on this computer.", |_, _| {});
        empty.disabled = true;
        items.push(empty);
    }
    crate::menu::Opened::new(key(serial, "give"), GIVE, items)
        .align_start()
        .highlight_first()
        .show(s, tx);
}

pub(in crate::dialog) fn scene(s: &mut App) {
    let window = s.windows.first_id();
    let slot = crate::panes::catalog::persona_scenes::reviewer();
    let opened = Opened::new(
        crate::dialog::persona_editor::next_token(),
        "Morning assistant",
        None,
        View::Saved(Page::New { slot, copy: true }),
    );
    s.open_dialog(window, Dialog::PersonaSave(Box::new(opened)));
}
