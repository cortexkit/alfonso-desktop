use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use crate::{
    approval_registration::Rules,
    gate::{Gate, Operation, Press},
    vault_card_approval::SignError,
    wire::{
        Op, Request,
        health::ModuleNames,
        setting_status::{SettingTexts, Signatures, Signer},
    },
};

use super::{
    super::CheckedRegistration, Cause, CompanionCall, Dispatched, Frozen, Outcome, Prepared,
    RegistrationObservation, RequestId, Review, ReviewId, SentCompanion,
};

/// Input on a particular review in its owning window. The caller must pass
/// that window's gate; the gate itself cannot identify the review or its owner.
pub struct PublishPress<Owner> {
    pub owner: Owner,
    pub review: ReviewId,
    pub press: Press,
    pub now: Instant,
}

/// One check authorized by a spent publish press. It owns only the messages
/// to sign, not a record or a request that could be sent to the daemon.
#[must_use]
pub struct SigningJob {
    id: RequestId,
    texts: SettingTexts,
    cancelled: Arc<AtomicBool>,
}

impl SigningJob {
    /// Whether to ask, now that the person has pressed, if every computer
    /// reads a signed list. One setting keeps its own form in any case.
    pub fn should_check_readers(&self, names: &ModuleNames) -> bool {
        self.texts.count() > 1 && names.can_check_setting_list_readers()
    }

    pub fn run(self, signer: &impl Signer) -> SigningResult {
        self.run_for(signer, false)
    }

    /// `all_read_lists` is the answer to the read made for this press.
    pub fn run_for(self, signer: &impl Signer, all_read_lists: bool) -> SigningResult {
        let wanted = || !self.cancelled.load(Ordering::Acquire);
        let signatures = if wanted() {
            self.texts.sign(signer, all_read_lists, &wanted)
        } else {
            Err(SignError::Cancelled)
        };
        SigningResult {
            id: self.id,
            signatures,
        }
    }

    /// Return a queued check that the caller cancelled without running it.
    pub fn cancel(self) -> SigningResult {
        SigningResult {
            id: self.id,
            signatures: Err(SignError::Cancelled),
        }
    }
}

#[must_use]
pub struct SigningResult {
    id: RequestId,
    signatures: Result<Signatures, SignError>,
}

pub(super) struct ActiveSigning {
    id: RequestId,
    version: u64,
    cancelled: Arc<AtomicBool>,
}

impl ActiveSigning {
    pub(super) fn signing_key<'a>(
        &self,
        frozen: &Frozen,
        rules: &'a Rules,
        machine_id: Option<&str>,
    ) -> Result<CheckedRegistration<'a>, Cause> {
        match frozen.observation(rules, machine_id)? {
            RegistrationObservation::Eligible(checked) if checked.version() == self.version => {
                Ok(checked)
            }
            _ => Err(Cause::Invalidated),
        }
    }
}

impl Drop for ActiveSigning {
    fn drop(&mut self) {
        // A queued job may outlive its review, including when its window closes.
        self.cancelled.store(true, Ordering::Release);
    }
}

/// Correlation for a request handed to the transport, not for a signing job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DispatchTicket {
    id: RequestId,
    revision: u64,
    machine_id: String,
}

impl DispatchTicket {
    pub(super) fn new(id: RequestId, revision: u64, machine_id: &str) -> Self {
        Self {
            id,
            revision,
            machine_id: machine_id.into(),
        }
    }

    pub fn id(&self) -> RequestId {
        self.id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn machine_id(&self) -> &str {
        &self.machine_id
    }
}

/// The request approved for immediate transport, with its callback identity.
#[must_use]
pub struct PublishHandoff {
    ticket: DispatchTicket,
    request: Request,
    pub(super) companion: Option<CompanionCall>,
}

impl PublishHandoff {
    pub(super) fn new(ticket: DispatchTicket, request: Request) -> Self {
        Self {
            ticket,
            request,
            companion: None,
        }
    }

    /// The second setting's call, for right after this one's.
    pub fn take_companion(&mut self) -> Option<CompanionCall> {
        self.companion.take()
    }

    pub fn into_parts(self) -> (DispatchTicket, Request) {
        (self.ticket, self.request)
    }
}

impl<Owner: Copy + Eq> Review<Owner> {
    pub fn publish(
        &mut self,
        input: PublishPress<Owner>,
        gate: &mut Gate,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<SigningJob> {
        // Even a refused authorization can erase a reservation in this gate.
        if input.owner != self.identity.owner || input.review != self.identity.id {
            return None;
        }
        let Outcome::Ready(prepared) = &self.outcome else {
            return None;
        };
        let checked = match prepared.frozen.observation(rules, machine_id) {
            Ok(RegistrationObservation::Eligible(checked)) => checked,
            Ok(_) => return None,
            Err(cause) => {
                self.reject(cause);
                return None;
            }
        };
        if self.refresh.is_some() {
            return None;
        }

        let id = self.identity.press_id(checked.epoch());
        let operation = publication_operation(id, self.identity.revision, prepared, "publish");
        // Authorize and consume together: no reply or other press can get
        // between this press and the handoff of its one signing job.
        if gate.press(&operation, input.press, input.now).is_err() {
            self.identity.unpressed(id);
            return None;
        }
        let version = checked.version();
        Some(self.begin_signing(id, version))
    }

    /// The part of [`Self::publish`] after its press was used, by it or by a
    /// first Apply that set this computer's approvals up. The review is ready.
    pub(super) fn begin_signing(&mut self, id: RequestId, version: u64) -> SigningJob {
        let Outcome::Ready(prepared) =
            std::mem::replace(&mut self.outcome, Outcome::Rejected(Cause::Invalidated))
        else {
            unreachable!("only a ready review can start signing");
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let job = SigningJob {
            id,
            texts: SettingTexts::new(
                prepared.plans(),
                &prepared.frozen.registration.key_fingerprint,
            ),
            cancelled: Arc::clone(&cancelled),
        };
        self.outcome = Outcome::Signing {
            prepared,
            active: ActiveSigning {
                id,
                version,
                cancelled,
            },
        };
        job
    }

    /// The window switched to scripted input. Spending the press already
    /// removed its reservation, so clearing the gate alone cannot stop the
    /// check. After a handoff, keep any outstanding retry read for proof only.
    pub fn look_only(&mut self) {
        if matches!(self.outcome, Outcome::Ready(_) | Outcome::Signing { .. }) {
            self.invalidate();
        } else {
            self.cancel_retry_press();
        }
    }

    /// Accept only the current check, on the same connection and registration.
    /// The caller takes the request to the transport without another gate spend.
    pub fn signing_finished(
        &mut self,
        result: SigningResult,
        rules: &Rules,
        machine_id: Option<&str>,
    ) -> Option<PublishHandoff> {
        let Outcome::Signing { prepared, active } = &self.outcome else {
            return None;
        };
        if active.id != result.id {
            return None;
        }
        if self.refresh.is_some() {
            self.invalidate();
            return None;
        }
        let checked = match active.signing_key(&prepared.frozen, rules, machine_id) {
            Ok(checked) => checked,
            Err(cause) => {
                self.reject(cause);
                return None;
            }
        };
        let registration = &prepared.frozen.registration;
        let requests = result.signatures.map(|signatures| {
            signatures.publications(
                &prepared.plans(),
                &registration.key_fingerprint,
                |text, signature| checked.verify(text, signature),
            )
        });
        let mut requests = match requests {
            Ok(Some(requests)) => requests.into_iter(),
            failure => {
                self.reject(match failure {
                    Ok(_) => Cause::BadSignature,
                    Err(SignError::Cancelled) => Cause::SignerCancelled,
                    Err(SignError::Failed) => Cause::SignerFailed,
                });
                return None;
            }
        };
        let request = requests.next()?;
        let companion = prepared
            .also
            .as_ref()
            .zip(requests.next())
            .map(|((plan, _), request)| {
                Box::new(SentCompanion::new(plan.record_key().id(), request))
            });
        let ticket = DispatchTicket::new(
            RequestId {
                sequence: 1,
                ..active.id
            },
            self.identity.revision,
            &registration.machine_id,
        );
        let Outcome::Signing { prepared, .. } =
            std::mem::replace(&mut self.outcome, Outcome::Rejected(Cause::Invalidated))
        else {
            unreachable!("only a current signing job can hand off a request");
        };
        self.outcome = Outcome::Dispatched(Box::new(Dispatched::new(
            prepared,
            &ticket,
            request.clone(),
        )));
        self.companion = companion;
        Some(self.accompanied(PublishHandoff::new(ticket, request)))
    }
}

pub(super) fn publication_operation(
    id: RequestId,
    revision: u64,
    prepared: &Prepared,
    choice: &str,
) -> Operation {
    let records: Vec<_> = prepared
        .plans()
        .into_iter()
        .map(|plan| {
            let record = plan.record_key();
            format!("{}:{}", record.id(), record.digest())
        })
        .collect();
    let signer = &prepared.frozen.registration.key_fingerprint;
    Operation {
        kind: Op::FleetSettingPublish.name(),
        target: format!(
            "{}:{revision}:{}:{signer}:{}",
            id.review.0,
            records.join(","),
            id.sequence
        ),
        choice: choice.into(),
    }
}
