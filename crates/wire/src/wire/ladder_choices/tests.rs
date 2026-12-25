use super::*;
use serde_json::{Value, json};

fn reply(models: Value) -> Result<Choices, Failure> {
    let body = serde_json::to_vec(&json!({"result":{"models":models}})).unwrap();
    Query::accept("routing-provider", "routing-provider", &body)
}

fn example() -> Value {
    json!([
        {"provider":"p","model":"a/b:edition","billing":"subscription","choices":[
            {"value":"p/a/b:edition"},
            {"value":"p/a/b:edition:none","variant":"none"},
            {"value":"p/a/b:edition:high","variant":"high"}
        ]},
        {"provider":"p","model":"a/b","billing":"per_token","choices":[{"value":"p/a/b:high","variant":"high"}]},
        {"provider":"local","model":"m","choices":[{"value":"local/m"}]}
    ])
}

#[test]
fn exact_ids_default_and_explicit_none_are_distinct() {
    let list = reply(example()).unwrap();
    assert_eq!(list.models.len(), 3);
    for (saved, id, effort, billing) in [
        ("p/a/b:edition", "a/b:edition", None, Billing::Subscription),
        (
            "p/a/b:edition:none",
            "a/b:edition",
            Some("none"),
            Billing::Subscription,
        ),
        (
            "p/a/b:edition:high",
            "a/b:edition",
            Some("high"),
            Billing::Subscription,
        ),
        ("p/a/b:high", "a/b", Some("high"), Billing::PayPerToken),
        ("local/m", "m", None, Billing::Unknown),
    ] {
        let (model, choice) = list.find(saved).unwrap();
        assert_eq!(
            (
                model.model.as_str(),
                choice.variant.as_deref(),
                model.billing
            ),
            (id, effort, billing)
        );
        assert_eq!(choice.value, saved);
    }
    for saved in ["p/a/b", "p/a/b:edition:old", "P/a/b:edition", "old/id"] {
        assert_eq!(list.find(saved), None);
    }
    assert!(reply(json!([])).unwrap().models.is_empty());
}

#[test]
fn an_effort_cannot_shadow_an_id_even_when_the_id_has_no_default() {
    let mut list = example();
    list[0]["choices"].as_array_mut().unwrap().remove(0);
    assert!(reply(list.clone()).is_ok());
    list[1]["choices"][0] = json!({"value":"p/a/b:edition","variant":"edition"});
    assert_eq!(reply(list.clone()), Err(Failure::Malformed));
    list.as_array_mut().unwrap().reverse();
    assert_eq!(reply(list), Err(Failure::Malformed));
}

#[test]
fn invalid_rows_never_leave_a_partly_checked_menu() {
    for (pointer, value) in [
        ("/2/provider", json!("bad/name")),
        ("/2/model", json!(" ")),
        ("/2", example()[0].clone()),
        ("/0/choices/1", example()[0]["choices"][0].clone()),
        ("/0/choices/1/variant", json!("")),
        ("/0/choices/1/variant", Value::Null),
        ("/0/choices/1/value", json!("wrong/m:none")),
        ("/0/choices/1/variant", json!("other")),
        ("/0/choices/0/value", json!("p/a/b")),
        ("/0/choices", json!([])),
        ("/0/choices/0", json!(["p/a/b:edition"])),
        ("/0/billing", Value::Null),
        ("/0/billing", json!("unknown")),
    ] {
        let mut list = example();
        *list.pointer_mut(pointer).unwrap() = value;
        assert_eq!(reply(list), Err(Failure::Malformed), "{pointer}");
    }
    for bad in [
        r#"{"models":[]}"#,
        r#"{"result":{"models":[],"models":[]}}"#,
        r#"{"result":[[]]}"#,
        r#"{"result":{"models":[],"partial":true}}"#,
    ] {
        assert_eq!(
            Query::accept("a", "a", bad.as_bytes()),
            Err(Failure::Malformed)
        );
    }
    assert_eq!(
        Query::accept("a", "b", br#"{"result":{"models":[]}}"#),
        Err(Failure::OtherModule)
    );
}
