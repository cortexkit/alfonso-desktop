//! The last proofs of a full review, drawn from verified reviews through
//! the real review service and its adapters, all offline:
//!
//! - Each reference picture's state (the reference pictures aren't in this
//!   repository), drawn from a review the SDK or the paired check verified: this
//!   computer's daemon pushes the local ones over its offline connection, and the
//!   paired computer's watch delivers the recorded device notices. The dialog draws
//!   the reference picture's words, except where those example words were never a
//!   verified review: the synthetic Cedar reviews' own check codes, and the device
//!   vector's "Example Device", which the reference state shows as "Example App".
//!   Those differences are printed for the report. - At each window size, in both
//!   themes and with the entries' words half again as large, the last item is
//!   measured whole in Rune's own element list before Approve acts. Presses before
//!   that pass nothing; one press after it opens one check and sends one answer. -
//!   Made-up private words in a review, in notices that are refused and in replies
//!   nobody knows stay out of logs, Debug output and saved state, while the review
//!   itself still shows its own.

use std::collections::VecDeque;
use std::path::PathBuf;

use alfonso_core::log::capture;
use alfonso_core::wire::paired_approval::presence::ReviewAnswerRefusal;
use subc_protocol::{Frame, FrameType};

use super::*;

#[tokio::test]
async fn each_test_window_runtime_starts_its_own_deadlines() {
    let first = Fixture::one((980., 640.));
    let _ = crate::gate::now(&first.rt.state);
    let mut second = Fixture::one((980., 640.));
    let origin = second.rt.state.gate_epoch;
    second.rt.update(|s, _| s.gate_clock = 2.);
    assert_eq!(
        crate::gate::now(&second.rt.state),
        origin + Duration::from_secs(2)
    );
}

/// A manual frame would hide a missing wake. Advance only to times the
/// dialog requested, with no background activity or input to drive it.
#[tokio::test]
async fn a_full_review_alone_schedules_its_clock() {
    let mut f = Fixture::one((980., 640.));
    f.rt.update(|s, _| crate::pages::scene_add(s, "Blank"));
    assert_eq!(f.rt.state.view().title(), "Blank");
    crate::screen_tests::settle(&mut f.rt, 5);
    assert_eq!(f.rt.wake_deadline(), None);
    let notice = targeted();
    let wall = notice["expires_at_ms"].as_i64().unwrap() - 8_000;
    let first = feed_at(&mut f, &notice, wall).unwrap();
    f.show(&first);
    let clock = |rt: &Runtime<App>| {
        drawn(rt, "review-clock")
            .and_then(|el| el.text)
            .unwrap_or_else(|| end_line(rt))
    };
    assert_eq!(clock(&f.rt), "0:08");
    let until = f.rt.clock() + 8.;
    let mut ticks = Vec::new();
    while let Some(at) = f.rt.wake_deadline().filter(|at| *at <= until) {
        assert!(ticks.len() < 32, "scheduled wakes did not reach expiry");
        f.rt.frame((at - f.rt.clock()).max(0.));
        ticks.push(clock(&f.rt));
        if clock(&f.rt) == words::EXPIRED {
            break;
        }
    }
    assert!(ticks.iter().any(|t| t == "0:07"), "{ticks:?}");
    assert_eq!(clock(&f.rt), words::EXPIRED, "{ticks:?}");
    assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE));
    assert_eq!(f.run_checks(), 0);
    assert_eq!(f.checks(), 0);
    assert!(f.send().await.is_empty());
    assert!(f.link.answers().is_empty());
}
use crate::dialog::presence_review::tests::{
    self as pictures, CEDAR, EXPIRES, cedar_header, cedar_sections, daemon_case, frozen, step_of,
    text,
};
use crate::dialog::presence_review::{CODE_KEY, CONTENT, HINT_KEY, LARGER, SOURCE_KEY};
use crate::source::approval_key::operator_local::tests::{
    OPS, Play, Wire, recorded_call, serving, watch_record,
};
use crate::ui::scale::{BODY, TEXT};

mod review_drop;

#[tokio::test]
async fn count_every_intermediate_upgrade_state() {
    let data: Value = serde_json::from_slice(
        &std::fs::read("fixtures/operator-review-v1/service-samples.json").unwrap(),
    )
    .unwrap();
    let case = &data["service_reviews"][1];
    let header = [
        text(&data, "computer_name"),
        "CortexKit",
        text(&data, "opened_by"),
        text(case, "request_id"),
    ];
    let title = text(case, "summary");
    let (canonical, digest) = frozen(
        header,
        title,
        &[
            ("What will happen", vec![(title, None)]),
            ("Who asked", vec![("a local program", None)]),
        ],
    );
    let pushed = Pushed {
        header: header.map(Into::into),
        summary: title.into(),
        expires: EXPIRES,
        canonical,
        digest,
    };
    let mut f = Fixture::one((1120., 720.));
    f.rt.window_focus(true);
    let (mut wire, mut play, identity) = local(&mut f, &pushed, SHOWN).await;
    f.show(&identity);
    let mut gpu = crate::screen_tests::gpu::Pictures::sized(1120, 720);
    let mut report = |f: &mut Fixture, text: &str| {
        let labels =
            f.rt.elements()
                .into_iter()
                .filter(|el| !el.inert && !el.exiting && el.visible[3] > 0.)
                .filter_map(|el| el.text)
                .filter(|t| {
                    t.contains("pprov")
                        || t.contains("eclin")
                        || t.contains("erify it")
                        || t.contains("croll to")
                        || t.contains("nswer")
                })
                .collect::<Vec<_>>();
        let (yes, no) = (live(&f.rt, APPROVE), live(&f.rt, DECLINE));
        println!(
            "{text}: approve live {yes}, decline live {no}, labels {labels:?} busy {}",
            busy(&f.rt)
        );
        rune::render::write_png(
            &PathBuf::from(format!("out/{text}.png")),
            1120,
            720,
            &gpu.capture(&mut f.rt),
        )
        .unwrap();
    };
    report(&mut f, "ready");
    let positions = |rt: &Runtime<App>| [APPROVE, DECLINE].map(|key| drawn(rt, key).unwrap().rect);
    let ready = positions(&f.rt);
    assert!(live(&f.rt, APPROVE) && live(&f.rt, DECLINE));
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    let request = answered(&mut wire, pushed.request_id(), "approve").await;
    step(&mut f.rt, 1. / 60.);
    report(&mut f, "pressed");
    assert_eq!(positions(&f.rt), ready);
    assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE));
    f.rt.window_focus(false);
    step(&mut f.rt, 1. / 60.);
    report(&mut f, "inactive");
    assert_eq!(positions(&f.rt), ready);
    assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE));
    take_local(&mut f.rt, &mut play, "the local check", |s| {
        local_row(s, pushed.request_id())
            .is_some_and(|(_, st, _, _)| st == LocalStatus::AwaitingReply)
    })
    .await;
    settle(&mut f.rt);
    report(&mut f, "waiting");
    assert!(busy(&f.rt));
    assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE));
    let mut held = None;
    for i in 0..32 {
        if i % 2 == 0 {
            f.rt.update(|s, _| held = s.data.approval_keys.local_reviews.take());
        } else {
            f.rt.update(|s, _| s.data.approval_keys.local_reviews = held.take());
        }
        step(&mut f.rt, 0.15);
        if i == 0 {
            report(&mut f, "unlisted");
        }
        if i == 1 {
            report(&mut f, "relisted");
        }
        assert!(busy(&f.rt));
        assert!(shows(&f.rt, words::APPROVING));
        assert_eq!(positions(&f.rt), ready);
        assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE));
    }
    wire.quiet().await;
    wire.send(
        &request,
        FrameType::Response,
        &json!({"op":OPS[1],"outcome":"confirmed"}),
    )
    .await;
    take_local(&mut f.rt, &mut play, "answer", |s| {
        local_row(s, pushed.request_id()).is_some_and(|(_, st, _, _)| st == LocalStatus::Confirmed)
    })
    .await;
    f.rt.window_focus(true);
    settle(&mut f.rt);
    assert!(!shows(&f.rt, title));
    assert_eq!(f.checks(), 0);
}

/// The check codes the synthetic Cedar reviews verify to, short and long. The
/// reference pictures show 7EA-2B1 and D56-2AE, which no review carries.
const CEDAR_SHORT_CODE: &str = "0C6-EAC";
const CEDAR_LONG_CODE: &str = "E48-128";

/// The daemon's number for its review watch, as its recordings have it.
const WATCH: u64 = 7;

/// The window's time from a review's arrival to the moment its state is
/// compared: opening it, three frames, and the input gate's wait.
const SHOWN: Duration = Duration::from_millis(650);
/// The second `pictures::WHEEL` replay plays for, until the list's end is pictured.
const WHEELED: Duration = Duration::from_secs(1);
/// Three frames, for a reply to be drawn.
const SETTLED: Duration = Duration::from_millis(50);

/// The wall time a review's arrival is stamped with when it arrives `lead` before
/// the moment its state is compared, so that its clock reads 1:54 then, as the
/// reference pictures hold it: 113.5 seconds left, half a second from either edge
/// of that reading.
fn receipt_wall(expires: u64, lead: Duration) -> i64 {
    expires as i64 - 113_500 - lead.as_millis() as i64
}

/// A review as its source sends it: its canonical bytes, encoded as both
/// the daemon's watch and a paired notice carry them, and what is sent
/// beside them.
struct Pushed {
    /// The computer, asking module, opener and request id it was frozen with.
    header: [String; 4],
    summary: String,
    expires: u64,
    canonical: String,
    digest: String,
}

impl Pushed {
    /// The synthetic Cedar review the reference states use, short or `long`.
    fn cedar(long: bool) -> Self {
        let header = cedar_header(long);
        let (canonical, digest) = frozen(header, CEDAR, &cedar_sections(long));
        Self {
            header: header.map(Into::into),
            summary: CEDAR.into(),
            expires: EXPIRES,
            canonical,
            digest,
        }
    }

    /// The review of daemon sample `number`, as the daemon froze it.
    fn recorded(number: usize) -> Self {
        let case = daemon_case(number, 0);
        let frozen = step_of(&case, "kind", "canonicalize");
        let fields = &frozen["fields"];
        let request = &step_of(&case, "direction", "to_daemon")["body"];
        Self {
            header: ["computer_name", "asked_by", "opened_by", "request_id"]
                .map(|key| text(fields, key).to_owned()),
            summary: text(request, "summary").into(),
            expires: fields["expires_at_ms"].as_u64().unwrap(),
            canonical: text(frozen, "canonical").into(),
            digest: text(frozen, "review_digest").into(),
        }
    }

    fn request_id(&self) -> &str {
        &self.header[3]
    }

    /// The daemon's push that opens it on its review watch.
    fn open(&self) -> Value {
        json!({
            "event": "open",
            "watch": WATCH,
            "request_id": self.request_id(),
            "review_digest": self.digest,
            "expires_at_ms": self.expires,
            "summary": self.summary,
            "canonical": self.canonical,
        })
    }

    /// The paired computer's notice `base`, carrying this review in place
    /// of its own.
    fn notice(&self, base: &Value) -> Value {
        let mut notice = base.clone();
        let [computer, asked_by, opened_by, request_id] = &self.header;
        for (key, value) in [
            ("computer_name", computer),
            ("asked_by", asked_by),
            ("opened_by", opened_by),
            ("request_id", request_id),
            ("summary", &self.summary),
            ("review", &self.canonical),
            ("review_digest", &self.digest),
        ] {
            notice[key] = json!(value);
        }
        notice["expires_at_ms"] = json!(self.expires);
        notice
    }
}

/// This computer's daemon, offline, and the real local service following
/// its review watch for the window of `f`. Its snapshot lists `pushed`,
/// which arrives `lead` before the moment the test compares. Gives the
/// daemon's side, the service and the review's identity.
async fn local(f: &mut Fixture, pushed: &Pushed, lead: Duration) -> (Wire, Play, ReviewIdentity) {
    let mut wire = Wire::connect().await;
    let mut play = serving();
    // The arrival's clock pair: the wall time that makes the clock read
    // 1:54 when compared, at the window's own clock.
    *play.time.lock().unwrap() = (
        receipt_wall(pushed.expires, lead),
        crate::gate::now(&f.rt.state),
    );
    play.offer(&wire, &OPS);
    let watching = recorded_call(&mut wire, watch_record()).await;
    for push in [
        json!({"event": "snapshot_begin", "watch": WATCH, "count": 1}),
        pushed.open(),
        json!({"event": "snapshot_end", "watch": WATCH}),
    ] {
        wire.send(&watching, FrameType::Push, &push).await;
    }
    let id = pushed.request_id().to_owned();
    take_local(&mut f.rt, &mut play, "the local review", |s| {
        local_row(s, &id).is_some_and(|(_, _, answers, _)| answers)
    })
    .await;
    let (identity, ..) = local_row(&f.rt.state, &id).unwrap();
    (wire, play, identity)
}

/// The local review `id` as the service lists it: its identity, where it
/// stands, whether a press can answer it, and its verified check code.
fn local_row(s: &App, id: &str) -> Option<(ReviewIdentity, LocalStatus, bool, String)> {
    let (_, rows) = s.data.approval_keys.local_reviews.as_ref()?;
    rows.iter()
        .find(|row| row.0.identity().request_id() == id)
        .map(|row| {
            (
                row.0.identity().clone(),
                row.3,
                row.4.is_some(),
                row.0.presentation().check_code().to_owned(),
            )
        })
}

/// The daemon's side of a local answer: the SDK's request answering `id`
/// with `decision`, as the next thing it was sent.
async fn answered(wire: &mut Wire, id: &str, decision: &str) -> Frame {
    let request = wire.next().await;
    assert_eq!(request.header.ty, FrameType::Request);
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(
        (
            body["op"].as_str(),
            body["request_id"].as_str(),
            body["decision"].as_str()
        ),
        (Some(OPS[1]), Some(id), Some(decision))
    );
    request
}

/// Opens what the reference review stands over: Test VM's card, which a review
/// shown in this window then covers, as `approval-key-card-set-up` draws it. A
/// dialog over another is inset from the window's top and bottom, so the review has
/// the reference pictures' height.
fn backdrop(f: &mut Fixture) {
    let (_, scene) = crate::dialog::presence_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "approval-key-card-set-up")
        .expect("the card's scene");
    let scene = *scene;
    f.rt.update(move |s, _| scene(s));
    settle(&mut f.rt);
}

/// What the frame just drawn shows of the list's last item, as Rune's own
/// element list measures what that frame painted: the item's rect, the part
/// of it left visible, and the list's viewport.
fn last_item(rt: &Runtime<App>) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let elements = rt.elements();
    let shown = |element: &&ElementInfo| !element.exiting && !element.inert;
    let item = elements
        .iter()
        .rev()
        .filter(shown)
        .find(|element| element.key.as_deref().is_some_and(is_item))
        .expect("the list has a last item");
    let viewport = elements
        .iter()
        .filter(shown)
        .find(|element| element.key.as_deref() == Some(CONTENT))
        .expect("the list's viewport is drawn");
    (item.rect, item.visible, viewport.visible)
}

/// Whether every point of an item `height` tall lies in one of `spans`,
/// each a part of it some frame showed, from its own top.
fn covered(spans: &mut [[f32; 2]], height: f32) -> bool {
    spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut reached = 0.;
    for [top, bottom] in spans.iter() {
        if *top > reached + 0.5 {
            return false;
        }
        reached = f32::max(reached, *bottom);
    }
    reached >= height - 0.5
}

/// Replays `pictures::WHEEL` on the list: one wheel move 0.3 s in, through real
/// scrolling, and the frames up to the moment the end was pictured.
fn wheel(rt: &mut Runtime<App>) {
    let (at, [x, y, dy], frames) = pictures::WHEEL;
    rt.set_wheel_glide(true);
    for frame in 0..frames {
        if frame == at {
            rt.wheel(x, y, dy);
        }
        step(rt, 1. / 60.);
    }
}

/// What the verified review in `rt` draws, against the reference state `state`
/// drawn by the same dialog from its example words: every keyed word, Approve,
/// Decline and the hint the same, but for the `permitted` differences, each a key
/// with the reference words and the verified ones. Each permitted difference must
/// be drawn, and is printed for the report.
fn against_picture(rt: &Runtime<App>, state: &str, permitted: &[(&str, &str, &str)]) {
    let approved = pictures::approved(state, 1.);
    let (verified, picture) = (pictures::words(rt), pictures::words(&approved));
    let keys =
        |words: &[(String, String)]| words.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
    assert_eq!(
        keys(&verified),
        keys(&picture),
        "{state}: the same parts in the same order"
    );
    let mut found = Vec::new();
    for ((key, drawn), (_, approved)) in verified.iter().zip(&picture) {
        if drawn == approved {
            continue;
        }
        let difference = (key.as_str(), approved.as_str(), drawn.as_str());
        assert!(
            permitted.contains(&difference),
            "{state}: {key} draws {drawn:?} where the approved picture has {approved:?}"
        );
        println!("{state}: {key}: verified {drawn:?}; the approved picture's example {approved:?}");
        found.push(difference);
    }
    assert_eq!(found.len(), permitted.len(), "{state}: {found:?}");
    for key in [APPROVE, DECLINE] {
        assert_eq!(live(rt, key), live(&approved, key), "{state}: {key}");
    }
    assert_eq!(
        drawn(rt, HINT_KEY).is_some(),
        drawn(&approved, HINT_KEY).is_some(),
        "{state}: the hint"
    );
}

/// Whether `key` names the review's list item: an entry's row, or the
/// "None" of an empty section.
fn is_item(key: &str) -> bool {
    let Some(rest) = key.strip_prefix("review-") else {
        return false;
    };
    let mut parts = rest.split('-');
    let number = |part: Option<&str>| part.is_some_and(|part| part.parse::<usize>().is_ok());
    number(parts.next())
        && parts
            .next()
            .is_some_and(|part| part == "none" || part.parse::<usize>().is_ok())
        && parts.next().is_none()
}

/// Whether the frame just drawn shows the list's last item whole inside
/// the list's viewport and the window, as Rune's own element list measures
/// what that frame painted.
fn whole_in_sight(rt: &Runtime<App>) -> bool {
    let (item, visible, viewport) = last_item(rt);
    let (wide, high) = rt.viewport();
    let inside = |rect: [f32; 4], within: [f32; 4]| {
        rect[0] >= within[0] - 0.5
            && rect[1] >= within[1] - 0.5
            && rect[0] + rect[2] <= within[0] + within[2] + 0.5
            && rect[1] + rect[3] <= within[1] + within[3] + 0.5
    };
    item[3] > 0.
        && inside(item, viewport)
        && inside(item, [0., 0., wide, high])
        && visible
            .iter()
            .zip(item)
            .all(|(seen, whole)| (seen - whole).abs() <= 0.5)
}

/// Checks that every entry's label and detail are drawn whole, in their
/// type style, half again as large when `larger`.
fn every_entry_whole(rt: &Runtime<App>, larger: bool, label: &str) {
    let factor = if larger { LARGER } else { 1. };
    let mut checked = 0;
    for element in rt.elements() {
        let Some(key) = element.key.as_deref().filter(|_| !element.exiting) else {
            continue;
        };
        let style = match key.rsplit_once('-') {
            Some((item, "label")) if is_item(item) => BODY,
            Some((item, "detail")) if is_item(item) => TEXT,
            _ => continue,
        };
        let [width, height] = element.text_size.expect("text has a size");
        assert!(
            !element.text_cut && width <= element.rect[2] + 0.5 && height <= element.rect[3] + 0.5,
            "{label}: {key} is cut: {width}x{height} in {:?}",
            element.rect
        );
        let drawn = element.text_style.as_ref().expect("text has a style");
        assert!(
            (drawn.size - style.size * factor).abs() < 0.01
                && (drawn.line_height - style.line_height * factor).abs() < 0.01,
            "{label}: {key} is drawn at {} on {}",
            drawn.size,
            drawn.line_height
        );
        checked += 1;
    }
    assert!(checked > 0, "{label}: no entry was drawn");
}

/// The reference pictures' local states, each from a review this computer's daemon
/// pushed and the SDK verified on its way in, drawn by the real review service at
/// the reference pictures' size: the reference words but for the Cedar reviews' own
/// check codes. The unread long list passes no press and asks the daemon nothing;
/// the end of it is reached by replaying `pictures::WHEEL`; the cancelled line
/// follows the daemon's real "check failed" reply to a real press. Each read list
/// then answers one press with exactly one answer to the daemon.
#[tokio::test]
async fn the_local_pictures_draw_from_reviews_the_daemon_pushed() {
    let short = (CODE_KEY, "7EA-2B1", CEDAR_SHORT_CODE);
    let long = (CODE_KEY, "D56-2AE", CEDAR_LONG_CODE);
    for (state, pushed, permitted, lead) in [
        ("1-local", Pushed::cedar(false), vec![short], SHOWN),
        ("2-long", Pushed::cedar(true), vec![long], SHOWN),
        ("3-end", Pushed::cedar(true), vec![long], SHOWN + WHEELED),
        (
            "4-cancelled",
            Pushed::cedar(false),
            vec![short],
            SHOWN + SETTLED,
        ),
        ("7-small", Pushed::recorded(1), vec![], SHOWN),
    ] {
        let mut f = Fixture::one(pictures::picture_size(state));
        backdrop(&mut f);
        let (mut wire, mut play, identity) = local(&mut f, &pushed, lead).await;
        let id = pushed.request_id().to_owned();
        f.show(&identity);
        match state {
            "2-long" => {
                assert!(
                    !live(&f.rt, APPROVE),
                    "{state}: the long list starts unread"
                );
                for how in [By3::Pointer, By3::ScreenReader, By3::Return] {
                    press_on(&mut f.rt, APPROVE, how);
                    let passed = crate::gate::take_authorized();
                    assert!(passed.is_empty(), "{state}: {how:?} {:?}", answers(&passed));
                }
            }
            "3-end" => wheel(&mut f.rt),
            "4-cancelled" => {
                press_on(&mut f.rt, APPROVE, By3::Pointer);
                assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
                let request = answered(&mut wire, &id, "approve").await;
                let failed = json!({"op": OPS[1], "outcome": "check_failed"});
                wire.send(&request, FrameType::Response, &failed).await;
                take_local(&mut f.rt, &mut play, "the cancelled check", |s| {
                    local_row(s, &id)
                        .is_some_and(|(_, status, ..)| status == LocalStatus::CheckFailed)
                })
                .await;
                settle(&mut f.rt);
            }
            _ => {}
        }
        against_picture(&f.rt, state, &permitted);
        let (_, _, _, code) = local_row(&f.rt.state, &id).unwrap();
        let verified = match state {
            "7-small" => "AD8-0DF",
            "1-local" | "4-cancelled" => CEDAR_SHORT_CODE,
            _ => CEDAR_LONG_CODE,
        };
        assert_eq!(code, verified, "{state}");
        if state == "2-long" {
            // Read by keyboard, the same list answers once.
            f.rt.key(KeyEvent {
                key: Key::End,
                mods: Mods::default(),
            });
            settle(&mut f.rt);
            assert!(whole_in_sight(&f.rt) && live(&f.rt, APPROVE), "{state}");
        }
        wait_out(&mut f.rt);
        press_on(&mut f.rt, APPROVE, By3::Pointer);
        assert_eq!(
            answers(&crate::gate::take_authorized()),
            ["review.approve"],
            "{state}"
        );
        answered(&mut wire, &id, "approve").await;
        wire.quiet().await;
        assert_eq!(
            f.checks(),
            0,
            "{state}: the daemon checks the person, not the key store"
        );
    }
}

/// The reference pictures' paired states, from the recorded device notices the
/// paired check verified, drawn by the real review service: the shared one exactly
/// as in its reference, and the one only this computer may answer as the device
/// vector has it, "Opened by Example Device" with its check code AF2-7F0, where the
/// reference example reads "Example App". One press opens one check and sends one
/// answer.
#[tokio::test]
async fn the_paired_pictures_draw_from_the_recorded_device_notices() {
    let example = "Example Module on Example Computer \u{b7} Opened by Example";
    let (app, device) = (format!("{example} App"), format!("{example} Device"));
    for (state, notice, permitted) in [
        ("5-paired", shared(), vec![]),
        (
            "6-targeted",
            targeted(),
            vec![(SOURCE_KEY, app.as_str(), device.as_str())],
        ),
    ] {
        let mut f = Fixture::one(pictures::picture_size(state));
        backdrop(&mut f);
        let wall = receipt_wall(notice["expires_at_ms"].as_u64().unwrap(), SHOWN);
        let identity = feed_at(&mut f, &notice, wall).expect("the notice is listed");
        f.show(&identity);
        against_picture(&f.rt, state, &permitted);
        press_on(&mut f.rt, APPROVE, By3::Pointer);
        assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
        assert_eq!(f.run_checks(), 1, "{state}");
        assert_eq!(f.checks(), 1, "{state}: one system check");
        assert_eq!(f.send().await, [Some(ReviewAnswerStatus::Acknowledged)]);
        assert_eq!(
            f.link.answers(),
            [(
                "approve".into(),
                notice["request_id"].as_str().unwrap().into()
            )],
            "{state}"
        );
    }
}

/// At 980 by 640, 1280 by 800 and 1920 by 1200, in both themes, with the entries
/// drawn as usual and half again as large: a long synthetic review and the daemon's
/// 65,536-byte review, each in a paired notice larger than that, over the card the
/// reference states show. Approve acts exactly when Rune's element list has shown
/// the last item whole inside the list's viewport: in one frame when it fits there,
/// and over frames that together leave no part of it unseen when it is taller.
/// Before that, presses pass nothing and open no check. Then one press passes the
/// gate once, opens one check and sends one answer.
#[tokio::test]
async fn every_size_theme_and_text_size_reads_the_last_item_before_one_answer() {
    let inputs = [
        ("cedar-long", Pushed::cedar(true)),
        ("65536-bytes", Pushed::recorded(2)),
    ];
    assert_eq!(
        URL_SAFE_NO_PAD
            .decode(&inputs[1].1.canonical)
            .unwrap()
            .len(),
        65_536
    );
    for (name, pushed) in &inputs {
        let notice = pushed.notice(&targeted());
        if *name == "65536-bytes" {
            // The notice is larger than the canonical limit it carries.
            assert!(serde_json::to_vec(&notice).unwrap().len() > 65_536);
        }
        for size in [(980., 640.), (1280., 800.), (1920., 1200.)] {
            for dark in [false, true] {
                for larger in [false, true] {
                    let label = format!(
                        "{name} at {}x{}, {}, {} text",
                        size.0,
                        size.1,
                        if dark { "dark" } else { "light" },
                        if larger { "150%" } else { "normal" },
                    );
                    let mut f = Fixture::one(size);
                    backdrop(&mut f);
                    if dark {
                        f.rt.update(|s, _| pictures::darken(s));
                    }
                    let identity = f.feed(&notice).expect("the notice is listed");
                    show_in(&mut f.rt, None, &identity, true).expect("the review opens");
                    if larger {
                        f.rt.update(|s, _| {
                            let which = s.windows.first_id();
                            assert!(presence_review::enlarge_entries(s, which));
                        });
                    }
                    settle(&mut f.rt);
                    wait_out(&mut f.rt);
                    every_entry_whole(&f.rt, larger, &label);
                    let fits = whole_in_sight(&f.rt);
                    assert_eq!(live(&f.rt, APPROVE), fits, "{label}");
                    assert_eq!(drawn(&f.rt, HINT_KEY).is_some(), !fits, "{label}");
                    let mut read = String::from("whole on opening");
                    if !fits {
                        for how in [By3::Pointer, By3::ScreenReader, By3::Return] {
                            press_on(&mut f.rt, APPROVE, how);
                        }
                        assert!(crate::gate::take_authorized().is_empty(), "{label}");
                        assert_eq!(f.run_checks(), 0, "{label}");
                        let key = |rt: &mut Runtime<App>, key| {
                            rt.key(KeyEvent {
                                key,
                                mods: Mods::default(),
                            });
                            settle(rt);
                        };
                        key(&mut f.rt, Key::End);
                        every_entry_whole(&f.rt, larger, &label);
                        // Up a line at a time from the end until Approve
                        // acts, noting each part of the last item shown. An
                        // item that fits but sits partly above the end's
                        // view needs a line or two; a taller one needs every
                        // part of it shown.
                        let mut seen = Vec::new();
                        let mut lines = 0;
                        let (height, room) = loop {
                            let (item, visible, viewport) = last_item(&f.rt);
                            if visible[3] > 0. {
                                seen.push([
                                    visible[1] - item[1],
                                    visible[1] + visible[3] - item[1],
                                ]);
                            }
                            if live(&f.rt, APPROVE) {
                                break (item[3], viewport[3]);
                            }
                            assert!(lines < 100, "{label}: never read");
                            key(&mut f.rt, Key::Up);
                            lines += 1;
                        };
                        if height > room {
                            assert!(
                                covered(&mut seen, height),
                                "{label}: Approve acts before every part of the last item showed"
                            );
                        }
                        read = if lines == 0 {
                            "whole after End".into()
                        } else {
                            format!(
                                "after End and {lines} lines up: {height} points tall in a \
                                 viewport of {room}"
                            )
                        };
                    }
                    let (item, _, viewport) = last_item(&f.rt);
                    if item[3] <= viewport[3] {
                        assert!(whole_in_sight(&f.rt), "{label}: the last item shows whole");
                    }
                    assert!(live(&f.rt, APPROVE), "{label}");
                    press_on(&mut f.rt, APPROVE, By3::Pointer);
                    let passed = answers(&crate::gate::take_authorized());
                    let checks = f.run_checks();
                    let sent = f.send().await;
                    assert_eq!(passed, ["review.approve"], "{label}");
                    assert_eq!((checks, f.checks()), (1, 1), "{label}");
                    assert_eq!(sent, [Some(ReviewAnswerStatus::Acknowledged)], "{label}");
                    assert_eq!(
                        f.link.answers(),
                        [("approve".into(), pushed.request_id().into())],
                        "{label}"
                    );
                    println!(
                        "{label}: last item read {read}; presses passed before it was read: 0, \
                         after: 1; system checks: 1; answers sent: 1"
                    );
                }
            }
        }
    }
}

/// Made-up words shown as the review's own, and words no one should ever
/// see: those in notices that are refused and in replies nobody knows.
const SHOWN_PRIVATE: &str = "PRIVATE-REVIEW-WORDS-5e0b";
const HIDDEN_PRIVATE: &str = "PRIVATE-REPLY-WORDS-91c4";

/// A review whose every field carries [`SHOWN_PRIVATE`], frozen by the SDK
/// as request `request_id` and opened by `opener`.
fn private_review(request_id: &str, opener: &str) -> Pushed {
    let title = format!("Share the notes of {SHOWN_PRIVATE}");
    let computer = format!("{SHOWN_PRIVATE} computer");
    let module = format!("{SHOWN_PRIVATE} module");
    let heading = format!("{SHOWN_PRIVATE} notes");
    let label = format!("Notes about {SHOWN_PRIVATE}");
    let detail = format!("{SHOWN_PRIVATE}@example.test");
    let header = [computer.as_str(), module.as_str(), opener, request_id];
    let sections = [(
        heading.as_str(),
        vec![(label.as_str(), Some(detail.as_str()))],
    )];
    let (canonical, digest) = frozen(header, &title, &sections);
    Pushed {
        header: header.map(Into::into),
        summary: title,
        expires: EXPIRES,
        canonical,
        digest,
    }
}

/// A paired computer that answers each answer with the next of its
/// replies, and keeps what it was sent.
struct Replying {
    replies: Mutex<VecDeque<Value>>,
    sent: Mutex<Vec<Value>>,
}

impl Replying {
    fn new(replies: impl IntoIterator<Item = Value>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into_iter().collect()),
            sent: Mutex::default(),
        })
    }
}

impl PairedLink for Replying {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("a review answer is a paired change, not a read");
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("an answer never opens another watch");
    }

    fn answer_presence<'a>(
        &'a self,
        _: &'a PresenceReplyRoute,
        head: Vec<u8>,
        _: Instant,
        _: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            self.sent
                .lock()
                .unwrap()
                .push(serde_json::from_slice(&head).unwrap());
            let reply = self.replies.lock().unwrap().pop_front().unwrap();
            Ok(serde_json::to_vec(&reply).unwrap())
        })
    }
}

/// Sends every answer readied so far on `link` and settles each with its
/// reply, adding what the settling logged to `logs`.
async fn send_on(
    f: &mut Fixture,
    link: &Arc<Replying>,
    logs: &mut Vec<String>,
) -> Vec<Option<ReviewAnswerStatus>> {
    let mut calls = Vec::new();
    f.rt.update(|s, _| {
        let now = crate::gate::now(s);
        for dispatch in take_sends(s) {
            let (computer, _) = dispatch.route();
            let write = Write::new(
                Conn::Paired {
                    fingerprint: computer.into(),
                    link: link.clone(),
                    name: None,
                },
                Arc::default(),
            );
            calls.push((
                dispatch.bind(&mut s.data.approval_keys, Some(write), now),
                now,
            ));
        }
    });
    let mut statuses = Vec::new();
    for (call, now) in calls {
        let reply = call.send(|| now).await;
        let mut status = None;
        logs.extend(capture(|| f.rt.update(|s, _| status = settled(s, reply))));
        statuses.push(status);
    }
    statuses
}

/// Checks that none of `secrets` is in `where_`, named `what`.
fn absent(what: &str, where_: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(!where_.contains(secret), "{what} holds {secret:?}");
    }
}

/// A paired computer's review whose every field carries made-up private
/// words goes through the real notice adapter, the review service, the
/// gate, the key store's check and the answer's reply. The dialog shows the
/// review's own words. Its check code, canonical bytes and the signed
/// answer appear in no log line, no Debug output and no saved file. Refused
/// notices and unknown replies carrying other private words leave those
/// words nowhere at all, the dialog included.
#[tokio::test]
async fn a_paired_reviews_private_words_show_only_in_its_dialog() {
    let scratch =
        PathBuf::from("target/scratch").join(format!("review-privacy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let pushed = private_review("000000000000000000000000000000a1", "Example Device");
    let notice = pushed.notice(&targeted());
    let mut f = Fixture::one((980., 640.));
    f.rt.update(|s, _| s.data.approval_keys.load_dismissals(&scratch, WALL));
    let mut logs = Vec::new();
    let mut identity = None;
    logs.extend(capture(|| identity = f.feed(&notice)));
    let identity = identity.expect("the review is listed");

    // Notices the adapter refuses, each for a request of its own so none
    // touches the listed review: words that aren't the review's title, a
    // digest that isn't one, a review that isn't canonical, one that isn't
    // encoded, and a notice of no known shape.
    let mut refused = Vec::new();
    for (at, change) in [
        ("summary", json!(HIDDEN_PRIVATE)),
        ("review_digest", json!(HIDDEN_PRIVATE)),
        (
            "review",
            json!(URL_SAFE_NO_PAD.encode(json!({"title": HIDDEN_PRIVATE}).to_string())),
        ),
        ("review", json!(HIDDEN_PRIVATE)),
    ] {
        let mut bad = notice.clone();
        bad[at] = change;
        refused.push(bad);
    }
    refused.push(json!({"summary": HIDDEN_PRIVATE, "review": HIDDEN_PRIVATE}));
    for (number, mut bad) in refused.into_iter().enumerate() {
        bad["request_id"] = json!(format!("{:032x}", 0xb0 + number));
        let lines = capture(|| {
            assert_eq!(f.feed(&bad), None, "a refused notice is listed: {number}");
        });
        // The refusal is logged, in words of the app's own.
        assert!(
            !lines.is_empty(),
            "refused notice {number} left no log line"
        );
        logs.extend(lines);
    }

    logs.extend(capture(|| {
        f.show(&identity);
    }));
    let drawn_words = pictures::words(&f.rt);
    let code = drawn_words
        .iter()
        .find(|(key, _)| key == CODE_KEY)
        .map(|(_, code)| code.clone())
        .expect("the check code is drawn");
    for shown in [
        pushed.summary.clone(),
        format!("Notes about {SHOWN_PRIVATE}"),
        format!("{SHOWN_PRIVATE}@example.test"),
        format!("{SHOWN_PRIVATE} notes"),
    ] {
        assert!(
            drawn_words.iter().any(|(_, words)| *words == shown),
            "the review shows {shown:?}"
        );
    }

    // An Approve answered with a refusal nobody knows, then one whose
    // outcome is unknown, each carrying words no one should see.
    let link = Replying::new([
        json!({"code": HIDDEN_PRIVATE}),
        json!({"code": "fed_outcome_unknown", "detail": {"reason": HIDDEN_PRIVATE}}),
    ]);
    let mut passed = Vec::new();
    let mut statuses = Vec::new();
    for _ in 0..2 {
        logs.extend(capture(|| {
            press_on(&mut f.rt, APPROVE, By3::Pointer);
            passed.extend(crate::gate::take_authorized());
            assert_eq!(f.run_checks(), 1);
        }));
        statuses.extend(send_on(&mut f, &link, &mut logs).await);
        logs.extend(capture(|| {
            settle(&mut f.rt);
            wait_out(&mut f.rt);
        }));
    }
    assert_eq!(answers(&passed), ["review.approve", "review.approve"]);
    assert_eq!(f.checks(), 2);
    assert_eq!(
        statuses,
        [
            Some(ReviewAnswerStatus::Refused(
                ReviewAnswerRefusal::Unrecognized
            )),
            Some(ReviewAnswerStatus::OutcomeUnknown),
        ]
    );
    let sent = link.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2, "one answer for each press");
    let statement = text(&sent[0]["params"], "statement").to_owned();
    let signature = text(&sent[0]["params"], "signature").to_owned();
    let elements = format!("{:?}", f.rt.elements());
    let reading = f.rt.accessibility_json().to_string();
    assert!(elements.contains(SHOWN_PRIVATE) && reading.contains(SHOWN_PRIVATE));
    absent("the window", &elements, &[HIDDEN_PRIVATE]);
    absent("the screen reader's tree", &reading, &[HIDDEN_PRIVATE]);
    logs.extend(capture(|| escape(&mut f.rt)));

    let secrets = [
        SHOWN_PRIVATE,
        HIDDEN_PRIVATE,
        code.as_str(),
        pushed.canonical.as_str(),
        pushed.digest.as_str(),
        statement.as_str(),
        signature.as_str(),
    ];
    absent("the log", &logs.concat(), &secrets);
    let now = crate::gate::now(&f.rt.state);
    let keys = &f.rt.state.data.approval_keys;
    let rows: Vec<String> = keys
        .presence
        .review_rows(&keys.registration, now)
        .map(|row| format!("{:?} {:?}", row.facts, row.answer_status))
        .collect();
    assert_eq!(rows.len(), 1, "only the valid review is listed");
    let debug = format!("{identity:?} {rows:?} {statuses:?} {passed:?}");
    absent("Debug output", &debug, &secrets);

    drop(f);
    let mut saved = Vec::new();
    for file in std::fs::read_dir(&scratch).unwrap() {
        let path = file.unwrap().path();
        let bytes = std::fs::read(&path).unwrap();
        absent(
            &path.display().to_string(),
            &String::from_utf8_lossy(&bytes),
            &secrets,
        );
        saved.push(path);
    }
    println!(
        "{} log lines, {} saved files ({saved:?}): none holds the review's private words, \
         its check code, canonical bytes or signed answer",
        logs.len(),
        saved.len()
    );
    let _ = std::fs::remove_dir_all(&scratch);
}

/// A review this computer's daemon pushes with made-up private words in
/// every field shows them in its dialog, while the local service's rows
/// hold them in no Debug output, nor its check code or canonical bytes. A
/// reply whose outcome is words nobody knows leaves the answer's outcome
/// unknown and those words nowhere.
#[tokio::test]
async fn a_local_reviews_private_words_show_only_in_its_dialog() {
    let pushed = private_review("000000000000000000000000000000c1", "Alfonso Desktop");
    let mut f = Fixture::one((980., 640.));
    let (mut wire, mut play, identity) = local(&mut f, &pushed, SHOWN).await;
    let id = pushed.request_id().to_owned();
    let mut logs = capture(|| {
        f.show(&identity);
    });
    let (_, _, _, code) = local_row(&f.rt.state, &id).unwrap();
    assert!(
        pictures::words(&f.rt)
            .iter()
            .any(|(_, words)| *words == pushed.summary)
    );
    logs.extend(capture(|| {
        press_on(&mut f.rt, APPROVE, By3::Pointer);
        assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    }));
    let request = answered(&mut wire, &id, "approve").await;
    let unknown = json!({"op": OPS[1], "outcome": HIDDEN_PRIVATE});
    wire.send(&request, FrameType::Response, &unknown).await;
    take_local(&mut f.rt, &mut play, "the unknown outcome", |s| {
        local_row(s, &id).is_some_and(|(_, status, ..)| status == LocalStatus::OutcomeUnknown)
    })
    .await;
    logs.extend(capture(|| settle(&mut f.rt)));
    let secrets = [
        SHOWN_PRIVATE,
        HIDDEN_PRIVATE,
        code.as_str(),
        pushed.canonical.as_str(),
        pushed.digest.as_str(),
    ];
    let rows = format!("{:?}", f.rt.state.data.approval_keys.local_reviews);
    absent("the local rows' Debug output", &rows, &secrets);
    absent("the log", &logs.concat(), &secrets);
    absent(
        "the window",
        &format!("{:?}", f.rt.elements()),
        &[HIDDEN_PRIVATE],
    );
    wire.quiet().await;
}
