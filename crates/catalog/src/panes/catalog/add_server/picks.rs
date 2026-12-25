//! Which Alfonsos may use an added server: the person picks among those
//! that live on this computer now, since the access works only here.
//!
//! The list follows the fleet's own order, each Alfonso once. Only an
//! Alfonso known to be bound here is offered: one archived, waiting for a
//! link, out of date, moving, or read from another computer is not, and an
//! Alfonso is never taken to be here because nothing says it is elsewhere.
//! Each pick is checked again when Add server is pressed and before the add
//! goes out: a pick whose name, workspace or binding changed, or that is no
//! longer offered, holds the add back until the person looks again. Nothing
//! is ever added to or taken from the picks on the app's own.

use std::collections::HashSet;

/// Where one Alfonso of the fleet stands, as the window knows it now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Bound to this computer, through the binding with this number.
    Here {
        binding: u64,
    },
    Archived,
    /// Waiting for a paired computer's link.
    Waiting,
    /// What the app holds of it is out of date.
    Stale,
    /// Moving between computers.
    Moving,
    /// Read from another computer.
    Elsewhere,
    /// Where it lives isn't decided yet.
    Undecided,
}

/// One Alfonso of the fleet, in the fleet's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fact<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// The workspace's name, which tells same-named Alfonsos apart.
    pub workspace: Option<&'a str>,
    pub standing: Standing,
}

/// An Alfonso that may be picked, as it was when listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub workspace: Option<String>,
    pub binding: u64,
}

/// The Alfonsos that may be picked, in the fleet's order. An id the fleet
/// lists twice is offered at most once, as its first listing says.
pub fn candidates<'a>(fleet: impl IntoIterator<Item = Fact<'a>>) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    fleet
        .into_iter()
        .filter(|fact| seen.insert(fact.id))
        .filter_map(|fact| match fact.standing {
            Standing::Here { binding } => Some(Candidate {
                id: fact.id.to_owned(),
                name: fact.name.to_owned(),
                workspace: fact.workspace.map(str::to_owned),
                binding,
            }),
            _ => None,
        })
        .collect()
}

/// The picks, by id, that are no longer offered exactly as they were
/// picked: gone from the list, renamed, moved to another workspace or bound
/// anew. Empty when every pick still stands.
pub fn changed<'a>(picks: &'a [Candidate], now: &[Candidate]) -> Vec<&'a str> {
    picks
        .iter()
        .filter(|pick| !now.contains(pick))
        .map(|pick| pick.id.as_str())
        .collect()
}

/// The ids a request sends for `picks`, in the order they were listed.
pub fn ids(picks: &[Candidate]) -> Vec<String> {
    picks.iter().map(|pick| pick.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here<'a>(id: &'a str, name: &'a str, binding: u64) -> Fact<'a> {
        Fact {
            id,
            name,
            workspace: Some("Studio"),
            standing: Standing::Here { binding },
        }
    }

    #[test]
    fn the_list_keeps_the_fleets_order_once_per_id_and_only_alfonsos_bound_here() {
        let away = |id, standing| Fact {
            standing,
            ..here(id, id, 0)
        };
        let fleet = [
            here("bo", "Bo", 4),
            away("archived", Standing::Archived),
            here("ada", "Ada", 2),
            away("waiting", Standing::Waiting),
            away("stale", Standing::Stale),
            // A second listing of an id is passed over, whatever it says.
            here("bo", "Bo again", 9),
            away("moving", Standing::Moving),
            away("remote", Standing::Elsewhere),
            away("undecided", Standing::Undecided),
            here("cy", "Cy", 7),
        ];
        let offered = candidates(fleet);
        let names: Vec<(&str, &str, u64)> = offered
            .iter()
            .map(|pick| (pick.id.as_str(), pick.name.as_str(), pick.binding))
            .collect();
        assert_eq!(names, [("bo", "Bo", 4), ("ada", "Ada", 2), ("cy", "Cy", 7)]);
        // The first listing decides: an id first listed as away isn't
        // offered because a later listing says it is here.
        let offered = candidates([away("ada", Standing::Elsewhere), here("ada", "Ada", 2)]);
        assert!(offered.is_empty());
    }

    #[test]
    fn a_pick_renamed_moved_rebound_or_gone_is_changed() {
        let now = candidates([here("ada", "Ada", 2), here("bo", "Bo", 4)]);
        let picks = now.clone();
        assert!(changed(&picks, &now).is_empty());
        assert_eq!(ids(&picks), ["ada", "bo"]);
        let renamed = candidates([here("ada", "Ada L", 2), here("bo", "Bo", 4)]);
        assert_eq!(changed(&picks, &renamed), ["ada"]);
        let rebound = candidates([here("ada", "Ada", 3), here("bo", "Bo", 4)]);
        assert_eq!(changed(&picks, &rebound), ["ada"]);
        let moved = candidates([
            Fact {
                workspace: Some("Annex"),
                ..here("ada", "Ada", 2)
            },
            here("bo", "Bo", 4),
        ]);
        assert_eq!(changed(&picks, &moved), ["ada"]);
        let gone = candidates([
            here("ada", "Ada", 2),
            Fact {
                standing: Standing::Moving,
                ..here("bo", "Bo", 4)
            },
        ]);
        assert_eq!(changed(&picks, &gone), ["bo"]);
    }
}
