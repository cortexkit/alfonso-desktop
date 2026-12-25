//! Cingulate's recorded cards for keys with ports and IP addresses
//! (`fixtures/secret-rule-port-v1`).

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;

use super::*;
use crate::vault_view::{Names, view};
use crate::wire::consent::{Card, card, card_from_bytes};
use crate::wire::vault_answer::VaultAnswer;
use crate::wire::vault_approval::Authority;
use crate::wire::vault_cards::{SecretUse, VaultCard, vault_card};

const ROUTES: [&str; 3] = ["local-desktop", "paired-desktop", "paired-phone"];

struct NoNames;

impl Names for NoNames {
    fn agent(&self, _: &str) -> Option<String> {
        None
    }
    fn computer(&self, _: &str) -> Option<String> {
        None
    }
    fn this_computer(&self) -> Option<String> {
        None
    }
}

fn book(sample: &str) -> Value {
    serde_json::from_str(sample).unwrap()
}

fn permission() -> Value {
    book(fixture!("secret-rule-port-v1/permission-card.json"))
}

fn install() -> Value {
    book(fixture!("secret-rule-port-v1/install-card.json"))
}

fn served(book: &Value, route: &str) -> Value {
    book[route]["get"]["reply"]["result"].clone()
}

fn decoded(encoded: &Value) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded.as_str().unwrap()).unwrap()).unwrap()
}

fn allow(card: &Card) -> Result<VaultAnswer, String> {
    VaultAnswer::new(
        card,
        "install",
        &[],
        None,
        card.created_at,
        &Authority::Confirm("22222222222222222222222222222222".into()),
    )
}

/// The rules of the recorded permission, written by this app, make the very
/// line Approvals writes for them.
#[test]
fn a_permissions_rules_read_as_approvals_writes_them() {
    let book = permission();
    for route in ROUTES {
        let shown = served(&book, route);
        let payload = decoded(&shown["grant"]["payload_b64url"]);
        let rules = &payload["rows"][0]["subject"]["destination"]["use"]["rules"];
        let rules: Vec<_> = rules
            .as_array()
            .unwrap()
            .iter()
            .map(|rule| Rule::read(rule).unwrap())
            .collect();
        assert!(rules.windows(2).all(|two| two[0].order() < two[1].order()));
        let texts: Vec<_> = rules.iter().map(Rule::text).collect();
        assert_eq!(
            format!("Sent only to {}", texts.join(", ")),
            shown["grant"]["card"]["rows"][0]["subject"]["destination_line"],
            "{route}"
        );
        // Only a card read from its own JSON can be reviewed.
        let card = card_from_bytes(&serde_json::to_vec(&shown).unwrap()).unwrap();
        assert!(card.grant_review().is_some(), "{route}");
    }
}

/// The recorded automation shows both its keys, the second with its port,
/// and can be allowed with it.
#[test]
fn an_installs_keys_show_their_ports_and_can_be_allowed() {
    let book = install();
    for route in ROUTES {
        let read = card(&served(&book, route)).unwrap();
        let Some(Ok(VaultCard::FlowSecrets { items, .. })) = &read.vault else {
            panic!("{route}: {:?}", read.vault)
        };
        let texts: Vec<_> = items
            .iter()
            .flat_map(|item| match &item.decoded.use_ {
                SecretUse::ApiKey { rules, .. } => rules.iter().map(Rule::text),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(json!(texts), book["rule_texts"], "{route}");
        let view = view(read.vault.as_ref().unwrap(), None, None, &NoNames);
        assert_eq!(view.problem, None);
        let lines: Vec<_> = view.items.iter().map(|item| &item.use_lines[0]).collect();
        assert_eq!(
            lines,
            [
                "Used on api.example.com, under /v1",
                "Used on nas.home.example:8443, every path"
            ]
        );
        assert!(allow(&read).is_ok(), "{route}");
    }
}

/// Every filing Approvals refuses is unreadable here too: a card with it
/// could only be declined.
#[test]
fn every_refused_filing_is_unreadable() {
    let refusals = book(fixture!("secret-rule-port-v1/refusals.json"));
    let good = served(&install(), "local-desktop");
    let filed = |secrets: &Value| {
        let mut shown = good.clone();
        shown["flowInstall"]["secrets"] = secrets.clone();
        vault_card(&shown).unwrap().map(|_| ())
    };
    assert_eq!(filed(&good["flowInstall"]["secrets"]), Ok(()));
    let refusals = refusals.as_object().unwrap();
    assert_eq!(refusals.len(), 9);
    for (case, refused) in refusals {
        assert_eq!(
            filed(&refused["install_card"]["params"]["flow_install"]["secrets"]),
            Err(UNREADABLE.into()),
            "{case}"
        );
        let mut shown = served(&permission(), "local-desktop");
        for member in ["record_b64url", "payload_b64url"] {
            shown["grant"][member] = refused["permission_card"]["params"]["grant"][member].clone();
        }
        let card = card(&shown).unwrap();
        assert!(
            card.grant_review().is_none() && card.signable().is_none(),
            "{case}"
        );
    }
}

#[test]
fn a_rule_reads_only_the_ports_and_addresses_a_service_writes() {
    let rule = |host: &str, port: Option<Value>| {
        let mut value = json!({"host": host, "path_prefix": ""});
        if let Some(port) = port {
            value["port"] = port;
        }
        Rule::read(&value).map(|rule| rule.text())
    };
    for port in [1, 80, 8443, 65_535] {
        assert_eq!(
            rule("a.test", Some(port.into())),
            Some(format!("a.test:{port}"))
        );
    }
    for port in [
        json!(0),
        json!(443),
        json!(65_536),
        json!(-1),
        json!(80.5),
        json!("8443"),
        json!(null),
        json!([80]),
    ] {
        assert_eq!(rule("a.test", Some(port.clone())), None, "{port}");
    }
    for (host, text) in [
        ("192.0.2.10", "192.0.2.10"),
        ("2001:db8::1", "[2001:db8::1]"),
        ("*.example.com", "*.example.com"),
    ] {
        assert_eq!(rule(host, None).as_deref(), Some(text));
    }
    for host in [
        "2001:db8:0:0:0:0:0:1",
        "2001:DB8::1",
        "[2001:db8::1]",
        "::ffff:192.0.2.10",
        "192.0.2.010",
        "192.0.2.256",
        "192.0.2",
        "a.test:80",
    ] {
        assert_eq!(rule(host, None), None, "{host}");
    }
}

/// Rules for one host stand by the number of the port, where a rule that
/// names none counts as 443.
#[test]
fn a_rule_without_a_port_stands_where_443_would() {
    let at = |port| Rule {
        port: Port::new(port),
        ..Rule::of("a.test", "")
    };
    let mut rules = [at(8443), at(443), at(80)];
    rules.sort_by(|a, b| a.order().cmp(&b.order()));
    assert_eq!(rules, [at(80), at(443), at(8443)]);
    assert_eq!(
        rules.map(|rule| rule.text()),
        ["a.test:80", "a.test", "a.test:8443"]
    );
}

/// The library gets the rule whole, with its port: it refuses one that a rule
/// never writes, however it came to be here.
#[test]
fn the_library_checks_a_rule_with_its_port() {
    let at = |host, port| {
        let rule = Rule {
            port,
            ..Rule::of(host, "/v1")
        };
        rule.check_signed("authorization_bearer")
    };
    for host in ["a.test", "192.0.2.10", "2001:db8::1"] {
        assert_eq!(at(host, None), Ok(()), "{host}");
        assert_eq!(at(host, Some(Port(8443))), Ok(()), "{host}");
        assert_eq!(at(host, Some(Port(HTTPS))), Err(UNREADABLE), "{host}");
    }
}
