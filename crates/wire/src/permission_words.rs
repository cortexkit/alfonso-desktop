//! Wording and rows for a checked permission review, without answer controls.

use std::borrow::Cow;
use std::sync::Arc;

use chrono::{DateTime, Offset, TimeDelta, TimeZone, Timelike};

use crate::grant_review::{
    CardComputer, CheckedRecord, Decision, Effect, GrantReview, HolderKind, ResourceKind,
    SubjectKind,
};
use crate::module_names;

/// Both Permissions and the connection's rules use this sentence. The service
/// gives the same answer for a cancelled check and one it could not show.
pub const BLOCK_KEPT: &str = concat!(
    "Not removed. ",
    crate::computer_check::verify_its_you!(did_not_complete),
    "."
);

pub const APPROVAL: &str = "Approval";

/// Keep or Allow (`Permission::grant_label`) carries this computer's check
/// mark before its number key ([`crate::computer_check::badge`]);
/// Decline needs no check.
pub const DECLINE: &str = "Decline";

/// Stays at the end of the footer of every review for two or more
/// computers: a computer the approval names may apply it once it can, with
/// no further answer from the person.
pub const LATER: &str = "A listed computer may apply this approval later without asking again.";

pub fn computers_caption(count: usize) -> String {
    let noun = if count == 1 { "computer" } else { "computers" };
    format!("On {count} {noun}")
}

/// Even an unreadable card can carry a checked deadline for answering it.
pub fn unavailable_status(expired: bool) -> &'static str {
    if expired {
        "This request has expired."
    } else {
        "Alfonso can’t check this request right now. Open it again in a moment, or answer it on your phone."
    }
}

/// While Alfonso proves which computer filed the request, before it can
/// offer an answer.
pub const CHECKING: &str = "Checking this request…";

pub const ANSWERED: &str = "This request was already answered.";

/// While the person is asked to verify it's them for a card with several
/// records.
pub const VERIFYING: &str = crate::computer_check::VERIFY;

/// On a card that asks for several things when the computer it was filed on,
/// this one, can't take one approval for all of them yet.
pub const NEEDS_UPDATE: &str = "Update CortexKit on this computer to approve this here.";

/// The same for a card that was filed on the paired computer `other`.
pub fn needs_update_on(other: &str) -> String {
    format!("Update CortexKit on {other} to approve this here.")
}

/// After the check for a card with several records was cancelled or failed.
/// None of its permissions was approved.
pub const NOTHING_APPROVED: &str = concat!(
    "Nothing was approved. ",
    crate::computer_check::verify_its_you!(did_not_complete),
    "."
);

/// After a card with several records changed while its check was asked for.
pub const CHANGED: &str = "The request changed before it was approved. Check it and approve again.";

/// Fonso is the person's name for one of their agents.
const KEEP_INTRO: &str =
    "These permissions move together. Check what each Fonso can do before you approve.";

/// The same, when an automation or anything else that isn't a Fonso holds
/// one of the permissions.
const KEEP_INTRO_MIXED: &str =
    "These permissions move together. Check each one before you approve.";

const KEEP_INTRO_ONE: &str = "Check this permission before you approve.";

pub struct Permission<'a> {
    pub title: &'a str,
    pub intro: &'static str,
    pub service_name: &'static str,
    pub caption: Cow<'static, str>,
    /// A window can build rows after the frame that prepared this review.
    pub rows: Arc<[Row]>,
    pub grant_label: Cow<'static, str>,
    pub delivery_note: String,
    computers: Computers<'a>,
    review: &'a GrantReview,
}

pub struct Row {
    pub holder_kind: HolderKind,
    pub subject_kind: SubjectKind,
    pub heading: String,
    /// The row's place among all rows of a card with several records, "2/6".
    pub place: Option<String>,
    pub holder_note: Option<&'static str>,
    pub automation: Vec<Fact>,
    /// What the permission is limited to. None for a plugin, whose actions say
    /// whether it is the whole plugin or one of its tools.
    pub resource: Option<Fact>,
    pub action_groups: Option<Fact>,
    pub actions: Vec<Fact>,
    pub applies_on: Option<Arc<Fact>>,
    pub duration: Option<Fact>,
}

pub struct Fact {
    pub label: &'static str,
    pub value: Cow<'static, str>,
}

/// A decorative icon for the subject, not a substitute for its checked name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubjectIcon {
    Github,
    Plug,
    Blocks,
    Shield,
    KeyRound,
}

impl Row {
    /// Display, keyboard navigation and the spoken label use one fact order.
    pub fn facts(&self) -> impl Iterator<Item = (&Fact, bool)> {
        self.automation
            .iter()
            .map(|fact| (fact, false))
            .chain(self.resource.iter().map(|fact| (fact, true)))
            .chain(
                self.action_groups
                    .iter()
                    .chain(&self.actions)
                    .chain(self.applies_on.as_deref())
                    .chain(&self.duration)
                    .map(|fact| (fact, false)),
            )
    }

    pub fn subject_icon(&self) -> SubjectIcon {
        match self.subject_kind {
            SubjectKind::Bot => SubjectIcon::Github,
            SubjectKind::Connection => SubjectIcon::Plug,
            SubjectKind::Package => SubjectIcon::Blocks,
            SubjectKind::Ability => SubjectIcon::Shield,
            SubjectKind::Credential | SubjectKind::Secret => SubjectIcon::KeyRound,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreviewable {
    pub title: &'static str,
    pub body: &'static str,
}

const UNREVIEWABLE: Unreviewable = Unreviewable {
    title: "This permission can’t be verified",
    body: "This app can’t read every action in the request.",
};

/// A missing review or an unreadable date leaves no permission rows to show.
pub fn project<'a>(
    review: Option<&'a GrantReview>,
    zone: &impl TimeZone,
) -> Result<Permission<'a>, Unreviewable> {
    let review = review.ok_or(UNREVIEWABLE)?;
    let records = review.records();
    let service_name = module_names::plain(review.issuer()).ok_or(UNREVIEWABLE)?;
    let keep = review.decision() == Decision::KeepExisting;
    let count = review.rows().count();
    let single = count == 1;
    let computers = Computers::of(review);
    let mut holders = records.iter().flat_map(CheckedRecord::row_facts);
    let intro = if !keep {
        service_name
    } else if single {
        KEEP_INTRO_ONE
    } else if holders.all(|facts| facts.holder_kind == HolderKind::Agent) {
        KEEP_INTRO
    } else {
        KEEP_INTRO_MIXED
    };

    let delivery = local_date(review.deliver_until_ms(), zone).ok_or(UNREVIEWABLE)?;
    let delivery_note = format!("Each computer must receive this approval by {delivery}.");

    // Permission lifetime belongs to the payload, not the record's delivery
    // deadline or the operator card's answer deadline.
    let duration = |record: &CheckedRecord, one: bool| {
        Ok(match record.card().expires_at_ms {
            Some(ms) => Cow::Owned(format!(
                "Until {}",
                local_date(ms, zone).ok_or(UNREVIEWABLE)?
            )),
            None if one => Cow::Borrowed(UNTIL_REVOKED),
            None => Cow::Borrowed("Until you revoke them"),
        })
    };
    // The caption can say how long the permissions last only while they all
    // last as long.
    let one_end = same(records, |record| record.card().expires_at_ms);
    let (caption, row_durations) = if single {
        (Cow::Borrowed("Permission"), true)
    } else if one_end {
        let duration = duration(&records[0], false)?;
        (
            Cow::Owned(format!("{count} permissions · {duration}")),
            false,
        )
    } else {
        (Cow::Owned(format!("{count} permissions")), true)
    };
    // The list of computers under the rows is right for every row only while
    // every record names the same ones.
    let one_list = same(records, |record| {
        let mut ids: Vec<_> = record.card().computers.iter().map(id_of).collect();
        ids.sort_unstable();
        ids
    });
    let bundled = review.is_bundle();

    let rows = records
        .iter()
        .flat_map(|record| {
            let applies_on = std::rc::Rc::new(std::cell::LazyCell::new(|| {
                Arc::new(Fact {
                    label: "Applies on",
                    value: Cow::Owned(
                        record
                            .card()
                            .computers
                            .iter()
                            .map(|one| computers.with_id(id_of(one), &one.name, &one.name_source))
                            .collect::<Vec<_>>()
                            .join(" · "),
                    ),
                })
            }));
            record
                .card()
                .rows
                .iter()
                .zip(record.row_facts())
                .map(move |(row, facts)| (record, applies_on.clone(), row, facts))
        })
        .enumerate()
        .map(|(index, (record, applies_on, row, facts))| {
            let mut automation = Vec::new();
            if facts.holder_kind == HolderKind::Flow {
                let flow = row.holder.flow.as_ref().ok_or(UNREVIEWABLE)?;
                automation.push(Fact {
                    label: "Version",
                    value: Cow::Owned(format!("{} · {}", flow.version, flow.install_id)),
                });
                automation.push(Fact {
                    label: "Runs on",
                    value: Cow::Owned(computers.with_id(
                        &flow.machine_id,
                        &flow.computer.name,
                        &flow.computer.name_source,
                    )),
                });
                if let Some(methods) = &row.methods {
                    automation.push(Fact {
                        label: "Methods",
                        value: Cow::Owned(methods.join(" · ")),
                    });
                }
            }
            let mut groups = Vec::new();
            let mut actions = Vec::new();
            for (effect, label, list) in [
                (Effect::Read, "Can read", &row.reads),
                (Effect::Change, "Can change", &row.changes),
                (Effect::Send, "Can send", &row.sends),
            ] {
                // The renderer prefixes each list with groups of that effect.
                // Text is not an identity: two actions or a group and an action
                // may have identical labels.
                let (prefix, singles) = list.split_at(facts.group_prefix_len(effect));
                groups.extend(prefix.iter().map(String::as_str));
                if !singles.is_empty() {
                    actions.push(Fact {
                        label,
                        value: Cow::Owned(singles.join(" · ")),
                    });
                }
            }
            // Worker access belongs to the checked holder, not the name or
            // the list of actions. Never infer “only” from a missing flag.
            let (heading, resource) = if facts.subject_kind == SubjectKind::Secret
                || (facts.subject_kind == SubjectKind::Credential
                    && facts.holder_kind == HolderKind::Flow)
            {
                let destination = row
                    .subject
                    .destination_line
                    .as_deref()
                    .ok_or(UNREVIEWABLE)?;
                let heading = match (facts.holder_kind, row.holder.workers) {
                    (HolderKind::Agent, Some(true)) => {
                        format!("{} and its workers", row.holder.name)
                    }
                    (HolderKind::Agent, Some(false)) => format!("{} only", row.holder.name),
                    (HolderKind::Flow, None) => {
                        format!("{} · {}", row.holder.name, row.subject.name)
                    }
                    _ => return Err(UNREVIEWABLE),
                };
                (
                    heading,
                    Some(Fact {
                        label: "Access",
                        value: Cow::Owned(if facts.holder_kind == HolderKind::Flow {
                            destination.to_owned()
                        } else {
                            format!("{} · {destination}", row.subject.name)
                        }),
                    }),
                )
            } else {
                (
                    format!("{} · {}", row.holder.name, row.subject.name),
                    (row.resource.is_some() || facts.subject_kind != SubjectKind::Package).then(
                        || Fact {
                            label: resource_kind_label(facts.resource_kind),
                            value: row
                                .resource
                                .as_ref()
                                .map_or(Cow::Borrowed("Whole subject"), |resource| {
                                    Cow::Owned(resource.label.clone())
                                }),
                        },
                    ),
                )
            };
            Ok(Row {
                holder_kind: facts.holder_kind,
                subject_kind: facts.subject_kind,
                heading,
                place: bundled.then(|| format!("{}/{count}", index + 1)),
                holder_note: (facts.holder_kind == HolderKind::Computer && one_list)
                    .then_some("This applies on each computer listed below."),
                automation,
                resource,
                action_groups: (!groups.is_empty()).then(|| Fact {
                    label: "Action groups",
                    value: Cow::Owned(groups.join(" · ")),
                }),
                actions,
                applies_on: (facts.holder_kind == HolderKind::Flow || !one_list)
                    .then(|| Arc::clone(&applies_on)),
                duration: row_durations
                    .then(|| duration(record, true))
                    .transpose()?
                    .map(|value| Fact {
                        label: "Duration",
                        value,
                    }),
            })
        })
        .collect::<Result<_, _>>()?;

    Ok(Permission {
        title: review.question(),
        intro,
        service_name,
        caption,
        rows,
        grant_label: if !keep {
            Cow::Borrowed("Allow")
        } else if single {
            Cow::Borrowed("Keep this permission")
        } else {
            Cow::Owned(format!("Keep all {count} permissions"))
        },
        delivery_note,
        computers,
        review,
    })
}

/// Whether `of` gives the same for every record.
fn same<'a, T: PartialEq>(
    records: &'a [CheckedRecord],
    of: impl Fn(&'a CheckedRecord) -> T,
) -> bool {
    records.windows(2).all(|two| of(&two[0]) == of(&two[1]))
}

fn id_of(computer: &CardComputer) -> &str {
    &computer.machine_id
}

/// How the page tells a card's computers apart, worked out over every record
/// of the card: two records can name different computers alike.
struct Computers<'a> {
    /// Every computer the records are for, once each, in the order they are
    /// first named.
    listed: Vec<&'a CardComputer>,
    /// Every machine ID on the card. A flow may run on, and a destination may
    /// be on, a computer the permissions aren't for.
    ids: Vec<&'a str>,
}

/// The computers `record` is for, in the order it signs them, each by its ID
/// and as the list under a permission's rows names it.
pub(crate) fn computer_labels(record: &CheckedRecord) -> impl Iterator<Item = (String, String)> {
    let computers = Computers {
        listed: record.card().computers.iter().collect(),
        ids: record.machine_ids().collect(),
    };
    let listed = record.card().computers.iter();
    listed.map(move |one| (one.machine_id.clone(), computers.label(one).into_owned()))
}

impl<'a> Computers<'a> {
    fn of(review: &'a GrantReview) -> Self {
        Self {
            listed: review.computers(),
            ids: review
                .records()
                .iter()
                .flat_map(CheckedRecord::machine_ids)
                .collect(),
        }
    }

    fn short_id<'m>(&self, id: &'m str) -> &'m str {
        crate::computer_labels::short_id(id, &self.ids)
    }

    /// The computer `id`, always with its short ID.
    fn with_id(&self, id: &str, name: &str, source: &str) -> String {
        let short_id = self.short_id(id);
        if source == "unknown" {
            unknown_computer(short_id)
        } else {
            format!("{name} ‹{short_id}›")
        }
    }

    /// `computer` as the list under the rows names it: by its name alone,
    /// unless another listed computer has the same one.
    fn label(&self, computer: &'a CardComputer) -> Cow<'a, str> {
        let name = computer.name.as_str();
        if computer.name_source == "unknown" {
            Cow::Owned(unknown_computer(self.short_id(id_of(computer))))
        } else if self.listed.iter().filter(|one| one.name == name).count() > 1 {
            Cow::Owned(format!("{name} · {}", self.short_id(id_of(computer))))
        } else {
            Cow::Borrowed(name)
        }
    }
}

/// The name the permission library makes up for a computer nobody named.
fn unknown_computer(short_id: &str) -> String {
    format!("Unknown computer ‹{short_id}›")
}

impl<'a> Permission<'a> {
    /// Computer labels in payload order, each computer once, with no extra
    /// local badge.
    pub fn computers(&self) -> impl ExactSizeIterator<Item = Cow<'a, str>> {
        self.computers
            .listed
            .iter()
            .map(|computer| self.computers.label(computer))
    }

    /// Whether the page lists the computers under its rows. A card with one
    /// record leaves them out when every row already names them. A card with
    /// several always counts them, since its rows can name different ones.
    pub fn lists_computers(&self) -> bool {
        self.review.is_bundle() || self.rows.iter().any(|row| row.applies_on.is_none())
    }

    pub(crate) fn review(&self) -> &'a GrantReview {
        self.review
    }

    pub fn this_computer_index(&self, verified_machine_id: &str) -> Option<usize> {
        self.review.this_computer_index(verified_machine_id)
    }

    /// The answer that grants, as a footer note names it: Keep for a
    /// review of permissions already given, otherwise Allow.
    pub fn grant_word(&self) -> &'static str {
        if self.review.decision() == Decision::KeepExisting {
            "Keep"
        } else {
            "Allow"
        }
    }

    /// The warning that stays at the end of the footer while the checked
    /// list names two or more computers ([`LATER`]). It counts only
    /// that list, never the computer the request was filed on.
    pub fn later_warning(&self) -> Option<&'static str> {
        (self.computers.listed.len() >= 2).then_some(LATER)
    }

    /// This deadline changes whether an answer is available, not when each
    /// computer must receive an approval or how long the permission lasts.
    pub fn answer_expires_at_ms(&self) -> i64 {
        self.review.expires_at_ms()
    }

    /// Only build the Details heading when the disclosure is open. The row data
    /// remains in the checked review and can be requested one row at a time.
    pub fn details(&self) -> Details<'a> {
        let records = self.review.records().iter();
        let replaced: Vec<_> = records
            .clone()
            .flat_map(|record| &record.card().replaces)
            .map(String::as_str)
            .collect();
        Details {
            issued_by: format!("Issued by {}", self.service_name),
            issuer_description: self.review.issuer(),
            grant_ids: records.map(CheckedRecord::grant_id).collect(),
            replaces: (!replaced.is_empty()).then_some(Replaces {
                label: "Replaces",
                ids: replaced,
            }),
            review: self.review,
        }
    }
}

pub struct Details<'a> {
    pub issued_by: String,
    /// Accessible description for the Issued by line, not a second visible line.
    pub issuer_description: &'a str,
    /// The ID of each of the card's records, in filing order.
    pub grant_ids: Vec<&'a str>,
    pub replaces: Option<Replaces<'a>>,
    review: &'a GrantReview,
}

pub struct Replaces<'a> {
    pub label: &'static str,
    pub ids: Vec<&'a str>,
}

impl<'a> Details<'a> {
    pub fn row_count(&self) -> usize {
        self.review.rows().count()
    }

    pub fn row(&self, index: usize) -> Option<DetailRow<'a>> {
        detail_row(self.review, index)
    }
}

/// A scrolling list can fetch one entry from its checked card without
/// formatting the heading, dates and every permission again for each row.
/// `index` counts the rows of every record of the card, one after the other.
pub fn detail_row(review: &GrantReview, mut index: usize) -> Option<DetailRow<'_>> {
    let record = review.records().iter().find(|record| {
        let rows = record.card().rows.len();
        let here = index < rows;
        if !here {
            index -= rows;
        }
        here
    })?;
    let card = record.card();
    let row = card.rows.get(index)?;
    Some(DetailRow {
        resource_label: row
            .resource
            .as_ref()
            .map_or("Whole subject", |resource| resource.label.as_str()),
        row_key: &card.expert.rows.get(index)?.row_key,
        record,
        index,
    })
}

pub struct DetailRow<'a> {
    pub resource_label: &'a str,
    pub row_key: &'a str,
    record: &'a CheckedRecord,
    index: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DetailEntry<'a> {
    pub id: &'a str,
    pub digest: &'a str,
    pub group_note: Option<GroupNote<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct GroupNote<'a> {
    pub label: &'a str,
    pub effect: &'static str,
}

impl<'a> DetailRow<'a> {
    /// Expert entries keep payload order within groups and actions, rather than
    /// the order in which effects are grouped in the permission summary.
    pub fn entries(&self) -> impl Iterator<Item = DetailEntry<'a>> + use<'a> {
        let card = self.record.card();
        let expert = &card.expert.rows[self.index];
        let groups =
            expert
                .groups
                .iter()
                .zip(&card.rows[self.index].groups)
                .map(|(entry, group)| {
                    let effect = match group.effect {
                        Effect::Read => "Read",
                        Effect::Change => "Change",
                        Effect::Send => "Send",
                    };
                    DetailEntry {
                        id: &entry.id,
                        digest: &entry.digest,
                        group_note: (!group.label.eq_ignore_ascii_case(effect)).then_some(
                            GroupNote {
                                label: &group.label,
                                effect,
                            },
                        ),
                    }
                });
        groups.chain(expert.actions.iter().map(|entry| DetailEntry {
            id: &entry.id,
            digest: &entry.definition_digest,
            group_note: None,
        }))
    }
}

fn resource_kind_label(kind: Option<ResourceKind>) -> &'static str {
    match kind {
        Some(ResourceKind::Repository) => "Repository",
        Some(ResourceKind::Account) => "Account",
        Some(ResourceKind::MailDomain) => "Mail domain",
        Some(ResourceKind::Host) => "Host",
        Some(ResourceKind::Folder) => "Folder",
        Some(ResourceKind::Target) => "Target",
        Some(ResourceKind::Email) => "Email",
        Some(ResourceKind::Website) => "Website",
        None => "Scope",
    }
}

/// How long a permission without an end lasts.
pub const UNTIL_REVOKED: &str = "Until you revoke it";

pub(crate) fn local_date(ms: i64, zone: &impl TimeZone) -> Option<String> {
    let utc = DateTime::from_timestamp_millis(ms)?.naive_utc();
    let seconds = zone.offset_from_utc_datetime(&utc).fix().local_minus_utc();
    let local = utc.checked_add_signed(TimeDelta::seconds(i64::from(seconds)))?;
    let format = if local.second() == 0 {
        "%d %B %Y at %H:%M"
    } else {
        "%d %B %Y at %H:%M:%S"
    };
    Some(local.format(format).to_string())
}

#[cfg(test)]
mod fleet_reader_tests;
#[cfg(test)]
mod tests;
