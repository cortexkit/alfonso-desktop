//! When a press alone may give a permission, without "Verify it's you", and
//! how that is set up.
//!
//! Beside this desktop's approval key, which asks the person at every
//! signature, the Credential Vault on this computer can keep a second one. It
//! signs one everyday permission after a press and asks nobody, and every
//! service that takes a permission knows that it may give everyday ones only.
//! It counts on a computer once Connected Devices there has it registered.
//! That takes a statement about it, signed by the approval key: the person's
//! one yes to it ([`Offer`]). The two keys end together.
//!
//! This app holds no part of the second key. What it keeps, also on disk, is
//! the [`Registration`], which is public and the same on every computer.
//!
//! The rules here decide what to read, when to register it on which computer,
//! and whether a press is enough. They make no call themselves.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;
use subc_client_rs::CallError;

use crate::approval_registration::{ApprovalKey, Fingerprint};
use crate::permission_sign::offered;
use crate::wire::paired_approval::local::LocalPlan;
use crate::wire::paired_approval::registration::ApprovalPublicKey;
use crate::wire::paired_approval::tap_key::{
    self, Held, NoAnswer, Parts, Refusal, Registered, read_held,
};
use crate::wire::paired_approval::vault_kept::low_s;
use crate::wire::paired_approval::{Plan, canonical};

#[cfg(test)]
pub(crate) mod tests;

/// The file in the app's folder that keeps the [`Registration`].
pub const FILE: &str = "everyday-key.json";

/// How long a set-up that came to nothing isn't offered again, so that a
/// person who always says no isn't asked at every card.
const NOT_AGAIN_MS: i64 = 60 * 60 * 1000;

/// How long to wait before each further try of a call that couldn't be
/// answered, the last one again and again.
const PAUSES: [Duration; 5] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
    Duration::from_secs(600),
];

/// The statement that names the second key and the approval key it belongs to.
/// It exists only for exactly the text that Connected Devices takes, so the
/// approval key is never asked to sign anything else that a service handed
/// over.
#[derive(Clone, PartialEq, Eq)]
pub struct Statement {
    text: Vec<u8>,
    first: Fingerprint,
    second: ApprovalKey,
    /// The second key's own signature, as the vault gave it.
    own: Vec<u8>,
}

impl Statement {
    /// What the vault says in `held`, checked for the approval key `first`.
    fn of(held: &Held, first: &ApprovalKey) -> Option<Self> {
        let (text, own) = held.statement.as_ref()?;
        let second = ApprovalKey::from_public(ApprovalPublicKey::P256(&held.public)).ok()?;
        let one = Self {
            text: text.clone(),
            first: first.fingerprint(),
            second,
            own: own.clone(),
        };
        one.holds().then_some(one)
    }

    fn holds(&self) -> bool {
        self.second.fingerprint() != self.first
            && self.expected().as_deref() == Some(self.text.as_slice())
            && low_s(&self.own).is_some_and(|own| self.second.verify(&self.text, &own))
    }

    fn expected(&self) -> Option<Vec<u8>> {
        let text = canonical::encode(&json!({
            "approval_key_fingerprint": hex::encode(self.first),
            "tap_public_key_b64url": URL_SAFE_NO_PAD.encode(self.second.public()),
            "v": "ck-tap-key/v1",
        }));
        text.ok().map(String::into_bytes)
    }

    /// The bytes that the approval key signs.
    pub fn text(&self) -> &[u8] {
        &self.text
    }

    fn fingerprint(&self) -> String {
        hex::encode(self.second.fingerprint())
    }
}

/// The statement with the approval key's signature: what registers the second
/// key on any of the person's computers. All of it is public.
#[derive(Clone, PartialEq, Eq)]
pub struct Registration {
    statement: Statement,
    signature: Vec<u8>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    statement: String,
    signature: String,
    tap_key_signature: String,
}

#[derive(serde::Deserialize)]
struct Text {
    approval_key_fingerprint: String,
    tap_public_key_b64url: String,
}

impl Registration {
    /// `statement` with the `signature` that `first` made over it.
    pub(crate) fn signed(
        statement: Statement,
        first: &ApprovalKey,
        signature: Vec<u8>,
    ) -> Option<Self> {
        let one = Self {
            statement,
            signature,
        };
        one.is_by(first).then_some(one)
    }

    fn is_by(&self, first: &ApprovalKey) -> bool {
        self.statement.first == first.fingerprint()
            && first.verify(&self.statement.text, &self.signature)
    }

    fn parts(&self) -> Parts<'_> {
        Parts {
            statement: &self.statement.text,
            signature: &self.signature,
            tap_key_signature: &self.statement.own,
        }
    }

    /// Reads what `dir` keeps. One that isn't whole is none: the next everyday
    /// permission sets it up again.
    pub fn load(dir: &Path) -> io::Result<Option<Self>> {
        let bytes = match std::fs::read(dir.join(FILE)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            read => read?,
        };
        Ok(Self::restored(&bytes))
    }

    fn restored(bytes: &[u8]) -> Option<Self> {
        let saved: Saved = serde_json::from_slice(bytes).ok()?;
        let [text, signature, own] = [saved.statement, saved.signature, saved.tap_key_signature]
            .map(|text| URL_SAFE_NO_PAD.decode(text).ok());
        let text = text?;
        let named: Text = serde_json::from_slice(&text).ok()?;
        let first = hex::decode(named.approval_key_fingerprint).ok()?;
        let public = URL_SAFE_NO_PAD.decode(named.tap_public_key_b64url).ok()?;
        let public: [u8; 65] = public.try_into().ok()?;
        let statement = Statement {
            text,
            first: first.try_into().ok()?,
            second: ApprovalKey::from_public(ApprovalPublicKey::P256(&public)).ok()?,
            own: own?,
        };
        statement.holds().then_some(Self {
            statement,
            signature: signature?,
        })
    }

    /// Keeps `held` in `dir`, or takes away what is there.
    pub fn save(held: Option<&Self>, dir: &Path) -> io::Result<()> {
        let Some(held) = held else {
            return match std::fs::remove_file(dir.join(FILE)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        };
        let parts = held.parts();
        let saved = Saved {
            statement: URL_SAFE_NO_PAD.encode(parts.statement),
            signature: URL_SAFE_NO_PAD.encode(parts.signature),
            tap_key_signature: URL_SAFE_NO_PAD.encode(parts.tap_key_signature),
        };
        crate::snapshot::write(dir, FILE, |out| Ok(serde_json::to_writer(out, &saved)?))
    }
}

/// That the check of the next everyday permission also covers the statement
/// about the second key, for exactly this approval key.
#[derive(Clone, PartialEq, Eq)]
pub struct Offer {
    first: ApprovalKey,
}

impl Offer {
    pub(crate) fn is_for(&self, key: &ApprovalKey) -> bool {
        self.first == *key
    }

    /// Has the vault make the second key, or take the one it has. It asks the
    /// person nothing.
    pub fn call(&self) -> LocalPlan {
        tap_key::create()
    }

    /// The statement in the vault's answer to [`Self::call`]; none for an
    /// answer that gives none, or gives another text than it may be.
    pub fn statement(&self, reply: Result<&[u8], &CallError>) -> Option<Statement> {
        let held = match read_held(reply) {
            Ok(held) => held?,
            Err(why) => {
                log_line!("second key: the vault made none: {why:?}");
                return None;
            }
        };
        let statement = Statement::of(&held, &self.first);
        if statement.is_none() {
            log_line!("second key: the vault's statement isn't for this approval key");
        }
        statement
    }

    /// [`Self::registration`], for tests of the app, which have no press.
    #[cfg(any(test, feature = "test-support"))]
    pub fn registration_for_tests(&self, statement: Statement, signature: Vec<u8>) -> Registration {
        self.registration(statement, signature)
            .expect("a signature by the approval key")
    }

    pub(crate) fn registration(
        &self,
        statement: Statement,
        signature: Vec<u8>,
    ) -> Option<Registration> {
        let registration = Registration::signed(statement, &self.first, signature);
        if registration.is_none() {
            log_line!("second key: the signature over its statement doesn't verify");
        }
        registration
    }
}

/// The statement still to be signed after its permission was sent, where the
/// system asks the person at every signature. It comes only from the press
/// that gave that permission ([`crate::permission_sign::answer::Attempt`]).
///
/// It is signed once:
/// ```compile_fail,E0382
/// use alfonso_wire::second_key::{Signer, StatementJob};
/// fn twice(job: StatementJob, signer: &impl Signer) {
///     let _ = job.run(signer);
///     let _ = job.run(signer);
/// }
/// ```
pub struct StatementJob {
    offer: Offer,
    statement: Statement,
}

/// See [`StatementJob`]. Nothing else can make one.
pub struct SigningInput<'a> {
    job: &'a StatementJob,
}

impl SigningInput<'_> {
    pub fn text(&self) -> &[u8] {
        self.job.statement.text()
    }

    /// The approval key that has to sign it.
    pub fn public(&self) -> &[u8] {
        self.job.offer.first.public()
    }
}

/// Asks the person through this computer's own check, then signs.
pub trait Signer {
    fn sign(&self, input: SigningInput<'_>) -> Option<Vec<u8>>;
}

impl StatementJob {
    pub(crate) fn new(offer: Offer, statement: Statement) -> Self {
        Self { offer, statement }
    }

    /// The registration; none for a "no", or when it couldn't be signed.
    pub fn run(self, signer: &impl Signer) -> Option<Registration> {
        let signature = signer.sign(SigningInput { job: &self })?;
        let Self { offer, statement } = self;
        offer.registration(statement, signature)
    }
}

/// The second key as one computer has it registered now, which this
/// computer's vault holds. Two are equal only over the same connection.
#[derive(Clone, PartialEq, Eq)]
pub struct TapKey {
    key: ApprovalKey,
    place: Place,
    link: u64,
    pairing: Option<String>,
}

impl TapKey {
    pub(crate) fn key(&self) -> &ApprovalKey {
        &self.key
    }
}

/// A computer that a registration is for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Here,
    /// The paired computer with this fingerprint.
    There(String),
}

/// What the app knows of this computer now.
#[derive(Clone, Copy)]
pub struct Now<'a> {
    /// The epoch of this computer's own connection.
    pub epoch: Option<u64>,
    /// This desktop's approval key, while Connected Devices here has it
    /// registered.
    pub first: Option<&'a ApprovalKey>,
    /// A read said that none is registered here.
    pub off: bool,
}

/// A paired computer that lists the registration of a second key, and has
/// this desktop's approval key registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    pub computer: String,
    /// The number of the link to it.
    pub link: u64,
    pub pairing_id: String,
}

/// One call that is due.
pub enum Call {
    /// Asks the vault here which second key it keeps, over the connection at
    /// this epoch.
    Vault(u64, LocalPlan),
    Here(u64, Kind, LocalPlan),
    There(String, u64, Kind, Plan),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Write,
}

/// What came of an answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Landed {
    /// The registration that is kept isn't the same any more.
    pub kept_changed: bool,
    /// How long until something is due again.
    pub again: Option<Duration>,
}

/// What the vault here said over one connection.
#[derive(Clone, PartialEq, Eq)]
enum Vault {
    Unread,
    Reading,
    /// It keeps no second key, or no statement for this approval key.
    None,
    Held(Statement),
    /// It has no such call.
    NotServed,
}

/// One computer's registration of the second key, over one link.
struct Target {
    link: u64,
    pairing: Option<String>,
    step: Step,
    /// A registration went out over this link that may have arrived. It goes
    /// at most once.
    wrote: bool,
    pause: Pause,
}

#[derive(Clone, PartialEq, Eq)]
enum Step {
    Unread,
    Out(Kind),
    Read(Option<String>),
    /// It isn't taken there.
    NotServed,
}

#[derive(Clone, Copy, Default)]
struct Pause {
    failures: usize,
    until_ms: i64,
}

impl Pause {
    fn failed(&mut self, now_ms: i64) -> Duration {
        let pause = PAUSES[self.failures.min(PAUSES.len() - 1)];
        self.failures += 1;
        self.until_ms = now_ms + pause.as_millis() as i64;
        pause
    }

    fn over(&self, now_ms: i64) -> bool {
        now_ms >= self.until_ms
    }
}

impl Target {
    fn new(link: u64, pairing: Option<String>) -> Self {
        Self {
            link,
            pairing,
            step: Step::Unread,
            wrote: false,
            pause: Pause::default(),
        }
    }

    fn has(&self, fingerprint: &str) -> bool {
        matches!(&self.step, Step::Read(Some(own)) if own == fingerprint)
    }

    /// What is due here: a read first, and the registration only once that
    /// said that `kept` isn't there.
    fn due(&mut self, kept: Option<&Registration>, now_ms: i64) -> Option<Kind> {
        if !self.pause.over(now_ms) {
            return None;
        }
        let kind = match &self.step {
            Step::Unread => Kind::Read,
            Step::Read(own)
                if !self.wrote
                    && kept.is_some_and(|kept| {
                        own.as_deref() != Some(kept.statement.fingerprint().as_str())
                    }) =>
            {
                Kind::Write
            }
            Step::Read(_) | Step::Out(_) | Step::NotServed => return None,
        };
        self.wrote |= kind == Kind::Write;
        self.step = Step::Out(kind);
        Some(kind)
    }

    /// Takes the answer to the call `kind`. Says how long until the next try,
    /// and whether the registration itself was refused.
    fn answered(
        &mut self,
        kind: Kind,
        answer: Result<Registered, Refusal>,
        now_ms: i64,
    ) -> (Option<Duration>, bool) {
        if self.step != Step::Out(kind) {
            return (None, false);
        }
        let mut again = None;
        let mut refused = false;
        self.step = match answer {
            // The pairing it speaks for is another one than the link was for.
            Ok(said) if said.pairing_id != self.pairing => Step::NotServed,
            Ok(said) => {
                self.pause = Pause::default();
                Step::Read(said.fingerprint)
            }
            Err(Refusal::NotServed) => Step::NotServed,
            Err(Refusal::ApprovalKey) => Step::Read(None),
            Err(Refusal::Registration) => {
                refused = kind == Kind::Write;
                Step::Read(None)
            }
            Err(why) => {
                // One that certainly changed nothing may go again.
                if why == Refusal::Later && kind == Kind::Write {
                    self.wrote = false;
                }
                again = Some(self.pause.failed(now_ms));
                Step::Unread
            }
        };
        (again, refused)
    }
}

/// Everything that is known of the second key.
#[derive(Default)]
pub struct Rules {
    kept: Option<Registration>,
    /// What this computer's list of services said, over the connection at
    /// this epoch.
    served: Option<(u64, Served)>,
    first: Option<ApprovalKey>,
    /// [`Self::first`] is registered here now, as far as a read has said.
    stands: bool,
    epoch: Option<u64>,
    vault: VaultSeen,
    here: Option<Target>,
    there: BTreeMap<String, Target>,
    /// When a press last tried to set it up, and for which approval key: a
    /// new one starts afresh.
    tried: Option<(ApprovalKey, i64)>,
}

struct VaultSeen {
    said: Vault,
    pause: Pause,
}

impl Default for VaultSeen {
    fn default() -> Self {
        Self {
            said: Vault::Unread,
            pause: Pause::default(),
        }
    }
}

/// Whether the services on this computer know a second key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Served {
    /// The Credential Vault keeps one.
    pub vault: bool,
    /// Connected Devices registers one.
    pub devices: bool,
}

impl Rules {
    /// Starts from what was kept on disk.
    pub fn restore(&mut self, kept: Option<Registration>) {
        self.kept = kept;
    }

    pub fn kept(&self) -> Option<&Registration> {
        self.kept.as_ref()
    }

    /// Takes what this computer's services list over the connection at
    /// `epoch`. Whether anything changed.
    pub fn observe_served(&mut self, epoch: u64, served: Served) -> bool {
        if self.served == Some((epoch, served)) {
            return false;
        }
        if self.served.is_none_or(|(_, before)| before != served) {
            // After an update the services may answer what they didn't before.
            self.vault = VaultSeen::default();
            self.here = None;
        }
        self.served = Some((epoch, served));
        true
    }

    /// Follows this computer's connection and its approval key. Says whether
    /// what is kept ended: it ends with the approval key it was signed by.
    pub fn observe_here(&mut self, now: Now<'_>) -> bool {
        if self.epoch != now.epoch {
            self.epoch = now.epoch;
            self.vault = VaultSeen::default();
            self.here = None;
            // A list of services from another connection says nothing here.
            self.served = self.served.filter(|(at, _)| Some(*at) == now.epoch);
        }
        self.stands = now.first.is_some();
        if let Some(first) = now.first
            && self.first.as_ref() != Some(first)
        {
            if self.first.is_some() {
                self.vault = VaultSeen::default();
                self.here = None;
            }
            self.first = Some(first.clone());
        }
        let ended = now.off
            || now
                .first
                .is_some_and(|first| self.kept.as_ref().is_some_and(|kept| !kept.is_by(first)));
        if now.off {
            self.first = None;
        }
        ended && self.forget()
    }

    /// Follows the paired computers that take a second key now.
    pub fn observe_paired(&mut self, computers: Vec<Paired>) {
        let known = |computer: &str| computers.iter().any(|one| one.computer == computer);
        self.there.retain(|computer, _| known(computer));
        for one in computers {
            let same = self.there.get(&one.computer).is_some_and(|held| {
                held.link == one.link && held.pairing.as_ref() == Some(&one.pairing_id)
            });
            if !same {
                let target = Target::new(one.link, Some(one.pairing_id));
                self.there.insert(one.computer, target);
            }
        }
    }

    /// Forgets the registration, and what was said of the key it is for.
    /// Whether there was one.
    pub fn forget(&mut self) -> bool {
        self.vault = VaultSeen::default();
        self.here = None;
        self.there.clear();
        self.kept.take().is_some()
    }

    /// The calls that are due at `now_ms`, each marked as out.
    pub fn due(&mut self, now_ms: i64) -> Vec<Call> {
        let mut calls = Vec::new();
        let Some((epoch, first)) = self.epoch.zip(self.first.clone()) else {
            return calls;
        };
        if !offered() || !self.stands || self.served_at(epoch) != Some(BOTH) {
            return calls;
        }
        if self.vault.said == Vault::Unread && self.vault.pause.over(now_ms) {
            self.vault.said = Vault::Reading;
            calls.push(Call::Vault(epoch, tap_key::status()));
        }
        // Only what the vault still holds the key of is brought anywhere.
        let kept = self
            .kept
            .as_ref()
            .filter(|kept| kept.is_by(&first) && self.vault_has(kept));
        let here = self.here.get_or_insert_with(|| Target::new(epoch, None));
        if let Some(kind) = here.due(kept, now_ms) {
            let plan = match (kind, kept) {
                (Kind::Write, Some(kept)) => tap_key::register_here(kept.parts()),
                _ => tap_key::status_here(),
            };
            calls.push(Call::Here(epoch, kind, plan));
        }
        for (computer, target) in &mut self.there {
            if let Some(kind) = target.due(kept, now_ms) {
                let plan = match (kind, kept) {
                    (Kind::Write, Some(kept)) => tap_key::register_there(computer, kept.parts()),
                    _ => tap_key::status_there(computer),
                };
                calls.push(Call::There(computer.clone(), target.link, kind, plan));
            }
        }
        calls
    }

    fn served_at(&self, epoch: u64) -> Option<Served> {
        let (at, served) = self.served?;
        (at == epoch).then_some(served)
    }

    fn vault_has(&self, kept: &Registration) -> bool {
        matches!(&self.vault.said, Vault::Held(own) if *own == kept.statement)
    }

    /// The vault's answer over the connection at `epoch`.
    pub fn vault_answered(
        &mut self,
        epoch: u64,
        reply: Result<&[u8], &CallError>,
        now_ms: i64,
    ) -> Landed {
        let mut landed = Landed::default();
        if self.epoch != Some(epoch) || self.vault.said != Vault::Reading {
            return landed;
        }
        let held = read_held(reply);
        self.vault.said = match (held, &self.first) {
            (Ok(Some(held)), Some(first)) => {
                Statement::of(&held, first).map_or(Vault::None, Vault::Held)
            }
            (Ok(_), _) => Vault::None,
            (Err(NoAnswer::NotServed), _) => Vault::NotServed,
            (Err(NoAnswer::Later), _) => {
                landed.again = Some(self.vault.pause.failed(now_ms));
                Vault::Unread
            }
        };
        // The key it was for is gone, so it registers nothing any more.
        let gone = match &self.vault.said {
            Vault::None => true,
            Vault::Held(own) => self
                .kept
                .as_ref()
                .is_some_and(|kept| kept.statement != *own),
            Vault::Unread | Vault::Reading | Vault::NotServed => false,
        };
        if gone {
            landed.kept_changed = self.kept.take().is_some();
        }
        landed
    }

    /// What Connected Devices on `place` answered to the call `kind`, over
    /// the link `link`.
    pub fn answered(
        &mut self,
        place: &Place,
        link: u64,
        kind: Kind,
        reply: Result<&[u8], &CallError>,
        now_ms: i64,
    ) -> Landed {
        let answer = match place {
            Place::Here => tap_key::read_here(reply),
            Place::There(_) => tap_key::read_there(reply),
        };
        if let Err(why) = &answer {
            log_line!("second key: {kind:?} on {place:?} came to nothing: {why:?}");
        }
        let target = match place {
            Place::Here => self.here.as_mut(),
            Place::There(computer) => self.there.get_mut(computer),
        };
        let Some(target) = target.filter(|target| target.link == link) else {
            return Landed::default();
        };
        let (again, refused) = target.answered(kind, answer, now_ms);
        Landed {
            // What one computer calls wrong is wrong on every one.
            kept_changed: refused && self.kept.take().is_some(),
            again,
        }
    }

    /// The person's yes: what a press on an everyday permission had signed
    /// beside it.
    pub fn hold(&mut self, registration: Registration) -> bool {
        if !self
            .first
            .as_ref()
            .is_some_and(|first| registration.is_by(first))
        {
            return false;
        }
        self.vault.said = Vault::Held(registration.statement.clone());
        for target in self.here.iter_mut().chain(self.there.values_mut()) {
            target.wrote = false;
        }
        self.kept = Some(registration);
        true
    }

    /// A press set out to set it up at `now_ms`.
    pub fn tried(&mut self, now_ms: i64) {
        self.tried = self.first.clone().map(|first| (first, now_ms));
    }

    /// The vault or Approvals didn't take a press after all, so what was said
    /// of the key, here and on every paired computer, is read again before the
    /// next one counts on it.
    pub fn check_again(&mut self) {
        self.vault = VaultSeen::default();
        self.here = None;
        for target in self.there.values_mut() {
            *target = Target::new(target.link, target.pairing.take());
        }
    }

    /// The second key, when a press alone may give a permission that the
    /// computer `place` takes: the vault here lists it and holds it for the
    /// approval key `first`, and Connected Devices there names it.
    pub fn ready(&self, first: &ApprovalKey, place: &Place, link: u64) -> Option<TapKey> {
        let epoch = self.epoch?;
        if !offered()
            || !self.stands
            || self.first.as_ref() != Some(first)
            || !self.served_at(epoch)?.vault
        {
            return None;
        }
        let Vault::Held(statement) = &self.vault.said else {
            return None;
        };
        let target = match place {
            Place::Here => self.here.as_ref()?,
            Place::There(computer) => self.there.get(computer)?,
        };
        (target.link == link && target.has(&statement.fingerprint())).then(|| TapKey {
            key: statement.second.clone(),
            place: place.clone(),
            link,
            pairing: target.pairing.clone(),
        })
    }

    /// Whether the check of a permission signed at `now_ms` by `first` may
    /// also cover the second key: this computer can keep and register one,
    /// nothing says yet that this approval key signed for it, and the last
    /// try is long enough ago.
    pub fn offer(&self, first: &ApprovalKey, now_ms: i64) -> Option<Offer> {
        let epoch = self.epoch?;
        let known = match &self.vault.said {
            Vault::None => true,
            Vault::Held(own) => !self
                .kept
                .as_ref()
                .is_some_and(|kept| kept.statement == *own),
            Vault::Unread | Vault::Reading | Vault::NotServed => false,
        };
        let here = self
            .here
            .as_ref()
            .is_some_and(|here| here.link == epoch && matches!(here.step, Step::Read(_)));
        let lately = self.tried.as_ref().is_some_and(|(key, tried)| {
            key == first && (0..NOT_AGAIN_MS).contains(&(now_ms - tried))
        });
        let may = offered()
            && self.stands
            && self.first.as_ref() == Some(first)
            && self.served_at(epoch) == Some(BOTH)
            && known
            && here
            && !lately;
        may.then(|| Offer {
            first: first.clone(),
        })
    }
}

const BOTH: Served = Served {
    vault: true,
    devices: true,
};
