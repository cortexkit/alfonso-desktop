//! The same program reads Mail and Messages, but access to one folder need
//! not cover the other. Only the reader can tell us whether it now works.

use alfonso_core::panes::persona_config::abilities::ChoicesRead;
use alfonso_core::panes::settings::computer_permissions::{
    CHECK_AGAIN, Feature, NOT_OFFERED, OPEN_SETTINGS,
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

/// How strongly "Check again" shows while it checks, as a button that is off.
const CHECKING: f32 = 0.55;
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

    /// Whether the reader's last answer still sends the person to System
    /// Settings. While it checks again, that answer stands.
    pub(crate) fn needs_settings(&self, s: &App, window: WindowId) -> bool {
        self.shown(s, window)
            && opened(s, window)
                .and_then(|page| s.data.configurations.of(page.agent.as_deref()?))
                .is_some_and(|read| needs_setup(read, self.reader))
    }
}

fn needs_setup(read: &source::Followed, reader: Reader) -> bool {
    matches!(
        read.choices.get(reader.ability()),
        Some(ChoicesRead::Refused(Refusal::SetupNeeded))
    )
}

fn retry(s: &mut App, window: WindowId, reader: Reader) {
    if let Some(page) = opened(s, window)
        && waiting(s, page, reader)
        && let Some(agent) = page.agent.clone()
    {
        source::check_choices(&mut s.data, &agent, reader.ability());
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
    let read = s.data.configurations.of(page.agent.as_deref()?)?;
    let setup = needs_setup(read, reader);
    let checking = source::choices_checking(read, id);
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
    // The first answer about macOS's permissions takes some seconds. The
    // buttons stand there meanwhile, so that the rows below don't move when
    // it comes.
    let line = match held.rows() {
        None if s.data.permission_setup_reads.on_macos() => None,
        rows => Some(
            rows.and_then(Result::ok)?
                .into_iter()
                .find(|row| row.feature == Feature::MailAndMessages)?
                .lines
                .into_iter()
                .find(matches_reader)?,
        ),
    };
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
    let problem = match &line {
        Some(line) if setup => {
            let failed = |row| held.press_failed(row);
            if line.program.as_ref().is_some_and(failed) {
                Some(NOT_OFFERED)
            } else if line.press.is_none() {
                line.note.as_deref()
            } else {
                None
            }
        }
        _ => None,
    };
    // The row sends the person to System Settings for as long as the reader
    // refuses, whatever the last check of the permission itself said.
    let button = |enabled| command(OPEN_SETTINGS, "full-disk-access", enabled);
    let open = match line.as_ref().map(|line| line.program.clone()) {
        _ if !setup => None,
        None => Some(button(false)),
        Some(None) => None,
        Some(Some(_)) if held.press_waits() => Some(button(false)),
        Some(Some(file)) => {
            let target = target.clone();
            let open = move |s: &mut App, tx: &mut Tx| {
                permission_setup::for_ability(s, file.clone(), target.clone(), tx);
            };
            Some(crate::ui::pressable(button(true), open))
        }
    };
    // While it checks, the button stays where it is, dimmed and with the
    // keyboard. Had it gone, the rows below would move up under the pointer.
    let again = command(CHECK_AGAIN, "read-again", true);
    let again = if checking {
        again.opacity(CHECKING).cursor(rune::Cursor::Default)
    } else {
        again
    };
    let again = crate::ui::pressable(
        again.aria_disabled(checking),
        move |s: &mut App, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            if !checking && target.shown(s, window) {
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
            // Under the buttons, so that they stay where they were pressed.
            .child(actions)
            .children(
                problem.map(|why| {
                    super::ability_draw::refusal(s, ability_key(id, "setup-error"), why)
                }),
            ),
    )
}
