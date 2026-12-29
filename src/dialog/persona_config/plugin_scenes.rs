//! Pictures of the Plugins tab for an Alfonso held on a paired computer,
//! Studio, whose plugins are read from there: Service Connections' pinned
//! list as Studio gives it; one switched on, which Save asks this computer
//! to confirm; one whose switch Studio refused as not installed there; none
//! installed; and long words in every place a name or a title goes.
//! Studio's link is a picture's own (`offers::scene`): its catalog shares
//! every operation and it sends nothing. Nothing is read or sent.

use alfonso_core::panes::persona_config::Tab;
use alfonso_core::wire::bindings::{BindingState, Computer};
use alfonso_core::wire::plugin_access::{Access, Refusal, State};
use rune::Tx;

use super::scenes::{opened, page, plugin_list, show};
use crate::shown::{Shown, ShownBy};
use crate::source::agent_dialogs::persona_config::{AccessAt, plugins_at};
use crate::state::App;

/// The paired computer that holds the Alfonso, as the tab names it.
const STUDIO: &str = "Studio";
const DRIVE: &str = "@cortexkit/plugin-drive";

/// Makes the page's Alfonso, `id`, one held on the paired computer called
/// `name` and read from there, over a picture's link that shares every
/// operation and sends nothing; and gives it `list` as that computer listed
/// it. Returns where its plugins are read.
pub(super) fn held_on(s: &mut App, id: &str, name: &str, list: Vec<Access>) -> Option<AccessAt> {
    let home = s
        .data
        .chat_of(id)
        .unwrap_or_else(|| ("opencode".into(), "ses_elsewhere".into()));
    s.data.scene_away(id, name, true, &home);
    let BindingState::Bound(binding) = ShownBy::peek(&s.data.bindings).binding(id) else {
        return None;
    };
    let Computer::Paired { fingerprint, .. } = &binding.computer else {
        return None;
    };
    let fingerprint = fingerprint.clone();
    let member = s.data.places.by_agent.get(id)?.holder_box.clone()?;
    // A window's first poll hands the account's paired computers to the
    // lookup of links, and a picture's account has none: it runs here,
    // before this computer is paired with Studio, so the picture's first
    // frame can't take Studio away again.
    crate::source::desktop_account::poll(s, &mut Tx::default());
    s.data.links.account.paired = vec![alfonso_fed::PairedComputer {
        fingerprint: fingerprint.clone(),
        box_id: Some(member),
    }];
    crate::source::agent_dialogs::details::offers::scene(&mut s.data, &fingerprint);
    let at = plugins_at(&s.data, id)?;
    let listed = at.clone();
    Shown::apply(&mut s.data.configurations, |held| {
        held.set_plugins_at(id, listed, Ok(list));
        true
    });
    Some(at)
}

/// The page on the Plugins tab of an Alfonso held on the computer called
/// `name`, which lists `list`. Returns where its plugins are read.
fn there(s: &mut App, name: &str, list: Vec<Access>) -> AccessAt {
    let id = page(s, "fresh");
    let at = held_on(s, &id, name, list).expect("the picture's paired computer");
    opened(s).switches_at = at.clone();
    show(s, Tab::Abilities);
    at
}

/// Studio's two plugins, Notion on.
pub(super) fn rest(s: &mut App) {
    there(s, STUDIO, plugin_list("granted"));
}

/// Google Drive switched on in the draft: Save will ask this computer to
/// confirm.
pub(super) fn on(s: &mut App) {
    let list = plugin_list("granted");
    there(s, STUDIO, list.clone());
    opened(s).switches.toggle(&list, DRIVE);
}

/// Google Drive was switched on and saved, and Studio answered that it
/// isn't installed there any more: it stays off, and its row says so.
pub(super) fn refused(s: &mut App) {
    let list = plugin_list("granted");
    there(s, STUDIO, list.clone());
    let switches = &mut opened(s).switches;
    switches.toggle(&list, DRIVE);
    let sent = switches.changes(
        Some(&list),
        alfonso_core::panes::persona_config::plugins::Servers::NONE,
    );
    switches.start(&sent);
    for switch in &sent {
        switches.finish_after(switch, Err(Refusal::NotInstalled), 0);
    }
}

/// No plugin is installed on Studio.
pub(super) fn none(s: &mut App) {
    there(s, STUDIO, plugin_list("empty"));
}

/// A computer and a plugin whose names run on, unbroken: the plugin
/// switched on, so its confirmation line shows, and another refused by
/// that computer, whose line names it.
pub(super) fn long(s: &mut App) {
    let unbroken = |word: &str| word.repeat(3);
    let computer = unbroken("TheComputerInTheBackRoom");
    let long = format!("@example/{}", unbroken("a-plugin-whose-name-runs-on"));
    let mut list = plugin_list("granted");
    list.push(Access {
        package: long.clone(),
        state: State::None,
        shared: false,
        title: None,
        record: None,
    });
    there(s, &computer, list.clone());
    let switches = &mut opened(s).switches;
    switches.toggle(&list, DRIVE);
    let sent = switches.changes(
        Some(&list),
        alfonso_core::panes::persona_config::plugins::Servers::NONE,
    );
    switches.start(&sent);
    for switch in &sent {
        switches.finish_after(switch, Err(Refusal::NotAdmitted), 0);
    }
    switches.toggle(&list, &long);
}
