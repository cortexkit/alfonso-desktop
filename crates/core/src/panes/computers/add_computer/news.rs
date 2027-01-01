//! Another device's addition is news, not an instruction to this computer.
//! The person can put it away, or ask to take back the addition they saw.

use serde::{Deserialize, Serialize};

use super::{Now, Op, Row, Step, operation, page};
use crate::gate::Operation;
use page::{Added, Button, ButtonKey, Do, Event, News, Page, Press, Standing, TakenBack};

const DAY: i64 = 86_400_000;
const KEEP: usize = 100;

pub const FILE: &str = "computer-add-news.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Saved {
    #[serde(default)]
    first_cutoff_ms: Option<i64>,
    #[serde(default)]
    announced: Vec<String>,
    #[serde(default)]
    dismissed: Vec<String>,
}

impl Saved {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut saved: Self = serde_json::from_slice(bytes).ok()?;
        trim(&mut saved.announced);
        trim(&mut saved.dismissed);
        Some(saved)
    }

    pub fn announced(&self, request: &str) -> bool {
        self.announced.iter().any(|id| id == request)
    }

    pub fn dismissed(&self, request: &str) -> bool {
        self.dismissed.iter().any(|id| id == request)
    }

    pub fn first_read(&mut self, now: i64) -> bool {
        if self.first_cutoff_ms.is_some() {
            return false;
        }
        self.first_cutoff_ms = Some(now.saturating_sub(DAY));
        true
    }

    pub fn worth_telling(&self, row: &Row, now: i64, present: Option<bool>) -> bool {
        let cutoff = self
            .first_cutoff_ms
            .unwrap_or_else(|| now.saturating_sub(DAY));
        from_another_device(row)
            && row.step == Step::Added
            && !self.dismissed(&row.request)
            && (row.can_take_back
                || ((row.fingerprint.is_none() || present == Some(true))
                    && (self.announced(&row.request)
                        || row.approved_at_ms.is_some_and(|at| at >= cutoff))))
    }

    pub fn announce(&mut self, request: &str) -> bool {
        remember(&mut self.announced, request)
    }

    pub fn dismiss(&mut self, request: &str) -> bool {
        remember(&mut self.dismissed, request)
    }
}

fn remember(entries: &mut Vec<String>, request: &str) -> bool {
    if entries.iter().any(|old| old == request) {
        return false;
    }
    entries.push(request.to_owned());
    trim(entries);
    true
}

fn trim(entries: &mut Vec<String>) {
    entries.drain(..entries.len().saturating_sub(KEEP));
}

pub fn from_another_device(row: &Row) -> bool {
    row.approved_by.as_ref().is_some_and(|by| !by.this_computer)
}

pub fn news_of(row: &Row, now: i64) -> News {
    News {
        request: row.request.clone(),
        name: row.name.clone().into(),
        by: row.approved_by.as_ref().map(|by| by.name.clone().into()),
        works_at: row.works_at_ms.filter(|at| *at > now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn added() -> Row {
        let mut row = super::super::tests::recorded_row("added_by_another_device");
        row.approved_at_ms = Some(700);
        row.can_take_back = false;
        row
    }

    #[test]
    fn news_only_tells_recent_or_waiting_additions_from_other_devices() {
        let mut row = added();
        let saved = Saved::default();
        assert!(saved.worth_telling(&row, 1000, Some(true)));
        assert!(!saved.worth_telling(&row, DAY + 1000, Some(true)));
        assert!(!saved.worth_telling(&row, 1000, None));
        assert!(!saved.worth_telling(&row, 1000, Some(false)));
        row.approved_at_ms = None;
        assert!(!saved.worth_telling(&row, 1000, Some(true)));
        row.can_take_back = true;
        assert!(saved.worth_telling(&row, DAY + 1000, None));
        row.approved_by.as_mut().unwrap().this_computer = true;
        assert!(!saved.worth_telling(&row, DAY + 1000, Some(true)));
    }

    #[test]
    fn news_after_four_days_uses_the_first_reads_cutoff_and_does_not_repeat() {
        let first = 100 * DAY;
        let now = first + 4 * DAY;
        let mut saved = Saved::default();
        assert!(saved.first_read(first));
        let mut saved = Saved::from_bytes(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(!saved.first_read(now));
        let mut row = added();
        row.approved_at_ms = Some(first - DAY - 1);
        assert!(!saved.worth_telling(&row, now, Some(true)));
        row.approved_at_ms = Some(first + DAY);
        assert!(saved.worth_telling(&row, now, Some(true)));
        assert!(saved.announce(&row.request));
        assert!(!saved.announce(&row.request));
        // The card stays until Done, even though no second notification went.
        assert!(saved.worth_telling(&row, now, Some(true)));
        assert!(saved.dismiss(&row.request));
        assert!(!saved.worth_telling(&row, now, Some(true)));
    }

    #[test]
    fn news_saves_the_last_hundred_announcements_and_dismissals_separately() {
        let mut saved = Saved::default();
        for id in 0..101 {
            assert!(saved.announce(&format!("request-{id}")));
        }
        assert!(saved.dismiss("request-0"));
        assert!(!saved.announce("request-1"));
        let restored = Saved::from_bytes(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(!restored.announced("request-0"));
        assert!(restored.announced("request-1"));
        assert!(restored.dismissed("request-0"));
        assert!(!restored.dismissed("request-1"));
    }

    #[test]
    fn news_needs_a_press_and_a_matching_fresh_read_to_take_back() {
        let mut row = added();
        row.can_take_back = true;
        let now = Now {
            wall: 1000,
            steady: 2000,
        };
        let mut card = Card::new(row.clone(), now);
        assert!(card.read(now, Some(Some(&row)), None).is_empty());
        let no = card.page().main.unwrap().key;
        assert!(card.press_operation(no).is_some());
        assert_eq!(card.press(no, now), vec![Action::Read]);
        let mut changed = row.clone();
        changed.network = super::super::tests::asking().network;
        assert!(card.read(now, Some(Some(&changed)), None).is_empty());
        let no = card.page().main.unwrap().key;
        assert_eq!(
            card.press(
                no,
                Now {
                    steady: 2800,
                    ..now
                }
            ),
            vec![Action::Read]
        );
        assert_eq!(
            card.read(
                Now {
                    steady: 2800,
                    ..now
                },
                Some(Some(&row)),
                None
            ),
            vec![Action::TakeBack(row.request.clone())]
        );
        assert!(card.read(now, Some(Some(&row)), None).is_empty());
    }

    #[test]
    fn a_news_retry_after_a_write_that_never_left_reads_but_does_not_send() {
        let mut row = added();
        row.can_take_back = true;
        let now = Now {
            wall: 1000,
            steady: 2000,
        };
        let mut card = Card::new(row.clone(), now);
        assert_eq!(
            card.press(card.page().main.unwrap().key, now),
            vec![Action::Read]
        );
        assert_eq!(
            card.read(now, Some(Some(&row)), None),
            vec![Action::TakeBack(row.request.clone())]
        );
        assert!(card.taken_back(now, TakenBack::NotSent, None).is_empty());
        let now = Now {
            steady: card.wakes_at().unwrap(),
            ..now
        };
        assert_eq!(card.woke(now), vec![Action::Read]);
        assert!(card.read(now, Some(Some(&row)), None).is_empty());
        assert!(card.is_shown());
        assert!(!card.is_taking_back());
    }

    #[test]
    fn news_opens_only_the_known_joined_computer_and_closes_when_that_computer_is_removed() {
        let row = added();
        let now = Now {
            wall: 1000,
            steady: 2000,
        };
        let mut card = Card::new(row.clone(), now);
        assert!(card.removed(now).is_empty());
        assert!(card.is_over());
        for present in [Some(true), None] {
            let mut card = Card::new(row.clone(), now);
            assert_eq!(
                card.press(card.page().main.unwrap().key, now),
                vec![Action::Read]
            );
            assert_eq!(
                card.read(now, Some(Some(&row)), present),
                vec![Action::OpenRemoval(
                    row.fingerprint.clone().filter(|_| present == Some(true))
                )]
            );
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Read,
    TakeBack(String),
    OpenRemoval(Option<String>),
    Computers,
    Done,
}

pub struct Card {
    reviewed: Row,
    state: Added,
    reading: Option<u64>,
    taking_back: Option<u64>,
    pressed_to_take_back: bool,
}

impl Card {
    pub fn new(row: Row, now: Now) -> Self {
        Self {
            state: Added::new(super::ON, news_of(&row, now.wall)),
            reviewed: row,
            reading: None,
            taking_back: None,
            pressed_to_take_back: false,
        }
    }

    pub fn request(&self) -> &str {
        &self.reviewed.request
    }

    pub fn page(&self) -> Page {
        self.state.page()
    }

    pub fn is_over(&self) -> bool {
        self.state.is_over()
    }

    pub fn is_shown(&self) -> bool {
        self.state.is_shown()
    }

    pub fn wakes_at(&self) -> Option<u64> {
        self.state.wakes_at()
    }

    pub fn woke(&mut self, now: Now) -> Vec<Action> {
        self.feed(now, Event::Woke, false)
    }

    pub fn online(&mut self, now: Now) -> Vec<Action> {
        self.feed(now, Event::Online, false)
    }

    pub fn reading(&self) -> bool {
        self.reading.is_some()
    }

    pub fn is_taking_back(&self) -> bool {
        self.taking_back.is_some()
    }

    fn button(&self, key: ButtonKey) -> Option<Button> {
        if !self.state.is_shown() {
            return None;
        }
        let page = self.page();
        [page.main, page.second]
            .into_iter()
            .flatten()
            .find(|button| button.key == key && button.works)
    }

    pub fn press_operation(&self, key: ButtonKey) -> Option<Operation> {
        let button = self.button(key)?;
        (button.press == Press::NotMe)
            .then(|| operation(&self.reviewed, Op::CallosumComputerAddTakeBack, "take-back"))
    }

    pub fn press(&mut self, key: ButtonKey, now: Now) -> Vec<Action> {
        let Some(button) = self.button(key) else {
            return Vec::new();
        };
        self.pressed_to_take_back = button.press == Press::NotMe;
        let mut out = self.feed(now, Event::Pressed(key), false);
        if button.press == Press::Done && self.is_over() {
            out.push(Action::Done);
        }
        out
    }

    pub fn removed(&mut self, now: Now) -> Vec<Action> {
        self.feed(
            now,
            Event::RemovedElsewhere {
                request: self.reviewed.request.clone(),
            },
            false,
        )
    }

    pub fn read(
        &mut self,
        now: Now,
        answer: Option<Option<&Row>>,
        present: Option<bool>,
    ) -> Vec<Action> {
        let Some(number) = self.reading.take() else {
            return Vec::new();
        };
        let standing = match answer {
            None => Standing::NoAnswer,
            Some(None) => Standing::NotListed,
            Some(Some(row))
                if matches!(row.step, Step::TakenBack | Step::Failed)
                    || !row.can_take_back && present == Some(false) =>
            {
                Standing::Gone
            }
            Some(Some(row))
                if row.can_take_back && row.confirmation() == self.reviewed.confirmation() =>
            {
                Standing::Waiting
            }
            Some(Some(row)) if row.step == Step::Added && !row.can_take_back => Standing::Joined,
            _ => Standing::NoAnswer,
        };
        let may_take_back =
            std::mem::take(&mut self.pressed_to_take_back) && standing == Standing::Waiting;
        let mut out = self.feed(now, Event::Standing(number, standing), may_take_back);
        for action in &mut out {
            if let Action::OpenRemoval(fingerprint) = action {
                *fingerprint = answer
                    .flatten()
                    .and_then(|row| row.fingerprint.clone())
                    .filter(|_| present == Some(true));
            }
        }
        out
    }

    pub fn taken_back(
        &mut self,
        now: Now,
        answer: TakenBack,
        fingerprint: Option<String>,
    ) -> Vec<Action> {
        let Some(number) = self.taking_back.take() else {
            return Vec::new();
        };
        let mut out = self.feed(now, Event::TakenBack(number, answer), false);
        for action in &mut out {
            if let Action::OpenRemoval(found) = action {
                found.clone_from(&fingerprint);
            }
        }
        out
    }

    fn feed(&mut self, now: Now, event: Event, may_take_back: bool) -> Vec<Action> {
        let mut orders = std::collections::VecDeque::from(self.state.handle(now.steady, event));
        let mut actions = Vec::new();
        let mut permitted = may_take_back;
        while let Some(order) = orders.pop_front() {
            let action = match order {
                Do::ReadAdds { number, .. } => {
                    self.reading = Some(number);
                    Some(Action::Read)
                }
                Do::TakeBack { number, request }
                    if self.state.is_shown() && std::mem::take(&mut permitted) =>
                {
                    self.taking_back = Some(number);
                    Some(Action::TakeBack(request))
                }
                Do::TakeBack { number, .. } => {
                    // This is a new order from the page's retry clock, not a
                    // new press. Connected Devices retries accepted removals.
                    orders.extend(
                        self.state
                            .handle(now.steady, Event::TakenBack(number, TakenBack::NotSent)),
                    );
                    None
                }
                Do::OpenRemoval { .. } => Some(Action::OpenRemoval(None)),
                Do::OpenComputers => Some(Action::Computers),
                _ => None,
            };
            actions.extend(action);
        }
        actions
    }
}
