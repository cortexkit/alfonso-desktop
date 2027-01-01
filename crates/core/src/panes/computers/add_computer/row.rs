//! Names and times from a service row, in the shared page's vocabulary.

use super::{Now, Row, Step, page, wire};
use crate::computer_labels::{Called, Names, parts};
use page::{
    Approved, Asked, Computer, Exchanged, Found, Link, Member, Network, Place, Receipt, Refusal,
    TooOld,
};

pub(super) fn service_sentence(words: Option<&str>) -> Option<String> {
    words.map(|words| words.replace('\'', "’"))
}

pub(super) const APP_ONLY: &str =
    "This computer’s safety level allows this change only from the Alfonso app.";

pub(super) fn remaining(until: Option<i64>, wall: i64) -> u64 {
    until.map_or(0, |until| {
        u64::try_from(until.saturating_sub(wall)).unwrap_or(0)
    })
}

fn country(code: &str) -> Option<page::TheirName> {
    country_names::name(code, sentences::Language::English).map(Into::into)
}

pub(super) fn network(row: &Row) -> Network {
    let Some(network) = &row.network else {
        return Network::read(None, Place::default());
    };
    Network::read(
        network.kind.as_deref(),
        Place {
            city: network.city.clone().map(Into::into),
            country: network.country.as_deref().and_then(country),
        },
    )
}

/// What the page calls each computer. It marks those with an equal name in its
/// own list, and one that is called like the new computer, and then it has to
/// get their bare names. The mark of Computers' list stays on a name that is taken
/// by a computer the page doesn't know of, this one for example.
fn computers(row: &Row, names: &Names) -> Vec<Computer> {
    let label = |id: &str, sent: &str| {
        let called = names.or_sent(id, Some(sent));
        called.map_or_else(|| sent.to_owned(), Called::into_label)
    };
    let labels: Vec<_> = row
        .computers
        .iter()
        .map(|one| label(&one.fingerprint, &one.name))
        .collect();
    let bare: Vec<_> = labels.iter().map(|label| parts(label).0).collect();
    let marked_by_the_page =
        |name: &str| name == row.name || bare.iter().filter(|other| **other == name).count() > 1;
    let listed = row.computers.iter().zip(&labels).zip(&bare);
    listed
        .map(|((one, label), bare)| Computer {
            key: one.fingerprint.clone(),
            name: if marked_by_the_page(bare) {
                (*bare).to_owned()
            } else {
                label.clone()
            }
            .into(),
            on_now: one.connected,
            same_machine: false,
            takes_yes: true,
            asks_there: one.introduction.as_deref() == Some("asks_there"),
        })
        .chain(row.replaces.iter().map(|one| Computer {
            key: one.fingerprint.clone(),
            name: label(&one.fingerprint, &one.name).into(),
            on_now: false,
            same_machine: true,
            takes_yes: true,
            asks_there: false,
        }))
        .collect()
}

pub(super) fn asked(row: &Row, names: &Names, now: Now, prior_far: bool) -> Asked {
    let net = network(row);
    Asked {
        request: row.request.clone(),
        ends_in_ms: remaining(row.ends_at_ms, now.wall),
        name: row.name.clone().into(),
        member: if row.in_account {
            Member::Here
        } else {
            Member::New
        },
        network: Some(if prior_far && net == Network::Same {
            Network::read(None, Place::default())
        } else {
            net
        }),
        computers: computers(row, names),
    }
}

pub(super) fn links(row: &Row) -> Vec<(Option<String>, Link)> {
    row.computers
        .iter()
        .filter_map(|one| {
            let link = one.link.as_deref()?;
            let link = match link {
                "connected" if one.connected => Link::Connected,
                "connected" => Link::ConnectedWhenOn,
                "asks_there" => Link::AsksThere,
                "needs_update" => Link::NeedsUpdate,
                _ => Link::read(link, one.reason.as_deref(), row.works_at_ms)?,
            };
            Some((Some(one.fingerprint.clone()), link))
        })
        .collect()
}

pub(super) fn links_for_page(row: &Row) -> Vec<(Option<String>, Link)> {
    let mut links = links(row);
    if row.waiting_there {
        // The shared page takes a connection as proof of Continue. A link
        // still standing from before the approval cannot prove that press.
        for (_, link) in &mut links {
            if matches!(link, Link::Connected | Link::ConnectedWhenOn) {
                *link = Link::Waiting;
            }
        }
    }
    links
}

pub(super) enum OpenFailure {
    Found(Found),
    Exchanged(Exchanged),
}

pub(super) fn open_failure(refusal: &wire::Refusal, now: Now) -> (OpenFailure, Option<String>) {
    let until = refusal.retry_after_s.map(|secs| {
        now.wall
            .saturating_add(i64::try_from(secs.saturating_mul(1000)).unwrap_or(i64::MAX))
    });
    let reason = refusal.reason.as_deref().unwrap_or_default();
    use OpenFailure::{Exchanged as Exchange, Found as LookUp};
    let problem = match reason {
        "wrong_code" | "code_unreadable" => Exchange(Exchanged::NoMatch),
        "no_answer" => Exchange(Exchanged::NoAnswer),
        "too_many_codes" => LookUp(Found::TooManyWrong { until }),
        "update_here" => LookUp(Found::TooOld(TooOld::Here)),
        "update_there" => LookUp(Found::TooOld(TooOld::There)),
        "in_other_account" => LookUp(Found::Refused(Refusal::Elsewhere)),
        "not_enrolled" => LookUp(Found::Refused(Refusal::SignedOut)),
        "not_offered" => LookUp(Found::Refused(Refusal::SwitchedOff)),
        "not_connected" => LookUp(Found::NoAnswer),
        "busy" => LookUp(Found::Refused(Refusal::Busy)),
        _ if matches!(
            refusal.kind,
            wire::RefusalKind::Unanswered | wire::RefusalKind::NotSent
        ) =>
        {
            LookUp(Found::NoAnswer)
        }
        reason => LookUp(Found::Refused(Refusal::named(reason, until))),
    };
    let sentence = if refusal.kind == wire::RefusalKind::AppOnly {
        Some(APP_ONLY.into())
    } else if matches!(problem, LookUp(Found::Refused(Refusal::Unknown))) {
        service_sentence(refusal.message.as_deref())
    } else {
        None
    };
    (problem, sentence)
}

pub(super) fn receipt(row: &Row) -> Option<Receipt> {
    match (row.step, row.reason.as_deref()) {
        (Step::Approving | Step::Added | Step::TakingBack | Step::TakenBack, _) => {
            Some(Receipt::Stored)
        }
        (Step::Failed, Some("declined" | "not_stored" | "interrupted" | "over"))
            if row.in_account =>
        {
            Some(Receipt::Expired)
        }
        // The service's terminal answer, not the page's receipt timer,
        // tells us why access never began.
        (Step::Failed, _) => Some(Receipt::Stored),
        _ => None,
    }
}

pub(super) fn approved(row: &Row, now: Now) -> Option<Approved> {
    match (row.step, row.reason.as_deref()) {
        (Step::Added, _) => Some(Approved::Added {
            works_at: row.works_at_ms.unwrap_or(now.wall),
            works_in_ms: remaining(row.works_at_ms, now.wall),
        }),
        (Step::TakenBack, _) => Some(Approved::TakenBack),
        (Step::Failed, Some("ended" | "declined" | "not_stored" | "interrupted" | "over")) => {
            Some(Approved::Ended(Refusal::NoRequest))
        }
        (Step::Failed, reason) => Some(Approved::Ended(Refusal::named(
            reason.unwrap_or_default(),
            None,
        ))),
        _ => None,
    }
}

pub(super) fn failed_message(row: &Row) -> Option<String> {
    let reason = row.reason.as_deref().unwrap_or_default();
    (row.step == Step::Failed && Refusal::named(reason, None) == Refusal::Unknown)
        .then(|| service_sentence(row.message.as_deref()))
        .flatten()
}
