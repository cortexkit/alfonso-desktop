//! The choices for holding notices or putting an Alfonso to sleep, and how
//! each hold reads.

use chrono::{MappedLocalTime, TimeZone};

use crate::clock::Zone;
use crate::model::{DndLayer, HoldClaim, until_phrase};
use crate::wire::dnd::{Change, Failure};

const HOUR_MS: i64 = 60 * 60 * 1000;
pub const UNTIL_TURNED_OFF: &str = "until you turn it off";

/// Holds that can be set or ended from an Alfonso's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldKind {
    DoNotDisturb,
    Sleep,
}

impl HoldKind {
    pub const ALL: [Self; 2] = [Self::DoNotDisturb, Self::Sleep];

    pub fn label(self) -> &'static str {
        match self {
            Self::DoNotDisturb => "Do not disturb",
            Self::Sleep => "Sleep",
        }
    }

    pub fn clear(self) -> Change {
        match self {
            Self::DoNotDisturb => Change::Clear,
            Self::Sleep => Change::Wake,
        }
    }

    pub fn personal(self, layers: &[DndLayer]) -> bool {
        match self {
            Self::DoNotDisturb => personal_layer(layers).is_some(),
            Self::Sleep => Sleep::in_layers(layers).is_some_and(|sleep| sleep.person().is_some()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Hour,
    Morning,
    TurnOff,
}

/// A command-list choice. The list shows no end time, so a relative time is
/// worked out when the person picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldChoice {
    Set(When),
    Clear,
}

impl HoldChoice {
    pub fn change(self, kind: HoldKind, now_ms: i64, zone: Zone) -> Option<Change> {
        match self {
            Self::Set(when) => Some(when.choice(kind, now_ms, zone)?.0),
            Self::Clear => Some(kind.clear()),
        }
    }
}

impl When {
    pub const ALL: [Self; 3] = [Self::Hour, Self::Morning, Self::TurnOff];

    pub fn label(self, kind: HoldKind) -> &'static str {
        match self {
            Self::Hour => "For 1 hour",
            Self::Morning => "Until 08:00",
            Self::TurnOff if kind == HoldKind::Sleep => "Until I wake it",
            Self::TurnOff => "Until I turn it off",
        }
    }

    pub fn command(self, kind: HoldKind, name: &str) -> String {
        let when = match self {
            Self::Hour => "for 1 hour",
            Self::Morning => "until 08:00",
            Self::TurnOff if kind == HoldKind::Sleep => "until I wake it",
            Self::TurnOff => "until I turn it off",
        };
        format!("{} {name} {when}", kind.label())
    }

    /// The deadline and the words shown together, so a pick sends the time
    /// the person was offered even if a clock tick came while the menu was open.
    /// "Until I turn it off" and "Until I wake it" have no deadline at all:
    /// the hold lasts until the person ends it.
    pub fn choice(
        self,
        kind: HoldKind,
        now_ms: i64,
        zone: Zone,
    ) -> Option<(Change, Option<String>)> {
        let (until, end) = match self {
            Self::Hour => {
                let until = now_ms.checked_add(HOUR_MS)?;
                let end = format!("until {}", zone.at(until)?.format("%H:%M"));
                (Some(until), Some(end))
            }
            Self::Morning => {
                let (until, end) = next_morning(now_ms, zone)?;
                (Some(until), Some(end))
            }
            Self::TurnOff => (None, None),
        };
        let change = match kind {
            HoldKind::DoNotDisturb => Change::Set(until),
            HoldKind::Sleep => Change::Sleep(until),
        };
        Some((change, end))
    }
}

fn next_morning(now_ms: i64, zone: Zone) -> Option<(i64, String)> {
    let today = zone.at(now_ms)?.date_naive();
    let mut day = today;
    loop {
        let local_time = zone.from_local_datetime(&day.and_hms_opt(8, 0, 0)?);
        // If a clock change repeats 08:00, take the first one still ahead.
        // If the clock skips it, try the next day rather than adding 24 hours.
        let times = match local_time {
            MappedLocalTime::None => [None, None],
            MappedLocalTime::Single(time) => [Some(time), None],
            MappedLocalTime::Ambiguous(earlier, later) => [Some(earlier), Some(later)],
        };
        if let Some(until_ms) = times
            .into_iter()
            .flatten()
            .map(|time| time.timestamp_millis())
            .find(|&until_ms| until_ms > now_ms)
        {
            let end = if day == today { "today" } else { "tomorrow" };
            return Some((until_ms, end.into()));
        }
        day = day.succ_opt()?;
    }
}

/// The person's hold on this Alfonso, as last reported by the fleet status
/// watch. The local clock does not remove it when the deadline passes.
pub fn personal_layer(layers: &[DndLayer]) -> Option<&DndLayer> {
    layers.iter().find(|hold| hold.layer == "user_agent")
}

/// A fleet observation of sleep, including which claim the rail should name.
/// An older fleet row can report sleep without identifying any claimant.
#[derive(Clone, Copy)]
pub struct Sleep<'a> {
    layer: &'a DndLayer,
}

impl<'a> Sleep<'a> {
    pub fn in_layers(layers: &'a [DndLayer]) -> Option<Self> {
        let layer = layers.iter().find(|hold| hold.layer == "move_hold")?;
        Some(Self { layer })
    }

    pub fn layer(self) -> &'a DndLayer {
        self.layer
    }

    pub fn person(self) -> Option<&'a HoldClaim> {
        self.layer
            .held_by
            .iter()
            .find(|claim| claim.claim == "person")
    }

    pub fn other(self) -> Option<&'a HoldClaim> {
        self.layer
            .held_by
            .iter()
            .filter(|claim| claim.claim != "person")
            .min_by_key(|claim| match claim.claim.as_str() {
                "restart" => 0,
                "move" => 1,
                _ => 2,
            })
    }

    pub fn time(self, zone: Zone) -> Option<String> {
        let until = match self.person().or_else(|| self.other()) {
            Some(claim) => claim.until_ms,
            None => self.layer.until_ms,
        };
        clock_time(until, zone)
    }

    pub fn words(self, zone: Zone) -> String {
        if let Some(claim) = self.person().or_else(|| self.other()) {
            sleep_claim_words(claim, zone)
        } else if let Some(end) = self.time(zone) {
            format!("asleep until {end}")
        } else {
            "asleep".into()
        }
    }
}

fn clock_time(until: Option<i64>, zone: Zone) -> Option<String> {
    Some(zone.at(until?)?.format("%H:%M").to_string())
}

pub fn sleep_claim_words(claim: &HoldClaim, zone: Zone) -> String {
    let time = clock_time(claim.until_ms, zone);
    match (claim.claim.as_str(), time) {
        ("person", Some(end)) => format!("asleep until {end}"),
        ("person", None) => "asleep until you wake it".into(),
        ("restart", Some(end)) => format!("paused while CortexKit restarts, until {end}"),
        ("restart", None) => "paused while CortexKit restarts".into(),
        // The claim is the same for a move to another computer and to another
        // program. The rail's line under the name says where it goes.
        ("move", _) => "moving".into(),
        _ => "asleep".into(),
    }
}

/// When a hold ends, as the rail says it. A hold with a deadline says that
/// deadline however far ahead it is; only a hold Prefrontal sends with no
/// deadline lasts until the person turns it off.
pub fn hold_end(hold: &DndLayer, now_ms: i64, zone: Zone) -> String {
    match hold.until_ms {
        Some(until_ms) => until_phrase(until_ms, now_ms, zone),
        None => UNTIL_TURNED_OFF.into(),
    }
}

/// The short and full words kept on the affected Alfonso after a failed write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub change: Change,
    pub why: Failure,
    /// The fingerprint of the paired computer that refused the change.
    /// Absent if this computer refused it.
    pub from: Option<String>,
}

impl Refused {
    pub fn mark(&self) -> &'static str {
        match self.change {
            Change::Set(_) | Change::Sleep(_) => "Not set",
            Change::Clear => "Still on",
            Change::Wake => "Still asleep",
        }
    }

    pub fn words(&self, name: &str) -> String {
        self.words_on(name, None)
    }

    pub fn words_on(&self, name: &str, computer: Option<&str>) -> String {
        use crate::wire::change_move::{Refusal, words};
        let hold = self.change.hold().label();
        match self.why {
            Failure::Moving => words(name, &Refusal::Moving, None),
            Failure::Moved => words(name, &Refusal::Moved { holder: None }, computer),
            why if self.change == Change::Wake && why != Failure::OperatorRequired => {
                format!("{name} may still be asleep. Look at it in the list.")
            }
            Failure::UntilNotInFuture | Failure::InvalidRequest => {
                format!("{hold} wasn’t set. Try again.")
            }
            Failure::UnknownHead => {
                format!("{name} has no running session, so {hold} can’t be set.")
            }
            Failure::OperatorRequired => {
                "This computer didn’t accept the change from this app.".into()
            }
            Failure::Unanswered => {
                format!("{hold} may not have been set. Look at {name} in the list.")
            }
        }
    }

    /// The fleet status watch can confirm a change even if the write's reply
    /// was lost. When changing the end time, the older hold is not evidence:
    /// a hold with no deadline is confirmed only by the person's layer with
    /// no deadline, and a timed one only by its own deadline. No layer at all
    /// confirms neither.
    pub fn resolved_by(&self, layers: &[DndLayer]) -> bool {
        if matches!(self.why, Failure::Moving | Failure::Moved) {
            return false;
        }
        match self.change {
            Change::Set(until) => personal_layer(layers).is_some_and(|hold| hold.until_ms == until),
            Change::Clear => personal_layer(layers).is_none(),
            Change::Sleep(until) => Sleep::in_layers(layers)
                .and_then(Sleep::person)
                .is_some_and(|claim| claim.until_ms == until),
            Change::Wake => !HoldKind::Sleep.personal(layers),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_agent() -> crate::model::Agent {
    serde_json::from_value(serde_json::json!({
        "id": "desk", "name": "Clio", "tint": "", "project": "", "harness": "",
        "status": "", "accent": "", "model": "", "mc": false, "state": "idle", "since": 0
    }))
    .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn at(day: u32, hour: u32, minute: u32) -> i64 {
        Utc.with_ymd_and_hms(2026, 11, day, hour, minute, 0)
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn dnd_morning_after_eight_is_tomorrow() {
        assert_eq!(
            When::Morning.choice(HoldKind::DoNotDisturb, at(30, 7, 59), Zone::Utc),
            Some((Change::Set(Some(at(30, 8, 0))), Some("today".into())))
        );
        let tomorrow = Utc
            .with_ymd_and_hms(2026, 12, 1, 8, 0, 0)
            .unwrap()
            .timestamp_millis();
        for (now, clock_words) in [(at(30, 19, 42), "19:42"), (at(30, 8, 0), "08:00")] {
            assert_eq!(
                When::Morning.choice(HoldKind::DoNotDisturb, now, Zone::Utc),
                Some((Change::Set(Some(tomorrow)), Some("tomorrow".into()))),
                "08:00 must be strictly in the future when the clock says {clock_words}"
            );
        }
    }

    /// "Until I turn it off" once sent a deadline a year ahead, because
    /// Prefrontal took only timed holds from the app. It now takes a hold
    /// with no deadline from the person's app, so the choice carries none.
    #[test]
    fn dnd_hour_uses_the_pinned_clock_and_turn_off_has_no_deadline() {
        let now = at(30, 19, 42);
        assert_eq!(
            When::Hour.choice(HoldKind::DoNotDisturb, now, Zone::Utc),
            Some((
                Change::Set(Some(at(30, 20, 42))),
                Some("until 20:42".into())
            ))
        );
        assert_eq!(
            When::TurnOff.choice(HoldKind::DoNotDisturb, now, Zone::Utc),
            Some((Change::Set(None), None))
        );
        assert_eq!(
            HoldChoice::Set(When::TurnOff).change(HoldKind::DoNotDisturb, now, Zone::Utc),
            Some(Change::Set(None))
        );
        // Sleep keeps its own write, apart from Do not disturb.
        assert_eq!(
            When::TurnOff.choice(HoldKind::Sleep, now, Zone::Utc),
            Some((Change::Sleep(None), None))
        );
    }

    /// A timed hold says its own deadline, however far ahead, for every
    /// layer. Only a hold Prefrontal sends with no deadline reads as lasting
    /// until the person turns it off. This replaces a rule that read the
    /// person's own holds more than 30 days ahead as having no end.
    #[test]
    fn dnd_a_timed_hold_says_its_deadline_however_far_ahead() {
        let now = at(30, 19, 42);
        let day = 24 * 60 * 60 * 1000;
        for layer in ["user_agent", "user_fleet", "agent_self", "a_future_layer"] {
            let mut agent = test_agent();
            agent.dnd.push(DndLayer::until(layer, now + 30 * day));
            for (until, said) in [
                (now + 30 * day, "until 30 Dec"),
                (now + 30 * day + 1, "until 30 Dec"),
                (now + 365 * day, "until 30 Nov"),
            ] {
                agent.dnd[0].until_ms = Some(until);
                assert_eq!(agent.dnd_chip(now, Zone::Utc).unwrap().1, said, "{layer}");
            }
            agent.dnd[0].until_ms = None;
            assert_eq!(
                agent.dnd_chip(now, Zone::Utc).unwrap().1,
                UNTIL_TURNED_OFF,
                "{layer}"
            );
        }
    }

    #[test]
    fn dnd_refusal_words_come_from_the_app() {
        for (why, expected) in [
            (
                Failure::UntilNotInFuture,
                "Do not disturb wasn’t set. Try again.",
            ),
            (
                Failure::InvalidRequest,
                "Do not disturb wasn’t set. Try again.",
            ),
            (
                Failure::UnknownHead,
                "Clio has no running session, so Do not disturb can’t be set.",
            ),
            (
                Failure::OperatorRequired,
                "This computer didn’t accept the change from this app.",
            ),
            (
                Failure::Unanswered,
                "Do not disturb may not have been set. Look at Clio in the list.",
            ),
        ] {
            for change in [Change::Set(Some(1)), Change::Set(None)] {
                let refused = Refused {
                    change,
                    why,
                    from: None,
                };
                assert_eq!(refused.words("Clio"), expected);
                assert_eq!(refused.mark(), "Not set");
            }
            assert_eq!(
                Refused {
                    change: Change::Clear,
                    why,
                    from: None,
                }
                .mark(),
                "Still on"
            );
        }
    }

    #[test]
    fn dnd_sleep_refusal_words_come_from_the_app() {
        use Failure::*;
        for (why, expected) in [
            (UntilNotInFuture, "Sleep wasn’t set. Try again."),
            (InvalidRequest, "Sleep wasn’t set. Try again."),
            (
                UnknownHead,
                "Clio has no running session, so Sleep can’t be set.",
            ),
            (
                OperatorRequired,
                "This computer didn’t accept the change from this app.",
            ),
            (
                Unanswered,
                "Sleep may not have been set. Look at Clio in the list.",
            ),
        ] {
            let sleep = Refused {
                change: Change::Sleep(None),
                why,
                from: None,
            };
            assert_eq!(sleep.words("Clio"), expected);
            assert_eq!(sleep.mark(), "Not set");
            let wake = Refused {
                change: Change::Wake,
                why,
                from: None,
            };
            assert_eq!(wake.mark(), "Still asleep");
            assert_eq!(
                wake.words("Clio"),
                if why == OperatorRequired {
                    expected
                } else {
                    "Clio may still be asleep. Look at it in the list."
                }
            );
        }
    }

    #[test]
    fn dnd_sleep_refusals_resolve_only_against_the_persons_claim() {
        let failures =
            [Change::Sleep(None), Change::Sleep(Some(2000)), Change::Wake].map(|change| Refused {
                change,
                why: Failure::Unanswered,
                from: None,
            });
        for (claim, until_ms, expected) in [
            ("restart", Some(2000), [false, false, true]),
            ("restart", None, [false, false, true]),
            ("person", None, [true, false, false]),
            ("person", Some(2000), [false, true, false]),
            ("person", Some(3000), [false, false, false]),
        ] {
            let mut layer = DndLayer::until("move_hold", 3000);
            layer.held_by.push(HoldClaim {
                claim: claim.into(),
                until_ms,
            });
            assert_eq!(
                failures
                    .each_ref()
                    .map(|refused| refused.resolved_by(std::slice::from_ref(&layer))),
                expected
            );
        }
    }

    /// A lost reply to a Do not disturb write is settled by the fleet watch
    /// only when the person's own layer shows what was asked: the same
    /// deadline, or no deadline for a hold until turned off. A missing layer,
    /// a fleet-wide one or one with another end confirms nothing.
    #[test]
    fn dnd_quiet_refusals_resolve_only_against_the_persons_own_end() {
        let failures =
            [Change::Set(None), Change::Set(Some(2000)), Change::Clear].map(|change| Refused {
                change,
                why: Failure::Unanswered,
                from: None,
            });
        let layer = |name: &str, until_ms: Option<i64>| DndLayer {
            layer: name.into(),
            until_ms,
            held_by: Vec::new(),
        };
        for (layers, expected) in [
            (vec![], [false, false, true]),
            (vec![layer("user_agent", None)], [true, false, false]),
            (vec![layer("user_agent", Some(2000))], [false, true, false]),
            (vec![layer("user_agent", Some(3000))], [false, false, false]),
            (vec![layer("user_fleet", None)], [false, false, true]),
            (
                vec![layer("user_fleet", None), layer("user_agent", Some(2000))],
                [false, true, false],
            ),
            (
                vec![layer("agent_self", Some(2000)), layer("user_agent", None)],
                [true, false, false],
            ),
        ] {
            assert_eq!(
                failures
                    .each_ref()
                    .map(|refused| refused.resolved_by(&layers)),
                expected,
                "{layers:?}"
            );
        }
    }
}
