//! Fusiform's plans: every tier that a person can tell apart, by its
//! published name or by its price.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Op, Request, request, result_or_bare};

pub fn prices_request(provider_id: &str) -> Request {
    request(Op::FusiformPlanPrices, &json!({"provider_id": provider_id}))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PricedPlan {
    pub provider_id: String,
    pub tier: String,
    pub name: Option<String>,
    /// The provider's name as Model Catalog writes it ("OpenAI"). Curated
    /// rows for some providers carry none, so a row without it still lists.
    #[serde(default)]
    pub provider_name: Option<String>,
    /// The published price. `None` when the vendor publishes none, as for an
    /// Enterprise plan, or when it doesn't read as currency, exponent, minor
    /// units and period.
    #[serde(skip)]
    pub price: Option<PlanPrice>,
}

/// A plan's list price: `minor_units` over ten to the `exponent`, in the
/// ISO 4217 `currency`, charged once each `period` ("month").
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PlanPrice {
    pub currency: String,
    pub exponent: u32,
    pub minor_units: u64,
    pub period: String,
}

/// Whether `error` is Model Catalog's refusal to serve its list of models and
/// prices because it no longer trusts it. The catalog answers every read this
/// way while it holds. Any other refusal says nothing about trust.
pub fn withdrawn(error: &CallError) -> bool {
    matches!(error, CallError::Module(refusal) if refusal.code == "catalog_withdrawn")
}

/// One provider's prices, and the list Model Catalog took them from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PriceList {
    /// Names the list of models and prices the catalog trusted when it
    /// answered; `None` from a Model Catalog too old to send it.
    pub trust_id: Option<String>,
    pub plans: Vec<PricedPlan>,
}

pub fn decode_prices(body: &[u8]) -> serde_json::Result<Vec<PricedPlan>> {
    decode_list(body).map(|list| list.plans)
}

pub fn decode_list(body: &[u8]) -> serde_json::Result<PriceList> {
    #[derive(Deserialize)]
    struct PriceRow {
        #[serde(flatten)]
        plan: PricedPlan,
        price: Option<Value>,
    }

    #[derive(Deserialize)]
    struct Prices {
        prices: Vec<PriceRow>,
        trust_id: Option<String>,
    }

    let reply: Prices = serde_json::from_value(result_or_bare(body)?)?;
    let plans = reply
        .prices
        .into_iter()
        // A tier with neither a name nor a price says nothing to a person.
        .filter(|row| {
            let named = |name: &String| !name.trim().is_empty();
            row.price.is_some() || row.plan.name.as_ref().is_some_and(named)
        })
        .map(|row| PricedPlan {
            price: row
                .price
                .and_then(|price| serde_json::from_value(price).ok()),
            ..row.plan
        })
        .collect();
    Ok(PriceList {
        trust_id: reply.trust_id,
        plans,
    })
}

#[cfg(test)]
mod tests {
    use subc_protocol::RouteTarget;

    use super::*;

    #[test]
    fn plan_prices_request_matches_fusiform_and_named_prices_decode() {
        let fixtures: Value =
            serde_json::from_slice(fixture_bytes!("fusiform-plan-prices/served-payloads.json"))
                .unwrap();
        let case = &fixtures["plan.prices — provider without a quota pool"];
        let (target, _, body) = prices_request("openai");
        assert_eq!(
            target,
            RouteTarget::ToolProvider {
                module_id: "fusiform".into()
            }
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            case["request"]
        );
        assert_eq!(
            decode_prices(&serde_json::to_vec(&case["response"]).unwrap()).unwrap(),
            [PricedPlan {
                provider_id: "openai".into(),
                tier: "fixture".into(),
                name: None,
                provider_name: None,
                price: Some(PlanPrice {
                    currency: "USD".into(),
                    exponent: 2,
                    minor_units: 2000,
                    period: "month".into(),
                }),
            }]
        );

        let response = &fixtures["plan.prices — Pro 200 Sol Ultrafast"]["response"];
        let bare = decode_prices(&serde_json::to_vec(response).unwrap()).unwrap();
        assert!(
            bare.iter()
                .any(|plan| plan.tier == "plus" && plan.name.as_deref() == Some("Plus"))
        );
        let pro_100 = bare.iter().find(|plan| plan.tier == "pro_100").unwrap();
        assert_eq!(pro_100.name, None);
        assert_eq!(pro_100.provider_name.as_deref(), Some("OpenAI"));
        assert_eq!(
            pro_100.price,
            Some(PlanPrice {
                currency: "USD".into(),
                exponent: 2,
                minor_units: 10000,
                period: "month".into(),
            })
        );
        assert_eq!(
            decode_prices(&serde_json::to_vec(&json!({"result":response})).unwrap()).unwrap(),
            bare
        );
    }

    /// The recorded refusals of `plan.prices` tell a withdrawn list from an
    /// outage by their code, and the recorded replies name the list they came
    /// from whether or not they arrive wrapped.
    #[test]
    fn a_reply_names_its_list_and_only_one_refusal_is_a_withdrawal() {
        let refused = |recorded| CallError::Module(serde_json::from_str(recorded).unwrap());
        assert!(withdrawn(&refused(fixture!(
            "fusiform-plan-prices-trust-v1/withdrawn.json"
        ))));
        assert!(!withdrawn(&refused(fixture!(
            "fusiform-plan-prices-trust-v1/unavailable.json"
        ))));
        for (recorded, id) in [
            (
                fixture!("fusiform-plan-prices-trust-v1/verified.json"),
                "b5c5d3e41310b47d2bf2e7e3663c8c4f",
            ),
            (
                fixture!("fusiform-plan-prices-trust-v1/recovered.json"),
                "598f601da6e7505aaeba4f0d3e481e32",
            ),
        ] {
            let bare = decode_list(recorded.as_bytes()).unwrap();
            assert_eq!(bare.trust_id.as_deref(), Some(id));
            assert_eq!(
                bare.plans
                    .iter()
                    .map(|plan| (plan.tier.as_str(), plan.price.as_ref().unwrap().minor_units))
                    .collect::<Vec<_>>(),
                [
                    ("plus", 2000),
                    ("pro_100", 10000),
                    ("pro_200", 20000),
                    ("pro_500", 50000),
                ]
            );
            let wrapped = format!("{{\"result\":{recorded}}}");
            assert_eq!(decode_list(wrapped.as_bytes()).unwrap(), bare);
        }
        assert_eq!(decode_list(br#"{"prices":[]}"#).unwrap().trust_id, None);
    }

    #[test]
    fn a_plan_lists_by_its_name_or_its_price_and_not_without_both() {
        let reply = br#"{"prices":[
            {"provider_id":"openai","tier":"not_published"},
            {"provider_id":"openai","tier":"not_established","price":null},
            {"provider_id":"openai","tier":"nameless","name":" ","price":null},
            {"provider_id":"openai","tier":"enterprise","name":"Enterprise","provider_name":"OpenAI",
             "price":null,"refusal_reason":"The vendor publishes no price."},
            {"provider_id":"openai","tier":"free","name":"Free","provider_name":"OpenAI",
             "price":{"currency":"USD","exponent":2,"minor_units":0,"period":"month"}},
            {"provider_id":"openai","tier":"odd","price":{"minor_units":"lots"}}
        ]}"#;
        assert_eq!(
            decode_prices(reply).unwrap(),
            [
                PricedPlan {
                    provider_id: "openai".into(),
                    tier: "enterprise".into(),
                    name: Some("Enterprise".into()),
                    provider_name: Some("OpenAI".into()),
                    price: None,
                },
                PricedPlan {
                    provider_id: "openai".into(),
                    tier: "free".into(),
                    name: Some("Free".into()),
                    provider_name: Some("OpenAI".into()),
                    price: Some(PlanPrice {
                        currency: "USD".into(),
                        exponent: 2,
                        minor_units: 0,
                        period: "month".into(),
                    }),
                },
                PricedPlan {
                    provider_id: "openai".into(),
                    tier: "odd".into(),
                    name: None,
                    provider_name: None,
                    price: None,
                },
            ]
        );
        assert!(decode_prices(br#"{"result":{"error":{"code":"store_error"}}}"#).is_err());
    }
}
