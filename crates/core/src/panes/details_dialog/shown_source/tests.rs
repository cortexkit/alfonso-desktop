use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::wire::bindings::Binding;
use crate::wire::conn::{PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream};

const STUDIO_BOX: &str = "0123456789abcdef0123456789abcdef";

/// A link the rule only compares; nothing is sent over it.
struct Silent;

impl PairedLink for Silent {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async { Err(PairedError::NotSent(PairedFailure::CannotBeReached)) })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async { Err(PairedError::NotSent(PairedFailure::CannotBeReached)) })
    }
}

fn place(status: &str, holder_box: Option<&str>, stale: bool) -> Place {
    Place {
        agent_id: "alba".into(),
        status: status.into(),
        holder_name: Some("Studio".into()),
        holder_box: holder_box.map(str::to_owned),
        archive_id: None,
        archived_on: None,
        archived_on_name: None,
        stale,
        moving: None,
    }
}

fn paired(fingerprint: &str, number: u64) -> BindingState {
    BindingState::Bound(Binding {
        computer: Computer::Paired {
            fingerprint: fingerprint.into(),
            link: Arc::new(Silent),
        },
        number,
    })
}

fn here(number: u64) -> BindingState {
    BindingState::Bound(Binding {
        computer: Computer::Here,
        number,
    })
}

fn source(place: Option<&Place>, holder: Option<&str>, binding: &BindingState) -> ShownSource {
    shown_source(&Facts {
        place,
        holder,
        binding,
        pairing_id: &|fingerprint| (fingerprint == "studio").then(|| "pairing-1".into()),
        computer_name: &|id, sent| {
            let sent = crate::computer_labels::usable(sent, id);
            Some(sent.unwrap_or("Listed name").into())
        },
    })
}

#[test]
fn a_matching_paired_connection_names_the_member_fingerprint_binding_and_shown_name() {
    let held = place(HELD_ELSEWHERE, Some(STUDIO_BOX), false);
    let shown = source(Some(&held), Some("studio"), &paired("studio", 7));
    let ShownSource::Paired(holder) = shown else {
        panic!("a matching connection is the holder: {shown:?}");
    };
    assert_eq!(
        holder,
        Holder {
            member: STUDIO_BOX.into(),
            fingerprint: "studio".into(),
            pairing_id: Some("pairing-1".into()),
            agent_binding: 7,
            name: Some("Studio".into()),
        }
    );
    assert_eq!(
        holder.pair(),
        Pair {
            member: STUDIO_BOX.into(),
            fingerprint: "studio".into(),
            pairing_id: Some("pairing-1".into()),
        }
    );

    // A place with no name falls back to the paired computer's listed name.
    let mut unnamed = held.clone();
    unnamed.holder_name = Some("  ".into());
    let ShownSource::Paired(holder) = source(Some(&unnamed), Some("studio"), &paired("studio", 7))
    else {
        panic!("still the holder");
    };
    assert_eq!(holder.name.as_deref(), Some("Listed name"));
}

#[test]
fn an_alfonso_held_here_or_unplaced_is_local() {
    for status in ["held_here", "unclaimed", "archived"] {
        let held = place(status, None, false);
        assert_eq!(
            source(Some(&held), None, &here(1)),
            ShownSource::Local,
            "{status}"
        );
    }
    assert_eq!(
        source(None, None, &BindingState::Undecided),
        ShownSource::Local
    );
}

#[test]
fn a_remote_holder_without_a_matching_connection_is_never_local() {
    let held = place(HELD_ELSEWHERE, Some(STUDIO_BOX), false);
    let unavailable = |shown: ShownSource| match shown {
        ShownSource::Unavailable(why) => why,
        other => panic!("not unavailable: {other:?}"),
    };
    // No paired computer, or more than one, carries the box id: the place
    // lookup names none.
    assert_eq!(
        unavailable(source(Some(&held), None, &here(1))),
        Unavailable::Unmatched
    );
    let no_box = place(HELD_ELSEWHERE, None, false);
    assert_eq!(
        unavailable(source(Some(&no_box), Some("studio"), &here(1))),
        Unavailable::Unmatched
    );
    let stale = place(HELD_ELSEWHERE, Some(STUDIO_BOX), true);
    assert_eq!(
        unavailable(source(Some(&stale), Some("studio"), &paired("studio", 2))),
        Unavailable::Stale
    );
    assert_eq!(
        unavailable(source(
            Some(&held),
            Some("studio"),
            &BindingState::Waiting {
                fingerprint: "studio".into()
            }
        )),
        Unavailable::Waiting
    );
    // The account gives no link to the holder, so its reads come here.
    assert_eq!(
        unavailable(source(Some(&held), Some("studio"), &here(3))),
        Unavailable::Disconnected
    );
    assert_eq!(
        unavailable(source(
            Some(&held),
            Some("studio"),
            &BindingState::Undecided
        )),
        Unavailable::Disconnected
    );
    // A connection chosen for an earlier holder is not this holder's.
    assert_eq!(
        unavailable(source(Some(&held), Some("studio"), &paired("workshop", 4))),
        Unavailable::Stale
    );
    assert_eq!(
        unavailable(source(
            Some(&held),
            Some("studio"),
            &BindingState::Waiting {
                fingerprint: "workshop".into()
            }
        )),
        Unavailable::Stale
    );
    // A place that came back here before the connection followed it.
    let back = place("held_here", None, false);
    assert_eq!(
        unavailable(source(Some(&back), None, &paired("studio", 5))),
        Unavailable::Stale
    );
}

#[test]
fn a_new_agent_binding_or_a_repaired_computer_is_a_different_holder() {
    let held = place(HELD_ELSEWHERE, Some(STUDIO_BOX), false);
    let first = source(Some(&held), Some("studio"), &paired("studio", 7));
    // A to B to A: the Alfonso returns through a new agent binding.
    let returned = source(Some(&held), Some("studio"), &paired("studio", 9));
    assert_ne!(first, returned);
    // The same member and fingerprint paired again under a new pairing id.
    let repaired = shown_source(&Facts {
        place: Some(&held),
        holder: Some("studio"),
        binding: &paired("studio", 7),
        pairing_id: &|_| Some("pairing-2".into()),
        computer_name: &|_, sent| sent.map(str::to_owned),
    });
    let (ShownSource::Paired(first), ShownSource::Paired(repaired)) = (first, repaired) else {
        panic!("both are paired holders");
    };
    assert_ne!(first.pair(), repaired.pair());
}
