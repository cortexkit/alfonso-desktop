//! Reviews an ordinary permission before removing a block or showing its provider's note.

use rune::Tx;

use crate::dialog::one_holder::{By, Held};
use crate::dialog::{self, Dialog};
use crate::source::permission_reads::paired::revoke_review_link;

use super::{App, Component, Grant, PairedList, Pressed, WindowId, rules, send_revoke};

#[derive(Clone)]
enum Target {
    Local {
        pressed: Pressed,
        link: u64,
    },
    Paired {
        list: PairedList,
        grant: Grant,
        link: (String, u64),
    },
}

pub struct Opened {
    serial: u64,
    pane: u64,
    view: String,
    paragraphs: Vec<String>,
    denial: bool,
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
    pub(crate) fn denial(&self) -> bool {
        self.denial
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
                module: pressed.grant.module.clone(),
                id: pressed.grant.id.clone(),
            }),
            Target::Paired { .. } => None,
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
                Target::Paired { list, grant, link } => {
                    list.interest.window == owner
                        && revoke_review_link(&s.data, &list.machine, grant, list.interest).as_ref()
                            == Some(link)
                }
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

pub(super) fn open_paired(s: &mut App, list: &PairedList, grant: &Grant, tx: &mut Tx) {
    let Some(link) = revoke_review_link(&s.data, &list.machine, grant, list.interest) else {
        return;
    };
    open(
        s,
        list.pane,
        Target::Paired {
            list: list.clone(),
            grant: grant.clone(),
            link,
        },
        tx,
    );
}

fn open(s: &mut App, pane: u64, target: Target, tx: &mut Tx) {
    let owner = s.windows.id_of(tx.window_key());
    let state = s.windows.get(owner);
    if tx.key_repeat() || state.dialog.is_some() || state.menu.is_some() {
        return;
    }
    let grant = match &target {
        Target::Local { pressed, .. } => &pressed.grant,
        Target::Paired { grant, .. } => grant,
    };
    let denial = rules::installed_module_denial(grant);
    if !denial && grant.removal_note.is_none() {
        return;
    }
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
    let opened = Opened {
        serial: dialog::permission_review::next_opening(),
        pane,
        view: s.view_of(owner).id.clone(),
        paragraphs,
        denial,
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
        Target::Paired { list, grant, .. } => {
            if s.revoke_paired_email(&list.machine, &grant, tx) {
                dialog::close(s, tx);
            }
        }
    }
}
