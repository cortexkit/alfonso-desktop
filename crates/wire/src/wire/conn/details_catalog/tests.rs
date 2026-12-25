use super::*;
use crate::wire::{call_options, conn::fake::Fake, maybe_sent};
use std::sync::Mutex;

pub(super) fn binding(link: Arc<Fake>, number: u64) -> Binding {
    Binding {
        computer: Computer::Paired {
            fingerprint: "peer".into(),
            link,
        },
        number,
    }
}

pub(super) fn conn(binding: &Binding) -> Conn {
    let Computer::Paired { fingerprint, link } = &binding.computer else {
        panic!("expected a paired computer")
    };
    Conn::Paired {
        fingerprint: fingerprint.clone(),
        link: link.clone(),
        name: None,
    }
}

#[tokio::test]
async fn catalog_bridge_missing_evidence_is_unknown_and_cannot_dispatch() {
    let link = Arc::new(Fake::default());
    let binding = binding(link.clone(), 42);
    let catalog = binding.details_catalog().next().await;
    assert_eq!(catalog.binding_number(), 42);
    assert_eq!(catalog.generation(), None);
    assert_eq!(
        catalog.offer(&binding, Op::CoreAgentOpenWork),
        Offer::Unknown
    );
    let error = conn(&binding)
        .call_details(
            &binding,
            &catalog,
            Op::CoreAgentOpenWork,
            &(),
            call_options(),
        )
        .await
        .unwrap_err();
    assert!(!maybe_sent(&error));
    assert!(link.sent.lock().unwrap().is_empty());
}

mod folder_jobs;
mod placement;

#[derive(Default)]
struct View(Mutex<Vec<Change>>);

#[derive(Debug, PartialEq, Eq)]
struct Change {
    op: CatalogOp,
    required: Vec<CatalogOp>,
    body: Vec<u8>,
    deadline: Duration,
}

impl PairedCatalogView for View {
    fn generation(&self) -> u64 {
        3
    }

    fn offers(&self, op: CatalogOp) -> bool {
        op.method == "agent.archive"
    }

    fn recheck(&self, _required: &[CatalogOp]) -> Result<(), PairedError> {
        panic!("unexpected separate check")
    }

    fn call(
        &self,
        _op: CatalogOp,
        _body: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("unexpected read")
    }

    fn watch(
        &self,
        _op: CatalogOp,
        _params: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("unexpected watch")
    }

    fn change<'a>(
        &'a self,
        op: CatalogOp,
        required: &'a [CatalogOp],
        body: Vec<u8>,
        deadline: Duration,
        _cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        self.0.lock().unwrap().push(Change {
            op,
            required: required.to_vec(),
            body,
            deadline,
        });
        Box::pin(async { Err(PairedError::OperationNotShared) })
    }
}

#[tokio::test]
async fn catalog_bridge_sends_all_prerequisites_only_on_the_reviewed_binding() {
    let link = Arc::new(Fake::default());
    let current = binding(link.clone(), 42);
    let replacement = binding(Arc::new(Fake::default()), 42);
    let view = Arc::new(View::default());
    let catalog = DetailsCatalog {
        binding: current.clone(),
        view: Some(view.clone()),
    };
    assert_eq!(catalog.generation(), Some(3));
    assert_eq!(catalog.offer(&current, Op::AgentArchive), Offer::Shared);
    assert_eq!(
        catalog.offer(&replacement, Op::AgentArchive),
        Offer::Unknown
    );
    for changed in [binding(link, 43), replacement] {
        let write = Write::new(conn(&changed), Arc::default());
        let error = write
            .send_details(
                &changed,
                &catalog,
                Action::ConfirmArchive,
                (Op::AgentArchive, vec![]),
                call_options(),
            )
            .await
            .unwrap_err();
        assert!(!maybe_sent(&error));
        assert!(view.0.lock().unwrap().is_empty());
    }

    let write = Write::new(conn(&current), Arc::default());
    let error = write
        .send_details(
            &current,
            &catalog,
            Action::ConfirmArchive,
            (Op::AgentArchive, vec![]),
            call_options(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CallError::NotSent(ref error) if error.is::<DetailsUnavailable>()));
    let changes = view.0.lock().unwrap();
    let [change] = changes.as_slice() else {
        panic!("expected one checked change, got {changes:?}");
    };
    let names: Vec<_> = change.required.iter().map(|op| op.method).collect();
    assert_eq!(
        names,
        [
            "agent.archive_targets",
            "agent.archive",
            "agent.archive_status",
            "agent.archive_watch",
            "agent.archive_cancel",
            "agent.open_work"
        ]
    );
}
