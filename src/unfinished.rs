//! What closing Alfonso would lose or cut off, in every window. The question
//! before a restart into a new version names it, as does the one before the
//! person closes a window or the app. After a restart of CortexKit's service,
//! Alfonso waits until nothing is unfinished before it opens itself again.
//! The words are core's ([`Unfinished`]).

use alfonso_core::app_update::Unfinished;
use alfonso_core::panes::computers::{device_spoken_name, picked_device};

use crate::panes::analytics::{budget_edit, budgets as budgets_page};
use crate::panes::settings as settings_page;
use crate::panes::sign_ins;
use crate::source::quick_sessions;
use crate::source::update::Driver;
use crate::state::window::WindowState;
use crate::state::{App, Which, WindowId};
use crate::views::Component;

/// Everything unfinished, in the order it is named.
pub(crate) fn list(s: &App) -> Vec<Unfinished> {
    let setup_waits = crate::dialog::setup::waits_for_an_answer(s);
    let mut list: Vec<_> = [
        (s.voice.unfinished(), Unfinished::Recording),
        (settings(s) || budgets(s), Unfinished::Settings),
        (setup_waits, Unfinished::Setup),
        (
            !setup_waits && crate::dialog::setup::at_work(s),
            Unfinished::SetupRuns,
        ),
        (sign_ins::under_way(s), Unfinished::SignIn),
        (form(s), Unfinished::Form),
        (Driver::runs_from_here(&s.data), Unfinished::Update),
    ]
    .into_iter()
    .filter_map(|(there, one)| there.then_some(one))
    .collect();
    list.extend(
        device_switches(s).map(|device| Unfinished::DevicePermissions(device_spoken_name(&device))),
    );
    if s.unsaved.said {
        unsaved(s, &mut list);
    }
    for (agent, chat) in s.chat_composers.iter() {
        let count = chat.files.preparing();
        if count > 0 {
            list.push(Unfinished::Loading {
                place: chat_title(s, agent),
                count,
            });
        }
    }
    for (id, count) in s.panes.ask_dialog.loading_photos() {
        list.push(Unfinished::Loading {
            place: question_title(s, id),
            count,
        });
    }
    list.extend(quick_sessions::chats::loading(s, None));
    list.sort();
    list
}

/// What closing window `window` would lose while others stay open, or closing
/// the whole app with none. Unlike [`list`] it leaves out a form nobody
/// changed, and the notes and replies that are kept as a window goes. What
/// every window shows, such as changes in Settings, stays with the others, and
/// a sign-in under way goes on without the window it began in.
pub(crate) fn before_closing(s: &App, window: Option<WindowId>) -> Vec<Unfinished> {
    let Some(window) = window else {
        let mut all = list(s);
        let forms = s.windows.ids().into_iter().any(|id| changed_form(s, id))
            || s.panes.projects.fills_in()
            || sign_ins::holds_changes(s);
        all.retain(|one| *one != Unfinished::Form || forms);
        if crate::dialog::setup::waits_with_its_plan(s)
            && let Some(setup) = all.iter_mut().find(|one| **one == Unfinished::Setup)
        {
            *setup = Unfinished::SetupPlan;
        }
        return all;
    };
    let number = s.windows.number(window);
    let form = changed_form(s, window)
        || s.panes.projects.fills_in_window(window)
        || (sign_ins::goes_with(s, window) && sign_ins::holds_changes(s));
    [
        (s.voice.unfinished_only_in(window), Unfinished::Recording),
        (form, Unfinished::Form),
    ]
    .into_iter()
    .filter_map(|(there, one)| there.then_some(one))
    .chain(quick_sessions::chats::loading(s, Some(number)))
    .collect()
}

/// Whether window `id` holds something filled in that goes with it.
fn changed_form(s: &App, id: WindowId) -> bool {
    let window = s.windows.get(id);
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(under, _)| under))
        .any(|dialog| dialog.lost_with_its_window(s))
        || window.hire_away.is_some()
        || window.magic.any_unsaved()
        || !window.panes.budgets.buffers.is_empty()
        || window.panes.catalog.tools.edits_a_label()
        || s.data
            .quick_sessions
            .forms
            .holds_words_in(s.windows.number(id))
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

/// A device that is no longer listed has no row in which to save or undo its edits.
fn device_switches(s: &App) -> impl Iterator<Item = alfonso_core::wire::computers::Device> + '_ {
    s.data.device_access.iter().filter_map(|(id, editor)| {
        if editor.changed_count() == 0 {
            return None;
        }
        picked_device(&s.data.computers, Some(id.as_str()))
    })
}

fn chat_title(s: &App, agent: &str) -> String {
    s.model
        .agent(agent)
        .map_or_else(|| "Chat".into(), |one| format!("Chat with {}", one.name))
}

fn question_title(s: &App, id: &str) -> String {
    let title = s
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .map(|ask| ask.q.as_str())
        .or_else(|| {
            s.model
                .closed_asks
                .values()
                .flatten()
                .find(|ask| ask.id == id)
                .map(|ask| ask.question.as_str())
        });
    title.map_or_else(|| "Question".into(), |title| format!("Question “{title}”"))
}

/// A failed snapshot can include notes and pending sends as well as edited
/// boxes. Never mistake an unknown draft key for text the person wrote.
pub(crate) fn unsaved(s: &App, list: &mut Vec<Unfinished>) {
    let mut names = std::collections::BTreeSet::new();
    for key in s.drafts.unsaved_keys() {
        if let Some(title) = quick_sessions::chats::draft_title(s, key) {
            names.insert(title);
        } else if let Some((id, _)) = key.split_once('/')
            && id.starts_with("ask_")
        {
            names.insert(question_title(s, id));
        } else if s.model.agent(key).is_some() {
            names.insert(chat_title(s, key));
        }
    }
    if names.is_empty() {
        list.push(Unfinished::Unsaved(None));
    }
    list.extend(
        names
            .into_iter()
            .map(|name| Unfinished::Unsaved(Some(name))),
    );
}

/// An open form, in a dialog, also under another one, or in a pane, a
/// reply or note that is still being written, or a memory's unsaved change.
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
        || (shows(Component::Computers) && device_switches(s).next().is_some())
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
