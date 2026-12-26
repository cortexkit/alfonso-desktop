use super::*;
use crate::model::Moving;

const SHED: &str = "shed-fingerprint";

fn place(status: &str) -> Place {
    Place {
        agent_id: "agent_1".into(),
        status: status.into(),
        holder_name: None,
        holder_box: None,
        archive_id: None,
        archived_on: None,
        archived_on_name: None,
        stale: false,
        moving: None,
    }
}

fn home(place: Option<&Place>, holder: Option<&str>) -> Home {
    Home::of(place, holder.map(str::to_owned), LookedUp::Answered).unwrap()
}

#[test]
fn a_fonsos_home_is_named_only_when_it_is_certain() {
    let there = place("held_elsewhere");
    assert_eq!(Home::of(Some(&there), None, LookedUp::Asking), None);
    assert_eq!(
        Home::of(Some(&there), Some(SHED.into()), LookedUp::Unanswered),
        Some(Home::Unknown),
        "a place from before the question that failed is no answer to it"
    );
    assert_eq!(
        home(Some(&there), Some(SHED)),
        Home::Computer(Some(SHED.into()))
    );
    assert_eq!(home(Some(&there), None), Home::OutOfReach);
    assert_eq!(home(Some(&place("archived")), None), Home::OutOfReach);
    for here in [None, Some(place("held_here")), Some(place("unclaimed"))] {
        assert_eq!(home(here.as_ref(), None), Home::Computer(None), "{here:?}");
    }
    let unconfirmed = Place {
        stale: true,
        ..there.clone()
    };
    let moving = Place {
        moving: Some(Moving {
            peer: None,
            side: "source".into(),
            peer_name: None,
        }),
        ..place("held_here")
    };
    for place in [unconfirmed, moving] {
        assert_eq!(home(Some(&place), Some(SHED)), Home::Unknown, "{place:?}");
    }
}

#[test]
fn only_the_computer_the_fonso_lives_on_can_say_that_a_review_is_gone() {
    let (here, shed) = (Home::Computer(None), Home::Computer(Some(SHED.into())));
    assert_eq!(unlisted(None, &here), Unlisted::Gone);
    assert_eq!(unlisted(Some(SHED), &shed), Unlisted::Gone);
    assert_eq!(unlisted(None, &shed), Unlisted::Moved(Some(SHED.into())));
    assert_eq!(unlisted(Some(SHED), &here), Unlisted::Moved(None));
    for asked in [None, Some(SHED)] {
        for home in [Home::OutOfReach, Home::Unknown] {
            assert_eq!(unlisted(asked, &home), Unlisted::MaybeMoved);
        }
    }
}
