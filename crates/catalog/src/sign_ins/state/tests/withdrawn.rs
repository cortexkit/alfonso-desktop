//! Model Catalog withdraws its list of models and prices: no price from it
//! shows or is saved from until the catalog answers a read again. Played with
//! the catalog's recorded replies, exactly as recorded. They hold OpenAI's
//! plans only, so the second provider is told apart by its reads and by
//! whether it holds an answer.

use subc_client_rs::CallError;

use super::*;
use crate::sign_ins::plans::{NO_PLANS, WITHDRAWN, plan_picker};

const VERIFIED: &str = fixture!("fusiform-plan-prices-trust-v1/verified.json");
const RECOVERED: &str = fixture!("fusiform-plan-prices-trust-v1/recovered.json");
const REFUSED: &str = fixture!("fusiform-plan-prices-trust-v1/withdrawn.json");
const OUTAGE: &str = fixture!("fusiform-plan-prices-trust-v1/unavailable.json");
const CANNOT_REACH: &str = "Model Catalog can’t be reached right now.";

/// A sign-in to each of two providers, each with a plan the person set.
fn rows() -> Vec<Value> {
    vec![
        provider_row("a", "openai", "operator"),
        provider_row("b", "anthropic", "operator"),
    ]
}

fn prices_of(provider: &str) -> ReadKind {
    ReadKind::Prices(provider.into())
}

impl Route {
    fn answer(&mut self, kind: ReadKind, recorded: &str) {
        self.reply(&self.read(kind), serde_json::from_str(recorded).unwrap());
    }

    fn refuse(&mut self, kind: ReadKind, recorded: &str) {
        let error = CallError::Module(serde_json::from_str(recorded).unwrap());
        let effects = self.state.read_reply(&self.read(kind), Err(&error));
        self.effects.extend(effects);
        self.flush();
    }

    /// How many times the provider's prices have been asked for.
    fn asked(&self, provider: &str) -> usize {
        let kind = prices_of(provider);
        self.reads.iter().filter(|read| read.kind == kind).count()
    }

    fn holds(&self, provider: &str) -> bool {
        self.state.price_read(provider).last_good.is_some()
    }

    /// Picks OpenAI's Plus plan for the first row, and says whether that sent
    /// the plan to the vault.
    fn saves_plus(&mut self) -> bool {
        let before = self.writes.len();
        self.state.open_row("a");
        let key = self.state.row_key("a").unwrap();
        assert!(self.state.open_plan_picker(&key));
        self.action(Press::Direct, |s, i| s.pick_plan(&key, Some("plus"), i));
        self.writes.len() > before
    }

    /// The vault says its list changed, and answers the read of it.
    fn list_changes(&mut self) {
        self.notice();
        self.list(rows());
    }

    fn page_opens_again(&mut self) {
        self.action(Press::Direct, |state, input| {
            state.close(Close::Place, input)
        });
        self.effects.extend(self.state.open());
        self.flush();
        self.list(rows());
    }

    fn connection_comes_back(&mut self) {
        self.reconnect();
        self.list(rows());
    }
}

/// Both providers' prices read under the verified list.
fn verified() -> Route {
    let mut route = Route::new();
    route.list(rows());
    route.answer(prices_of("openai"), VERIFIED);
    route.answer(prices_of("anthropic"), VERIFIED);
    route
}

#[test]
fn one_refusal_lets_go_of_every_providers_prices_and_of_the_plan_being_chosen() {
    let mut route = verified();
    let shown = route.state.price_read("openai");
    assert!(shown.confirmed && !shown.withdrawn);
    assert!(shown.last_good.unwrap().iter().any(|p| p.tier == "plus"));
    assert!(!route.state.model_list_withdrawn());
    route.connection_comes_back();
    route.state.open_row("a");
    let key = route.state.row_key("a").unwrap();
    assert!(route.state.open_plan_picker(&key));

    route.refuse(prices_of("anthropic"), REFUSED);
    assert!(route.state.model_list_withdrawn());
    assert_eq!(
        route.state.plan_picker_row(),
        None,
        "the plan chosen from the withdrawn list stayed open"
    );
    for provider in ["openai", "anthropic"] {
        let read = route.state.price_read(provider);
        assert_eq!(read.last_good, None, "{provider}'s old prices stayed");
        assert!(read.withdrawn && !read.confirmed);
        assert_eq!(read.failure, None, "a withdrawal is not an outage");
    }

    // The panel opened again has the sentence and nothing to choose, not
    // even the plan the vault found, which a plan set by hand offers.
    let row = &route.state.rows().unwrap()[0];
    let panel = plan_picker(row, route.state.price_read("openai")).unwrap();
    assert_eq!(panel.withdrawn, Some(WITHDRAWN));
    assert!(panel.plans.is_empty() && !panel.can_set);
    assert_eq!(
        (panel.empty, panel.failure, panel.clear),
        (None, None, None)
    );
    assert!(!route.saves_plus());
    assert!(route.state.open_plan_picker(&key));
    route.action(Press::Direct, |s, i| s.pick_plan(&key, None, i));
    assert!(route.writes.is_empty());

    // A second refusal is no news: a panel opened since stays open.
    assert!(route.state.open_plan_picker(&key));
    route.list_changes();
    route.refuse(prices_of("openai"), REFUSED);
    assert_eq!(route.state.plan_picker_row(), Some("a"));
}

#[test]
fn a_success_asked_for_before_the_withdrawal_brings_no_price_back() {
    let mut route = Route::new();
    route.list(rows());
    let delayed = [
        prices_of("openai"),
        ReadKind::ProviderName("openai".into()),
        ReadKind::ProviderName("anthropic".into()),
    ]
    .map(|kind| route.read(kind));
    route.refuse(prices_of("anthropic"), REFUSED);
    for read in &delayed {
        let body = match read.kind {
            ReadKind::Prices(_) => serde_json::from_str(VERIFIED).unwrap(),
            _ => catalog("Late"),
        };
        route.reply(read, body);
        assert!(route.state.model_list_withdrawn(), "{:?}", read.kind);
        assert!(!route.holds("openai"));
    }
    assert!(!route.saves_plus());
}

#[test]
fn a_withdrawn_list_is_asked_for_again_at_every_chance_and_never_in_between() {
    let mut route = verified();
    route.connection_comes_back();
    route.refuse(prices_of("openai"), REFUSED);
    type Chance<'a> = (&'a str, fn(&mut Route));
    let chances: [Chance<'_>; 3] = [
        ("the vault's list changing", Route::list_changes),
        ("the page opening", Route::page_opens_again),
        ("the connection coming back", Route::connection_comes_back),
    ];
    // Twice round, once answered with a refusal and once with an outage:
    // neither may use up the next chance.
    for (reply, words) in [(REFUSED, "a refusal"), (OUTAGE, "an outage")] {
        for (chance, happens) in chances {
            for provider in ["openai", "anthropic"] {
                let before = route.asked(provider);
                happens(&mut route);
                assert_eq!(
                    route.asked(provider),
                    before + 1,
                    "{chance} did not read {provider}'s prices once"
                );
                // A read still on its way is not asked for twice.
                route.list_changes();
                assert_eq!(route.asked(provider), before + 1);
                for provider in ["openai", "anthropic"] {
                    route.refuse(prices_of(provider), reply);
                }
                assert_eq!(route.asked(provider), before + 1, "asked after {words}");
                assert!(route.state.model_list_withdrawn(), "{chance}, {words}");
                assert_eq!(route.state.price_read(provider).failure, None);
            }
        }
    }
}

#[test]
fn the_next_answer_trusts_the_list_again_and_reads_the_other_providers() {
    let mut route = verified();
    route.connection_comes_back();
    route.refuse(prices_of("openai"), REFUSED);
    route.list_changes();
    // Another provider's read is refused in the same round, just before the
    // catalog has its new list.
    route.refuse(prices_of("anthropic"), REFUSED);
    let asked = route.asked("anthropic");
    route.answer(prices_of("openai"), RECOVERED);
    assert!(!route.state.model_list_withdrawn());
    assert_eq!(
        route.asked("anthropic"),
        asked + 1,
        "the provider the withdrawal left without prices was not read again"
    );
    route.answer(prices_of("anthropic"), RECOVERED);
    assert_eq!(route.asked("anthropic"), asked + 1);
    assert!(route.holds("anthropic"));
    assert!(route.saves_plus());
    assert_eq!(
        route.writes[0].2["params"],
        json!({"op":"admin.set_plan","v":2,"credential_id":"a","plan_tier":"plus"})
    );
}

#[test]
fn a_refused_name_read_is_a_withdrawal_too_and_an_answered_one_ends_it() {
    let mut route = verified();
    let name = ReadKind::ProviderName("openai".into());
    route.refuse(name.clone(), REFUSED);
    assert!(route.state.model_list_withdrawn());
    assert!(!route.holds("openai"));
    assert_eq!(
        route.state.catalog_failure("openai"),
        None,
        "a refusal about trust was called an outage"
    );
    route.list_changes();
    let body = catalog("OpenAI");
    route.reply(&route.read(name), body);
    assert!(!route.state.model_list_withdrawn());
    assert_eq!(route.state.catalog_name("openai"), Some("OpenAI"));
}

#[test]
fn an_outage_keeps_prices_in_sight_but_saves_no_plan_until_a_read_confirms_them() {
    let mut route = verified();
    route.connection_comes_back();
    route.refuse(prices_of("openai"), OUTAGE);
    route.answer(prices_of("anthropic"), VERIFIED);
    let read = route.state.price_read("openai");
    assert!(
        !route.state.model_list_withdrawn(),
        "an outage is not a withdrawal"
    );
    assert!(read.last_good.unwrap().iter().any(|p| p.tier == "plus"));
    assert_eq!(read.failure, Some(CANNOT_REACH));
    assert!(!read.confirmed);
    assert!(!route.saves_plus(), "saved from prices no read confirmed");

    // The next read under way takes the sentence away, but confirms nothing.
    route.page_opens_again();
    let read = route.state.price_read("openai");
    assert_eq!((read.failure, read.confirmed), (None, false));
    assert!(!route.saves_plus());
    route.answer(prices_of("openai"), VERIFIED);
    assert!(route.saves_plus());
}

#[test]
fn an_outage_after_a_withdrawal_does_not_end_it() {
    let mut route = verified();
    route.connection_comes_back();
    route.refuse(prices_of("openai"), REFUSED);
    route.list_changes();
    for provider in ["openai", "anthropic"] {
        route.refuse(prices_of(provider), OUTAGE);
    }
    let read = route.state.price_read("openai");
    assert!(read.withdrawn);
    assert_eq!((read.last_good, read.failure), (None, None));
    route.list_changes();
    route.answer(prices_of("openai"), RECOVERED);
    assert!(route.saves_plus());
}

#[test]
fn prices_from_an_earlier_list_are_read_again_before_a_plan_is_saved_from_them() {
    let mut route = verified();
    route.connection_comes_back();
    route.answer(prices_of("openai"), VERIFIED);
    let asked = route.asked("openai");
    route.answer(prices_of("anthropic"), RECOVERED);
    assert_eq!(
        route.asked("openai"),
        asked + 1,
        "the older prices were kept"
    );
    assert!(route.holds("openai"), "they still show meanwhile");
    assert!(!route.saves_plus(), "saved from an earlier list");

    // The page closed before that read ended: a failure leaves the older
    // prices unusable, and the next opening asks again.
    route.refuse(prices_of("openai"), OUTAGE);
    assert!(!route.saves_plus());
    route.page_opens_again();
    assert_eq!(route.asked("openai"), asked + 2);
    let anthropic = route.asked("anthropic");
    route.answer(prices_of("openai"), RECOVERED);
    assert_eq!(
        route.asked("anthropic"),
        anthropic,
        "both hold the same list"
    );
    assert!(route.saves_plus());
}

#[test]
fn providers_that_never_agree_on_a_list_do_not_ask_for_each_other_for_ever() {
    let mut route = Route::new();
    route.list(rows());
    let mut answered = 0;
    let mut waiting: Vec<_> = ["openai", "anthropic"].map(prices_of).into();
    while let Some(kind) = waiting.pop() {
        answered += 1;
        assert!(answered <= 6, "the two providers keep asking");
        let before = route.reads.len();
        let list = if kind == prices_of("openai") {
            VERIFIED
        } else {
            RECOVERED
        };
        route.answer(kind, list);
        waiting.extend(route.reads[before..].iter().map(|read| read.kind.clone()));
    }
    // One of them is left older than the other. The next chance asks again.
    let confirmed = ["openai", "anthropic"].map(|p| route.state.price_read(p).confirmed);
    assert_eq!(confirmed.iter().filter(|confirmed| **confirmed).count(), 1);
    let before = route.reads.len();
    route.list_changes();
    assert!(
        route.reads[before..]
            .iter()
            .any(|read| matches!(read.kind, ReadKind::Prices(_)))
    );
}

/// An older Model Catalog's replies name no list, so nothing is read again
/// for them and a plan is saved from them as before.
#[test]
fn a_reply_that_names_no_list_is_used_as_before() {
    let served: Value =
        serde_json::from_str(fixture!("fusiform-plan-prices/served-payloads.json")).unwrap();
    let older = served["plan.prices — Pro 200 Sol Ultrafast"]["response"].clone();
    assert!(older.get("trust_id").is_none());
    let older = older.to_string();
    let mut route = Route::new();
    route.list(rows());
    route.answer(prices_of("anthropic"), VERIFIED);
    route.answer(prices_of("openai"), &older);
    assert_eq!((route.asked("openai"), route.asked("anthropic")), (1, 1));
    assert!(route.state.price_read("anthropic").confirmed);
    let row = &route.state.rows().unwrap()[1];
    let panel = plan_picker(row, route.state.price_read("anthropic")).unwrap();
    assert_eq!((panel.empty, panel.withdrawn), (Some(NO_PLANS), None));
    assert!(route.saves_plus());
}
