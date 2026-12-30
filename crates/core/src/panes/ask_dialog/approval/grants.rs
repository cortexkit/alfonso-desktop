//! What allowing a card with typed text or a vault request sends and keeps.

use std::collections::HashMap;

use crate::approvals_under_way::{Kind, UnderWay};
use crate::model::{Ask, AskOption};
use crate::vault_view::{self, ItemView, RecordView, VaultKind, VaultView};
use crate::wire::consent::{AnswerRequest, AnswerRequests, Answered, Approvals, Card, Input};
use crate::wire::sealed::{SecretText, seal_os};
use crate::wire::vault_answer::{
    NO_SHARED_DURATION, Status, StatusTarget, Step, Stopped, VaultAnswer,
};
use crate::wire::vault_approval::{Authority, Duration};
use crate::wire::vault_cards::VaultCard;
use crate::wire::vault_cards::home::Home;

use super::{Route, needs_sealing, route, vault_has_switches};

/// Builds the answer granting a card with typed text. A decline or a retry
/// needs no sealing and never reads the field: the ordinary answer path
/// finds the kept bytes. Call only after the person's press is authorized.
pub fn sealed_request(
    card: &Card,
    choice: &str,
    kept: &AnswerRequests,
    typed: impl FnOnce() -> SecretText,
) -> Option<Result<AnswerRequest, String>> {
    if !needs_sealing(card, choice, kept) {
        return None;
    }
    let Some(Input::SealedText(spec)) = card.inputs.first() else {
        return Some(Err(super::UNSUPPORTED.into()));
    };
    Some(
        seal_os(spec, &card.id, card.round, typed())
            .map_err(|error| error.to_string())
            .and_then(|sealed| AnswerRequest::new(card, choice, vec![sealed])),
    )
}

/// What was `typed` for `card`, sealed for its Approvals now. None for a card
/// that asks for no text.
pub fn sealed_input(
    card: &Card,
    typed: SecretText,
) -> Option<Result<crate::wire::sealed::SealedInput, String>> {
    let Input::SealedText(spec) = card.inputs.first()? else {
        return Some(Err(super::UNSUPPORTED.into()));
    };
    let sealed = seal_os(spec, &card.id, card.round, typed);
    Some(sealed.map_err(|error| error.to_string()))
}

/// A fresh Return in the masked field gives the first grant directly. Typing
/// takes the place of readying the choice; only an authorized press can send.
pub fn typed_return(ask: &Ask) -> Option<&AskOption> {
    ask.options.iter().find(|option| option.grant)
}

pub use crate::vault_view::APPROVING_OFF;

/// Whether this computer can allow a secret-use or secret-bearing flow-install
/// card itself, from the vault's answer to `secret.home`. The
/// vault takes such an Allow from this app only on the computer that holds
/// it, with desktop approval in confirm mode: there it shows the computer's
/// own check (Touch ID or the password, Windows Hello, the system password
/// prompt) before granting. Any other mode counts as off. Vault-access
/// cards keep their own rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeApproval<'a> {
    /// The vault hasn't answered yet: no Allow, and no line.
    Waiting,
    /// This computer holds the vault and asks the person to confirm.
    Confirms,
    /// This computer holds the vault but approving here is off or not
    /// readable.
    Off,
    /// Another computer holds the vault: its member id, when the vault names it.
    Elsewhere(Option<&'a str>),
}

impl<'a> HomeApproval<'a> {
    /// `read` is `None` until the vault answers; then the home it reported,
    /// or `None` inside when its reply was refused or couldn't be read.
    pub fn of(read: Option<Option<&'a Home>>) -> Self {
        match read {
            None => Self::Waiting,
            Some(Some(home)) if !home.proves(None) => Self::Elsewhere(home.member()),
            Some(Some(home)) if home.authority().confirms() => Self::Confirms,
            Some(_) => Self::Off,
        }
    }

    /// The line the card shows while it can't be allowed here. `name` turns
    /// the home's member id into its computer's name, when this app knows it.
    pub fn line(self, name: impl FnOnce(&str) -> Option<String>) -> Option<String> {
        match self {
            Self::Waiting | Self::Confirms => None,
            Self::Off => Some(APPROVING_OFF.into()),
            Self::Elsewhere(member) => {
                Some(vault_view::not_home_words(member.and_then(name).as_deref()))
            }
        }
    }
}

/// Whether `card`'s Allow follows [`HomeApproval`]: a readable secret-use or
/// secret-bearing flow-install card.
pub fn approved_at_home(card: &Card) -> bool {
    matches!(&card.vault, Some(Ok(vault)) if !matches!(vault, VaultCard::Access(_)))
}

/// What can be picked on a vault card and where the last press stopped.
#[derive(Default)]
pub struct VaultChoices {
    /// The requests switched on, by request id. All start on.
    pub included: Vec<String>,
    /// The duration last picked, even if the current requests no longer offer it.
    chosen: Option<Duration>,
    /// Whether the box is ticked that has lasting access cover the Fonso's
    /// workers, too. Only a request that offers both has the box.
    workers: bool,
    /// The request the arrow keys are on.
    pub cursor: usize,
    /// Why the last press stopped, if it did.
    pub stopped: Option<Stopped>,
    /// Moves each time the picked duration or the requests switched on
    /// change here, and never moves back, so an Allow drawn under one pick
    /// never stands under another, even the same one picked again.
    changes: u64,
}

/// What a fresh press of Allow asks the vault for. On a retry the kept
/// request takes its place, regardless of the duration now shown picked.
pub struct VaultSelection {
    /// The card's granting choice id.
    pub choice: String,
    /// The requests switched on.
    pub included: Vec<String>,
    /// The picked duration, absent for a flow.
    pub duration: Option<Duration>,
}

/// The box that has "Until you revoke it" cover the Fonso's workers, too.
pub const ALSO_WORKERS: &str = "Also for its workers";

/// The key that picks the next wider duration.
pub const DURATION_KEY: &str = "t";

impl VaultChoices {
    /// Starts with every request on and the narrowest duration picked.
    pub fn of(ask: &Ask) -> Self {
        Self::at(ask, i64::MIN)
    }

    /// Starts a choice with only the requests still able to be granted.
    pub fn at(ask: &Ask, now: i64) -> Self {
        Self {
            included: ask
                .vault
                .iter()
                .flat_map(|vault| &vault.items)
                .filter(|item| item.expires_at > now)
                .map(|item| item.request_id.clone())
                .collect(),
            ..Self::default()
        }
    }

    /// The durations the switched-on requests share, narrowest first.
    pub fn shared(&self, vault: Option<&VaultView>) -> Vec<Duration> {
        self.shared_at(vault, i64::MIN)
    }

    pub fn shared_at(&self, vault: Option<&VaultView>, now: i64) -> Vec<Duration> {
        vault.map_or_else(Vec::new, |vault| {
            vault_view::shared_durations(&vault.items, &self.live(vault, now))
        })
    }

    fn live(&self, vault: &VaultView, now: i64) -> Vec<String> {
        self.included
            .iter()
            .filter(|id| {
                vault
                    .items
                    .iter()
                    .any(|item| item.request_id == **id && item.expires_at > now)
            })
            .cloned()
            .collect()
    }

    /// Removes expired choices so a later redraw cannot turn them back on.
    pub fn expire(&mut self, vault: &VaultView, now: i64) {
        if vault.kind == VaultKind::SecretUse {
            self.included = self.live(vault, now);
        }
    }

    /// Whether every request of a secret-use card has passed its own
    /// deadline, so that a new grant has nothing left to name. This is
    /// about a grant not yet made. A grant the vault already took, or may
    /// have taken, whose card still lacks its answer is continued with the
    /// requests it named, expired or not, and does not ask this.
    pub fn all_expired(vault: &VaultView, now: i64) -> bool {
        vault.kind == VaultKind::SecretUse
            && !vault.items.is_empty()
            && vault.items.iter().all(|item| item.expires_at <= now)
    }

    /// The duration chips are offered on readable cards for using a secret.
    pub fn shows_durations(vault: &VaultView) -> bool {
        vault.kind == VaultKind::SecretUse && vault.problem.is_none()
    }

    /// The duration that is currently picked, if any are offered.
    pub fn picked(&self, vault: Option<&VaultView>) -> Option<Duration> {
        self.picked_at(vault, i64::MIN)
    }

    pub fn picked_at(&self, vault: Option<&VaultView>, now: i64) -> Option<Duration> {
        vault_view::picked(&self.shared_at(vault, now), self.chosen)
    }

    /// Remembers the duration whose chip the person pressed. Another one
    /// unticks the box for the workers, so access that wide is always a
    /// choice made just now.
    pub fn choose_duration(&mut self, duration: Duration) {
        if self.chosen != Some(duration) {
            self.workers = false;
        }
        self.chosen = Some(duration);
        self.changes += 1;
    }

    /// The one request still switched on that offers signed records.
    fn offering<'v>(&self, vault: Option<&'v VaultView>, now: i64) -> Option<&'v ItemView> {
        let vault = vault?;
        let live = self.live(vault, now);
        let mut items = vault.items.iter();
        items.find(|item| !item.records.is_empty() && live.contains(&item.request_id))
    }

    /// The signed record the picks stand for; none while a duration is
    /// picked that no record is behind, and on a request without any.
    pub fn record_at<'v>(&self, vault: Option<&'v VaultView>, now: i64) -> Option<&'v RecordView> {
        let picked = self.picked_at(vault, now)?;
        let records = &self.offering(vault, now)?.records;
        let mut of = records.iter().filter(|record| record.duration == picked);
        let first = of.next()?;
        match of.next() {
            None => Some(first),
            Some(second) => Some(if first.workers == self.workers {
                first
            } else {
                second
            }),
        }
    }

    /// Whether the box for the workers is ticked. There is one only while
    /// lasting access is picked on a request that offers it both with and
    /// without them.
    pub fn workers_at(&self, vault: Option<&VaultView>, now: i64) -> Option<bool> {
        let picked = self.picked_at(vault, now)?;
        let records = &self.offering(vault, now)?.records;
        let same = records.iter().filter(|record| record.duration == picked);
        (same.count() > 1).then_some(self.workers)
    }

    /// Ticks or unticks the box for the workers, while there is one.
    pub fn toggle_workers(&mut self, vault: Option<&VaultView>, now: i64) {
        if self.workers_at(vault, now).is_some() {
            self.workers = !self.workers;
            self.changes += 1;
        }
    }

    /// How often the picked duration or the requests switched on changed
    /// here: a count that never moves back.
    pub fn revision(&self) -> u64 {
        self.changes
    }

    /// Whether the card offers a switch for each request.
    pub fn has_switches(vault: Option<&VaultView>) -> bool {
        vault.is_some_and(|vault| vault_has_switches(vault.kind, vault.items.len()))
    }

    /// The vault holds the grant or may hold it, so the card offers no decline.
    pub fn hides_decline(&self) -> bool {
        self.stopped.as_ref().is_some_and(Stopped::hides_decline)
    }

    /// A switch press also moves the arrow keys' cursor to that request.
    pub fn click_switch(&mut self, vault: Option<&VaultView>, at: usize) {
        self.click_at(vault, at, i64::MIN);
    }

    pub fn click_at(&mut self, vault: Option<&VaultView>, at: usize, now: i64) {
        if vault
            .and_then(|view| view.items.get(at))
            .is_some_and(|item| item.expires_at > now)
        {
            self.cursor = at;
            self.toggle_at(vault, at, now);
        }
    }

    /// Switches one request on or off. A press that stopped uses the request
    /// it already built, so its switches no longer change the selection.
    pub fn toggle(&mut self, vault: Option<&VaultView>, at: usize) {
        self.toggle_at(vault, at, i64::MIN);
    }

    pub fn toggle_at(&mut self, vault: Option<&VaultView>, at: usize, now: i64) {
        if !Self::has_switches(vault) || self.stopped.is_some() {
            return;
        }
        let Some(id) = vault
            .and_then(|vault| vault.items.get(at))
            .filter(|item| item.expires_at > now)
            .map(|item| item.request_id.clone())
        else {
            return;
        };
        match self.included.iter().position(|on| *on == id) {
            Some(on) => {
                self.included.remove(on);
            }
            None => self.included.push(id),
        }
        self.changes += 1;
    }

    /// Moves the arrow keys' request up or down.
    pub fn move_cursor(&mut self, vault: Option<&VaultView>, down: bool) {
        let count = vault.map_or(0, |vault| vault.items.len());
        if count == 0 {
            return;
        }
        self.cursor = if down {
            (self.cursor + 1).min(count - 1)
        } else {
            self.cursor.saturating_sub(1)
        };
    }

    /// Picks the next wider duration, round to the narrowest after the widest.
    pub fn cycle_duration(&mut self, vault: Option<&VaultView>) {
        self.cycle_at(vault, i64::MIN);
    }

    pub fn cycle_at(&mut self, vault: Option<&VaultView>, now: i64) {
        let shared = self.shared_at(vault, now);
        let Some(picked) = vault_view::picked(&shared, self.chosen) else {
            return;
        };
        let at = shared.iter().position(|d| *d == picked).unwrap_or(0);
        if let Some(next) = shared.get((at + 1) % shared.len()) {
            self.choose_duration(*next);
        }
    }

    /// What Allow sends, or why it cannot go. None for a choice that does
    /// not go to the vault. Only a fresh press needs newly chosen controls.
    pub fn selection(
        &self,
        ask: &Ask,
        option: &AskOption,
        fresh: bool,
    ) -> Option<Result<VaultSelection, String>> {
        self.selection_at(ask, option, fresh, i64::MIN)
    }

    pub fn selection_at(
        &self,
        ask: &Ask,
        option: &AskOption,
        fresh: bool,
        now: i64,
    ) -> Option<Result<VaultSelection, String>> {
        let vault = ask.vault.as_ref()?;
        if route(ask, option) != Route::Vault {
            return None;
        }
        if let Some(problem) = &vault.problem {
            return Some(Err(problem.clone()));
        }
        let choice = option.id.clone()?;
        let mut included = self.included.clone();
        let mut picked = self.picked(Some(vault));
        if fresh && vault.kind == VaultKind::SecretUse {
            included = self.live(vault, now);
            picked = self.picked_at(Some(vault), now);
            if included.is_empty() {
                return Some(Err("Switch on at least one request to allow it.".into()));
            }
            if picked.is_none() {
                return Some(Err(NO_SHARED_DURATION.into()));
            }
        }
        Some(Ok(VaultSelection {
            choice,
            included,
            duration: picked,
        }))
    }
}

/// The button below a grant's stopped message and the choice it continues.
pub fn retry_choice<'a>(stopped: &Stopped, ask: &'a Ask) -> Option<(&'static str, &'a AskOption)> {
    let label = match stopped {
        Stopped::Unconfirmed => "Try again",
        Stopped::Unanswered(_) => "Send the answer again",
        Stopped::NothingAllowed(_)
        | Stopped::AccessRefused(_)
        | Stopped::ConfirmationRefused(_)
        | Stopped::Stale => return None,
    };
    Some((label, ask.options.iter().find(|option| option.grant)?))
}

/// A vault grant kept between presses, by the card and round. An unknown
/// outcome keeps the original request bytes and continues only on another press.
#[derive(Default)]
pub struct VaultAnswers {
    held: HashMap<(String, u64), Held>,
    /// Where each grant is kept as well, for the next start of the app.
    under_way: UnderWay,
}

enum Held {
    Waiting {
        answer: Box<VaultAnswer>,
        stopped: Stopped,
        status: Option<Box<Status>>,
    },
    /// The vault made no grant, but must not be asked for a fresh check yet.
    Backoff { until_ms: i64, stopped: Stopped },
    /// Another press now would create a second request while the first is on its way.
    Sending {
        previous: Option<Stopped>,
        /// The request as the press built it, for when its reply never comes.
        frozen: Box<VaultAnswer>,
    },
}

impl VaultAnswers {
    /// Keeps every grant from here on in `under_way`, too.
    pub fn keep_in(&mut self, under_way: UnderWay) {
        self.under_way = under_way;
    }

    /// Brings back each grant from before the start whose card this
    /// computer's list holds again, unchanged. It belongs to no window: the
    /// one that shows the card offers to go on with it. Returns whether any
    /// came back.
    pub fn take_back(&mut self, approvals: &Approvals) -> bool {
        let mut any = false;
        for entry in self.under_way.waiting(Kind::Vault) {
            let Some(card) = approvals
                .cards
                .get(&entry.card)
                .filter(|card| card.state == "pending" && card.fleet.is_none())
                .filter(|card| approvals.computer_of(&card.id).is_none())
            else {
                continue;
            };
            let key = (card.id.clone(), card.round);
            if self.held.contains_key(&key) {
                continue;
            }
            let Some(answer) = VaultAnswer::continued(card, &entry) else {
                continue;
            };
            self.under_way.found(&entry.key());
            let stopped = stopped_at(answer.step());
            let answer = Box::new(answer.kept_in(&self.under_way));
            let status = lost_status(&answer, &stopped);
            self.held.insert(
                key,
                Held::Waiting {
                    answer,
                    stopped,
                    status,
                },
            );
            any = true;
        }
        any
    }

    /// Starts a press of Allow, using the first request if its outcome is
    /// unknown. A press while a request is on its way sends nothing. A new
    /// request takes an `authority` that lets this computer approve; one
    /// already built is continued as it was.
    pub fn begin(
        &mut self,
        card: &Card,
        selection: VaultSelection,
        now_ms: i64,
        authority: &Authority,
    ) -> Result<VaultAnswer, Stopped> {
        // A grant kept for an earlier filing under this id and round must
        // never go out for a fleet card, nor a new one start: a fleet
        // card's Allow has its own checked route. What is kept stays kept
        // for the filing it was made for.
        if card.fleet.is_some() {
            return Err(Stopped::NothingAllowed(super::NO_CHOICE.into()));
        }
        let key = (card.id.clone(), card.round);
        let (answer, previous) = match self.held.remove(&key) {
            Some(sending @ Held::Sending { .. }) => {
                self.held.insert(key, sending);
                return Err(Stopped::NothingAllowed(
                    "This approval is already on its way.".into(),
                ));
            }
            Some(Held::Waiting {
                answer, stopped, ..
            }) if answer.choice() == selection.choice => (*answer, Some(stopped)),
            _ => (
                VaultAnswer::new(
                    card,
                    &selection.choice,
                    &selection.included,
                    selection.duration,
                    now_ms,
                    authority,
                )
                .map_err(Stopped::NothingAllowed)?
                .kept_in(&self.under_way),
                None,
            ),
        };
        self.held.insert(
            key,
            Held::Sending {
                previous,
                frozen: Box::new(answer.clone()),
            },
        );
        Ok(answer)
    }

    /// Keeps a partly done grant, or the wait before a fresh computer check.
    pub fn finish(
        &mut self,
        answer: VaultAnswer,
        outcome: &Result<Answered, Stopped>,
        received_at_ms: i64,
    ) {
        let key = (answer.card().to_string(), answer.round());
        match outcome {
            Err(stopped @ (Stopped::Unconfirmed | Stopped::Unanswered(_))) => {
                let status = lost_status(&answer, stopped);
                self.held.insert(
                    key,
                    Held::Waiting {
                        answer: Box::new(answer),
                        stopped: stopped.clone(),
                        status,
                    },
                );
            }
            _ => {
                if let Err(stopped @ Stopped::ConfirmationRefused(refusal)) = outcome
                    && let Some(until_ms) = refusal.retry_at_ms(received_at_ms)
                {
                    self.held.insert(
                        key,
                        Held::Backoff {
                            until_ms,
                            stopped: stopped.clone(),
                        },
                    );
                } else {
                    self.held.remove(&key);
                }
            }
        }
    }

    /// Whether a fresh computer check can start. A backoff belongs to just
    /// the refused card and round, even if its dialog is closed and reopened.
    pub fn check_ready(&self, id: &str, round: u64, now_ms: i64) -> bool {
        !matches!(self.held.get(&(id.to_string(), round)),
            Some(Held::Backoff { until_ms, .. }) if now_ms < *until_ms)
    }

    /// A permission review has replaced the card while its ordinary vault
    /// request was in flight. Its late reply cannot offer a retry on that
    /// review. Leave other rounds and previously settled requests alone.
    pub fn discard(&mut self, id: &str, round: u64) {
        use std::collections::hash_map::Entry;
        if let Entry::Occupied(entry) = self.held.entry((id.to_owned(), round))
            && matches!(entry.get(), Held::Sending { .. })
        {
            entry.remove();
        }
    }

    /// The task itself stopped without returning the request it held.
    pub fn interrupted(&mut self, id: &str, round: u64) -> Stopped {
        let key = (id.to_string(), round);
        let Some(Held::Sending {
            frozen: mut answer, ..
        }) = self.held.remove(&key)
        else {
            return Stopped::Unconfirmed;
        };
        answer.may_have_gone();
        // The task may have completed the write just before failing. Keep the
        // request from the start of the press, which can be replayed as sent.
        let stopped = stopped_at(answer.step());
        let status = lost_status(&answer, &stopped);
        self.held.insert(
            key,
            Held::Waiting {
                answer,
                stopped: stopped.clone(),
                status,
            },
        );
        stopped
    }

    /// Where the previous press stopped, if it left a grant to continue.
    pub fn step(&self, id: &str, round: u64) -> Option<Step> {
        match self.held.get(&(id.to_string(), round))? {
            Held::Waiting { answer, .. } => Some(answer.step()),
            Held::Backoff { .. } | Held::Sending { .. } => None,
        }
    }

    /// Whether a press for this round still has a request on its way.
    pub fn sending(&self, id: &str, round: u64) -> bool {
        matches!(
            self.held.get(&(id.to_string(), round)),
            Some(Held::Sending { .. })
        )
    }

    pub fn confirming(&self, id: &str, round: u64) -> bool {
        matches!(
            self.held.get(&(id.to_string(), round)),
            Some(Held::Sending { frozen: answer, .. }) if answer.waits_for_confirmation()
        )
    }

    /// Why the kept grant stopped, even after the person closes its dialog.
    pub fn stopped(&self, id: &str, round: u64) -> Option<&Stopped> {
        match self.held.get(&(id.to_string(), round))? {
            Held::Waiting { stopped, .. } | Held::Backoff { stopped, .. } => Some(stopped),
            Held::Sending { previous, .. } => previous.as_ref(),
        }
    }

    /// Whether the vault holds a grant for this round or a lost reply may
    /// hide one, so the card must not offer a decline.
    pub fn hides_decline(&self, id: &str, round: u64) -> bool {
        self.stopped(id, round).is_some_and(Stopped::hides_decline)
    }

    /// The status reads of uncertain grants, shared by every window.
    pub fn statuses(&self) -> impl Iterator<Item = &Status> {
        self.held.values().filter_map(|held| match held {
            Held::Waiting { status, .. } => status.as_deref(),
            _ => None,
        })
    }

    pub fn status_mut(&mut self, target: &StatusTarget) -> Option<&mut Status> {
        match self.held.get_mut(&(target.id().into(), target.round()))? {
            Held::Waiting { status, .. } => status.as_deref_mut(),
            _ => None,
        }
    }
}

fn lost_status(answer: &VaultAnswer, stopped: &Stopped) -> Option<Box<Status>> {
    (*stopped == Stopped::Unconfirmed).then(|| Box::new(answer.status()))
}

/// Why a grant stands still at `step`, when nobody can say more.
fn stopped_at(step: Step) -> Stopped {
    match step {
        Step::Vault | Step::Done => Stopped::Unconfirmed,
        Step::Answer => Stopped::Unanswered("The answer could not be confirmed.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::consent;
    use serde_json::{Value, json};
    use subc_client_rs::CallError;

    /// What a vault that asks the person here to confirm says.
    fn confirm() -> Authority {
        Authority::Confirm("00000000000000000000000000000011".into())
    }

    fn batch() -> Card {
        consent::card(
            &serde_json::from_str(fixture!(
                "cingulate-secret-use-approval-v1/batch-phone-get.json"
            ))
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn a_fresh_vault_grant_names_only_live_requests_even_after_one_expires() {
        let mut ask = crate::live::tests_approval(&batch());
        let vault = ask.vault.as_mut().unwrap();
        vault.items[0].expires_at = 10;
        vault.items[1].expires_at = 20;
        let live = vault.items[1].request_id.clone();
        let grant = ask.options.iter().find(|o| o.grant).unwrap();
        let choices = VaultChoices::at(&ask, 0);
        assert_eq!(choices.included.len(), 2);
        assert_eq!(
            choices
                .selection_at(&ask, grant, true, 10)
                .unwrap()
                .unwrap()
                .included,
            [live]
        );
        assert!(
            choices
                .selection_at(&ask, grant, true, 20)
                .unwrap()
                .is_err()
        );
        assert_eq!(
            choices
                .selection_at(&ask, grant, false, 20)
                .unwrap()
                .unwrap()
                .included,
            choices.included
        );
    }

    #[test]
    fn expired_vault_switch_cannot_be_turned_on_by_click_or_key() {
        let mut ask = crate::live::tests_approval(&batch());
        ask.vault.as_mut().unwrap().items[0].expires_at = 10;
        let vault = ask.vault.as_ref();
        let mut choices = VaultChoices::at(&ask, 10);
        assert_eq!(choices.included.len(), 1);
        let before = choices.included.clone();
        choices.click_at(vault, 0, 10);
        choices.toggle_at(vault, 0, 10);
        assert_eq!(choices.included, before);
    }

    #[test]
    fn the_text_field_is_read_only_for_a_fresh_grant_that_understands_it() {
        let mut card = consent::tests::sudo_password_card();
        let mut kept = AnswerRequests::default();
        let grant = card
            .options
            .iter()
            .find(|o| o.effect == "grant")
            .unwrap()
            .id
            .clone();
        let decline = &card
            .options
            .iter()
            .find(|o| o.effect == "decline")
            .unwrap()
            .id;
        let no_read = || panic!("the field must not be read");
        assert!(sealed_request(&card, decline, &kept, no_read).is_none());
        let request = sealed_request(&card, &grant, &kept, || SecretText::new("invented".into()))
            .unwrap()
            .unwrap();
        kept.keep(&card, request.into()).unwrap();
        assert!(sealed_request(&card, &grant, &kept, no_read).is_none());
        card.round += 1;
        card.inputs = vec![Input::Unsupported];
        assert_eq!(
            sealed_request(&card, &grant, &kept, no_read)
                .and_then(Result::err)
                .as_deref(),
            Some(super::super::UNSUPPORTED),
        );
    }

    #[test]
    fn the_vault_switches_and_duration_control_what_a_fresh_press_selects() {
        let ask = crate::live::tests_approval(&batch());
        let grant = ask.options.iter().find(|option| option.grant).unwrap();
        let vault = ask.vault.as_ref();
        let mut choices = VaultChoices::of(&ask);
        let first = choices.included[0].clone();
        let second = choices.included[1].clone();
        assert_eq!(choices.picked(vault), Some(Duration::Once));
        assert!(VaultChoices::has_switches(vault));
        choices.click_switch(vault, 0);
        assert_eq!(choices.included, std::slice::from_ref(&second));
        choices.move_cursor(vault, true);
        choices.toggle(vault, choices.cursor);
        assert_eq!(
            choices.selection(&ask, grant, true).and_then(Result::err),
            Some("Switch on at least one request to allow it.".into()),
        );
        assert!(choices.selection(&ask, grant, false).unwrap().is_ok());
        choices.toggle(vault, 0);
        assert_eq!(choices.included, [first]);
        let duration = choices.shared(vault).last().copied().unwrap();
        choices.choose_duration(duration);
        assert_eq!(
            choices
                .selection(&ask, grant, true)
                .unwrap()
                .unwrap()
                .duration,
            Some(duration)
        );
    }

    #[tokio::test]
    async fn the_vault_grant_is_kept_by_card_round_and_step_until_settled() {
        let card = batch();
        let ask = crate::live::tests_approval(&card);
        let grant = ask.options.iter().find(|option| option.grant).unwrap();
        let mut choices = VaultChoices::of(&ask);
        choices.toggle(ask.vault.as_ref(), 1);
        let selection = || choices.selection(&ask, grant, true).unwrap().unwrap();
        let mut kept = VaultAnswers::default();
        assert!(!kept.hides_decline(&card.id, card.round));
        let mut sent = kept.begin(&card, selection(), 1, &confirm()).unwrap();
        assert!(kept.sending(&card.id, card.round));
        assert!(!kept.hides_decline(&card.id, card.round));
        assert_eq!(
            kept.begin(&card, selection(), 2, &confirm()).unwrap_err(),
            Stopped::NothingAllowed("This approval is already on its way.".into()),
        );
        let params = sent.vault_request().params.clone();
        let cingulate = sent.answer_body().to_vec();
        let outcome = sent
            .send_wire(|op, _| async move {
                assert_ne!(op, crate::wire::Op::ConsentAnswer);
                Err(CallError::OutcomeUnknown("lost vault reply".into()))
            })
            .await;
        assert_eq!(outcome, Err(Stopped::Unconfirmed));
        assert!(outcome.as_ref().unwrap_err().hides_decline());
        kept.finish(sent, &outcome, 2);
        assert_eq!(kept.step(&card.id, card.round), Some(Step::Vault));
        assert!(kept.hides_decline(&card.id, card.round));
        assert!(!kept.hides_decline(&card.id, card.round + 1));
        assert_eq!(kept.step(&card.id, card.round + 1), None);
        let mut sent = kept.begin(&card, selection(), 3, &confirm()).unwrap();
        assert!(kept.hides_decline(&card.id, card.round));
        assert_eq!(sent.vault_request().params, params);
        let outcome = sent.send_wire(|op, bytes| {
            std::future::ready(if op == crate::wire::Op::ConsentAnswer {
                assert_eq!(bytes, cingulate);
                Err(CallError::OutcomeUnknown("lost answer".into()))
            } else {
                let request: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(request["params"], params);
                Ok(serde_json::to_vec(&json!({"results": [{"request_id": choices.included[0], "outcome": "granted"}]})).unwrap())
            })
        }).await;
        assert!(matches!(outcome, Err(Stopped::Unanswered(_))));
        kept.finish(sent, &outcome, 3);
        assert_eq!(kept.step(&card.id, card.round), Some(Step::Answer));
        assert!(kept.hides_decline(&card.id, card.round), "the grant stands");
        let mut sent = kept.begin(&card, selection(), 4, &confirm()).unwrap();
        let outcome = sent
            .send_wire(|op, bytes| {
                assert_eq!(op, crate::wire::Op::ConsentAnswer);
                assert_eq!(bytes, cingulate);
                std::future::ready(Ok(br#"{"ok":true}"#.to_vec()))
            })
            .await;
        assert_eq!(outcome, Ok(Answered::Taken));
        kept.finish(sent, &outcome, 4);
        assert_eq!(kept.step(&card.id, card.round), None);
        assert!(!kept.hides_decline(&card.id, card.round));
        let sent = kept.begin(&card, selection(), 5, &confirm()).unwrap();
        kept.finish(sent, &Err(Stopped::NothingAllowed("Refused".into())), 5);
        assert!(!kept.hides_decline(&card.id, card.round));
    }

    fn listed(card: &Card) -> Approvals {
        let mut approvals = Approvals::default();
        approvals.apply(consent::Update::All(vec![card.clone()]));
        approvals
    }

    /// A grant from before a start comes back for its card on this computer's
    /// list, with the one button of the step it reached, and once.
    #[test]
    fn a_vault_grant_under_way_comes_back_after_a_start() {
        use crate::approvals_under_way::disk::Disk;

        let card = batch();
        let ask = crate::live::tests_approval(&card);
        let grant = ask.options.iter().find(|option| option.grant).unwrap();
        let choices = VaultChoices::of(&ask);
        let selection = || choices.selection(&ask, grant, true).unwrap().unwrap();
        let disk = Disk::default();
        let mut kept = VaultAnswers::default();
        kept.keep_in(disk.start(0));
        let mut sent = kept.begin(&card, selection(), 1, &confirm()).unwrap();
        {
            // The app closes while the vault is asked.
            let mut sending = std::pin::pin!(sent.send_wire(|_, _| std::future::pending()));
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(sending.as_mut().poll(&mut cx).is_pending());
        }
        for (step, label) in [
            (Step::Vault, "Try again"),
            (Step::Answer, "Send the answer again"),
        ] {
            let under_way = disk.start(0);
            let mut kept = VaultAnswers::default();
            kept.keep_in(under_way.clone());
            assert!(
                !kept.take_back(&Approvals::default()),
                "no card listed after the start"
            );
            assert_eq!(
                kept.statuses().count(),
                0,
                "no status read of an unlisted restored grant"
            );
            let mut there = Approvals::default();
            there.apply_there("51c3", consent::Update::All(vec![card.clone()]));
            assert!(!kept.take_back(&there), "a paired computer's list");
            assert!(kept.take_back(&listed(&card)));
            assert!(!kept.take_back(&listed(&card)), "once");
            assert_eq!(kept.step(&card.id, card.round), Some(step));
            assert!(kept.hides_decline(&card.id, card.round));
            let stopped = kept.stopped(&card.id, card.round).unwrap();
            assert_eq!(retry_choice(stopped, &ask).unwrap().0, label);
            // A press goes on with it, whatever is picked now and without a
            // word from the vault about this computer.
            let again = kept
                .begin(&card, selection(), 9, &Authority::Unknown)
                .unwrap();
            assert_eq!(again.vault_request().params, sent.vault_request().params);
            assert_eq!(again.answer_body(), sent.answer_body());
            let mut entry = disk.entries().remove(0);
            entry["stage"] = json!("granted");
            disk.plant(&[entry]);
        }
        let mut changed = card.clone();
        changed.round += 1;
        let mut kept = VaultAnswers::default();
        kept.keep_in(disk.start(0));
        assert!(!kept.take_back(&listed(&changed)));
        assert!(!kept.hides_decline(&card.id, changed.round), "a new card");
    }

    #[test]
    fn vault_check_backoff_starts_on_receipt_and_holds_only_that_card_round() {
        use crate::wire::vault_cards::ConfirmationRefusal;

        let card = batch();
        let ask = crate::live::tests_approval(&card);
        let grant = ask.options.iter().find(|option| option.grant).unwrap();
        let choices = VaultChoices::of(&ask);
        let selection = || choices.selection(&ask, grant, true).unwrap().unwrap();
        let mut kept = VaultAnswers::default();
        let refused = |retry_after_ms| {
            Err(Stopped::ConfirmationRefused(
                ConfirmationRefusal::Declined {
                    reason: "backoff",
                    retry_after_ms,
                },
            ))
        };

        let sent = kept.begin(&card, selection(), 1000, &confirm()).unwrap();
        kept.finish(sent, &refused(Some(500)), 2000);
        assert!(
            !kept.check_ready(&card.id, card.round, 2499),
            "the check must wait until the delay from receipt has passed"
        );
        assert!(kept.check_ready(&card.id, card.round, 2500));
        assert!(kept.check_ready(&card.id, card.round + 1, 2000));
        assert!(kept.check_ready("another card", card.round, 2000));
        assert_eq!(kept.step(&card.id, card.round), None, "no grant to replay");
        assert!(!kept.hides_decline(&card.id, card.round));

        let sent = kept.begin(&card, selection(), 2500, &confirm()).unwrap();
        kept.finish(sent, &refused(None), 2600);
        assert!(
            kept.check_ready(&card.id, card.round, 2600),
            "a refusal without a delay does not start a wait"
        );
    }

    #[test]
    fn vault_confirmation_keeps_the_request_even_if_the_send_task_is_interrupted() {
        let card = batch();
        let ask = crate::live::tests_approval(&card);
        let grant = ask.options.iter().find(|option| option.grant).unwrap();
        let choices = VaultChoices::of(&ask);
        let selection = || choices.selection(&ask, grant, true).unwrap().unwrap();
        let mut kept = VaultAnswers::default();
        let sent = kept.begin(&card, selection(), 1000, &confirm()).unwrap();
        assert_eq!(kept.interrupted(&card.id, card.round), Stopped::Unconfirmed);
        assert!(kept.hides_decline(&card.id, card.round));
        let retried = kept
            .begin(&card, selection(), 2000, &Authority::Off)
            .unwrap();
        assert_eq!(retried.vault_request().params, sent.vault_request().params);
        assert_eq!(retried.answer_body(), sent.answer_body());
    }

    /// A press on a card whose vault doesn't ask the person here to confirm
    /// builds nothing and leaves nothing on its way, so the same press goes
    /// once the vault's answer allows it.
    #[test]
    fn a_vault_grant_starts_only_where_the_vault_confirms() {
        let card = batch();
        let ask = crate::live::tests_approval(&card);
        let grant = ask.options.iter().find(|option| option.grant).unwrap();
        let choices = VaultChoices::of(&ask);
        let selection = || choices.selection(&ask, grant, true).unwrap().unwrap();
        let mut kept = VaultAnswers::default();
        for authority in [Authority::Unknown, Authority::Off, Authority::Unreadable] {
            assert!(
                matches!(
                    kept.begin(&card, selection(), 1000, &authority),
                    Err(Stopped::NothingAllowed(_))
                ),
                "{authority:?}"
            );
            assert!(!kept.sending(&card.id, card.round), "{authority:?}");
        }
        assert!(kept.begin(&card, selection(), 1000, &confirm()).is_ok());
        assert!(kept.sending(&card.id, card.round));
    }

    /// Allow shows only on the vault's own computer in confirm mode; every
    /// other answer the vault gives about its home leaves Decline alone.
    #[test]
    fn vault_cards_allow_only_on_the_confirming_home() {
        use crate::wire::vault_cards::home;
        let reply = |sample: &str| -> Option<Home> {
            let value: Value = serde_json::from_str(sample).unwrap();
            home::decode(&serde_json::to_vec(&value["reply"]).unwrap())
        };
        assert_eq!(HomeApproval::of(None), HomeApproval::Waiting);
        let confirm = reply(fixture!("secret-home-desktop-v1/home.confirm.json"));
        assert_eq!(
            HomeApproval::of(Some(confirm.as_ref())),
            HomeApproval::Confirms
        );
        for off in [
            fixture!("secret-home-desktop-v1/home.off.json"),
            fixture!("secret-home-desktop-v1/home.development.json"),
            fixture!("secret-home-desktop-v1/home.self.named.json"),
            fixture!("secret-home-desktop-v1/home.unset.single.json"),
            fixture!("secret-home-desktop-v1/home.refused.unstamped.json"),
        ] {
            let home = reply(off);
            assert_eq!(
                HomeApproval::of(Some(home.as_ref())),
                HomeApproval::Off,
                "{off}"
            );
        }
        let remote = reply(fixture!("secret-home-desktop-v1/home.remote.named.json"));
        let elsewhere = HomeApproval::of(Some(remote.as_ref()));
        assert_eq!(
            elsewhere,
            HomeApproval::Elsewhere(Some("fed-computer:00000000000000000000000000000021"))
        );

        let unnamed = |_: &str| None;
        assert_eq!(HomeApproval::Waiting.line(unnamed), None);
        assert_eq!(HomeApproval::Confirms.line(unnamed), None);
        assert_eq!(
            HomeApproval::Off.line(unnamed).as_deref(),
            Some("Approving vault requests on this computer is off. Answer this on your phone.")
        );
        assert_eq!(
            elsewhere.line(unnamed).as_deref(),
            Some("Approve this on the computer that holds your vault, or on your phone.")
        );
        assert_eq!(
            elsewhere.line(|_| Some("studio-mac".into())).as_deref(),
            Some(
                "Approve this on studio-mac or on your phone. This computer can\u{2019}t approve \
                 for studio-mac's vault."
            )
        );
    }

    #[test]
    fn vault_cards_that_follow_the_home_rule_are_the_readable_non_access_ones() {
        assert!(approved_at_home(&batch()));
        let mut unreadable = batch();
        unreadable.vault = Some(Err("unreadable".into()));
        assert!(!approved_at_home(&unreadable));
        let mut plain = batch();
        plain.vault = None;
        assert!(!approved_at_home(&plain));
        let access: Value = serde_json::from_str(fixture!(
            "vault-access-cards-served-v1/grant-with-computer-get-reply.json"
        ))
        .unwrap();
        assert!(!approved_at_home(
            &consent::card(&access["result"]).unwrap()
        ));
    }
}
