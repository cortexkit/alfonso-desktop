//! Rules for introducing two of this computer's paired computers.

use crate::computer_labels::Called;
use crate::gate::Operation;
use crate::phrases::and_list;
use crate::wire::Op;
use crate::wire::computers::introductions::{
    Failure, LinkReason, LinkState, MissingLink, Pair, WaitingFor,
};
use crate::wire::computers::{Computers, Device, Inventory};
use crate::wire::pairing::{AlsoPair, Session, Step};
use crate::wire::remote_pairing::{RemotePairing, Write};

use super::actions::{AccessChange, AccessHold};
use super::{Control, Switch, SwitchTone};

/// Whether this computer's Connected Devices can introduce two computers. The
/// daemon connection whose module catalog says so is held for it
/// (`Computers::introduction_epoch`); without one the page says nothing of
/// introductions and offers no press.
pub fn served(catalog: &subc_client_rs::CatalogList) -> bool {
    crate::panes::projects::removal::served::serves(catalog, Op::CallosumIntroduce)
}

/// Whether the page says anything of introductions: it does while a
/// connection is held for them.
pub(super) fn enabled(held: &Computers) -> bool {
    held.introduction_epoch.is_some()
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

fn called(held: &Computers, id: &str) -> Option<String> {
    held.names().label(id).map(str::to_owned)
}

/// Stands for the name of a computer that gave none.
const UNNAMED: &str = "an unnamed computer";

/// `words` with a capital letter where a computer without a name begins them.
fn sentence(words: String) -> String {
    match words.strip_prefix(UNNAMED) {
        Some(rest) => format!("An{}{rest}", &UNNAMED[2..]),
        None => words,
    }
}

fn pair_names(held: &Computers, pair: &Pair) -> Option<(String, String)> {
    let inventory = held.inventory.as_ref()?;
    let left = called(held, &paired(inventory, &pair.left)?.fingerprint);
    let right = called(held, &paired(inventory, &pair.right)?.fingerprint);
    Some(match (left, right) {
        (None, None) => {
            let with_id = |id: &str| format!("{UNNAMED} \u{b7} {}", held.names().start_of(id));
            (with_id(&pair.left), with_id(&pair.right))
        }
        (left, right) => (
            left.unwrap_or_else(|| UNNAMED.into()),
            right.unwrap_or_else(|| UNNAMED.into()),
        ),
    })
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
        left,
        right,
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
            "The answer didn’t come back. Check the list before trying again.".into()
        }
        Failure::BadRequest | Failure::Refused => {
            sentence(format!("{left} and {right} couldn’t be paired."))
        }
    }
}

pub const PAIR_THEM: &str = "Pair them";
/// The words on that button while its request is on its way.
pub const PAIRING: &str = "Pairing…";
pub const VERIFY: &str = "Verify it’s you";
pub const SHOW: &str = "Show";
/// What a screen reader calls the lines about pairs.
pub const LINES: &str = "Computers that aren’t paired with each other";
/// The pane key that presses the button Show, and once the lines are shown,
/// the first line's button.
pub const KEY: &str = "h";

/// The button at the end of a line whose two computers can be paired.
#[derive(Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    /// What a screen reader says, so that one line's button can be told from
    /// the next one's.
    pub spoken: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub pair: Pair,
    pub words: String,
    /// What to do where nobody is asked at all: a server without a screen
    /// whose phones and apps all came through this computer may not have
    /// them answer about another one.
    pub way_out: Option<String>,
    /// It stays while a request is on its way, but takes a press only where
    /// `review` is there.
    pub button: Option<Button>,
    pub review: Option<Review>,
    /// Why the last press on this line didn't go through.
    pub failure: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rows {
    Listed(Vec<Row>),
    Folded(String),
}

pub fn rows(held: &Computers, expanded: bool) -> Rows {
    let links = held
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.missing_links.as_deref())
        .filter(|_| enabled(held))
        .unwrap_or_default();
    let addition_wait = |link: &MissingLink| {
        link.state == LinkState::Waiting && link.waiting_for == Some(WaitingFor::Connection)
    };
    let rows: Vec<_> = links
        .iter()
        .filter_map(|link| {
            let pair = link.pair();
            // The account addition already plans to pair these computers.
            // Its connection wait replaces the ordinary unpaired/refused row.
            if !addition_wait(link)
                && links
                    .iter()
                    .any(|other| addition_wait(other) && other.pair() == pair)
            {
                return None;
            }
            let (left, right) = pair_names(held, &pair)?;
            let alone = links.iter().filter(|other| other.pair() == pair).count() == 1;
            let button = (retryable(link) && alone).then(|| {
                let label = if held.introduction.sending.as_ref() == Some(&pair) {
                    PAIRING
                } else {
                    PAIR_THEM
                };
                Button {
                    label,
                    spoken: format!("{label}: {left} and {right}"),
                }
            });
            Some(Row {
                words: sentence(line(link, &pair, &left, &right)),
                way_out: way_out(held, link, &pair, &left, &right),
                review: review(held, &pair),
                // Once the line says something else, such as that the two are
                // being paired, the old reason no longer holds.
                failure: button.as_ref().and_then(|_| failure(held, &pair)),
                button,
                pair,
            })
        })
        .collect();
    if rows.len() > 3 && !expanded {
        Rows::Folded(format!(
            "{} pairs of your computers aren’t paired with each other.",
            rows.len()
        ))
    } else {
        Rows::Listed(rows)
    }
}

fn line(link: &MissingLink, pair: &Pair, left: &str, right: &str) -> String {
    use LinkReason as Why;

    let generic = || format!("{left} and {right} aren’t paired with each other.");
    let on = match link.on.as_deref() {
        Some(on) if on == pair.left => Some((left, right)),
        Some(on) if on == pair.right => Some((right, left)),
        _ => None,
    };
    match (&link.state, on) {
        (LinkState::NotPaired, _) => format!("{left} isn’t paired with {right}."),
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
                format!("You said no on {on}, so it isn’t paired with {other}.")
            }
            (Some(Why::NoAnswer), Some((on, other))) => {
                format!("{on} asked whether it may pair with {other}, and got no answer.")
            }
            (Some(Why::MachineAlreadyPaired), Some((on, other))) => format!(
                "{on} already has a paired computer with the same identity as {other}. If that’s {other} from before it was set up again, unpair the old one on {on} and try again. If one is a copy of the other, {}",
                super::pairing::COPY_ADVICE
            ),
            (Some(Why::Removed | Why::Changed | Why::Ended | Why::Unknown), _) => {
                format!("{left} and {right} couldn’t be paired.")
            }
            (Some(Why::TooMany), Some((on, _))) => {
                format!("{on} is paired with too many computers.")
            }
            _ => generic(),
        },
        _ => generic(),
    }
}

/// The command keeps what the other computer allowed before.
fn way_out(
    held: &Computers,
    link: &MissingLink,
    pair: &Pair,
    left: &str,
    right: &str,
) -> Option<String> {
    let asked = match link.on.as_deref()? {
        on if on == pair.left => left,
        on if on == pair.right => right,
        _ => return None,
    };
    let here = held.inventory.as_ref()?.fingerprint.as_deref()?;
    (link.state == LinkState::Waiting && link.waiting_for == Some(WaitingFor::Person)).then(|| {
        format!(
            "If {asked} has no screen and nothing asks you, run `ck callosum remote-pair allow {here} --add-classes computer` there."
        )
    })
}

/// Why the last press about `pair` didn't go through.
fn failure(held: &Computers, pair: &Pair) -> Option<String> {
    let (failed, [left, right], failure) = held.introduction.failed.as_ref()?;
    (failed == pair).then(|| failure_words(failure, left, right))
}

/// The computer `id` by the name the page knows, or else by `sent`, the name
/// that came with the message about it.
fn named_or(held: &Computers, id: &str, sent: Option<&str>) -> Option<String> {
    held.names().or_sent(id, sent).map(Called::into_label)
}

pub fn paired_through(held: &Computers, device: &Device) -> Option<String> {
    let by = device
        .introduced_by
        .as_ref()
        .filter(|_| enabled(held) && device.class == "computer")?;
    let name = named_or(held, &by.fingerprint, by.name.as_deref());
    Some(format!(
        "Paired through {}",
        name.as_deref().unwrap_or("another of your computers")
    ))
}

/// For the computer `id`, called `name`, that has left the account: the
/// computers that were paired here through it, which nothing unpairs.
pub fn still_paired(held: &Computers, id: &str, name: &str) -> Option<String> {
    let through = held
        .inventory
        .as_ref()
        .filter(|_| enabled(held))?
        .devices
        .iter()
        .filter(|row| {
            let by = row.introduced_by.as_ref();
            row.class == "computer"
                && row.trust.as_deref() == Some("verified")
                && row.fingerprint != id
                && by.is_some_and(|by| by.fingerprint == id)
        })
        .map(|row| called(held, &row.fingerprint).unwrap_or_else(|| UNNAMED.into()))
        .collect::<Vec<_>>();
    if through.is_empty() {
        return None;
    }
    let gone = named_or(held, id, Some(name));
    Some(format!(
        "Paired here through {}, and still paired: {}.",
        gone.as_deref().unwrap_or(UNNAMED),
        through.join(", ")
    ))
}

fn promised_name(held: &Computers, other: &AlsoPair) -> String {
    named_or(held, &other.fingerprint, other.name.as_deref()).unwrap_or_else(|| UNNAMED.into())
}

/// The other computers that saying "They match" about the code of `session`
/// allows to be paired, too.
pub fn named(session: &Session) -> Option<&[AlsoPair]> {
    session
        .also_pairs
        .as_deref()
        .filter(|pairs| !pairs.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmation {
    pub words: String,
    named: Option<Vec<AlsoPair>>,
}

/// What stands under the code, before the line about adding the app.
pub fn confirmation(held: &Computers, session: &Session) -> Option<Confirmation> {
    if !enabled(held) || !matches!(session.step, Step::Code { .. }) {
        return None;
    }
    let peer = named_or(held, &session.fingerprint, Some(&session.name))
        .unwrap_or_else(|| "The other computer".into());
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
            format!("{peer} is then also paired with {}.", and_list(&names))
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
    let peer = named_or(held, other, Some(&follow.peer_name))
        .unwrap_or_else(|| "The other computer".into());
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
                        waiting.push(name.clone());
                        if let Some(on) = link.on.as_deref().filter(|on| *on == other || *on == id)
                        {
                            let name = if on == other { &peer } else { &name };
                            let line = format!(
                                "{name} isn’t connected. It follows when it’s back, within 30 days."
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
            format!("Pairing {peer} with {}, too…", and_list(&waiting))
        } else if !finished.is_empty() {
            format!("{peer} is paired with {}, too.", and_list(&finished))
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
            .map(|row| called(held, &row.fingerprint).unwrap_or_else(|| UNNAMED.into()))
            .collect();
        if observed.is_empty() {
            return None;
        }
        format!("This computer is paired with {}, too.", and_list(&observed))
    };
    Some(Progress { words, offline })
}

pub fn close_progress(held: &mut Computers, fingerprint: &str) -> bool {
    held.introduced_after_pairing.remove(fingerprint).is_some()
}

const ADD: &str = "Add computers";

/// The box beside the code: the permission that the row's switch gives later,
/// in that switch's words.
pub fn may_add_words(name: &str, here: &str) -> String {
    format!("{name} may also add computers to {here}")
}

/// Whether the person can allow that together with this app, in the one answer
/// to the code of `session`, and whether they `ticked` it. None where the
/// service doesn't say that one answer takes both; the switch in the row then
/// gives it afterwards.
pub fn offered(held: &Computers, session: &Session, ticked: bool) -> Option<bool> {
    (enabled(held) && session.app_may_allow_introductions).then_some(ticked)
}

fn may_add(device: &Device) -> bool {
    device
        .remote_pairing
        .as_ref()
        .is_some_and(|permission| permission.allows_computers())
}

/// Comes after the phone and app switches. A service that doesn't list
/// introductions can't accept the field this switch would change.
pub fn computer_switch(held: &Computers, id: &str, changing: bool, _local: &str) -> Option<Switch> {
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
        note: None,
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
