//! Rules for introducing two of this computer's paired computers.

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::computers::introductions::{
    Failure, LinkReason, LinkState, MissingLink, Pair, WaitingFor,
};
use crate::wire::computers::{Computers, Device, Inventory};
use crate::wire::pairing::{AlsoPair, Session, Step};
use crate::wire::remote_pairing::{RemotePairing, Write};

use super::actions::{AccessChange, AccessHold};
use super::{Control, Switch, SwitchTone};

/// Keep introductions off until the Computers page and pairing strip can show
/// what was promised, what is waiting, and what the person is about to approve.
pub const fn offered() -> bool {
    cfg!(any(test, feature = "test-support"))
}

pub fn served(catalog: &subc_client_rs::CatalogList) -> bool {
    crate::panes::projects::removal::served::serves(catalog, Op::CallosumIntroduce)
}

fn enabled(held: &Computers) -> bool {
    offered() && held.introduction_epoch.is_some()
}

/// The pair and state whose names and line stood beside Pair them at draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pair: Pair,
    status: MissingLink,
    left: String,
    right: String,
    epoch: u64,
}

impl Review {
    pub fn operation(&self) -> Operation {
        Operation {
            kind: Op::CallosumIntroduce.name(),
            target: format!("{}/{}", self.pair.left, self.pair.right),
            choice: serde_json::json!([self.left, self.right]).to_string(),
        }
    }

    pub fn names(&self) -> [String; 2] {
        [self.left.clone(), self.right.clone()]
    }
}

fn retryable(link: &MissingLink) -> bool {
    match link.state {
        LinkState::NotPaired => true,
        LinkState::Refused => link.reason != Some(LinkReason::TooMany),
        _ => false,
    }
}

fn paired<'a>(inventory: &'a Inventory, id: &str) -> Option<&'a Device> {
    inventory.devices.iter().find(|row| {
        row.fingerprint == id && row.class == "computer" && row.trust.as_deref() == Some("verified")
    })
}

fn usable_name<'a>(name: Option<&'a str>, id: &str) -> Option<&'a str> {
    let name = name?.trim();
    (!name.is_empty() && name != id && !name.chars().any(char::is_control)).then_some(name)
}

pub(super) fn name<'a>(held: &'a Computers, device: &'a Device) -> Option<&'a str> {
    let id = device.fingerprint.as_str();
    let candidate = held
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .and_then(|list| list.devices.iter().find(|row| row.fingerprint == id));
    usable_name(candidate.map(|row| row.name.as_str()), id)
        .or_else(|| usable_name(device.name.as_deref(), id))
}

fn pair_names<'a>(held: &'a Computers, pair: &Pair) -> Option<(&'a str, &'a str)> {
    let inventory = held.inventory.as_ref()?;
    Some((
        name(held, paired(inventory, &pair.left)?).unwrap_or("an unnamed computer"),
        name(held, paired(inventory, &pair.right)?).unwrap_or("an unnamed computer"),
    ))
}

pub fn review(held: &Computers, pair: &Pair) -> Option<Review> {
    if !enabled(held) || held.introduction.sending.is_some() {
        return None;
    }
    let links = held.inventory.as_ref()?.missing_links.as_ref()?;
    let mut matching = links.iter().filter(|link| link.pair() == *pair);
    let mut status = matching.next()?.clone();
    if matching.next().is_some() || !retryable(&status) {
        return None;
    }
    let (left, right) = pair_names(held, pair)?;
    status.left.clone_from(&pair.left);
    status.right.clone_from(&pair.right);
    Some(Review {
        pair: pair.clone(),
        status,
        left: left.into(),
        right: right.into(),
        epoch: held.introduction_epoch?,
    })
}

/// Recheck the drawn line and the two names before using a real press on them.
pub fn press(held: &Computers, shown: &Review) -> Option<Pair> {
    (review(held, &shown.pair).as_ref() == Some(shown)).then(|| shown.pair.clone())
}

pub fn failure_words(failure: &Failure, left: &str, right: &str) -> String {
    match failure {
        Failure::Confirmation(words) => words.clone(),
        Failure::Declined => "You declined, so nothing changed.".into(),
        Failure::NotPaired => "One of the two is no longer paired with this computer.".into(),
        Failure::NotSent => "There is no link to this computer. Nothing changed.".into(),
        Failure::Unanswered => {
            "The answer didn't come back. Check the list before trying again.".into()
        }
        Failure::BadRequest | Failure::Refused => format!("{left} and {right} couldn't be paired."),
    }
}

pub const PAIR_THEM: &str = "Pair them";
pub const VERIFY: &str = "Verify it's you";
pub const SHOW: &str = "Show";

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub words: String,
    pub review: Option<Review>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rows {
    Listed(Vec<Row>),
    Folded(String),
}

pub fn rows(held: &Computers, expanded: bool) -> Rows {
    let rows: Vec<_> = held
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.missing_links.as_deref())
        .filter(|_| enabled(held))
        .into_iter()
        .flatten()
        .filter_map(|link| {
            let pair = link.pair();
            let (left, right) = pair_names(held, &pair)?;
            Some(Row {
                words: line(link, &pair, left, right),
                review: review(held, &pair),
            })
        })
        .collect();
    if rows.len() > 3 && !expanded {
        Rows::Folded(format!(
            "{} pairs of your computers aren't paired with each other.",
            rows.len()
        ))
    } else {
        Rows::Listed(rows)
    }
}

fn line(link: &MissingLink, pair: &Pair, left: &str, right: &str) -> String {
    use LinkReason as Why;

    let generic = || format!("{left} and {right} aren't paired with each other.");
    let on = match link.on.as_deref() {
        Some(on) if on == pair.left => Some((left, right)),
        Some(on) if on == pair.right => Some((right, left)),
        _ => None,
    };
    match (&link.state, on) {
        (LinkState::NotPaired, _) => format!("{left} isn't paired with {right}."),
        (LinkState::Waiting, Some((on, other))) => match &link.waiting_for {
            Some(WaitingFor::Connection) => {
                format!("{left} and {right} are paired as soon as {on} is connected.")
            }
            Some(WaitingFor::Person) => format!(
                "{on} asks you whether it may pair with {other}. Answer it on your phone or in Alfonso."
            ),
            Some(WaitingFor::Account) => format!("{left} and {right} are being paired…"),
            Some(WaitingFor::Update) => format!("Update {on} to pair it with {other}."),
            _ => generic(),
        },
        (LinkState::Refused, on) => match (&link.reason, on) {
            (Some(Why::Declined), Some((on, other))) => {
                format!("You said no on {on}, so it isn't paired with {other}.")
            }
            (Some(Why::NoAnswer), Some((on, other))) => {
                format!("{on} asked whether it may pair with {other}, and got no answer.")
            }
            (Some(Why::MachineAlreadyPaired), Some((on, other))) => format!(
                "{on} already has a paired computer with the same identity as {other}. If that's {other} from before it was set up again, unpair the old one on {on} and try again. If one is a copy of the other, {}",
                super::pairing::COPY_ADVICE
            ),
            (Some(Why::Removed | Why::Changed | Why::Ended | Why::Unknown), _) => {
                format!("{left} and {right} couldn't be paired.")
            }
            (Some(Why::TooMany), Some((on, _))) => {
                format!("{on} is paired with too many computers.")
            }
            _ => generic(),
        },
        _ => generic(),
    }
}

pub fn last_failure(held: &Computers) -> Option<String> {
    let (_, [left, right], failure) = held
        .introduction
        .failed
        .as_ref()
        .filter(|_| enabled(held))?;
    Some(failure_words(failure, left, right))
}

fn named_id<'a>(held: &'a Computers, id: &str) -> Option<&'a str> {
    if let Some(candidate) = held
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .and_then(|list| list.devices.iter().find(|row| row.fingerprint == id))
        .and_then(|row| usable_name(Some(&row.name), id))
    {
        return Some(candidate);
    }
    let device = held
        .inventory
        .as_ref()?
        .devices
        .iter()
        .find(|row| row.fingerprint == id && row.class == "computer")?;
    usable_name(device.name.as_deref(), id)
}

pub fn paired_through(held: &Computers, device: &Device) -> Option<String> {
    let by = device
        .introduced_by
        .as_ref()
        .filter(|_| enabled(held) && device.class == "computer")?;
    let name = named_id(held, &by.fingerprint)
        .or_else(|| usable_name(by.name.as_deref(), &by.fingerprint));
    Some(format!(
        "Paired through {}",
        name.unwrap_or("another of your computers")
    ))
}

fn list(names: &[&str]) -> String {
    match names.split_last() {
        Some((last, [])) => (*last).into(),
        Some((last, first)) => format!("{} and {last}", first.join(", ")),
        None => String::new(),
    }
}

fn promised_name<'a>(held: &'a Computers, other: &'a AlsoPair) -> &'a str {
    named_id(held, &other.fingerprint)
        .or_else(|| usable_name(other.name.as_deref(), &other.fingerprint))
        .unwrap_or("an unnamed computer")
}

pub fn named(session: &Session) -> Option<&[AlsoPair]> {
    offered()
        .then_some(session.also_pairs.as_deref())
        .flatten()
        .filter(|pairs| !pairs.is_empty())
}

#[derive(Debug, PartialEq, Eq)]
pub struct Confirmation {
    pub words: String,
    named: Option<Vec<AlsoPair>>,
}

/// What stands under the code, before the line about adding the app.
pub fn confirmation(held: &Computers, session: &Session) -> Option<Confirmation> {
    if !enabled(held) || !matches!(session.step, Step::Code { .. }) {
        return None;
    }
    let peer = named_id(held, &session.fingerprint)
        .or_else(|| usable_name(Some(&session.name), &session.fingerprint))
        .unwrap_or("The other computer");
    if let Some(promised) = named(session) {
        let names = promised
            .iter()
            .map(|other| promised_name(held, other))
            .collect::<Vec<_>>();
        let words = if names.len() > 3 {
            format!(
                "{peer} is then also paired with {}, {} and {} more.",
                names[0],
                names[1],
                names.len() - 2
            )
        } else {
            format!("{peer} is then also paired with {}.", list(&names))
        };
        return Some(Confirmation {
            words,
            named: Some(promised.to_vec()),
        });
    }
    let candidates = held.read.as_ref()?.as_ref().ok()?;
    let here = held
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.fingerprint.as_deref());
    candidates
        .devices
        .iter()
        .any(|row| {
            row.fingerprint != session.fingerprint
                && Some(row.fingerprint.as_str()) != here
                && row.state == "available"
        })
        .then(|| Confirmation {
            words: format!("{peer} may then pair this computer with your other computers, too."),
            named: None,
        })
}

/// A separate line for each computer whose connection is needed, so it isn't
/// lost in the sentence that names the computers being paired.
#[derive(Debug, PartialEq, Eq)]
pub struct Progress {
    pub words: String,
    pub offline: Vec<String>,
}

pub fn after_pairing(held: &Computers, other: &str) -> Option<Progress> {
    if !enabled(held) {
        return None;
    }
    let follow = held.introduced_after_pairing.get(other)?;
    let inventory = held.inventory.as_ref();
    let peer = named_id(held, other)
        .or_else(|| usable_name(Some(&follow.peer_name), other))
        .unwrap_or("The other computer");
    let mut offline = Vec::new();
    let words = if !follow.promised.is_empty() {
        let fresh = inventory.filter(|inventory| {
            follow.inventory_fresh
                && !inventory.introduction_rows_incomplete
                && paired(inventory, other).is_some()
        });
        let (mut waiting, mut finished) = (Vec::new(), Vec::new());
        for expected in &follow.promised {
            let id = expected.fingerprint.as_str();
            let name = promised_name(held, expected);
            let Some(inventory) = fresh else {
                waiting.push(name);
                continue;
            };
            if paired(inventory, id).is_none() {
                continue;
            }
            let pair = Pair::new(other, id);
            let link = inventory
                .missing_links
                .iter()
                .flatten()
                .find(|link| link.pair() == pair);
            match link {
                None => finished.push(name),
                Some(link) if link.state == LinkState::Waiting => match link.waiting_for {
                    Some(WaitingFor::Connection) => {
                        waiting.push(name);
                        if let Some(on) = link.on.as_deref().filter(|on| *on == other || *on == id)
                        {
                            let name = if on == other { peer } else { name };
                            let line = format!(
                                "{name} isn't connected. It follows when it's back, within 30 days."
                            );
                            if !offline.contains(&line) {
                                offline.push(line);
                            }
                        }
                    }
                    Some(WaitingFor::Person | WaitingFor::Account | WaitingFor::Update) => {
                        waiting.push(name)
                    }
                    _ => {}
                },
                Some(_) => {}
            }
        }
        if !waiting.is_empty() {
            format!("Pairing {peer} with {}, too…", list(&waiting))
        } else if !finished.is_empty() {
            format!("{peer} is paired with {}, too.", list(&finished))
        } else {
            return None;
        }
    } else {
        let observed: Vec<_> = inventory?
            .devices
            .iter()
            .filter(|row| {
                row.class == "computer"
                    && row.trust.as_deref() == Some("verified")
                    && row.fingerprint != other
                    && row
                        .introduced_by
                        .as_ref()
                        .is_some_and(|by| by.fingerprint == other)
            })
            .map(|row| name(held, row).unwrap_or("an unnamed computer"))
            .collect();
        if observed.is_empty() {
            return None;
        }
        format!("This computer is paired with {}, too.", list(&observed))
    };
    Some(Progress { words, offline })
}

pub fn close_progress(held: &mut Computers, fingerprint: &str) -> bool {
    held.introduced_after_pairing.remove(fingerprint).is_some()
}

const ADD: &str = "Add computers";

fn may_add(device: &Device) -> bool {
    device
        .remote_pairing
        .as_ref()
        .is_some_and(|permission| permission.allows_computers())
}

/// Comes after the phone and app switches. A service that doesn't list
/// introductions can't accept the field this switch would change.
pub fn computer_switch(held: &Computers, id: &str, first: usize, changing: bool) -> Option<Switch> {
    let device = paired(held.inventory.as_ref()?, id).filter(|_| enabled(held))?;
    let on = may_add(device);
    let (action, control) = if changing {
        ("Changing…", Control::Plain)
    } else if on {
        ("Turn off", Control::Plain)
    } else {
        ("Hold to turn on", Control::Hold)
    };
    Some(Switch {
        label: ADD.into(),
        status: if on { "On" } else { "Off" },
        tone: if on { SwitchTone::On } else { SwitchTone::Off },
        action,
        control,
        key: super::switch_key(first),
    })
}

pub fn computer_permission_change(
    held: &Computers,
    state: &RemotePairing,
    id: &str,
) -> Option<AccessChange> {
    let op = Op::CallosumRemotePairingPermissionSet;
    let device =
        paired(held.inventory.as_ref()?, id).filter(|_| enabled(held) && !state.sending(op))?;
    let on = may_add(device);
    let (phone, app) = super::allowed(Some(device));
    Some(AccessChange {
        operation: Operation {
            kind: op.name(),
            target: format!("{id}/computer"),
            choice: if on { "off" } else { "on" }.into(),
        },
        write: Write::PermissionSet {
            fingerprint: id.into(),
            phone,
            app,
            computer: Some(!on),
        },
        hold: (!on).then(|| AccessHold {
            key: computer_permission_key(id),
            length: super::actions::HOLD,
            what: "let a computer add devices here",
        }),
    })
}

pub fn computer_permission_key(id: &str) -> String {
    format!("permit-{id}-computer")
}

#[cfg(test)]
mod tests;
