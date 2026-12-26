//! A Check again on a first message whose answer was lost. The check alone
//! holds the computer's watch, lists once, and ends without repeating; the
//! driver never sends the message itself or any other write.

use super::*;
use crate::{
    quick_sessions::{
        FolderSnapshot, ModelRead, ModelSnapshot, OpenDraftId, OpenPicks, OpenPlace, OpenSnapshots,
        OpenState,
    },
    wire::{
        Op,
        head_model::{Choice, Choices, Selection},
    },
};

/// The editor whose first message is checked.
fn draft() -> OpenDraftId {
    OpenDraftId::new(1)
}

/// The recorded chat session's first message: what was picked for it, and
/// the model and folder reads that offered those picks.
struct Picked {
    owner: OwnerKey,
    picks: OpenPicks,
    models: Choices,
    folders: Vec<String>,
}

impl Picked {
    fn recorded() -> Self {
        let row = &recording("quick-sessions-v1.4", "open-chat.json")["reply"]["result"]["session"];
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let model: Selection = serde_json::from_value(row["model"].clone()).unwrap();
        let folder = text(&row["folder"]);
        Self {
            owner: OwnerKey::new(text(&row["computer"]["id"])),
            picks: OpenPicks {
                place: OpenPlace::Project {
                    id: text(&row["project_id"]),
                    folder: Some(folder.clone()),
                },
                runner: text(&row["runner"]),
                harness: text(&row["harness"]),
                model: Some(model.clone()),
                persona: Some(text(&row["persona"])),
            },
            models: Choices {
                catalog_version: "example-catalog".into(),
                empty_reason: None,
                runner_module: text(&row["runner"]),
                models: vec![Choice {
                    provider: model.provider,
                    model: model.model,
                    variants: vec![],
                    default_variant: None,
                    service_tiers: vec![],
                    pin_only: false,
                    billing: Default::default(),
                }],
            },
            folders: vec![folder],
        }
    }

    fn snapshots(&self) -> OpenSnapshots<'_> {
        OpenSnapshots {
            models: ModelSnapshot {
                owner: &self.owner,
                runner: &self.picks.runner,
                harness: &self.picks.harness,
                revision: 1,
                read: ModelRead::Read(&self.models),
            },
            folders: FolderSnapshot {
                owner: &self.owner,
                project_id: self.picks.place.project_id().unwrap_or_default(),
                revision: 1,
                approved: &self.folders,
            },
        }
    }
}

/// The page a check lists: the recorded project, from the start.
fn check_page() -> String {
    list(Some("proj_example"), None)
}

/// Reconcile the recorded computer's link with its persona choices shown.
fn reconcile(rig: &mut Rig, bindings: &[Binding]) -> Reconciled {
    rig.reconcile(bindings, &[recorded()], &[])
}

fn assert_ambiguous(rig: &Rig) {
    assert_eq!(
        rig.sessions.open_state(draft()),
        Some(&OpenState::Ambiguous)
    );
    assert_eq!(rig.sessions.open_draft(draft()).unwrap().text(), "Hello");
}

/// The recorded computer on a fresh link, its persona choices read through
/// the driver, and an editor whose first message was pressed but whose
/// answer was lost. The message's request is never sent: the engine only
/// learns of the press and of the lost answer.
async fn lost_first_message() -> (Rig, Arc<Link>, Vec<Binding>) {
    let mut rig = Rig::new();
    let link = Link::new();
    let bindings = vec![bind(recorded(), 1, &link.conn("paired-example"))];
    link.answer(starters());
    assert_eq!(reconcile(&mut rig, &bindings), changed());
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&recorded()), PersonaStatus::Ready);
    let picked = Picked::recorded();
    assert_eq!(picked.owner, recorded());
    assert!(
        rig.sessions
            .create_open_draft(draft(), recorded(), "Hello".into())
    );
    rig.sessions.set_open_picks(draft(), picked.picks.clone());
    let press = rig
        .sessions
        .review_open(draft(), picked.snapshots())
        .unwrap();
    let (ticket, request) = rig
        .sessions
        .press_open(
            draft(),
            &press,
            picked.snapshots(),
            "open-chat",
            "message-example",
        )
        .unwrap();
    assert_eq!(request.op(), Op::CoreSessionOpen);
    let lost = CallError::OutcomeUnknown("lost reply".into());
    assert!(rig.sessions.open_reply(&ticket, Err(&lost)));
    assert_ambiguous(&rig);
    // No window and no check: nothing holds a watch, so nothing is sent.
    assert_eq!(reconcile(&mut rig, &bindings), Reconciled::default());
    settle().await;
    assert_eq!(link.sent(), vec![READ]);
    (rig, link, bindings)
}

/// Press Check again, reconcile as the app must after it, and deliver the
/// watch's first notice, which sends the check's first page.
async fn start_check(rig: &mut Rig, link: &Link, bindings: &[Binding]) -> Stream {
    let stream = link.open_watch();
    rig.sessions.check_again(draft()).unwrap();
    assert!(rig.sessions.check_running(draft()));
    assert_eq!(reconcile(rig, bindings), Reconciled::default());
    settle().await;
    assert_eq!(link.sent(), vec![READ, WATCH]);
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(link.sent(), vec![READ.into(), WATCH.into(), check_page()]);
    stream
}

#[tokio::test(start_paused = true)]
async fn a_failed_check_again_ends_its_watch_and_is_not_repeated() {
    let (mut rig, link, bindings) = lost_first_message().await;
    link.answer(Answer::Now(refusal()));
    let stream = start_check(&mut rig, &link, &bindings).await;
    // The failed page is the check's answer: the attempt stays undecided.
    assert!(rig.deliver().await);
    settle().await;
    assert!(!rig.sessions.check_running(draft()));
    assert_ambiguous(&rig);
    let chat = RowKey {
        owner: recorded(),
        id: "qs_chat".into(),
    };
    assert!(rig.sessions.row(&chat).is_none());
    // Nothing else held the watch, so it stops, and nothing asks again.
    assert!(stream.is_dropped());
    assert_eq!(rig.sessions.subscribe_demand().count(), 0);
    assert_eq!(rig.sessions.list_demand().count(), 0);
    assert_eq!(reconcile(&mut rig, &bindings), Reconciled::default());
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![READ.into(), WATCH.into(), check_page()]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_broken_notice_under_a_running_check_stops_its_watch_without_an_end() {
    let (mut rig, link, bindings) = lost_first_message().await;
    let check_page_held = link.hold();
    let stream = start_check(&mut rig, &link, &bindings).await;
    assert!(!check_page_held.is_closed());
    // A broken frame may hide a change, so the engine drops the started
    // check, and with it the only hold on the watch.
    stream.raw(b"not a notice");
    assert!(rig.deliver().await);
    settle().await;
    assert!(!rig.sessions.check_running(draft()));
    assert_ambiguous(&rig);
    // The watch and the page on its way both stop.
    assert!(stream.is_dropped());
    assert!(check_page_held.is_closed());
    assert_eq!(rig.driver.next_due(), None);
    assert_eq!(rig.sessions.subscribe_demand().count(), 0);
    assert_eq!(reconcile(&mut rig, &bindings), Reconciled::default());
    rig.assert_idle(&[&link]).await;
    let sent = vec![READ.into(), WATCH.into(), check_page()];
    assert_eq!(link.sent(), sent);
    // No end was counted: a window's watch goes out at once, and its own end
    // waits the first step of one second, not the second step of two.
    let next = link.open_watch();
    let window = rig.acquire(&recorded(), None);
    assert_eq!(reconcile(&mut rig, &bindings), Reconciled::default());
    settle().await;
    let mut resent = sent;
    resent.push(WATCH.into());
    assert_eq!(link.sent(), resent);
    next.refuse();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(1));
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    assert_eq!(link.sent(), resent);
    assert_clean(&[&link]);
}
