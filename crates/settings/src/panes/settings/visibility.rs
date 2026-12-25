//! Which Settings surfaces the current Remote Builds evidence can show.

use std::borrow::Cow;

use crate::panes::settings::state::SettingsState;
use crate::wire::health::ModuleNames;
use crate::wire::settings::{DraftKey, DraftPart, Schema};

use super::{Listed, ModuleEntry, NavPage, Page, editing, search};

const REMOTE_EXEC: &str = "/remote_exec";

/// A view policy, not write authority. The caller supplies whether its
/// evidence is still valid for this computer and account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visibility {
    remote_builds_eligible: bool,
}

impl Visibility {
    pub fn new(remote_builds_eligible: bool) -> Self {
        Self {
            remote_builds_eligible,
        }
    }

    /// Whether this policy permits the module itself, independently of
    /// whether a schema has arrived or has any settings to show.
    pub fn module_allowed(self, module: &str) -> bool {
        self.field_allowed(module, "")
    }

    /// Whether the module and the named JSON pointer may be shown. An
    /// empty pointer names the module root, not a row within it.
    pub fn field_allowed(self, module: &str, path: &str) -> bool {
        self.remote_builds_eligible
            || match module {
                "motor" => false,
                "aft" | "prefrontal" => !editing::covers(REMOTE_EXEC, path),
                _ => true,
            }
    }

    /// Even a visible ancestor cannot be replaced or removed if that would
    /// edit the hidden group as part of the same operation.
    pub fn edit_allowed(self, module: &str, path: &str) -> bool {
        self.field_allowed(module, path)
            && (!editing::covers(path, REMOTE_EXEC) || self.field_allowed(module, REMOTE_EXEC))
    }

    /// The visibility part of a module's form cache key. An eligibility
    /// change cannot invalidate a form in an unrelated module.
    pub fn cache_key(self, module: &str) -> bool {
        self.field_allowed(module, REMOTE_EXEC)
    }

    /// The schema for drawing and indexing only. Use the original for
    /// validation, saved-setting comparisons and draft editing. The policy
    /// excludes a whole top-level branch, so it leaves the metadata, defaults
    /// and children of every retained field intact.
    pub fn schema(self, schema: &Schema) -> Option<Cow<'_, Schema>> {
        let module = &schema.module_id;
        if !self.module_allowed(module) {
            return None;
        }
        let visible = |path: &str| self.field_allowed(module, path);
        if schema.fields.iter().all(|field| visible(&field.pointer))
            && schema.dependencies.iter().all(|need| visible(&need.path))
        {
            return Some(Cow::Borrowed(schema));
        }
        let mut projected = schema.clone();
        projected.fields.retain(|field| visible(&field.pointer));
        projected.dependencies.retain(|need| visible(&need.path));
        Some(Cow::Owned(projected))
    }

    /// An unread schema stays listed, as before. A successfully read schema
    /// with nothing left after projection behaves like any other empty one.
    pub fn has_settings(self, state: &SettingsState, module: &str) -> bool {
        self.module_allowed(module)
            && super::read_schema(state, module).is_none_or(|schema| {
                schema.fields.iter().any(|field| {
                    !super::dependencies::hidden(field)
                        && self.field_allowed(module, &field.pointer)
                })
            })
    }

    /// The eligibility part of opening a page. Existing checks for the
    /// catalog, reads and scope still apply.
    pub fn page_allowed(self, state: &SettingsState, page: &Page) -> bool {
        match page {
            Page::Module(module) => self.has_settings(state, module),
            Page::Values(module, path) => {
                self.has_settings(state, module) && self.field_allowed(module, path)
            }
            Page::Check(module) => self.module_allowed(module),
            _ => true,
        }
    }

    /// Recheck a cached search destination before following it.
    pub fn goal_allowed(self, state: &SettingsState, goal: &search::Goal) -> bool {
        match goal {
            search::Goal::Page(page) => self.page_allowed(state, page),
            search::Goal::Setting { module, path } => {
                self.has_settings(state, module) && self.field_allowed(module, path)
            }
            search::Goal::Control(_) => true,
        }
    }

    /// The visible modules, in readable-name order, for navigation, search
    /// and Settings commands.
    pub fn ordered_modules<'a>(
        self,
        state: &'a SettingsState,
        names: &ModuleNames,
    ) -> Vec<ModuleEntry<'a>> {
        super::ordered_modules_where(state, names, |id| self.has_settings(state, id))
    }

    /// Built before assigning section headings or stepping with the keyboard.
    pub fn form_navigation(
        self,
        state: &SettingsState,
        names: &ModuleNames,
        appearance: bool,
        own: Listed,
    ) -> Vec<NavPage> {
        super::navigation_from(self.ordered_modules(state, names), appearance, own)
    }

    /// A visible page counts its whole draft; only the names and links to
    /// individual hidden edits are omitted.
    pub fn draft_count(self, state: &SettingsState, page: &Page) -> usize {
        if self.page_allowed(state, page) {
            super::draft_count(state, page)
        } else {
            0
        }
    }

    /// Whether the draft can still have a foot, including a way to discard
    /// it under the existing owner and lock checks. Budgets is independent.
    pub fn draft_page_allowed(self, state: &SettingsState, key: &DraftKey) -> bool {
        key.part != DraftPart::Module || self.has_settings(state, &key.module_id)
    }

    /// Review and Apply must cover the whole draft or do nothing, even when
    /// the invisible part is unfinished and has not produced a plan edit.
    pub fn draft_edits_visible(self, state: &SettingsState, key: &DraftKey) -> bool {
        self.draft_page_allowed(state, key)
            && (key.part != DraftPart::Module
                || state.drafts.get(key).is_none_or(|draft| {
                    draft.every_edit_path(|path| self.edit_allowed(&key.module_id, path))
                }))
    }
}

#[cfg(test)]
mod tests;
