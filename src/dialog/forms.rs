//! Which dialogs are forms, whose content is gone once Alfonso closes.

use super::Dialog;
use crate::panes::document;

impl Dialog {
    /// Whether the dialog holds words the person is still writing that wait
    /// for a press to be kept: a reply to a note on a document, or the note
    /// of Park for later on a question.
    pub(crate) fn holds_words(&self) -> bool {
        document::writes_a_reply(self)
            || matches!(self, Self::Ask(opened) if opened.writes_a_parking_note())
    }

    /// Whether the dialog holds something the person fills in, picks or is in
    /// the middle of, and nothing keeps it. It counts from the moment it opens,
    /// whether anything was typed or not: closing Alfonso early would lose
    /// their work, and waiting for an empty form loses nothing. Every dialog
    /// is named here, so a new one has to decide.
    pub(crate) fn is_form(&self) -> bool {
        match self {
            // The steps of New Fonso in the command list's box.
            Self::Commands(opened) => opened.asks(),
            // A reading, until one of its own forms opens in it.
            Self::Details(_) => self.form_open(),
            // The doctor's assistant can be at work here, and what the person
            // types to it is kept nowhere.
            Self::Doctor(_)
            | Self::CommandSheet(_)
            | Self::ConnectionRules(_)
            | Self::Model(_)
            | Self::ChooseModel(_)
            | Self::PersonaConfig(_)
            | Self::Hire(_)
            | Self::Import049(_)
            | Self::Restore(_)
            | Self::RemovalReview(_)
            | Self::NewRoom(_)
            | Self::Note(_)
            | Self::RecoveryKey(_)
            | Self::RecoveryChoice(_)
            | Self::PasskeyFile(_)
            | Self::RecoveryImport(_)
            | Self::RenamePage(_)
            | Self::SettingsAdd(_)
            | Self::SettingsModel(_)
            | Self::CatalogReview(_)
            | Self::UpdateAll(_)
            | Self::BackupRestore(_)
            | Self::BackupSetup(_)
            | Self::ProjectFolder(_)
            | Self::QuickFolder(_)
            | Self::AddSignIn(_)
            | Self::AddServer(_)
            | Self::ApproveTools(_)
            | Self::Budget(_)
            | Self::PermissionReview(_)
            | Self::PermissionConfirm(_)
            | Self::PermissionNote(_)
            | Self::DeleteHistory(_)
            | Self::Versions(_)
            | Self::AccountPick(_)
            | Self::PersonaEditor(_)
            | Self::PersonaDiscard(_)
            | Self::PersonaLists(_)
            | Self::PersonaOptions(_)
            | Self::PersonaInsert(_)
            | Self::PersonaPreview(_)
            | Self::PersonaSave(_)
            | Self::PersonaPublish(_)
            | Self::QuickPersonas(_)
            | Self::AddPhone(_)
            | Self::KeyCost(_) => true,
            // What is typed in these is saved while it is typed, but for the
            // words `holds_words` tells of.
            Self::Room(_) | Self::Ask(_) | Self::Document(_) => false,
            // These say on their own what would be lost
            // (`crate::unfinished`): setup, an update, changes in Settings.
            Self::Setup(_) | Self::Update(_) | Self::SettingsReview(_) => false,
            // Readings, and questions one press answers, which can be asked
            // again. A program goes on installing without this app.
            Self::UsageAccount(_)
            | Self::DeviceApproval(_)
            | Self::PlanChange(_)
            | Self::StopEverything(_)
            | Self::Confirm(_)
            | Self::LinkQuestion(_)
            | Self::RemoveRegistration(_)
            | Self::RecoveryManage(_)
            | Self::MagicNote(_)
            | Self::RunChart(_)
            | Self::Work(_)
            | Self::RunDetail(_)
            | Self::RunTranscript(_)
            | Self::ContextPart(_)
            | Self::Step(_)
            | Self::Call(_)
            | Self::Conversation(_)
            | Self::CallWords(_)
            | Self::Words(_)
            | Self::SettingsChange
            | Self::SettingsProtection(_)
            | Self::SettingsApproval(_)
            | Self::Presence(_)
            | Self::QuickDelete(_)
            | Self::HarnessProgram(_)
            // The removal goes on without its dialog.
            | Self::AccountRemoval(_)
            | Self::PaidChoice(_)
            | Self::RestartAlfonso(_) => false,
        }
    }
}
