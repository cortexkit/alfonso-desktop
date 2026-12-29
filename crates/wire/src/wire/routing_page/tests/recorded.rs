//! Every reply AI Model Routing recorded from its real handler for the page
//! (`fixtures/route-settings-page-v1.1/`), and the requests that got them.

use std::collections::BTreeMap;

use subc_client_rs::CallError;

use super::*;

/// The page and the simulation with the rules for a new customer.
const NEW_RULES: &str = fixture!("route-settings-page-v1.2/page.json");
const NEW_SIMULATION: &str = fixture!("route-settings-page-v1.2/simulate.json");
const PAGES: &str = fixture!("route-settings-page-v1.1/page.json");
const SIMULATIONS: &str = fixture!("route-settings-page-v1.1/simulate.json");
const PAID_CHOICE: &str = fixture!("route-settings-page-v1.1/paid-choice.json");
const NEW_COMPUTER: &str = fixture!("route-settings-page-v1.4/page.json");
const CLASSIFICATION: &str = fixture!("route-settings-page-v1.5/page.json");
const CLASSIFICATION_SIMULATION: &str = fixture!("route-settings-page-v1.5/simulate.json");
const LATER: &str = fixture!("route-settings-page-v1.6-pretag/page.json");
const LATER_SIMULATION: &str = fixture!("route-settings-page-v1.6-pretag/simulate.json");
const REFUSALS: &str = fixture!("route-settings-page-v1.1/refusals.json");

#[derive(serde::Deserialize)]
struct Recorded {
    request: Value,
    reply: Value,
}

fn recorded(text: &str) -> BTreeMap<String, Recorded> {
    serde_json::from_str(text).unwrap()
}

/// Each reply is read whole, and no code in it is new to the app. A new one
/// would be read too, but shown in general words.
fn known(name: &str, read: &impl std::fmt::Debug) {
    let read = format!("{read:?}");
    assert!(!read.contains("Unknown(\""), "{name}: {read}");
}

#[test]
fn every_recorded_page_is_read_with_all_its_rows() {
    let pages = recorded(PAGES);
    assert_eq!(pages.len(), 11);
    for (name, Recorded { request, reply }) in &pages {
        assert_eq!(request["method"], "route.settings_page", "{name}");
        let served = &reply["result"];
        let page =
            page_reply(reply.to_string().as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        known(name, &page);
        for (rows, member) in [
            (page.tasks.len(), "tasks"),
            (page.plans.len(), "plans"),
            (page.models.len(), "models"),
            (page.notices.len(), "notices"),
        ] {
            assert_eq!(
                Some(rows),
                served[member].as_array().map(Vec::len),
                "{name}: {member}"
            );
        }
        assert_eq!(page.edits.is_empty(), page.changes.is_none(), "{name}");
        assert_eq!(page.paid_keys, None, "{name}");
        // What the page sends back is what routing gave it.
        let draft = serde_json::to_value(page.draft()).unwrap();
        assert_eq!(draft["base"], served["base"], "{name}");
        assert_eq!(draft["edits"], served["edits"], "{name}");
    }
}

/// A new customer's first pages: no settings file, so no digest of one.
#[test]
fn a_new_computers_page_is_read_and_its_missing_digest_sent_back() {
    let pages = recorded(NEW_COMPUTER);
    assert_eq!(pages.len(), 3);
    let read = |name: &str| {
        let served = &pages[name].reply;
        let page =
            page_reply(served.to_string().as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        known(name, &page);
        assert_eq!(page.base.digest, None, "{name}");
        let draft = serde_json::to_value(page.draft()).unwrap();
        assert_eq!(draft["base"], served["result"]["base"], "{name}");
        page
    };
    let waiting = read("no-model-list-yet");
    assert_eq!(waiting.catalog.state, CatalogState::NotLoaded);
    assert!(read("no-login").plans.is_empty());
    let paid = read("one-paid-key")
        .paid_choice
        .expect("the key is asked about");
    assert_eq!(paid.plans.len(), 1);

    // Left out, it would be a page this app doesn't understand.
    let mut without = pages["no-login"].reply.clone();
    let base = without["result"]["base"].as_object_mut().unwrap();
    base.remove("digest");
    assert!(page_reply(without.to_string().as_bytes()).is_err());
}

#[test]
fn the_recorded_question_about_a_paid_key_and_its_answers_are_read() {
    let cases = recorded(PAID_CHOICE);
    assert_eq!(cases.len(), 5);
    let read = |name: &str| {
        let page = page_reply(cases[name].reply.to_string().as_bytes())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        known(name, &page);
        page
    };
    let open = |plan: &str, jobs_refused| {
        Some(PaidChoice {
            plans: vec![UndecidedPlan {
                id: plan.into(),
                locked: None,
            }],
            jobs_refused,
        })
    };
    assert_eq!(read("open").paid_choice, open("example-ai", true));
    assert_eq!(
        read("second-key-after-a-saved-yes").paid_choice,
        open("example-lab", false)
    );
    for (name, on, kind) in [
        ("after-yes", true, "paid_automatic"),
        ("after-no", false, "paid_choice"),
    ] {
        // The question is answered in the settings the reply describes.
        let page = read(name);
        assert_eq!(page.paid_choice, None, "{name}");
        let changes = page.changes.as_ref().unwrap();
        let [setting] = &changes.settings[..] else {
            panic!("{name}: one setting changes");
        };
        assert_eq!(setting.kind(), Some(kind), "{name}");
        assert_eq!(setting.plan(), Some("example-ai"), "{name}");
        assert_eq!(setting.after(), Some(&json!(on)), "{name}");
        assert_eq!(changes.rules.len(), if on { 6 } else { 0 }, "{name}");
        assert!(changes.rules.iter().all(RuleChange::starts_automatic));
        // The recorded request is the one the app sends.
        let query = PageQuery::Change {
            draft: Draft {
                base: page.base.clone(),
                edits: Edits::default(),
            },
            change: AskedChange::Own(Change::PaidChoice {
                plan: "example-ai".into(),
                on,
            }),
        };
        let (_, _, body) = query.request();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            cases[name].request,
            "{name}"
        );
    }
}

#[test]
fn every_recorded_simulation_is_read() {
    let simulations = recorded(SIMULATIONS);
    assert_eq!(simulations.len(), 6);
    for (name, Recorded { request, reply }) in &simulations {
        assert_eq!(request["method"], "route.settings_simulate", "{name}");
        let read = simulation_reply(reply.to_string().as_bytes())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        known(name, &read);
        assert!(
            read.refused
                .as_ref()
                .is_none_or(|refused| refused.resets_at_ms.is_none()),
            "{name}"
        );
    }
}

#[test]
fn every_recorded_refusal_says_what_the_page_needs_from_it() {
    let refusals = recorded(REFUSALS);
    let read = |name: &str| {
        let reply = refusals[name].reply.clone();
        Failure::of_call(&CallError::Module(serde_json::from_value(reply).unwrap()))
    };
    assert_eq!(refusals.len(), 4);
    let served = &refusals["settings_changed"].reply["detail"]["base"];
    let Failure::SettingsChanged(Some(base)) = read("settings_changed") else {
        panic!("the settings now are named");
    };
    assert_eq!(&serde_json::to_value(base).unwrap(), served);
    let Failure::InvalidChange(Some(reason)) = read("invalid_change") else {
        panic!("the reason is named");
    };
    assert_eq!(reason.code(), "unknown_model");
    assert_eq!(
        read("invalid_edits"),
        Failure::Refused("invalid_edits".into())
    );
    assert_eq!(
        read("routing_not_ready"),
        Failure::Refused("routing_not_ready".into())
    );
}

/// The setting for when a paid key is used and the time a refusal gives for
/// quota coming back, read from the recordings that first carried them, and
/// the click that changes it sent back in the recorded shape.
#[test]
fn paid_keys_and_the_quota_reset_time_are_read_from_their_recordings() {
    let pages = recorded(NEW_RULES);
    let page = |name: &str| page_reply(pages[name].reply.to_string().as_bytes()).unwrap();
    let builtin = page("built-in");
    let setting = builtin.paid_keys.as_ref().unwrap();
    assert_eq!(setting.value, PaidKey::AfterPlans);
    assert_eq!(setting.source.from, SourceKind::BuiltIn);
    assert_eq!(setting.options, [PaidKey::AfterPlans, PaidKey::ByPrice]);
    assert_eq!(
        (setting.locked.clone(), setting.min, setting.max),
        (None, None, None)
    );

    let by_price = page("paid-keys-by-price");
    let setting = by_price.paid_keys.as_ref().unwrap();
    assert_eq!(
        (setting.value.clone(), setting.source.from.clone()),
        (PaidKey::ByPrice, SourceKind::Own)
    );
    assert_eq!(setting.options, [PaidKey::AfterPlans, PaidKey::ByPrice]);
    let [row] = &by_price.changes.as_ref().unwrap().settings[..] else {
        panic!("one setting changes");
    };
    assert_eq!(row.kind(), Some("paid_keys"));
    assert_eq!(row.before(), Some(&json!("after_plans")));
    assert_eq!(row.after(), Some(&json!("by_price")));
    assert_eq!((row.task(), row.plan(), row.class()), (None, None, None));

    // The request that got `paid-keys-by-price` starts from the saved page
    // and asks for the click alone.
    let change = Change::PaidKeys {
        value: PaidKey::ByPrice,
    };
    assert_eq!(
        serde_json::to_value(&change).unwrap(),
        pages["paid-keys-by-price"].request["params"]["change"]
    );
    let query = PageQuery::Change {
        draft: builtin.draft(),
        change: AskedChange::Own(change),
    };
    let (_, _, body) = query.request();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        pages["paid-keys-by-price"].request
    );

    // Null says what leaving the member out says: an older routing that
    // serves no such setting.
    let null = with(&pages["built-in"].reply, "/result/paid_keys", Value::Null);
    let null = page_reply(null.to_string().as_bytes()).unwrap();
    let absent = without(&pages["built-in"].reply, "/result/paid_keys");
    let absent = page_reply(absent.to_string().as_bytes()).unwrap();
    assert_eq!(null.paid_keys, None);
    assert_eq!(null, absent);

    let simulations = recorded(NEW_SIMULATION);
    let served = simulations["out-of-quota-until-reset"].reply.clone();
    let read = simulation_reply(served.to_string().as_bytes()).unwrap();
    assert_eq!(read.pick, None);
    let refused = read.refused.as_ref().unwrap();
    assert_eq!(refused.code, NoPick::OutOfQuota);
    assert_eq!(refused.resets_at_ms, Some(1_800_259_200_000));

    let without_time = without(&served, "/result/refused/resets_at_ms");
    let read = simulation_reply(without_time.to_string().as_bytes()).unwrap();
    assert_eq!(read.refused.unwrap().resets_at_ms, None);
}

/// A page with the setting for keys with a price per use, and models that a
/// person has to name first, is read as before. So is a simulation that says
/// when a used-up plan has quota again.
#[test]
fn the_rules_for_a_new_customer_are_read() {
    let pages = recorded(NEW_RULES);
    assert_eq!(pages.len(), 3);
    for (name, Recorded { reply, .. }) in &pages {
        let page =
            page_reply(reply.to_string().as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        known(name, &page);
        let served = &reply["result"];
        assert_eq!(
            Some(page.models.len()),
            served["models"].as_array().map(Vec::len)
        );
        let draft = serde_json::to_value(page.draft()).unwrap();
        assert_eq!(draft["edits"], served["edits"], "{name}");
    }
    let simulations = recorded(NEW_SIMULATION);
    assert_eq!(simulations.len(), 1);
    for (name, Recorded { reply, .. }) in &simulations {
        let read = simulation_reply(reply.to_string().as_bytes())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        known(name, &read);
    }
}

/// Tasks that small decision models answer carry jobs, difficulties and
/// ranges like other work, and are simulated too. Their cells still name no
/// reach, because those models are graded on another scale.
#[test]
fn classification_jobs_are_read_and_simulated_like_other_work() {
    let pages = recorded(CLASSIFICATION);
    let Recorded { reply, .. } = &pages["classification-jobs"];
    let page = page_reply(reply.to_string().as_bytes()).unwrap();
    known("classification-jobs", &page);
    let served = reply["result"]["tasks"].as_array().unwrap();
    assert_eq!(page.tasks.len(), served.len());
    let mail = page
        .tasks
        .iter()
        .flat_map(|task| &task.children)
        .find(|task| task.id == "broca.classifier.mail")
        .unwrap();
    assert!(mail.ranges.as_ref().is_some_and(|ranges| ranges.len() == 3));

    let simulations = recorded(CLASSIFICATION_SIMULATION);
    assert_eq!(simulations.len(), 2);
    for (name, Recorded { reply, .. }) in &simulations {
        let read = simulation_reply(reply.to_string().as_bytes())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        known(name, &read);
        assert!(read.pick.is_some(), "{name}");
    }
}

/// Speeds set for a plan, and a plan that quick setup couldn't keep a share
/// of free.
#[test]
fn a_plans_own_speed_and_a_plan_that_keeps_nothing_free_are_read() {
    let pages = recorded(LATER);
    assert_eq!(pages.len(), 3);
    let read = |name: &str| {
        let page = page_reply(pages[name].reply.to_string().as_bytes()).unwrap();
        known(name, &page);
        page
    };
    read("classification-jobs");
    let page = read("speed-of-a-plan");
    let speeds: Vec<_> = (page.tasks.iter())
        .filter_map(|task| task.speed.as_ref())
        .collect();
    assert_eq!(speeds.len(), 2);
    for speed in speeds {
        assert_eq!(speed.value, Speed::Standard);
        let [apart] = speed.exceptions.as_slice() else {
            panic!("one exception: {speed:?}")
        };
        assert_eq!(apart.target.plan.as_deref(), Some("openai"));
        assert_eq!(apart.value, Speed::Fast);
    }
    let page = read("keep-free-without-reading");
    let changes = page.changes.unwrap();
    let [left_out] = changes.warnings.as_slice() else {
        panic!("one warning: {:?}", changes.warnings)
    };
    assert_eq!(left_out.code, NoticeCode::KeepFreeLeftOut);
    assert_eq!(left_out.plan.as_deref(), Some("openai"));
    assert_eq!(left_out.left_out(), Some(LeftOutReason::NoQuotaReading));
    for (name, Recorded { reply, .. }) in &recorded(LATER_SIMULATION) {
        let read = simulation_reply(reply.to_string().as_bytes()).unwrap();
        known(name, &read);
    }
}
