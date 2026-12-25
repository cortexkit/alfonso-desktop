//! Pictures of a Basal flow card with the "Connect what it needs" rows, in
//! the rest, signing and all-connected states drawn from the samples, a key
//! form opened under a row, long names in every place a name goes, the
//! question whether a new key also serves voice and media, and the
//! Catalog's own install review with needs.

use alfonso_core::wire::consent::Card;
use alfonso_core::wire::vault_cards::home;

use super::{Dialog, open, vault_access_scenes::CONFIRMED_HOME};
use crate::panes::sign_ins::connect_samples::{self as samples, Look, PROVIDERS};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-connect-rest", |s| {
        show(s, Look::Rest, Extra::None)
    }),
    ("approval-connect-signing", |s| {
        show(s, Look::Signing, Extra::None)
    }),
    ("approval-connect-done", |s| {
        show(s, Look::Done, Extra::None)
    }),
    ("approval-connect-key-form", |s| {
        show(s, Look::Rest, Extra::KeyForm)
    }),
    ("approval-connect-long", |s| {
        show(s, Look::Rest, Extra::Long)
    }),
    ("approval-connect-media", show_media),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Extra {
    None,
    /// App Store Connect's key form open under its row.
    KeyForm,
    /// A long service name, a long account and a long card title.
    Long,
}

/// Puts `card` before the person over the Asks place, as the approval
/// scenes do, with this computer's vault able to approve.
pub(crate) fn install(s: &mut App, card: Card) -> String {
    let id = card.id.clone();
    s.data.approvals.cards.clear();
    s.data.approvals.cards.insert(id.clone(), card);
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    s.show_view_keyed(crate::views::NEEDS_PLACE);
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.vault_home = super::vault_home::Read::Settled(home::decode(CONFIRMED_HOME));
    }
    id
}

fn show(s: &mut App, look: Look, extra: Extra) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    samples::rows(s, look);
    let now = s.model.now;
    let mut card = samples::flow_card(&PROVIDERS, now + 26 * 60_000);
    card.created_at = now - 2 * 60_000;
    if extra == Extra::Long {
        let long = "StoryboardPreviewAccessibilityVerification".repeat(2);
        card.prompt = format!("Install {long}?");
        samples::lengthen(s, &long);
    }
    install(s, card);
    if extra == Extra::KeyForm {
        samples::open_key_form(s);
    }
}

/// OpenAI's row asking whether its new key also serves voice and media, as
/// Add key… opens it while the vault's recorded catalog asks it, with App
/// Store Connect's row under it.
fn show_media(s: &mut App) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    samples::media_rows(s, samples::REFERENCE, samples::safety_catalog("ask"));
    let now = s.model.now;
    let mut card = samples::flow_card(&samples::MEDIA_PROVIDERS, now + 26 * 60_000);
    card.created_at = now - 2 * 60_000;
    install(s, card);
    samples::open_media_step(s);
}
