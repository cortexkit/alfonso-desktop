//! GitHub and Memory, the two small pages of the details' own.

use alfonso_core::panes::details_dialog::{self as details_rules, Memory};
use alfonso_core::panes::persona_config::FROM_PROJECT;
use rune::{El, Tx};

use super::super::draw::{button, memory_words};
use super::super::own_bot;
use super::cards::{fact, glyph, listed, under};
use super::{MEMORIES, Opened};
use crate::dialog::Weight;
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::scale::BODY;

pub(super) fn github(s: &InWindow, opened: &Opened, name: &str, tab: i32) -> Vec<El> {
    own_bot::card_row(s, opened, name, tab)
        .map(|row| listed(s, [row]))
        .into_iter()
        .collect()
}

/// The project whose memories the page leads to.
pub(super) fn memories(opened: &Opened) -> Option<&str> {
    opened.original.project_id.as_deref()
}

pub(super) fn open_memories(s: &App, opened: &Opened, tab: i32) -> Option<El> {
    let project = memories(opened)?.to_owned();
    Some(
        button(
            s,
            MEMORIES,
            alfonso_core::panes::details_dialog::window::OPEN_MEMORIES,
            Weight::Plain,
            true,
            move |s: &mut App, tx: &mut Tx| {
                let project = project.clone();
                super::leave(s, tx, move |s, tx| {
                    s.close_dialog(tx.window_key());
                    crate::magic_context::open_memories(s, project.clone(), tx);
                });
            },
        )
        .control
        .tab_index(tab),
    )
}

pub(super) fn memory(s: &InWindow, opened: &Opened) -> Vec<El> {
    let (memory, package) = memory_words(s, opened);
    let (title, mut lines) = match memory {
        Memory::Notice(notice) => (details_rules::MEMORY.to_owned(), vec![notice.to_owned()]),
        Memory::Pack { words, project } => {
            let domain = opened
                .original
                .project_id
                .as_deref()
                .and_then(|id| crate::panes::projects::held_domain_words(s, id))
                .map(|domain| format!("Domain: {domain}"));
            let lines = [
                words.detail.map(|detail| detail.to_string()),
                words.note.map(|note| note.to_string()),
                domain,
                project,
            ];
            (
                words.title.to_string(),
                lines.into_iter().flatten().collect(),
            )
        }
    };
    // The pack's name and version, unless the words already are those.
    let package = package.filter(|line| *line != title && !lines.contains(line));
    lines.extend(package);
    let from_project = memories(opened).map(|_| {
        rune::text(FROM_PROJECT)
            .font(BODY)
            .color(s.palette.ink_3)
            .nowrap()
            .shrink_by(0.)
    });
    vec![listed(
        s,
        [fact(
            s,
            "details-memory-row",
            glyph(s, &icons::BRAIN),
            title,
            lines.into_iter().map(|line| under(s, line)),
            from_project,
        )],
    )]
}
