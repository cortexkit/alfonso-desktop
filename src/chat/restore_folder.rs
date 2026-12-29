//! The two ways out of a missing folder after restore.
//! The failed read names a path, not who owns it. The project comes from the
//! Fonso or session, never from that path.

use alfonso_chat::list::follow::Failure;
use alfonso_core::{
    gate::{Operation, PickToken},
    model::Agent,
    panes::details_dialog::shown_source::ShownSource,
    wire::{Op, restore_folder::previous, transcript::Key},
};
use rune::{Align, El, FileDialogOptions, Tx, col, text};

use crate::source::quick_sessions::{area, chats, restore};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{self, S6, S12};

#[cfg(test)]
tests_in! { screens_windows: mod tests; }

fn waiting(s: &App, key: &Key) -> Option<Option<String>> {
    let follow = s.data.chat_list(key)?;
    let Failure::Refused { code, detail, .. } = follow.refused().or(follow.trouble())? else {
        return None;
    };
    previous(code, detail.as_ref()).map(|path| path.map(str::to_owned))
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Project { id: String, name: String },
    Choose(restore::Choice),
}

#[derive(Clone, Debug, PartialEq)]
struct Offer {
    window: WindowId,
    pane: u64,
    agent: Option<String>,
    key: Key,
    old: Option<String>,
    action: Action,
}

fn for_project(s: &App, window: WindowId, pane: u64, agent: &Agent) -> Option<Offer> {
    let key = s.data.chat_of(&agent.id)?;
    let old = waiting(s, &key)?;
    if !matches!(s.data.shown_source(&agent.id), ShownSource::Local) {
        return None;
    }
    let id = agent.project_id.clone()?;
    let action = Action::Project {
        id,
        name: agent.project.clone(),
    };
    Some(Offer {
        window,
        pane,
        agent: Some(agent.id.clone()),
        key,
        old,
        action,
    })
}

fn for_quick(s: &App, window: WindowId, pane: u64) -> Option<Offer> {
    let visit = area::visit(s, window)?;
    let shown = &visit.shown;
    let key = shown.chat.listed();
    let old = waiting(s, &key)?;
    let host = &s.data.quick_sessions;
    if visit.chat_shown() != Some(pane)
        || !host.is_here(shown.chat.computer())
        || !chats::proved(s, shown)
    {
        return None;
    }
    let action = match host.project_id(&shown.row) {
        Some(id) => {
            let name = crate::panes::projects::projects(s)
                .and_then(|projects| projects.into_iter().find(|p| p.0 == id))
                .map_or_else(|| "this project".into(), |(_, name)| name);
            Action::Project {
                id: id.to_owned(),
                name,
            }
        }
        None => Action::Choose(restore::offered(s, window)?),
    };
    Some(Offer {
        window,
        pane,
        agent: None,
        key,
        old,
        action,
    })
}

pub(super) fn project(s: &InWindow, pane: u64, agent: &Agent) -> Option<El> {
    if s.sample() && s.live.is_none() {
        return picture(s, &s.data.chat_of(&agent.id)?, Some(&agent.project));
    }
    let offer = for_project(s, s.id(), pane, agent)?;
    Some(offer.draw(s))
}

pub(super) fn quick(s: &InWindow, pane: u64) -> Option<El> {
    if s.sample() && s.live.is_none() {
        return picture(s, &area::visit(s, s.id())?.shown.chat.listed(), None);
    }
    Some(for_quick(s, s.id(), pane)?.draw(s))
}

// Sample screens show the recorded wait and the matching button, but
// cannot open a real folder picker.
fn picture(s: &App, key: &Key, project: Option<&str>) -> Option<El> {
    let old = waiting(s, key)?;
    let (why, label) = description(project);
    Some(notice(
        s,
        why,
        old,
        None,
        action::button(&s.palette, label, Weight::Primary, Size::Form, true),
    ))
}

fn description(project: Option<&str>) -> (String, &'static str) {
    match project {
        Some(name) => (
            format!(
                "Add or approve a folder for {name} on this computer to continue restoring its chats."
            ),
            "Open project",
        ),
        None => (
            "Choose a folder on this computer for this chat to work in.".to_owned(),
            "Choose a folder…",
        ),
    }
}

impl Offer {
    fn status(&self, s: &App) -> Option<(&'static str, bool)> {
        match &self.action {
            Action::Project { .. } => None,
            Action::Choose(choice) => restore::status(&s.data, choice),
        }
    }

    fn current(&self, s: &App) -> bool {
        if !s.windows.has(self.window) || s.windows.get(self.window).dialog.is_some() {
            return false;
        }
        let current = if let Some(id) = &self.agent {
            if !s
                .shown_chat_panes(self.window)
                .iter()
                .any(|(pane, subject, _)| *pane == self.pane && *subject == id)
            {
                return false;
            }
            s.agent(id)
                .and_then(|agent| for_project(s, self.window, self.pane, agent))
        } else {
            for_quick(s, self.window, self.pane)
        };
        current.as_ref() == Some(self) && self.status(s).is_none_or(|(_, enabled)| enabled)
    }

    fn draw(self, s: &App) -> El {
        let (why, label) = description(match &self.action {
            Action::Project { name, .. } => Some(name),
            Action::Choose(_) => None,
        });
        let status = self.status(s);
        // A change under a held click must not retarget the press. Do not put
        // the chat id or previous folder in the framework’s element keys.
        let key = format!("chat-restore-{}-{}", self.pane, self.control_key());
        let button = action::button(
            &s.palette,
            label,
            Weight::Primary,
            Size::Form,
            status.is_none_or(|(_, enabled)| enabled),
        )
        .key(key.clone());
        let old = self.old.clone();
        let button = crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
            self.pressed(s, &key, tx)
        });
        notice(s, why, old, status.map(|(words, _)| words), button)
    }

    fn control_key(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.key.hash(&mut h);
        self.agent.hash(&mut h);
        self.old.hash(&mut h);
        match &self.action {
            Action::Project { id, name } => (id, name).hash(&mut h),
            Action::Choose(choice) => choice.hash_control(&mut h),
        }
        h.finish()
    }

    fn pressed(&self, s: &mut App, key: &str, tx: &mut Tx) {
        if s.windows.id(tx.window_key()) != Some(self.window) || !self.current(s) || tx.key_repeat()
        {
            return;
        }
        match &self.action {
            Action::Project { id, .. } => {
                if self.agent.is_none() {
                    area::leave(s, self.window);
                }
                crate::panes::projects::show_project(s, id.clone(), tx);
            }
            Action::Choose(choice) => {
                if s.windows.get(self.window).gate.looks_only() {
                    return;
                }
                let target = chats::send::target(&choice.shown.chat);
                let Some(token) = s.allows_pick(key, Op::HarnessChooseFolder.name(), &target, tx)
                else {
                    return;
                };
                let offered = self.clone();
                tx.open_folder(
                    FileDialogOptions {
                        title: "Choose a folder for this chat".into(),
                        ..Default::default()
                    },
                    move |s: &mut App, answer, tx| {
                        use crate::ui::file_dialog::{Kind, answer as picked};
                        let result = picked(answer, Kind::Folder, "restored chat: folder picker");
                        offered.picked(s, token, result, tx);
                    },
                );
            }
        }
    }

    fn picked(
        &self,
        s: &mut App,
        token: PickToken,
        result: Result<Option<std::path::PathBuf>, &'static str>,
        tx: &mut Tx,
    ) {
        if !s.windows.has(self.window) {
            return;
        }
        let Action::Choose(choice) = &self.action else {
            return;
        };
        let path = result
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .filter(|path| path.is_absolute())
            .and_then(|p| p.to_str());
        let Some(path) =
            path.filter(|_| self.current(s) && s.windows.id(tx.window_key()) == Some(self.window))
        else {
            s.windows.get_mut(self.window).gate.cancel_pick(token);
            if self.current(s) && !matches!(result, Ok(None)) {
                restore::unusable(&mut s.data, choice);
                tx.instant();
            }
            return;
        };
        let operation = Operation {
            kind: Op::HarnessChooseFolder.name(),
            target: chats::send::target(&choice.shown.chat),
            choice: path.to_owned(),
        };
        if s.spends_pick(self.window, token, &operation) {
            restore::send(s, choice.clone(), path);
            tx.instant();
        }
    }
}

pub(super) fn notice(
    s: &App,
    why: String,
    old: Option<String>,
    status: Option<&str>,
    button: El,
) -> El {
    let line = |word: String| {
        text(word)
            .font(scale::HISTORY_NOTE)
            .color(s.palette.ink_2)
            .align(Align::Center)
            .min_w(0.)
            .wrap_anywhere()
    };
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center()
        .px(scale::HISTORY_INSET)
        .child(
            col()
                .w_full()
                .max_w(scale::CHAT_NOTICE_WIDTH)
                .min_w(0.)
                .items_center()
                .gap(S12)
                .child(
                    text("This chat needs a folder to finish restoring")
                        .font(scale::HISTORY_TITLE)
                        .color(s.palette.ink)
                        .align(Align::Center)
                        .wrap_anywhere(),
                )
                .child(
                    col()
                        .w_full()
                        .gap(S6)
                        .items_center()
                        .child(line(why))
                        .children(old.map(|old| line(format!("Previous folder: {old}")))),
                )
                .children(status.map(|message| line(message.to_owned())))
                .child(button),
        )
}
