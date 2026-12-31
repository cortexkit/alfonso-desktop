use std::sync::Arc;

use serde_json::{Value, json};
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::conn::{CancelWrite, PairedError, PairedFailure, fake};
use crate::wire::flows::overview_notice;

const ALL: Scope = None;
const ID: &str = "flow-phone-owned";
const STILL: &str = "The flow is still installed.";

/// Basal's recorded overview, read as a paired computer's.
fn overview() -> (Overview, Vec<String>) {
    let recorded: Value = serde_json::from_str(fixture!("flows-phone-v1/overview.json")).unwrap();
    overview_reply(&serde_json::to_vec(&json!({ "result": recorded })).unwrap()).unwrap()
}

fn without(id: &str) -> (Overview, Vec<String>) {
    let (mut overview, unreadable) = overview();
    overview.flows.retain(|flow| flow.id != id);
    (overview, unreadable)
}

fn notice(frame: &str) -> crate::wire::flows::OverviewEvent {
    let recorded: Value =
        serde_json::from_str(fixture!("flows-phone-v1/overview-watch.json")).unwrap();
    overview_notice(&serde_json::to_vec(&recorded[frame]).unwrap()).unwrap()
}

/// A computer reached over link 1 whose overview was read at 100.
fn read_once() -> There {
    let mut there = There::new(1);
    assert!(there.over_link(Some(1), 10));
    assert_eq!(there.standing(&ALL), Standing::Reading);
    let (changed, _) = there.take(&ALL, SnapshotEvent::Read(Ok(overview())), None, 100);
    assert!(changed);
    assert_eq!(there.standing(&ALL), Standing::Current);
    there
}

fn refused(code: &str) -> CallError {
    CallError::Module(ErrorBody::new(code, "synthetic"))
}

#[test]
fn why_a_computer_gave_nothing_is_told_apart() {
    for (error, trouble) in [
        (
            PairedError::Failed(PairedFailure::CannotBeReached).into(),
            Trouble::NoAnswer,
        ),
        (
            PairedError::Failed(PairedFailure::TimedOut).into(),
            Trouble::NoAnswer,
        ),
        (refused("module_reloading"), Trouble::NoAnswer),
        (
            PairedError::NotSent(PairedFailure::ReadNotShared).into(),
            Trouble::NotShared,
        ),
        (PairedError::OperationNotShared.into(), Trouble::NotShared),
        (refused("not_permitted"), Trouble::NotShared),
        (refused("caller_not_admitted"), Trouble::NotShared),
        (refused("unknown_method"), Trouble::TooOld),
        (
            PairedError::NotSent(PairedFailure::ComputerTooOld).into(),
            Trouble::TooOld,
        ),
        (
            PairedError::NotSent(PairedFailure::AppTooOld).into(),
            Trouble::AppTooOld,
        ),
    ] {
        assert_eq!(Trouble::of(&error), trouble, "{error}");
    }
}

/// A computer never read says so, and one read before keeps its rows with
/// the time they were last right.
#[test]
fn no_answer_keeps_what_was_read_and_says_since_when() {
    let mut never = There::new(1);
    assert!(never.unreached(&ALL));
    assert!(!never.unreached(&ALL), "said once");
    assert_eq!(never.standing(&ALL), Standing::NoAnswer { since: None });

    let mut there = read_once();
    let failed = SnapshotEvent::Read(Err("no answer".into()));
    let (changed, _) = there.take(&ALL, failed, Some(Trouble::NoAnswer), 200);
    assert!(changed);
    let since = Standing::NoAnswer { since: Some(100) };
    assert_eq!(there.standing(&ALL), since);
    assert!(there.holds(&ALL), "its rows stay");
}

/// While the watch is up, what it gave is right until the link goes.
#[test]
fn a_watched_overview_was_right_until_the_link_went() {
    let mut there = There::new(1);
    there.over_link(Some(1), 10);
    there.take(&ALL, notice("snapshot"), None, 100);
    assert!(there.over_link(None, 900));
    assert_eq!(
        there.standing(&ALL),
        Standing::NoAnswer { since: Some(900) }
    );
}

#[test]
fn a_computer_that_stops_sharing_takes_its_rows_with_it() {
    for (trouble, standing) in [
        (Trouble::NotShared, Standing::NotShared),
        (Trouble::TooOld, Standing::TooOld),
    ] {
        let mut there = read_once();
        let failed = SnapshotEvent::Read(Err("refused".into()));
        there.take(&ALL, failed, Some(trouble), 200);
        assert_eq!(there.standing(&ALL), standing);
        assert!(!there.holds(&ALL));
    }
}

/// What came over an earlier link shows, but only an overview over the new
/// one lets anything be pressed; an Uninstall readied before is let go.
#[test]
fn nothing_from_an_earlier_link_counts_for_the_next() {
    let mut there = read_once();
    there.flows.armed = Some((ID.into(), std::time::Instant::now()));
    there.over_link(Some(2), 300);
    assert_eq!(there.flows.armed, None);
    assert_ne!(there.standing(&ALL), Standing::Current);
    assert!(there.holds(&ALL));
    assert!(there.flows.watches.is_empty(), "the new link gets its own");
    there.take(&ALL, SnapshotEvent::Read(Ok(overview())), None, 400);
    assert_eq!(there.standing(&ALL), Standing::Current);
}

#[tokio::test]
async fn a_change_goes_once_and_says_how_it_went() {
    let lost = PairedError::Failed(PairedFailure::AnswerGone);
    let unsent = PairedError::NotSent(PairedFailure::CannotBeReached);
    for (reply, changed) in [
        (
            Ok(br#"{"result":{"changed":true}}"#.to_vec()),
            Changed::Done { changed: true },
        ),
        (Ok(b"not json".to_vec()), Changed::Unanswered),
        (Err(lost), Changed::Unanswered),
        (Err(unsent), Changed::NotSent(Trouble::NoAnswer)),
        (
            Err(fake::refused("managed_by_core", "", None)),
            Changed::Refused {
                code: "managed_by_core".into(),
                busy: false,
            },
        ),
    ] {
        let link = Arc::new(Answers(std::sync::Mutex::new((vec![reply], Vec::new()))));
        let conn = Conn::Paired {
            fingerprint: "reef".into(),
            link: link.clone(),
            name: None,
        };
        let write = Write::new(conn, Arc::<CancelWrite>::default());
        assert_eq!(uninstall_there(&write, ID).await, changed);
        let sent = &link.0.lock().unwrap().1;
        assert_eq!(
            sent[..],
            [(
                "basal",
                json!({"method": "flow.uninstall", "params": {"flow_id": ID}})
            )]
        );
    }
}

/// A link that answers its changes in turn and writes them down.
struct Answers(
    #[allow(clippy::type_complexity)]
    std::sync::Mutex<(
        Vec<Result<Vec<u8>, PairedError>>,
        Vec<(&'static str, Value)>,
    )>,
);

impl crate::wire::conn::PairedLink for Answers {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: std::time::Duration,
    ) -> crate::wire::conn::PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        unreachable!("a change is no read")
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _: crate::wire::ChangeOrder,
        head: Vec<u8>,
        _: Option<Vec<u8>>,
        _: std::time::Duration,
        _: &'a CancelWrite,
    ) -> crate::wire::conn::PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        let mut held = self.0.lock().unwrap();
        held.1
            .push((module, serde_json::from_slice(&head).unwrap()));
        let answer = held.0.pop().expect("sent once");
        Box::pin(async { answer })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: std::time::Duration,
    ) -> crate::wire::conn::PairedFuture<
        '_,
        Result<Box<dyn crate::wire::conn::PairedStream>, PairedError>,
    > {
        unreachable!("a change is no watch")
    }
}

/// A lost answer to an Uninstall is settled by the next read alone: gone, it
/// went through; still there, it is said; not read, that is said.
#[test]
fn a_lost_uninstall_is_settled_by_a_read() {
    let lost = || {
        let mut there = read_once();
        there.flows.begin_uninstall(ID);
        there.uninstalled(ID, &ALL, Changed::Unanswered, |_| STILL.into());
        assert_eq!(there.flows.uninstalling.as_deref(), Some(ID));
        assert_eq!(there.flows.failed, None, "nothing is claimed yet");
        assert!(there.flows.begin_list(&ALL), "a read is owed at once");
        there
    };
    let mut gone = lost();
    gone.take(&ALL, SnapshotEvent::Read(Ok(without(ID))), None, 200);
    assert_eq!((gone.flows.uninstalling, gone.flows.failed), (None, None));

    let mut kept = lost();
    kept.take(&ALL, SnapshotEvent::Read(Ok(overview())), None, 200);
    assert_eq!(kept.flows.uninstalling, None);
    assert_eq!(kept.flows.failed, Some((ID.into(), STILL.into())));

    let mut unread = lost();
    let failed = SnapshotEvent::Read(Err("no answer".into()));
    unread.take(&ALL, failed, Some(Trouble::NoAnswer), 200);
    assert_eq!(unread.flows.uninstalling, None);
    let said = Some((ID.into(), super::super::toggle::UNCHECKED.into()));
    assert_eq!(unread.flows.failed, said);
}
