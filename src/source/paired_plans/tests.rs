//! Which report a paired Alfonso's plan is read from: only that of the
//! watch followed now, over the link the Alfonso's binding is on.

use std::sync::Arc;

use alfonso_core::wire::Link;
use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::residence::plans::PlansChange;
use serde_json::json;

use super::*;
use crate::source::reach::fake::Recorder;

const AGENT: &str = "agent_paired_0001";
const COMPUTER: &str = "workshop-fingerprint";

fn plan(generation: u64) -> Waiting {
    serde_json::from_value(json!({
        "pending": 2, "pending_generation": generation, "apply_mode": "next_view",
    }))
    .unwrap()
}

fn whole(generation: u64) -> PlansChange {
    PlansChange::Whole([(AGENT.to_owned(), plan(generation))].into())
}

/// Follows `COMPUTER` as if its watch opened as `number` over `link`.
fn followed(
    data: &mut Data,
    runtime: &tokio::runtime::Runtime,
    number: u64,
    link: &Arc<dyn PairedLink>,
) {
    let task = runtime.spawn(std::future::pending::<()>()).abort_handle();
    data.paired_follows.last_number = number;
    data.paired_follows.by_computer.insert(
        COMPUTER.into(),
        Followed {
            link: link.clone(),
            number,
            task,
            starts: HashMap::new(),
        },
    );
}

#[test]
fn only_the_current_watch_over_the_bindings_own_link_offers_a_plan() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut data = Data::new(Link::Connecting);
    let link = Recorder::new().link();
    ShownBy::quiet(&mut data.bindings)
        .resolve(AGENT, Some(COMPUTER), |_| LinkAnswer::Ready(link.clone()));
    followed(&mut data, &runtime, 2, &link);
    // What the watch it replaced still sends is dropped, its last whole
    // report included.
    data.apply_paired_plans(COMPUTER, 1, whole(319));
    assert_eq!(data.row_plan(AGENT), None);
    // A patch before any whole report says nothing.
    data.apply_paired_plans(
        COMPUTER,
        2,
        PlansChange::Rows(vec![(AGENT.into(), Some(plan(319)))]),
    );
    assert_eq!(data.row_plan(AGENT), None);
    data.apply_paired_plans(COMPUTER, 2, whole(319));
    assert_eq!(data.row_plan(AGENT), Some(&plan(319)));
    data.apply_paired_plans(COMPUTER, 2, PlansChange::Lost);
    assert_eq!(data.row_plan(AGENT), None);
    data.apply_paired_plans(COMPUTER, 2, whole(320));
    assert_eq!(data.row_plan(AGENT), Some(&plan(320)));
    data.stop_paired_plans(COMPUTER);
    assert_eq!(data.row_plan(AGENT), None);
    assert_eq!(data.paired_plan_watches(), 0);

    // A new link to the same computer: until the Alfonso is read through
    // it, its report offers nothing for the Alfonso's binding on the old one.
    let relinked = Recorder::new().link();
    followed(&mut data, &runtime, 3, &relinked);
    data.apply_paired_plans(COMPUTER, 3, whole(321));
    assert_eq!(data.row_plan(AGENT), None);
    // Once the Alfonso waits for a link, nothing from there is offered.
    ShownBy::quiet(&mut data.bindings).resolve(AGENT, Some(COMPUTER), |_| LinkAnswer::NotYet);
    assert_eq!(data.row_plan(AGENT), None);
    ShownBy::quiet(&mut data.bindings).resolve(AGENT, Some(COMPUTER), |_| {
        LinkAnswer::Ready(relinked.clone())
    });
    assert_eq!(data.row_plan(AGENT), Some(&plan(321)));
}
