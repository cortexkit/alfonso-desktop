//! The Alfonso picker over the Flows list, which says whose flows the list
//! is read for. Picking an Alfonso asks basal (the module that runs flows)
//! for the flows that reach it: those for every Alfonso, its own and its
//! workspaces'. So any Alfonso can be picked, and the picker lists them
//! all, with no count beside a name that the list it opens could
//! contradict.

use crate::model::{Agent, Model};
use crate::wire::flows::Scope;

/// The picker's first row and the button's words while it is picked.
pub const EVERY_ALFONSO: &str = "Every Fonso";
/// The placeholder in the picker's search field.
pub const FIND_ALFONSO: &str = "Find a Fonso";
/// The picker's one line when the typed words match no name.
pub const NO_ALFONSO_MATCHES: &str = "No Fonso matches";
/// What a screen reader calls the picker's list.
pub const ALFONSOS: &str = "Fonsos";

/// One row of the Alfonso picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeChoice<'a> {
    /// What picking the row reads the list for.
    pub scope: Scope,
    /// The row's name.
    pub label: &'a str,
}

/// The picker's rows in order: every Alfonso first, then each Alfonso of
/// `order`, the rail's order. The current pick stays listed after them when
/// `order` leaves it out, as it does an Alfonso archived since it was
/// picked, so the check mark always has a row.
pub fn scope_choices<'a>(
    order: &[&'a Agent],
    scope: &Scope,
    model: &'a Model,
) -> Vec<ScopeChoice<'a>> {
    let mut choices = vec![ScopeChoice {
        scope: None,
        label: EVERY_ALFONSO,
    }];
    choices.extend(order.iter().map(|agent| ScopeChoice {
        scope: Some(agent.id.clone()),
        label: &agent.name,
    }));
    if let Some(picked) = scope
        && !order.iter().any(|agent| &agent.id == picked)
        && let Some(agent) = model.agent(picked)
    {
        choices.push(ScopeChoice {
            scope: Some(agent.id.clone()),
            label: &agent.name,
        });
    }
    choices
}

/// What the picker's button says: every Alfonso, or the picked Alfonso's
/// name, or a dash for one this computer no longer knows.
pub fn scope_label<'a>(scope: &Scope, model: &'a Model) -> &'a str {
    match scope {
        Some(agent) => model.agent(agent).map_or("—", |agent| agent.name.as_str()),
        None => EVERY_ALFONSO,
    }
}

/// What a screen reader hears for the picker's button: what it narrows and
/// the current pick.
pub fn scope_spoken(scope: &Scope, model: &Model) -> String {
    match scope {
        Some(_) => format!("Automations for {}", scope_label(scope, model)),
        None => "Automations for every Fonso".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::rail::{RailList, order};

    #[test]
    fn the_alfonso_picker_lists_every_alfonso_then_the_rails_order() {
        let model = Model::sample(0);
        let order = order(&model, &RailList::default());
        let choices = scope_choices(&order, &None, &model);
        assert_eq!(choices.len(), order.len() + 1);
        assert_eq!(
            choices[0],
            ScopeChoice {
                scope: None,
                label: "Every Fonso"
            }
        );
        for (choice, agent) in choices[1..].iter().zip(&order) {
            assert_eq!(choice.scope.as_deref(), Some(agent.id.as_str()));
            assert_eq!(choice.label, agent.name);
        }
    }

    #[test]
    fn a_pick_the_order_leaves_out_stays_listed_and_an_unknown_one_reads_as_a_dash() {
        let model = Model::sample(0);
        let order = order(&model, &RailList::default());
        let left_out = order[2].id.clone();
        let shorter: Vec<_> = order
            .iter()
            .copied()
            .filter(|agent| agent.id != left_out)
            .collect();
        let choices = scope_choices(&shorter, &Some(left_out.clone()), &model);
        assert_eq!(choices.len(), order.len() + 1);
        assert_eq!(
            choices.last().and_then(|choice| choice.scope.as_deref()),
            Some(left_out.as_str())
        );
        let gone = Some("an-alfonso-since-removed".to_owned());
        assert_eq!(scope_choices(&order, &gone, &model).len(), order.len() + 1);
        assert_eq!(scope_label(&gone, &model), "—");
        assert_eq!(scope_label(&None, &model), "Every Fonso");
        assert_eq!(scope_spoken(&None, &model), "Automations for every Fonso");
        assert_eq!(
            scope_spoken(&Some(left_out.clone()), &model),
            format!("Automations for {}", model.agent(&left_out).unwrap().name)
        );
    }
}
