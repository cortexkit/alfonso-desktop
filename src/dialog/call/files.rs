//! File actions for a call that names one file, not for the call's output.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
};

use alfonso_core::{
    panes::{
        call_view::{self, Body},
        document::FileCommand,
        projects,
    },
    paths,
    wire::transcript::Part,
};
use alfonso_open_with::App as NativeApp;
use rune::{El, Tx};

use super::{Dialog, Opened, active_mut};
use crate::state::{InWindow, Which};
use crate::{
    menu,
    panes::document::{
        self,
        outside::{self, Finished},
    },
    state::App,
};

const OPEN_IN: &str = "call-open-in";
const COPY_PATH: &str = "call-copy-path";

#[derive(Default)]
pub(super) struct Files {
    home: Option<PathBuf>,
    pending: Option<(Target, Receiver<Finished>)>,
    copied: Option<Target>,
    pub(super) error: Option<String>,
}

impl Files {
    pub(super) fn new() -> Self {
        Self {
            home: dirs::home_dir(),
            ..Self::default()
        }
    }

    pub(super) fn clear(&mut self) {
        *self = Self {
            home: self.home.take(),
            ..Self::default()
        };
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Target {
    path: PathBuf,
    elsewhere: bool,
}

fn target(s: &App, opened: &Opened, drawn: Option<&Body>) -> Option<Target> {
    let Part::Tool {
        tool,
        input,
        arguments,
        arguments_truncated,
        input_truncated_fields,
        ..
    } = opened.view_part(s)
    else {
        return None;
    };
    let parsed;
    let input = match input {
        Some(input) => input.as_ref(),
        None if !arguments_truncated => {
            parsed = serde_json::from_str(arguments.as_deref()?).ok()?;
            &parsed
        }
        None => return None,
    };
    let tool = alfonso_core::tool_label::view_key(tool);
    let raw = super::tools::file_path(tool, input, input_truncated_fields)?;
    if matches!(tool, "aft_outline" | "aft_import") {
        let built;
        let view = if let Some(drawn) = drawn {
            drawn
        } else {
            built = opened.view(s);
            &built
        };
        let Body::Built(view) = view else { return None };
        // An outline can name a directory in its head. Only a file outline
        // supplies a card of its symbols with their line numbers.
        if view.head.is_none() || tool == "aft_outline" && !view.parts.iter().any(|part| {
            matches!(part, call_view::Part::LinesAt { path, .. } if path == raw.as_ref())
        }) {
            return None;
        }
    }
    let agent = opened.agent.as_deref().or(opened.worker_agent());
    let elsewhere = match opened.quick() {
        // Until this computer's own id is known, a quick session's files count
        // as another's: their paths can be copied, but not opened here.
        Some(quick) => s.data.project_computers.this_computer() != Some(quick.computer()),
        None => s.data.words_elsewhere(&opened.origin()).is_some(),
    };
    let path = Path::new(raw.as_ref());
    // Windows signs in as this person at the server that such a path names,
    // when a program only looks whether the file is there. The page looks by
    // itself, and any text a Fonso read can have led to the call.
    if raw.contains("://") || raw.starts_with("\\\\") || raw.starts_with("//") {
        return None;
    }
    let foreign_absolute = paths::root(&raw).is_some();
    let path = if path.is_absolute() || (elsewhere && foreign_absolute) {
        path.to_owned()
    } else {
        if elsewhere || foreign_absolute || path.has_root() {
            return None;
        }
        let joined = if let Some(inside) = raw.strip_prefix("~/") {
            let inside = Path::new(inside.trim_start_matches('/'));
            if inside.as_os_str().is_empty() || inside.has_root() || inside.is_absolute() {
                return None;
            }
            opened.files.home.as_ref()?.join(inside)
        } else {
            // Only our user's home is known, not another account's home.
            if raw.starts_with('~') {
                return None;
            }
            project_folder(s, opened, agent)?.join(path)
        };
        if !joined.is_absolute() {
            return None;
        }
        joined
    };
    path.file_name()?;
    Some(Target { path, elsewhere })
}

pub(super) fn project_folder<'a>(
    s: &'a App,
    opened: &'a Opened,
    agent: Option<&str>,
) -> Option<&'a Path> {
    // A quick session runs in the one folder it was opened in.
    if opened.quick().is_some() {
        let folder = opened.folder.as_deref().map(Path::new);
        return folder.filter(|folder| folder.is_absolute());
    }
    let chat = opened.chat.as_ref()?;
    let agent = agent.or_else(|| s.data.chat_agent(chat))?;
    let residence = s.data.residences.rows.get(agent)?;
    let session = residence.residence.as_ref()?;
    // The current project's folders don't identify an older or delegated session's working folder.
    if chat.0 != session.harness || session.session.as_deref() != Some(&chat.1) {
        return None;
    }
    let project_id = &residence.project.as_ref()?.id;
    let registry = s.data.projects.registry.as_ref()?;
    let mut matching = registry
        .projects
        .as_ref()?
        .iter()
        .filter(|project| project.id() == Some(project_id));
    let project = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let folders = projects::folders(project);
    let [folder] = folders.as_slice() else {
        return None;
    };
    let folder = Path::new(folder.path);
    folder.is_absolute().then_some(folder)
}

pub(super) fn buttons(s: &InWindow, opened: &Opened, body: &Body) -> impl Iterator<Item = El> {
    let Some(target) = target(s, opened, Some(body)) else {
        return [None, None].into_iter().flatten();
    };
    let open = (!target.elsewhere).then(|| {
        let target = target.clone();
        document::open_in_button(s, OPEN_IN.into(), true).on_press(
            move |s: &mut App, tx: &mut Tx| act(s, &target, FileCommand::OpenIn, None, tx),
        )
    });
    let copied = opened.files.copied.as_ref() == Some(&target);
    let copy = document::copy_path_button(s, COPY_PATH, copied, true)
        .on_press(move |s: &mut App, tx: &mut Tx| act(s, &target, FileCommand::CopyPath, None, tx));
    [open, Some(copy)].into_iter().flatten()
}

fn current(s: &App, which: impl Which) -> Option<(&Opened, Target)> {
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    if opened.read_notice(s).is_some() {
        return None;
    }
    Some((opened, target(s, opened, None)?))
}

fn menu(target: Target, apps: Option<Result<Vec<NativeApp>, String>>) -> menu::Opened {
    outside::open_in_menu(OPEN_IN.into(), apps, move |s, command, app, tx| {
        act(s, &target, command, app, tx);
    })
    .align_start()
}

fn act(s: &mut App, expected: &Target, command: FileCommand, app: Option<NativeApp>, tx: &mut Tx) {
    let Some((opened, target)) = current(s, tx.window_key()) else {
        return;
    };
    if &target != expected || (target.elsewhere && command != FileCommand::CopyPath) {
        return;
    }
    let pending = opened.files.pending.is_some();
    if command == FileCommand::OpenIn {
        menu(target.clone(), None).show(s, tx);
    }
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    if command.copies_path() {
        match outside::path_text(command, &target.path) {
            Ok(text) => {
                document::copy_text(s, text, tx);
                let files = &mut active_mut(s, tx.window_key())
                    .expect("the call is open")
                    .files;
                files.copied = Some(target);
                files.error = None;
            }
            Err(reason) => {
                active_mut(s, tx.window_key())
                    .expect("the call is open")
                    .files
                    .error = Some(outside::action_failure(command, reason));
            }
        }
    } else if !pending {
        let pending =
            outside::local_file_task(s, tx.window_key(), command, target.path.clone(), app);
        let files = &mut active_mut(s, tx.window_key())
            .expect("the call is open")
            .files;
        files.pending = pending.map(|job| (target, job));
        files.error = None;
    }
}

pub(crate) fn poll(s: &mut App, which: impl Which) -> bool {
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let Some((asked, job)) = &opened.files.pending else {
        return false;
    };
    let Ok(result) = job.try_recv() else {
        return false;
    };
    let target = current(s, which).and_then(|(_, target)| (&target == asked).then_some(target));
    active_mut(s, which)
        .expect("the call is open")
        .files
        .pending = None;
    let Some(target) = target else { return false };
    match result {
        Finished::Apps(apps)
            if s.windows
                .get(which)
                .menu
                .as_ref()
                .is_some_and(|menu| menu.anchored_to(OPEN_IN)) =>
        {
            *s.windows.get_mut(which).menu = Some(menu(target, Some(apps)));
        }
        Finished::File(command, Err(reason)) => {
            active_mut(s, which).expect("the call is open").files.error =
                Some(outside::action_failure(command, reason));
        }
        _ => return false,
    }
    true
}

pub(super) fn scene_menu(s: &mut App, apps: Vec<NativeApp>) {
    if let Some((_, target)) = current(s, s.windows.first_id()) {
        *s.windows.get_mut(s.windows.first_id()).menu = Some(menu(target, Some(Ok(apps))));
    }
}
