//! One permission that an answer on an approval card, or the ticks on a card
//! or in a package's review, would have the person sign.
//!
//! Its sentence, its computers and how long it lasts are made here from the
//! bytes that get signed. The service that serves it gives only names, and a
//! name can't stand for something else: a Fonso's or a computer's name that
//! this app doesn't know for exactly that id has the id beside it.

use std::collections::BTreeSet;

use chrono::TimeZone;
use cingulate_grant::{
    Decision, GrantPayload, Holder, Name, Names, SubjectKind, allowed_on_ordinary_cards,
    permission_lines, render_computers,
};
use serde_json::Value;

use super::prepare::{Computer, Line, Record, Who};
use super::{Action, Prepared};
use crate::grant_review::{ListedGrant, OWN_COMPUTERS, plain_name};
use crate::permission_words::{UNTIL_REVOKED, local_date};

/// A permission checked against the bytes that get signed.
#[derive(Clone, PartialEq)]
pub struct Permission {
    record: Record,
    payload: GrantPayload,
    names: Names,
    deliver_until_ms: i64,
    /// The list whose ticks give it; none for one behind an answer.
    pub(super) section: Option<String>,
}

impl std::fmt::Debug for Permission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Permission").finish_non_exhaustive()
    }
}

/// What this app itself knows of the ids a permission names.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    /// The name of the one Fonso with this id; none when it knows none, or
    /// calls another one the same.
    pub fonso: &'a dyn Fn(&str) -> Option<String>,
    /// The name of this computer, or of one paired with it, by its id; empty
    /// for one it knows without a name, and none for any other.
    pub computer: &'a dyn Fn(&str) -> Option<String>,
}

/// One row of a permission in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    /// The Fonso it is about, by id and as the sentence names it, with the
    /// rest of the sentence, so that several Fonsos that may do the same can
    /// share one. None where it is about something else.
    pub fonso: Option<(String, String, String)>,
    pub words: String,
    /// The package it is about.
    pub package: Option<String>,
}

/// A permission in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub sentences: Vec<Sentence>,
    pub computers: Vec<Computer>,
    /// How long it lasts.
    pub lasts: String,
    /// The permissions it ends, by id.
    pub replaces: Vec<String>,
    /// Which Fonso of this app a name stands for that the card gives another
    /// one than this app does.
    pub also: Vec<String>,
}

impl Permission {
    /// The permission in `entry` (`record_b64url`, `payload_b64url`, `card`).
    /// None for one that can't be read, that a card or a review may not carry
    /// besides everything else it asks, or that is over before it begins.
    pub(super) fn decode(entry: &Value) -> Option<Self> {
        let grant = ListedGrant::decode(entry)
            .inspect_err(|error| {
                log_line!("permissions: a permission to sign can't be read: {error:?}");
            })
            .ok()?;
        let payload = grant.payload.clone();
        let ends_later = payload
            .expires_at_ms()
            .is_none_or(|end| end > grant.issued_at_ms);
        if payload.decision() != Decision::Use
            || payload.rows().is_empty()
            || !payload
                .rows()
                .iter()
                .all(|row| allowed_on_ordinary_cards(row).is_ok())
            || !ends_later
        {
            log_line!("permissions: a permission to sign isn't one that may stand here");
            return None;
        }
        Some(Self {
            names: grant.names.clone(),
            deliver_until_ms: grant.deliver_until_ms,
            record: Record::as_prepared(grant, "", entry),
            payload,
            section: None,
        })
    }

    pub(super) fn payload(&self) -> &GrantPayload {
        &self.payload
    }

    /// The latest time by which a computer has to receive it.
    pub(super) fn deliver_until_ms(&self) -> i64 {
        self.deliver_until_ms
    }

    /// Whom its rows are for, each once.
    pub(super) fn holders(&self) -> Vec<&Holder> {
        let mut holders: Vec<&Holder> = Vec::new();
        for row in self.payload.rows() {
            if !holders.contains(&row.holder()) {
                holders.push(row.holder());
            }
        }
        holders
    }

    /// The served names, with each id beside a name this app doesn't have for
    /// it, and which of its own Fonsos such a name stands for.
    fn names(&self, known: &Known<'_>) -> (Names, Vec<String>) {
        let mut names = self.names.clone();
        let mut also = Vec::new();
        for holder in self.holders() {
            let Holder::Agent { agent_id, .. } = holder else {
                continue;
            };
            let served = names.agents.get(agent_id).map(|name| name.name.clone());
            let shown = match (served, (known.fonso)(agent_id)) {
                (Some(served), Some(own)) if served == own => own,
                (Some(served), own) => {
                    let shown = format!("{served} \u{2039}{agent_id}\u{203a}");
                    also.extend(own.map(|own| format!("{shown} is {own} on this computer")));
                    shown
                }
                (None, Some(own)) => own,
                // Its id stands in the sentence.
                (None, None) => continue,
            };
            let name = Name {
                name: shown,
                source: "directory".into(),
            };
            names.agents.insert(agent_id.clone(), name);
        }
        for id in self.payload.computers() {
            // What this app calls one of its own computers is what counts.
            if let Some(own) = (known.computer)(id).filter(|name| plain_name(name)) {
                let name = Name {
                    name: own,
                    source: OWN_COMPUTERS[0].into(),
                };
                names.computers.insert(id.clone(), name);
            }
        }
        (names, also)
    }

    /// What the person reads of it. None only for an end that is no date.
    pub fn words(&self, known: &Known<'_>, zone: &impl TimeZone) -> Option<Words> {
        let (names, also) = self.names(known);
        let lines = permission_lines(&self.payload, &names);
        let sentences = lines
            .into_iter()
            .zip(self.payload.rows())
            .map(|(words, row)| {
                let fonso = match row.holder() {
                    Holder::Agent { agent_id, .. } => {
                        let name = names.agents.get(agent_id);
                        let name = name.map_or(agent_id.as_str(), |name| name.name.as_str());
                        // One that also covers the Fonso's workers stands by
                        // itself, and so does one whose name had to be cut.
                        words
                            .strip_prefix(name)
                            .filter(|rest| rest.starts_with(" may "))
                            .map(|rest| (agent_id.clone(), name.to_owned(), rest.to_owned()))
                    }
                    _ => None,
                };
                let subject = row.subject();
                Sentence {
                    fonso,
                    words,
                    package: (subject.kind == SubjectKind::Package).then(|| subject.id.clone()),
                }
            })
            .collect();
        let computers = render_computers(self.payload.computers(), &names)
            .into_iter()
            .map(|one| Computer {
                named: one.name_source != "unknown",
                label: if one.clash || (known.computer)(&one.machine_id).is_none() {
                    format!("{} \u{b7} {}", one.name, one.short_id)
                } else {
                    one.name
                },
                machine_id: one.machine_id,
            })
            .collect();
        Some(Words {
            sentences,
            computers,
            lasts: match self.payload.expires_at_ms() {
                Some(end) => format!("Until {}", local_date(end, zone)?),
                None => UNTIL_REVOKED.to_owned(),
            },
            replaces: self.payload.replaces().to_vec(),
            also,
        })
    }
}

impl Prepared {
    /// `permissions` as one press signs them, with the words they stand in
    /// for the person. None when one of them can't be said.
    pub(super) fn of_permissions<'a>(
        permissions: impl Iterator<Item = &'a Permission>,
        known: &Known<'_>,
        zone: &impl TimeZone,
    ) -> Option<Self> {
        let records = permissions
            .map(|permission| {
                let words = permission.words(known, zone)?;
                let mut record = permission.record.clone();
                record.lines = words
                    .sentences
                    .into_iter()
                    .map(|sentence| Line {
                        words: sentence.words,
                        who: match sentence.fonso {
                            Some((id, ..)) => Who::Fonso(id),
                            None => Who::Other,
                        },
                    })
                    .collect();
                record.computers = Some(words.computers);
                Some(record)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            action: Action::Confirm,
            epoch: 0,
            targets: Vec::new(),
            new: None,
            records,
            lets: None,
            subject_names: None,
        })
    }
}

/// Whether no two of `permissions` have one id, or the id `other`.
pub(super) fn distinct<'a>(
    permissions: impl Iterator<Item = &'a Permission>,
    other: Option<&'a str>,
) -> bool {
    let mut seen: BTreeSet<&str> = other.into_iter().collect();
    let mut ids = permissions.map(|one| one.payload.grant_id());
    ids.all(|id| seen.insert(id))
}
