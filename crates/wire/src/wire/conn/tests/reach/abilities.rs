//! A paired Fonso's abilities are read and changed only through the offers
//! on the session that listed them: the list and an ability's choices as
//! reads, and its grant or revoke as a change. The generic paired route
//! stays closed, a choices read needs the list shared beside it, and a
//! grant needs the list and the choices its picks came from.

use super::*;
use crate::details_calls::Offer;
use crate::wire::card_picks::Selections;
use crate::wire::{ability_access as abilities, conn::Write, plugin_access as plugins};

/// The Alfonso the pinned management samples name.
const AGENT: &str = "settings-agent";
const CALENDAR: &str = "@cortexkit/ability-calendar";
const LIST: Op = Op::AbilityAccessList;
const CHOICES: Op = Op::AbilityAccessChoices;
const GRANT: Op = Op::AbilityAccessGrant;
const REVOKE: Op = Op::AbilityAccessRevoke;
const ALL: [Op; 4] = [LIST, CHOICES, GRANT, REVOKE];

fn connection(binding: &Binding) -> Conn {
    let Computer::Paired { fingerprint, link } = &binding.computer else {
        unreachable!()
    };
    Conn::Paired {
        fingerprint: fingerprint.clone(),
        link: link.clone(),
        name: None,
    }
}

fn ability(method: &'static str, kind: CatalogKind) -> CatalogOp {
    CatalogOp {
        module: "cerebellum",
        method,
        kind,
    }
}

/// The pinned management sample `name`, as JSON.
fn sample(name: &str) -> Value {
    serde_json::from_str(match name {
        "list.request" => fixture!("ability-access-v8/management/list.request.json"),
        "choices.request" => fixture!("ability-access-v8/management/choices.request.json"),
        "grant.request" => fixture!("ability-access-v8/management/grant.request.json"),
        "grant.reply" => fixture!("ability-access-v8/management/grant.reply.json"),
        "revoke.request" => fixture!("ability-access-v8/management/revoke.request.json"),
        "revoke.reply" => fixture!("ability-access-v8/management/revoke.reply.json"),
        other => panic!("no pinned sample {other}"),
    })
    .unwrap()
}

/// The pinned grant, as the page makes it: the picks and the digest of the
/// choices it was made over, unchanged.
fn grant() -> crate::wire::agent_details::Request {
    let params = &sample("grant.request")["params"];
    let picks: Selections = serde_json::from_value(params["picks"].clone()).unwrap();
    abilities::grant(
        AGENT,
        abilities::GrantItem {
            ability: CALENDAR,
            picks: &picks,
            reach_digest: params["reach_digest"].as_str().unwrap(),
            changes: None,
        },
    )
}

fn body(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

#[tokio::test]
async fn only_the_pinned_catalog_can_read_the_fonsos_abilities() {
    let peer = Arc::new(Engram::offering(ALL));
    let (binding, catalog) = observed(&peer).await;
    let conn = connection(&binding);
    let listing = ability("ability_access.list", CatalogKind::Query);
    let choosing = ability("ability_access.choices", CatalogKind::Query);
    assert_eq!(
        CatalogOp::details_offers()
            .filter(|op| op.module == "cerebellum")
            .collect::<Vec<_>>(),
        [
            listing,
            choosing,
            ability("ability_access.grant", CatalogKind::Mutate),
            ability("ability_access.revoke", CatalogKind::Mutate),
        ]
    );
    for op in ALL {
        assert!(never_left(
            &conn.call(op, &json!({}), call_options()).await.unwrap_err()
        ));
        assert_eq!(catalog.offer(&binding, op), Offer::Shared);
    }
    // The choices never go as a plain read, which wouldn't ask for the list.
    let choices = abilities::choices(AGENT, CALENDAR);
    assert!(never_left(
        &conn
            .call_details(
                &binding,
                &catalog,
                choices.op(),
                choices.params(),
                choices.options(),
            )
            .await
            .unwrap_err()
    ));
    assert!(peer.reads.lock().unwrap().is_empty());

    let list = abilities::list(AGENT);
    conn.call_details(&binding, &catalog, list.op(), list.params(), list.options())
        .await
        .unwrap();
    conn.read_ability_choices(&binding, &catalog, &choices)
        .await
        .unwrap();
    let reads = peer.reads.lock().unwrap();
    let [
        (first, sent_list, list_wait),
        (second, sent_choices, choices_wait),
    ] = reads.as_slice()
    else {
        panic!("expected the list and the choices, got {reads:?}")
    };
    assert_eq!((*first, body(sent_list)), (listing, sample("list.request")));
    assert_eq!(
        (*second, body(sent_choices)),
        (choosing, sample("choices.request"))
    );
    assert_eq!(*list_wait, list.options().timeout);
    // Choices may wait for that computer to gather what an ability reaches.
    assert!(
        *choices_wait >= Duration::from_secs(300),
        "{choices_wait:?}"
    );
    assert_eq!(peer.changes(), 0);
}

#[tokio::test]
async fn each_ability_change_uses_the_listed_session_once_and_allows_time_to_confirm() {
    for (request, reply, state, required) in [
        (
            grant(),
            "grant.reply",
            abilities::State::Granted,
            vec![LIST, CHOICES, GRANT],
        ),
        (
            abilities::revoke(AGENT, CALENDAR),
            "revoke.reply",
            abilities::State::None,
            vec![LIST, REVOKE],
        ),
    ] {
        let reply = serde_json::to_vec(&sample(reply)).unwrap();
        let peer = Arc::new(Engram::offering(required.clone()).answering([Ok(reply)]));
        let (binding, catalog) = observed(&peer).await;
        let write = Write::new(connection(&binding), Arc::default());
        let result = write
            .send_ability_change(&binding, &catalog, &request)
            .await;
        assert_eq!(abilities::switch_reply(request.op(), result), Ok(state));
        let sent = peer.changes.lock().unwrap();
        let [one] = sent.as_slice() else {
            panic!("expected one change, got {sent:?}")
        };
        assert_eq!(one.op, ability(request.op().name(), CatalogKind::Mutate));
        let named: Vec<_> = required
            .iter()
            .map(|op| CatalogOp::details_offers().find(|offer| offer.method == op.name()))
            .collect::<Option<_>>()
            .unwrap();
        assert_eq!(one.required, named);
        let pinned = if request.op() == GRANT {
            "grant.request"
        } else {
            "revoke.request"
        };
        assert_eq!(body(&one.body), sample(pinned));
        assert_eq!(one.deadline, request.options().timeout);
        if request.op() == GRANT {
            // The service waits for the check on the computer that pressed.
            assert!(one.deadline >= Duration::from_secs(300));
        }
        assert!(!one.cancelled);
        assert!(peer.reads.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn a_changed_ability_destination_or_missing_offer_never_sends_a_change() {
    for (request, needs) in [
        (grant(), vec![LIST, CHOICES, GRANT]),
        (abilities::revoke(AGENT, CALENDAR), vec![LIST, REVOKE]),
    ] {
        for missing in &needs {
            let peer = Arc::new(Engram::offering(ALL.into_iter().filter(|op| op != missing)));
            let (binding, catalog) = observed(&peer).await;
            let write = Write::new(connection(&binding), Arc::default());
            assert!(
                never_left(
                    &write
                        .send_ability_change(&binding, &catalog, &request)
                        .await
                        .unwrap_err()
                ),
                "{:?} without {missing:?}",
                request.op()
            );
            assert_eq!(peer.changes(), 0);
        }
        let peer = Arc::new(Engram::offering(DETAILS_OFFERS.iter().copied()));
        let (binding, catalog) = observed(&peer).await;
        // The same computer pairing again keeps its fingerprint and may
        // restart the binding number, but the link is new.
        let (replacement, _) = observed(&peer).await;
        let write = Write::new(connection(&replacement), Arc::default());
        for current in [&replacement, &binding] {
            assert!(never_left(
                &write
                    .send_ability_change(current, &catalog, &request)
                    .await
                    .unwrap_err()
            ));
        }
        let cancel = Arc::new(CancelWrite::default());
        let write = Write::new(connection(&binding), cancel.clone());
        for wrong in [
            abilities::list(AGENT),
            abilities::choices(AGENT, CALENDAR),
            plugins::grant(AGENT, "@cortexkit/plugin-notion", None),
            plugins::revoke(AGENT, "@cortexkit/plugin-notion"),
            crate::wire::agent_details::rename(AGENT, "Other", "test"),
        ] {
            assert!(never_left(
                &write
                    .send_ability_change(&binding, &catalog, &wrong)
                    .await
                    .unwrap_err()
            ));
        }
        // Nor does a plugin's switch carry an ability's change.
        assert!(never_left(
            &write
                .send_plugin_switch(&binding, &catalog, &request)
                .await
                .unwrap_err()
        ));
        cancel.cancel();
        assert!(never_left(
            &write
                .send_ability_change(&binding, &catalog, &request)
                .await
                .unwrap_err()
        ));
        assert_eq!(peer.changes(), 0);
    }
}

/// A revoke only narrows access: it leaves while the list is shared even
/// when the choices are not.
#[tokio::test]
async fn a_revoke_needs_no_choices() {
    let reply = serde_json::to_vec(&sample("revoke.reply")).unwrap();
    let peer = Arc::new(Engram::offering([LIST, REVOKE]).answering([Ok(reply)]));
    let (binding, catalog) = observed(&peer).await;
    let write = Write::new(connection(&binding), Arc::default());
    let request = abilities::revoke(AGENT, CALENDAR);
    let result = write
        .send_ability_change(&binding, &catalog, &request)
        .await;
    assert_eq!(
        abilities::switch_reply(request.op(), result),
        Ok(abilities::State::None)
    );
    assert_eq!(peer.changes(), 1);
}

#[tokio::test]
async fn choices_are_read_only_beside_their_list_on_the_listed_session() {
    let choices = abilities::choices(AGENT, CALENDAR);
    for missing in [LIST, CHOICES] {
        let peer = Arc::new(Engram::offering(
            ALL.into_iter().filter(|op| *op != missing),
        ));
        let (binding, catalog) = observed(&peer).await;
        let conn = connection(&binding);
        assert!(
            never_left(
                &conn
                    .read_ability_choices(&binding, &catalog, &choices)
                    .await
                    .unwrap_err()
            ),
            "without {missing:?}"
        );
        assert!(peer.reads.lock().unwrap().is_empty());
    }
    let peer = Arc::new(Engram::offering(ALL));
    let (binding, catalog) = observed(&peer).await;
    let (replacement, _) = observed(&peer).await;
    let conn = connection(&replacement);
    for current in [&replacement, &binding] {
        assert!(never_left(
            &conn
                .read_ability_choices(current, &catalog, &choices)
                .await
                .unwrap_err()
        ));
    }
    let conn = connection(&binding);
    for wrong in [abilities::list(AGENT), grant()] {
        assert!(never_left(
            &conn
                .read_ability_choices(&binding, &catalog, &wrong)
                .await
                .unwrap_err()
        ));
    }
    assert!(peer.reads.lock().unwrap().is_empty());
    assert_eq!(peer.changes(), 0);
}
