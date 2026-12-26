//! The driver against recording links, on a paused clock. Every test checks
//! the exact requests each link carried and that no link saw a write or a
//! method outside the quick-session reads.

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use serde_json::{Value, json};
use tokio::{runtime::Handle, sync::mpsc};

use super::*;
use crate::{
    quick_sessions::{AppliedChoices, ConsumerId, Revision, RowKey, ScopeStatus},
    wire::conn::PairedError,
};

mod backoff;
mod bindings;
mod checks;
mod consumers;
mod link;
mod lists;
mod personas;
mod watch;

use link::{Answer, Link, Stream};

/// The one request a persona read sends, with its 20 second deadline.
const READ: &str = r#"prefrontal {"method":"session.personas","params":{}} 20s"#;

/// The subscription request, with the 30 second deadline for opening it
/// that every core watch uses.
const WATCH: &str = "prefrontal watch session.watch {} 30s";

/// The computer the recorded list pages belong to.
fn recorded() -> OwnerKey {
    OwnerKey::new("example-computer")
}

fn a() -> OwnerKey {
    OwnerKey::new("computer-a")
}

fn b() -> OwnerKey {
    OwnerKey::new("computer-b")
}

fn bind(owner: OwnerKey, generation: u64, conn: &Conn) -> Binding {
    Binding {
        owner,
        generation,
        conn: conn.clone(),
    }
}

fn recording(archive: &str, name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(archive)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn recorded_reply(name: &str) -> Vec<u8> {
    serde_json::to_vec(&recording("session-personas-v1.3", name)["reply"]).unwrap()
}

/// The recorded reply of a list page, exactly as the service sent it.
fn recorded_page(name: &str) -> Answer {
    let reply = &recording("quick-sessions-v1.4", name)["reply"];
    Answer::Now(Ok(serde_json::to_vec(reply).unwrap()))
}

/// The cursor the recorded first page hands to the final page.
const RECORDED_CURSOR: &str = "WyJwcm9qX2V4YW1wbGUiLDE4MDAwMDAwMDAwMDAsInFzX2NvZGUiXQ";

/// The recorded chat row, moved to `owner`, `project` and `id`.
fn row(owner: &OwnerKey, project: &str, id: &str) -> Value {
    let mut row =
        recording("quick-sessions-v1.4", "open-chat.json")["reply"]["result"]["session"].clone();
    row["computer"]["id"] = json!(owner.as_str());
    row["project_id"] = json!(project);
    row["id"] = json!(id);
    row
}

/// A list page holding `rows`, continued at `cursor` if there is one.
fn page_body(rows: &[Value], cursor: Option<&str>) -> Vec<u8> {
    let mut result = json!({ "sessions": rows });
    if let Some(cursor) = cursor {
        result["next_cursor"] = json!(cursor);
    }
    serde_json::to_vec(&json!({ "result": result })).unwrap()
}

fn page(rows: &[Value], cursor: Option<&str>) -> Answer {
    Answer::Now(Ok(page_body(rows, cursor)))
}

/// The list request for one page: the whole computer or one project, from
/// the start or from a cursor, with its 20 second deadline.
fn list_request(limit: u32, project: Option<&str>, cursor: Option<&str>) -> String {
    let mut params = String::new();
    if let Some(cursor) = cursor {
        params += &format!(r#""cursor":"{cursor}","#);
    }
    params += &format!(r#""limit":{limit}"#);
    if let Some(project) = project {
        params += &format!(r#","project_id":"{project}""#);
    }
    format!(r#"prefrontal {{"method":"session.list","params":{{{params}}}}} 20s"#)
}

/// [`list_request`] at the page limit [`Rig::new`] uses.
fn list(project: Option<&str>, cursor: Option<&str>) -> String {
    list_request(50, project, cursor)
}

/// A notice naming `changed`, which is how every subscription starts.
fn changes(version: u64, changed: &[&str]) -> Value {
    json!({ "version": version, "changed": changed })
}

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn millis(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Computer A on a fresh link under 1.
fn a_bound() -> (Arc<Link>, Vec<Binding>) {
    let link = Link::new();
    let bindings = vec![bind(a(), 1, &link.conn("paired-a"))];
    (link, bindings)
}

/// The recorded starter choices.
fn starters() -> Answer {
    Answer::Now(Ok(recorded_reply("read-default.json")))
}

/// The recorded choices with a stored custom pick in the first slot.
fn stored() -> Answer {
    Answer::Now(Ok(recorded_reply("read-stored.json")))
}

fn refusal() -> Result<Vec<u8>, PairedError> {
    Err(PairedError::Refused {
        code: "unavailable".into(),
        message: "provider prose that is never read".into(),
        detail: None,
    })
}

fn set(owners: &[OwnerKey]) -> BTreeSet<OwnerKey> {
    owners.iter().cloned().collect()
}

/// A reconcile that changed what a window shows and refused nothing.
fn changed() -> Reconciled {
    Reconciled {
        rejected: vec![],
        changed: true,
    }
}

/// Let every runnable task run, without moving the clock.
async fn settle() {
    for _ in 0..64 {
        tokio::task::yield_now().await;
    }
}

/// One driver with its engine, and the events its tasks queue.
struct Rig {
    driver: Driver,
    sessions: Sessions,
    events: mpsc::UnboundedReceiver<Event>,
}

impl Rig {
    fn new() -> Self {
        Self::with_limit(50)
    }

    /// A rig whose list pages hold at most `limit` rows.
    fn with_limit(limit: u32) -> Self {
        let (queue, events) = mpsc::unbounded_channel();
        let sink: Sink = Arc::new(move |event| {
            let _ = queue.send(event);
        });
        Self {
            driver: Driver::new(Handle::current(), sink),
            sessions: Sessions::new(limit),
            events,
        }
    }

    /// A window starts showing `owner`'s sessions, in one project or all.
    fn acquire(&mut self, owner: &OwnerKey, project: Option<&str>) -> ConsumerId {
        self.sessions.acquire(owner, project.map(str::to_owned))
    }

    /// Reconcile these links with no persona interest.
    fn bind(&mut self, bindings: &[Binding]) -> Reconciled {
        self.reconcile(bindings, &[], &[])
    }

    fn scope(&self, consumer: ConsumerId) -> Option<ScopeStatus> {
        self.sessions.status(consumer)
    }

    /// The row IDs a window shows, in ID order.
    fn ids(&self, consumer: ConsumerId) -> Vec<String> {
        self.sessions
            .projection(consumer)
            .map(|row| row.id.clone())
            .collect()
    }

    /// How long the next subscription is held back from now.
    fn pause(&self) -> Duration {
        self.driver.next_due().expect("a held subscription") - Instant::now()
    }

    fn reconcile(
        &mut self,
        bindings: &[Binding],
        personas: &[OwnerKey],
        refresh: &[OwnerKey],
    ) -> Reconciled {
        self.driver.reconcile(
            &mut self.sessions,
            bindings,
            &set(personas),
            &set(refresh),
            Instant::now(),
        )
    }

    /// The next event the tasks queued, once every runnable task has run.
    async fn event(&mut self) -> Event {
        settle().await;
        self.events.try_recv().expect("a queued event")
    }

    fn handle(&mut self, event: Event) -> bool {
        self.driver
            .handle(&mut self.sessions, event, Instant::now())
    }

    /// Hand the next queued event to the driver.
    async fn deliver(&mut self) -> bool {
        let event = self.event().await;
        self.handle(event)
    }

    fn status(&self, owner: &OwnerKey) -> PersonaStatus {
        self.driver.persona_status(owner)
    }

    fn choices(&self, owner: &OwnerKey) -> Option<&AppliedChoices> {
        self.sessions.persona_choices(owner)
    }

    fn revision(&self, owner: &OwnerKey) -> Revision {
        self.choices(owner).expect("applied choices").revision()
    }

    fn first_slot(&self, owner: &OwnerKey) -> String {
        self.choices(owner).expect("applied choices").slots()[0]
            .slot
            .persona
            .clone()
    }

    /// Nothing is queued, nothing is due, and a long wait sends nothing and
    /// queues nothing: the driver does not poll. Only for links with no
    /// call left waiting, since the wait would run their deadlines out.
    async fn assert_idle(&mut self, links: &[&Arc<Link>]) {
        let before: Vec<_> = links.iter().map(|link| link.sent()).collect();
        settle().await;
        assert!(self.events.try_recv().is_err(), "an event was queued");
        assert_eq!(self.driver.next_due(), None);
        tokio::time::advance(Duration::from_secs(600)).await;
        settle().await;
        assert!(self.events.try_recv().is_err(), "an event was queued");
        let after: Vec<_> = links.iter().map(|link| link.sent()).collect();
        assert_eq!(after, before);
    }
}

/// The owner a queued event answers for.
fn owner_of(event: &Event) -> &OwnerKey {
    match &event.0 {
        Kind::Personas { ticket, .. } => ticket.owner(),
        Kind::Notice { watch, .. } | Kind::Ended { watch, .. } => watch.owner(),
        Kind::Page { ticket, .. } => ticket.watch().owner(),
    }
}

/// No link saw a write, a method outside the reads, or an unscripted call.
fn assert_clean(links: &[&Arc<Link>]) {
    for link in links {
        assert_eq!(link.faults(), Vec::<String>::new());
    }
}

#[tokio::test(start_paused = true)]
async fn the_link_double_records_a_write_from_a_detached_task() {
    let link = Link::new();
    let conn = link.conn("paired-a");
    let task = tokio::spawn(async move {
        let write = crate::wire::conn::Write::new(conn, Arc::default());
        let _ = write
            .send(
                crate::wire::Op::CoreSessionSetPersonas,
                b"{}".to_vec(),
                crate::wire::call_options(),
            )
            .await;
    });
    settle().await;
    assert!(task.is_finished());
    assert_eq!(
        link.faults(),
        vec!["a write was attempted on prefrontal".to_owned()]
    );
}

#[tokio::test(start_paused = true)]
async fn construction_an_idle_reconcile_and_drop_send_nothing() {
    let link = Link::new();
    let mut rig = Rig::new();
    assert_eq!(rig.reconcile(&[], &[], &[]), Reconciled::default());
    assert_eq!(rig.status(&a()), PersonaStatus::NotRequested);
    // A bound computer nobody shows the choices of has nothing to read.
    let bound = rig.reconcile(&[bind(a(), 1, &link.conn("paired-a"))], &[], &[]);
    assert_eq!(bound, changed());
    rig.assert_idle(&[&link]).await;
    drop(rig);
    settle().await;
    assert_eq!(link.sent(), Vec::<String>::new());
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn dropping_the_driver_stops_its_tasks() {
    let link = Link::new();
    let release = link.hold();
    let mut rig = Rig::new();
    rig.reconcile(&[bind(a(), 1, &link.conn("paired-a"))], &[a()], &[]);
    settle().await;
    assert_eq!(link.sent(), vec![READ]);
    assert!(!release.is_closed());
    let Rig { driver, events, .. } = rig;
    drop(driver);
    settle().await;
    // The aborted task dropped the call waiting on the answer, and the sink
    // it held, which was the only sender of the event queue.
    assert!(release.is_closed());
    assert!(events.is_closed());
    assert_eq!(link.sent(), vec![READ]);
    assert_clean(&[&link]);
}
