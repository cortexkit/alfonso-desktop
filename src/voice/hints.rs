//! Select visible words for the shared spelling rules when the microphone stops.

use alfonso_core::wire::voice::Pack;
use sentences::Language;
use speech_hints::{Context, Term};

use super::{Held, VoiceBox};
use crate::state::App;
use crate::views::NodeView;

pub(super) fn at_end(s: &App, held: &Held, pack: Option<&Pack>) -> Vec<Term> {
    let Some(context) = visible_context(s, held) else {
        return Vec::new();
    };
    let terms = pack
        .into_iter()
        .flat_map(|pack| &pack.terms)
        .filter_map(|value| serde_json::from_value(value.clone()).ok())
        .collect::<Vec<_>>();
    context.rank(&terms)
}

fn visible_context(s: &App, held: &Held) -> Option<Context> {
    let window = held.window;
    if !s.windows.has(window) {
        return None;
    }
    let agent = held.spot.alfonso.as_deref()?;
    let words = match &held.spot.at {
        VoiceBox::Ask { ask, .. } => {
            crate::panes::ask_dialog::words_for_speech(s, window, ask, agent)?
        }
        VoiceBox::Chat { agent: owner } if owner == agent && chat_is_visible(s, held, agent) => {
            // The shared spelling rules take no transcripts. Chat contributes
            // only the Fonso and project names, never the editor or its quotes.
            Vec::new()
        }
        _ => return None,
    };
    let names = s
        .model
        .agent(agent)
        .into_iter()
        .flat_map(|agent| [agent.name.as_str(), agent.project.as_str()]);
    Some(Context::new(
        Language::English,
        words.iter().map(String::as_str).chain(names),
    ))
}

fn chat_is_visible(s: &App, held: &Held, agent: &str) -> bool {
    let window = held.window;
    if s.windows.get(window).dialog.is_some() {
        return false;
    }
    let root = &s.view_of(window).root;
    s.panes_in_sight(window).iter().any(|(pane, component)| {
        component.is_chat()
            && held.spot.prefix == format!("chat-{pane}")
            && root
                .pane_subject(*pane)
                .is_some_and(|(_, shown)| shown == agent)
    })
}

#[cfg(test)]
tests_in! { screens: mod tests; }
