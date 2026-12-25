use subc_protocol::RouteTarget;

use super::*;
use crate::wire::{connectors::decode_list, route_dead_for_test};

fn pinned() -> Value {
    serde_json::from_slice(fixture_bytes!("fusiform-catalog/served-payloads.json")).unwrap()
}

#[test]
fn catalog_unit_request_uses_the_connectors_catalog_id_and_only_rate_facts() {
    let rows = decode_list(fixture_bytes!("charge-basis-v1.1/connectors.json")).unwrap();
    assert!(provider_request(&rows[0]).is_none());
    let (target, _, bytes) = provider_request(&rows[1]).unwrap();
    assert_eq!(
        target,
        RouteTarget::ToolProvider {
            module_id: "fusiform".into()
        }
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({
            "name": "catalog.get",
            "arguments": {"provider_id": "openai", "fact_prefixes": ["rate."]}
        })
    );
}

#[test]
fn catalog_units_from_pinned_exa_anthropic_and_gemini_live_duplex() {
    use Unit::*;

    let catalog = pinned();
    for (provider, response, units) in [
        (
            "exa",
            &catalog["catalog.get — a provider served only through curated rows"]["response"],
            vec![Usd, Request],
        ),
        (
            "anthropic",
            &catalog["apikey anthropic — API card"]["response"],
            vec![Usd, Token],
        ),
        (
            "google",
            &catalog["catalog.get — curated Gemini Live Duplex 1"]["response"],
            vec![Usd, Token, Second],
        ),
        (
            "assemblyai",
            &catalog["catalog.get — curated AssemblyAI-STT-3.7"]["response"],
            vec![Usd, Second],
        ),
    ] {
        let body = serde_json::to_vec(response).unwrap();
        let lookup = decode_reply(provider, Ok(&body));
        assert!(matches!(lookup, Lookup::Rates(_)));
        assert_eq!(lookup.units().collect::<Vec<_>>(), units, "{provider}");
    }
}

#[test]
fn catalog_uses_only_numeric_model_rates_from_the_exact_provider() {
    let reply = json!({"result": {
        "models": {
            "exa/search": {
                "rate.output.mode.fast": {"state": "priced", "units": 1},
                "rate.input.per_utf8_byte.above_context.4": {"state": "priced", "units": 1},
                "rate.input.per_future": {"state": "priced", "units": 1},
                "rate.input.per_character": {"state": "stated_zero"},
                "rate.input.per_request": {"state": "billed_as", "key": "rate.output"},
                "rate.input.per_video": {"state": "priced", "units": "not numeric"},
                "rate.input.per_utf16_unit": null,
                "rate.input.per_image": "quote from vendor"
            },
            "exa-other/search": {"rate.input.per_image": {"state": "priced", "units": 1}}
        },
        "fact_overrides": [{"fact_key": "rate.input.per_result", "value": {"state": "priced", "units": 1}}]
    }});
    let body = serde_json::to_vec(&reply).unwrap();
    assert_eq!(
        decode_reply("exa", Ok(&body)).units().collect::<Vec<_>>(),
        [Unit::Usd, Unit::Token, Unit::Utf8Byte]
    );

    // Take away the selector-priced fact so a newer explicit unit can't be
    // misread as a token price without this assertion catching it.
    let mut reply = reply;
    reply["result"]["models"]["exa/search"]
        .as_object_mut()
        .unwrap()
        .remove("rate.output.mode.fast");
    let body = serde_json::to_vec(&reply).unwrap();
    assert_eq!(
        decode_reply("exa", Ok(&body)).units().collect::<Vec<_>>(),
        [Unit::Usd, Unit::Utf8Byte]
    );
}

#[test]
fn catalog_empty_coverage_and_failed_reads_are_distinct_but_offer_usd() {
    let catalog = pinned();
    let no_coverage = CallError::Module(
        serde_json::from_value(catalog["refused — undeclared openai oauth"]["error"].clone())
            .unwrap(),
    );
    let unavailable = CallError::Module(subc_protocol::ErrorBody::new("unavailable", "not ready"));
    for (reply, expected) in [
        (
            Ok(br#"{"models":{}}"#.as_slice()),
            Lookup::Rates(BTreeSet::new()),
        ),
        (Err(&no_coverage), Lookup::NoCoverage),
        (Err(&unavailable), Lookup::Failed(Failure::Refused)),
        (
            Err(&route_dead_for_test()),
            Lookup::Failed(Failure::Transport),
        ),
        (
            Ok(br#"{"models":null}"#.as_slice()),
            Lookup::Failed(Failure::Unreadable),
        ),
    ] {
        let lookup = decode_reply("unknown-provider", reply);
        assert_eq!(lookup, expected);
        assert_eq!(lookup.units().collect::<Vec<_>>(), [Unit::Usd]);
    }
}
