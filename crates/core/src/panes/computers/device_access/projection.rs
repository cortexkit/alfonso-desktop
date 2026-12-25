use std::collections::HashMap;

use super::{Access, Change, Kind, Module, Preview, Target, Use, UseRef, UseState};
use crate::wire::device_access::Aggregate;

pub fn reference(module: &str, item: &Use) -> UseRef {
    UseRef {
        module: module.into(),
        surface: Some(item.surface.clone()),
        name: item.name.clone(),
    }
}

pub fn find_use<'a>(access: &'a Access, key: &UseRef) -> Option<&'a Use> {
    let surface = key.surface.as_deref()?;
    access
        .modules
        .iter()
        .find(|module| module.module == key.module)?
        .uses()
        .find(|item| item.surface == surface && item.name == key.name)
}

/// Unavailable operations are not part of a switch's total.
pub fn counts<'a>(items: impl IntoIterator<Item = &'a Use>) -> (usize, usize) {
    items
        .into_iter()
        .fold((0, 0), |(on, total), item| match item.state {
            UseState::On => (on + 1, total + 1),
            UseState::Off => (on, total + 1),
            UseState::Unavailable => (on, total),
        })
}

pub fn aggregate((on, total): (usize, usize)) -> Aggregate {
    if on == 0 {
        Aggregate::Off
    } else if on == total {
        Aggregate::On
    } else {
        Aggregate::Mixed
    }
}

pub fn view_only(module: &Module) -> bool {
    module
        .uses()
        .any(|item| item.state == UseState::On && item.kind == Some(Kind::Read))
        && !module
            .uses()
            .any(|item| item.state == UseState::On && item.kind == Some(Kind::Change))
}

fn matches(item: &Use, target: &Target) -> bool {
    item.state != UseState::Unavailable
        && match target {
            Target::ViewOnly(_) => item.kind == Some(Kind::Change),
            Target::Use { surface, name, .. } => item.surface == *surface && item.name == *name,
            _ => true,
        }
}

fn available(module: &Module, target: &Target) -> bool {
    match target {
        Target::Group { group, .. } => module
            .groups
            .iter()
            .find(|g| g.id == *group)
            .is_some_and(|group| group.operations.iter().any(|item| matches(item, target))),
        _ => module.uses().any(|item| matches(item, target)),
    }
}

pub fn toggle(access: &Access, target: Target) -> Option<Change> {
    let module = access
        .modules
        .iter()
        .find(|module| module.module == target.module())?;
    if !available(module, &target) {
        return None;
    }
    let enabled = match &target {
        Target::ViewOnly(_) => !view_only(module),
        Target::Group { group, .. } => {
            module.groups.iter().find(|g| g.id == *group)?.state != Aggregate::On
        }
        Target::Module(_) => module.state != Aggregate::On,
        Target::Use { surface, name, .. } => {
            module
                .uses()
                .find(|item| item.surface == *surface && item.name == *name)?
                .state
                != UseState::On
        }
    };
    Some(Change { target, enabled })
}

fn apply(access: &mut Access, change: &Change, refused: &HashMap<UseRef, UseState>) -> bool {
    let Some(module) = access
        .modules
        .iter_mut()
        .find(|m| m.module == change.target.module())
    else {
        return false;
    };
    let mut group_items: Box<dyn Iterator<Item = &mut Use> + '_> = match &change.target {
        Target::Group { group, .. } => match module.groups.iter_mut().find(|g| g.id == *group) {
            Some(g) => Box::new(g.operations.iter_mut()),
            None => return false,
        },
        _ => Box::new(
            module.operations.iter_mut().chain(
                module
                    .groups
                    .iter_mut()
                    .flat_map(|group| &mut group.operations),
            ),
        ),
    };
    let enabled = change.enabled ^ matches!(&change.target, Target::ViewOnly(_));
    let state = if enabled { UseState::On } else { UseState::Off };
    let mut changed = false;
    for item in &mut group_items {
        if matches(item, &change.target)
            && !(enabled && refused.contains_key(&reference(&module.module, item)))
            && item.state != state
        {
            item.state = state;
            changed = true;
        }
    }
    changed
}

pub fn rebase(access: &Access, changes: &mut Vec<Change>) {
    changes.retain(|change| {
        access
            .modules
            .iter()
            .find(|module| module.module == change.target.module())
            .is_some_and(|module| available(module, &change.target))
    });
}

pub fn changes_reported_state(access: &Access, change: &Change) -> bool {
    apply(&mut access.clone(), change, &HashMap::new())
}

pub struct Projection {
    pub access: Access,
    pub direct_count: usize,
    pub difference: Vec<(UseRef, UseState)>,
}

pub fn project(access: &Access, changes: &[Change], preview: Option<&Preview>) -> Projection {
    let mut draft = access.clone();
    let refused: HashMap<_, _> = preview
        .into_iter()
        .flat_map(|p| &p.refused)
        .filter_map(|refusal| {
            find_use(access, &refusal.target).map(|item| (refusal.target.clone(), item.state))
        })
        .collect();
    for change in changes {
        apply(&mut draft, change, &refused);
    }
    let states = |access: &Access| -> Vec<_> {
        access
            .modules
            .iter()
            .flat_map(|m| {
                m.uses()
                    .map(|item| (reference(&m.module, item), item.state))
            })
            .collect()
    };
    let before = states(access);
    let direct_count = before
        .iter()
        .zip(states(&draft))
        .filter(|((_, before), (_, after))| *before != *after)
        .count();
    let also: HashMap<_, _> = preview
        .into_iter()
        .flat_map(|p| {
            p.also_on
                .iter()
                .map(|r| (r.clone(), UseState::On))
                .chain(p.also_off.iter().map(|r| (r.clone(), UseState::Off)))
        })
        .collect();
    for module in &mut draft.modules {
        for item in module.operations.iter_mut().chain(
            module
                .groups
                .iter_mut()
                .flat_map(|group| &mut group.operations),
        ) {
            if item.state != UseState::Unavailable
                && let Some(state) = also.get(&reference(&module.module, item))
            {
                item.state = *state;
            }
        }
        module.state = aggregate(counts(module.uses()));
        module.view_only = view_only(module);
        for group in &mut module.groups {
            group.state = aggregate(counts(&group.operations));
        }
    }
    let difference = before
        .into_iter()
        .zip(states(&draft))
        .filter_map(|((_, before), (key, after))| (before != after).then_some((key, after)))
        .collect();
    Projection {
        access: draft,
        direct_count,
        difference,
    }
}
