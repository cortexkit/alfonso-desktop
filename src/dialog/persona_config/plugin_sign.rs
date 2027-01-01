//! Save with plugins switched on for a Fonso this computer holds. Service
//! Connections is asked first whether there is a permission to sign, one that
//! counts on all of the person's computers. Where there is none, everything
//! goes as the press on Save let it through. Where there is, the dialog that
//! confirms permissions opens over the page, and the whole Save waits for it:
//! confirmed, each of those plugins is granted with what was signed for it
//! and the rest goes with them; closed, nothing is sent and the changes wait
//! for Save as before.

use alfonso_core::panes::permissions::everywhere::asked::Asked;
use alfonso_core::panes::persona_config::Tab;
use alfonso_core::panes::persona_config::abilities::AbilityCall;
use alfonso_core::panes::persona_config::plugins::Switch;
use alfonso_core::permission_sign::plugins::{Fonso, Sorted};
use alfonso_core::wire::plugin_access::Refusal;
use rune::Tx;

use super::{
    AbilityChanges, AccessAt, Opened, PluginSwitches, Reply, Stand, answered, grant_batch,
    hold_back, opened, opening_mut, pages, plugin_key_at, showing, source,
};
use crate::dialog::{details, permission_confirm};
use crate::source::agent_dialogs::persona_config::{Answer, HeldSave, SignedSave};
use crate::state::{App, WindowId};

/// How far a Save that may have to be signed is, while it waits. The page
/// takes no changes meanwhile: they would be neither in that Save nor told
/// apart from it.
pub(super) enum Signing {
    /// Service Connections is asked, or what was signed is on its way to
    /// Approvals.
    UnderWay,
    /// The dialog with this number asks the person, and the Save lies here.
    Asking(u64, Box<HeldSave>),
}

/// Whether the page waits for something to be prepared, signed or sent.
pub(super) fn waits(page: &Opened) -> bool {
    page.signing.is_some()
}

/// The Fonso `agent`, as this app knows it.
pub(super) fn fonso(s: &App, agent: &str) -> Fonso {
    let name = s.agent(agent).map(|agent| agent.name.clone());
    Fonso {
        id: agent.to_owned(),
        name: name.filter(|name| !name.trim().is_empty()),
    }
}

/// Starts `save`, which the gate let through, on the page it was pressed on.
pub(super) fn begin(
    s: &mut App,
    here: WindowId,
    save: HeldSave,
    enabled_on_demand: Vec<String>,
    tx: &mut Tx,
) {
    let Some(page) = opening_mut(s, here, &save.opening) else {
        return;
    };
    page.switches.start(&save.plugins.switches);
    page.signing = Some(Signing::UnderWay);
    page.stays_open = false;
    page.permission_switch = None;
    page.changed_since = false;
    page.start_save_feedback(enabled_on_demand);
    details::window::saving(s, here);
    if let Some((save, sorted)) = source::prepare(s, Box::new(save)) {
        prepared(s, here, save, sorted, tx);
    }
    tx.instant();
}

/// Service Connections said what is to be signed for `save`.
pub(super) fn prepared(
    s: &mut App,
    here: WindowId,
    mut save: Box<HeldSave>,
    sorted: Sorted,
    tx: &mut Tx,
) {
    let mut refused = sorted.refused;
    if save.again {
        // What the person confirmed was the permission for all computers. A
        // plugin that can only be turned on here now waits for another Save.
        let here = sorted.here.into_iter();
        refused.extend(here.map(|package| (package, Refusal::GrantChanged)));
    }
    let mut off = Vec::new();
    for (package, refusal) in refused {
        let switches = &mut save.plugins.switches;
        if let Some(at) = switches.iter().position(|one| one.package == package) {
            off.push((switches.remove(at), refusal));
        }
    }
    let opening = save.opening.clone();
    match sorted.prepared {
        None => go(s, here, save, Vec::new(), tx),
        Some(prepared) => {
            let on_top = opened(s, here).is_some_and(|page| page.opening == opening);
            if on_top {
                let asked = Asked::switching(save.fonso.clone(), prepared, save.again);
                let serial = permission_confirm::cover(s, here, &opening, asked, tx);
                if let Some(page) = opening_mut(s, here, &opening) {
                    page.signing = Some(Signing::Asking(serial, save));
                }
            } else if save.again {
                // Another dialog has the person's attention: the row says
                // what happened, and Save asks again.
                let switches = std::mem::take(&mut save.plugins.switches);
                off.extend(switches.into_iter().map(|one| (one, Refusal::GrantChanged)));
                release(s, here, &save);
            } else {
                release(s, here, &save);
            }
        }
    }
    for (switch, refusal) in off {
        let answer = Answer::Plugin(AccessAt::Here, switch, Err(refusal));
        let opening = opening.clone();
        answered(s, here, Reply { opening, answer }, tx);
    }
}

/// Lets go of `save`: nothing of it was sent, and every change waits for Save
/// as the person left it.
fn release(s: &mut App, here: WindowId, save: &HeldSave) {
    if let Some(page) = opening_mut(s, here, &save.opening) {
        page.signing = None;
        page.switches.take_back(&save.plugins.switches);
        page.draft_changed();
        // A window that was to go after the Save stays with the changes.
        details::window::keep_open(s, here);
    }
}

/// Whether the page that opened as `opening` still holds the Save that waits
/// for the dialog numbered `serial`.
pub(in crate::dialog) fn asks(s: &App, here: WindowId, opening: &str, serial: u64) -> bool {
    pages(s, here).any(|page| {
        page.opening == opening
            && matches!(&page.signing, Some(Signing::Asking(number, _)) if *number == serial)
    })
}

/// The Save that waits for the dialog numbered `serial` of the page that
/// opened as `opening`, with what was `signed` in it, to go with the call that
/// publishes.
pub(in crate::dialog) fn take_signed(
    s: &mut App,
    here: WindowId,
    opening: &str,
    serial: u64,
    signed: Vec<(String, String)>,
) -> Option<Box<SignedSave>> {
    let page = opening_mut(s, here, opening)?;
    match page.signing.take() {
        Some(Signing::Asking(number, save)) if number == serial => {
            page.signing = Some(Signing::UnderWay);
            Some(Box::new(SignedSave { save, signed }))
        }
        other => {
            page.signing = other;
            None
        }
    }
}

/// Approvals took what was signed: the Save goes.
pub(in crate::dialog) fn published(s: &mut App, here: WindowId, signed: SignedSave, tx: &mut Tx) {
    go(s, here, signed.save, signed.signed, tx);
}

/// Approvals didn't take what was signed, or nobody knows. With the dialog
/// numbered `asks` still open the Save waits for it again; otherwise nothing
/// of it goes.
pub(in crate::dialog) fn not_published(
    s: &mut App,
    here: WindowId,
    signed: SignedSave,
    asks: Option<u64>,
) {
    let save = signed.save;
    // Where it did arrive, the list says so once it counts here.
    source::read_plugins_again(&mut s.data, &save.fonso.id);
    match (asks, opening_mut(s, here, &save.opening)) {
        (Some(serial), Some(page)) => page.signing = Some(Signing::Asking(serial, save)),
        _ => release(s, here, &save),
    }
}

/// Lets go of each Save whose dialog is gone without having signed anything.
pub(super) fn poll(s: &mut App, here: WindowId) -> bool {
    let left: Vec<String> = pages(s, here)
        .filter(|page| {
            matches!(&page.signing, Some(Signing::Asking(serial, _))
                if !permission_confirm::stands(s, here, *serial))
        })
        .map(|page| page.opening.clone())
        .collect();
    for opening in &left {
        let held = opening_mut(s, here, opening).and_then(|page| page.signing.take());
        if let Some(Signing::Asking(_, save)) = held {
            release(s, here, &save);
        }
    }
    !left.is_empty()
}

/// Sends `save`, each plugin named in `signed` with the permission the person
/// signed for it, and marks on the page what went. A page that is gone gets no
/// marks, and its Save goes all the same: the person closed it on their way.
fn go(
    s: &mut App,
    here: WindowId,
    save: Box<HeldSave>,
    signed: Vec<(String, String)>,
    tx: &mut Tx,
) {
    let HeldSave {
        opening,
        fonso,
        stamp,
        configure,
        plugins,
        abilities,
        grant,
        withheld,
        again: _,
    } = *save;
    let agent = fonso.id;
    let (mut mine, mut rest) = (Vec::new(), Vec::new());
    for switch in plugins.switches {
        match signed
            .iter()
            .find(|(package, _)| *package == switch.package)
        {
            Some((_, container)) => mine.push(switch.signed_with(container.clone())),
            None => rest.push(switch),
        }
    }
    let confirmed = !mine.is_empty();
    if confirmed {
        source::grant_signed(s, &agent, mine, &opening);
    }
    let ability_changes: Vec<_> = abilities
        .calls
        .iter()
        .flat_map(AbilityCall::changes)
        .cloned()
        .collect();
    let empty = configure.is_none() && rest.is_empty() && ability_changes.is_empty();
    // While the person read the dialog, what the Fonso is made of may have
    // been read afresh. A change to that goes only over the read it was made
    // on, as at the press; plugins and abilities go by their own lists.
    let stamp = match configure {
        None if confirmed => source::current(s, &agent),
        _ => stamp,
    };
    let sent = !empty
        && stamp.is_some_and(|stamp| {
            source::save(
                s,
                here,
                &agent,
                (
                    stamp,
                    configure.as_ref().map(|(_, request)| request.clone()),
                ),
                PluginSwitches {
                    at: plugins.at,
                    switches: rest.clone(),
                },
                abilities,
                opening.clone(),
            )
        });
    if let Some(page) = opening_mut(s, here, &opening) {
        page.signing = None;
        if sent {
            if let Some((batch, request)) = configure {
                page.save.start_batch(batch, request);
            }
            page.abilities.start(&ability_changes);
            page.grant = grant.map(grant_batch::Progress::Sending);
        } else if !empty {
            // Something changed since the press. What didn't go waits for
            // Save, so the page stays.
            page.switches.take_back(&rest);
            page.draft_changed();
            page.stays_open = true;
        }
        hold_back(page, &withheld);
        if !page.sending() {
            details::window::keep_open(s, here);
        }
    }
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    tx.instant();
}

/// Service Connections said that what was signed for `switch` doesn't count
/// here any more. The plugin stays off, and once every other switch of the
/// Save has answered, all such plugins are prepared again together. False when
/// there is no page to ask on, or nothing was signed for it.
pub(super) fn changed(page: &mut Opened, switch: &Switch) -> bool {
    if switch.signed.is_none() || page.signing.is_some() {
        return false;
    }
    page.outdated.push(Switch {
        signed: None,
        ..switch.clone()
    });
    true
}

/// Has the plugins that [`changed`] named prepared again, once nothing else is
/// on its way for them to wait for.
pub(super) fn ask_again(s: &mut App, here: WindowId, opening: &str, tx: &mut Tx) {
    let Some(page) = opening_mut(s, here, opening) else {
        return;
    };
    let ready = !page.outdated.is_empty()
        && page.signing.is_none()
        && page.switches.wait_only_for(&page.outdated);
    let Some(agent) = page.agent.clone().filter(|_| ready) else {
        return;
    };
    let switches = std::mem::take(&mut page.outdated);
    page.signing = Some(Signing::UnderWay);
    let save = HeldSave {
        opening: opening.to_owned(),
        fonso: fonso(s, &agent),
        stamp: None,
        configure: None,
        plugins: PluginSwitches {
            at: AccessAt::Here,
            switches,
        },
        abilities: AbilityChanges {
            at: AccessAt::Here,
            list: None,
            grant_items: None,
            choices: Default::default(),
            calls: Vec::new(),
        },
        grant: None,
        withheld: Vec::new(),
        again: true,
    };
    if let Some((save, sorted)) = source::prepare(s, Box::new(save)) {
        prepared(s, here, save, sorted, tx);
    }
    tx.instant();
}

/// The part of a plugin's row that sends what was signed for it once more.
pub(super) const AGAIN: &str = "again";

const RETRY_WAKE: rune::WakeKey = rune::WakeKey::new(0x5045_5253_504c_5547);

pub(super) struct RetryFace {
    pub(super) row: alfonso_core::panes::persona_config::plugins::PluginRow,
    pub(super) at: AccessAt,
    pub(super) wait: crate::ui::action::Waiting,
}

pub(super) fn poll_retry_face(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    let Some(page) = opened(s, here) else {
        tx.cancel_wake(RETRY_WAKE);
        return false;
    };
    let Some(face) = &page.plugin_retry_face else {
        return false;
    };
    let now = crate::gate::now(s);
    let waiting =
        page.shows(Tab::Abilities) && page.switches_at == face.at && page.switches.sending();
    let next = if waiting {
        face.wait.advance(now)
    } else {
        crate::ui::action::Waiting::Ready
    };
    next.wake(now, RETRY_WAKE, tx);
    if next == face.wait {
        return false;
    }
    let page = super::opened_mut(s, here).unwrap();
    if next.busy() {
        page.plugin_retry_face.as_mut().unwrap().wait = next;
    } else {
        page.plugin_retry_face = None;
    }
    true
}

/// Try again on the row of the plugin `package`, drawn from the list read at
/// `drawn`: sends the permission the person already signed as it is, without
/// another check.
pub(super) fn try_again(s: &mut App, package: &str, drawn: &AccessAt, tx: &mut Tx) {
    if !showing(s, Tab::Abilities, tx) {
        return;
    }
    let key = plugin_key_at(drawn, package, AGAIN);
    let press = s.press_kind(&key, tx);
    let here = s.windows.id_of(tx.window_key());
    let kept = opened(s, here).and_then(|page| {
        let agent = page.agent.clone()?;
        let now = source::plugins_at(&s.data, &agent)?;
        let ours = now == AccessAt::Here && now == *drawn && now == page.switches_at;
        let switch = page.switches.kept(package)?;
        (ours && !page.sending() && !waits(page))
            .then(|| (agent, page.opening.clone(), switch.clone()))
    });
    let Some((agent, opening, switch)) = kept else {
        return;
    };
    let operation = switch.request(&agent).operation();
    if !s.allows_press(here, &key, &operation, press) {
        return;
    }
    let now = crate::gate::now(s);
    let face = opened(s, here).and_then(|page| {
        super::one_list::retry_face(s, page, package, drawn).map(|row| RetryFace {
            row,
            at: drawn.clone(),
            wait: crate::ui::action::Waiting::start(now),
        })
    });
    if let Some(page) = opening_mut(s, here, &opening) {
        page.switches.start(std::slice::from_ref(&switch));
        if let Some(face) = &face {
            face.wait.wake(now, RETRY_WAKE, tx);
        }
        page.plugin_retry_face = face;
        // It says nothing of the page's other changes, which may still wait.
        page.stays_open = true;
        if let Stand::Details { saved, .. } = &mut page.stand {
            *saved = false;
        }
    }
    source::grant_signed(s, &agent, vec![switch], &opening);
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    tx.instant();
}
