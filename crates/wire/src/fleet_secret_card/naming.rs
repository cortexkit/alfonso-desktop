//! What the app calls the paired computer whose list holds a fleet card.
//! The card's Computer row, its question about a sudo password and the
//! picture of where that password goes say it, so the person sees where the
//! card is. It is display text: nothing compares, signs or sends it, and the
//! app may learn it, or another, while the card is open. [`only_renamed`]
//! tells that from a changed request.

use crate::model::Ask;
use crate::model::asks_differently;
use crate::vault_view::{self, COMPUTER, ISSUED_BY, PlaceKind, Route};

/// What `ask`'s Computer row calls the computer whose list holds it.
fn called(ask: &Ask) -> Option<&str> {
    let item = ask.vault.as_ref()?.items.first()?;
    let (_, name) = item.rows.iter().find(|(label, _)| label == COMPUTER)?;
    Some(name)
}

/// What the question calls the computer its Computer row calls `row`.
fn in_question(row: &str) -> String {
    let name = (row != vault_view::ANOTHER_COMPUTER).then_some(row);
    Route::Paired(name).in_sentence()
}

/// Whether `now` is the fleet card `was` with nothing changed but the name
/// of the paired computer whose list holds it: the same computer, by its
/// fingerprint, and every other word, answer and fact the same.
pub fn only_renamed(was: &Ask, now: &Ask) -> bool {
    let computer = |ask: &Ask| ask.approval.as_ref().and_then(|info| info.computer.clone());
    let (Some(before), Some(after)) = (called(was), called(now)) else {
        return false;
    };
    if before == after || computer(was).is_none() || computer(was) != computer(now) {
        return false;
    }
    let mut renamed = was.clone();
    let question = |row: &str| vault_view::sudo_question(&in_question(row));
    let (asked, asks) = (question(before), question(after));
    let Some(vault) = &mut renamed.vault else {
        return false;
    };
    for question in vault.header.iter_mut().chain([&mut renamed.q]) {
        if *question == asked {
            question.clone_from(&asks);
        }
    }
    for item in &mut vault.items {
        // A card that offers signed records was filed by that same computer
        // and names no other for it, so that row says the name as well.
        let issuer = !item.records.is_empty();
        for (label, name) in &mut item.rows {
            if (label == COMPUTER || (issuer && label == ISSUED_BY)) && name == before {
                after.clone_into(name);
            }
        }
        // The picture of where a sudo password goes names it as well.
        let place = item.place.as_mut();
        if let Some(place) =
            place.filter(|place| place.kind == PlaceKind::Computer && place.name == before)
        {
            after.clone_into(&mut place.name);
        }
    }
    !asks_differently(&renamed, now)
}
