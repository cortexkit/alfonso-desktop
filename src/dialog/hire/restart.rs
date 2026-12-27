//! A handoff between two copies of Alfonso. The old one keeps the real
//! editor until the exact draft is on disk. The new one rebuilds the form,
//! not a press or a request that could be sent on the person's behalf.

use super::*;
use crate::drafts::HIRE_DRAFT;
use crate::module_health::recovery::restarted;
use crate::snapshot_writer::Queued;
use serde::{Deserialize, Serialize};
use steps_rules::{Space, Spot};

pub(super) const SAVE: &str = "hire-save-and-reopen";
const FAILED: &str = "Alfonso couldn’t save this draft. The form is still open.";
const CHANGED: &str =
    "The project or workspace changed. Copy your text before choosing where to hire again.";

#[derive(Default)]
pub(super) struct State {
    writing: Option<(String, Queued)>,
    pub(super) failed: bool,
    pub(super) unavailable: Option<&'static str>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    name: String,
    purpose: String,
    placement: Placement,
    title: String,
    head: Option<String>,
    workspace: Option<String>,
    computer: Option<String>,
    steps: Option<(Space, Spot, bool)>,
    choices: rules::restart::Choices,
}

pub(super) fn required(s: &App) -> bool {
    restarted::stands(s)
}

pub(super) fn waiting(s: &App) -> bool {
    Shown::peek(&s.drafts).resume_hire
}

fn eligible(opened: &Opened) -> bool {
    // An edited proposal answers the question as it was when opened. Never
    // turn that answer or a submitted hire into a new hire on startup.
    matches!(opened.page, Page::Form)
        && opened.changed.is_none()
        && opened.form.proposal().is_none()
        && opened.choosing.is_none()
        && !opened.checking()
        && opened.restart.unavailable.is_none()
        && opened.dispatch.as_ref().is_none_or(|d| d.attempt.is_none())
}

pub(super) fn offer(s: &InWindow, opened: &Opened) -> (&'static str, bool) {
    if opened.restart.writing.is_some() {
        ("Saving draft…", false)
    } else if !eligible(opened) || waiting(s) {
        (
            "CortexKit restarted. Keep this form open to copy your text.",
            false,
        )
    } else if !crate::unfinished::only_form(s, s.id()) {
        (
            "CortexKit restarted. Finish the other open work before reopening Alfonso.",
            false,
        )
    } else if opened.restart.failed {
        (FAILED, true)
    } else {
        (
            "CortexKit restarted. Return to this form without hiring.",
            true,
        )
    }
}

fn snapshot(s: &App, which: WindowId) -> Option<String> {
    let opened = opened(s, which)?;
    if !eligible(opened) {
        return None;
    }
    let form = &opened.form;
    let steps = match opened.steps() {
        Some(flow) => {
            let Step::Hire(space, spot) = flow.rules.step() else {
                return None;
            };
            Some((space.clone(), spot.clone(), flow.from_start))
        }
        None => None,
    };
    serde_json::to_string(&Saved {
        name: opened.name.text.clone(),
        purpose: opened.purpose.text.clone(),
        placement: form.place.placement.clone(),
        title: form.place.name.clone(),
        head: form.place.head.as_ref().map(|head| head.id.clone()),
        workspace: form
            .place
            .placement
            .project()
            .and_then(|id| project(s, id)?.workspace_id.clone()),
        computer: opened.there.as_ref().map(|there| there.fingerprint.clone()),
        steps,
        choices: form.choices_for_restart(),
    })
    .ok()
}

pub(super) fn save(s: &mut App, tx: &mut Tx, opening: &str) {
    let which = s.windows.id_of(tx.window_key());
    if !required(s)
        || waiting(s)
        || !crate::unfinished::only_form(s, which)
        || opened(s, which)
            .is_none_or(|form| form.opening() != opening || form.restart.writing.is_some())
        || s.windows.iter().any(|w| w.gate.looks_only())
    {
        return;
    }
    let Some(text) = snapshot(s, which) else {
        return;
    };
    if !s.allows(SAVE, &Operation::open_installed(), tx) {
        return;
    }
    let Some(ticket) = s.drafts.keep_hire(text.clone()) else {
        failed(s, which);
        return;
    };
    let state = &mut opened_mut(s, which).expect("the form that saved").restart;
    state.failed = false;
    state.writing = Some((text, ticket));
    s.wake_for_poll();
}

fn failed(s: &mut App, which: WindowId) {
    s.drafts.keep_hire(String::new());
    if let Some(held) = opened_mut(s, which) {
        held.restart.writing = None;
        held.restart.failed = true;
    }
}

pub(super) fn poll(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    if let Some((text, queued)) = opened(s, which).and_then(|o| o.restart.writing.as_ref()) {
        let Some(saved) = queued.saved() else {
            tx.wake_after(Duration::from_millis(50));
            return false;
        };
        if !saved
            || snapshot(s, which).as_ref() != Some(text)
            || s.drafts.get(HIRE_DRAFT).is_none_or(|d| d.text != *text)
            || !restarted::after_draft(s, which)
        {
            failed(s, which);
        }
        return true;
    }
    if !waiting(s)
        || which != s.windows.first_id()
        || s.windows.get(which).dialog.is_some()
        || s.windows.iter().any(|w| w.gate.looks_only())
        || crate::module_health::takes_window(s)
        || !s.data.fleet.read
        || (s.data.projects.registry.is_none() && !s.data.projects.failed)
    {
        return false;
    }
    let draft = s
        .drafts
        .get(HIRE_DRAFT)
        .and_then(|d| serde_json::from_str::<Saved>(&d.text).ok());
    s.drafts.resume_hire = false;
    let Some(draft) = draft else {
        alfonso_core::log_line!("The saved Hire form could not be read");
        return false;
    };
    let form = draft.restore(s);
    s.open_dialog(which, Dialog::Hire(form));
    s.drafts.keep_hire(String::new());
    crate::ui::focus_when_shown(tx, PURPOSE);
    s.wake_for_poll();
    true
}

impl Saved {
    fn current(&self, s: &App) -> Option<(Place, Option<PlaceWrites>)> {
        if let Some((space, spot, _)) = &self.steps {
            if let Space::Listed { id, .. } = space {
                workspace(s, id)?;
            }
            if let Spot::NewProject { .. } = spot {
                return steps::place(s, space, spot);
            }
        }
        let (mut place, writes) = match &self.placement {
            Placement::Cto { workspace, .. } => (cto_place(s, workspace)?, None),
            Placement::Head { project: id } | Placement::Hire { project: id } => {
                if project(s, id)?.workspace_id != self.workspace {
                    return None;
                }
                match &self.steps {
                    Some((space, spot, _)) => steps::place(s, space, spot)?,
                    None => (project_place(s, id)?, None),
                }
            }
        };
        if let Placement::Cto {
            workspace,
            reports_to: Some(id),
        } = &self.placement
        {
            place.head = Some(
                workspace_heads(s, workspace)
                    .into_iter()
                    .find(|head| head.id == *id)?,
            );
            place.placement = self.placement.clone();
        }
        (place.placement == self.placement
            && place.head.as_ref().map(|h| &h.id) == self.head.as_ref())
        .then_some((place, writes))
    }

    fn restore(self, s: &App) -> Box<Opened> {
        let current = self.current(s);
        let changed = current.is_none();
        let (place, writes) = current.unwrap_or_else(|| {
            (
                Place {
                    placement: self.placement,
                    name: self.title,
                    head: None,
                    folder: None,
                    folders: Folders::Unread,
                },
                None,
            )
        });
        let mut opened = Opened::in_steps(s, place, writes);
        opened.name = TextEdit::new(self.name);
        opened.purpose = TextEdit::new(self.purpose);
        opened.computer_set = true;
        if changed {
            opened.restart.unavailable = Some(CHANGED);
        }
        if let Some((space, spot, from_start)) = self.steps {
            let mut flow = Flow::standing(steps_rules::Flow::at_hire(space, spot));
            flow.from_start = from_start;
            opened.steps = Some(flow);
        }
        if let Some(fingerprint) = self.computer {
            let Some(place) = elsewhere::link(s, &fingerprint) else {
                opened.restart.unavailable =
                    Some("The selected computer isn’t connected. The draft cannot be sent here.");
                return opened;
            };
            let name = s.data.computer_label(&fingerprint).map(str::to_owned);
            opened.form.go_there(name.as_deref(), 0, None);
            opened.there = Some(Box::new(There {
                fingerprint,
                place,
                name,
                lost: false,
                reads: PairedReads::due(None, None),
            }));
            opened.dispatch = Some(Box::new(Dispatch::new(outbox::new_id())));
        }
        if !opened.form.resume_choices(self.choices) {
            opened.restart.unavailable = Some("The saved program is no longer available.");
        }
        opened
    }
}
