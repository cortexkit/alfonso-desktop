//! Connected Devices owns each addition. The shared page's orders describe
//! each step separately; most are answered from one local call or its row.

use add_computer_page as page;
use page::{Adding, Checked, Do, Event, Exchanged, Found, TakenBack};

use crate::computer_labels::Names;
use crate::gate::Operation;
use crate::wire::{Op, computer_add as wire};
use wire::{RefusalKind, Row, Step, Write};

pub mod news;
mod orders;
mod row;
#[cfg(test)]
mod tests;

/// A take-back is settled only by Connected Devices; a taking-back row can
/// survive both the original call and a restart of the app.
pub fn take_back_standing(row: &Row) -> Option<TakeBackAnswer> {
    match (row.step, row.reason.as_deref()) {
        (Step::TakenBack, _) | (Step::Failed, Some("over")) => Some(TakenBack::Done),
        (Step::Added, _) if row.waiting_there && !row.can_take_back => Some(TakenBack::Joined),
        _ => None,
    }
}

pub use page::{
    Button, Field, Ground, Look, Page, Press, RowKey, TakenBack as TakeBackAnswer, Text, Title,
    Zeroizing, typed, words,
};

pub const OPEN: &str = "Add a computer…";
pub const ON: page::On = page::On {
    device: page::Device::Computer,
    system: page::System::Computer,
    check: page::CheckBy::Icon,
    camera: false,
};

/// Keep the day's words from the shared sentence and render its clock time
/// in the same local, 24-hour form as the other Desktop pages.
pub fn clock_text(sentence: &sentences::Sentence, zone: &impl chrono::TimeZone) -> String {
    use chrono::Timelike;
    use sentences::{Piece, TimeForm};
    let mut sentence = sentence.clone();
    for piece in &mut sentence.pieces {
        if let Piece::Time {
            at,
            form: TimeForm::Clock,
        } = piece
        {
            let shown = chrono::DateTime::from_timestamp_millis(*at).map_or_else(
                || "—".to_owned(),
                |at| {
                    let at = at.with_timezone(zone);
                    format!("{:02}:{:02}", at.hour(), at.minute())
                },
            );
            *piece = Piece::Words(shown);
        }
    }
    sentences::text(&sentence)
}

/// A pasted QR carries one four-digit lookup and a 32-byte URL-safe value.
/// The service, not the field, says whether it can still be used.
pub fn qr_text(text: &str) -> bool {
    text.strip_prefix("https://cortexkit.io/add#")
        .and_then(|code| code.split_once('.'))
        .is_some_and(|(find, value)| {
            find.len() == 4
                && find.bytes().all(|b| b.is_ascii_digit())
                && value.len() == 43
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                && value.ends_with(|b| "AEIMQUYcgkosw048".contains(b))
        })
}

/// Both clocks come from the caller: service rows carry wall times, while the
/// page's intervals need elapsed time that includes sleep.
#[derive(Clone, Copy)]
pub struct Now {
    pub wall: i64,
    pub steady: page::Steady,
}

/// A replacement question can start a fresh shared page whose button numbers
/// begin at the same place. A button from the old question can't count there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    edition: u64,
    button: page::ButtonKey,
}

#[derive(Debug)]
pub enum Next {
    Write(Write),
    Read,
    Close,
    OpenComputers,
    OpenComputer(String),
    OpenRemoval(String),
    OpenSettings,
    SignIn,
}

#[derive(Clone, Copy)]
enum Permit {
    None,
    Confirm,
    Decline,
    TakeBack,
}

/// Which part of the one service operation the shared page is awaiting.
#[derive(Default)]
struct Awaiting {
    open: Option<u64>,
    opening_request: Option<String>,
    opening_due: Option<u64>,
    check: Option<u64>,
    read_check: bool,
    send: Option<u64>,
    receipt: Option<u64>,
    approve: Option<u64>,
    hand_out: Option<u64>,
    take_back: Option<u64>,
}

pub struct Attempt {
    adding: Adding,
    names: Names,
    edition: u64,
    shown: Option<Row>,
    question_page: Option<Page>,
    latest: Option<Row>,
    awaits: Awaiting,
    paused_at: Option<page::Steady>,
    slept_in_service: page::Steady,
    /// An open press already covers one decline of its own answer if the
    /// window is closed while it is still looking up the code.
    closed: bool,
    removing: bool,
    sentence: Option<String>,
}

impl Default for Attempt {
    fn default() -> Self {
        Self {
            adding: Adding::new(ON),
            names: Names::default(),
            edition: 0,
            shown: None,
            question_page: None,
            latest: None,
            awaits: Awaiting::default(),
            paused_at: None,
            slept_in_service: 0,
            closed: false,
            removing: false,
            sentence: None,
        }
    }
}

impl Attempt {
    pub fn named(names: Names) -> Self {
        Self {
            names,
            ..Self::default()
        }
    }

    pub fn from_asking(row: Row, now: Now) -> Self {
        Self::default().with_question(row, now)
    }

    pub fn refresh_names(&mut self, names: &Names) {
        if self.names != *names {
            self.names.clone_from(names);
        }
    }

    pub fn with_question(mut self, row: Row, now: Now) -> Self {
        if row.step == Step::Asking {
            self.question_from(row, now);
        }
        self
    }

    pub fn page(&self) -> Page {
        let mut page = self.adding.page();
        if page.title == Title::Added
            && page
                .second
                .is_some_and(|button| button.press == Press::Remove)
            && self.latest.as_ref().is_some_and(|row| !row.can_take_back)
        {
            page.second = None;
        }
        page
    }

    pub fn sentence(&self) -> Option<&str> {
        self.sentence.as_deref()
    }

    /// The question's original words, even after the page changes to Done.
    pub fn question_page(&self) -> Option<&Page> {
        self.question_page.as_ref()
    }

    pub fn request(&self) -> Option<&str> {
        self.shown
            .as_ref()
            .map(|row| row.request.as_str())
            .or(self.awaits.opening_request.as_deref())
    }

    pub fn fingerprint(&self, request: &str) -> Option<&str> {
        self.latest
            .as_ref()
            .filter(|row| row.request == request)?
            .fingerprint
            .as_deref()
    }

    pub fn key(&self, button: Button) -> Key {
        Key {
            edition: self.edition,
            button: button.key,
        }
    }

    /// Also used in the control path so a pointer gesture begun on an
    /// earlier question cannot end on the replacement question's button.
    pub fn edition(&self) -> u64 {
        self.edition
    }

    fn button(&self, key: Key) -> Option<Button> {
        let page = self.page();
        [page.main, page.second]
            .into_iter()
            .flatten()
            .find(|button| self.edition == key.edition && button.key == key.button && button.works)
    }

    pub fn is_over(&self) -> bool {
        self.awaits.open.is_none()
            && (self.adding.is_over()
                || self.closed && self.awaits.check.is_none() && !self.removing)
    }

    pub fn can_resume_removal(&self) -> bool {
        self.closed && self.removing && !self.is_over()
    }

    pub fn reopen(&mut self) {
        self.closed = false;
        self.edition += 1;
    }

    pub fn busy(&self) -> bool {
        self.awaits.open.is_some() || self.awaits.check.is_some()
    }

    pub fn confirming(&self) -> bool {
        self.awaits.check.is_some()
    }

    pub fn wants_confirm_read(&self) -> bool {
        self.awaits.read_check
    }

    pub fn wakes_at(&self) -> Option<page::Steady> {
        if let Some(at) = self.opening_deadline() {
            return Some(at);
        }
        if self.busy() || self.paused_at.is_some() {
            None
        } else {
            self.adding
                .wakes_at()
                .map(|at| at.saturating_add(self.slept_in_service))
        }
    }

    pub fn opening_deadline(&self) -> Option<u64> {
        self.awaits
            .opening_request
            .as_ref()
            .and(self.awaits.opening_due)
    }

    pub fn opening_elapsed(&mut self, now: Now) -> Vec<Next> {
        if self.opening_deadline().is_none_or(|at| at > now.steady) {
            return Vec::new();
        }
        self.awaits.open = None;
        self.awaits.opening_due = None;
        let request = self
            .awaits
            .opening_request
            .take()
            .expect("there was an opening deadline");
        if self.closed {
            return Vec::new();
        }
        self.closed = true;
        vec![Next::OpenComputer(request)]
    }

    /// The press that opens a code owns one open; the code isn't part of a
    /// gate operation or an authorization record.
    pub fn open_operation(&self, opening: u64) -> Operation {
        Operation {
            kind: Op::CallosumComputerAddOpen.name(),
            target: opening.to_string(),
            choice: "open".into(),
        }
    }

    pub fn press_operation(&self, key: Key) -> Option<Operation> {
        let button = self.button(key)?;
        let row = self.shown.as_ref()?;
        let (op, choice) = match button.press {
            Press::AddAnyway | Press::ConnectAnyway => (Op::CallosumComputerAddConfirm, "review"),
            Press::Add | Press::Connect | Press::PressAgainToAdd | Press::PressAgainToConnect => {
                (Op::CallosumComputerAddConfirm, "confirm")
            }
            Press::DontAdd | Press::NotNow => return self.close_operation(),
            Press::Remove => (Op::CallosumComputerAddTakeBack, "take-back"),
            _ => return None,
        };
        Some(operation(row, op, choice))
    }

    pub fn close_operation(&self) -> Option<Operation> {
        let row = self.shown.as_ref()?;
        (!self.busy() && self.latest.as_ref()?.step == Step::Asking)
            .then(|| operation(row, Op::CallosumComputerAddDecline, "decline"))
    }

    /// The application calls this after accepting the press for the operation
    /// above. Recheck the button rather than trusting a key from an old page.
    pub fn press(&mut self, now: Now, key: Key) -> Vec<Next> {
        let Some(button) = self.button(key) else {
            return Vec::new();
        };
        if matches!(button.press, Press::DontAdd | Press::NotNow) && self.awaits.check.is_some() {
            self.closed = true;
            return vec![Next::Close];
        }
        let permit = match button.press {
            Press::Add | Press::Connect | Press::PressAgainToAdd | Press::PressAgainToConnect => {
                Permit::Confirm
            }
            Press::DontAdd | Press::NotNow if self.close_operation().is_some() => Permit::Decline,
            Press::Remove => {
                self.removing = true;
                Permit::TakeBack
            }
            _ => Permit::None,
        };
        self.sentence = None;
        self.feed(now, Event::Pressed(key.button), permit)
    }

    pub fn close(&mut self, now: Now) -> Vec<Next> {
        let permit = if self.close_operation().is_some() {
            Permit::Decline
        } else {
            Permit::None
        };
        self.closed = true;
        // The confirmation may already have reached the service. Hide the
        // window without telling the page that the person declined it.
        if self.awaits.check.is_some() {
            return Vec::new();
        }
        if self.awaits.opening_request.take().is_some() {
            // The call has returned a row that was not a question. There's
            // no known question to cancel if the person closes while we read.
            self.awaits.open = None;
            self.awaits.opening_due = None;
        }
        self.feed(now, Event::Closed, permit)
    }

    pub fn submit(&mut self, now: Now, text: Zeroizing<String>) -> Vec<Next> {
        if self.closed || self.awaits.open.is_some() || self.page().field != Some(Field::Digits) {
            return Vec::new();
        }
        self.sentence = None;
        let shaped = typed(&text);
        let _shaped_text = Zeroizing::new(shaped.in_groups);
        if !shaped.can_continue && !qr_text(&text) {
            return Vec::new();
        }
        if let Some(number) = self.begin_lookup(now) {
            self.shown = None;
            self.question_page = None;
            self.latest = None;
            self.awaits.open = Some(number);
            self.awaits.opening_due = Some(now.steady.saturating_add(40_000));
            vec![Next::Write(Write::Open(wire::Code::new(text)))]
        } else {
            Vec::new()
        }
    }

    fn begin_lookup(&mut self, now: Now) -> Option<u64> {
        // The shared page's phone-style exchange keeps its code until an
        // answer. On desktop only the local call needs the real code.
        let orders = self
            .adding
            .handle(self.page_time(now), Event::Typed("000000000000".into()));
        match orders.as_slice() {
            [Do::LookUp { number, .. }] => Some(*number),
            _ => None,
        }
    }

    /// Begin from a complete replacement row, never from an old code. The
    /// local page's look-up and exchange have already happened at the service.
    fn question_from(&mut self, row: Row, now: Now) {
        let prior_far = self.shown.as_ref().is_some_and(|shown| {
            shown.request == row.request
                && shown.confirmation().network == wire::AnsweredNetwork::Other
        });
        self.adding = Adding::question(ON, row::asked(&row, &self.names, now, prior_far));
        self.edition += 1;
        self.awaits = Awaiting::default();
        self.paused_at = None;
        self.slept_in_service = 0;
        self.sentence = None;
        self.latest = Some(row.clone());
        self.shown = Some(row);
        let _ = self.feed(now, Event::Woke, Permit::None);
        self.question_page = Some(self.adding.page());
    }

    pub fn opened(&mut self, now: Now, answer: Result<wire::Reply, wire::Refusal>) -> Vec<Next> {
        let Some(number) = self.awaits.open.take() else {
            return Vec::new();
        };
        match answer {
            Ok(wire::Reply::Row(row)) if self.closed => {
                if row.step == Step::Asking {
                    vec![Next::Write(Write::Decline(row.request))]
                } else {
                    Vec::new()
                }
            }
            _ if self.closed => Vec::new(),
            Ok(wire::Reply::Row(row)) => self.open_row(now, number, *row, false),
            answer => {
                let refusal = answer.err().unwrap_or_else(wire::Refusal::unanswered);
                let (problem, sentence) = row::open_failure(&refusal, now);
                self.sentence = sentence;
                match problem {
                    row::OpenFailure::Found(found) => {
                        self.feed(now, Event::Found(number, found), Permit::None)
                    }
                    row::OpenFailure::Exchanged(exchanged) => {
                        self.open_failed_exchange(now, number, exchanged)
                    }
                }
            }
        }
    }

    fn open_failed_exchange(&mut self, now: Now, number: u64, exchanged: Exchanged) -> Vec<Next> {
        // The service already made the exchange. There is no question to decline.
        let orders = self.adding.handle(
            self.page_time(now),
            Event::Found(
                number,
                Found::Taken {
                    request: String::new(),
                    ends_in_ms: 0,
                },
            ),
        );
        if let [Do::Exchange { number, .. }] = orders.as_slice() {
            self.feed(now, Event::Exchanged(*number, exchanged), Permit::None)
        } else {
            Vec::new()
        }
    }

    fn open_row(&mut self, now: Now, number: u64, row: Row, checked: bool) -> Vec<Next> {
        let deadline = self.awaits.opening_due.take();
        self.awaits.opening_request = None;
        match row.step {
            Step::Asking => {
                self.question_from(row, now);
                Vec::new()
            }
            Step::Failed | Step::TakenBack => {
                self.open_failed_exchange(now, number, Exchanged::Refused(page::Refusal::NoRequest))
            }
            Step::InProgress if !checked && deadline.is_some_and(|at| at > now.steady) => {
                self.awaits.opening_request = Some(row.request.clone());
                self.awaits.opening_due = deadline;
                self.awaits.open = Some(number);
                self.latest = Some(row);
                vec![Next::Read]
            }
            _ => self.open_standing(row),
        }
    }

    fn open_standing(&mut self, row: Row) -> Vec<Next> {
        let request = row.request.clone();
        self.latest = Some(row);
        self.closed = true;
        vec![Next::OpenComputer(request)]
    }

    pub fn confirmed(&mut self, now: Now, answer: Result<wire::Reply, wire::Refusal>) -> Vec<Next> {
        let Some(number) = self.awaits.check else {
            return Vec::new();
        };
        match answer {
            Ok(wire::Reply::Row(row)) if self.request() == Some(row.request.as_str()) => {
                self.check_row(now, number, *row)
            }
            Err(error) if self.reset_question(now, error.add.as_deref()) => Vec::new(),
            Err(error) if error.kind == RefusalKind::Cancelled => {
                self.checked(now, number, Checked::Cancelled)
            }
            Err(error) if error.kind == RefusalKind::AppOnly => {
                self.sentence = Some(row::APP_ONLY.into());
                self.checked(now, number, Checked::Cancelled)
            }
            _ => {
                self.awaits.read_check = true;
                vec![Next::Read]
            }
        }
    }

    fn reset_question(&mut self, now: Now, changed: Option<&Row>) -> bool {
        let Some(row) = changed
            .filter(|row| row.step == Step::Asking && self.request() == Some(row.request.as_str()))
        else {
            return false;
        };
        if !self.closed {
            self.question_from(row.clone(), now);
        } else {
            self.awaits = Awaiting::default();
            self.paused_at = None;
        }
        true
    }

    fn checked(&mut self, now: Now, number: u64, checked: Checked) -> Vec<Next> {
        self.awaits.check = None;
        self.awaits.read_check = false;
        let out = self.feed(now, Event::Checked(number, checked), Permit::None);
        if checked != Checked::Passed {
            self.paused_at = None;
        }
        out
    }

    fn check_row(&mut self, now: Now, number: u64, row: Row) -> Vec<Next> {
        if row.step == Step::InProgress {
            self.awaits.read_check = true;
            return vec![Next::Read];
        }
        let checked = if row.step == Step::Asking {
            if self
                .shown
                .as_ref()
                .is_some_and(|shown| shown.confirmation() != row.confirmation())
            {
                self.reset_question(now, Some(&row));
                self.sentence = None;
                return Vec::new();
            }
            Checked::NoAnswer
        } else {
            Checked::Passed
        };
        self.latest = Some(row.clone());
        let mut out = self.checked(now, number, checked);
        out.extend(self.update_row(now, row));
        out
    }

    /// A push can carry the service's progress, but only a fresh read can
    /// make a lost confirmation safe to try again.
    pub fn observe(&mut self, now: Now, rows: &wire::Adds, fresh: bool) -> Vec<Next> {
        if let Some(request) = self.awaits.opening_request.as_deref() {
            let row = rows.adds.iter().find(|row| row.request == request);
            if !fresh && row.map(|row| row.step) != Some(Step::Asking) {
                return Vec::new();
            }
            if self.closed {
                return self.opened(
                    now,
                    row.cloned().map_or_else(
                        || Err(wire::Refusal::unanswered()),
                        |row| Ok(wire::Reply::Row(Box::new(row))),
                    ),
                );
            }
            let Some(number) = self.awaits.open.take() else {
                return Vec::new();
            };
            return if let Some(row) = row {
                self.open_row(now, number, row.clone(), fresh)
            } else {
                self.awaits.opening_due = None;
                self.awaits.opening_request = None;
                self.closed = true;
                vec![Next::OpenComputers]
            };
        }
        let Some(row) = rows
            .adds
            .iter()
            .find(|row| self.request() == Some(row.request.as_str()))
        else {
            return Vec::new();
        };
        if let Some(number) = self.awaits.check {
            if self.awaits.read_check && fresh && row.step != Step::InProgress {
                return self.check_row(now, number, row.clone());
            }
            return Vec::new();
        }
        if self.shown.is_none() {
            return Vec::new();
        }
        self.update_row(now, row.clone())
    }

    pub fn taken_back(
        &mut self,
        now: Now,
        answer: Result<wire::Reply, wire::Refusal>,
    ) -> Vec<Next> {
        let Some(number) = self.awaits.take_back else {
            return Vec::new();
        };
        match answer {
            Ok(wire::Reply::Row(row)) if self.request() == Some(row.request.as_str()) => {
                self.update_row(now, *row)
            }
            Err(error) if error.reason.as_deref() == Some("already_joined") => {
                self.awaits.take_back = None;
                self.feed(
                    now,
                    Event::TakenBack(number, TakenBack::Joined),
                    Permit::None,
                )
            }
            Err(error) if error.kind == RefusalKind::NotSent => {
                self.awaits.take_back = None;
                self.feed(
                    now,
                    Event::TakenBack(number, TakenBack::NotSent),
                    Permit::None,
                )
            }
            _ => vec![Next::Read],
        }
    }

    fn update_row(&mut self, now: Now, row: Row) -> Vec<Next> {
        // In an account without another computer no link can say that somebody
        // pressed Continue. The new computer then only stops waiting.
        let went_on = self
            .latest
            .as_ref()
            .is_some_and(|old| old.waiting_there && !row.waiting_there)
            && row.step == Step::Added;
        let removed = row.step == Step::TakenBack && self.awaits.take_back.is_none();
        self.latest = Some(row.clone());
        let mut out = self.advance(now);
        if went_on {
            out.extend(self.feed(
                now,
                Event::Continued {
                    request: row.request.clone(),
                },
                Permit::None,
            ));
        }
        if removed {
            out.extend(self.feed(
                now,
                Event::RemovedElsewhere {
                    request: row.request.clone(),
                },
                Permit::None,
            ));
        }
        out.extend(self.feed(
            now,
            Event::Links {
                request: row.request.clone(),
                links: row::links_for_page(&row),
            },
            Permit::None,
        ));
        out
    }

    /// The caller applies the latest service read before letting the local
    /// page expire anything. An unanswered confirmation has no local expiry.
    pub fn woke(&mut self, now: Now) -> Vec<Next> {
        if self.busy() || self.paused_at.is_some() {
            Vec::new()
        } else {
            let mut out = self.feed(now, Event::Woke, Permit::None);
            out.extend(self.advance(now));
            out
        }
    }

    pub fn online(&mut self, now: Now) -> Vec<Next> {
        if self.busy() || self.paused_at.is_some() {
            return Vec::new();
        }
        let mut out = self.feed(now, Event::Online, Permit::None);
        out.extend(self.advance(now));
        out
    }
}

pub fn operation(row: &Row, op: Op, choice: &'static str) -> Operation {
    let mut reviewed = row.confirmation();
    reviewed.computers.sort_unstable();
    Operation {
        kind: op.name(),
        target: serde_json::to_string(&reviewed).expect("reviewed addition scope encodes"),
        choice: choice.into(),
    }
}
