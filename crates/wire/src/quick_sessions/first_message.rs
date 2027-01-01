use super::{
    AppliedChoices, OwnerKey, ReadOutcome, ReadTicket, RowKey, SaveBlock, SaveDraft, SaveOutcome,
    SavePress, SaveTicket, Sessions,
};
use crate::wire::quick_sessions::{Request, Row};
use subc_client_rs::CallError;

mod delete;
mod draft;
mod model;
mod open;
mod rename;

pub use delete::{DeleteBlock, DeleteOutcome, DeletePress, DeleteState, DeleteTicket};
pub use draft::{
    FolderSnapshot, ModelRead, ModelSnapshot, OpenDraft, OpenDraftId, OpenPicks, OpenPlace,
    OpenSnapshots,
};
pub use model::{ModelBlock, ModelState, ModelTicket};
pub use open::{CheckBlock, OpenBlock, OpenPress, OpenState, OpenTicket, VersionNotice};
pub use rename::{Rename, RenameFailure, RenameState, RenameTicket};

#[derive(Debug, Default)]
pub(super) struct Writes {
    opens: open::Opens,
    deletes: delete::Deletes,
    models: model::Models,
    renames: rename::Renames,
}

impl Writes {
    pub(super) fn withdraw(&mut self, owner: &OwnerKey, now: u64) {
        self.opens.withdraw(owner);
        self.deletes.withdraw(owner);
        self.models.withdraw(owner);
        self.renames.withdraw(owner, now);
    }

    pub(super) fn reads_ended(&mut self, owner: &OwnerKey) {
        self.models.reads_ended(owner);
    }

    pub(super) fn retire(&mut self, key: &RowKey) {
        self.deletes.retire(key);
        self.models.retire(key);
        self.renames.retire(key);
    }

    pub(super) fn settle(&mut self, draft: OpenDraftId, rows: Vec<Row>) {
        self.opens.settle(draft, rows);
    }
}

impl Sessions {
    /// The applied persona choices on the same links the rail and drafts use.
    pub fn persona_choices(&self, owner: &OwnerKey) -> Option<&AppliedChoices> {
        self.personas.choices(owner)
    }

    /// Issue an explicit persona choices read on the owner's usable link.
    pub fn request_personas(&mut self, owner: &OwnerKey) -> Option<(ReadTicket, Request)> {
        self.personas.request_read(owner)
    }

    /// Deliver a persona choices reply on its original ticket.
    pub fn personas_reply(
        &mut self,
        ticket: &ReadTicket,
        call: Result<&[u8], &CallError>,
    ) -> Option<ReadOutcome> {
        self.personas.read_reply(ticket, call)
    }

    /// Start or explicitly rebase a persona editor on the applied choices.
    pub fn edit_personas(&mut self, owner: &OwnerKey) -> Option<SaveDraft> {
        self.personas.edit(owner)
    }

    /// Review the persona editor's current triple without sending it.
    pub fn review_personas(&mut self, draft: &mut SaveDraft) -> Result<SavePress, SaveBlock> {
        self.personas.review(draft)
    }

    /// Use a reviewed persona save once, if it is still current.
    pub fn press_personas(
        &mut self,
        draft: &mut SaveDraft,
        press: &SavePress,
    ) -> Result<(SaveTicket, Request), SaveBlock> {
        self.personas.press(draft, press)
    }

    /// Deliver a persona save reply on its original ticket.
    pub fn save_personas_reply(
        &mut self,
        ticket: &SaveTicket,
        call: Result<&[u8], &CallError>,
    ) -> Option<SaveOutcome> {
        self.personas.save_reply(ticket, call)
    }
}

#[cfg(test)]
mod tests;
