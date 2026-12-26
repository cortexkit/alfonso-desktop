//! Telling Cingulate where the person is, as its presence/v1 contract asks of
//! a computer app: whether this app is in use, which Alfonsos' chats its
//! frontmost window draws, and which kinds of item those chats show inline.
//! Prefrontal reads it to send an ask or an approval card to the desktop, to
//! the phone, or nowhere when the person already sees it in the chat.
//!
//! It is a routing hint, not consent: Cingulate keeps it only in memory, and a
//! report lapses after its time to live, so the app reports again before then
//! while nothing changes, and at once when something does.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, request};

/// How this app names itself to Cingulate. A signed release also carries the
/// daemon's stamp naming it, and the stamp wins.
pub const APP: &str = "alfonso-desktop";

/// How often to look for system changes that do not announce themselves.
pub const LOOK_EVERY: Duration = Duration::from_secs(5);

/// How long one report holds. Cingulate allows at most two minutes.
pub const TTL: Duration = Duration::from_secs(60);

/// A report that hasn't changed is sent again after this, well inside
/// [`TTL`], so it never lapses while the app runs.
pub const REREPORT: Duration = Duration::from_secs(30);

/// The computer counts as idle after this long with no input anywhere, the
/// contract's threshold.
pub const IDLE_AFTER: Duration = Duration::from_secs(120);

/// The most Alfonsos one report may name in focus.
const MOST_FOCUS: usize = 16;

/// The refusals that mean this app's reports will never be taken as built:
/// it may not report, or a field it sends is invalid. Sending them again
/// changes nothing, so the app stops until it is restarted.
const FOR_GOOD: &[&str] = &["presence_device_not_allowed", "invalid_params"];

/// How the person is using the computer and this app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The computer is in use and one of this app's windows is frontmost.
    Active,
    /// The computer is in use, but another app is frontmost.
    Background,
    /// No input on the computer for [`IDLE_AFTER`].
    Idle,
    /// The screen is locked.
    Locked,
}

/// What the app can see when it reports.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// Whether the screen is locked; `None` where the app can't tell, and it
    /// then never reports locked.
    pub locked: Option<bool>,
    /// How long since any input on the computer; `None` where the app can't
    /// read it, and it then never reports idle, as the contract asks.
    pub idle_for: Option<Duration>,
    /// Whether one of this app's windows is frontmost.
    pub frontmost: bool,
    /// The Alfonsos whose chat the frontmost window draws.
    pub chats: Vec<String>,
    /// The kinds of item those chats draw inline, as the contract names them
    /// (`ask`, `card`, `mention`).
    pub inline: Vec<&'static str>,
}

/// One report: the state, and while active, the chats the frontmost window
/// draws and the kinds of item they show inline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    pub focus: Vec<String>,
    pub shows_inline: Vec<String>,
}

impl Report {
    /// The report `seen` makes. A locked screen comes first, then a computer
    /// idle for [`IDLE_AFTER`] (the person isn't there, whatever is
    /// frontmost), then this app frontmost. Only an active report names the
    /// chats shown, each once and at most [`MOST_FOCUS`]; an id Cingulate
    /// would refuse is left out rather than losing the whole report.
    pub fn of(seen: &Seen) -> Report {
        let state = if seen.locked == Some(true) {
            State::Locked
        } else if seen.idle_for.is_some_and(|idle| idle >= IDLE_AFTER) {
            State::Idle
        } else if seen.frontmost {
            State::Active
        } else {
            State::Background
        };
        let mut focus: Vec<String> = Vec::new();
        if state == State::Active {
            for agent in &seen.chats {
                if focus.len() < MOST_FOCUS && valid_id(agent) && !focus.contains(agent) {
                    focus.push(agent.clone());
                }
            }
        }
        // What the chats show inline means something only beside them.
        let mut shows_inline: Vec<String> = Vec::new();
        if !focus.is_empty() {
            shows_inline = seen.inline.iter().map(|kind| kind.to_string()).collect();
            shows_inline.sort();
            shows_inline.dedup();
        }
        Report {
            state,
            focus,
            shows_inline,
        }
    }

    /// The params of `presence.report`. An empty focus or inline list is left
    /// out: Cingulate takes a focus only with at least one Alfonso.
    pub fn params(&self) -> Value {
        let mut params = serde_json::json!({
            "app": APP,
            "state": self.state,
            "ttl_ms": TTL.as_millis() as u64,
        });
        if !self.focus.is_empty() {
            params["focus"] = Value::from(self.focus.clone());
        }
        if !self.shows_inline.is_empty() {
            params["shows_inline"] = Value::from(self.shows_inline.clone());
        }
        params
    }
}

/// Whether Cingulate takes `id` in a focus: 1 to 256 printable ASCII
/// characters, none of them a space.
fn valid_id(id: &str) -> bool {
    (1..=256).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_graphic())
}

/// Why a report wasn't taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Cingulate will never take this app's reports as it builds them; see
    /// [`FOR_GOOD`].
    ForGood(String),
    /// Anything else: Cingulate restarting, out of reach, or an answer this
    /// app can't read. It is sent again after a wait.
    Again(String),
}

/// Cingulate's answer to a report taken: the device it is filed under, and
/// when it lapses by Cingulate's clock.
#[derive(Debug, Deserialize)]
struct Reported {
    #[allow(dead_code)]
    device_id: String,
    #[allow(dead_code)]
    expires_at_ms: i64,
}

/// What `result`, Cingulate's answer to a report, means.
fn outcome(result: Result<Vec<u8>, CallError>) -> Result<(), Failure> {
    match result {
        Ok(bytes) => super::decode::<Reported>(&bytes)
            .map(|_| ())
            .map_err(|error| {
                Failure::Again(format!(
                    "{module}'s answer could not be read: {error}",
                    module = crate::module_names::CINGULATE
                ))
            }),
        Err(CallError::Module(refusal)) => {
            let words = format!(
                concat!(crate::module_name!(CINGULATE), " refused: {} ({})"),
                refusal.message, refusal.code
            );
            Err(if FOR_GOOD.contains(&refusal.code.as_str()) {
                Failure::ForGood(words)
            } else {
                Failure::Again(words)
            })
        }
        Err(error) => Err(Failure::Again(super::out_of_reach("cingulate", &error))),
    }
}

/// Sends `report` to Cingulate.
pub async fn send(consumer: &SubcConsumer, report: &Report) -> Result<(), Failure> {
    let (target, identity, body) = request(Op::PresenceReport, &report.params());
    outcome(super::call(consumer, target, identity, body, call_options()).await)
}

/// What the app last told Cingulate, so it reports again only on a change or
/// before the last report lapses, and waits after a failure.
#[derive(Default)]
pub struct Presence {
    /// The last report Cingulate took, and when it was sent.
    last: Option<(Report, Instant)>,
    /// A report is on its way.
    sending: bool,
    /// How many sends failed in a row, and when the next may go.
    failures: u32,
    wait_until: Option<Instant>,
    /// The last failure logged, so an outage is logged once, not every try.
    logged: Option<String>,
    /// Set once Cingulate refused for good; the app stops reporting.
    refused: Option<String>,
}

impl Presence {
    /// Whether `report` should be sent at `now`: no send is on its way,
    /// Cingulate hasn't refused for good, no wait after a failure is running,
    /// and it differs from the last report taken or that one was sent
    /// [`REREPORT`] ago. Changes nothing.
    pub fn due(&self, report: &Report, now: Instant) -> bool {
        if self.sending
            || self.refused.is_some()
            || self.wait_until.is_some_and(|until| now < until)
        {
            return false;
        }
        match &self.last {
            Some((last, at)) => last != report || now.duration_since(*at) >= REREPORT,
            None => true,
        }
    }

    /// When a report is due again though nothing changes: before the last one
    /// taken lapses, or after the wait a failure asked for. None while one is
    /// on its way, and before the first.
    pub fn due_again(&self) -> Option<Instant> {
        if self.sending || self.stopped() {
            return None;
        }
        let taken = self.last.as_ref().map(|(_, at)| *at + REREPORT);
        self.wait_until.or(taken)
    }

    /// Whether Cingulate refused for good, so nothing is reported anymore.
    pub fn stopped(&self) -> bool {
        self.refused.is_some()
    }

    /// Records a send as on its way.
    pub fn begin(&mut self) {
        self.sending = true;
    }

    /// Applies how sending `report`, sent at `at`, ended. A report taken that
    /// changed the state or the chats is logged; a failure is logged once
    /// until it changes or a report is taken.
    pub fn apply(&mut self, report: Report, at: Instant, result: Result<(), Failure>) {
        self.sending = false;
        match result {
            Ok(()) => {
                if self.last.as_ref().is_none_or(|(last, _)| *last != report) {
                    let chats = report.focus.len();
                    let word = if chats == 1 { "chat" } else { "chats" };
                    log_line!("presence: {:?}, {chats} {word} in focus", report.state);
                }
                self.last = Some((report, at));
                self.failures = 0;
                self.wait_until = None;
                self.logged = None;
            }
            Err(Failure::ForGood(reason)) => {
                log_line!("presence: stopped reporting: {reason}");
                self.refused = Some(reason);
            }
            Err(Failure::Again(reason)) => {
                self.failures += 1;
                self.wait_until = Some(at + super::retry_wait(self.failures));
                if self.logged.as_ref() != Some(&reason) {
                    log_line!("presence: {reason}");
                    self.logged = Some(reason);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> Value {
        let text = match name {
            "report-desktop" => fixture!("presence-v1/report-desktop.json"),
            "refuse-device-caller" => fixture!("presence-v1/refuse-device-caller.json"),
            "refuse-focus" => fixture!("presence-v1/refuse-focus.json"),
            "refuse-state" => fixture!("presence-v1/refuse-state.json"),
            "refuse-ttl-ms" => fixture!("presence-v1/refuse-ttl-ms.json"),
            _ => fixture!("presence-v1/refuse-shows-inline.json"),
        };
        serde_json::from_str(text).unwrap()
    }

    fn seen(frontmost: bool, chats: &[&str]) -> Seen {
        Seen {
            locked: Some(false),
            idle_for: Some(Duration::from_secs(1)),
            frontmost,
            chats: chats.iter().map(|chat| chat.to_string()).collect(),
            inline: vec!["card", "ask"],
        }
    }

    #[test]
    fn a_locked_screen_then_an_idle_computer_then_the_front_window_decide_the_state() {
        let mut look = seen(true, &["Alma"]);
        assert_eq!(Report::of(&look).state, State::Active);
        look.idle_for = Some(IDLE_AFTER);
        assert_eq!(Report::of(&look).state, State::Idle, "idle beats frontmost");
        look.locked = Some(true);
        assert_eq!(Report::of(&look).state, State::Locked);
        let mut away = seen(false, &["Alma"]);
        assert_eq!(Report::of(&away).state, State::Background);
        // A computer whose idle time and lock can't be read is never idle or
        // locked, as the contract asks.
        away.idle_for = None;
        away.locked = None;
        assert_eq!(Report::of(&away).state, State::Background);
    }

    #[test]
    fn only_an_active_report_names_its_chats_and_what_they_show() {
        let active = Report::of(&seen(true, &["Alma", "Mae", "Alma", "agent a", ""]));
        assert_eq!(
            active.focus,
            ["Alma", "Mae"],
            "repeats and ids Cingulate refuses go"
        );
        assert_eq!(active.shows_inline, ["ask", "card"]);
        let background = Report::of(&seen(false, &["Alma"]));
        assert!(background.focus.is_empty() && background.shows_inline.is_empty());
        let no_chat = Report::of(&seen(true, &[]));
        assert!(
            no_chat.shows_inline.is_empty(),
            "inline kinds without a chat"
        );
        let many: Vec<String> = (0..20).map(|i| format!("agent-{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(Report::of(&seen(true, &many)).focus.len(), MOST_FOCUS);
    }

    #[test]
    fn a_report_asks_as_cingulate_recorded_a_desktop_report() {
        let recorded = sample("report-desktop");
        let wanted = &recorded["request"]["params"];
        let report = Report::of(&Seen {
            chats: vec!["agent-a".into(), "agent-b".into()],
            ..seen(true, &[])
        });
        let params = report.params();
        for key in ["focus", "shows_inline", "state"] {
            assert_eq!(params[key], wanted[key], "{key}");
        }
        assert_eq!(params["app"], APP);
        // The recording also sends `device_kind`, which Cingulate ignores, and
        // a short time to live; this app sends neither.
        let mut keys: Vec<&str> = params
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        assert_eq!(keys, ["app", "focus", "shows_inline", "state", "ttl_ms"]);
        let reply = serde_json::to_vec(&recorded["response"]).unwrap();
        assert_eq!(outcome(Ok(reply)), Ok(()));
    }

    #[test]
    fn what_this_app_sends_stays_inside_what_cingulate_refuses() {
        // Each refusal sample sends something this app never does.
        assert!(
            TTL.as_millis() as i64 <= 120_000
                && sample("refuse-ttl-ms")["request"]["params"]["ttl_ms"] == 120_001
        );
        let refused_focus = sample("refuse-focus")["request"]["params"]["focus"][0]
            .as_str()
            .unwrap()
            .to_string();
        assert!(Report::of(&seen(true, &[&refused_focus])).focus.is_empty());
        for state in [State::Active, State::Background, State::Idle, State::Locked] {
            assert_ne!(
                serde_json::to_value(state).unwrap(),
                sample("refuse-state")["request"]["params"]["state"]
            );
        }
        assert!(
            ["ask", "card", "mention"].iter().all(|kind| *kind
                != sample("refuse-shows-inline")["request"]["params"]["shows_inline"][0])
        );
    }

    #[test]
    fn each_recorded_refusal_stops_the_reports_for_good() {
        for name in [
            "refuse-device-caller",
            "refuse-focus",
            "refuse-state",
            "refuse-ttl-ms",
            "refuse-shows-inline",
        ] {
            let error = &sample(name)["response"]["error"];
            let refusal = CallError::Module(subc_protocol::ErrorBody::new(
                error["code"].as_str().unwrap(),
                error["message"].as_str().unwrap(),
            ));
            assert!(
                matches!(outcome(Err(refusal)), Err(Failure::ForGood(_))),
                "{name}"
            );
        }
    }

    #[test]
    fn a_report_goes_on_a_change_or_before_it_lapses_and_waits_after_a_failure() {
        let t0 = Instant::now();
        let active = Report::of(&seen(true, &["Alma"]));
        let mut presence = Presence::default();
        assert!(presence.due(&active, t0));
        presence.begin();
        assert!(!presence.due(&active, t0), "a send is on its way");
        presence.apply(active.clone(), t0, Ok(()));
        assert!(!presence.due(&active, t0 + Duration::from_secs(5)));
        assert!(presence.due(&active, t0 + REREPORT), "before it lapses");
        let background = Report::of(&seen(false, &["Alma"]));
        assert!(
            presence.due(&background, t0 + Duration::from_secs(5)),
            "a change"
        );
        presence.begin();
        let at = t0 + Duration::from_secs(5);
        presence.apply(background.clone(), at, Err(Failure::Again("gone".into())));
        assert!(
            !presence.due(&background, at + Duration::from_secs(5)),
            "waits after a failure"
        );
        assert!(presence.due(&background, at + super::super::retry_wait(1)));
        presence.begin();
        presence.apply(background.clone(), at, Err(Failure::ForGood("no".into())));
        assert!(
            !presence.due(&background, at + Duration::from_secs(3600)),
            "refused for good"
        );
    }
}
