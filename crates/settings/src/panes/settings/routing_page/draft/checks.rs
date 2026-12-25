//! Whether a page takes a change: that what the change is about stands on
//! it, that the setting isn't locked, and that its value is one the page
//! offers. It reads only what routing served and works out no rule itself.

use super::{Ask, Shut};
use crate::wire::routing_page::{
    AskedChange, Cell, Change, ChoiceKind, Number, Order, Page, Plan, RuleState, Setting,
    SourceKind, Strategy, Target, Task, TaskChoice,
};

/// Whether a change asked for earlier may still go: the settings `page`
/// starts from are the ones it was asked on, an order still has the entries
/// it had then, and the page takes the change.
pub(super) fn still_stands(page: &Page, ask: &Ask) -> Result<(), Shut> {
    if page.base != ask.base || entries_of(page, &ask.change) != ask.entries {
        return Err(Shut::Gone);
    }
    takes(page, &ask.change)
}

/// The entries of the order `change` replaces, by the value each is sent
/// with. None for any other change, and for a task without an order.
pub(super) fn entries_of(page: &Page, change: &AskedChange) -> Option<Vec<String>> {
    let AskedChange::Own(Change::TaskOrder { task: id, .. }) = change else {
        return None;
    };
    let order = followed(task(&page.tasks, id)?)?;
    Some(order.entries.iter().map(|e| e.value.clone()).collect())
}

/// Whether `page` takes `change` from the person now.
pub(super) fn takes(page: &Page, change: &AskedChange) -> Result<(), Shut> {
    let change = match change {
        AskedChange::Own(change) => change,
        AskedChange::Suggested(offered) => {
            if let Some(score) = offered.top_score() {
                return number(&page.quality_scale.top_score, Some(score));
            }
            let stands = page.notices.iter().any(|notice| {
                let suggestion = notice.suggestion.as_ref();
                suggestion.is_some_and(|suggestion| suggestion.change == *offered)
            });
            return if stands { Ok(()) } else { Err(Shut::Gone) };
        }
    };
    let task = |id: &str| task(&page.tasks, id).ok_or(Shut::Gone);
    let plan = |id: &str| plan(page, id).ok_or(Shut::Gone);
    match change {
        Change::QualityScale { top_score } => number(&page.quality_scale.top_score, *top_score),
        Change::Rule {
            target,
            task: id,
            state,
        } => {
            let cells = match target {
                Target::Model(id) => page.models.iter().find(|m| m.id == *id).map(|m| &m.tasks),
                Target::Plan(id) => Some(&plan(id)?.tasks),
            };
            let cell = cells.and_then(|cells| cells.get(id)).ok_or(Shut::Gone)?;
            rule(cell, target, task(id)?, *state)
        }
        Change::TaskChoice { task: id, choice } => {
            let choice = match choice {
                TaskChoice::Automatic => ChoiceKind::Automatic,
                TaskChoice::Order => ChoiceKind::Order,
            };
            offered(&task(id)?.choice, &choice)
        }
        Change::TaskOrder { task: id, .. } => {
            let order = followed(task(id)?).ok_or(Shut::Gone)?;
            unlocked(order.locked.is_some())
        }
        Change::BelowBar { task: id, action } => {
            offered(task(id)?.below_bar.as_ref().ok_or(Shut::Gone)?, action)
        }
        Change::Speed { task: id, speed } => {
            offered(task(id)?.speed.as_ref().ok_or(Shut::Gone)?, speed)
        }
        Change::KeepFree { plan: id, percent } => {
            let setting = plan(id)?.keep_free_percent.as_ref().ok_or(Shut::Gone)?;
            number(setting, Some(*percent))
        }
        Change::Strategy {
            plan: None,
            strategy,
        } => strategy_of_all(&page.plans, strategy),
        Change::Strategy {
            plan: Some(id),
            strategy,
        } => offered(&plan(id)?.strategy, strategy),
        Change::PaidAutomatic { plan: id, on } => {
            offered(plan(id)?.paid_automatic.as_ref().ok_or(Shut::Gone)?, on)
        }
        Change::PaidKeys { value } => {
            let setting = page.paid_keys.as_ref().ok_or(Shut::Gone)?;
            // Its card stands only while some plan has the switch for
            // automatic work on a key that charges for every call.
            if !page.plans.iter().any(|plan| plan.paid_automatic.is_some()) {
                return Err(Shut::Gone);
            }
            offered(setting, value)
        }
        // Either answer is taken, also the one that stands already: saving
        // it is what answers the question.
        Change::PaidChoice { plan: id, .. } => {
            let setting = plan(id)?.paid_automatic.as_ref().ok_or(Shut::Gone)?;
            unlocked(setting.locked.is_some())
        }
        Change::PanelSeats {
            task: id,
            class,
            wanted,
        } => {
            let panels = task(id)?.panels.as_deref().unwrap_or_default();
            let panel = panels.iter().find(|panel| panel.class == *class);
            number(
                &panel.ok_or(Shut::Gone)?.wanted,
                Some(Number::from(*wanted)),
            )
        }
    }
}

/// The task `id`, which may be a part of another one.
fn task<'a>(tasks: &'a [Task], id: &str) -> Option<&'a Task> {
    tasks.iter().find_map(|each| {
        if each.id == id {
            return Some(each);
        }
        task(&each.children, id)
    })
}

fn plan<'a>(page: &'a Page, id: &str) -> Option<&'a Plan> {
    page.plans.iter().find(|plan| plan.id == id)
}

/// The order `task` follows, while it follows one.
fn followed(task: &Task) -> Option<&Order> {
    task.order
        .as_ref()
        .filter(|_| task.choice.value == ChoiceKind::Order)
}

fn unlocked(locked: bool) -> Result<(), Shut> {
    if locked { Err(Shut::Locked) } else { Ok(()) }
}

fn allowed(allowed: bool) -> Result<(), Shut> {
    if allowed {
        Ok(())
    } else {
        Err(Shut::NotAllowed)
    }
}

/// For a setting that offers its values one by one.
fn offered<T: PartialEq>(setting: &Setting<T>, value: &T) -> Result<(), Shut> {
    unlocked(setting.locked.is_some())?;
    allowed(setting.options.contains(value))
}

/// For a setting with limits. A limit routing doesn't give is left for it to
/// judge. None is the quality scale following the strongest model, which no
/// limit is about.
fn number<T>(setting: &Setting<T>, value: Option<Number>) -> Result<(), Shut> {
    unlocked(setting.locked.is_some())?;
    allowed(value.is_none_or(|value| {
        setting.min.is_none_or(|min| value >= min) && setting.max.is_none_or(|max| value <= max)
    }))
}

/// A model that can't run here takes no rule: its cell says why instead.
/// Only a model has a plan to fall back to, and only when its rule is its
/// own. A chat never picks a model by itself.
fn rule(cell: &Cell, target: &Target, task: &Task, state: RuleState) -> Result<(), Shut> {
    unlocked(cell.locked.is_some() || cell.fixed.is_some())?;
    allowed(match state {
        RuleState::Automatic => task.choice.value != ChoiceKind::Chat,
        RuleState::Named | RuleState::Never => true,
        RuleState::Inherit => {
            matches!(target, Target::Model(_)) && cell.source.from == SourceKind::Own
        }
    })
}

/// The one setting for how sign-ins are used, for every plan that has no
/// strategy of its own. It is shown only while some plan has several
/// sign-ins. When every plan has its own strategy, all of them count, so
/// that the setting can still be changed.
fn strategy_of_all(plans: &[Plan], strategy: &Strategy) -> Result<(), Shut> {
    if !plans.iter().any(|plan| plan.accounts.len() > 1) {
        return Err(Shut::Gone);
    }
    let follows = |plan: &&Plan| plan.strategy.source.from != SourceKind::Own;
    let mut covered: Vec<&Plan> = plans.iter().filter(follows).collect();
    if covered.is_empty() {
        covered = plans.iter().collect();
    }
    unlocked(covered.iter().all(|plan| plan.strategy.locked.is_some()))?;
    let serves = |plan: &&Plan| plan.strategy.options.contains(strategy);
    allowed(covered.iter().all(serves))
}
