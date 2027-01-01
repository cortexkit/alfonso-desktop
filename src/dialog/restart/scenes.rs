//! Pictures of a restart into a waiting version: the Updates page's row as
//! the app itself offers it and after an installation that failed, the
//! question alone, over a voice recording and after answers that didn't
//! restart Alfonso, and the status bar after an update.

use alfonso_core::app_update::{DID_NOT_START, Said};
use alfonso_core::panes::settings::updates::Notes;
use alfonso_core::saved_copies::News;

use super::{Dialog, Opened, Stage};
use crate::panes::settings::{by_hand_page, failed_update_page, restart_page};
use crate::state::App;
use crate::voice::{Spot, VoiceBox, scenes as voice};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("app-restart-row", restart_page),
    ("app-restart-row-failed", failed_update_page),
    ("app-restart-row-by-hand", by_hand_page),
    ("app-restart", |s| question(s, Stage::Asking)),
    ("app-restart-recording", |s| {
        record(s);
        question(s, Stage::Asking);
    }),
    ("app-restart-pressed", |s| question(s, Stage::Restarting)),
    ("app-restart-waiting", |s| {
        let sentence = "Alfonso 0.1.1 is ready. CortexKit is being installed or updated right \
                        now, so try again when that is done.";
        question(s, said(sentence, true, false));
    }),
    ("app-restart-failed", |s| {
        let sentence = "Alfonso 0.1.1 could not be installed. The Alfonso you have was not \
                        changed.";
        question(s, said(sentence, false, false));
    }),
    ("app-restart-silent", |s| {
        question(s, said(DID_NOT_START, false, true));
    }),
    ("app-updated", |s| updated(s, true)),
    ("app-updated-plain", |s| updated(s, false)),
];

fn said(sentence: &str, calm: bool, again: bool) -> Stage {
    Stage::Said(Said {
        sentence: sentence.into(),
        calm,
        again,
    })
}

/// The question at `stage` over the page it opens from.
fn question(s: &mut App, stage: Stage) {
    restart_page(s);
    let since = crate::gate::now(s);
    s.open_dialog(
        s.windows.first_id(),
        Dialog::RestartAlfonso(Box::new(Opened {
            version: "0.1.1".into(),
            opening: 0,
            since,
            stage,
        })),
    );
}

/// A voice message under way in the first Fonso's chat, on another page.
pub(crate) fn record(s: &mut App) {
    let Some(agent) = crate::rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    let spot = Spot {
        at: VoiceBox::Chat {
            agent: agent.clone(),
        },
        alfonso: Some(agent),
        prefix: "chat-2".into(),
        field: "chat-2-field".into(),
    };
    voice::show(s, spot, Some(voice::recording()));
}

/// The first page after an update, with the report's link to its notes or
/// without one.
fn updated(s: &mut App, linked: bool) {
    let window = s.windows.first_id();
    let notes = linked
        .then(|| Notes::from_url("https://github.com/cortexkit/aft/releases/tag/v0.1.1"))
        .flatten();
    s.app_update.show_news(
        News {
            version: "0.1.1".into(),
            notes,
        },
        window,
    );
}
