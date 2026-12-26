//! Adding the key an automation waits for, from its details in Flows. The
//! automation names a connection by a reference, and the vault saves at
//! most one key under it.
//!
//! The form lives beside the sign-in panel and the key creation the other
//! places use, and never in their place: only one of all of them has a
//! sign-in session or a key's creation open at a time, and none reads
//! another's answer as its own.
//!
//! A single key takes the vault's own step: one `login.start` opens a
//! session, one `login.complete` hands it the key, and the session's watch
//! says how it ended. A key of several values is one `key.create`. Each goes
//! out on its own press, authorised by the gate, after everything the form
//! rests on was checked again. Nothing is sent again without a press.
//!
//! The window owns what this module can't see: which missing key a form is
//! for and whether the automation still waits for it. It gives each form a
//! number of its own and says when what the form was opened for has gone.

use std::borrow::Cow;

use subc_client_rs::CallError;

use super::create::{LOST, UNSURE};
use super::sessions::{framed, session_op, write_failure};
use super::{
    Close, Effect, Generation, Input, Read, ReadKind, Reply, SessionWatch, State, WriteBody,
    WriteId, WriteKind,
};
use crate::analytics;
use crate::connect::CANT_FINISH;
use crate::connect::flow::{KeyDefinition, Services, key_definition};
use crate::gate::Operation;
use crate::sign_ins::gateway::{ROUTE_REFUSED, fields_refusal_words};
use crate::sign_ins::{key_fields, key_name, words};
use crate::wire::connect::{Described, Field, decode_describe};
use crate::wire::connectors::{self, RefusalCode, ReplyError};
use crate::wire::login::create::{self, KeyRequest, KeyText, Refusal};
use crate::wire::login::{self, Event, Failure, Mode, Note, Start};
use crate::wire::{Op, maybe_sent, out_of_reach};

/// What Flows needs of the vault, and the one form it has open.
#[derive(Default)]
pub(super) struct Flows {
    /// Whether Flows shows a missing key, so its reads are wanted. They are
    /// the catalog and the descriptions of the providers shown, never the
    /// vault's list or its watch, which belong to the other places.
    wanted: bool,
    /// Flows began to show a missing key and the catalog wasn't read for it
    /// yet.
    fresh: bool,
    /// Whether this computer's vault saves at most one key under a
    /// connection's reference.
    binds: bool,
    services: Services,
    /// Numbers the reads this module makes.
    reads: u64,
    form: Option<FlowKey>,
}

/// A press on Add key… for one missing key.
#[derive(Clone, Copy)]
pub struct FlowKeyPress<'a> {
    /// The window's number for this form. It stands for the exact missing
    /// key pressed, so the window never gives one number to two of them.
    pub opening: u64,
    pub provider: &'a str,
    pub connect_ref: &'a str,
    /// The form as it was when the button was drawn. The press opens nothing
    /// once the vault gives another.
    pub definition: &'a KeyDefinition,
}

/// What an open form shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowStep {
    /// Whether the key also serves voice and media, asked before the vault's
    /// key step opens.
    Media,
    /// The fields of a key of several values, also while the key is being
    /// saved or its answer was lost.
    Fields,
    /// The vault was asked to open its key step.
    Starting,
    /// The key field.
    Key,
    /// The key was sent and the vault hasn't said how it ended. With a
    /// [`FlowKey::problem`], the answer to the save itself was lost or was a
    /// refusal, and the session may still tell.
    Saving,
    /// The Name field: the name the single key was to be saved under belongs
    /// to another key.
    Name,
    /// Words, with Try again. `key_rejected` when the provider refused the
    /// key itself.
    TryAgain { key_rejected: bool },
    /// Words, with Close only.
    Final(FlowEnding),
}

/// Why a form ended in words that offer no other try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowEnding {
    /// The connection already had its key, so nothing was saved.
    HasKey,
    /// The connection has a key, which may be the one this form sent: the
    /// first answer was lost, and Try again was refused because of it.
    MayBeSaved,
    /// Any other ending, such as a lost answer. The words say which.
    Other,
}

/// The name the Name field starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameSuggestion {
    /// The vault's list hasn't answered yet.
    Reading,
    /// None when the list couldn't be read or gives no name to suggest.
    Ready(Option<String>),
}

/// The open form. It has no way to print the key it may hold.
pub struct FlowKey {
    opening: u64,
    provider: String,
    connect_ref: String,
    /// The provider's name, as the words say it.
    service: String,
    definition: KeyDefinition,
    /// The person's answer to the voice-and-media question, once sent; none
    /// where the vault doesn't ask it.
    media: Option<bool>,
    /// The name the key was last sent under; none for the entry's own id.
    name: Option<String>,
    /// The names the vault refused in this form, each with the line that
    /// says why. Once it holds one, the form asks for another name.
    refused: Vec<(Option<String>, Cow<'static, str>)>,
    suggestion: Suggesting,
    /// What was typed and sent, kept so that a press under another name can
    /// send it again. Erased when the form ends, however it ends.
    key: Option<KeyText>,
    values: Option<Vec<(String, KeyText)>>,
    stage: Stage,
    /// An answer to `key.create` was lost, and nothing since then said that
    /// the connection was still without a key.
    maybe_saved: bool,
    /// What the form was opened for has gone while a save was unanswered.
    /// The answer is still shown, but nothing can follow it.
    withdrawn: bool,
}

/// The one read of the vault's list a form makes, for a free name.
enum Suggesting {
    Unneeded,
    Due,
    Reading(u64),
    Read(Option<String>),
}

enum Stage {
    /// The person fills in the form, after a refusal it shows, if any.
    Filling(Option<Problem>),
    Starting(WriteId),
    Open(Live),
    Saving(Saving),
    Creating(WriteId, Box<KeyRequest>),
    /// `key.create` got no answer; Try again sends the same request.
    Lost(Cow<'static, str>, Box<KeyRequest>),
    Refused {
        words: Cow<'static, str>,
        key_rejected: bool,
    },
    Final(FlowEnding, Cow<'static, str>),
}

struct Problem {
    words: Cow<'static, str>,
    /// The vault's name for the field it refused.
    field: Option<String>,
}

/// The vault's open key step.
struct Live {
    start: WriteId,
    session: String,
}

struct Saving {
    live: Live,
    write: WriteId,
    /// `login.complete` was answered, or its answer was lost.
    answered: bool,
    /// The session's watch may still say how the save ended.
    watching: bool,
    words: Option<Cow<'static, str>>,
}

/// What the vault's answer means for the form.
enum Answer {
    /// The connection already has its key.
    HasKey,
    /// The name belongs to another key.
    NameTaken,
    NameNotAllowed,
    TooManyOpen,
    Refused {
        words: Cow<'static, str>,
        key_rejected: bool,
        /// Whether starting again can help.
        retry: bool,
        field: Option<String>,
    },
    Lost(Cow<'static, str>),
    /// The request provably never left, so it saved nothing.
    Unsent(Cow<'static, str>),
}

impl Answer {
    fn refused(words: impl Into<Cow<'static, str>>) -> Self {
        Self::Refused {
            words: words.into(),
            key_rejected: false,
            retry: true,
            field: None,
        }
    }

    /// What to say where nothing can follow the answer.
    fn last_words(self, service: &str) -> Cow<'static, str> {
        match self {
            Self::HasKey => words::CONNECTION_HAS_KEY.into(),
            Self::NameTaken => words::failure(Failure::Exists, Mode::Key, service),
            Self::NameNotAllowed => key_name::NOT_ALLOWED.into(),
            Self::TooManyOpen => words::TOO_MANY_SIGN_INS.into(),
            Self::Refused { words, .. } | Self::Lost(words) | Self::Unsent(words) => words,
        }
    }

    /// The answer to a sign-in's write that wasn't taken, and whether the
    /// words ask for the vault's list to be read again.
    fn failed(result: Result<ReplyError, &CallError>, service: &str) -> (Self, bool) {
        match result {
            Ok(error @ ReplyError::Refused { code, .. }) => {
                let known = match code {
                    RefusalCode::ConnectRefBound => Some(Self::HasKey),
                    RefusalCode::Exists => Some(Self::NameTaken),
                    RefusalCode::LoginSessionLimit => Some(Self::TooManyOpen),
                    _ => None,
                };
                if let Some(known) = known {
                    crate::log_line!("vault write refused: {code:?}");
                    return (known, false);
                }
                let (words, reread) = write_failure(Ok(Err(error)), service, Some(service));
                let answer = Self::Refused {
                    words,
                    key_rejected: false,
                    retry: !matches!(
                        code,
                        RefusalCode::ProviderRequired | RefusalCode::ScopeNotAllowed
                    ),
                    field: None,
                };
                (answer, reread)
            }
            Ok(error) => (
                Self::Lost(write_failure(Ok(Err(error)), service, Some(service)).0),
                false,
            ),
            // The route refused the write before the vault read it.
            Err(error @ CallError::Module(_)) => {
                (Self::refused(out_of_reach("The vault", error)), false)
            }
            Err(error) => (Self::Lost(out_of_reach("The vault", error).into()), false),
        }
    }
}

impl FlowKey {
    fn new(press: FlowKeyPress<'_>, service: String) -> Self {
        Self {
            opening: press.opening,
            provider: press.provider.into(),
            connect_ref: press.connect_ref.into(),
            service,
            definition: press.definition.clone(),
            media: None,
            name: None,
            refused: Vec::new(),
            suggestion: Suggesting::Unneeded,
            key: None,
            values: None,
            stage: Stage::Filling(None),
            maybe_saved: false,
            withdrawn: false,
        }
    }

    /// The number the window gave this form.
    pub fn opening(&self) -> u64 {
        self.opening
    }

    /// The provider's name, as the form's words say it.
    pub fn service(&self) -> &str {
        &self.service
    }

    /// The values a key of several values is made of; empty for a single key.
    pub fn fields(&self) -> &[Field] {
        &self.definition.fields
    }

    /// The vault's key for the service this key belongs to.
    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn step(&self) -> FlowStep {
        match &self.stage {
            Stage::Final(ending, _) => FlowStep::Final(*ending),
            _ if self.definition.several_values() => FlowStep::Fields,
            Stage::Filling(_) if self.asks_name() => FlowStep::Name,
            Stage::Filling(_) => FlowStep::Media,
            Stage::Starting(_) => FlowStep::Starting,
            Stage::Open(_) => FlowStep::Key,
            Stage::Saving(_) | Stage::Creating(..) | Stage::Lost(..) => FlowStep::Saving,
            Stage::Refused { key_rejected, .. } => FlowStep::TryAgain {
                key_rejected: *key_rejected,
            },
        }
    }

    /// Whether a write is on its way, so the form takes no other press than
    /// the one that leaves it.
    pub fn sending(&self) -> bool {
        match &self.stage {
            Stage::Starting(_) | Stage::Creating(..) => true,
            Stage::Saving(saving) => saving.words.is_none(),
            _ => false,
        }
    }

    /// What went wrong, in the words to show.
    pub fn problem(&self) -> Option<&str> {
        match &self.stage {
            Stage::Filling(problem) => problem.as_ref().map(|problem| problem.words.as_ref()),
            Stage::Saving(saving) => saving.words.as_deref(),
            Stage::Lost(words, _) | Stage::Refused { words, .. } | Stage::Final(_, words) => {
                Some(words)
            }
            Stage::Starting(_) | Stage::Open(_) | Stage::Creating(..) => None,
        }
    }

    /// The field of a key of several values the last refusal pointed at, by
    /// the vault's name for it.
    pub fn refused_field(&self) -> Option<&str> {
        match &self.stage {
            Stage::Filling(Some(problem)) => problem.field.as_deref(),
            _ => None,
        }
    }

    /// Try again, where a press on it sends something.
    pub fn retry_label(&self) -> Option<&'static str> {
        matches!(self.stage, Stage::Lost(..) | Stage::Refused { .. }).then_some(words::TRY_AGAIN)
    }

    /// The button that leaves the form: Cancel while nothing was saved and
    /// the person is still at it, else Close.
    pub fn leave_label(&self) -> &'static str {
        match self.stage {
            Stage::Filling(_) | Stage::Starting(_) | Stage::Open(_) => words::CANCEL,
            _ => words::CLOSE,
        }
    }

    /// The start that opened the key field shown now, which tells what is
    /// typed for it from what was typed for an earlier one.
    pub fn key_field(&self) -> Option<WriteId> {
        match &self.stage {
            Stage::Open(live) => Some(live.start),
            _ => None,
        }
    }

    /// Whether the form still holds the key or the values sent before, so a
    /// press needs nothing typed again.
    pub fn holds_typed(&self) -> bool {
        self.key.is_some() || self.values.is_some()
    }

    /// Whether the vault refused the name the key was sent under, so the
    /// form asks for one. A key of several values takes it in its own Name
    /// field.
    pub fn asks_name(&self) -> bool {
        !self.refused.is_empty()
    }

    /// The name the Name field starts with; none while no name is asked for.
    pub fn name_suggestion(&self) -> Option<NameSuggestion> {
        match &self.suggestion {
            Suggesting::Unneeded => None,
            Suggesting::Due | Suggesting::Reading(_) => Some(NameSuggestion::Reading),
            Suggesting::Read(name) => Some(NameSuggestion::Ready(name.clone())),
        }
    }

    /// Why a key can't be sent under the name `typed`: the vault wouldn't
    /// keep a key under it, or refused it in this form already. The press
    /// sends nothing while there is a reason.
    pub fn name_problem(&self, typed: &str) -> Option<Cow<'_, str>> {
        let name = typed.trim();
        let wrong = if self.definition.several_values() {
            key_fields::name_problem(name)
        } else {
            key_name::name(name).err()
        };
        if let Some(wrong) = wrong {
            return Some(wrong.into());
        }
        let name = (!name.is_empty()).then_some(name);
        self.refused
            .iter()
            .rev()
            .find(|(refused, _)| refused.as_deref() == name)
            .map(|(_, words)| Cow::Borrowed(words.as_ref()))
    }

    /// The quiet line under the Name field while [`Self::name_problem`] has
    /// nothing to say; none while no name is asked for.
    pub fn name_caption(&self) -> Option<String> {
        self.asks_name()
            .then(|| key_name::caption(key_name::Kind::Key, &self.service))
    }

    /// The write a press on this form authorises, spelled out so that a
    /// press on one form never stands for another's. It holds no part of
    /// the key.
    fn operation(
        &self,
        op: Op,
        generation: Generation,
        name: Option<&str>,
        media: Option<bool>,
    ) -> Operation {
        Operation {
            kind: op.name(),
            target: framed(&self.provider, &self.connect_ref),
            choice: serde_json::to_string(&(
                "flow-key",
                generation.0,
                self.opening,
                &self.definition.entry_id,
                name,
                media,
            ))
            .expect("numbers and text encode"),
        }
    }

    fn live(&self) -> Option<&Live> {
        match &self.stage {
            Stage::Open(live) => Some(live),
            Stage::Saving(saving) if saving.watching => Some(&saving.live),
            _ => None,
        }
    }

    fn erase(&mut self) {
        self.key = None;
        self.values = None;
    }

    /// The form ends in words with Close only: no field, no name to give and
    /// nothing to try again, so a sentence that offers that loses the offer.
    fn finish(&mut self, words: Cow<'static, str>) {
        let words = if words == LOST { UNSURE.into() } else { words };
        self.end(FlowEnding::Other, words);
    }

    fn end(&mut self, ending: FlowEnding, words: Cow<'static, str>) {
        self.erase();
        self.refused.clear();
        self.suggestion = Suggesting::Unneeded;
        self.stage = Stage::Final(ending, words);
    }

    fn ask_name(&mut self, words: Cow<'static, str>) {
        self.refused.push((self.name.clone(), words));
        if matches!(self.suggestion, Suggesting::Unneeded) {
            self.suggestion = Suggesting::Due;
        }
        self.stage = Stage::Filling(None);
    }

    fn answered(&mut self, answer: Answer) {
        match answer {
            Answer::HasKey if self.maybe_saved => {
                self.end(FlowEnding::MayBeSaved, words::CONNECTION_HAS_A_KEY.into());
            }
            Answer::HasKey => self.end(FlowEnding::HasKey, words::CONNECTION_HAS_KEY.into()),
            answer if self.withdrawn => self.finish(answer.last_words(&self.service)),
            Answer::NameTaken => {
                // The vault looks at the connection before the name, so the
                // connection has no key yet.
                self.maybe_saved = false;
                let line =
                    key_name::taken(key_name::Kind::Key, self.name.as_deref(), &self.service);
                self.ask_name(line);
            }
            Answer::NameNotAllowed => self.ask_name(key_name::NOT_ALLOWED.into()),
            Answer::TooManyOpen => {
                self.stage = Stage::Refused {
                    words: words::TOO_MANY_SIGN_INS.into(),
                    key_rejected: false,
                };
            }
            Answer::Refused {
                words,
                key_rejected,
                retry,
                field,
            } => {
                // Under another name the same key is sent again, so it stays
                // unless it is the key itself that was refused.
                if key_rejected || !self.asks_name() {
                    self.erase();
                }
                if self.definition.several_values() {
                    self.stage = Stage::Filling(Some(Problem { words, field }));
                } else if retry {
                    self.stage = Stage::Refused {
                        words,
                        key_rejected,
                    };
                } else {
                    self.finish(words);
                }
            }
            Answer::Lost(words) => match std::mem::replace(&mut self.stage, Stage::Filling(None)) {
                Stage::Creating(_, request) => {
                    self.maybe_saved = true;
                    self.stage = Stage::Lost(words, request);
                }
                _ => self.finish(words),
            },
            // An earlier request may still have saved the key, so what is
            // known of that one stays.
            Answer::Unsent(words) => {
                match std::mem::replace(&mut self.stage, Stage::Filling(None)) {
                    Stage::Creating(_, request) => self.stage = Stage::Lost(words, request),
                    _ => self.finish(words),
                }
            }
        }
    }

    /// What the form was opened for has gone. False when nothing of it is
    /// left to show, so the form closes.
    fn withdraw(&mut self) -> bool {
        match &self.stage {
            Stage::Saving(_) | Stage::Creating(..) => self.withdrawn = true,
            Stage::Lost(words, _) => {
                let words = words.clone();
                self.finish(words);
            }
            Stage::Final(..) => {}
            Stage::Filling(_) | Stage::Starting(_) | Stage::Open(_) | Stage::Refused { .. } => {
                return false;
            }
        }
        true
    }

    /// The connection went: a save on its way is a lost answer, and nothing
    /// can be tried again on another connection. False when the form closes.
    fn lose_link(&mut self) -> bool {
        match &mut self.stage {
            Stage::Saving(saving) => {
                let words = saving
                    .words
                    .take()
                    .unwrap_or("The vault can’t be reached right now.".into());
                self.finish(words);
                true
            }
            Stage::Creating(..) => {
                self.finish(UNSURE.into());
                true
            }
            _ => self.withdraw(),
        }
    }
}

impl Flows {
    pub(super) fn wanted(&self) -> bool {
        self.wanted
    }

    /// Whether `id` is the start the form waits for.
    pub(super) fn started(&self, id: WriteId) -> bool {
        self.stage()
            .is_some_and(|stage| matches!(stage, Stage::Starting(sent) if *sent == id))
    }

    /// Whether `watch` follows the form's own session.
    pub(super) fn watches(&self, watch: &SessionWatch) -> bool {
        self.form
            .as_ref()
            .and_then(FlowKey::live)
            .is_some_and(|live| watch.is_for(live.start, &live.session))
    }

    /// Whether `id` is the form's `login.complete`, not answered yet.
    pub(super) fn saved(&self, id: WriteId) -> bool {
        self.stage().is_some_and(
            |stage| matches!(stage, Stage::Saving(saving) if saving.write == id && !saving.answered),
        )
    }

    /// Whether `id` is the `key.create` the form waits for.
    pub(super) fn creates(&self, id: WriteId) -> bool {
        self.stage()
            .is_some_and(|stage| matches!(stage, Stage::Creating(sent, _) if *sent == id))
    }

    fn stage(&self) -> Option<&Stage> {
        self.form.as_ref().map(|form| &form.stage)
    }

    fn withdraw(&mut self) {
        if let Some(form) = &mut self.form
            && !form.withdraw()
        {
            self.form = None;
        }
    }

    fn read(&mut self, generation: Generation, kind: ReadKind) -> Effect {
        self.reads += 1;
        Effect::Read(Read {
            generation,
            kind,
            sequence: self.reads,
        })
    }
}

/// What Flows reads, and what its buttons rest on.
impl State {
    /// Whether this computer's vault saves at most one key under a
    /// connection's reference, as its module catalog said on the current
    /// connection ([`crate::approval_registration::LocalVault`]). The window
    /// says so on every poll and before every press: without it nothing is
    /// read, offered or sent.
    pub fn observe_ref_binding(&mut self, advertised: bool) {
        self.flows.binds = advertised && self.connected;
        self.recheck_flow_key();
    }

    /// The reads Flows needs now, each returned once: the vault's catalog,
    /// its descriptions of `providers`, whose missing keys are shown, and
    /// the list of ids a form that asks for a name needs. The window calls it
    /// on every poll, and with no providers once it shows no missing key.
    /// Flows alone never watches the vault's list nor reads it for anything
    /// else.
    pub fn flow_key_reads(&mut self, providers: &[String]) -> Vec<Effect> {
        let wanted = !providers.is_empty();
        self.flows.fresh |= wanted && !self.flows.wanted;
        self.flows.wanted = wanted;
        self.flows
            .services
            .want(providers.iter().map(String::as_str));
        self.recheck_flow_key();
        if !self.connected || !self.flows.binds || !wanted {
            return Vec::new();
        }
        let again = std::mem::take(&mut self.flows.fresh);
        let mut effects: Vec<Effect> = self.flow_catalog_read(again).into_iter().collect();
        while let Some(due) = self.flows.services.next_read() {
            effects.push(
                self.flows
                    .read(self.generation, ReadKind::FlowServices(due)),
            );
        }
        if self
            .flow_key()
            .is_some_and(|form| matches!(form.suggestion, Suggesting::Due))
        {
            effects.push(self.flows.read(self.generation, ReadKind::KeyIds));
            if let Some(form) = &mut self.flows.form {
                form.suggestion = Suggesting::Reading(self.flows.reads);
            }
        }
        effects
    }

    pub(super) fn flow_read_reply(&mut self, read: &Read, body: Reply<'_>) {
        match &read.kind {
            ReadKind::FlowServices(providers) => match body.map(decode_describe) {
                Ok(Ok(answer)) => {
                    self.flows
                        .services
                        .answered(read.sequence, providers, answer);
                }
                Ok(Err(error)) => crate::log_line!("connect.describe refused: {error:?}"),
                Err(error) => {
                    crate::log_line!("connect.describe: {}", out_of_reach("The vault", error));
                }
            },
            ReadKind::KeyIds => {
                if let Some(form) = &mut self.flows.form
                    && matches!(form.suggestion, Suggesting::Reading(asked) if asked == read.sequence)
                {
                    let rows = body
                        .ok()
                        .and_then(|body| connectors::decode_list(body).ok());
                    form.suggestion = Suggesting::Read(rows.and_then(|rows| {
                        key_name::free_name(
                            key_name::Kind::Key,
                            &form.definition.entry_id,
                            rows.iter().map(|row| row.id.as_str()),
                        )
                    }));
                }
            }
            _ => {}
        }
        self.recheck_flow_key();
    }

    /// The form Add key… opens for a missing key of `provider`, and so
    /// whether the button is there at all: none until the vault's answers on
    /// this connection say all it takes, and none again once they no longer
    /// do. A read that is pending or fails after a good answer leaves that
    /// answer standing.
    pub fn flow_key_definition(&self, provider: &str) -> Option<KeyDefinition> {
        if !self.connected || !self.flows.wanted || !self.flows.binds || self.unrecognised() {
            return None;
        }
        key_definition(
            provider,
            self.flows.services.described(provider),
            self.link_providers()?,
        )
    }

    /// The vault's own name for `provider`, once it described it.
    pub fn flow_service_name(&self, provider: &str) -> Option<&str> {
        self.flows.services.display_name(provider)
    }

    /// The page where a person makes `provider`'s key, as `connect.describe`
    /// gave it for Flows' missing keys, when the vault gave a safe one.
    pub fn flow_key_url(&self, provider: &str) -> Option<&str> {
        match self.flows.services.described(provider)? {
            Described::Known(service) => service.key_url.as_deref(),
            Described::PerAddress(_) | Described::Unknown => None,
        }
    }

    /// What a person reads before typing `provider`'s key, as
    /// `connect.describe` gave it for Flows' missing keys, read on its own
    /// like [`Self::flow_key_url`] so neither member depends on the other.
    pub fn flow_key_note(&self, provider: &str) -> Option<&str> {
        match self.flows.services.described(provider)? {
            Described::Known(service) => service.note.as_deref(),
            Described::PerAddress(_) | Described::Unknown => None,
        }
    }

    /// The one form open for an automation's key, in whichever window.
    pub fn flow_key(&self) -> Option<&FlowKey> {
        self.flows.form.as_ref()
    }

    /// Whether a press on Add key… can open a form now: none is open, and no
    /// other place has a sign-in or a new key open or unanswered.
    pub fn flow_key_may_open(&self) -> bool {
        self.flow_key().is_none() && !self.held_elsewhere()
    }

    /// Whether form `opening` can send now: no other place has a sign-in or
    /// a new key open or unanswered.
    pub fn flow_key_may_send(&self, opening: u64) -> bool {
        !self.held_elsewhere()
            && self
                .flow_key()
                .is_some_and(|form| form.opening == opening && !form.withdrawn)
    }

    /// Whether the form holds the app's one sign-in session or key creation,
    /// so no other place may start its own until it ends.
    pub fn flow_key_busy(&self) -> bool {
        self.flows.stage().is_some_and(|stage| {
            matches!(
                stage,
                Stage::Starting(_)
                    | Stage::Open(_)
                    | Stage::Saving(_)
                    | Stage::Creating(..)
                    | Stage::Lost(..)
            )
        })
    }

    fn held_elsewhere(&self) -> bool {
        self.sign_in_open()
            || self.personal_start_pending()
            || self
                .creation()
                .is_some_and(|creation| creation.sending() || creation.lost())
    }

    /// Withdraws the form once the vault no longer gives it the definition
    /// it was opened on.
    pub(super) fn recheck_flow_key(&mut self) {
        let stands = self.flow_key().is_none_or(|form| {
            self.flow_key_definition(&form.provider).as_ref() == Some(&form.definition)
        });
        if !stands {
            self.flows.withdraw();
        }
    }

    /// What form `opening` was opened for has gone: the automation no longer
    /// waits for that exact key. With no save on its way the form closes,
    /// what was typed is erased and nothing is sent, not even a cancel, and a
    /// start still to be answered changes nothing. A save on its way keeps
    /// the form until its answer; words the form ended with stay until Close.
    pub fn withdraw_flow_key(&mut self, opening: u64) {
        if self.flow_key().is_some_and(|form| form.opening == opening) {
            self.flows.withdraw();
        }
    }

    /// The connection went, and with it all that was read on it.
    pub(super) fn lose_flow_key(&mut self) {
        self.flows.binds = false;
        self.flows.services.link_changed();
        if let Some(form) = &mut self.flows.form
            && !form.lose_link()
        {
            self.flows.form = None;
        }
    }
}

/// The form's presses. Each checks again, before it asks the gate, that the
/// form is still the one open under its number, that the vault still gives
/// it the definition it was opened on, and that no other place has a sign-in
/// or a new key open. The window checks the automation's side the same way.
/// A press that sends nothing returns none.
impl State {
    /// A press on Add key…. A single key asks the vault to open its key step
    /// at once, unless the vault asks about voice and media first; then, and
    /// for a key of several values, the form opens and nothing is sent.
    pub fn open_flow_key(&mut self, press: FlowKeyPress<'_>, input: Input<'_>) -> Option<Effect> {
        if !self.flow_key_may_open()
            || self.flow_key_definition(press.provider).as_ref() != Some(press.definition)
        {
            return None;
        }
        let service = self
            .flow_service_name(press.provider)
            .map_or_else(|| analytics::provider_name(press.provider), str::to_owned);
        self.flows.form = Some(FlowKey::new(press, service));
        if press.definition.several_values() || press.definition.media {
            return None;
        }
        let effect = self.start_flow_key(None, None, input);
        if effect.is_none() {
            self.flows.form = None;
        }
        effect
    }

    /// Continue, with the voice-and-media switch at `media`.
    pub fn continue_flow_key(
        &mut self,
        opening: u64,
        media: bool,
        input: Input<'_>,
    ) -> Option<Effect> {
        (self.pressed_flow_key(opening)?.step() == FlowStep::Media).then_some(())?;
        self.start_flow_key(None, Some(media), input)
    }

    /// Continue under the Name field of a single key: the vault opens
    /// another key step, under the name `typed`. The key itself waits for a
    /// press of its own.
    pub fn name_flow_key(&mut self, opening: u64, typed: &str, input: Input<'_>) -> Option<Effect> {
        let form = self.pressed_flow_key(opening)?;
        if form.step() != FlowStep::Name || form.name_problem(typed).is_some() {
            return None;
        }
        let media = form.media;
        let name = key_name::name(typed).ok()??.to_owned();
        self.start_flow_key(Some(name), media, input)
    }

    /// Save the key. `typed` hands over what is in the key field, and is
    /// called only once the gate allows the press: none leaves the key sent
    /// before standing, an empty one leaves nothing to send.
    pub fn save_flow_key(
        &mut self,
        opening: u64,
        typed: impl FnOnce() -> Option<KeyText>,
        input: Input<'_>,
    ) -> Option<Effect> {
        let Stage::Open(live) = &self.pressed_flow_key(opening)?.stage else {
            return None;
        };
        let live = Live {
            start: live.start,
            session: live.session.clone(),
        };
        input
            .gate
            .press(
                &session_op("login.complete", &live.session, words::SAVE_KEY),
                input.press,
                input.now,
            )
            .ok()?;
        let write = self.next_id();
        let form = self.flows.form.as_mut()?;
        if let Some(typed) = typed() {
            form.key = Some(typed).filter(|key| !key.is_blank());
        }
        let request = create::complete_request(&live.session, form.key.as_ref()?);
        form.stage = Stage::Saving(Saving {
            live,
            write,
            answered: false,
            watching: true,
            words: None,
        });
        Some(Effect::Write {
            id: write,
            kind: WriteKind::Complete,
            body: WriteBody::Key(request),
        })
    }

    /// Add key, for a key of several values, under the name `typed` in the
    /// form's Name field, if any. `values` hands over each value under its
    /// field name, and is called only once the gate allows the press: none
    /// leaves the values sent before standing. `media` is the
    /// voice-and-media switch, sent only where the vault asks it; once the
    /// vault refused a name, the answer first sent stays.
    pub fn create_flow_key(
        &mut self,
        opening: u64,
        typed: &str,
        media: bool,
        values: impl FnOnce() -> Option<Vec<(String, KeyText)>>,
        input: Input<'_>,
    ) -> Option<Effect> {
        let generation = self.generation;
        let form = self.pressed_flow_key(opening)?;
        if form.step() != FlowStep::Fields
            || !matches!(form.stage, Stage::Filling(_))
            || form.name_problem(typed).is_some()
        {
            return None;
        }
        let name = key_fields::name(typed).sent();
        let media = if form.asks_name() {
            form.media
        } else {
            form.definition.media.then_some(media)
        };
        let operation = form.operation(Op::VaultKeyCreate, generation, name, media);
        input.gate.press(&operation, input.press, input.now).ok()?;
        let id = self.next_id();
        let form = self.flows.form.as_mut()?;
        if let Some(values) = values() {
            form.values = Some(values);
        }
        let request = create::fields_request(
            &form.provider,
            name,
            form.values.as_ref()?,
            create::Destination::Install(&form.connect_ref),
            media,
        );
        form.name = name.map(str::to_owned);
        form.media = media;
        form.stage = Stage::Creating(id, Box::new(request.clone()));
        Some(Effect::Write {
            id,
            kind: WriteKind::Create,
            body: WriteBody::Key(request),
        })
    }

    /// Try again: the same start once more, after a refusal, or the same
    /// `key.create`, unchanged, after its answer was lost.
    pub fn retry_flow_key(&mut self, opening: u64, input: Input<'_>) -> Option<Effect> {
        let generation = self.generation;
        let form = self.pressed_flow_key(opening)?;
        let (name, media) = (form.name.clone(), form.media);
        let request = match &form.stage {
            Stage::Refused { .. } => return self.start_flow_key(name, media, input),
            Stage::Lost(_, request) => request.clone(),
            _ => return None,
        };
        let operation = form.operation(Op::VaultKeyCreate, generation, name.as_deref(), media);
        input.gate.press(&operation, input.press, input.now).ok()?;
        let id = self.next_id();
        self.flows.form.as_mut()?.stage = Stage::Creating(id, request.clone());
        Some(Effect::Write {
            id,
            kind: WriteKind::Create,
            body: WriteBody::Key(*request),
        })
    }

    /// The person left form `opening` (Cancel, Close or Esc, another
    /// automation, or the pane or window closed). An open key step no key
    /// was sent to is cancelled, as any sign-in is; if the gate doesn't take
    /// that press the form stays, except where the place or the window
    /// itself goes. A save on its way is let go and nothing is sent for it:
    /// what the vault says of it later changes nothing, here or in a form
    /// opened after this one.
    pub fn close_flow_key(
        &mut self,
        opening: u64,
        what: Close,
        input: Input<'_>,
    ) -> Option<Effect> {
        let form = self.flow_key().filter(|form| form.opening == opening)?;
        let session = match &form.stage {
            Stage::Open(live) => Some(live.session.clone()),
            _ => None,
        };
        let mut effect = None;
        if let Some(session) = session {
            let operation = session_op("login.cancel", &session, words::CANCEL);
            if input.gate.press(&operation, input.press, input.now).is_ok() {
                effect = Some(Effect::Write {
                    id: self.next_id(),
                    kind: WriteKind::Cancel,
                    body: WriteBody::Plain(login::cancel_request(&session)),
                });
            } else if !matches!(what, Close::Place | Close::Window) {
                return None;
            }
        }
        self.flows.form = None;
        effect
    }

    /// Hands the key kept in form `opening` back to the key field, which owns
    /// it from then on and gives it back with the next save.
    pub fn take_flow_key(&mut self, opening: u64) -> Option<KeyText> {
        let form = self.flows.form.as_mut()?;
        (form.opening == opening && matches!(form.stage, Stage::Open(_))).then_some(())?;
        form.key.take()
    }

    /// Hands the values kept in form `opening` back to its fields, as
    /// [`Self::take_flow_key`] does a single key.
    pub fn take_flow_values(&mut self, opening: u64) -> Option<Vec<(String, KeyText)>> {
        let form = self.flows.form.as_mut()?;
        (form.opening == opening && matches!(form.stage, Stage::Filling(_))).then_some(())?;
        form.values.take()
    }

    /// Form `opening`, when a press on it may send.
    fn pressed_flow_key(&mut self, opening: u64) -> Option<&FlowKey> {
        self.recheck_flow_key();
        self.flow_key_may_send(opening).then_some(())?;
        self.flow_key()
    }

    fn start_flow_key(
        &mut self,
        name: Option<String>,
        media: Option<bool>,
        input: Input<'_>,
    ) -> Option<Effect> {
        let form = self.flow_key()?;
        let operation =
            form.operation(Op::VaultLoginStart, self.generation, name.as_deref(), media);
        input.gate.press(&operation, input.press, input.now).ok()?;
        let request = login::start_request(Start::ConnectKey {
            provider: &form.provider,
            id: &key_name::start_id(&form.definition.entry_id, name.as_deref()),
            connect_ref: &form.connect_ref,
            media,
        });
        let id = self.next_id();
        self.let_go_of_failure();
        let form = self.flows.form.as_mut()?;
        form.name = name;
        form.media = media;
        form.stage = Stage::Starting(id);
        Some(Effect::Write {
            id,
            kind: WriteKind::Start,
            body: WriteBody::Plain(request),
        })
    }
}

/// The vault's answers. The caller checks first that each belongs to the
/// form open now.
impl State {
    pub(super) fn flow_start_reply(&mut self, id: WriteId, reply: Reply<'_>) -> Option<Effect> {
        let form = self.flows.form.as_mut()?;
        let failure = match reply.map(login::decode_start) {
            Ok(Ok(session)) if session.mode == Mode::Key => {
                let watch = SessionWatch::new(id, session.session.clone());
                form.stage = Stage::Open(Live {
                    start: id,
                    session: session.session,
                });
                return Some(Effect::WatchSession(watch));
            }
            Ok(Ok(session)) => {
                crate::log_line!("vault opened no key step: {:?}", session.mode);
                form.finish(CANT_FINISH.into());
                return None;
            }
            Ok(Err(ReplyError::Refused {
                code: RefusalCode::InvalidParams,
                ..
            })) if form.name.is_some() => {
                crate::log_line!("vault refused a new key's name");
                form.answered(Answer::NameNotAllowed);
                return None;
            }
            Ok(Err(error)) => Ok(error),
            Err(error) => Err(error),
        };
        let (answer, reread) = Answer::failed(failure, &form.service);
        form.answered(answer);
        self.reread_for_others(reread)
    }

    /// The answer to `login.complete`. An acknowledgment decides nothing:
    /// the session's watch says whether the key was saved. So a lost one
    /// only shows its words while the watch may still tell.
    pub(super) fn flow_complete_reply(&mut self, reply: Reply<'_>) -> Option<Effect> {
        let form = self.flows.form.as_mut()?;
        let Stage::Saving(saving) = &mut form.stage else {
            return None;
        };
        saving.answered = true;
        let failure = match reply.map(login::decode_ack) {
            Ok(Ok(())) => {
                if !saving.watching {
                    self.flow_watch_ended();
                }
                return None;
            }
            Ok(Err(error)) => Ok(error),
            Err(error) => Err(error),
        };
        let over = matches!(
            failure,
            Ok(ReplyError::Refused {
                code: RefusalCode::LoginSessionUnknown,
                ..
            })
        );
        let (answer, reread) = Answer::failed(failure, &form.service);
        match answer {
            Answer::Refused { words, .. } | Answer::Lost(words) if !over => {
                saving.words = Some(words);
                if !saving.watching {
                    self.flow_watch_ended();
                }
            }
            answer => form.answered(answer),
        }
        self.reread_for_others(reread)
    }

    pub(super) fn flow_session_reply(&mut self, body: Reply<'_>) {
        let Some(form) = self.flows.form.as_mut() else {
            return;
        };
        match body.map(login::decode_event) {
            Ok(Ok(Event::Waiting)) => {}
            Ok(Ok(Event::Done { notes, .. })) => {
                for note in &notes {
                    if *note == Note::Unknown {
                        crate::log_line!("vault sign-in note: unknown");
                    } else {
                        crate::log_line!("vault sign-in note: {note:?}");
                    }
                }
                self.flows.form = None;
            }
            Ok(Ok(Event::Failed { reason, .. })) => {
                crate::log_line!("vault sign-in ended: {reason:?}");
                form.answered(match reason {
                    Failure::ConnectRefBound => Answer::HasKey,
                    Failure::Exists => Answer::NameTaken,
                    Failure::LoginSessionLimit => Answer::TooManyOpen,
                    _ => Answer::Refused {
                        words: words::failure(reason, Mode::Key, &form.service),
                        key_rejected: reason == Failure::KeyRejected,
                        retry: true,
                        field: None,
                    },
                });
            }
            // The watch is still open, and may yet say how the save ended.
            Ok(Ok(Event::Unknown) | Err(_)) => {
                crate::log_line!("vault sign-in event: unknown");
            }
            Err(_) => self.flow_watch_ended(),
        }
    }

    /// The session's watch ended without saying how the session did. Only a
    /// refusal of the save itself can still tell, while it is unanswered.
    pub(super) fn flow_watch_ended(&mut self) {
        let Some(form) = self.flows.form.as_mut() else {
            return;
        };
        crate::log_line!("vault sign-in ended: unknown");
        match &mut form.stage {
            // The key was sent, so the vault may have saved it: the words
            // for a sign-in that changed nothing would claim too much.
            Stage::Saving(saving) if !saving.answered => {
                saving.watching = false;
                saving.words.get_or_insert(UNSURE.into());
            }
            Stage::Saving(saving) => {
                let words = saving.words.take().unwrap_or(UNSURE.into());
                form.finish(words);
            }
            _ => form.finish(words::UNKNOWN_ENDING.into()),
        }
    }

    pub(super) fn flow_create_reply(&mut self, reply: Reply<'_>) -> Option<Effect> {
        let form = self.flows.form.as_mut()?;
        let answer = match reply {
            // The route refused the write before the vault read it.
            Err(CallError::Module(_)) => {
                crate::log_line!("vault key creation refused on the route");
                Answer::refused(ROUTE_REFUSED)
            }
            Err(error) => {
                let words = out_of_reach("The vault", error).into();
                if maybe_sent(error) {
                    Answer::Lost(words)
                } else {
                    Answer::Unsent(words)
                }
            }
            Ok(body) => match create::decode_created(body) {
                Ok(_) => {
                    self.flows.form = None;
                    return self.reread_for_others(true);
                }
                Err(create::Failure::Unreadable) => {
                    crate::log_line!("vault key creation: unreadable answer");
                    Answer::Lost(LOST.into())
                }
                Err(create::Failure::Refused(refusal)) => {
                    crate::log_line!("vault key creation refused: {refusal:?}");
                    match refusal {
                        Refusal::ConnectRefBound => Answer::HasKey,
                        Refusal::Exists => Answer::NameTaken,
                        refusal => Answer::Refused {
                            words: fields_refusal_words(&refusal, |name| {
                                form.definition
                                    .fields
                                    .iter()
                                    .find(|field| field.name == name)
                                    .map(|field| field.label.clone())
                            }),
                            key_rejected: false,
                            retry: false,
                            field: match &refusal {
                                Refusal::InvalidField(name) => Some(name.clone()),
                                _ => None,
                            },
                        },
                    }
                }
            },
        };
        form.answered(answer);
        None
    }

    /// The list read a write of this form calls for belongs to the places
    /// that show the list: while none of them is open, nothing is read.
    fn reread_for_others(&mut self, due: bool) -> Option<Effect> {
        (due && self.open).then(|| self.reread_list())
    }
}

#[cfg(test)]
mod tests;
