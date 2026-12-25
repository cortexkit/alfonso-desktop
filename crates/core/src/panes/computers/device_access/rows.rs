use std::collections::HashSet;

use super::{count, counts, unavailable, use_label, view_only};
use crate::wire::device_access::{Access, Aggregate, Kind, Target, Use, UseState};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    open: HashSet<Target>,
    selected: Option<Target>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub target: Target,
    pub parent: Option<Target>,
    pub title: String,
    pub code_title: bool,
    pub description: Option<String>,
    pub count: Option<String>,
    pub state: Aggregate,
    pub unavailable: bool,
    pub open: Option<bool>,
    pub depth: usize,
}

impl Row {
    pub fn switch_label(&self) -> String {
        let state = match (self.unavailable, self.state) {
            (true, _) => "unavailable",
            (_, Aggregate::On) => "on",
            (_, Aggregate::Off) => "off",
            (_, Aggregate::Mixed) => "mixed",
        };
        format!("{}, {state}", self.title)
    }
}

impl Tree {
    pub fn selected<'a>(&self, rows: &'a [Row]) -> Option<&'a Row> {
        self.selected
            .as_ref()
            .and_then(|at| rows.iter().find(|row| row.target == *at))
            .or(rows.first())
    }

    pub fn pick(&mut self, target: Target) {
        self.selected = Some(target);
    }

    pub fn step(&mut self, rows: &[Row], by: isize) -> Option<Target> {
        let selected = self.selected(rows)?;
        let at = rows.iter().position(|row| row.target == selected.target)?;
        let next = rows
            .get(at.saturating_add_signed(by).min(rows.len() - 1))?
            .target
            .clone();
        self.pick(next.clone());
        Some(next)
    }

    pub fn disclose(&mut self, selected: &Row, open: bool) -> bool {
        if selected.open.is_some() && self.open.contains(&selected.target) != open {
            self.pick(selected.target.clone());
            if open {
                self.open.insert(selected.target.clone());
            } else {
                self.open.remove(&selected.target);
            }
            return true;
        }
        if !open && let Some(parent) = &selected.parent {
            self.pick(parent.clone());
            self.open.remove(parent);
            return true;
        }
        false
    }

    pub fn rows(&self, access: &Access, computer: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        for module in &access.modules {
            let target = Target::Module(module.module.clone());
            let open = self.open.contains(&target);
            let (on, total) = counts(module.uses());
            rows.push(Row {
                target: target.clone(),
                parent: None,
                title: module.display_name.clone(),
                code_title: false,
                description: None,
                count: Some(count(on, total)),
                state: module.state,
                unavailable: total == 0,
                depth: 0,
                open: Some(open),
            });
            if !open {
                continue;
            }
            rows.push(Row {
                target: Target::ViewOnly(module.module.clone()),
                parent: Some(target.clone()),
                title: super::VIEW_ONLY.into(),
                code_title: false,
                description: Some(super::VIEW_ONLY_DETAIL.into()),
                count: None,
                state: if view_only(module) {
                    Aggregate::On
                } else {
                    Aggregate::Off
                },
                unavailable: !module.uses().any(|item| {
                    item.state != UseState::Unavailable && item.kind == Some(Kind::Change)
                }),
                depth: 1,
                open: None,
            });
            rows.extend(
                module
                    .operations
                    .iter()
                    .map(|item| use_row(access, &module.display_name, &target, item, 1, computer)),
            );
            for group in &module.groups {
                let group_target = Target::Group {
                    module: module.module.clone(),
                    group: group.id.clone(),
                };
                let open = self.open.contains(&group_target);
                let (on, total) = counts(&group.operations);
                rows.push(Row {
                    target: group_target.clone(),
                    parent: Some(target.clone()),
                    title: group.title.clone(),
                    code_title: false,
                    description: None,
                    count: Some(count(on, total)),
                    state: group.state,
                    unavailable: total == 0,
                    depth: 1,
                    open: Some(open),
                });
                if open {
                    rows.extend(group.operations.iter().map(|item| {
                        use_row(
                            access,
                            &module.display_name,
                            &group_target,
                            item,
                            2,
                            computer,
                        )
                    }));
                }
            }
        }
        rows
    }
}

fn use_row(
    access: &Access,
    module: &str,
    parent: &Target,
    item: &Use,
    depth: usize,
    computer: &str,
) -> Row {
    let (label, code_title) = use_label(item);
    let unavailable_use = item.state == UseState::Unavailable;
    Row {
        target: Target::Use {
            module: parent.module().into(),
            surface: item.surface.clone(),
            name: item.name.clone(),
        },
        parent: Some(parent.clone()),
        title: label.into(),
        code_title,
        count: None,
        description: if unavailable_use {
            Some(unavailable(access, module, item, computer))
        } else {
            item.description.clone()
        },
        state: if item.state == UseState::On {
            Aggregate::On
        } else {
            Aggregate::Off
        },
        unavailable: unavailable_use,
        depth,
        open: None,
    }
}
