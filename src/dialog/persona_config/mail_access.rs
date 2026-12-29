//! The same program reads Mail and Messages, but access to one folder need
//! not cover the other. Only the reader can tell us whether it now works.

use alfonso_core::panes::persona_config::abilities::ChoicesRead;
use alfonso_core::panes::settings::computer_permissions::{
    CHECK_AGAIN, Feature, OPEN_SETTINGS, PRESS_FAILED,
};
use alfonso_core::wire::ability_access::{Reader, Refusal};
use rune::{El, Tx, col, row};
use subc_client_rs::PermissionSetupPermission;

use super::{AccessAt, Opened, Tab, ability_key, ability_place, fresh_abilities, opened, source};
use crate::dialog::BODY_TAB;
use crate::source::permission_setup;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S4, S8};

const READERS: [Reader; 2] = [Reader::Mail, Reader::Messages];

fn waiting(s: &App, page: &Opened, reader: Reader) -> bool {
    if !page.shows(Tab::Abilities) || page.abilities_at != AccessAt::Here {
        return false;
    }
    let Some(place) = ability_place(s, page).filter(|p| p.at == AccessAt::Here && p.changeable)
    else {
        return false;
    };
    let Some(held) = fresh_abilities(s, page, &place) else {
        return false;
    };
    let id = reader.ability();
    held.abilities
        .iter()
        .flatten()
        .any(|a| a.ability == id && page.abilities.reader_setup(a, held.choices.get(id)))
}

pub(crate) fn visible(s: &App, window: WindowId) -> bool {
    opened(s, window).is_some_and(|page| READERS.into_iter().any(|r| waiting(s, page, r)))
}

/// A file lookup is valid only for the reader and the opening of the
/// Abilities page that started it, not a later visit to the same page.
#[derive(Clone)]
pub(crate) struct Target {
    opening: String,
    reader: Reader,
}

impl Target {
    pub(crate) fn shown(&self, s: &App, window: WindowId) -> bool {
        opened(s, window)
            .is_some_and(|page| page.opening == self.opening && waiting(s, page, self.reader))
    }
}

fn retry(s: &mut App, window: WindowId, reader: Reader) {
    if let Some(page) = opened(s, window)
        && waiting(s, page, reader)
        && let Some(agent) = page.agent.clone()
    {
        source::read_choices(&mut s.data, &agent, reader.ability());
        s.wake_for_poll();
    }
}

pub(crate) fn returned(s: &mut App, window: WindowId) {
    for reader in READERS {
        retry(s, window, reader);
    }
}

pub(super) fn buttons(s: &InWindow, page: &Opened, id: &str) -> Option<El> {
    let reader = READERS.into_iter().find(|r| r.ability() == id)?;
    if !waiting(s, page, reader) {
        return None;
    }
    let held = &s.data.permission_setup;
    let setup = matches!(
        s.data
            .configurations
            .of(page.agent.as_deref()?)?
            .choices
            .get(id),
        Some(ChoicesRead::Refused(Refusal::SetupNeeded))
    );
    let matches_reader = |line: &alfonso_core::panes::settings::computer_permissions::Line| {
        use alfonso_core::permission_card::Guide;
        line.permission == PermissionSetupPermission::FullDiskAccess
            && matches!(
                (line.guide, reader),
                (Guide::List, _)
                    | (Guide::MailFolders, Reader::Mail)
                    | (Guide::MessageFolders, Reader::Messages)
            )
    };
    let line = held
        .rows()
        .and_then(Result::ok)?
        .into_iter()
        .find(|row| row.feature == Feature::MailAndMessages)?
        .lines
        .into_iter()
        .find(matches_reader)?;
    let target = Target {
        opening: page.opening.clone(),
        reader,
    };
    let command = |label: &'static str, key: &str, enabled| {
        action::button(&s.palette, label, Weight::Plain, Size::Compact, enabled)
            .key(ability_key(id, key))
            .label(format!("{label}, {}", reader.name()))
            .tab_index(BODY_TAB)
            .press_on_return()
    };
    let problem = if !setup {
        None
    } else if line.failed {
        Some(PRESS_FAILED)
    } else if line.press.is_none() {
        line.note.as_deref()
    } else {
        None
    };
    let open = line.press.filter(|_| setup).map(|file| {
        let target = target.clone();
        let button = command(OPEN_SETTINGS, "full-disk-access", !held.press_waits());
        if held.press_waits() {
            button
        } else {
            crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
                permission_setup::for_ability(s, file.clone(), target.clone(), tx);
            })
        }
    });
    let again = crate::ui::pressable(
        command(CHECK_AGAIN, "read-again", true),
        move |s: &mut App, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            if target.shown(s, window) {
                retry(s, window, reader);
            }
        },
    );
    let actions = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S8)
        .pt(S4)
        .children(open)
        .child(again);
    Some(
        col()
            .w_full()
            .min_w(0.)
            .children(
                problem.map(|why| {
                    super::ability_draw::refusal(s, ability_key(id, "setup-error"), why)
                }),
            )
            .child(actions),
    )
}
