//! Where each window is, and going back and forward between the places it was
//! at.

use alfonso_core::history::{self, Place, Shown as Reading};

use super::*;

impl App {
    /// Where the first window is now, for a test that opens one window.
    #[cfg(test)]
    pub(crate) fn place(&self) -> Place {
        self.place_of(self.windows.first_id())
    }

    /// Where the window `which` is now. The Notices panel sits under any
    /// dialog.
    pub(crate) fn place_of(&self, which: impl Which) -> Place {
        let window = self.windows.get(which);
        let dialogs = window
            .notices_panel
            .is_open()
            .then_some(Reading::Notices)
            .into_iter()
            .chain(
                window
                    .covered_dialogs
                    .iter()
                    .filter_map(|(dialog, _)| dialog.reading()),
            )
            .chain(
                window
                    .dialog
                    .as_ref()
                    .and_then(crate::dialog::Dialog::reading),
            )
            .collect();
        Place {
            view: window.view.id.clone(),
            groups: window
                .view
                .root
                .group_subjects()
                .into_iter()
                .map(|(group, agent)| (group, agent.to_owned()))
                .collect(),
            tabs: alfonso_core::history::PaneTab::of(&window.view.root),
            focus: window.focus.clone(),
            dialogs,
            settings: crate::panes::settings::places::place(self, which),
            analytics: crate::panes::analytics::runs_entry::place(self, which),
        }
    }

    /// Notes the place a scene or a test set up in the one window it opens.
    pub(crate) fn note_place(&mut self) {
        let first = self.windows.first_id();
        let place = self.place_of(first);
        self.windows.get_mut(first).pages.history.note(place);
    }

    /// Changes the observer's key only when the window `which` shows
    /// another place.
    pub(crate) fn history_observer_key(&self, which: impl Which) -> &'static str {
        let (last, key) = &*self.windows.get(which).history_observed;
        let next = key ^ (last.as_ref() != Some(&self.place_of(which)));
        if next {
            "history-place-a"
        } else {
            "history-place-b"
        }
    }

    /// Records the place from Rune's mount hook, after input has changed the
    /// view tree but before it is drawn. Only changed arrows need a rebuild:
    /// the arrows are all that draws the history, so a note that leaves them
    /// as they were is kept without writing the window's pages.
    pub(crate) fn observe_history(&mut self, tx: &mut Tx) {
        let here = self.place_of(tx.window_key());
        let window = self.windows.get_mut(tx.window_key());
        let arrows = |history: &alfonso_core::history::History| {
            (history.can_go_back(), history.can_go_forward())
        };
        let was = arrows(&window.pages.history);
        if window.history_observed.0.as_ref() != Some(&here) {
            *window.history_observed = (Some(here.clone()), !window.history_observed.1);
            Shown::apply(&mut window.pages, |pages| {
                pages.history.note(here);
                arrows(&pages.history) != was
            });
        }
        if was == arrows(&window.pages.history) {
            tx.live_only();
        }
    }

    pub(super) fn history_blocked(&self, which: impl Which) -> bool {
        // A short menu under a control is a picker like the command list:
        // a step while it is open would leave it over a view it has no
        // control in, so history waits for it too.
        let window = self.windows.get(which);
        let notices = usize::from(window.notices_panel.is_open());
        let open = notices
            + usize::from(window.approvals_panel.is_some())
            + usize::from(window.dialog.is_some())
            + window.covered_dialogs.len()
            + usize::from(window.menu.is_some())
            + usize::from(crate::panes::analytics::runs_filters::is_open(self, which));
        // A reading counts as one only while nothing in it is half done:
        // closing it would drop what the person typed in one of its own
        // forms, or undo a half-made spend of a saved usage reset (a screen
        // reader, which can't hold, spends one with two presses of the same
        // button, and the first press has been made), or cancel a hold on
        // one of its buttons. Only
        // the dialog on top takes input, so only it can hold or be readied.
        let readied = |dialog: &crate::dialog::Dialog| {
            matches!(dialog, crate::dialog::Dialog::UsageAccount(_))
                && self.panes.quotas.confirmation_due.is_some()
        };
        let top = window.dialog.as_ref().is_some_and(|dialog| {
            dialog.at_rest() && !readied(dialog) && !window.holds.is_holding()
        });
        let readings = notices
            + usize::from(top)
            + window
                .covered_dialogs
                .iter()
                .filter(|(dialog, _)| dialog.at_rest())
                .count();
        history::blocked(open, readings)
    }

    /// Shows another place without repeating any action taken there.
    pub(crate) fn go(&mut self, forward: bool, tx: &mut Tx) {
        // A mouse's Back reaches the root of the page that hides the
        // workspace too, and there is no step to take from it.
        if crate::module_health::takes_window(self) || self.history_blocked(tx.window_key()) {
            return;
        }
        if self.quick_history(tx.window_key()) {
            if !forward && !crate::rail::panel::holds_keys(self, tx.window_key()) {
                self.quick_back(tx);
            }
            return;
        }
        // The row Settings is at is kept with the place it leaves.
        let here = self.place_of(tx.window_key());
        let window = self.windows.get_mut(tx.window_key());
        window.pages.history.note(here.clone());
        let from = here.dialogs.clone();
        let to = if forward {
            window.pages.history.forward(here)
        } else {
            window.pages.history.back(here)
        };
        let Some(to) = to else { return };
        self.windows.get_mut(tx.window_key()).work_search.leave();
        tx.instant();
        self.restore_readings(&from, &to.dialogs, tx);
        self.press_leaving_view(&to.view, tx);
        self.show_view_in(tx.window_key(), views::place_key(&to.view));
        let view_key = self.view_of(tx.window_key()).id.clone();
        // The step puts back the Alfonsos this window showed there.
        for (group, agent) in &to.groups {
            self.pick_agent(tx.window_key(), *group, agent);
        }
        // And the tab each pane showed; a pane closed since has left the
        // history.
        for tab in &to.tabs {
            self.show_tab(tx.window_key(), tab.pane, tab.shown);
        }
        let groups = self.view_of(tx.window_key()).root.group_subjects();
        let focused = groups.iter().find(|(_, agent)| *agent == to.focus);
        let (group, focus) = (
            focused.map(|(group, _)| *group),
            focused
                .or_else(|| groups.first())
                .map_or(to.focus.clone(), |(_, agent)| (*agent).to_owned()),
        );
        let window = self.windows.get_mut(tx.window_key());
        if let Some(group) = group {
            window.pages.last_group.insert(view_key, group);
        }
        *window.focus = focus;
        // A surviving ask keeps its own field in focus; a new one takes the
        // keyboard through the modal. The view behind neither takes it away.
        let free = self.windows.get(tx.window_key()).dialog.is_none();
        if free {
            if self.windows.get(tx.window_key()).notices_panel.is_open() {
                crate::ui::focus(tx, crate::notices_panel::SURFACE);
            } else if let Some(
                Reading::Words {
                    card: Some(card), ..
                }
                | Reading::CallWords(history::CallReading {
                    return_to: Some(card),
                    ..
                }),
            ) = from.last()
            {
                crate::ui::focus(tx, card);
            } else {
                tx.blur();
            }
        }
        // Settings shows the page, scope, search and row it showed there;
        // the row takes the keyboard when nothing over the view holds it.
        if let Some(settings) = &to.settings {
            let focus = free && !self.windows.get(tx.window_key()).notices_panel.is_open();
            crate::panes::settings::places::arrive(self, settings, focus, tx);
        }
        crate::panes::analytics::runs_entry::arrive(self, to.analytics.as_ref(), tx);
        crate::dialog::run_detail::history::arrived(self, &from, &to.dialogs, tx);
        let place = self.place_of(tx.window_key());
        self.windows
            .get_mut(tx.window_key())
            .pages
            .history
            .arrived(place);
    }

    fn restore_readings(&mut self, from: &[Reading], to: &[Reading], tx: &mut Tx) {
        let plan = history::restore(from, to);
        for reading in plan.close.iter().rev() {
            match reading {
                Reading::Notices => crate::notices_panel::toggle(self, tx),
                Reading::Ask { .. }
                | Reading::Run { .. }
                | Reading::Work(_)
                | Reading::Call { .. }
                | Reading::Conversation(_)
                | Reading::CallWords(_)
                | Reading::Words { .. }
                | Reading::Room(_)
                | Reading::Document(_)
                | Reading::Listed(_)
                | Reading::Details { .. }
                | Reading::ContextPart(_)
                | Reading::Step(_)
                | Reading::MagicNote { .. }
                | Reading::UsageAccount { .. }
                | Reading::PlanChange { .. }
                | Reading::RunDetail(_)
                | Reading::RunTranscript(_) => self.close_dialog(tx.window_key()),
            }
        }
        if let Some((_, reading)) = plan.reading {
            crate::panes::ask_dialog::set_reading(self, reading, Some(tx));
        }
        for reading in plan.open {
            let opened = match reading {
                Reading::Notices => {
                    crate::notices_panel::toggle(self, tx);
                    self.windows.get(tx.window_key()).notices_panel.is_open()
                }
                Reading::Ask { id, reading } => {
                    let opened = if matches!(
                        &*self.windows.get(tx.window_key()).dialog,
                        Some(crate::dialog::Dialog::Call(_))
                    ) {
                        crate::panes::ask_dialog::open_from_view_over(self, id, tx)
                    } else {
                        crate::panes::ask_dialog::open(
                            self,
                            crate::dialog::one_holder::By::Press(tx),
                            id,
                        )
                    };
                    if opened {
                        crate::ui::focus(tx, crate::dialog::SURFACE);
                        if reading.is_some() {
                            crate::panes::ask_dialog::set_reading(self, *reading, Some(tx));
                        }
                    }
                    opened
                }
                Reading::Run { run, agent, title } => {
                    crate::panes::run_chart::open(self, run, agent, title, tx);
                    true
                }
                Reading::Work(reading) => {
                    let over = matches!(
                        &*self.windows.get(tx.window_key()).dialog,
                        Some(crate::dialog::Dialog::Call(_))
                    );
                    crate::dialog::work::reopen(self, reading, over, tx)
                }
                Reading::Call { chat, call } => crate::dialog::call::reopen(self, chat, call, tx),
                Reading::Conversation(opening) => {
                    crate::dialog::conversation::reopen(self, opening, tx);
                    true
                }
                Reading::Words { page, card } => {
                    crate::dialog::words::open(self, page.clone(), card.clone(), tx);
                    true
                }
                Reading::CallWords(reading) => {
                    crate::dialog::call_words::open(self, reading.clone(), tx);
                    true
                }
                Reading::Room(open) => {
                    crate::dialog::room::reopen(self, open, tx);
                    true
                }
                Reading::Document(document) => {
                    crate::panes::document::open(self, document.clone(), Some(tx));
                    true
                }
                Reading::Listed(reading) => {
                    crate::panes::document::listed::reopen(self, reading, tx)
                }
                Reading::Details { agent } => crate::dialog::details::reopen(self, agent, tx),
                Reading::ContextPart(reading) => {
                    crate::dialog::context_part::reopen(self, reading, tx);
                    true
                }
                Reading::Step(reading) => crate::dialog::step::reopen(self, reading, tx),
                Reading::MagicNote { pane, home, note } => {
                    crate::magic_context::notes::dialog::reopen(self, *pane, home, *note, tx)
                }
                Reading::UsageAccount { pane, account } => {
                    crate::dialog::usage_account::open(self, *pane, account, tx);
                    matches!(
                        &*self.windows.get(tx.window_key()).dialog,
                        Some(crate::dialog::Dialog::UsageAccount(opened)) if opened.id == *account
                    )
                }
                Reading::PlanChange { agent } => {
                    crate::dialog::plan_change::reopen(self, agent, tx)
                }
                Reading::RunDetail(reading) => {
                    crate::dialog::run_detail::history::reopen(self, reading, tx)
                }
                Reading::RunTranscript(reading) => {
                    crate::dialog::run_transcript::reopen(self, reading, tx)
                }
            };
            if !opened {
                break;
            }
        }
    }
}
