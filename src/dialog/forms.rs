//! Which dialogs are forms, whose content is gone once Alfonso closes, and
//! which hold something of the person's that goes when the dialog closes. And
//! what becomes of one when a question opens from outside it.

use alfonso_core::panes::discard::Lost;
use alfonso_core::panes::persona_editor::discard as persona;
use rune::Tx;

use super::{Dialog, SURFACE};
use crate::panes::{document, sign_ins};
use crate::state::{App, Which};

/// Where a question or a card opens that the person reached from outside the
/// dialogs of a window, such as by a click on its notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuestionOpens {
    /// In place of the open dialog, or over the page with none open.
    Alone,
    /// Over the dialogs that hold something of the person's, which come back
    /// as they stand once it closes.
    Over,
    /// Nowhere: an open dialog has to stay in front.
    Not,
}

impl App {
    /// Where a question that is reached from outside the dialogs of the
    /// window `which` opens there now.
    pub(crate) fn question_opens(&self, which: impl Which) -> QuestionOpens {
        let window = self.windows.get(which);
        let dialogs = || {
            let covered = window.covered_dialogs.iter().map(|(dialog, _)| dialog);
            window.dialog.iter().chain(covered)
        };
        if dialogs().any(|dialog| dialog.stays_in_front(self)) {
            QuestionOpens::Not
        } else if dialogs().any(Dialog::keeps_its_place) {
            QuestionOpens::Over
        } else {
            QuestionOpens::Alone
        }
    }

    /// Puts the question `dialog` over the dialogs of the window `tx` runs in
    /// that hold something of the person's ([`QuestionOpens::Over`]). It
    /// takes the place of any others over those. The window's gate takes it
    /// as a new page: nothing pressed or held before counts on it, and a
    /// press waits its usual time. Once it closes, the dialog under it has
    /// the keyboard where it was.
    pub(crate) fn cover_forms(&mut self, dialog: Dialog, tx: &mut Tx) {
        let here = self.windows.id_of(tx.window_key());
        let mut focus = tx.focused().map(str::to_owned);
        loop {
            let window = self.windows.get(here);
            let keeps = window.dialog.as_ref().is_some_and(Dialog::keeps_its_place);
            let Some((_, under)) = window.covered_dialogs.last().filter(|_| !keeps) else {
                break;
            };
            focus.clone_from(under);
            self.close_dialog(here);
        }
        self.cover_with_reader(here, dialog, focus);
        crate::gate::rest_again(self, here);
        tx.instant();
        crate::ui::focus(tx, SURFACE);
    }
}

/// What closing a dialog does to what the person typed, picked or changed in
/// it. A search over a list doesn't count, nor does a row that is only picked
/// to go on from.
pub enum OnClosing {
    /// It would be gone, so the dialog asks first: the question, and the
    /// sentence under it.
    Asks((&'static str, &'static str)),
    /// There is nothing to lose now.
    Nothing,
    /// The dialog keeps it by itself: with its question, room or document, on
    /// the page it is about, or in its window until it opens again.
    Keeps,
}

impl Dialog {
    /// What closing the dialog does. Every dialog is named here, so a new one
    /// has to decide.
    pub(super) fn on_closing(&self, s: &App) -> OnClosing {
        use Lost::{Changes, Entry};
        let asks = |holds: bool, lost: Lost| {
            if holds {
                OnClosing::Asks(lost.words())
            } else {
                OnClosing::Nothing
            }
        };
        match self {
            // These ask while they hold something.
            Self::Hire(opened) => asks(opened.holds_changes(), Lost::Fonso),
            Self::Commands(opened) => asks(opened.keeps_a_filled_form(), Lost::Fonso),
            Self::NewRoom(opened) => asks(opened.holds_changes(), Lost::Room),
            Self::AddServer(opened) => asks(opened.holds_changes(), Lost::Server),
            Self::PersonaEditor(opened) if opened.holds_changes(s) => {
                OnClosing::Asks(persona::words(&opened.entry.start))
            }
            Self::PersonaEditor(_) => OnClosing::Nothing,
            Self::PersonaForFonso(opened) => asks(opened.holds_changes(), Changes),
            Self::PersonaConfig(opened) => asks(super::persona_config::loses(s, opened), Changes),
            Self::Details(opened) => {
                asks(super::details::window::holds_changes(s, opened), Changes)
            }
            Self::Model(opened) => asks(opened.panel.picker.holds_a_pick(), Changes),
            Self::ChooseModel(opened) => asks(opened.panel.picker.holds_a_pick(), Changes),
            Self::ModelMoment => OnClosing::Nothing,
            Self::RenamePage(opened) => {
                let now = s.pages.get(opened.page()).map_or("", |page| page.title());
                asks(opened.holds_changes(now), Changes)
            }
            Self::SettingsModel(opened) => asks(opened.holds_changes(), Changes),
            Self::Budget(opened) => asks(opened.holds_changes(s), Changes),
            Self::QuickPersonas(sheet) => asks(sheet.holds_changes(), Changes),
            Self::KeyCost(opened) => asks(opened.holds_changes(), Changes),
            Self::Versions(opened) => asks(opened.holds_changes(), Changes),
            Self::CommandSheet(opened) => asks(opened.holds_changes(), Entry),
            Self::ConnectionRules(opened) => asks(opened.holds_changes(), Entry),
            Self::Restore(opened) => asks(opened.holds_changes(), Entry),
            Self::RemovalReview(opened) => asks(opened.holds_changes(), Entry),
            Self::Note(opened) => asks(opened.holds_changes(), Entry),
            Self::RecoveryChoice(opened) => asks(opened.holds_changes(), Entry),
            Self::RecoveryImport(opened) => asks(opened.holds_changes(), Entry),
            Self::Doctor(opened) => asks(opened.holds_changes(), Entry),
            Self::SettingsAdd(opened) => asks(opened.holds_changes(), Entry),
            Self::AccountPick(opened) => asks(opened.holds_changes(), Entry),
            Self::CatalogReview(opened) => asks(opened.dialog.holds_picks(), Entry),
            Self::UpdateAll(opened) => asks(opened.dialog.holds_picks(), Entry),
            Self::AddSignIn(_) => asks(sign_ins::add_holds_changes(s), Entry),
            Self::ApproveTools(opened) => asks(opened.holds_changes(), Entry),
            Self::PermissionReview(opened) => asks(opened.holds_changes(), Entry),
            Self::PersonaLists(opened) => asks(opened.holds_changes(), Entry),
            Self::PersonaOptions(opened) => asks(opened.holds_changes(), Entry),
            Self::PersonaInsert(opened) => asks(opened.holds_changes(), Entry),
            Self::PersonaPublish(opened) => asks(opened.holds_changes(), Entry),
            Self::AddPhone(opened) => asks(opened.holds_changes(s), Entry),
            Self::Of(dialog) => dialog.on_closing(s),
            // A question keeps an answer as a draft, but for the note of Park
            // for later.
            Self::Ask(opened) if opened.writes_a_parking_note() => OnClosing::Asks(Entry.words()),
            Self::Ask(_)
            | Self::Room(_)
            | Self::Document(_)
            | Self::Import049(_)
            | Self::SettingsReview(_)
            | Self::Update(_) => OnClosing::Keeps,
            // Setup goes on as it stands without its dialog, but for the
            // recovery words typed there, which are wiped with it.
            Self::Setup(opened) if opened.holds_words() => OnClosing::Asks(Entry.words()),
            Self::Setup(_) => OnClosing::Keeps,
            // Readings, reviews and questions that one press answers, and
            // lists of folders to go through. Nothing in them is the
            // person's own.
            Self::UsageAccount(_)
            | Self::DeviceApproval(_)
            | Self::PlanChange(_)
            | Self::StopEverything(_)
            | Self::RestartPart(_)
            | Self::Confirm(_)
            | Self::RemoveRegistration(_)
            | Self::RecoveryKey(_)
            | Self::RecoveryManage(_)
            | Self::RecoveryOneKey(_)
            | Self::PasskeyFile(_)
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
            | Self::ProjectFolder(_)
            | Self::QuickFolder(_)
            | Self::Presence(_)
            | Self::PermissionConfirm(_)
            | Self::LinkQuestion(_)
            | Self::PermissionNote(_)
            | Self::SharedSettings(_)
            | Self::DeleteHistory(_)
            | Self::Discard(_)
            | Self::PersonaPreview(_)
            | Self::PersonaSave(_)
            | Self::QuickDelete(_)
            | Self::HarnessProgram(_)
            | Self::SpeechModel(_)
            | Self::AddComputer(_)
            | Self::AccountRemoval(_)
            | Self::ConnectComputer(_)
            | Self::PaidChoice(_)
            | Self::MoveSignIn(_)
            | Self::RestartAlfonso(_)
            | Self::CloseAlfonso(_) => OnClosing::Nothing,
        }
    }

    /// Whether something the person filled in goes when the window closes, or
    /// the app: what closing the dialog itself would lose, and what a form
    /// keeps only in its window. A form nobody changed holds nothing.
    pub(crate) fn lost_with_its_window(&self, s: &App) -> bool {
        match self.on_closing(s) {
            OnClosing::Asks(_) => true,
            OnClosing::Nothing => false,
            OnClosing::Keeps => self.is_form(),
        }
    }

    /// Whether the dialog holds words the person is still writing that wait
    /// for a press to be kept: a reply to a note on a document, or the note
    /// of Park for later on a question.
    pub(crate) fn holds_words(&self) -> bool {
        document::writes_a_reply(self)
            || matches!(self, Self::Ask(opened) if opened.writes_a_parking_note())
    }

    /// Whether a question that opens from outside the dialog has to leave it
    /// where it is, because what the person typed or picked in it is kept
    /// nowhere else. What is typed in an answer is saved, and a reply to a
    /// note is kept when its document goes, but not the note of Park for
    /// later.
    fn keeps_its_place(&self) -> bool {
        self.is_form() || matches!(self, Self::Ask(opened) if opened.writes_a_parking_note())
    }

    /// Whether nothing may cover the dialog or take its place unless the
    /// person closes it.
    fn stays_in_front(&self, s: &App) -> bool {
        match self {
            // The recovery key's words, and every step that makes, takes or
            // saves the key: the words show once, and a step begun is
            // finished or ended by the person.
            Self::RecoveryKey(_)
            | Self::RecoveryChoice(_)
            | Self::RecoveryOneKey(_)
            | Self::PasskeyFile(_)
            | Self::RecoveryImport(_)
            // It asks the person to verify it's them for exactly what it
            // lists, which has to be in sight while they do.
            | Self::PermissionConfirm(_)
            // Its code is good for a short while and is read off the screen,
            // and this computer then verifies it's the person.
            | Self::AddPhone(_)
            | Self::AddComputer(_) => true,
            // These verify it's the person only for some of what they do.
            Self::CatalogReview(opened) => opened.verifies(),
            Self::ConnectionRules(opened) => opened.all.checking().is_some(),
            Self::Presence(_) => s.data.approval_keys.verifies(),
            Self::Budget(opened) => opened.verifies(s),
            Self::DeleteHistory(opened) => opened.verifies(s),
            Self::Of(dialog) => dialog.in_front(s),
            _ => false,
        }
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
            Self::Import049(opened) => opened.holds_choices(),
            Self::Of(dialog) => dialog.kind().is_form(),
            // The doctor's assistant can be at work here, and what the person
            // types to it is kept nowhere.
            Self::Doctor(_)
            | Self::CommandSheet(_)
            | Self::ConnectionRules(_)
            | Self::Model(_)
            | Self::ChooseModel(_)
            | Self::ModelMoment
            | Self::PersonaConfig(_)
            | Self::Hire(_)
            | Self::Restore(_)
            | Self::RemovalReview(_)
            | Self::NewRoom(_)
            | Self::Note(_)
            | Self::RecoveryKey(_)
            | Self::RecoveryChoice(_)
            | Self::RecoveryOneKey(_)
            | Self::PasskeyFile(_)
            | Self::RecoveryImport(_)
            | Self::RenamePage(_)
            | Self::SettingsAdd(_)
            | Self::SettingsModel(_)
            | Self::CatalogReview(_)
            | Self::UpdateAll(_)
            | Self::ProjectFolder(_)
            | Self::QuickFolder(_)
            | Self::AddSignIn(_)
            | Self::AddServer(_)
            | Self::ApproveTools(_)
            | Self::Budget(_)
            | Self::PermissionReview(_)
            | Self::PermissionConfirm(_)
            | Self::SharedSettings(_)
            | Self::PermissionNote(_)
            | Self::DeleteHistory(_)
            | Self::Versions(_)
            | Self::AccountPick(_)
            | Self::PersonaEditor(_)
            | Self::PersonaForFonso(_)
            | Self::Discard(_)
            | Self::PersonaLists(_)
            | Self::PersonaOptions(_)
            | Self::PersonaInsert(_)
            | Self::PersonaPreview(_)
            | Self::PersonaSave(_)
            | Self::PersonaPublish(_)
            | Self::QuickPersonas(_)
            | Self::AddPhone(_)
            | Self::AddComputer(_)
            | Self::KeyCost(_)
            | Self::MoveSignIn(_) => true,
            // What is typed in these is saved while it is typed, but for the
            // words `holds_words` tells of.
            Self::Room(_) | Self::Ask(_) | Self::Document(_) => false,
            // These say on their own what would be lost
            // (`crate::unfinished`): setup, an update, changes in Settings.
            Self::Setup(_) | Self::Update(_) | Self::RestartPart(_) | Self::SettingsReview(_) => false,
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
            | Self::SpeechModel(_)
            // The removal goes on without its dialog.
            | Self::AccountRemoval(_)
            | Self::ConnectComputer(_)
            | Self::PaidChoice(_)
            | Self::RestartAlfonso(_)
            | Self::CloseAlfonso(_) => false,
        }
    }
}
