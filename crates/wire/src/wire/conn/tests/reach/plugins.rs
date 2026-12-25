//! A paired plugin switch must go through the offers on the session that
//! listed the plugins. The generic paired route must stay closed.

use super::*;
use crate::details_calls::Offer;
use crate::wire::{conn::Write, plugin_access as plugins};

const AGENT: &str = "agent_0000000000000001";
const PACKAGE: &str = "@cortexkit/plugin-notion";
const LIST: Op = Op::PluginAccessList;
const GRANT: Op = Op::PluginAccessGrant;
const REVOKE: Op = Op::PluginAccessRevoke;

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

fn plexus(method: &'static str, kind: CatalogKind) -> CatalogOp {
    CatalogOp {
        module: "plexus",
        method,
        kind,
    }
}

#[tokio::test]
async fn only_the_pinned_catalog_can_read_the_fonsos_plugins() {
    let peer = Arc::new(Engram::offering([LIST, GRANT, REVOKE]));
    let (binding, catalog) = observed(&peer).await;
    let conn = connection(&binding);
    let listing = plexus("plugin_access.list", CatalogKind::Query);
    let expected = [
        listing,
        plexus("plugin_access.grant", CatalogKind::Mutate),
        plexus("plugin_access.revoke", CatalogKind::Mutate),
        // The shared observation also sees the sending computer's email
        // operations. They cannot use the plugin route.
        plexus("connections.email_senders", CatalogKind::Query),
        plexus("connections.overview", CatalogKind::Query),
        plexus("connections.watch", CatalogKind::Watch),
        plexus("rules.add", CatalogKind::Mutate),
    ];
    assert_eq!(
        CatalogOp::details_offers()
            .filter(|op| op.module == "plexus")
            .collect::<Vec<_>>(),
        expected
    );
    for op in [LIST, GRANT, REVOKE] {
        assert!(never_left(
            &conn.call(op, &json!({}), call_options()).await.unwrap_err()
        ));
        assert_eq!(catalog.offer(&binding, op), Offer::Shared);
    }
    let request = plugins::list(AGENT);
    conn.call_details(
        &binding,
        &catalog,
        request.op(),
        request.params(),
        request.options(),
    )
    .await
    .unwrap();
    assert_eq!(
        *peer.reads.lock().unwrap(),
        [(listing, request.body(), request.options().timeout)]
    );
    assert_eq!(peer.changes(), 0);
}

#[tokio::test]
async fn each_switch_uses_the_listed_session_once_and_allows_time_to_confirm() {
    for (sample, request, state) in [
        (
            fixture!("plugin-access-v1.8/paired-grant.json"),
            plugins::grant(AGENT, PACKAGE, None),
            plugins::State::Granted,
        ),
        (
            fixture!("plugin-access-v1.8/paired-revoke.json"),
            plugins::revoke(AGENT, PACKAGE),
            plugins::State::None,
        ),
    ] {
        let sample: Value = serde_json::from_str(sample).unwrap();
        let reply = serde_json::to_vec(&sample["reply"]).unwrap();
        let peer = Arc::new(Engram::offering([LIST, request.op()]).answering([Ok(reply)]));
        let (binding, catalog) = observed(&peer).await;
        let write = Write::new(connection(&binding), Arc::default());
        let result = write.send_plugin_switch(&binding, &catalog, &request).await;
        assert_eq!(plugins::switch_reply(request.op(), result), Ok(state));
        let sent = peer.changes.lock().unwrap();
        let [one] = sent.as_slice() else {
            panic!("expected one switch, got {sent:?}")
        };
        assert_eq!(one.op, plexus(request.op().name(), CatalogKind::Mutate));
        assert_eq!(
            one.required,
            [plexus("plugin_access.list", CatalogKind::Query), one.op]
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&one.body).unwrap(),
            sample["request"]
        );
        assert_eq!(one.deadline, Duration::from_secs(300));
        assert!(!one.cancelled);
    }
}

#[tokio::test]
async fn a_changed_plugin_destination_or_missing_offer_never_sends_a_switch() {
    for request in [
        plugins::grant(AGENT, PACKAGE, None),
        plugins::revoke(AGENT, PACKAGE),
    ] {
        for missing in [LIST, request.op()] {
            let peer = Arc::new(Engram::offering(
                [LIST, GRANT, REVOKE]
                    .into_iter()
                    .filter(|op| *op != missing),
            ));
            let (binding, catalog) = observed(&peer).await;
            let write = Write::new(connection(&binding), Arc::default());
            assert!(never_left(
                &write
                    .send_plugin_switch(&binding, &catalog, &request)
                    .await
                    .unwrap_err()
            ));
            assert_eq!(peer.changes(), 0);
        }
        let peer = Arc::new(Engram::offering(DETAILS_OFFERS.iter().copied()));
        let (binding, catalog) = observed(&peer).await;
        // The binding counter can restart when the same computer pairs again.
        // Even if its fingerprint and binding number match, the link is new.
        let (replacement, _) = observed(&peer).await;
        let write = Write::new(connection(&replacement), Arc::default());
        for current in [&replacement, &binding] {
            assert!(never_left(
                &write
                    .send_plugin_switch(current, &catalog, &request)
                    .await
                    .unwrap_err()
            ));
        }
        let cancel = Arc::new(CancelWrite::default());
        let write = Write::new(connection(&binding), cancel.clone());
        for wrong in [
            plugins::list(AGENT),
            crate::wire::agent_details::rename(AGENT, "Other", "test"),
        ] {
            assert!(never_left(
                &write
                    .send_plugin_switch(&binding, &catalog, &wrong)
                    .await
                    .unwrap_err()
            ));
        }
        cancel.cancel();
        assert!(never_left(
            &write
                .send_plugin_switch(&binding, &catalog, &request)
                .await
                .unwrap_err()
        ));
        assert_eq!(peer.changes(), 0);
    }
}
