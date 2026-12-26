use std::path::Path;
use std::time::Instant;

use alfonso_core::wire::Link;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::Level;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{Demand, Driver, Request};
use super::*;

/// The module these tests treat as the routing provider.
const MODULE: &str = "ai-model-routing";
/// Another module that may take the routing role.
const OTHER: &str = "other-routing";
const GLOBAL: &str = "/accounts/order";
const ANTHROPIC: &str = "/providers/anthropic/accounts/order";

/// A module catalog listing `modules`, each running, verified and ready;
/// those marked true declare `routing/v1`.
fn catalog(modules: &[(&str, bool)]) -> ModuleNames {
    let modules: Vec<Value> = modules
        .iter()
        .map(|(id, routes)| {
            let provides: Vec<&str> = if *routes { vec!["routing/v1"] } else { vec![] };
            json!({
                "module_id": id, "display_name": id, "ready": true, "roles": [],
                "control_ops": [], "nonce_verified": true,
                "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}
            })
        })
        .collect();
    let list = serde_json::from_value(json!({"generation": 1, "modules": modules})).unwrap();
    ModuleNames::from_catalog(&list)
}

fn everywhere() -> DraftKey {
    DraftKey::new(MODULE, Level::User)
}

fn recording(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/route-account-choices-v1")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The recorded success body, `{"result": …}`, as Routing sent it.
fn body(name: &str) -> Vec<u8> {
    serde_json::to_vec(&recording(name)["reply"]).unwrap()
}

/// The recorded refusal, as the call would have failed with it.
fn refusal(name: &str) -> Failure {
    let error =
        CallError::Module(serde_json::from_value(recording(name)["refusal"].clone()).unwrap());
    Failure::of_call(&error)
}

/// The accounts a recorded reply to `query` lists, as a window names them.
fn listed(query: Query, name: &str) -> Arc<[Position]> {
    positions(&query.reply(&body(name)).unwrap()).into()
}

/// Window `number` showing the draft of [`everywhere`], on the order at
/// `path` when there is one.
fn window(number: u64, path: Option<&str>) -> WindowDemand {
    WindowDemand {
        window: Owner(number),
        looks_only: false,
        shown: true,
        key: Some(everywhere()),
        opened_from: None,
        key_row: None,
        level_menu: false,
        model_offers: None,
        model_names: Vec::new(),
        unnamed_projects: false,
        searched: Vec::new(),
        searching: false,
        checking: false,
        budgets: false,
        budgets_key: None,
        level_key: None,
        account_order: None,
    }
    .with_account_order(path)
}

/// The Settings driver with its requests kept for the test, over a link
/// numbered 1, with [`MODULE`] the routing provider.
struct Bench {
    driver: Driver,
    data: Data,
}

fn bench() -> Bench {
    let mut data = Data::new(Link::Connected {
        modules: 1,
        ready: 1,
    });
    data.sign_ins_transport_epoch = Some(1);
    data.apply_module_names(catalog(&[(MODULE, true)]));
    Bench {
        driver: Driver {
            calls: Some(Vec::new()),
            now: Some(Instant::now()),
            ..Driver::default()
        },
        data,
    }
}

impl Bench {
    /// One Settings poll with `windows` open; the account reads it sent.
    fn poll(&mut self, windows: Vec<WindowDemand>) -> Vec<Call> {
        self.driver.poll(None, &mut self.data, Demand::of(windows));
        std::mem::take(self.driver.calls.as_mut().unwrap())
            .into_iter()
            .filter_map(|request| match request {
                Request::AccountChoices(call) => Some(call),
                _ => None,
            })
            .collect()
    }

    /// The one account read a poll with `windows` sent.
    fn poll_one(&mut self, windows: Vec<WindowDemand>) -> Call {
        let mut calls = self.poll(windows);
        assert_eq!(calls.len(), 1, "one read: {calls:?}");
        calls.remove(0)
    }

    fn reads(&self) -> &Reads {
        &Shown::peek(&self.data.settings_reads).accounts
    }

    fn visit(&self, number: u64) -> Option<&Visit> {
        self.reads().visits.get(&Owner(number))
    }

    fn inventory(&self, number: u64) -> &Inventory {
        &self.visit(number).expect("a visit").inventory
    }

    fn named(&self, number: u64) -> Option<&[Position]> {
        self.visit(number).expect("a visit").named.as_deref()
    }

    /// The person opens Add account, or presses Try again, in window
    /// `number` on the order at `path`.
    fn ask(&mut self, number: u64, path: &str) -> bool {
        Shown::quiet(&mut self.data.settings_reads)
            .accounts
            .ask(Owner(number), &everywhere(), path)
    }

    /// Answers `call` as `answered_by` would, with a recorded success body
    /// or a failure.
    fn answer(&mut self, call: &Call, answered_by: &str, reply: Result<&[u8], Failure>) {
        answer(&mut self.data, call, answered_by, reply);
    }
}

/// The order every provider inherits reads every provider with `{}`, and a
/// provider's own order reads only that provider, named exactly as its
/// pointer names it. The params are the recorded requests' params, byte
/// for byte, and each read carries the draft, the order, the connection,
/// the catalog version and its own visit and request numbers.
#[test]
fn account_reads_ask_for_the_orders_own_providers_with_their_stamp() {
    let mut b = bench();
    let call = b.poll_one(vec![window(1, Some(GLOBAL))]);
    assert_eq!(call.window, Owner(1));
    assert_eq!(call.page.key, everywhere());
    assert_eq!(call.page.path, GLOBAL);
    assert_eq!(call.page.provider, None);
    assert_eq!(call.stamp.epoch, Some(1));
    assert_eq!(call.stamp.names, Shown::version(&b.data.module_names));
    assert_eq!(call.visit, b.visit(1).unwrap().id);
    assert!(call.stamp.request > call.visit);
    let params = serde_json::to_vec(&call.page.query()).unwrap();
    assert_eq!(params, b"{}");
    assert_eq!(
        serde_json::from_slice::<Value>(&params).unwrap(),
        recording("every-provider.json")["request"]["params"]
    );
    assert_eq!(b.inventory(1), &Inventory::Loading);

    let mut b = bench();
    let call = b.poll_one(vec![window(1, Some(ANTHROPIC))]);
    assert_eq!(call.page.provider.as_deref(), Some("anthropic"));
    let params = serde_json::to_vec(&call.page.query()).unwrap();
    assert_eq!(params, br#"{"provider":"anthropic"}"#);
    assert_eq!(
        serde_json::from_slice::<Value>(&params).unwrap(),
        recording("provider-filter.json")["request"]["params"]
    );

    let escaped = Page::of(everywhere(), "/providers/a~1b~0c/accounts/order").unwrap();
    assert_eq!(escaped.provider.as_deref(), Some("a/b~c"));
    for path in [
        "/accounts/strategy",
        "/providers/anthropic/accounts/strategy",
        "/providers//accounts/order",
        "/providers/ /accounts/order",
        "/providers/a/b/accounts/order",
        "/accounts/order/0",
    ] {
        assert_eq!(Page::of(everywhere(), path), None, "{path}");
    }
}

/// A visit reads once as it begins; polling again sends nothing. Opening
/// Add account or Try again reads again, unless a read is out, and each
/// read has a request number no earlier one had.
#[test]
fn account_reads_go_out_once_per_visit_and_again_only_when_asked() {
    let mut b = bench();
    let here = || vec![window(1, Some(GLOBAL))];
    let first = b.poll_one(here());
    for _ in 0..3 {
        assert!(b.poll(here()).is_empty(), "one read per visit");
    }
    assert!(!b.ask(1, GLOBAL), "a read is out");
    assert!(b.poll(here()).is_empty());
    b.answer(&first, MODULE, Ok(&body("every-provider.json")));
    assert!(b.poll(here()).is_empty(), "an answer doesn't read again");
    assert!(!b.ask(1, ANTHROPIC), "not the order the window shows");
    assert!(!b.ask(2, GLOBAL), "no visit in that window");
    assert!(b.ask(1, GLOBAL));
    let second = b.poll_one(here());
    assert_eq!(second.visit, first.visit, "the same visit");
    assert!(second.stamp.request > first.stamp.request);
    assert_eq!(b.inventory(1), &Inventory::Loading);
    assert!(b.poll(here()).is_empty());
}

/// A read goes out only from a window the person uses, on an order page of
/// the module that is the routing provider now. A module that only declares
/// the role, while two claim it, reads nothing; a window a script drives or
/// a picture is drawn from reads nothing, and its picker has no list. A
/// visit that began before its module became the provider reads once it
/// is.
#[test]
fn account_reads_wait_for_the_routing_provider_and_a_window_the_person_uses() {
    let mut b = bench();
    b.data
        .apply_module_names(catalog(&[(MODULE, true), (OTHER, true)]));
    let here = || vec![window(1, Some(GLOBAL))];
    assert!(b.poll(here()).is_empty(), "two claim routing");
    b.data
        .apply_module_names(catalog(&[(MODULE, false), (OTHER, true)]));
    assert!(b.poll(here()).is_empty(), "another module routes");
    b.data.apply_module_names(ModuleNames::default());
    assert!(b.poll(here()).is_empty(), "no catalog");
    assert_eq!(b.inventory(1), &Inventory::Failed);
    b.data.apply_module_names(catalog(&[(MODULE, true)]));
    let call = b.poll_one(here());
    assert_eq!(call.page.key.module_id, MODULE);
    assert!(b.poll(here()).is_empty());

    let mut b = bench();
    let looking = WindowDemand {
        looks_only: true,
        ..window(1, Some(GLOBAL))
    };
    assert!(b.poll(vec![looking]).is_empty(), "a window that only looks");
    assert_eq!(b.inventory(1), &Inventory::Failed);
    assert!(b.named(1).is_none());

    let mut b = bench();
    assert!(b.poll(vec![window(1, None)]).is_empty(), "no order shown");
    assert!(
        b.poll(vec![window(1, Some("/accounts/strategy"))])
            .is_empty()
    );
    let hidden = WindowDemand {
        shown: false,
        ..window(1, Some(GLOBAL))
    };
    assert!(b.poll(vec![hidden]).is_empty(), "Settings isn't shown");
    let other = WindowDemand {
        key: Some(DraftKey::new(OTHER, Level::User)),
        ..window(1, Some(GLOBAL))
    };
    assert!(b.poll(vec![other]).is_empty(), "not the provider's draft");
    assert!(b.reads().visits.values().all(|visit| !visit.reading()));
}

/// A good reply lists its accounts and names the order's entries. A later
/// refresh that fails leaves the picker without a list but keeps the names
/// for the rest of the visit; the next visit to the same order starts
/// without names and reads again.
#[test]
fn account_reads_keep_a_good_replys_names_through_a_failed_refresh() {
    let mut b = bench();
    let here = || vec![window(1, Some(GLOBAL))];
    let first = b.poll_one(here());
    assert!(b.named(1).is_none(), "no names before an answer");
    b.answer(&first, MODULE, Ok(&body("every-provider.json")));
    let expected = listed(Query::every_provider(), "every-provider.json");
    assert_eq!(
        b.inventory(1),
        &Inventory::Listed {
            request: first.stamp.request,
            epoch: Some(1),
            positions: expected.clone(),
        }
    );
    assert_eq!(b.named(1), Some(&expected[..]));

    assert!(b.ask(1, GLOBAL));
    let refresh = b.poll_one(here());
    assert_eq!(b.inventory(1), &Inventory::Loading);
    assert_eq!(b.named(1), Some(&expected[..]), "names stay while it reads");
    b.answer(&refresh, MODULE, Err(refusal("not-ready.json")));
    assert_eq!(b.inventory(1), &Inventory::Failed);
    assert_eq!(b.named(1), Some(&expected[..]), "names outlast a failure");

    assert!(b.ask(1, GLOBAL), "Try again");
    let again = b.poll_one(here());
    b.answer(&again, MODULE, Err(refusal("agent-scoped-refused.json")));
    assert_eq!(b.inventory(1), &Inventory::Failed);
    assert_eq!(b.named(1), Some(&expected[..]));

    let visit = b.visit(1).unwrap().id;
    assert!(b.poll(vec![window(1, None)]).is_empty());
    assert!(b.visit(1).is_none(), "leaving ends the visit");
    let back = b.poll_one(here());
    assert!(back.visit > visit, "a new visit");
    assert!(b.named(1).is_none(), "a new visit starts without names");
    assert_eq!(b.inventory(1), &Inventory::Loading);
}

/// A provider's own order lists the recorded accounts of that provider
/// alone, and an empty reply is an answer, not a failure.
#[test]
fn account_reads_list_a_providers_recorded_accounts() {
    let mut b = bench();
    let call = b.poll_one(vec![window(1, Some(ANTHROPIC))]);
    b.answer(&call, MODULE, Ok(&body("provider-filter.json")));
    let expected = listed(Query::provider("anthropic"), "provider-filter.json");
    assert_eq!(b.named(1), Some(&expected[..]));
    assert!(
        matches!(b.inventory(1), Inventory::Listed { positions, .. } if *positions == expected)
    );

    let mut b = bench();
    let path = "/providers/example-missing/accounts/order";
    let call = b.poll_one(vec![window(1, Some(path))]);
    b.answer(&call, MODULE, Ok(&body("unknown-provider.json")));
    assert!(
        matches!(b.inventory(1), Inventory::Listed { positions, .. } if positions.is_empty()),
        "{:?}",
        b.inventory(1)
    );
}

/// A reply from a module other than the page's own fails the read, even
/// while the window's catalog still names the page's module the provider:
/// the call found another provider when it went out.
#[test]
fn account_reads_refuse_a_reply_from_another_module() {
    let mut b = bench();
    let call = b.poll_one(vec![window(1, Some(GLOBAL))]);
    assert_eq!(b.data.module_names.routing(), Some(MODULE));
    b.answer(&call, OTHER, Ok(&body("every-provider.json")));
    assert_eq!(
        b.data.module_names.routing(),
        Some(MODULE),
        "catalog still at A"
    );
    assert_eq!(b.inventory(1), &Inventory::Failed);
    assert!(b.named(1).is_none(), "nothing named from another module");
    assert!(b.poll(vec![window(1, Some(GLOBAL))]).is_empty());
}

/// An answer to an earlier visit, or to an earlier request of the same
/// visit, good or failed, never replaces the list, never names entries and
/// never ends a newer read.
#[test]
fn account_reads_ignore_answers_to_superseded_visits_and_requests() {
    let mut b = bench();
    let here = || vec![window(1, Some(GLOBAL))];
    let old = b.poll_one(here());
    b.poll(vec![window(1, None)]);
    let new = b.poll_one(here());
    assert_ne!(new.visit, old.visit);
    assert_eq!(new.page, old.page, "the identical page");

    b.answer(&old, MODULE, Ok(&body("every-provider.json")));
    b.answer(&old, MODULE, Err(Failure::Unreachable));
    assert_eq!(
        b.inventory(1),
        &Inventory::Loading,
        "the newer read is still out"
    );
    assert!(b.named(1).is_none());
    assert!(b.visit(1).unwrap().reading());

    b.answer(&new, MODULE, Ok(&body("paired-app.json")));
    let fresh = b.inventory(1).clone();
    let names = b.named(1).map(<[Position]>::to_vec);
    assert!(matches!(fresh, Inventory::Listed { request, .. } if request == new.stamp.request));
    b.answer(&old, MODULE, Ok(&body("every-provider.json")));
    b.answer(&old, MODULE, Err(Failure::Unreachable));
    b.answer(&new, MODULE, Err(Failure::Unreachable));
    assert_eq!(b.inventory(1), &fresh, "neither replaces the newer list");
    assert_eq!(b.named(1).map(<[Position]>::to_vec), names);

    assert!(b.ask(1, GLOBAL));
    let latest = b.poll_one(here());
    b.answer(&new, MODULE, Ok(&body("every-provider.json")));
    b.answer(&new, MODULE, Err(Failure::Unreachable));
    assert_eq!(
        b.inventory(1),
        &Inventory::Loading,
        "the refresh is still out"
    );
    assert!(b.visit(1).unwrap().reading());
    b.answer(&latest, MODULE, Ok(&body("every-provider.json")));
    assert!(
        matches!(b.inventory(1), Inventory::Listed { request, .. } if *request == latest.stamp.request)
    );
}

/// A read out while the window's catalog changes, while the connection
/// changes, or after the page's module stops being the provider fails at
/// the next poll, and its late answer is not taken. A list already taken
/// stops counting once the connection or the provider changed, while its
/// names stay; a catalog change that keeps the provider leaves it.
#[test]
fn account_reads_fail_a_read_whose_catalog_or_connection_changed() {
    let here = || vec![window(1, Some(GLOBAL))];

    let mut b = bench();
    let call = b.poll_one(here());
    b.data
        .apply_module_names(catalog(&[(MODULE, true), ("unrelated", false)]));
    assert!(b.poll(here()).is_empty(), "no read again on its own");
    assert_eq!(b.inventory(1), &Inventory::Failed);
    b.answer(&call, MODULE, Ok(&body("every-provider.json")));
    assert_eq!(
        b.inventory(1),
        &Inventory::Failed,
        "the late answer is refused"
    );
    assert!(b.named(1).is_none());

    let mut b = bench();
    let call = b.poll_one(here());
    b.data.sign_ins_transport_epoch = Some(2);
    b.answer(&call, MODULE, Ok(&body("every-provider.json")));
    assert_eq!(b.inventory(1), &Inventory::Failed, "another connection");
    assert!(b.named(1).is_none());
    assert!(b.ask(1, GLOBAL), "Try again");
    let again = b.poll_one(here());
    assert_eq!(again.stamp.epoch, Some(2));

    let mut b = bench();
    let call = b.poll_one(here());
    b.data
        .apply_module_names(catalog(&[(MODULE, false), (OTHER, true)]));
    assert!(b.poll(here()).is_empty());
    assert_eq!(b.inventory(1), &Inventory::Failed, "the provider moved");
    b.answer(&call, MODULE, Ok(&body("every-provider.json")));
    assert_eq!(b.inventory(1), &Inventory::Failed);

    // The page stands while the modules are listed again: the visit goes on,
    // its rows keep their names, and it reads once the provider is back.
    let mut b = bench();
    let call = b.poll_one(here());
    b.answer(&call, MODULE, Ok(&body("every-provider.json")));
    let visit = b.visit(1).unwrap().id;
    Shown::apply(&mut b.data.module_names, ModuleNames::forget_providers);
    assert!(b.poll(here()).is_empty());
    assert!(b.named(1).is_some());
    b.data.apply_module_names(catalog(&[(MODULE, true)]));
    let again = b.poll_one(here());
    assert_eq!(again.visit, visit);
    assert!(b.named(1).is_some());

    let mut b = bench();
    let call = b.poll_one(here());
    b.answer(&call, MODULE, Ok(&body("every-provider.json")));
    let names = b.named(1).map(<[Position]>::to_vec);
    b.data
        .apply_module_names(catalog(&[(MODULE, true), ("unrelated", false)]));
    assert!(b.poll(here()).is_empty());
    assert!(
        matches!(b.inventory(1), Inventory::Listed { .. }),
        "the same provider over the same connection"
    );
    b.data.sign_ins_transport_epoch = Some(2);
    assert!(b.poll(here()).is_empty());
    assert_eq!(b.inventory(1), &Inventory::Failed, "another connection");
    assert_eq!(b.named(1).map(<[Position]>::to_vec), names, "names stay");
}

/// Two windows on the same order keep their own visits, reads and lists:
/// an answer for one leaves the other waiting, and a window that closes
/// takes its visit with it, so its late answer lands nowhere.
#[test]
fn account_reads_keep_each_windows_visit_apart() {
    let mut b = bench();
    let both = || vec![window(1, Some(GLOBAL)), window(2, Some(GLOBAL))];
    let calls = b.poll(both());
    assert_eq!(calls.len(), 2);
    let (one, two) = (&calls[0], &calls[1]);
    assert_eq!((one.window, two.window), (Owner(1), Owner(2)));
    assert_ne!(one.visit, two.visit);
    assert_ne!(one.stamp.request, two.stamp.request);

    b.answer(one, MODULE, Ok(&body("every-provider.json")));
    assert!(matches!(b.inventory(1), Inventory::Listed { .. }));
    assert_eq!(b.inventory(2), &Inventory::Loading);
    assert!(b.named(2).is_none());

    let mut crossed = two.clone();
    crossed.window = Owner(1);
    b.answer(&crossed, MODULE, Err(Failure::Unreachable));
    assert!(
        matches!(b.inventory(1), Inventory::Listed { .. }),
        "another window's read never lands here"
    );

    assert!(b.poll(vec![window(1, Some(GLOBAL))]).is_empty());
    assert!(b.visit(2).is_none(), "the closed window's visit ended");
    b.answer(two, MODULE, Ok(&body("every-provider.json")));
    assert!(b.visit(2).is_none());
    assert!(b.poll(both()).len() == 1, "a window that opens anew reads");
}

/// A malformed reply fails the read like a refusal; the picker has no
/// list, and nothing is named.
#[test]
fn account_reads_fail_a_reply_they_cannot_read() {
    let mut b = bench();
    let call = b.poll_one(vec![window(1, Some(GLOBAL))]);
    let mut recorded = recording("every-provider.json");
    recorded["reply"]["result"]["extra"] = json!(true);
    let bytes = serde_json::to_vec(&recorded["reply"]).unwrap();
    b.answer(&call, MODULE, Ok(&bytes));
    assert_eq!(b.inventory(1), &Inventory::Failed);
    assert!(b.named(1).is_none());
}
