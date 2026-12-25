//! Replays Model Catalog's recorded replies from its build with peak-hour
//! prices through every reader this app has for Model Catalog replies.
//!
//! That build adds `rate.<role>.window.peak` facts beside priced token rates
//! (the price inside the provider's peak hours; the plain `rate.<role>` stays
//! the price outside them), a top-level `time_windows` list on `catalog.get`
//! and `catalog.history`, and a `time_window` source on served history eras.
//! Each reader must keep decoding every recorded reply, and must answer the
//! same with the peak facts and the `time_windows` list taken out: a reader
//! that answered differently would be reading a peak price as if it were the
//! plain one. The app never asks for `catalog.history` or `catalog.status`,
//! so those replies have no reader to replay.

use serde_json::Value;

use super::charge_units::{Lookup, decode_reply};
use super::{AttachmentLimits, CatalogPage, ModelEntry, decode_provider_name, key, limits};
use crate::wire::connectors::cost::Unit;
use crate::wire::plans::decode_prices;

/// The cases the build adds for peak-hour prices.
const TIME_WINDOW_CASES: [&str; 6] = [
    "catalog.get — time windows: DeepSeek before its first schedule",
    "catalog.get — time windows: DeepSeek on Saturday 2026-09-05 02:00Z, every-day schedule",
    "catalog.get — time windows: DeepSeek on Saturday 2026-09-12 02:00Z, weekday schedule",
    "catalog.get — time windows: DeepSeek peak rates and both schedules",
    "catalog.get — time windows: Ollama Cloud scoped to its DeepSeek rows",
    "catalog.history — time windows: DeepSeek peak input rate from its first schedule",
];

fn payloads() -> Value {
    serde_json::from_str(fixture!(
        "fusiform-time-windows-pretag/served-payloads.json"
    ))
    .unwrap()
}

/// One recorded call: its case, the request's arguments and the reply.
struct Call<'a> {
    case: &'a str,
    arguments: &'a Value,
    response: &'a Value,
}

/// Every answered call named `name` in `all`, in case order. A case that
/// records several calls holds parallel lists of requests and replies; a
/// refused case holds an `error` instead of a reply and is left out.
fn calls<'a>(all: &'a Value, name: &str) -> Vec<Call<'a>> {
    let mut found = Vec::new();
    for (case, served) in all.as_object().unwrap() {
        let Some(response) = served.get("response") else {
            continue;
        };
        let pairs: Vec<(&Value, &Value)> = match (&served["request"], response) {
            (Value::Array(requests), Value::Array(responses)) => {
                assert_eq!(requests.len(), responses.len(), "{case}");
                requests.iter().zip(responses).collect()
            }
            (request, response) => vec![(request, response)],
        };
        for (request, response) in pairs {
            if request["name"] == name {
                found.push(Call {
                    case,
                    arguments: &request["arguments"],
                    response,
                });
            }
        }
    }
    found
}

/// `response` as an older catalog served it: no `time_windows` list and no
/// fact under a `.window.` selector.
fn without_windows(response: &Value) -> Value {
    let mut older = response.clone();
    if let Some(reply) = older.as_object_mut() {
        reply.remove("time_windows");
    }
    if let Some(models) = older.get_mut("models").and_then(Value::as_object_mut) {
        for facts in models.values_mut().filter_map(Value::as_object_mut) {
            facts.retain(|name, _| !name.contains(".window."));
        }
    }
    older
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn page_entries(response: &Value) -> Result<Vec<(String, ModelEntry)>, serde_json::Error> {
    serde_json::from_value::<CatalogPage>(response.clone()).map(|page| page.entries().collect())
}

/// The replay below means something only if the pinned build really serves
/// what it adds: peak rates beside the plain ones, the `time_windows` list
/// and the `time_window` history source.
#[test]
fn the_pinned_build_serves_peak_rates_time_windows_and_the_history_source() {
    let all = payloads();
    for case in TIME_WINDOW_CASES {
        assert!(all.get(case).is_some(), "missing case {case}");
    }
    let windowed = &all[TIME_WINDOW_CASES[3]]["response"];
    let row = windowed["models"]["deepseek/deepseek-flash"]
        .as_object()
        .unwrap();
    assert_eq!(row["rate.input"]["units"], 150_000_000);
    assert_eq!(row["rate.input.window.peak"]["units"], 300_000_000);
    assert_eq!(windowed["time_windows"].as_array().unwrap().len(), 2);
    assert_eq!(windowed["time_windows"][0]["window"], "peak");

    // Before the first schedule there is no window and no peak price.
    let before = &all[TIME_WINDOW_CASES[0]]["response"];
    assert!(before.get("time_windows").is_none());
    assert_eq!(before, &without_windows(before));

    // A provider-wide read lists the window with the models it covers, and
    // only those rows carry peak prices.
    let ollama = &all[TIME_WINDOW_CASES[4]]["response"];
    assert!(ollama["time_windows"][0]["models"].is_array());
    assert!(
        ollama["models"]["ollama-cloud/deepseek-v4.1-flash"]
            .get("rate.input.window.peak")
            .is_some()
    );
    assert!(
        ollama["models"]["ollama-cloud/kimi-k3"]
            .get("rate.input.window.peak")
            .is_none()
    );

    let history = &all[TIME_WINDOW_CASES[5]]["response"];
    assert_eq!(history["fact_key"], "rate.input.window.peak");
    assert!(
        history["served"]
            .as_array()
            .unwrap()
            .iter()
            .any(|era| era["source"] == "time_window")
    );
    assert!(history["time_windows"].is_array());
}

/// A chat's attachment limits (`limits`) read every named model's reply, and
/// a rate-only reply of a windowed model still finds its row.
#[test]
fn attachment_limits_read_every_served_model_reply_alike_without_windows() {
    let all = payloads();
    let mut read = 0;
    for call in calls(&all, "catalog.get") {
        let Some(model) = call.arguments["model_id"].as_str() else {
            continue;
        };
        let model = key(call.arguments["provider_id"].as_str().unwrap(), model);
        let served = limits(&bytes(call.response), &model)
            .unwrap_or_else(|error| panic!("{}: {error}", call.case));
        let older = limits(&bytes(&without_windows(call.response)), &model).unwrap();
        assert_eq!(served, older, "{}", call.case);
        read += 1;
    }
    assert!(read > 100, "only {read} model replies were read");
    for case in &TIME_WINDOW_CASES[..4] {
        let response = &all[*case]["response"];
        assert_eq!(
            limits(&bytes(response), &key("deepseek", "deepseek-flash"))
                .unwrap()
                .attachments,
            Some(AttachmentLimits::default()),
            "{case}"
        );
    }
}

/// The model list Settings searches (`read_model_catalog`'s pages) decodes
/// every reply, the windowed ones included, to the same entries.
#[test]
fn settings_model_list_reads_every_served_reply_alike_without_windows() {
    let all = payloads();
    let mut read = 0;
    for call in calls(&all, "catalog.get") {
        let served =
            page_entries(call.response).unwrap_or_else(|error| panic!("{}: {error}", call.case));
        let older = page_entries(&without_windows(call.response)).unwrap();
        assert_eq!(served, older, "{}", call.case);
        read += 1;
    }
    assert!(read > 150, "only {read} replies were read");

    let ollama = page_entries(&all[TIME_WINDOW_CASES[4]]["response"]).unwrap();
    assert_eq!(
        ollama
            .iter()
            .map(|(id, entry)| (id.as_str(), entry.provider.as_str(), entry.retired))
            .collect::<Vec<_>>(),
        [
            ("ollama-cloud/deepseek-v4.1-flash", "ollama-cloud", false),
            ("ollama-cloud/kimi-k3", "ollama-cloud", false),
        ]
    );

    // The build serves `time_windows` on each page of a paged read too. The
    // recording holds no paged read of a windowed provider, so the recorded
    // first page is given the DeepSeek windows to show the page still reads.
    let mut page = all["catalog.get — first provider page"]["response"].clone();
    let plain = page_entries(&page).unwrap();
    page["time_windows"] = all[TIME_WINDOW_CASES[3]]["response"]["time_windows"].clone();
    let decoded: CatalogPage = serde_json::from_value(page).unwrap();
    assert_eq!(
        decoded.next_page_token.as_deref(),
        Some("v1-at:0:1000:000-page")
    );
    assert_eq!(decoded.entries().collect::<Vec<_>>(), plain);
}

/// The provider name the Sign-ins page shows (`decode_provider_name`) reads
/// every reply, bare as served and wrapped in `result`, alike without windows.
#[test]
fn provider_name_reads_every_served_reply_alike_without_windows() {
    let all = payloads();
    let mut read = 0;
    for call in calls(&all, "catalog.get") {
        for (served, older) in [
            (call.response.clone(), without_windows(call.response)),
            (
                serde_json::json!({"result": call.response}),
                serde_json::json!({"result": without_windows(call.response)}),
            ),
        ] {
            let name = decode_provider_name(&bytes(&served))
                .unwrap_or_else(|error| panic!("{}: {error}", call.case));
            assert_eq!(
                name,
                decode_provider_name(&bytes(&older)).unwrap(),
                "{}",
                call.case
            );
        }
        read += 1;
    }
    assert!(read > 150, "only {read} replies were read");
}

/// The units a saved key's provider is priced in (`charge_units`) read every
/// reply. A peak price is a token price like the plain one beside it, so it
/// adds no unit and takes none away.
#[test]
fn charge_units_read_every_served_reply_and_count_a_peak_rate_as_tokens() {
    let all = payloads();
    let mut read = 0;
    for call in calls(&all, "catalog.get") {
        let Some(provider) = call.arguments["provider_id"].as_str() else {
            continue;
        };
        let served = decode_reply(provider, Ok(&bytes(call.response)));
        assert!(
            matches!(served, Lookup::Rates(_)),
            "{}: {served:?}",
            call.case
        );
        let older = decode_reply(provider, Ok(&bytes(&without_windows(call.response))));
        assert_eq!(served, older, "{}", call.case);
        read += 1;
    }
    assert!(read > 150, "only {read} replies were read");
    for (case, provider) in [
        (TIME_WINDOW_CASES[0], "deepseek"),
        (TIME_WINDOW_CASES[1], "deepseek"),
        (TIME_WINDOW_CASES[2], "deepseek"),
        (TIME_WINDOW_CASES[3], "deepseek"),
        (TIME_WINDOW_CASES[4], "ollama-cloud"),
    ] {
        let lookup = decode_reply(provider, Ok(&bytes(&all[case]["response"])));
        assert_eq!(
            lookup.units().collect::<Vec<_>>(),
            [Unit::Usd, Unit::Token],
            "{case}"
        );
    }
}

/// The plan picker's prices (`decode_prices`) read every `plan.prices` reply
/// in the same recording; the build changes none of them, and none carries a
/// window.
#[test]
fn plan_prices_read_every_served_reply() {
    let all = payloads();
    let replies = calls(&all, "plan.prices");
    assert_eq!(replies.len(), 11);
    for call in replies {
        assert!(call.response.get("time_windows").is_none(), "{}", call.case);
        decode_prices(&bytes(call.response))
            .unwrap_or_else(|error| panic!("{}: {error}", call.case));
    }
}
