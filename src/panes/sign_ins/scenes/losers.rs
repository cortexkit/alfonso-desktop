//! Pictures of the question before a removal that takes some Fonsos' model
//! away: one of them, two, or so many that the question counts the rest. The
//! vault's rows and the Fonsos' models are made up, and the windows only look.

use alfonso_core::wire::details::Details;
use alfonso_core::wire::head_model::Selection;

use rune::TextEdit;

use super::{Preview, show};
use crate::state::App;

/// The only key the sample has for OpenAI. Its ChatGPT sign-in runs other
/// models, so nothing is left once the key is gone.
pub(in crate::panes::sign_ins) const KEY: &str = "openai";
/// The provider the key's models are listed under.
pub(in crate::panes::sign_ins) const PROVIDER: &str = "openai-platform";

const NAMES: [&str; 2] = ["Clio", "Celia"];

pub(crate) const SCENES: &[crate::Scene] = &[
    ("sign-ins-remove-loses-one", |s| ask(s, 1)),
    ("sign-ins-remove-loses-two", |s| ask(s, 2)),
    ("sign-ins-remove-loses-many", |s| ask(s, 6)),
    // The search leaves the row alone, so a small window shows all of it.
    ("sign-ins-remove-loses-many-found", |s| {
        ask(s, 6);
        s.panes.sign_ins.search = TextEdit::new("OpenAI");
    }),
];

/// The question about the key, with `losers` Fonsos set to one of its models.
fn ask(s: &mut App, losers: usize) {
    show(s, Preview::Rest);
    let ids: Vec<String> = s
        .model
        .agents
        .iter_mut()
        .enumerate()
        .map(|(at, agent)| {
            if let Some(name) = NAMES.get(at) {
                agent.name = (*name).into();
            }
            agent.id.clone()
        })
        .collect();
    for (at, id) in ids.into_iter().enumerate() {
        let provider = if at < losers { PROVIDER } else { "anthropic" };
        let details = Details {
            head: Some((
                "thalamus-harness".into(),
                Selection::plain(provider, "gpt-6-luna"),
            )),
            ..Details::default()
        };
        s.data.details.by_agent.insert(id, details);
    }
    let state = &mut *s.panes.sign_ins;
    assert!(state.vault.open_row(KEY));
    state.remove = state.vault.row_key(KEY);
}

/// The vault's list once the key is gone, for a test.
#[cfg(test)]
pub(in crate::panes::sign_ins) fn without_key(s: &mut App) {
    let rows = super::rows(Preview::Rest, 0);
    let left = rows.into_iter().filter(|row| row["id"] != KEY).collect();
    s.panes.sign_ins.vault = super::inventory(left, false);
}
