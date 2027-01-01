use alfonso_core::wire::consent;
use serde_json::Value;

use super::{App, By, calm_card_samples, open};

pub(crate) fn draw(s: &mut App, name: &str, recording: &str) {
    if s.sample() {
        let card = serde_json::from_str(recording).expect("recorded approval card");
        show(s, name, &card);
    }
}

pub(super) fn show(s: &mut App, name: &str, filed: &Value) {
    assert!(s.sample());
    let reply = calm_card_samples::listed(name, filed, s.model.now);
    let (cards, more, skipped) = consent::page(reply.to_string().as_bytes()).expect("listed card");
    assert!(more.is_none() && skipped.is_empty(), "{name}: {skipped:?}");
    let [card]: [_; 1] = cards.try_into().expect("one listed card");
    s.data.approvals.cards.clear();
    s.data.approvals.cards.insert(card.id.clone(), card);
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    s.show_view_keyed(crate::views::NEEDS_PLACE);
    assert!(open(s, By::Itself(s.windows.first_id()), name));
}
