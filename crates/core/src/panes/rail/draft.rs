//! How a press in the filter's tree changes a window's choice, and the
//! words that name a choice. The filter works on a copy of the window's
//! [`RailList`], which Apply puts in place and Cancel drops, so nothing here
//! touches the rail until then.
//!
//! Every press addresses a [`Choice`], an id and never a row's place or
//! name, so a rename between a press and its release changes nothing it
//! does. Each takes the whole tree, not what a search leaves in sight: a
//! press on a workspace takes in its hidden projects too.

use super::{Choice, NO_PROJECT, NO_WORKSPACE, RailList, Tree, tree::Mark};

#[cfg(test)]
mod tests;

/// What the filter's foot says with nothing chosen.
pub const ALL_WORKSPACES: &str = "All workspaces";

impl RailList {
    /// Turns the box of `choice` on or off.
    ///
    /// - With every workspace shown, it starts a choice of just that one.
    /// - A box that is off goes on, beside what is already chosen.
    /// - A workspace partly on takes the place of what is chosen under it.
    /// - A whole workspace goes off with everything chosen under it.
    /// - A project or bucket of a whole workspace goes off and leaves the
    ///   workspace's other known projects and buckets chosen.
    ///
    /// When the last choice goes, every workspace is shown again.
    pub fn toggle(&mut self, choice: &Choice, tree: &Tree) {
        if self.choices.is_empty() {
            self.choices.push(choice.clone());
            return;
        }
        match tree.mark(choice, &self.choices) {
            Mark::Off => self.choices.push(choice.clone()),
            Mark::Part => {
                self.drop_under(choice, tree);
                self.choices.push(choice.clone());
            }
            Mark::On if choice.is_whole() => {
                self.choices.retain(|chosen| chosen != choice);
                self.drop_under(choice, tree);
            }
            Mark::On => {
                let whole = tree
                    .parent(choice)
                    .filter(|parent| self.choices.contains(parent));
                self.choices.retain(|chosen| chosen != choice);
                let Some(whole) = whole else {
                    return;
                };
                self.choices.retain(|chosen| *chosen != whole);
                let others = tree.branch(&whole).map_or(&[][..], |b| &b.leaves[..]);
                for leaf in others {
                    if leaf.choice != *choice && !self.choices.contains(&leaf.choice) {
                        self.choices.push(leaf.choice.clone());
                    }
                }
            }
        }
    }

    /// Takes off every choice the tree now places under `whole`.
    fn drop_under(&mut self, whole: &Choice, tree: &Tree) {
        self.choices
            .retain(|chosen| tree.parent(chosen).as_ref() != Some(whole));
    }

    /// Shows every workspace again. The sort stays as chosen.
    pub fn clear(&mut self) {
        self.choices.clear();
    }

    /// The choices that count, each once, in the order chosen: a project or
    /// bucket the tree places under a workspace also chosen whole is part of
    /// that workspace and doesn't count again.
    pub fn counted(&self, tree: &Tree) -> Vec<&Choice> {
        let mut counted: Vec<&Choice> = Vec::new();
        for choice in &self.choices {
            let covered = tree
                .parent(choice)
                .is_some_and(|parent| self.choices.contains(&parent));
            if !covered && !counted.contains(&choice) {
                counted.push(choice);
            }
        }
        counted
    }

    /// What an applied filter shows. Name up to three choices when all their
    /// names are known; otherwise count workspaces, projects or mixed choices.
    /// An unnamed single choice is "1 selected" rather than a made-up name.
    pub fn showing(&self, tree: &Tree) -> Option<String> {
        let counted = self.counted(tree);
        if counted.len() <= 3 {
            let names: Option<Vec<_>> = counted.iter().map(|choice| named(choice, tree)).collect();
            if let Some(names) = names {
                return match names.as_slice() {
                    [] => None,
                    [one] => Some(one.clone()),
                    [one, two] => Some(format!("{one} and {two}")),
                    [one, two, three] => Some(format!("{one}, {two} and {three}")),
                    _ => unreachable!(),
                };
            }
        }
        let words = match counted.as_slice() {
            [_] => "1 selected".to_owned(),
            many if many.iter().all(|choice| choice.is_whole()) => {
                format!("{} workspaces", many.len())
            }
            many if many.iter().all(|choice| !choice.is_whole()) => {
                format!("{} projects", many.len())
            }
            many => format!("{} selected", many.len()),
        };
        Some(words)
    }

    /// The words at the foot of the filter: "All workspaces", or how many
    /// choices count. A search or a folded workspace changes neither.
    pub fn foot(&self, tree: &Tree) -> String {
        match self.counted(tree).len() {
            0 => ALL_WORKSPACES.to_owned(),
            n => format!("{n} selected"),
        }
    }
}

/// The name of one choice on its own. A No project bucket is named with its
/// workspace, as "Studio / No project".
fn named(choice: &Choice, tree: &Tree) -> Option<String> {
    match choice {
        Choice::NoProject(Some(id)) => {
            let workspace = tree.name(&Choice::Workspace(id.clone()))?;
            Some(format!("{workspace} / {NO_PROJECT}"))
        }
        Choice::NoProject(None) => Some(format!("{NO_WORKSPACE} / {NO_PROJECT}")),
        _ => tree.name(choice).map(str::to_owned),
    }
}
