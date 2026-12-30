//! A keyboard or assistive pick lasts while both its id and folder still fit.

use crate::gate::Operation;
use crate::wire::consent::folder_choice::{Chooser, Words, renewed};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    id: String,
    folder: String,
}

impl From<&Words> for Pick {
    fn from(words: &Words) -> Self {
        Self {
            id: words.id.clone(),
            folder: words.folder.clone(),
        }
    }
}

impl Pick {
    pub fn index(&self, chooser: &Chooser) -> Option<usize> {
        renewed((&self.id, &self.folder), chooser)
    }
}

pub fn selected(chooser: &Chooser, pick: Option<&Pick>) -> usize {
    pick.and_then(|pick| pick.index(chooser))
        .unwrap_or(chooser.suggested)
}

/// Stops at either end. Non-offered path pieces have no place in this order.
pub fn step(chooser: &Chooser, pick: Option<&Pick>, wider: bool) -> Pick {
    let at = selected(chooser, pick);
    let next = if wider {
        at.saturating_sub(1)
    } else {
        (at + 1).min(chooser.choices.len() - 1)
    };
    (&chooser.choices[next]).into()
}

/// The gate confirmation cannot carry over to another folder or card revision,
/// even if the labels happen to match or a choice id is used again.
pub fn operation(card: &str, choice: &str, shown: &str, revision: u64) -> Operation {
    super::operation(
        card,
        &format!("Allow {}", serde_json::json!([choice, shown, revision])),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::consent::{self, folder_choice::sample};

    #[test]
    fn a_pick_moves_one_offered_folder_and_is_kept_only_for_the_same_id_and_path() {
        let value = sample::card(true, sample::PathStyle::Mac);
        let card = consent::card(&value).unwrap();
        let (_, chooser) = card.folder_choices().unwrap();
        let wider = step(chooser, None, true);
        assert_eq!(
            chooser.choices[selected(chooser, Some(&wider))].id,
            sample::WIDER
        );
        assert_eq!(
            step(chooser, Some(&wider), false).index(chooser),
            Some(chooser.suggested)
        );
        let first = Pick::from(&chooser.choices[0]);
        assert_eq!(step(chooser, Some(&first), true), first);
        let mut changed = chooser.clone();
        changed.choices[selected(chooser, Some(&wider))]
            .folder
            .push_str("-other");
        assert_eq!(selected(&changed, Some(&wider)), changed.suggested);
    }
}
