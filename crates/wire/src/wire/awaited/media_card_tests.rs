//! The recorded waiting media job against the recorded Spending Tracker card
//! it waits on. The row comes from Agent Coordination's watch
//! (`awaited-work-approvals-v1.1`); the card comes from Approvals as a paired
//! phone lists, gets and watches it (`awaited-work-media-v1`). Both are read
//! through the same readers the app uses, so the join is shown on served
//! bytes rather than on a card rewritten to fit the row.

use serde_json::Value;

use super::{Jobs, Stream};
use crate::wire::consent::{
    self, Approvals, Card, Item, Spending, Update,
    media::{Mode, Period, Reason},
};

const CARD_ID: &str = "el_sample_spending_01";
const AGENT: &str = "agent-a";
/// After the card was filed (10,000 ms) and before it expires.
const NOW: i64 = 20_000;

/// The recorded watch's list while the job waits: its second frame, read
/// after the first as the app reads them, in order.
fn waiting() -> Jobs {
    let all: Value =
        serde_json::from_str(fixture!("awaited-work-approvals-v1.1/watch.json")).unwrap();
    let mut stream = Stream::default();
    let mut lists = all["frames"].as_array().unwrap().iter().map(|frame| {
        let (jobs, errors) = stream.frame(&serde_json::to_vec(frame).unwrap()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        jobs
    });
    let first = lists.next().unwrap();
    assert!(
        first.0.is_empty(),
        "the recording starts with nothing waiting"
    );
    lists.next().unwrap()
}

/// The card as `consent.list_pending` lists it, with nothing left unread.
fn listed() -> Card {
    let (cards, next, unreadable) = consent::page(fixture_bytes!(
        "awaited-work-media-v1/phone-list-reply.json"
    ))
    .unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert!(next.is_none());
    let [card]: [Card; 1] = cards.try_into().unwrap();
    card
}

/// The card as `consent.get` serves it, still in its `{"result": …}` frame.
fn got() -> Card {
    let reply: Value =
        serde_json::from_slice(fixture_bytes!("awaited-work-media-v1/phone-get-reply.json"))
            .unwrap();
    assert!(reply.get("result").is_some(), "the get reply is framed");
    consent::card(&reply).unwrap()
}

/// The card as the `consent.watch_pending` changed item carries it, which
/// is not framed.
fn watched() -> Card {
    match consent::item(fixture_bytes!("awaited-work-media-v1/phone-watch.json")).unwrap() {
        Item::Changed { card, cursor, .. } => {
            assert_eq!(cursor["version"], 1);
            *card
        }
        other => panic!("expected a changed card, read {other:?}"),
    }
}

/// This computer's approvals once its list has been read with `cards`.
fn approvals(cards: Vec<Card>) -> Approvals {
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(cards));
    approvals
}

fn chat() -> (String, String) {
    ("opencode".into(), "main-a".into())
}

/// The list, the get and the watch serve one card, and the reader keeps
/// every member of it that the approvals panel and the media budget card
/// show.
#[test]
fn the_phone_list_get_and_watch_read_as_one_whole_media_card() {
    let card = listed();
    assert_eq!(got(), card, "the get serves the listed card");
    assert_eq!(watched(), card, "the watch serves the listed card");

    assert_eq!(card.id, CARD_ID);
    assert_eq!(card.kind, "consent");
    assert_eq!(card.state, "pending");
    assert_eq!(card.title, "Approve media spending");
    assert_eq!(
        card.prompt,
        "Make one 10-second video? Estimated cost $1.12, $1.68 to reserve. \
         This would exceed a media allowance. Allow it once?"
    );
    assert_eq!(card.requester, "Spending Tracker");
    assert_eq!(card.subject.as_deref(), Some("reserved:astrocyte"));
    // The filer is Spending Tracker, so the subject names no agent; the
    // agent whose spending it is is named on the scope instead.
    assert_eq!(card.agent, None);
    assert_eq!(card.target.as_deref(), Some("Spending Tracker"));
    assert_eq!(card.target_kind.as_deref(), Some("spend"));
    let options: Vec<_> = card
        .options
        .iter()
        .map(|o| (o.id.as_str(), o.label.as_str(), o.effect.as_str()))
        .collect();
    assert_eq!(
        options,
        [
            ("allow_once", "Allow once", "grant"),
            ("deny", "Don't allow", "decline"),
        ]
    );
    assert_eq!(card.default.as_deref(), Some("deny"));
    assert_eq!(card.created_at, 10_000);
    assert_eq!(card.expires_at, Some(86_410_000));
    assert!(!card.high_priority);
    assert_eq!(card.require_presence, Some(true));
    assert_eq!(card.round, 0);
    assert!(card.can_grant());
    let facts: Vec<_> = card.facts.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(
        facts,
        [
            "Output",
            "Provider",
            "Model",
            "Cost",
            "Why approval is needed",
            "Alfonso video allowance",
            "Project media allowance",
            "Overall day limit",
        ]
    );
    assert_eq!(
        card.facts[3].1, "Estimated $1.12, $1.68 to reserve",
        "the cost fact keeps its value"
    );

    let scope = card.spend_scope.as_ref().expect("a spending card");
    assert_eq!(scope.agent_id.as_deref(), Some(AGENT));
    assert_eq!(scope.project_id.as_deref(), Some("example-project"));
    assert_eq!(scope.credential_id, None);
    let Spending::Media(request) = &scope.kind else {
        panic!("a readable media request, read {:?}", scope.kind);
    };
    assert_eq!(request.request_id, "example-exhausted");
    assert_eq!(request.workspace_id.as_deref(), Some("example-workspace"));
    let media = &request.media;
    assert_eq!(media.usage, "alfonso");
    assert_eq!(media.kind, "video");
    assert_eq!(media.provider, "example-provider");
    assert_eq!(media.model, "example-model");
    assert_eq!(media.output, "one 10-second video");
    assert_eq!(media.currency, "USD");
    assert_eq!(media.est_cost_nanos, 1_120_000_000);
    assert_eq!(media.max_cost_nanos, Some(1_680_000_000));
    assert_eq!(media.reason, Reason::Allowance);
    assert_eq!(media.rule_id.as_deref(), Some("agent-videos"));
    let rule = media.rule.as_ref().expect("the deciding rule");
    assert_eq!(
        rule.mode,
        Mode::Limit {
            period: Period::Once,
            limit_nanos: 2_000_000_000,
            spent_nanos: 1_880_000_000,
        }
    );
    let allowances: Vec<_> = media
        .allowances
        .iter()
        .map(|a| (a.rule_id.as_str(), a.balance.remaining_nanos))
        .collect();
    assert_eq!(
        allowances,
        [
            ("agent-videos", 120_000_000),
            ("project-media", 1_120_000_000)
        ]
    );
    let [limit] = media.limits.as_slice() else {
        panic!("one crossed limit, read {:?}", media.limits);
    };
    assert_eq!(limit.balance.subject.scope, "overall");
    assert_eq!(limit.resets_at_ms, 1_767_398_400_000);
}

/// The waiting row names the phone's card by id, and the agent the card's
/// spending is for is the row's owner, whichever of the three reads holds it.
#[test]
fn the_waiting_media_row_joins_the_card_the_phone_lists() {
    let jobs = waiting();
    let [row] = jobs.0.as_slice() else {
        panic!("one waiting job, read {:?}", jobs.0);
    };
    assert_eq!(row.card_id, CARD_ID);
    assert_eq!(row.agent_id, AGENT);
    assert_eq!(row.job.module, "media-a");
    assert_eq!(row.job.key, "voice-media-job");

    let mut cards = approvals(vec![listed()]);
    let joined = row.listed_card(&cards).expect("the listed card joins");
    assert_eq!(joined.id, row.card_id);
    assert_eq!(
        joined
            .spend_scope
            .as_ref()
            .and_then(|scope| scope.agent_id.as_deref()),
        Some(row.agent_id.as_str())
    );
    // The get and the watch replace the held card with an equal one, so the
    // join holds after either.
    assert!(
        !cards.refresh(None, Box::new(got())),
        "the get is the same card"
    );
    assert!(!cards.apply(Update::Changed(Box::new(watched()))));
    assert_eq!(row.listed_card(&cards), Some(&listed()));
}

/// A row whose card no list holds joins nothing: not before the list is
/// read, not when the list is empty, and not when it holds only other cards.
#[test]
fn a_waiting_row_whose_card_is_not_listed_joins_no_card() {
    let jobs = waiting();
    let row = &jobs.0[0];
    assert_eq!(row.listed_card(&Approvals::default()), None);
    assert_eq!(row.listed_card(&approvals(Vec::new())), None);
    let mut other = listed();
    other.id = "el_other".into();
    let cards = approvals(vec![other]);
    assert_eq!(row.listed_card(&cards), None);
    assert!(
        jobs.media(None, AGENT, &chat(), &cards, NOW).is_empty(),
        "no request is shown without its card"
    );
}

/// The recording names its job's module with a placeholder. As Voice and
/// Media's job, the same row shows the phone's real card as the request it
/// waits on.
#[test]
fn as_voice_and_media_s_job_the_row_shows_the_recorded_card_as_its_request() {
    let mut jobs = waiting();
    jobs.0[0].job.module = crate::wire::Op::ColliculusResult.module().into();
    let cards = approvals(vec![listed()]);
    let shown = jobs.media(None, AGENT, &chat(), &cards, NOW);
    let [request] = shown.as_slice() else {
        panic!("one request, read {shown:?}");
    };
    assert_eq!(request.card, CARD_ID);
    assert_eq!(request.task, "voice-media-job");
    assert_eq!(request.model, "example-model");
    assert_eq!(request.kind, "video");
    // Another agent's chat does not show it.
    assert!(jobs.media(None, "agent-b", &chat(), &cards, NOW).is_empty());
}
