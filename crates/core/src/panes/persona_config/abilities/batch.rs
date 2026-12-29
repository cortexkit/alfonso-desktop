use super::{Abilities, Ability, Asked, Change, Computers, Refusal, State, here, plugins};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RowRefusal {
    Reason(Refusal),
    AlsoRefused,
    /// The access was saved, but not that the Alfonso may make changes, which
    /// was asked for.
    OnlyReading,
    /// It was turned on, and its choices answered for another version than
    /// the list's, so none could be shown.
    Outdated,
}

/// Whether the reason describes something about the first ability alone,
/// not something we can say of the other named abilities.
fn specific(reason: &Refusal) -> bool {
    matches!(
        reason,
        Refusal::Changed
            | Refusal::SetupNeeded
            | Refusal::SourceMissing { .. }
            | Refusal::SetupDeclined
            | Refusal::NothingToPick
            | Refusal::NotInstalled
            | Refusal::NotOffered
            | Refusal::AddressInvalid
            | Refusal::AddressTaken(_)
    )
}

impl Abilities {
    /// Ends a batch without clearing any of the person's picks or checks.
    /// Only the first named row can show an ability-specific reason.
    pub fn refuse_batch(&mut self, changes: &[Change], reason: &Refusal, named: &[String]) {
        for change in changes {
            if !self.sending.remove(&change.ability) {
                continue;
            }
            if let Some(index) = named.iter().position(|name| name == &change.ability) {
                let refusal = if index > 0 && specific(reason) {
                    RowRefusal::AlsoRefused
                } else {
                    RowRefusal::Reason(reason.clone())
                };
                self.refused.insert(change.ability.clone(), (true, refusal));
            }
        }
    }

    /// What `changes` are made over, for a grant whose answer may be lost:
    /// each ability on or off as its last confirmed change left it, where
    /// `list` may still be the one before it. Taken from such a list alone,
    /// an ability an earlier Save turned on would look turned on by this
    /// grant.
    pub fn batch_before(&self, changes: &[Change], list: &[Ability]) -> Option<BatchBefore> {
        BatchBefore::over(changes, list, |row| {
            let state = match self.saved_on(row) {
                Some(true) => State::Granted,
                Some(false) => State::None,
                None => row.state,
            };
            (state, self.saved_changes(row))
        })
    }
}

/// A refusal of the Save's whole grant, with no row named for its reason.
pub fn batch_refusal_words(
    reason: &Refusal,
    computer: Option<&str>,
    place: super::Place<'_>,
) -> String {
    let check = here(computer);
    let (ability, admits) = match place {
        super::Place::Paired { name, .. } => (plugins::computer(name), plugins::computer(name)),
        _ => (check, "this computer"),
    };
    if specific(reason) {
        return "Nothing was saved. Check the abilities and try again.".into();
    }
    super::refusal_detail(
        reason,
        "",
        Computers {
            check,
            ability,
            admits,
            local: !matches!(place, super::Place::Paired { .. }),
        },
        Asked::TurnOn,
        None,
        "Nothing was saved",
        "off",
    )
}

/// The abilities a grant was made over. A list can establish whether a new
/// grant is on, and whether changes were turned on or off, but not whether a
/// previously granted ability's picks changed.
#[derive(Clone, Debug)]
pub struct BatchBefore {
    pub changes: Vec<Change>,
    listed: Vec<Before>,
}

/// One ability before the grant.
#[derive(Clone, Debug)]
struct Before {
    version: String,
    state: State,
    changes: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checked {
    /// With whether each ability may make changes now, in the grant's order,
    /// where the list says.
    Saved(Vec<Option<bool>>),
    NotSaved,
    Unknown,
}

impl BatchBefore {
    /// What `changes` are made over, by `list` alone. A page that may have
    /// had a change confirmed since that list was read takes
    /// [`Abilities::batch_before`] instead.
    pub fn new(changes: &[Change], list: &[Ability]) -> Option<Self> {
        Self::over(changes, list, |row| (row.state, row.changes))
    }

    fn over(
        changes: &[Change],
        list: &[Ability],
        stood: impl Fn(&Ability) -> (State, Option<bool>),
    ) -> Option<Self> {
        let listed = changes
            .iter()
            .map(|change| {
                let row = listed_once(list, &change.ability)?;
                let (state, changes) = stood(row);
                Some(Before {
                    version: row.version.clone(),
                    state,
                    changes,
                })
            })
            .collect::<Option<_>>()?;
        Some(Self {
            changes: changes.to_vec(),
            listed,
        })
    }

    /// What a single read after a lost answer can establish about the batch.
    pub fn checked(&self, list: Option<&[Ability]>) -> Checked {
        let Some(list) = list else {
            return Checked::Unknown;
        };
        let mut on = 0;
        let mut off = 0;
        let mut may_change = Vec::with_capacity(self.changes.len());
        for (change, before) in self.changes.iter().zip(&self.listed) {
            let Some(row) =
                listed_once(list, &change.ability).filter(|row| row.version == before.version)
            else {
                return Checked::Unknown;
            };
            may_change.push(row.changes);
            match (before.state, row.state) {
                (State::None, State::None) => off += 1,
                (State::None, State::Granted) => on += 1,
                // The picks go with the tick for changes, so changes that
                // stand as asked, and didn't before, mean both were saved.
                (State::Granted, State::Granted) => {
                    let asked = change.item().and_then(|item| item.changes);
                    on += usize::from(
                        asked.is_some() && row.changes == asked && before.changes != asked,
                    );
                }
                _ => return Checked::Unknown,
            }
        }
        if on == self.changes.len() && on != 0 {
            Checked::Saved(may_change)
        } else if on == 0 && off != 0 {
            Checked::NotSaved
        } else {
            Checked::Unknown
        }
    }
}

fn listed_once<'a>(list: &'a [Ability], id: &str) -> Option<&'a Ability> {
    let mut matching = list.iter().filter(|row| row.ability == id);
    let first = matching.next()?;
    matching.next().is_none().then_some(first)
}
