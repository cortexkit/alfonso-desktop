//! Pictures of an approval card's temporary preview in each state it can
//! be in: opening, the text shown, the 80 KiB text cut at
//! the size limit, a failed open, the card changed under its text, and the
//! Approvals list row that names the text. They are drawn from Cingulate's
//! `transient-preview-v1` samples: the Mail draft card the local desktop
//! lists, with its recorded `consent.preview_open` reply, and the cut
//! text's card and reply. A picture sends nothing: each reply is put in
//! place as it was recorded.

use alfonso_core::wire::consent::{self, Card};
use serde_json::Value;

use super::preview::{self, Picture};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-temporary-preview-loading", |s| {
        show(s, Look::Loading)
    }),
    ("approval-temporary-preview-shown", |s| show(s, Look::Shown)),
    ("approval-temporary-preview-long", |s| show(s, Look::Long)),
    ("approval-temporary-preview-failed", |s| {
        show(s, Look::Failed)
    }),
    ("approval-temporary-preview-changed", |s| {
        show(s, Look::Changed)
    }),
    ("approvals-panel-temporary-preview", panel),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Loading,
    Shown,
    Long,
    Failed,
    Changed,
}

const MAIL: &str = include_str!("../../../fixtures/transient-preview-v1/local-desktop.json");
const CUT: &str = include_str!("../../../fixtures/transient-preview-v1/cut-notice.json");

/// The card a sample lists and its recorded open, with the card's times
/// moved to the sample clock: filed just now, a minute to answer.
fn sample(s: &App, file: &str) -> (Card, Vec<u8>) {
    let file: Value = serde_json::from_str(file).expect("pinned sample");
    let mut card = consent::card(&file["get"]["reply"]["result"]).expect("pinned card");
    let now = s.model.now;
    card.created_at = now;
    card.expires_at = Some(now + 60_000);
    let reply = serde_json::to_vec(&file["preview_open"]["reply"]).expect("pinned reply");
    (card, reply)
}

fn show(s: &mut App, look: Look) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let (card, reply) = sample(s, if look == Look::Long { CUT } else { MAIL });
    super::connect_scenes::install(s, card);
    let which = s.windows.first_id();
    preview::picture(
        s,
        which,
        match look {
            Look::Loading => Picture::Opening,
            Look::Shown | Look::Long => Picture::Text(&reply),
            Look::Failed => Picture::Failed,
            Look::Changed => Picture::Changed,
        },
    );
}

/// The Approvals list open over the page with the Mail draft card, which
/// names its text by the text's label only.
fn panel(s: &mut App) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let (card, _) = sample(s, MAIL);
    crate::approvals_panel::scenes::only(s, vec![card]);
}
