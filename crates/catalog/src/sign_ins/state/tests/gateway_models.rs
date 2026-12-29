//! Whether the vendor chosen in the form for a gateway's key has any model
//! that can be used through a gateway. Without one the vault would keep a key
//! that does nothing, so the form asks Model Catalog before the key is typed.

use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

fn refused(code: &str) -> CallError {
    CallError::Module(ErrorBody::new(code, "refused"))
}

/// The form's vendor is `vendor` from now on, or the form is closed. Returns
/// whether that asked Model Catalog.
fn choose(route: &mut Route, vendor: Option<&str>) -> bool {
    let before = route.reads.len();
    let effect = route.state.follow_gateway_vendor(vendor);
    route.effects.extend(effect);
    route.flush();
    route.reads.len() > before
}

fn asked(route: &Route) -> Read {
    let read = route.reads.last().expect("Model Catalog was asked").clone();
    assert!(matches!(read.kind, ReadKind::GatewayModels(_)));
    read
}

#[test]
fn the_catalogs_refusal_says_that_no_model_of_the_vendor_can_be_used() {
    let mut route = Route::new();
    assert!(!choose(&mut route, None), "no form is open");
    assert!(choose(&mut route, Some("openai")));
    let read = asked(&route);
    assert_eq!(read.kind, ReadKind::GatewayModels("openai".into()));
    assert!(
        !route.state.no_gateway_models("openai"),
        "nothing is said before the catalog answers"
    );
    // The form asks on every frame; the catalog is asked once.
    assert!(!choose(&mut route, Some("openai")));

    route.state.read_reply(&read, Err(&refused("no_coverage")));
    assert!(route.state.no_gateway_models("openai"));
    assert!(!route.state.no_gateway_models("anthropic"));
    // The answer is kept while the form is open.
    assert!(!choose(&mut route, Some("openai")));
    assert!(route.state.no_gateway_models("openai"));
    // It goes with the form, so the next form asks again.
    assert!(!choose(&mut route, None));
    assert!(!route.state.no_gateway_models("openai"));
    assert!(choose(&mut route, Some("openai")));
}

#[test]
fn any_other_answer_says_nothing_and_is_not_asked_for_again() {
    let lost = CallError::OutcomeUnknown("lost reply".into());
    let models = br#"{"catalog_version":1,"models":{"anthropic/a":{"model.name":"A"}}}"#;
    let empty = br#"{"models":{}}"#;
    for (case, body) in [
        ("models", Ok(&models[..])),
        ("no models listed", Ok(&empty[..])),
        ("unreadable", Ok(&b"no answer"[..])),
        ("lost", Err(&lost)),
        ("an older catalog", Err(&refused("bad_request"))),
        ("a catalog not ready", Err(&refused("unavailable"))),
        ("a catalog not trusted", Err(&refused("catalog_withdrawn"))),
    ] {
        let mut route = Route::new();
        assert!(choose(&mut route, Some("anthropic")));
        let read = asked(&route);
        assert!(route.state.read_reply(&read, body).is_empty(), "{case}");
        assert!(!route.state.no_gateway_models("anthropic"), "{case}");
        assert!(!choose(&mut route, Some("anthropic")), "{case}");
    }
}

#[test]
fn another_vendor_asks_again_and_a_late_answer_about_the_one_before_is_not_used() {
    let mut route = Route::new();
    choose(&mut route, Some("openai"));
    let first = asked(&route);
    assert!(choose(&mut route, Some("xai")));
    let second = asked(&route);
    route.state.read_reply(&first, Err(&refused("no_coverage")));
    for vendor in ["openai", "xai"] {
        assert!(!route.state.no_gateway_models(vendor), "{vendor}");
    }
    // Back on the first one, which is asked about afresh: its earlier read
    // and the other vendor's still say nothing.
    assert!(choose(&mut route, Some("openai")));
    let third = asked(&route);
    for late in [&first, &second] {
        route.state.read_reply(late, Err(&refused("no_coverage")));
        assert!(!route.state.no_gateway_models("openai"));
    }
    route.state.read_reply(&third, Err(&refused("no_coverage")));
    assert!(route.state.no_gateway_models("openai"));
    assert!(choose(&mut route, Some("xai")));
    assert!(!route.state.no_gateway_models("xai"));
    assert!(!route.state.no_gateway_models("openai"));
}

#[test]
fn a_new_connection_asks_again_only_for_an_answer_that_never_came() {
    let mut route = Route::new();
    choose(&mut route, Some("openai"));
    let old = asked(&route);
    route.state.route_lost();
    assert!(!choose(&mut route, Some("openai")), "nobody can answer");
    route.reconnect();
    assert!(choose(&mut route, Some("openai")));
    route.state.read_reply(&old, Err(&refused("no_coverage")));
    assert!(!route.state.no_gateway_models("openai"));
    let new = asked(&route);
    route.state.read_reply(&new, Err(&refused("no_coverage")));
    assert!(route.state.no_gateway_models("openai"));

    route.reconnect();
    assert!(!choose(&mut route, Some("openai")));
    assert!(route.state.no_gateway_models("openai"));
}
