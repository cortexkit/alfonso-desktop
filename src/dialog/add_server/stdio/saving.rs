//! The last two pages of Install MCP server · stdio: the review with Save
//! program, and after the save the page that waits for this computer to load
//! the program and then installs it. Core holds what each press approves,
//! judges every answer and holds every sentence
//! (`alfonso_core::panes::catalog::add_server::stdio::{save, install}`); the
//! writes and reads a press starts belong to the app
//! (`source::connections::add_server::stdio`), so closing the dialog ends
//! none that is out. This file takes the presses and hands each answer to
//! the opening that waits for it.

use std::time::Instant;

use alfonso_core::panes::catalog::add_server::local::LocalApproval;
use alfonso_core::panes::catalog::add_server::picks::Candidate;
use alfonso_core::panes::catalog::add_server::stdio::Asked;
use alfonso_core::panes::catalog::add_server::stdio::advanced::Field;
use alfonso_core::panes::catalog::add_server::stdio::install::{self, Install};
use alfonso_core::panes::catalog::add_server::stdio::save::{
    self, Approval, Report, Reviewed, Saves, Saving, What,
};
use alfonso_core::panes::catalog::add_server::stdio::variables::{RowId, Variables};
use alfonso_core::wire::login::create::KeyText;
use alfonso_core::wire::settings::Show;
use rune::Tx;

use super::super::{Opened, keys, opened, opened_mut};
use super::{Due, Page, Stdio, shown};
use crate::source::connections::add_server as runtime;
use crate::source::settings_safety;
use crate::state::App;
use crate::ui::focus_when_shown;

impl Stdio {
    pub(crate) fn saving(&self) -> &Saving {
        &self.saving
    }

    pub(crate) fn install(&self) -> Option<&Install> {
        self.install.as_ref()
    }

    pub(crate) fn install_mut(&mut self) -> Option<&mut Install> {
        self.install.as_mut()
    }

    /// What the review of this opening, numbered `opening`, shows now on the
    /// daemon link `link`: an answer to its press counts only while that is
    /// what the press approved. None on another page, and while something
    /// stops the review.
    pub(crate) fn shows(&self, opening: u64, link: Option<u64>) -> Option<Approval> {
        if self.page != Some(Page::Review) {
            return None;
        }
        Saving::shows(opening, &self.form, &self.variables, link).ok()
    }

    /// The press on Save program went out as `attempt`.
    pub(crate) fn pressed(&mut self, attempt: u64) {
        self.saving.pressed(attempt, &mut self.variables);
    }

    /// A copy of the text of each new key `reviewed` names, in its order.
    /// The fields keep theirs, so a save that stopped can be pressed again.
    fn new_keys(&self, reviewed: &Reviewed) -> Vec<(RowId, KeyText)> {
        reviewed
            .new_keys()
            .filter_map(|row| {
                let fields = self
                    .fields
                    .iter()
                    .find(|fields| fields.row == row && fields.secret)?;
                Some((row, KeyText::new(fields.value.text.clone())))
            })
            .collect()
    }

    /// What this opening's press on Save program came to, heard at `now`. A
    /// saved program takes the dialog on to the page that installs it, and
    /// what comes back is what that page reads now. `show` are the
    /// adapter's settings when they were read already, because the answer to
    /// the save was lost: the page takes them in place of a read.
    pub(crate) fn report(
        &mut self,
        report: &Report,
        now: Instant,
        show: Option<&Show>,
    ) -> install::Reads {
        let reads = self
            .saving
            .report(report, &mut self.form, &mut self.variables);
        // The next poll sends them, each as a newer read than the one asked
        // for here.
        self.due.settings |= reads.settings.is_some();
        self.due.vault |= reads.vault.is_some();
        let What::Saved(program) = &report.what else {
            return install::Reads::default();
        };
        if self.saving.program() != Some(program) {
            return install::Reads::default();
        }
        // The vault has the keys: no field holds one any more.
        self.fields.clear();
        self.due = Due::NONE;
        self.show(Page::Install);
        let install = self.install.insert(Install::new(
            report.opening,
            &program.name,
            &program.slug,
            program.entry.clone(),
            now,
        ));
        let mut reads = install.reads();
        if let Some(show) = show
            && let Some(asked) = reads.settings.take()
        {
            install.settings_answered(asked, Some(show));
        }
        reads
    }

    /// Has the settings read again at the next poll, as Try again does.
    #[cfg(test)]
    pub(crate) fn settings_due_for_test(&mut self) {
        self.due.settings = true;
    }

    pub(crate) fn ask_vault(&mut self) -> Asked {
        self.variables.ask_vault()
    }

    /// The variables, for the answer to a read of the vault's list.
    pub(crate) fn variables_mut(&mut self) -> &mut Variables {
        &mut self.variables
    }

    /// What was last looked at of the app's own copy of the vault's list,
    /// while a key that a stopped save kept may still stand there; none
    /// while this opening doesn't need it.
    pub(crate) fn vault_seen(&self) -> Option<Option<Option<u64>>> {
        (self.install.is_none() && self.variables.needs_vault()).then_some(self.vault_seen)
    }

    /// The app's own copy of the vault's list stands at `listed`. Since the
    /// last look it changed, so the vault itself is read again.
    pub(crate) fn vault_listed(&mut self, listed: Option<u64>) {
        let before = self.vault_seen.replace(listed);
        self.due.vault |= before.is_some_and(|before| before != listed);
    }
}

/// Continue on the form: the review of the program and its sandbox. True when
/// it shows. While a field stops it, every field says what is wrong with it
/// and the first one takes the keyboard, with Advanced open when it is there.
/// While a read is out or failed nothing happens: the form says so. The
/// keyboard goes to Back, the first control of the review, so that a second
/// Return doesn't save.
pub(in super::super) fn go_on(stdio: &mut Stdio, tx: &mut Tx) -> bool {
    if stdio.page != Some(Page::Form) {
        return false;
    }
    stdio.drop_empty_rows();
    if stdio.may_review() {
        stdio.show(Page::Review);
        focus_when_shown(tx, keys::BACK);
        return true;
    }
    if stdio.waits() {
        return false;
    }
    stdio.seen.tried = true;
    stdio.advanced |= Field::ALL
        .into_iter()
        .any(|field| stdio.form.limit_problem(field).is_some());
    if let Some(first) = stdio.first_problem() {
        focus_when_shown(tx, first);
    }
    false
}

/// Back on the review: the form, with everything as it was. A review whose
/// press is out has no Back, and nothing leads back from a saved program.
pub(in super::super) fn back(stdio: &mut Stdio, tx: &mut Tx) {
    if stdio.page == Some(Page::Review) && stdio.saving.attempt().is_none() {
        stdio.show(Page::Form);
        focus_when_shown(tx, keys::CONTINUE);
    }
}

/// What Save program approves now for `opened`, or why it can't be pressed.
pub(super) fn save_approval(s: &App, opened: &Opened) -> Result<Approval, save::Blocked> {
    let stdio = &opened.stdio;
    let approval = stdio.saving.approval(
        opened.core.opening(),
        saves(s),
        &stdio.form,
        &stdio.variables,
        runtime::link(s),
    )?;
    if settings_safety::level_changing(s) {
        return Err(save::Blocked::LevelChanging);
    }
    Ok(approval)
}

/// The presses on Save program that are out, from any opening.
pub(super) fn saves(s: &App) -> &Saves {
    runtime::stdio::saves(s)
}

/// Save program: the gate lets the press through once, for exactly the
/// program, the settings and the keys the review shows. Then its first write
/// goes. A press drawn for anything else sends nothing.
pub(super) fn save(s: &mut App, drawn: &Approval, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window).filter(|opened| opened.stdio.page() == Some(Page::Review))
    else {
        return;
    };
    // A read or a reconnect can precede the frame that replaces the button.
    let Ok(approval) = save_approval(s, opened) else {
        return;
    };
    if &approval != drawn || !s.allows(keys::SAVE_PROGRAM, &approval.operation, tx) {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let new_keys = opened.stdio.new_keys(&approval.reviewed);
    runtime::stdio::save(s, &approval, new_keys);
    tx.instant();
}

/// Check again on a save there is no telling of: the same reads once more,
/// never a write. A window a script drives reads nothing.
pub(super) fn check_save(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    if let Some(attempt) = shown(s, tx).and_then(|stdio| stdio.saving.attempt()) {
        runtime::stdio::check_save(s, attempt);
    }
    tx.instant();
}

/// Try again once the wait for the program ended: reads once more, and
/// sends nothing else.
pub(super) fn try_loading(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    if let Some(install) = shown(s, tx).and_then(Stdio::install_mut) {
        let (opening, reads) = (install.opening(), install.try_again());
        runtime::stdio::read_for_install(s, opening, reads);
    }
    tx.instant();
}

/// What Install server approves now for the program `opened` saved, or why
/// it can't be pressed.
pub(super) fn install_approval(
    s: &App,
    install: &Install,
    candidates: &[Candidate],
    link: Option<u64>,
) -> Result<LocalApproval, install::Blocked> {
    let held = runtime::local_held(s, install.slug());
    install.approval(held, candidates, link)
}

/// Install server: the gate lets the press through once, for exactly the
/// program in the settings, its name and the picks the page shows, and the
/// install goes once. A press drawn for an earlier state sends nothing.
pub(super) fn install(
    s: &mut App,
    drawn: &LocalApproval,
    revision: u64,
    connection: Option<u64>,
    tx: &mut Tx,
) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(install) = opened(s, window).and_then(|opened| opened.stdio.install()) else {
        return;
    };
    let candidates = runtime::candidates(s);
    let link = runtime::link(s);
    let Ok(approval) = install_approval(s, install, &candidates, link) else {
        return;
    };
    if install.revision() != revision || link != connection || &approval != drawn {
        return;
    }
    if !s.allows(keys::ADD, &approval.operation, tx) {
        return;
    }
    let Some(attempt) = runtime::begin_local(s, &approval) else {
        return;
    };
    if let Some(install) = opened_mut(s, window).and_then(|opened| opened.stdio.install_mut()) {
        install.pressed(attempt);
    }
    runtime::send_local(s, &approval, attempt);
    tx.instant();
}

/// Save program, or after the save Install server, exactly as the dialog in
/// window `which` draws it now, for a test to press later, after the page
/// changed under it. None while the button can't be pressed.
#[cfg(test)]
pub(in super::super) fn as_drawn(
    s: &App,
    which: impl crate::state::Which,
) -> Option<super::super::KeptPress> {
    let opened = opened(s, which)?;
    if let Some(program) = opened.stdio.install() {
        let link = runtime::link(s);
        let approval =
            install_approval(s, program, &super::super::offered(s, opened), link).ok()?;
        let revision = program.revision();
        return Some(Box::new(move |s: &mut App, tx: &mut Tx| {
            install(s, &approval, revision, link, tx);
        }));
    }
    let approval = save_approval(s, opened).ok()?;
    Some(Box::new(move |s: &mut App, tx: &mut Tx| {
        save(s, &approval, tx)
    }))
}
