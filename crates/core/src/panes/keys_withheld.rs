//! What the app says and offers while the Credential Vault keeps groups of
//! keys from AI Model Routing, because a person took the permission away: the
//! sentence, the button that asks the vault to give the permission back, and
//! how far that request is. Every place that shows an empty list of models
//! says it ([`super::empty_models`]), and so does routing's own page.
//!
//! The button never gives anything. It has the vault file one approval card
//! ([`crate::wire::access_request`]), which the person answers there. Which
//! card waits is read from the list of cards, so the button knows it also
//! after a start of the app, and when the card was answered on a phone.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::module_name;
use crate::phrases::and_list;
use crate::sign_ins::words;
use crate::wire::Op;
use crate::wire::access_request::{Answer, Keys, Permission};
use crate::wire::connectors::RefusalCode;
use crate::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};

#[cfg(test)]
mod tests;

pub const ALLOW: &str = "Allow\u{2026}";
/// In place of [`ALLOW`] while the request waits for the person's answer.
pub const OPEN: &str = "Open the request";
/// Under the sentence, without a button, where the vault doesn't know the
/// request at all.
pub const TOO_OLD: &str = concat!("The ", module_name!(CLAUSTRUM), " is too old for this.");
/// The vault says that the request waits, and no list of this computer has it.
pub const NOT_LISTED: &str =
    "The request waits for your answer, but it hasn\u{2019}t arrived here yet.";
const TOO_MANY: &str = "Sixteen requests are already waiting for you. Answer one, then try again.";

/// How long the card of a request may take to arrive after the vault's answer.
/// It opens by itself only within this time.
pub const ARRIVES_WITHIN: Duration = Duration::from_secs(10);
/// Routing notices a new permission by itself within about this time. A list
/// read before then can still be the old one, so it is read once more.
const NOTICED: Duration = Duration::from_secs(2);
/// How long after an answer the button waits for the lists to be read again.
const SETTLES: Duration = Duration::from_secs(3);

/// The part of CortexKit whose lists of models these are.
fn routing() -> &'static str {
    Op::RoutingSettingsPage.module()
}

/// `groups`, by the vault's names, as a person calls them. Groups the app
/// doesn't know are named together, last.
fn in_words(groups: &[String]) -> String {
    const KNOWN: [(&str, &str); 3] = [
        ("llm-provider", "your AI sign-ins and keys"),
        ("llm-gateway", "your company gateway keys"),
        ("media-provider", "your keys for voice and pictures"),
    ];
    let mut said: Vec<&str> = KNOWN
        .iter()
        .filter(|(group, _)| groups.iter().any(|one| one == group))
        .map(|(_, words)| *words)
        .collect();
    let known = |group: &String| KNOWN.iter().any(|(name, _)| name == group);
    if groups.is_empty() || !groups.iter().all(known) {
        said.push("some of your keys");
    }
    and_list(&said)
}

/// The sentence about this computer.
pub fn here(groups: &[String]) -> String {
    format!(
        "{} isn\u{2019}t allowed to see {}, so it can\u{2019}t offer their models.",
        module_name!(STRIATUM),
        in_words(groups)
    )
}

/// The sentence about the paired computer called `computer`, whose vault only
/// a person there can change.
pub fn there(groups: &[String], computer: &str) -> String {
    format!(
        "{} on {computer} isn\u{2019}t allowed to see {}. Allow it there.",
        module_name!(STRIATUM),
        in_words(groups)
    )
}

/// The permission that one press on [`ALLOW`] asks for while `groups` are
/// withheld: one at a time, the first that the app may ask for.
fn asks_for(groups: &[String]) -> Option<Permission> {
    groups
        .iter()
        .find_map(|group| Permission::offered(routing(), group))
}

/// How far the request for one permission is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    /// The vault hasn't answered yet.
    Asked,
    /// The vault filed it, or holds one already, and its card isn't on the
    /// list yet.
    Arriving { until: Instant },
    /// The person answered the card, or the permission stands already.
    Answered { until: Instant },
    /// Nothing waits for the person, for this reason.
    Stopped(Line),
}

/// What stands beside the button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    /// It says that this computer can't ask the person to verify it's them.
    pub cannot_ask: bool,
}

impl Line {
    fn plain(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            cannot_ask: false,
        }
    }

    /// The vault's refusal `code`, in the words the app has for it elsewhere.
    fn refusal(code: &str) -> Self {
        let code = match code {
            "no_approver" => {
                return Self {
                    words: presence_words(PRESENCE_UNAVAILABLE)
                        .unwrap_or_default()
                        .into(),
                    cannot_ask: true,
                };
            }
            "too_many_pending" => return Self::plain(TOO_MANY),
            // Another computer's vault decides about the permissions here.
            "secret_home_elsewhere" | "remote_setup_incomplete" => RefusalCode::ConditionHomeOwned,
            // The vault holds the request and couldn't file its card.
            "card_unavailable" => RefusalCode::StoreError,
            code => serde_json::from_value(Value::from(code)).unwrap_or(RefusalCode::Unknown),
        };
        Self::plain(words::refusal(code, "", None))
    }
}

/// What the button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Allow(Permission),
    /// Opens the card with this id.
    Open(Permission, String),
}

impl Act {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Allow(_) => ALLOW,
            Self::Open(..) => OPEN,
        }
    }
}

/// The button of a notice, and what stands beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub act: Option<Act>,
    /// Whether the button takes a press now. It keeps its place while a
    /// request is on its way and while an answered one is taken in.
    pub live: bool,
    pub line: Option<Line>,
}

/// The requests to give routing its keys back, for the whole app.
#[derive(Default)]
pub struct Requests {
    keys: Keys,
    stages: BTreeMap<Permission, Stage>,
    /// The cards on this computer's list that ask for such a permission.
    cards: BTreeMap<Permission, String>,
    /// The vault on this connection doesn't know the request.
    too_old: bool,
    /// Counts the moments from which on the lists may say something new.
    looks: u64,
    second_look: Option<Instant>,
}

impl Requests {
    /// Goes on with the keys an earlier run of the app kept.
    pub fn keep(&mut self, keys: Keys) {
        self.keys = keys;
    }

    pub fn keys(&self) -> &Keys {
        &self.keys
    }

    /// The button under the sentence about `groups` of this computer.
    /// `served` says whether the vault here takes the request.
    pub fn face(&self, groups: &[String], served: bool) -> Face {
        let Some(permission) = asks_for(groups) else {
            return Face::default();
        };
        if let Some(card) = self.cards.get(&permission) {
            return Face {
                act: Some(Act::Open(permission, card.clone())),
                live: true,
                line: None,
            };
        }
        if self.too_old {
            return Face {
                line: Some(Line::plain(TOO_OLD)),
                ..Face::default()
            };
        }
        if !served {
            return Face::default();
        }
        let (live, line) = match self.stages.get(&permission) {
            None => (true, None),
            Some(Stage::Stopped(line)) => (true, Some(line.clone())),
            Some(Stage::Asked | Stage::Arriving { .. } | Stage::Answered { .. }) => (false, None),
        };
        Face {
            act: Some(Act::Allow(permission)),
            live,
            line,
        }
    }

    /// The press on [`ALLOW`] for `permission` was let through. Gives the key
    /// to ask with; none while an earlier request isn't over.
    pub fn asked(
        &mut self,
        permission: Permission,
        now_ms: i64,
        new_key: impl FnOnce() -> String,
    ) -> Option<String> {
        if self.cards.contains_key(&permission)
            || !matches!(self.stages.get(&permission), None | Some(Stage::Stopped(_)))
        {
            return None;
        }
        self.stages.insert(permission, Stage::Asked);
        Some(self.keys.key_for(permission, now_ms, new_key))
    }

    /// Takes the vault's answer to the request for `permission`.
    pub fn answered(&mut self, permission: Permission, answer: Answer, now: Instant) {
        if !answer.keeps_the_key() {
            self.keys.settled(permission);
        }
        let stage = match answer {
            // The card can be on the list before the vault's answer comes.
            Answer::Filed | Answer::Waits if self.cards.contains_key(&permission) => {
                self.stages.remove(&permission);
                return;
            }
            Answer::Filed | Answer::Waits => Stage::Arriving {
                until: now + ARRIVES_WITHIN,
            },
            Answer::Given => {
                self.look_again(now);
                Stage::Answered {
                    until: now + SETTLES,
                }
            }
            Answer::Refused { code, .. } if code == "unknown_method" => {
                self.too_old = true;
                self.stages.remove(&permission);
                return;
            }
            Answer::Refused { code, .. } => Stage::Stopped(Line::refusal(&code)),
            Answer::Lost(why) | Answer::NotSent(why) => Stage::Stopped(Line::plain(why)),
        };
        self.stages.insert(permission, stage);
    }

    /// Whether the vault's answer, or the card it promised, is still to come.
    pub fn awaits(&self, permission: Permission) -> bool {
        matches!(
            self.stages.get(&permission),
            Some(Stage::Asked | Stage::Arriving { .. })
        )
    }

    /// The card that asks for `permission`, while it waits.
    pub fn card(&self, permission: Permission) -> Option<&str> {
        self.cards.get(&permission).map(String::as_str)
    }

    /// Takes the cards that wait on this computer's list now. Returns whether
    /// that changed what a button shows.
    pub fn cards_are(&mut self, cards: BTreeMap<Permission, String>, now: Instant) -> bool {
        if self.cards == cards {
            return false;
        }
        let before = std::mem::replace(&mut self.cards, cards);
        for permission in self.cards.keys() {
            // Its request has its card, so a later press is another request.
            self.keys.settled(*permission);
            if !matches!(self.stages.get(permission), Some(Stage::Asked)) {
                self.stages.remove(permission);
            }
        }
        for permission in before.into_keys() {
            if !self.cards.contains_key(&permission) {
                // Whatever the answer was: only routing knows what it may see.
                self.look_again(now);
                let until = now + SETTLES;
                self.stages.insert(permission, Stage::Answered { until });
            }
        }
        true
    }

    fn look_again(&mut self, now: Instant) {
        self.looks += 1;
        self.second_look = Some(now + NOTICED);
    }

    /// Changes each time the lists that say that keys are withheld have to be
    /// read again.
    pub fn looks(&self) -> u64 {
        self.looks
    }

    /// Lets the time pass that a stage waits for. Returns whether anything
    /// changed, and how long until something does next.
    pub fn tick(&mut self, now: Instant) -> (bool, Option<Duration>) {
        let mut changed = false;
        if self.second_look.is_some_and(|at| at <= now) {
            self.second_look = None;
            self.looks += 1;
            changed = true;
        }
        self.stages.retain(|_, stage| {
            let over = matches!(stage, Stage::Answered { until } if *until <= now);
            changed |= over;
            !over
        });
        for stage in self.stages.values_mut() {
            if matches!(stage, Stage::Arriving { until } if *until <= now) {
                *stage = Stage::Stopped(Line::plain(NOT_LISTED));
                changed = true;
            }
        }
        let next = self
            .stages
            .values()
            .filter_map(|stage| match stage {
                Stage::Arriving { until } | Stage::Answered { until } => Some(*until),
                Stage::Asked | Stage::Stopped(_) => None,
            })
            .chain(self.second_look)
            .min();
        (changed, next.map(|at| at.saturating_duration_since(now)))
    }

    /// Another connection can reach another version of the vault, and what the
    /// last one refused says nothing about it.
    pub fn connection_changed(&mut self) -> bool {
        let before = self.stages.len();
        self.stages
            .retain(|_, stage| !matches!(stage, Stage::Stopped(_)));
        std::mem::take(&mut self.too_old) || self.stages.len() != before
    }
}
