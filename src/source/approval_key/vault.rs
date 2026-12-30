//! Allow on a paired computer's vault access card: this computer signs its
//! own envelope that binds the card's statement, after its own check of the
//! person; that computer's vault takes it; and only once the vault has
//! granted it does Cingulate there record the choice. Core's rules
//! (`vault_card_approval`) decide each step and spend the card's round
//! once, so nothing is sent twice. Only an access card qualifies. Both the
//! grant and the choice go to that computer as changes, over the link to it
//! that was current at the Allow press, and nothing goes once that link is
//! replaced or lost.

use alfonso_core::gate::Press;
use alfonso_core::panes::approval_key as words;
use alfonso_core::vault_card_approval::{
    AllowError, CardOnComputer, ChoiceIntent, SignError, SigningJob, SigningResult, VaultOutcome,
    VaultReceipt, VaultRequest,
};
use std::sync::Arc;

use alfonso_core::wire::conn::{CancelWrite, Write};
use alfonso_core::wire::consent::{Card, served_time::Clock};
use alfonso_core::wire::{Op, call_options};
use subc_client_rs::CallError;

use super::presence_ui::authorize;
use super::{Planned, store};
use crate::shown::Shown;
use crate::source::{Data, Live};
use crate::state::{App, Which};

/// The card's Allow press, through the gate as one operation.
pub(crate) fn allow(
    s: &mut App,
    which: impl Which,
    card_id: &str,
    computer: &str,
    control: &str,
    press: Press,
) {
    let which = s.windows.id_of(which);
    let now = s.app_clock_ms();
    let Some(card) = s.data.approvals.cards.get(card_id).cloned() else {
        return;
    };
    let current = CardOnComputer {
        computer,
        card: &card,
        clock: s.data.approvals.clock_on(Some(computer)),
    };
    let keys = &s.data.approval_keys;
    let prepared = match keys
        .vault_cards
        .prepare(current, &keys.registration, "allow", now)
    {
        Ok(prepared) => prepared,
        Err(error) => {
            alfonso_core::log_line!("approval key: the vault card can't be allowed: {error:?}");
            return;
        }
    };
    if !authorize(s, which, control, &prepared.operation(), press) {
        return;
    }
    // A fresh Allow: the last one's words give way to this one's progress.
    s.data.approval_keys.vault_notes.remove(card_id);
    // The link to the card's computer now, which this press approved: the
    // grant and the choice go over it only, never over a link that replaces
    // it, even one to the same computer.
    let link = Shown::peek(&s.data.computer_bindings)
        .get(computer)
        .map(|binding| binding.number);
    let name = s.data.approval_computer_name(computer);
    let keys = &s.data.approval_keys;
    let Some(signer) = store::Signer::new(
        keys.store.clone(),
        keys.opener.clone(),
        keys.system,
        keys.daemon.clone(),
        alfonso_core::wire::app_confirm::approve_for_computer(&name, &card.title),
        Some((&name, &card.title)),
    ) else {
        return;
    };
    let gate_now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(which).gate;
    match keys
        .vault_cards
        .start_allow(current, &keys.registration, prepared, gate, gate_now, now)
    {
        Ok(job) => keys.planned.push(Planned::VaultSign {
            job,
            signer,
            card: card_id.to_owned(),
            link,
        }),
        Err(error) => alfonso_core::log_line!("approval key: Allow didn't start: {error:?}"),
    }
    keys.changed();
}

impl Data {
    fn current_card(&self, card_id: &str) -> Option<(String, Card, Clock)> {
        let computer = self.approvals.computer_of(card_id)?.to_owned();
        let card = self.approvals.cards.get(card_id)?.clone();
        let clock = self.approvals.clock_on(Some(&computer));
        Some((computer, card, clock))
    }

    fn vault_signed(
        &mut self,
        result: SigningResult,
        card_id: String,
        link: Option<u64>,
        now: i64,
    ) {
        let current = self.current_card(&card_id);
        let current = current
            .as_ref()
            .map(|(computer, card, clock)| CardOnComputer {
                computer,
                card,
                clock: *clock,
            });
        let keys = &mut self.approval_keys;
        match keys
            .vault_cards
            .finish_signing(result, current, &keys.registration, now)
        {
            Ok(request) => keys
                .planned
                .push(Planned::VaultSend(request, card_id, link)),
            // A cancelled check sends nothing and leaves Allow to press
            // again; any other failure is a known non-send.
            Err(AllowError::Sign(SignError::Cancelled)) => {}
            Err(error) => {
                alfonso_core::log_line!("approval key: the vault card wasn't signed: {error:?}");
                keys.vault_notes.insert(card_id, words::UNSENT.into());
            }
        }
        keys.changed();
    }

    fn vault_answered(
        &mut self,
        receipt: VaultReceipt,
        outcome: VaultOutcome,
        card_id: String,
        link: Option<u64>,
        now: i64,
    ) {
        let current = self.current_card(&card_id);
        let current = current
            .as_ref()
            .map(|(computer, card, clock)| CardOnComputer {
                computer,
                card,
                clock: *clock,
            });
        let keys = &mut self.approval_keys;
        if let Some(intent) =
            keys.vault_cards
                .finish_vault(receipt, outcome, current, &keys.registration, now)
        {
            keys.planned.push(Planned::Choice(intent, link));
        }
        keys.changed();
    }
}

/// What the vault's reply says of the grant. A refusal names its code; a
/// reply that couldn't be read, or a lost one, may have granted.
fn outcome(reply: &Result<Vec<u8>, CallError>) -> VaultOutcome {
    match reply {
        Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(bytes) {
            Ok(value) => {
                let value = value.get("result").unwrap_or(&value);
                if value.get("error").is_some() || value.get("code").is_some() {
                    VaultOutcome::Refused
                } else {
                    VaultOutcome::Succeeded
                }
            }
            Err(_) => VaultOutcome::Unknown,
        },
        Err(CallError::Module(_)) => VaultOutcome::Refused,
        Err(_) => VaultOutcome::Unknown,
    }
}

fn params(body: &serde_json::Value) -> serde_json::Value {
    body.get("params").cloned().unwrap_or_default()
}

/// Stand-ins for a window test: the paired vault card's planned signature
/// run on the key store in memory, and its vault request settled as the
/// vault's reply would.
#[cfg(test)]
impl Data {
    pub(crate) fn test_vault_sign(&mut self, now: i64) {
        let keys = &mut self.approval_keys;
        let at = keys
            .planned
            .iter()
            .position(|work| matches!(work, Planned::VaultSign { .. }))
            .expect("a planned vault signature");
        let Planned::VaultSign {
            job,
            signer,
            card,
            link,
        } = keys.planned.remove(at)
        else {
            unreachable!()
        };
        let result = job.run(&signer);
        self.vault_signed(result, card, link, now);
    }

    pub(crate) fn test_vault_reply(&mut self, outcome: VaultOutcome, now: i64) {
        let keys = &mut self.approval_keys;
        let at = keys
            .planned
            .iter()
            .position(|work| matches!(work, Planned::VaultSend(..)))
            .expect("a planned vault request");
        let Planned::VaultSend(request, card, link) = keys.planned.remove(at) else {
            unreachable!()
        };
        let (_, _, receipt) = request.into_parts();
        self.vault_answered(receipt, outcome, card, link, now);
    }
}

impl Live {
    pub(super) fn vault_sign(
        &self,
        job: SigningJob,
        signer: store::Signer,
        card: String,
        link: Option<u64>,
    ) {
        let out = self.out.clone();
        self.runtime.spawn_blocking(move || {
            let result = job.run(&signer);
            out.change_at(move |data, now| data.vault_signed(result, card, link, now));
        });
    }

    /// The write to `computer` over its link at generation `link`, the one
    /// Allow was pressed over; none when that is no longer the computer's
    /// link, and then nothing is sent. The link's replacement, or the
    /// computer's unpairing, stops the write before it is sent
    /// ([`Live::write_to_computer`]).
    fn vault_write(&self, data: &mut Data, computer: &str, link: Option<u64>) -> Option<Write> {
        let cancel = Arc::<CancelWrite>::default();
        self.write_to_computer(data, computer, link?, &cancel)
    }

    /// Sends the signed grant to the card's computer's vault as a change,
    /// never as a read: that computer's link refuses a change that comes as
    /// a read. It goes once; nothing here sends it again.
    pub(super) fn vault_send(
        &self,
        data: &mut Data,
        request: VaultRequest,
        card: String,
        link: Option<u64>,
    ) {
        let (computer, body, receipt) = request.into_parts();
        let out = self.out.clone();
        let Some(write) = self.vault_write(data, &computer, link) else {
            // Nothing was sent, but the round stays spent, as the rules
            // require; the card says it wasn't sent.
            out.change_at(move |data, now| {
                data.approval_keys
                    .vault_notes
                    .insert(card.clone(), words::UNSENT.into());
                data.vault_answered(receipt, VaultOutcome::Refused, card, link, now)
            });
            return;
        };
        self.runtime.spawn(async move {
            let reply = write
                .call(Op::VaultAccessApprove, &params(&body), call_options())
                .await;
            let not_sent = matches!(reply, Err(CallError::NotSent(_)));
            let vault_held = reply
                .as_ref()
                .is_err_and(alfonso_core::wire::call_is_vault_hold);
            // Known not sent: settled as no grant, and said as not sent.
            let outcome = if not_sent {
                VaultOutcome::Refused
            } else {
                outcome(&reply)
            };
            out.change_at(move |data, now| {
                if not_sent {
                    data.approval_keys
                        .vault_notes
                        .insert(card.clone(), words::UNSENT.into());
                } else if vault_held {
                    // The computer held the vault back rather than judging the
                    // answer, so say how a person there lets it through instead
                    // of that the vault didn't accept the answer.
                    let other = data.approval_computer_name(&computer);
                    let app = data.approval_keys.view(&computer).app;
                    data.approval_keys.vault_notes.insert(
                        card.clone(),
                        words::held_back_try_again(&other, app.as_deref()),
                    );
                }
                data.vault_answered(receipt, outcome, card, link, now)
            });
        });
    }

    /// Records the card's choice with Cingulate on the card's computer as a
    /// change, over the link Allow was pressed over, once; a lost answer is
    /// not followed by another.
    pub(super) fn vault_choice(&self, data: &mut Data, intent: ChoiceIntent, link: Option<u64>) {
        let (computer, round, body) = intent.into_parts();
        let Some(write) = self.vault_write(data, &computer, link) else {
            alfonso_core::log_line!("approval key: {computer} can't be reached for round {round}");
            return;
        };
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        let mut params = params(&body);
        data.approval_declarations()
            .add_recovery(write.conn(), &mut params);
        self.runtime.spawn(async move {
            if let Err(error) = write.call(Op::ConsentAnswer, &params, call_options()).await {
                alfonso_core::log_line!(
                    "approval key: the card's choice wasn't recorded on {computer}: {error}"
                );
            }
        });
    }
}
