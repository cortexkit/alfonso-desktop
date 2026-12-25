use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;

use crate::{
    approval_registration::Rules,
    gate::{Gate, Operation, Press},
    vault_card_approval::SignError,
    wire::{
        Op, Request, request,
        setting_status::{Signer, SigningInput},
    },
};

use super::{
    super::CheckedRegistration, Cause, Dispatched, Frozen, Outcome, Prepared,
    RegistrationObservation, RequestId, Review, ReviewId,
};

/// Input on a particular review in its owning window. The caller must pass
/// that window's gate; the gate itself cannot identify the review or its owner.
pub struct PublishPress<Owner> {
    pub owner: Owner,
    pub review: ReviewId,
    pub press: Press,
    pub now: Instant,
}

/// One check authorized by a spent publish press. It owns only the message
/// to sign, not the record or a request that could be sent to the daemon.
#[must_use]
pub struct SigningJob {
    id: RequestId,
    message: Vec<u8>,
    cancelled: Arc<AtomicBool>,
}

impl SigningJob {
    pub fn run(self, signer: &impl Signer) -> SigningResult {
        let input = SigningInput::new(&self.message);
        let signature = if self.cancelled.load(Ordering::Acquire) {
            Err(SignError::Cancelled)
        } else {
            signer.sign(input)
        };
        SigningResult {
            id: self.id,
            signature,
        }
    }

    /// Return a queued check that the caller cancelled without running it.
    pub fn cancel(self) -> SigningResult {
        SigningResult {
            id: self.id,
            signature: Err(SignError::Cancelled),
        }
    }
}

#[must_use]
pub struct SigningResult {
    id: RequestId,
    signature: Result<Vec<u8>, SignError>,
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
}

impl PublishHandoff {
    pub(super) fn new(ticket: DispatchTicket, request: Request) -> Self {
        Self { ticket, request }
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
            message: prepared.plan.signing_message().to_vec(),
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
        let signature = match result.signature {
            Ok(signature) if checked.verify(prepared.plan.signing_message(), &signature) => {
                signature
            }
            failure => {
                self.reject(match failure {
                    Ok(_) => Cause::BadSignature,
                    Err(SignError::Cancelled) => Cause::SignerCancelled,
                    Err(SignError::Failed) => Cause::SignerFailed,
                });
                return None;
            }
        };

        #[derive(Serialize)]
        struct Params<'a> {
            record_b64url: &'a str,
            payload_b64url: &'a str,
            signer: &'a str,
            signature_b64url: String,
        }
        let registration = &prepared.frozen.registration;
        let request = request(
            Op::FleetSettingPublish,
            &Params {
                record_b64url: prepared.plan.record_b64url(),
                payload_b64url: prepared.plan.payload_b64url(),
                signer: &registration.key_fingerprint,
                signature_b64url: URL_SAFE_NO_PAD.encode(signature),
            },
        );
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
        Some(PublishHandoff { ticket, request })
    }
}

pub(super) fn publication_operation(
    id: RequestId,
    revision: u64,
    prepared: &Prepared,
    choice: &str,
) -> Operation {
    let record = prepared.plan.record_key();
    let signer = &prepared.frozen.registration.key_fingerprint;
    Operation {
        kind: Op::FleetSettingPublish.name(),
        target: format!(
            "{}:{revision}:{}:{}:{signer}:{}",
            id.review.0,
            record.id(),
            record.digest(),
            id.sequence
        ),
        choice: choice.into(),
    }
}
