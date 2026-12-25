use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::{
    wire::connection_rules::email::Reviewed,
    wire::{
        conn::{PairedFuture, PairedStream, Reach, details_catalog::tests as bridge, fake::Fake},
        maybe_sent,
        permissions::{self, EmailAccount, EmailRecipients},
    },
};

const MACHINE: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CANDIDATE: Candidate<'static> = Candidate {
    machine: MACHINE,
    fingerprint: "peer",
};

fn catalog_op(module: &'static str, method: &'static str, kind: CatalogKind) -> CatalogOp {
    CatalogOp {
        module,
        method,
        kind,
    }
}

fn exact_offers() -> [CatalogOp; 6] {
    use CatalogKind::*;
    [
        catalog_op("plexus", "connections.email_senders", Query),
        catalog_op("plexus", "connections.overview", Query),
        catalog_op("plexus", "connections.watch", Watch),
        catalog_op("plexus", "rules.add", Mutate),
        catalog_op("cingulate", "permissions.list_all", Query),
        catalog_op("cingulate", "permissions.revoke", Mutate),
    ]
}

#[derive(Debug, PartialEq, Eq)]
struct Sent {
    op: CatalogOp,
    body: Value,
    required: Vec<CatalogOp>,
}

struct View {
    session: u64,
    active_session: Arc<AtomicU64>,
    offered: Mutex<Vec<CatalogOp>>,
    sent: Mutex<Vec<Sent>>,
    replies: Mutex<VecDeque<Result<Vec<u8>, PairedError>>>,
}

impl View {
    fn new(offered: impl IntoIterator<Item = CatalogOp>) -> Arc<Self> {
        Arc::new(Self {
            session: 8,
            active_session: Arc::new(AtomicU64::new(8)),
            offered: Mutex::new(offered.into_iter().collect()),
            sent: Mutex::default(),
            replies: Mutex::default(),
        })
    }

    fn send(
        &self,
        op: CatalogOp,
        body: Vec<u8>,
        required: &[CatalogOp],
    ) -> Result<Vec<u8>, PairedError> {
        self.recheck(&[op])?;
        self.recheck(required)?;
        self.sent.lock().unwrap().push(Sent {
            op,
            body: serde_json::from_slice(&body).unwrap(),
            required: required.to_vec(),
        });
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(b"{}".to_vec()))
    }

    fn observed(self: &Arc<Self>, binding: &Binding) -> DetailsCatalog {
        DetailsCatalog {
            binding: binding.clone(),
            view: Some(self.clone()),
        }
    }

    fn take_sent(&self) -> Vec<Sent> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }
}

impl PairedCatalogView for View {
    fn generation(&self) -> u64 {
        self.session
    }

    fn offers(&self, op: CatalogOp) -> bool {
        self.offered.lock().unwrap().contains(&op)
    }

    fn recheck(&self, required: &[CatalogOp]) -> Result<(), PairedError> {
        if self.active_session.load(Ordering::Acquire) != self.session {
            return Err(detached());
        }
        if required.iter().all(|&op| self.offers(op)) {
            Ok(())
        } else {
            Err(PairedError::OperationNotShared)
        }
    }

    fn call(
        &self,
        op: CatalogOp,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async move { self.send(op, body, &[]) })
    }

    fn watch(
        &self,
        op: CatalogOp,
        params: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async move {
            self.send(op, params, &[])?;
            Ok(Box::new(End) as Box<dyn PairedStream>)
        })
    }

    fn change<'a>(
        &'a self,
        op: CatalogOp,
        required: &'a [CatalogOp],
        body: Vec<u8>,
        _: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            if cancel.cancelled() {
                return Err(detached());
            }
            self.send(op, body, required)
        })
    }
}

struct End;

impl PairedStream for End {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async { Ok(None) })
    }
}

fn binding() -> Binding {
    bridge::binding(Arc::new(Fake::default()), 42)
}

fn fixture() -> Value {
    serde_json::from_str(fixture!("email-send-v1.2/calls.json")).unwrap()
}

fn gmail(connection: &str) -> EmailAccount {
    EmailAccount::Gmail {
        connection_id: connection.into(),
        address: "fixture@example.test".into(),
        credential_id: "oauth:google-workspace".into(),
        account_id: "fixture-google-subject".into(),
    }
}

fn rule(machine: &str) -> EmailRule {
    EmailRule::new(&Reviewed {
        agent_id: "agent-mail".into(),
        computer: machine.into(),
        accounts: vec![gmail("gmail-work"), gmail("gmail-personal")],
        recipients: EmailRecipients::Exact("zoe@example.com".into()),
    })
    .unwrap()
}

fn held() -> (Permissions, Grant) {
    let grants = &fixture()["shared_sign_in"]["rules_add"]["reply"]["rules"];
    let reply =
        json!({"version":"v", "modules":[{"module":"plexus", "status":"ok", "grants":grants}]});
    let mut held = Permissions::default();
    held.begin_read();
    held.apply_read(permissions::inventory(&reply));
    let grant = held.inventory.as_ref().unwrap().grants[0].clone();
    (held, grant)
}

fn unsent(error: CallError) {
    assert!(matches!(error, CallError::NotSent(_)) && !maybe_sent(&error));
}

#[tokio::test]
async fn paired_email_catalog_never_grants_generic_dispatch() {
    let view = View::new(exact_offers());
    let binding = binding();
    let catalog = view.observed(&binding);
    let conn = bridge::conn(&binding);
    let offers = CatalogOp::details_offers().collect::<Vec<_>>();
    for (op, expected) in EMAIL.map(EmailOp::op).into_iter().zip(exact_offers()) {
        assert_eq!(op.reach(), Reach::ThisComputer);
        assert_eq!(
            offers
                .iter()
                .filter(|offer| offer.method == expected.method)
                .collect::<Vec<_>>(),
            [&expected]
        );
        assert!(!crate::wire::conn::DETAILS_OFFERS.contains(&op));
        let scoped = &json!({"connection_id":"gmail-work"});
        assert!(matches!(
            conn.call_details(&binding, &catalog, op, scoped, call_options())
                .await,
            Err(CallError::NotSent(_))
        ));
        assert!(matches!(
            conn.watch_details(&binding, &catalog, op, scoped, SubscribeOptions::default())
                .await,
            Err(CallError::NotSent(_))
        ));
        unsent(conn.call(op, scoped, call_options()).await.unwrap_err());
        assert!(matches!(
            conn.watch(op, scoped, SubscribeOptions::default()).await,
            Err(CallError::NotSent(_))
        ));
    }
    assert!(view.take_sent().is_empty());
}

#[tokio::test]
async fn paired_email_dispatch_uses_fixed_methods_and_typed_payloads_once() {
    let [senders, overview, watch, add, list, revoke] = exact_offers();
    let view = View::new(exact_offers());
    let binding = binding();
    let catalog = view.observed(&binding);
    let route = catalog.paired_email(&binding, CANDIDATE).unwrap();
    let (held, row) = held();
    let cancel = CancelWrite::default();
    let fixture = fixture();
    let discovery = &fixture["discovery"];
    let add_rule = &fixture["shared_sign_in"]["rules_add"];
    view.replies.lock().unwrap().extend([
        Ok(discovery["reply"].to_string().into_bytes()),
        Ok(b"{}".to_vec()),
        Ok(b"{}".to_vec()),
        Ok(add_rule["reply"].to_string().into_bytes()),
    ]);
    assert_eq!(
        route.senders().await.unwrap(),
        discovery["reply"].to_string().as_bytes()
    );
    route.overview().await.unwrap();
    let mut stream = route.watch("last-digest").await.unwrap();
    assert!(stream.next().await.is_none());
    stream.ended().await.unwrap();
    assert_eq!(
        route.add(&rule(MACHINE), &cancel).await.unwrap(),
        add_rule["reply"].to_string().as_bytes()
    );
    route.list(None).await.unwrap();
    route.list(Some("v".into())).await.unwrap();
    route.revoke(&held, &row, &cancel).await.unwrap();
    let sent = |op, body, required: &[CatalogOp]| Sent {
        op,
        body,
        required: required.to_vec(),
    };
    assert_eq!(
        view.take_sent(),
        [
            sent(senders, discovery["request"].clone(), &[]),
            sent(
                overview,
                json!({"method":"connections.overview", "params":{}}),
                &[]
            ),
            sent(watch, json!({"digest":"last-digest"}), &[]),
            sent(
                add,
                add_rule["request"].clone(),
                &[senders, watch, add, list, revoke]
            ),
            sent(
                list,
                json!({"method":"permissions.list_all", "params":{"clientFeatures":["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"]}}),
                &[]
            ),
            sent(
                list,
                json!({"method":"permissions.list_all", "params":{"clientFeatures":["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"], "since_version":"v"}}),
                &[]
            ),
            sent(
                revoke,
                json!({"method":"permissions.revoke", "params":{"id":"plxe_fixture_gmail-personal", "module":"plexus"}}),
                &[list, revoke]
            ),
        ]
    );
}

#[tokio::test]
async fn paired_email_withdrawal_and_inexact_catalog_entries_are_action_specific() {
    let binding = binding();
    let (held, row) = held();
    let cancel = CancelWrite::default();
    let [_, overview, _, _, list, revoke] = exact_offers();
    let view = View::new(exact_offers());
    let catalog = view.observed(&binding);
    let route = catalog.paired_email(&binding, CANDIDATE).unwrap();
    route.check_save().unwrap();

    for withdrawn in exact_offers() {
        for replacement in [
            None,
            Some(CatalogOp {
                module: "other",
                ..withdrawn
            }),
            Some(CatalogOp {
                method: "another.method",
                ..withdrawn
            }),
            Some(CatalogOp {
                kind: if withdrawn.kind == CatalogKind::Query {
                    CatalogKind::Mutate
                } else {
                    CatalogKind::Query
                },
                ..withdrawn
            }),
        ] {
            *view.offered.lock().unwrap() = exact_offers()
                .into_iter()
                .filter(|&op| op != withdrawn)
                .chain(replacement)
                .collect();
            let save_ok = withdrawn == overview;
            let list_ok = withdrawn != list;
            let revoke_ok = list_ok && withdrawn != revoke;
            assert_eq!(
                route.check_save().is_ok(),
                save_ok,
                "save without {withdrawn:?}"
            );
            assert_eq!(
                route.check_list().is_ok(),
                list_ok,
                "list without {withdrawn:?}"
            );
            assert_eq!(
                route.check_revoke().is_ok(),
                revoke_ok,
                "revoke without {withdrawn:?}"
            );
            assert_eq!(route.senders().await.is_ok(), save_ok);
            assert_eq!(route.watch("").await.is_ok(), save_ok);
            assert_eq!(route.add(&rule(MACHINE), &cancel).await.is_ok(), save_ok);
            assert_eq!(route.overview().await.is_ok(), withdrawn != overview);
            assert_eq!(route.list(None).await.is_ok(), list_ok);
            assert_eq!(route.revoke(&held, &row, &cancel).await.is_ok(), revoke_ok);
            assert_eq!(
                view.take_sent().len(),
                3 * usize::from(save_ok)
                    + usize::from(withdrawn != overview)
                    + usize::from(list_ok)
                    + usize::from(revoke_ok)
            );
        }
    }

    *view.offered.lock().unwrap() = vec![list, revoke];
    assert!(route.list(None).await.is_ok());
    assert!(route.revoke(&held, &row, &cancel).await.is_ok());
    unsent(route.add(&rule(MACHINE), &cancel).await.unwrap_err());
    assert_eq!(view.take_sent().len(), 2);
}

#[tokio::test]
async fn paired_email_rejects_another_binding_machine_or_session() {
    let view = View::new(exact_offers());
    let binding = binding();
    let catalog = view.observed(&binding);
    let route = catalog.paired_email(&binding, CANDIDATE).unwrap();
    let wrong_binding = Binding {
        number: 43,
        ..binding.clone()
    };
    let wrong_link = bridge::binding(Arc::new(Fake::default()), binding.number);
    let wrong_fingerprint = Candidate {
        fingerprint: "different",
        ..CANDIDATE
    };
    let not_a_machine = Candidate {
        machine: "peer",
        ..CANDIDATE
    };
    for (binding, computer) in [
        (&wrong_binding, CANDIDATE),
        (&wrong_link, CANDIDATE),
        (&binding, wrong_fingerprint),
        (&binding, not_a_machine),
    ] {
        unsent(catalog.paired_email(binding, computer).err().unwrap());
    }
    let cancel = CancelWrite::default();
    unsent(route.add(&rule(OTHER), &cancel).await.unwrap_err());
    route.check_save().unwrap();
    route.check_list().unwrap();
    route.check_revoke().unwrap();

    view.active_session.store(9, Ordering::Release);
    let (held, row) = held();
    unsent(route.senders().await.unwrap_err());
    unsent(route.overview().await.unwrap_err());
    unsent(route.watch("").await.err().unwrap());
    unsent(route.list(None).await.unwrap_err());
    unsent(route.add(&rule(MACHINE), &cancel).await.unwrap_err());
    unsent(route.revoke(&held, &row, &cancel).await.unwrap_err());
    assert!(view.take_sent().is_empty());
}

#[tokio::test]
async fn paired_email_revoke_requires_one_current_ordinary_email_row() {
    let view = View::new(exact_offers());
    let binding = binding();
    let catalog = view.observed(&binding);
    let route = catalog.paired_email(&binding, CANDIDATE).unwrap();
    let (mut held, row) = held();
    let cancel = CancelWrite::default();
    let recordings = fixture();
    let gmail = &recordings["shared_sign_in"]["rules_add"]["reply"]["rules"][0];
    let action_rules: Value =
        serde_json::from_str(fixture!("person-action-rules-v1.10/permissions-list.json")).unwrap();
    let mut action = action_rules["result"]["grants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["scope"] == "action_rule")
        .unwrap()
        .clone();
    action["id"] = gmail["id"].clone();
    for (case, collision) in [
        ("ordinary action", action),
        ("identical email", gmail.clone()),
    ] {
        let reply = json!({
            "version": "v",
            "modules": [{"module": "plexus", "status": "ok", "grants": [gmail, collision]}]
        });
        let mut ambiguous = Permissions::default();
        ambiguous.begin_read();
        ambiguous.apply_read(permissions::inventory(&reply));
        let grants = &ambiguous.inventory.as_ref().unwrap().grants;
        assert_eq!(grants.len(), 2, "{case}");
        assert!(grants.iter().all(Grant::ordinary), "{case}");
        assert!(revocable(&ambiguous, &row), "{case} needs the extra check");
        assert!(!route.can_revoke_row(&ambiguous, &row), "{case}");
        unsent(route.revoke(&ambiguous, &row, &cancel).await.unwrap_err());
    }

    let mut missing_module = gmail.clone();
    missing_module.as_object_mut().unwrap().remove("module");
    let mut wrong_module = gmail.clone();
    wrong_module["module"] = json!("cerebellum");
    for (case, skipped) in [
        ("missing module", missing_module),
        ("wrong module", wrong_module),
    ] {
        for grants in [json!([gmail, skipped]), json!([skipped, gmail])] {
            let reply = json!({
                "version": "v",
                "modules": [{"module": "plexus", "status": "ok", "grants": grants}]
            });
            let (read, diagnostics) = permissions::inventory(&reply).unwrap();
            assert_eq!(
                diagnostics,
                ["plexus: skipped a grant without a matching module"]
            );
            let mut ambiguous = Permissions::default();
            ambiguous.begin_read();
            ambiguous.apply_read(Ok((read, diagnostics)));
            let inventory = ambiguous.inventory.as_ref().unwrap();
            let [visible] = inventory.grants.as_slice() else {
                panic!("the invalid row must not be shown: {case}");
            };
            assert_eq!(visible.id, row.id, "{case}");
            assert_eq!(visible.scope_kind, row.scope_kind, "{case}");
            assert!(
                !inventory.has_unique_grant_id(&visible.module, &visible.id),
                "the skipped row still makes the address ambiguous: {case}"
            );
            assert!(!route.can_revoke_row(&ambiguous, visible), "{case}");
            unsent(
                route
                    .revoke(&ambiguous, visible, &cancel)
                    .await
                    .unwrap_err(),
            );
        }
    }
    held.failed = Some("read failed".into());
    unsent(route.revoke(&held, &row, &cancel).await.unwrap_err());
    held.failed = None;

    let mut replacement = row.clone();
    replacement.id = "another-rule".into();
    held.inventory.as_mut().unwrap().grants[0] = replacement;
    unsent(route.revoke(&held, &row, &cancel).await.unwrap_err());
    let mut wrong_machine = row.clone();
    let Some(ScopeKind::Email(Some(scope))) = &mut wrong_machine.scope_kind else {
        panic!("a fixture email rule");
    };
    scope.computer = OTHER.into();
    held.inventory.as_mut().unwrap().grants[0] = wrong_machine.clone();
    unsent(
        route
            .revoke(&held, &wrong_machine, &cancel)
            .await
            .unwrap_err(),
    );
    assert!(view.take_sent().is_empty());

    held.inventory.as_mut().unwrap().grants[0] = row.clone();
    assert!(route.can_revoke_row(&held, &row));
    route.revoke(&held, &row, &cancel).await.unwrap();
    assert_eq!(view.take_sent().len(), 1);
}

#[tokio::test]
async fn paired_email_revoke_ignores_skipped_rows_with_a_different_address() {
    let view = View::new(exact_offers());
    let binding = binding();
    let catalog = view.observed(&binding);
    let route = catalog.paired_email(&binding, CANDIDATE).unwrap();
    let recordings = fixture();
    let gmail = &recordings["shared_sign_in"]["rules_add"]["reply"]["rules"][0];
    let reply = json!({
        "version": "v",
        "modules": [
            {"module": "plexus", "status": "ok", "grants": [
                gmail,
                {"id": "different-id", "module": "plexus", "scope": "action_rule"},
                {"id": "different-id", "scope": "action_rule"}
            ]},
            {"module": "cerebellum", "status": "ok", "grants": [
                {"id": gmail["id"], "module": "cerebellum"},
                {"id": gmail["id"], "module": "plexus"}
            ]}
        ]
    });
    let mut held = Permissions::default();
    held.begin_read();
    held.apply_read(permissions::inventory(&reply));
    let inventory = held.inventory.as_ref().unwrap();
    let [email, action, other_provider] = inventory.grants.as_slice() else {
        panic!("only the three valid rows should appear");
    };
    assert_eq!(other_provider.id, email.id);
    assert_ne!(other_provider.module, email.module);
    assert!(inventory.has_unique_grant_id(&email.module, &email.id));
    assert!(
        revocable(&held, action),
        "ordinary action behavior is unchanged"
    );
    assert!(route.can_revoke_row(&held, email));
    route
        .revoke(&held, email, &CancelWrite::default())
        .await
        .unwrap();
    assert_eq!(view.take_sent().len(), 1);
}

#[tokio::test]
async fn paired_email_does_not_retry_lost_or_refused_requests() {
    use crate::wire::connection_rules::email::{EmailAdded, EmailRefusal};
    let view = View::new(exact_offers());
    let binding = binding();
    let catalog = view.observed(&binding);
    let route = catalog.paired_email(&binding, CANDIDATE).unwrap();
    let cancel = CancelWrite::default();
    let rule = rule(MACHINE);
    *view.replies.lock().unwrap() = [
        Err(PairedError::Failed(PairedFailure::TimedOut)),
        Err(PairedError::NotSent(PairedFailure::TimedOut)),
        Err(PairedError::Failed(PairedFailure::CannotBeReached)),
        Err(PairedError::Refused {
            code: "email_scope_changed".into(),
            message: "fixture detail".into(),
            detail: None,
        }),
    ]
    .into();
    assert!(route.overview().await.is_err());
    route.check_save().unwrap();
    let blocked = route.add(&rule, &cancel).await;
    assert!(matches!(blocked, Err(CallError::NotSent(_))));
    assert_eq!(rule.outcome(blocked), EmailAdded::NotSent);
    let lost = route.add(&rule, &cancel).await;
    assert!(matches!(lost, Err(CallError::OutcomeUnknown(_))));
    assert_eq!(rule.outcome(lost), EmailAdded::Unconfirmed);
    let refused = route.add(&rule, &cancel).await;
    assert!(matches!(&refused, Err(CallError::Module(body)) if body.code == "email_scope_changed"));
    assert_eq!(
        rule.outcome(refused),
        EmailAdded::Refused(EmailRefusal::ScopeChanged)
    );
    cancel.cancel();
    unsent(route.add(&rule, &cancel).await.unwrap_err());
    let [overview, add, second, third] = view.take_sent().try_into().unwrap();
    assert_eq!(overview.op.method, "connections.overview");
    assert_eq!(add.op.method, "rules.add");
    assert_eq!(add, second);
    assert_eq!(add, third);
}
