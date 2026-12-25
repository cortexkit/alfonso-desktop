//! Tests of `crate::wire::ladder_choices` that need a page: its words, rows or controls.

use crate::wire::Op;
use crate::wire::Reach;
use crate::wire::ladder_choices::*;
use crate::wire::request;

#[test]
fn only_the_exact_settings_path_supplies_the_consumer() {
    use crate::panes::settings::routing::ladder_consumer;
    let path = "/consumers/magic-context.summary/ladder";
    let query = Query {
        consumer: ladder_consumer(path).unwrap(),
    };
    let op = Op::RoutingLadderChoices;
    assert_eq!((op.reach(), op.far_module()), (Reach::ThisComputer, None));
    assert_eq!(
        request(op, &query).2,
        br#"{"method":"route.ladder_choices","params":{"consumer":"magic-context.summary"}}"#
    );
    assert_eq!(
        ladder_consumer("/consumers/x~1y~0z/ladder").as_deref(),
        Some("x/y~z")
    );
    for wrong in [
        "/consumers//ladder",
        "/consumers/ /ladder",
        "/consumers/a/ladder/0",
        "/consumers/a/other/ladder",
        "/consumers/a~2b/ladder",
        "/consumers/x/model",
        "/other/x/ladder",
    ] {
        assert_eq!(ladder_consumer(wrong), None, "{wrong}");
    }
}
