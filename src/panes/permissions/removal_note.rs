//! The question before an ordinary permission is removed: for a block, for one
//! whose provider's note says what will change, and for every permission of
//! another computer, which the question names.

use rune::Tx;

use crate::dialog::one_holder::{By, Held};
use crate::dialog::{self, Dialog};
use crate::source::permission_reads::paired::{revoke_link, revoke_operation};
use crate::source::screen_reader;

use super::{App, Component, Grant, Pressed, WindowId, elsewhere, rules, send_revoke};

#[derive(Clone)]
enum Target {
    Local {
        pressed: Pressed,
        link: u64,
    },
    /// `asked` is the question as it was opened: the button stands for
    /// nothing else.
    There {
        machine: String,
        grant: Grant,
        link: (String, u64),
        asked: rules::elsewhere::Question,
    },
    /// A picture's question, whose button does nothing.
    Picture,
}

pub struct Opened {
    serial: u64,
    pane: u64,
    view: String,
    paragraphs: Vec<String>,
    title: String,
    confirm: &'static str,
    target: Target,
    invalidated: bool,
}

impl Opened {
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }
    pub(crate) fn pane(&self) -> u64 {
        self.pane
    }
    pub(crate) fn paragraphs(&self) -> &[String] {
        &self.paragraphs
    }
    pub(crate) fn title(&self) -> &str {
        &self.title
    }
    pub(crate) fn confirm(&self) -> &'static str {
        self.confirm
    }
    pub(crate) fn invalidated(&self) -> bool {
        self.invalidated
    }

    pub(crate) fn held(&self) -> Option<Held> {
        if self.invalidated {
            return None;
        }
        match &self.target {
            Target::Local { pressed, .. } => Some(Held::Permission {
                machine: None,
                module: pressed.grant.module.clone(),
                id: pressed.grant.id.clone(),
            }),
            Target::There { machine, grant, .. } => Some(Held::Permission {
                machine: Some(machine.clone()),
                module: grant.module.clone(),
                id: grant.id.clone(),
            }),
            Target::Picture => None,
        }
    }

    fn holds(&self, s: &App, owner: WindowId) -> bool {
        s.view_of(owner).id == self.view
            && s.shown_panes(owner)
                .contains(&(self.pane, Component::Permissions))
            && match &self.target {
                Target::Local { pressed, link } => {
                    s.data.permission_reads.link() == *link && pressed.holds(s, owner)
                }
                Target::There {
                    machine,
                    grant,
                    link,
                    asked,
                } => {
                    revoke_link(&s.data, machine, grant).as_ref() == Some(link)
                        && elsewhere::question(s, machine, grant).as_ref() == Some(asked)
                }
                Target::Picture => s.sample(),
            }
    }

    pub(crate) fn stale(&self, s: &App, owner: WindowId) -> bool {
        !self.invalidated && !self.holds(s, owner)
    }

    pub(crate) fn invalidate(&mut self) {
        self.invalidated = true;
    }
}

pub(super) fn open_local(s: &mut App, pressed: Pressed, tx: &mut Tx) {
    let pane = pressed.pane;
    let link = s.data.permission_reads.link();
    open(s, pane, Target::Local { pressed, link }, tx);
}

/// Asks before `grant`, a permission of the paired computer `machine` alone,
/// is revoked there. Nothing opens while it can't be.
pub(super) fn open_there(s: &mut App, pane: u64, machine: &str, grant: &Grant, tx: &mut Tx) {
    let (Some(link), Some(asked)) = (
        revoke_link(&s.data, machine, grant),
        elsewhere::question(s, machine, grant),
    ) else {
        return;
    };
    open(
        s,
        pane,
        Target::There {
            machine: machine.to_owned(),
            grant: grant.clone(),
            link,
            asked,
        },
        tx,
    );
}

/// The question about this computer's `grant`: its paragraphs, and whether it
/// is a block.
fn asked_here(grant: &Grant) -> (Vec<String>, bool) {
    let denial = rules::installed_module_denial(grant);
    let mut paragraphs = Vec::new();
    if let Some(name) = rules::installed_module_name(&grant.holder) {
        paragraphs.push(format!("For: {name}"));
        if denial && !grant.scope.is_empty() {
            paragraphs.push(grant.scope.clone());
        }
    } else {
        // The note speaks of "it", so the question names the permission first.
        let subject = rules::subject_text(grant);
        if !subject.trim().is_empty() {
            paragraphs.push(format!("Permission: {subject}"));
        }
    }
    paragraphs.extend(grant.removal_note.iter().cloned());
    (paragraphs, denial)
}

fn open(s: &mut App, pane: u64, target: Target, tx: &mut Tx) {
    let owner = s.windows.id_of(tx.window_key());
    let state = s.windows.get(owner);
    if tx.key_repeat() || state.dialog.is_some() || state.menu.is_some() {
        return;
    }
    let (title, paragraphs, confirm) = match &target {
        Target::Local { pressed, .. } => {
            let (paragraphs, denial) = asked_here(&pressed.grant);
            if !denial && pressed.grant.removal_note.is_none() {
                return;
            }
            let (title, confirm) = if denial {
                (
                    "Remove this \u{2018}Don\u{2019}t allow\u{2019} rule?",
                    "Remove rule",
                )
            } else {
                (rules::TITLE, "Revoke")
            };
            (title.to_owned(), paragraphs, confirm)
        }
        Target::Picture => return,
        Target::There { asked, .. } => {
            (asked.title.clone(), asked.paragraphs.clone(), asked.confirm)
        }
    };
    let opened = Opened {
        serial: dialog::permission_review::next_opening(),
        pane,
        view: s.view_of(owner).id.clone(),
        paragraphs,
        title,
        confirm,
        target,
        invalidated: false,
    };
    if !opened.holds(s, owner) {
        return;
    }
    dialog::permission_review::poll(s);
    if opened
        .held()
        .is_some_and(|held| s.forward_to_holder(&held, tx))
    {
        return;
    }
    s.open_dialog_by(Dialog::PermissionNote(Box::new(opened)), By::Press(tx));
    tx.instant();
}

/// Shows the question `asked` over pane `pane` for a picture. Its button does
/// nothing.
pub(super) fn show_sample(s: &mut App, pane: u64, asked: rules::elsewhere::Question) {
    let window = s.windows.first_id();
    let opened = Opened {
        serial: dialog::permission_review::next_opening(),
        pane,
        view: s.view_of(window).id.clone(),
        paragraphs: asked.paragraphs,
        title: asked.title,
        confirm: asked.confirm,
        target: Target::Picture,
        invalidated: false,
    };
    *s.windows.scene_mut().dialog = Some(Dialog::PermissionNote(Box::new(opened)));
}

fn top(s: &App, owner: WindowId, serial: u64) -> Option<&Opened> {
    match s.windows.get(owner).dialog.as_ref()? {
        Dialog::PermissionNote(opened) if opened.serial == serial => Some(opened),
        _ => None,
    }
}

pub(super) fn current(s: &App, owner: WindowId, serial: u64) -> bool {
    s.windows.get(owner).menu.is_none()
        && top(s, owner, serial).is_some_and(|opened| !opened.invalidated && opened.holds(s, owner))
}

pub(crate) fn confirm(s: &mut App, serial: u64, tx: &mut Tx) {
    let owner = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || !current(s, owner, serial) {
        dialog::permission_review::poll(s);
        return;
    }
    let Some(target) = top(s, owner, serial).map(|opened| opened.target.clone()) else {
        return;
    };
    match target {
        Target::Local { pressed, .. } => send_revoke(s, pressed, Some(serial), tx),
        Target::Picture => {}
        Target::There { machine, grant, .. } => send_there(s, serial, machine, grant, tx),
    }
}

/// The press on the question about `grant` of the paired computer `machine`:
/// one operation at the input gate, that names both. A press that isn't the
/// person's own pointer or keyboard asks this computer's check first, and the
/// revoke goes only while the same question still stands.
fn send_there(s: &mut App, serial: u64, machine: String, grant: Grant, tx: &mut Tx) {
    let press = s.press_kind(&dialog::permission_review::revoke_key(serial, 0), tx);
    let operation = revoke_operation(&machine, &grant);
    let link = revoke_link(&s.data, &machine, &grant);
    let current =
        move |s: &App, owner: WindowId| current(s, owner, serial).then(|| operation.clone());
    let arrival = {
        let (machine, grant) = (machine.clone(), grant.clone());
        move |data: &crate::source::Data, _: &alfonso_core::model::Model| {
            link.is_some() && revoke_link(data, &machine, &grant) == link
        }
    };
    let title = top(s, s.windows.id_of(tx.window_key()), serial)
        .map(|opened| opened.title.trim_end_matches('?').to_owned())
        .unwrap_or_default();
    screen_reader::perform(
        s,
        tx,
        "permission-revoke",
        format!("{title}: {}", rules::subject_text(&grant)),
        press,
        screen_reader::Target::new(current, arrival),
        move |s, tx| {
            if s.revoke_paired_permission(&machine, &grant) {
                tx.instant();
                dialog::close(s, tx);
            }
        },
    );
}
