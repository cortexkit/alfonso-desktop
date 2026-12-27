//! What closing Alfonso would lose or cut off, in every window. The question
//! before a restart into a new version names it, and after a restart of
//! CortexKit's service Alfonso doesn't open itself again before it is gone.
//! The words are core's ([`Unfinished`]).

use alfonso_core::app_update::Unfinished;

use crate::panes::analytics::{budget_edit, budgets as budgets_page};
use crate::panes::settings as settings_page;
use crate::source::quick_sessions;
use crate::source::update::Driver;
use crate::state::window::WindowState;
use crate::state::{App, Which, WindowId};
use crate::views::Component;

/// Everything unfinished, in the order it is named.
pub(crate) fn list(s: &App) -> Vec<Unfinished> {
    let setup_waits = crate::dialog::setup::waits_for_an_answer(s);
    let quick_boxes = s.data.quick_sessions.chats.boxes_with_words();
    [
        (s.voice.unfinished(), Unfinished::Recording),
        (settings(s) || budgets(s), Unfinished::Settings),
        (setup_waits, Unfinished::Setup),
        (
            !setup_waits && crate::dialog::setup::at_work(s),
            Unfinished::SetupRuns,
        ),
        (crate::panes::sign_ins::under_way(s), Unfinished::SignIn),
        (files(s), Unfinished::Files),
        (quick_boxes == 1, Unfinished::QuickMessage),
        (quick_boxes > 1, Unfinished::QuickMessages),
        (form(s), Unfinished::Form),
        (Driver::runs_from_here(&s.data), Unfinished::Update),
    ]
    .into_iter()
    .filter_map(|(there, one)| there.then_some(one))
    .collect()
}

/// Changes on Settings' pages, the budgets of this computer among them, that
/// aren't applied. AI Model Routing's page keeps its own beside them.
fn settings(s: &App) -> bool {
    s.data
        .settings
        .drafts
        .values()
        .any(|draft| draft.has_edits())
        || s.data.routing_page.draft().holds_change()
}

/// Changes to the budgets for all computers together that aren't applied.
fn budgets(s: &App) -> bool {
    s.data.budget_shared.unapplied()
}

/// Switches the person turned under a phone or an app on Computers, whose Save
/// they haven't pressed. Those of a device that is no longer listed don't
/// count: nothing shows them any more, so nobody could save or undo them.
fn device_switches(s: &App) -> bool {
    s.data.device_access.iter().any(|(device, editor)| {
        editor.draft()
            && alfonso_core::panes::computers::picked_device(
                &s.data.computers,
                Some(device.as_str()),
            )
            .is_some()
    })
}

/// Files added to a message, an answer or a post, ready or still being
/// prepared.
fn files(s: &App) -> bool {
    s.chat_composers
        .values()
        .any(|held| !held.files.staged.is_empty() || held.files.preparing() > 0)
        || s.panes.ask_dialog.holds_files()
        || s.data.quick_sessions.chats.holds_files()
}

/// An open form, in a dialog, also under another one, or in a pane, a
/// reply or note that is still being written, a memory's unsaved change, or
/// what a phone may do, changed and not saved.
fn form(s: &App) -> bool {
    form_except(s, None)
}

/// A press to keep one form cannot consent to discarding any other form,
/// including a covered one in this window.
pub(crate) fn only_form(s: &App, which: WindowId) -> bool {
    list(s) == [Unfinished::Form] && !form_except(s, Some(which))
}

fn form_except(s: &App, except: Option<WindowId>) -> bool {
    let in_a_window = |window: &WindowState| {
        let skip = except.is_some_and(|id| std::ptr::eq(window, s.windows.get(id)));
        window
            .dialog
            .iter()
            .skip(usize::from(skip))
            .chain(window.covered_dialogs.iter().map(|(under, _)| under))
            .any(|dialog| dialog.is_form() || dialog.holds_words())
            || window.hire_away.is_some()
            || crate::panes::reader::drafts::writes_a_reply(window)
            || window.magic.any_unsaved()
            || !window.panes.budgets.buffers.is_empty()
            || window.panes.catalog.tools.edits_a_label()
    };
    s.windows.iter().any(in_a_window)
        || s.windows
            .ids()
            .into_iter()
            .any(|window| quick_sessions::forms::shown_in(s, window))
        || s.data.quick_sessions.forms.holds_words()
        || s.panes.projects.fills_in()
        || s.panes.sign_ins.fills_in()
        || device_switches(s)
}

/// Whether the page window `which` shows holds words the person typed into it,
/// or switches they turned, that closing Alfonso would lose. It then stays as
/// it is, so they can finish there or copy their words out, where another page
/// gives way to the notice.
/// A dialog stands in front of the notice anyway, and a recording or an added
/// file has no words to copy.
pub(crate) fn on_page(s: &App, which: impl Which) -> bool {
    let window = s.windows.get(which);
    let id = s.windows.id_of(which);
    if let Some(shown) = quick_sessions::area::showing(s, which) {
        return match shown {
            quick_sessions::area::Showing::Form(_) => true,
            quick_sessions::area::Showing::Chat => quick_sessions::chats::words_in_sight(s, which),
            quick_sessions::area::Showing::Nothing => false,
        };
    }
    let shows = |component| {
        s.shown_panes(which)
            .iter()
            .any(|(_, shown)| *shown == component)
    };
    budgets_in_a_bar(s, which)
        || (!window.panes.budgets.buffers.is_empty() && budgets_page::shown_in(s, which))
        || (window.panes.catalog.tools.edits_a_label() && shows(Component::Package))
        || (crate::panes::reader::drafts::writes_a_reply(window) && shows(Component::Reader))
        || (window.magic.any_unsaved() && shows(Component::MagicContext))
        || (s.panes.projects.fills_in_window(id) && shows(Component::Projects))
        || (device_switches(s) && shows(Component::Computers))
        || (s.panes.sign_ins.fills_in()
            && [
                Component::SignIns,
                Component::Catalog,
                Component::Package,
                Component::FlowDetails,
            ]
            .into_iter()
            .any(shows))
}

/// Whether window `which` shows the bar for changes that aren't applied, which
/// then says that Alfonso waits for them.
pub(crate) fn in_a_bar(s: &App, which: impl Which) -> bool {
    settings_page::shows_changes(s, which) || budgets_in_a_bar(s, which)
}

fn budgets_in_a_bar(s: &App, which: impl Which) -> bool {
    (budgets(s) || budget_edit::change_count(s) > 0) && budgets_page::shown_in(s, which)
}
