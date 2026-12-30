use std::{io, sync::Arc};

use hpke::rand_core::{OsRng, RngCore};

use super::{Operation, TRY_AGAIN, refusal, wire};
use wire::{Avatar, AvatarChanged, Failure, Request};

pub const CHANGE_AVATAR: &str = "Change its avatar";
pub const USE_AVATAR: &str = "Use this avatar";
pub const TYPE: &str = "Type";
pub const RANDOMIZE: &str = "Randomize";
pub const RANDOMIZE_NOTE: &str = "Makes another avatar of this type.";
pub const EARLIER: &str = "Earlier";
pub const GENOME_BYTES: usize = 16_384;
const HISTORY: usize = 5;

#[derive(Clone, Copy)]
pub struct AvatarKind {
    pub wire: &'static str,
    pub current_version: u32,
    pub label: &'static str,
}

pub fn avatar_os_bytes(bytes: &mut [u8]) -> io::Result<()> {
    OsRng
        .try_fill_bytes(bytes)
        .map_err(|error| io::Error::other(error.to_string()))
}

fn random_genome(fill: impl FnOnce(&mut [u8]) -> io::Result<()>) -> io::Result<Arc<[u8]>> {
    let mut bytes = vec![0; GENOME_BYTES];
    fill(&mut bytes)?;
    Ok(bytes.into())
}

pub struct AvatarPicker {
    kinds: &'static [AvatarKind],
    present: Avatar,
    candidate: Avatar,
    fallback: Option<Arc<[u8]>>,
    earlier: Vec<Avatar>,
    attempt: Option<Request>,
    sending: bool,
    /// The request on its way repeats one that may have arrived.
    uncertain: bool,
    failure: Option<Failure>,
}

impl AvatarPicker {
    /// Whether another picture is picked that isn't on its way.
    pub fn changed(&self) -> bool {
        !self.sending && self.candidate != self.present
    }
}

impl AvatarPicker {
    pub fn new(
        present: Avatar,
        kinds: &'static [AvatarKind],
        fill: impl FnOnce(&mut [u8]) -> io::Result<()>,
    ) -> io::Result<Self> {
        // Every offered type can share one replacement genome when the
        // stored avatar comes from a type with a different layout.
        let fallback = (present.genome.len() != GENOME_BYTES)
            .then(|| random_genome(fill))
            .transpose()?;
        Ok(Self {
            candidate: present.clone(),
            kinds,
            present,
            fallback,
            earlier: Vec::new(),
            attempt: None,
            sending: false,
            uncertain: false,
            failure: None,
        })
    }

    pub fn candidate(&self) -> &Avatar {
        &self.candidate
    }

    pub fn present(&self) -> &Avatar {
        &self.present
    }

    pub fn observed(&mut self, present: Avatar) {
        if self.fallback.is_none() && present.genome.len() != GENOME_BYTES {
            // A newer read can restore an older avatar type. The modern
            // tiles still need a modern genome if the person picks one.
            self.fallback = Some(Arc::clone(&self.present.genome));
        }
        if self.candidate == self.present {
            self.candidate = present.clone();
        }
        self.present = present;
        if self.candidate == self.present {
            self.attempt = None;
            self.failure = None;
        }
    }

    /// The tiles and their labels must follow the same order as the arrow keys.
    pub fn kinds(&self) -> &[AvatarKind] {
        self.kinds
    }

    pub fn earlier(&self) -> &[Avatar] {
        &self.earlier
    }

    pub fn picked(&self) -> Option<usize> {
        if self.candidate.genome.len() != GENOME_BYTES {
            return None;
        }
        self.kinds
            .iter()
            .position(|kind| kind.wire == self.candidate.wire)
    }

    pub fn tile(&self, at: usize) -> Option<Avatar> {
        let kind = self.kinds.get(at)?;
        if self.picked() == Some(at) {
            return Some(self.candidate.clone());
        }
        let genome = if self.candidate.genome.len() == GENOME_BYTES {
            Arc::clone(&self.candidate.genome)
        } else {
            Arc::clone(self.fallback.as_ref()?)
        };
        if kind.wire == self.present.wire && genome == self.present.genome {
            return Some(self.present.clone());
        }
        Some(Avatar {
            wire: kind.wire.into(),
            version: kind.current_version,
            genome,
        })
    }

    pub fn step(&self, by: isize) -> Option<usize> {
        let last = self.kinds.len().checked_sub(1)?;
        Some(self.picked().map_or_else(
            || if by < 0 { last } else { 0 },
            |at| at.saturating_add_signed(by).min(last),
        ))
    }

    pub fn pick(&mut self, at: usize) -> bool {
        if self.sending || self.picked() == Some(at) {
            return false;
        }
        let Some(next) = self.tile(at) else {
            return false;
        };
        self.replace(next);
        true
    }

    pub fn randomize(
        &mut self,
        fill: impl FnOnce(&mut [u8]) -> io::Result<()>,
    ) -> io::Result<bool> {
        let Some(at) = self.picked().filter(|_| !self.sending) else {
            return Ok(false);
        };
        let genome = random_genome(fill)?;
        if genome == self.candidate.genome {
            return Ok(false);
        }
        let kind = self.kinds[at];
        self.replace_individual(Avatar {
            wire: kind.wire.into(),
            version: kind.current_version,
            genome,
        });
        Ok(true)
    }

    pub fn recall(&mut self, at: usize) -> bool {
        if self.sending || at >= self.earlier.len() {
            return false;
        }
        let next = self.earlier.remove(at);
        self.replace_individual(next);
        true
    }

    fn replace_individual(&mut self, next: Avatar) {
        self.earlier.retain(|earlier| earlier.genome != next.genome);
        self.earlier.insert(0, self.candidate.clone());
        self.earlier.truncate(HISTORY);
        self.replace(next);
    }

    fn replace(&mut self, next: Avatar) {
        self.candidate = next;
        // Even if the person later returns to this candidate, editing it
        // ended the attempt whose answer didn't arrive.
        self.attempt = None;
        self.failure = None;
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn enabled(&self) -> bool {
        !self.sending && self.picked().is_some() && self.candidate != self.present
    }

    pub fn request(
        &self,
        agent: &str,
        key: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        if !self.enabled() {
            return None;
        }
        let candidate = &self.candidate;
        let request = match (&self.failure, &self.attempt) {
            (Some(failure), Some(was)) if failure.retries() => was.clone(),
            _ => wire::set_avatar(
                agent,
                &candidate.wire,
                candidate.version,
                &candidate.genome,
                &key(),
            ),
        };
        Some((request.operation(), request))
    }

    pub fn start(&mut self, request: Request) {
        self.uncertain =
            self.failure == Some(Failure::Unanswered) && self.attempt.as_ref() == Some(&request);
        self.attempt = Some(request);
        self.sending = true;
        self.failure = None;
    }

    pub fn finish(
        &mut self,
        request: &Request,
        result: Result<AvatarChanged, Failure>,
    ) -> Option<Avatar> {
        if !self.sending || self.attempt.as_ref() != Some(request) {
            return None;
        }
        self.sending = false;
        match result {
            Ok(reply) => Some(reply.avatar),
            Err(error) => {
                self.failure = Some(error.after(self.uncertain));
                None
            }
        }
    }

    pub fn button(&self) -> &'static str {
        if self.sending {
            "Changing…"
        } else if self.failure.as_ref().is_some_and(Failure::retries) {
            TRY_AGAIN
        } else {
            USE_AVATAR
        }
    }

    pub fn note(&self) -> Option<&'static str> {
        self.failure.as_ref().map(avatar_refusal)
    }

    pub fn note_with_prompt(
        &self,
        prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
    ) -> Option<std::borrow::Cow<'static, str>> {
        if let Some(code) = self.failure.as_ref().and_then(Failure::presence_code)
            && let Some(words) = crate::wire::projects::presence_refusal(code, prompt)
        {
            return Some(words);
        }
        self.note().map(Into::into)
    }

    /// Whether the last avatar change was refused because this computer
    /// couldn't ask the person (`CannotAsk` from `operator_presence_unavailable`).
    pub fn cannot_ask(&self) -> bool {
        self.failure.as_ref().is_some_and(Failure::cannot_ask)
    }

    /// Drops that cannot-ask refusal once the service can ask again.
    pub fn clear_cannot_ask(&mut self) -> bool {
        if !self.cannot_ask() {
            return false;
        }
        self.failure = None;
        true
    }
}

fn avatar_refusal(failed: &Failure) -> &'static str {
    match failed {
        Failure::Refused(code) if code == "invalid_request" => "This avatar wasn't accepted.",
        Failure::Refused(code) if code == "direct_identity_write_not_admitted" => {
            concat!(
                crate::module_name!(ENTORHINAL),
                " on this computer can't change an avatar from the app yet."
            )
        }
        _ => refusal(failed, false),
    }
}

#[cfg(test)]
mod tests;
