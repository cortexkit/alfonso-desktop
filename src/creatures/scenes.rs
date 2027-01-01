//! A test sheet: every avatar type the avatar library draws, at each size the
//! app draws creatures.

use alfonso_core::model::{Mood, Source};
use rune::{El, col, row};

use crate::{
    state::App,
    ui::{MEDIUM, SEMIBOLD, avatar_for, label},
};

use super::{POINT_SIZES, fixture_rows};

#[derive(Default)]
pub(super) struct Sheet(bool);

pub(crate) fn show(app: &mut App) {
    let rows = fixture_rows::entries()
        .iter()
        .map(fixture_rows::Entry::stored)
        .collect();
    let (model, genomes) = fixture_rows::fleet(rows);
    *app.model = model;
    *app.data.genomes = genomes;
    app.creatures.sheet = Sheet(true);
}

/// A scene with live readings also needs the genome rows a connected window would receive.
#[cfg(any(test, feature = "tooling"))]
pub(crate) fn give_sample_avatars(app: &mut App) {
    let rows = fixture_rows::entries();
    assert!(app.model.agents.len() <= rows.len());
    let (asked, genomes): (Vec<_>, Vec<_>) = app
        .model
        .agents
        .iter_mut()
        .zip(rows)
        .map(|(agent, entry)| {
            let fingerprint = format!("sample-{}", agent.id);
            let mut genome = entry.stored();
            genome.agent_id.clone_from(&agent.id);
            agent.creature = Some(fingerprint.clone());
            ((agent.id.clone(), fingerprint), genome)
        })
        .unzip();
    app.data.genomes.apply(asked, Some(genomes));
}

pub(crate) fn sheet(app: &App) -> Option<El> {
    if !crate::shown::Shown::peek(&app.creatures).sheet.0 {
        return None;
    }
    let p = &app.palette;
    let rows = fixture_rows::entries()
        .into_iter()
        .zip(&app.model.agents)
        .map(|(entry, agent)| {
            let name = super::avatar_kind(&entry.avatar_type)
                .unwrap_or_else(|| panic!("the sheet has no label for {}", entry.avatar_type))
                .label;
            row()
                .center_y()
                .gap(4.)
                .child(label(name, 14., SEMIBOLD, p.ink).w(116.))
                .children(POINT_SIZES.into_iter().map(|points| {
                    col()
                        .w(72.)
                        .center()
                        .gap(7.)
                        .child(row().size(52., 52.).center().child(avatar_for(
                            app,
                            agent,
                            Mood::Neutral,
                            Source::Live,
                            f32::from(points),
                        )))
                        .child(label(format!("{points} pt"), 11., MEDIUM, p.ink_2))
                }))
        });
    Some(
        row()
            .key("avatar-sizes-sheet")
            .w_full()
            .h_full()
            .center()
            .fill(p.paper)
            .child(col().gap(32.).children(rows)),
    )
}

#[cfg(test)]
#[test]
fn a_window_started_without_avatar_sizes_never_draws_the_sheet() {
    let window = crate::screen_tests::window();
    assert!(sheet(&window.state).is_none());
    assert!(
        !window
            .elements()
            .iter()
            .any(|el| el.key.as_deref() == Some("avatar-sizes-sheet"))
    );
}
