//! What the settings pages hold, and how a read or a watch's news changes
//! it.

use std::collections::BTreeMap;

use super::ModuleEntries;
use super::editing::{Draft, latch::Sheets};
use super::setup::CredentialKeys;
use crate::wire::settings::lifecycle::NO_LINK;
use crate::wire::settings::{DraftKey, Level, Modules, Schema, ShowPair, WatchEvent};

/// What the settings pages hold: the daemon's last replies, and the edits the
/// person made that no plan has taken yet. Nothing here is a setting's value
/// until the daemon says so; an edit is only a proposal.
#[derive(Default)]
pub struct SettingsState {
    /// None until `config.modules` first answers.
    pub modules: Option<Result<Modules, String>>,
    pub module_entries: ModuleEntries,
    pub schemas: BTreeMap<String, Result<Schema, String>>,
    pub show_pairs: BTreeMap<DraftKey, ShowPair>,
    pub drafts: BTreeMap<DraftKey, Draft>,
    /// Open Add forms watch the same drafts. A change in another window
    /// invalidates a form even if the value changes back before its next draw.
    pub add_sheets: Sheets,
    /// The vault inventory is shared by the key pickers at every settings level.
    pub credential_keys: CredentialKeys,
}

/// Before the watch opens, replace its no-link note with the waiting note.
pub fn watch_opened(state: &mut SettingsState) {
    if state
        .modules
        .as_ref()
        .is_some_and(|read| matches!(read, Err(why) if why == NO_LINK))
    {
        state.modules = None;
    }
}

/// A failed watch keeps the last good list, if there is one.
pub fn watch_failed(state: &mut SettingsState, why: String) -> bool {
    match &state.modules {
        Some(Ok(_)) => return false,
        Some(Err(held)) if *held == why => return false,
        _ => {}
    }
    state.modules = Some(Err(why));
    true
}

/// Replaces the list on a full reply or applies a change to the known list.
pub fn take_watch(state: &mut SettingsState, event: WatchEvent) -> bool {
    match (&mut state.modules, event) {
        (Some(Ok(modules)), event) => modules.apply(event),
        (_, WatchEvent::Resync(modules)) => {
            state.modules = Some(Ok(modules));
            true
        }
        (_, WatchEvent::Change { .. }) => false,
    }
}

/// Install a successful schema without letting a failed read erase it. Among
/// failed reads the last one says why.
/// A new digest rechecks even drafts whose level is not on screen.
pub fn take_schema(
    state: &mut SettingsState,
    module: String,
    read: Result<Schema, String>,
) -> bool {
    replace_schema(state, module, read).0
}

/// Return the displaced schema so the window can retire destinations that
/// belonged to it. Moving it avoids copying either schema on a refresh.
pub fn replace_schema(
    state: &mut SettingsState,
    module: String,
    read: Result<Schema, String>,
) -> (bool, Option<Schema>) {
    let previous = state.schemas.get(&module);
    let kept = previous.is_some_and(Result::is_ok) && read.is_err();
    if previous == Some(&read) || kept {
        return (false, None);
    }
    let replaced = matches!((previous, &read), (Some(Ok(old)), Ok(new)) if old.schema_digest != new.schema_digest);
    let old = state.schemas.insert(module.clone(), read);
    if replaced && let Some(Ok(schema)) = state.schemas.get(&module) {
        for (key, draft) in &mut state.drafts {
            if key.module_id == module {
                draft.recheck(schema, key, state.show_pairs.get(key));
            }
        }
    }
    // An Add form pins the schema's digest, but a digest replaced and then
    // restored reads the same at Add: every replacement ends the module's
    // open forms, whatever it did to their drafts.
    state.add_sheets.latch_module(&module);
    (true, old.and_then(Result::ok).filter(|_| replaced))
}

impl SettingsState {
    /// Keep a level's matched reads together. The source matches requests and
    /// decides when to read again; old or mismatched values cannot replace the pair.
    pub fn accept_shows(&mut self, key: DraftKey, pair: ShowPair) -> bool {
        let valid_identity = match &key.level {
            Level::User => pair.shown.project_id.is_none(),
            Level::Workspace(id) => pair
                .shown
                .layers
                .iter()
                .filter(|layer| layer.layer == "workspace")
                .all(|layer| layer.workspace_id.as_ref() == Some(id)),
            Level::Project(id) => pair.shown.project_id.as_ref() == Some(id),
        };
        if !valid_identity
            || pair.shown.module_id != key.module_id
            || pair.above.module_id != key.module_id
            || pair.shown.base_generation != pair.above.base_generation
            || self.show_pairs.get(&key).is_some_and(|old| {
                old == &pair || old.shown.base_generation > pair.shown.base_generation
            })
        {
            return false;
        }
        let before = self.add_sheets.before(&key, self.drafts.get(&key));
        if let Some(draft) = self.drafts.get_mut(&key)
            && let Some(Ok(schema)) = self.schemas.get(&key.module_id)
        {
            draft.refresh(schema, &key, &pair);
        }
        // An open Add form ends when the refresh changes a draft record it
        // watches, or when the settings it watches read otherwise, even at
        // the same generation and with no draft at all.
        self.add_sheets.after(before, self.drafts.get(&key));
        self.add_sheets
            .shown_changed(&key, self.show_pairs.get(&key), &pair);
        self.show_pairs.insert(key, pair);
        true
    }
}
