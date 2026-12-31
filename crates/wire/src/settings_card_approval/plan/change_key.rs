//! Compare what a settings card asks for, not the revision it was based on.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{APPLY, File, FileOperation, FileScope, PLAN, Parts, Plan, Replaced, change, known};
use crate::wire::settings::safety::SafetyLevel;

type Field = (String, Option<String>, String);

#[derive(PartialEq, Eq)]
pub(in super::super) struct ChangeKey {
    fields: BTreeMap<Field, Value>,
    own: BTreeMap<String, Option<Value>>,
    files: Vec<File>,
    level: Option<SafetyLevel>,
    replaced: Option<Replaced>,
    cut: BTreeSet<String>,
}

impl Plan {
    pub(in super::super) fn change_key(&self) -> Option<ChangeKey> {
        let plan = self.served.as_object()?;
        if plan
            .keys()
            .any(|key| key != "other_sections" && !PLAN.contains(&key.as_str()))
        {
            return None;
        }
        let apply = known(plan.get("apply")?, &APPLY)?;
        if apply.get("operation")?.as_str()? != "change" || !apply.get("rollback_to")?.is_null() {
            return None;
        }
        let cut = match plan.get("other_sections") {
            None => BTreeSet::new(),
            Some(sections) => {
                let cut = known(sections, &["not_shown"])?
                    .get("not_shown")?
                    .as_array()?;
                cut.iter()
                    .map(|part| {
                        let part = part.as_str()?;
                        let can_hide = ["files", "safety_level", "replaces_unreadable_settings"];
                        (can_hide.contains(&part) && !plan.contains_key(part))
                            .then(|| part.to_owned())
                    })
                    .collect::<Option<_>>()?
            }
        };
        let mut fields = BTreeMap::new();
        for row in plan.get("changes")?.as_array()? {
            let entry = change(row).ok()?;
            let field = (
                entry.module.to_owned(),
                entry.project.map(str::to_owned),
                row["path"].as_str()?.to_owned(),
            );
            // A redacted new value carries its own marker and digest, not a
            // copy of the value. Only that same marker can match it later.
            let value = row.get("new").cloned().unwrap_or(Value::Null);
            if fields.insert(field, value).is_some() {
                return None;
            }
        }
        let (parts, told) = Parts::read(plan);
        told.ok()?;
        if parts.own.as_ref().is_some_and(Vec::is_empty) {
            return None;
        }
        let own: BTreeMap<_, _> = parts
            .own
            .into_iter()
            .flatten()
            .map(|one| (one.name, one.new))
            .collect();
        let mut files = parts.files;
        // A file name by itself does not say what is about to be written.
        if files.iter().any(|file| {
            file.operation != FileOperation::Removed
                && !fields.keys().any(|(module, project, _)| {
                    module == &file.module
                        && file.scope == FileScope::Project
                        && project.as_deref() == Some(file.scope_id.as_str())
                })
        }) || parts
            .replaced
            .as_ref()
            .is_some_and(|file| !fields.keys().any(|(module, _, _)| module == &file.module))
        {
            return None;
        }
        files.sort_by(|a, b| (&a.folder, &a.file).cmp(&(&b.folder, &b.file)));
        let level = parts.safety_level.map(|level| level.new);
        if fields.is_empty() && own.is_empty() && files.is_empty() && level.is_none() {
            return None;
        }
        Some(ChangeKey {
            fields,
            own,
            files,
            level,
            replaced: parts.replaced,
            cut,
        })
    }
}
