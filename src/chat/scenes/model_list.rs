//! Pictures of a chat while CortexKit's list of AI models can't be used: a
//! message that waits, one its host gave back, and a reply that stopped
//! between two steps, from Occipital's recorded pages
//! (`fixtures/phone-reader-catalog-withdrawn-v1`). Nothing is sent.

use alfonso_core::wire::outbox::{self, SendState};
use alfonso_core::wire::transcript::{self, ModelList};

use crate::state::App;

macro_rules! recorded {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../fixtures/phone-reader-catalog-withdrawn-v1/",
            $name
        ))
    };
}
const GIVEN_BACK: &[u8] = recorded!("04-page-unsent-withdrawn.json");
const GIVEN_BACK_NOT_READ: &[u8] = recorded!("05-page-unsent-refresh-failed.json");
const STOPPED: &[u8] = recorded!("06-page-run-stopped-withdrawn.json");
const STOPPED_REPLACED: &[u8] = recorded!("07-page-run-stopped-replaced.json");
const STOPPED_UNREADABLE: &[u8] = recorded!("08-page-run-stopped-unreadable.json");

const SENT: &str = "scene-model-list";
const STUDIO: &str = "Studio";
const ACCOUNTS: &str = "this Fonso\u{2019}s model accounts are at their limit";
/// The longest name a computer is expected to have.
const LONG: &str =
    "The observatory\u{2019}s calibration workstation in the northern ridge building";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("chat-model-list-waiting", |s| {
        waiting(s, STUDIO, ModelList::Withdrawn)
    }),
    ("chat-model-list-waiting-unchecked", |s| {
        waiting(s, STUDIO, ModelList::Unchecked)
    }),
    ("chat-model-list-waiting-long", |s| {
        waiting(s, LONG, ModelList::Unchecked)
    }),
    // Refused for ten minutes, so the app no longer tries it.
    ("chat-model-list-ended", |s| {
        refused(s, STUDIO, "", Some(ModelList::Withdrawn), 10)
    }),
    // The other refusals that name no time.
    ("chat-refused-account-untimed", |s| {
        refused(s, STUDIO, ACCOUNTS, None, 0)
    }),
    ("chat-refused-account-ended", |s| {
        refused(s, STUDIO, ACCOUNTS, None, 10)
    }),
    ("chat-model-list-given-back", |s| {
        given_back(s, STUDIO, GIVEN_BACK)
    }),
    ("chat-model-list-given-back-unchecked", |s| {
        given_back(s, STUDIO, GIVEN_BACK_NOT_READ)
    }),
    ("chat-model-list-given-back-long", |s| {
        given_back(s, LONG, GIVEN_BACK_NOT_READ)
    }),
    ("chat-model-list-stopped", |s| stopped(s, STUDIO, STOPPED)),
    ("chat-model-list-stopped-unchecked", |s| {
        stopped(s, STUDIO, STOPPED_UNREADABLE)
    }),
    ("chat-model-list-stopped-long", |s| {
        stopped(s, LONG, STOPPED_UNREADABLE)
    }),
    ("chat-model-list-stopped-replaced", |s| {
        stopped(s, STUDIO, STOPPED_REPLACED)
    }),
];

/// Puts a message of the person's in the sample chat, on `computer`.
fn message(s: &mut App, computer: &str, state: SendState) -> bool {
    let Some(agent) = super::show(s) else {
        return false;
    };
    *s.data.this_computer = Some(computer.into());
    let mut sent = outbox::new_sent(
        &agent,
        &("broca".into(), "sample-model-list".into()),
        "Did the printer script keep the old slips beside the new ones?".into(),
        Vec::new(),
        s.model.now,
        false,
        &s.data.transcripts,
    );
    sent.id = SENT.into();
    sent.state = state;
    s.data.outbox.sent.push(sent);
    true
}

/// A message refused because of `list`, once its line says that it waits.
fn waiting(s: &mut App, computer: &str, list: ModelList) {
    refused(s, computer, "", Some(list), 0);
}

/// A message refused `minutes` ago for `reason`, or because of `list`, with
/// no time named, as it stands now.
fn refused(s: &mut App, computer: &str, reason: &str, list: Option<ModelList>, minutes: i64) {
    if !message(s, computer, SendState::Sending) {
        return;
    }
    let wall = s.clock.now();
    s.data.outbox.apply_delivery_at(
        SENT,
        outbox::Delivery {
            state: SendState::TryLater(reason.into()),
            refusal: None,
            uploads: Vec::new(),
            id: SENT.into(),
            wait: None,
            renew: false,
            holder_changed: false,
            unreachable: false,
            for_now: Some(outbox::ForNow {
                account: reason == ACCOUNTS,
                model_list: list,
                named: None,
            }),
        },
        wall - minutes * 60_000,
    );
    s.data.outbox.due_retries_at(0., wall);
    s.data
        .outbox
        .due_retries_at(alfonso_core::wire::unsent::MARK_AFTER.as_secs_f64(), wall);
}

/// A message its host took and gave back a minute ago, as `recorded` lists
/// it.
fn given_back(s: &mut App, computer: &str, recorded: &[u8]) {
    if !message(s, computer, SendState::Taken) {
        return;
    }
    let wall = s.clock.now();
    let page = transcript::page(recorded).expect("the recorded page reads");
    let mut entry = page.queued.into_iter().next().expect("one send given back");
    entry.client_message_id = SENT.into();
    entry.ended_at_ms = Some(wall - 60_000);
    s.data.outbox.apply_queue_entry(SENT, &entry, wall);
}

/// A reply that stopped between two steps, as `recorded` shows the chat a
/// minute later.
fn stopped(s: &mut App, computer: &str, recorded: &[u8]) {
    let Some(agent) = super::show(s) else { return };
    *s.data.this_computer = Some(computer.into());
    let key = super::running_session(s, &agent);
    let page = transcript::page(recorded).expect("the recorded page reads");
    if let Some(at) = page.messages.iter().filter_map(|m| m.created_at_ms).max() {
        s.pin_sample_time(at + 60_000);
    }
    s.data
        .transcripts
        .apply_update(&key, 0, transcript::Update::Page(page));
    s.data.transcripts.apply_update(
        &key,
        0,
        transcript::Update::Readable(transcript::Readable::Ready),
    );
    s.project_recorded_chat();
}
