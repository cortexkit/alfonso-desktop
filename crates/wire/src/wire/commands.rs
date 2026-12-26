//! The person's commands, relayed only through Occipital. Reads never start runs.

pub mod magic_context;

use crate::phrases::capitalized;
use std::time::{Duration, Instant};

pub use cortexkit_role_user_commands::{
    AppPreviewRequest, AppRunRequest, Arg, ArgKind, ChoiceOption, Command, ErrorBody, Figure,
    ListReply, ListRequest, ListedCommand, Preview, RunReply, SessionRef, Subject, Table,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Op, transcript::Readable};

/// At most one preview read per command in this time, however often the
/// chat changes.
pub const PREVIEW_INTERVAL: Duration = Duration::from_millis(500);
/// How long a preview that failed waits before it is read again, so a module
/// that keeps refusing isn't asked twice a second while the palette is open.
pub const PREVIEW_RETRY: Duration = Duration::from_secs(5);
pub const RUN_TIMEOUT: Duration = Duration::from_secs(330);

/// Read errors retain the module's code and detail, including codes newer than this app.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Refused(ErrorBody),
    Call {
        message: String,
        outcome_unknown: bool,
    },
    Invalid(String),
}

impl Failure {
    pub fn from_call(error: subc_client_rs::CallError) -> Self {
        match error {
            subc_client_rs::CallError::Module(body) => Self::Refused(body),
            other => Self::Call {
                outcome_unknown: super::maybe_sent(&other),
                message: other.to_string(),
            },
        }
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Refused(body) => Some(&body.code),
            _ => None,
        }
    }

    /// Whether a run that ended this way may have run all the same: it was
    /// sent, and no answer to it came back.
    pub fn outcome_unknown(&self) -> bool {
        self.code() == Some("command_outcome_unknown")
            || matches!(
                self,
                Self::Call {
                    outcome_unknown: true,
                    ..
                }
            )
    }

    /// Whether it leaves open what became of an earlier try of the same
    /// request: this one wasn't answered, or never reached its command.
    fn leaves_open(&self) -> bool {
        self.outcome_unknown()
            || matches!(self, Self::Call { .. })
            || matches!(self.code(), Some("command_unavailable" | "unavailable"))
    }

    pub fn words(&self) -> &'static str {
        if self.outcome_unknown() {
            refusal_words("command_outcome_unknown")
        } else {
            refusal_words(self.code().unwrap_or(""))
        }
    }
}

/// Occipital wraps every answer in `{"result": …}`; a bare answer is refused
/// rather than guessed at, as for every module that wraps. A refusal is the
/// daemon's bare error body `{code, message, detail?}`: live, the client hands
/// it over as a call error, and the samples record it as the reply's bytes.
pub fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, Failure> {
    let value: Value = serde_json::from_slice(body).map_err(|e| Failure::Invalid(e.to_string()))?;
    if let Some(result) = value.get("result") {
        return serde_json::from_value(result.clone()).map_err(|e| Failure::Invalid(e.to_string()));
    }
    if value.get("code").is_some() {
        return Err(Failure::Refused(
            serde_json::from_value(value).map_err(|e| Failure::Invalid(e.to_string()))?,
        ));
    }
    Err(Failure::Invalid("an answer without `result`".into()))
}

pub fn details_request(session: &str, harness: &str) -> Value {
    json!({"session": session, "harness": harness, "commandSubject": true})
}

pub fn decode_subject(body: &[u8]) -> Result<Option<SessionRef>, Failure> {
    let value: Value = decode(body)?;
    value
        .get("subject")
        .filter(|s| !s.is_null())
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| Failure::Invalid(e.to_string()))
}

#[cfg(test)]
mod subject_audit_tests {
    use super::*;

    #[test]
    fn audit_command_subject_appears_only_after_the_session_is_recorded() {
        let unrecorded = fixture!("phone-reader-unrecorded-v2/03-details.json");
        let recorded = fixture!("phone-reader-unrecorded-v2/04-details-once-recorded.json");
        let wrapped = |raw: &str| format!(r#"{{"result":{raw}}}"#);
        assert_eq!(
            decode_subject(wrapped(unrecorded).as_bytes()).unwrap(),
            None
        );
        let subject = decode_subject(wrapped(recorded).as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(subject.session, "mc-dream:1.59:0.0");
        assert_eq!(subject.harness, "broca");
        let without: Value = serde_json::from_str(unrecorded).unwrap();
        assert!(without.get("sender").is_none());
        let with: Value = serde_json::from_str(recorded).unwrap();
        let sender: super::super::transcript::Sender =
            serde_json::from_value(with["sender"].clone()).unwrap();
        assert!(sender.steers());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confirmation {
    NoRun,
    Press,
    Hold,
    HoldThenModuleApproval,
    HoldThenConfirm,
}

/// Unknown effects are preview-only. The module still owns any approval after the app's gate.
pub fn confirmation(command: &Command) -> Confirmation {
    if !command.offers_run() {
        return Confirmation::NoRun;
    }
    command
        .effects
        .iter()
        .map(|effect| match effect.as_str() {
            "reversible" => Confirmation::Press,
            "destroys" => Confirmation::HoldThenConfirm,
            "widen" => Confirmation::HoldThenModuleApproval,
            _ => Confirmation::Hold,
        })
        .max()
        .unwrap_or(Confirmation::NoRun)
}

/// What the person has given one of a command's settings, as a sheet holds
/// it before it becomes the value sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Given {
    /// Typed text: a number, text or an agent's name.
    Typed(String),
    /// The value of the option picked, if one is.
    Choice(Option<String>),
    Toggle(bool),
    /// A kind of setting the app has no control for, such as a session:
    /// only the module's default can stand for it.
    Unset,
}

/// What a sheet's control for `arg` holds when it opens: the module's
/// default, or nothing where the setting has none.
pub fn given_default(arg: &Arg) -> Given {
    let default = arg.default.as_ref();
    match arg.kind {
        ArgKind::Number => Given::Typed(default.map(Value::to_string).unwrap_or_default()),
        ArgKind::Text | ArgKind::Agent => Given::Typed(
            default
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        ArgKind::Choice => Given::Choice(default.and_then(Value::as_str).map(str::to_string)),
        ArgKind::Toggle => Given::Toggle(default.and_then(Value::as_bool).unwrap_or(false)),
        _ => Given::Unset,
    }
}

/// Why a command's settings can't be previewed as they stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unready {
    /// A setting with no default has no value yet, so the module can't say
    /// what the command would do.
    Needed { label: String, kind: ArgKind },
    /// A setting's value isn't of its kind: the setting's key, and what to
    /// do about it in words for the person.
    Wrong { key: String, words: &'static str },
}

impl Unready {
    /// The line the sheet shows where the preview would be.
    pub fn words(&self) -> String {
        match self {
            Unready::Needed {
                label,
                kind: ArgKind::Choice,
            } => format!("Choose \u{201c}{label}\u{201d} to see what this would do."),
            Unready::Needed {
                label,
                kind: ArgKind::Text | ArgKind::Number | ArgKind::Agent | ArgKind::Toggle,
            } => format!("Fill in \u{201c}{label}\u{201d} to see what this would do."),
            Unready::Needed { label, .. } => {
                format!("\u{201c}{label}\u{201d} can\u{2019}t be set from this app yet.")
            }
            Unready::Wrong { words, .. } => (*words).to_string(),
        }
    }
}

/// The arguments a run of a command declaring `args` sends, from what the
/// person gave each (`given`, in the same order). A setting left at the
/// module's default is left out, so the module applies its default and the
/// sheet shares the lists' preview of the command as declared. A setting
/// with no default must have a value, and every value must be of its kind,
/// before anything is asked.
pub fn settings(args: &[Arg], given: &[Given]) -> Result<serde_json::Map<String, Value>, Unready> {
    let mut out = serde_json::Map::new();
    for (arg, given) in args.iter().zip(given) {
        let needed = || Unready::Needed {
            label: arg.label.clone(),
            kind: arg.kind,
        };
        let wrong = |words| Unready::Wrong {
            key: arg.key.clone(),
            words,
        };
        let value = match (arg.kind, given) {
            (ArgKind::Number, Given::Typed(text)) => {
                let text = text.trim();
                if text.is_empty() {
                    None
                } else {
                    let number = text
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| wrong("Type a number"))?;
                    Some(number_value(number))
                }
            }
            (ArgKind::Text, Given::Typed(text)) => {
                // Text that would only be empty counts as given when the
                // module's default is empty text, which says it is allowed.
                (!text.is_empty() || arg.default.is_some()).then(|| Value::from(text.clone()))
            }
            (ArgKind::Agent, Given::Typed(text)) => {
                let text = text.trim();
                (!text.is_empty()).then(|| Value::from(text))
            }
            (ArgKind::Choice, Given::Choice(picked)) => picked.clone().map(Value::from),
            (ArgKind::Toggle, Given::Toggle(on)) => Some(Value::Bool(*on)),
            _ => None,
        };
        let Some(value) = value else {
            if arg.default.is_none() {
                return Err(needed());
            }
            continue;
        };
        if !arg.accepts(&value) {
            return Err(wrong(match arg.kind {
                ArgKind::Text => "Keep it to 2,000 characters",
                ArgKind::Agent => "Type a Fonso\u{2019}s name",
                _ => "This isn\u{2019}t a value it takes",
            }));
        }
        if !same_value(arg.default.as_ref(), &value) {
            out.insert(arg.key.clone(), value);
        }
    }
    Ok(out)
}

/// `number` as JSON: a whole number as an integer, as the module's own
/// defaults are written, and anything else as a decimal.
fn number_value(number: f64) -> Value {
    const EXACT: f64 = 9_007_199_254_740_992.0;
    if number.fract() == 0.0 && number.abs() < EXACT {
        Value::from(number as i64)
    } else {
        serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
    }
}

/// Whether `value` is the module's `default`, with numbers compared as
/// numbers, so a typed 20 is the default 20.0.
fn same_value(default: Option<&Value>, value: &Value) -> bool {
    match (default, value) {
        (Some(Value::Number(a)), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Some(default), value) => default == value,
        (None, _) => false,
    }
}

pub fn reason_words(code: &str) -> &'static str {
    match code {
        "nothing_to_land" => "Nothing is waiting to land.",
        "queued_in_recent_tail" => "What's queued is all recent work, which a flush keeps for now.",
        "thinking_hold" => "Recent thinking would be lost. This clears after the next turn.",
        "summary_running" => "A summary is about to land, and this goes with it.",
        "not_managed" => "Not managed for this chat.",
        // AFT's: the chat's session has no project for AFT to index.
        "not_bound" => "This chat has no project for it to read.",
        _ => "Not available right now.",
    }
}

/// What a run's outcome says when this app doesn't know the outcome. It never
/// says the command ran or took effect.
pub const UNKNOWN_OUTCOME: &str = "It ended with an answer this app doesn't know.";

/// Whether an outcome means the command took effect or began: the outcomes
/// the sheet marks as a success.
pub fn outcome_done(code: &str) -> bool {
    matches!(code, "applied" | "scheduled" | "started")
}

pub fn outcome_words(code: &str) -> &'static str {
    match code {
        "applied" => "Done.",
        // Magic Context's "Run dreamer now": the run began and goes on by itself.
        "started" => "Started.",
        "scheduled" => "Done. It takes effect on the next request.",
        "preview_stale" => "This changed since you saw it. Check the new numbers and run it again.",
        "device_proof_required" => "This needs approval from a device that proves it's yours.",
        "approval_declined" => "The approval was declined. Nothing ran.",
        "approval_expired" => "The approval wasn't answered in time. Nothing ran.",
        // The computer's check isn't set up, couldn't be shown, or a restart
        // cut it off.
        "approval_unavailable" => "The approval couldn't be shown. Nothing ran.",
        // Another approval is waiting, or recent declines paused new ones.
        "approval_busy" => "Another approval is waiting. Nothing ran. Try again later.",
        "request_conflict" => "This run clashed with an earlier one. Nothing ran.",
        "failed" => "It failed. Nothing changed.",
        "not_managed" => "Not managed for this chat. Nothing ran.",
        // Magic Context hasn't read the chat yet, or that read failed for a
        // reason that passes by itself: nothing ran and the person tries again.
        "not_ready" => "Not ready yet. Try again in a moment.",
        "summary_running" => "A summary is about to land, and this goes with it. Nothing ran.",
        "thinking_hold" => {
            "Recent thinking would be lost. This clears after the next turn. Nothing ran."
        }
        _ => UNKNOWN_OUTCOME,
    }
}

/// What each kind of consequence a command declares means, in words for the
/// person, for the tags under its title; none for an effect this app doesn't
/// know, which it then won't run ([`confirmation`]).
pub fn effect_words(effect: &str) -> Option<&'static str> {
    Some(match effect {
        "read" => "Only reads",
        "reversible" => "Can be undone",
        "ends" => "Stops running work",
        "narrow" => "Removes access",
        "writes_files" => "Changes your files",
        "destroys" => "Deletes for good",
        "widen" => "Grants access",
        "context_change" => "Changes what the Fonso works from",
        "spend" => "Costs money",
        _ => return None,
    })
}

/// A module's plain name, or its id with spaces and capital letters if unknown.
pub fn module_name(module: &str) -> String {
    if let Some(name) = crate::module_names::plain(module) {
        return name.into();
    }
    module
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .map(capitalized)
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn refusal_words(code: &str) -> &'static str {
    match code {
        "unavailable" | "command_unavailable" => "It couldn't be taken right now. Nothing ran.",
        "command_outcome_unknown" => {
            "No answer came back, so it may have run. Try again checks without running it twice."
        }
        "unknown_command" => "This command isn't offered anymore.",
        "unknown_subject" => "This chat isn't known to it.",
        "caller_not_admitted" => "This app may not run commands.",
        "invalid_params" => "It refused what was sent.",
        "command_reply_invalid" => "It answered in a form this app can't read.",
        _ => "It refused this.",
    }
}

/// One subject lookup, bound to the chat's readiness when it began.
#[derive(Clone, Debug)]
pub struct SubjectRead {
    pub chat: super::transcript::Key,
    pub readable: Readable,
    pub number: u64,
}

#[derive(Debug)]
pub struct ChatSubject {
    pub chat: super::transcript::Key,
    pub readable: Readable,
    /// None before an answer; Some(None) means no commands for this chat.
    pub subject: Option<Option<SessionRef>>,
    pub failed: Option<Failure>,
    loading: bool,
    number: u64,
    retry_at: Option<Instant>,
}

#[derive(Debug)]
pub struct CommandList {
    pub subject: Subject,
    /// A failed read leaves the last successful list intact, including an empty one.
    pub reply: Option<ListReply>,
    pub failed: Option<Failure>,
    loading: bool,
    retry_at: Option<Instant>,
    /// Read again at the next chance while the last list stays shown: a module
    /// can start offering commands, or stop, between two openings.
    stale: bool,
}

#[derive(Clone, Debug)]
pub struct PreviewRead {
    pub params: AppPreviewRequest,
    pub number: u64,
    revision: u64,
}

#[derive(Debug)]
pub struct CommandPreview {
    pub params: AppPreviewRequest,
    pub reply: Option<Preview>,
    pub failed: Option<Failure>,
    pub loading: bool,
    pub dirty: bool,
    started: Instant,
    requested: u64,
    applied: u64,
    revision: u64,
}

impl CommandPreview {
    /// When the last read of this preview went out.
    pub fn started(&self) -> Instant {
        self.started
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttemptState {
    Waiting,
    Answered(RunReply),
    Refused {
        failure: Failure,
        /// The run may have happened, so only this very request, under its
        /// own id, may be sent again.
        try_again: bool,
    },
    Stale,
    /// The module answered `not_ready`: nothing ran and nothing is wrong, it
    /// just couldn't start yet. As after [`AttemptState::Stale`], the preview is
    /// read again and the next press runs it.
    NotReady,
}

#[derive(Clone, Debug)]
pub struct Attempt {
    pub request: AppRunRequest,
    pub state: AttemptState,
    /// Whether an answer to it was ever lost. From then on it keeps its id
    /// until it is answered: `command_unavailable` and `unavailable` prove
    /// that nothing ran, but only of the try they answer.
    lost: bool,
}

#[derive(Default)]
pub struct Commands {
    pub subjects: Vec<ChatSubject>,
    pub lists: Vec<CommandList>,
    pub previews: Vec<CommandPreview>,
    pub attempts: Vec<Attempt>,
    number: u64,
}

impl Commands {
    /// Previews name the subject returned by a chat's details read, not the
    /// local window that showed it. Use that details read to recover the chat.
    pub fn chat_for_subject(&self, subject: &Subject) -> Option<&super::transcript::Key> {
        self.subjects.iter().find_map(|known| {
            let session = known.subject.as_ref()?.as_ref()?;
            (Subject::session(session.clone()) == *subject).then_some(&known.chat)
        })
    }

    /// A preview from an earlier holder cannot authorize a command here.
    pub fn forget_chat(&mut self, chat: &super::transcript::Key) {
        let subject = self
            .subjects
            .iter()
            .find(|row| row.chat == *chat)
            .and_then(|row| row.subject.as_ref()?.as_ref())
            .map(|session| Subject::session(session.clone()));
        self.subjects.retain(|row| row.chat != *chat);
        if let Some(subject) = subject {
            self.lists.retain(|list| list.subject != subject);
            self.previews
                .retain(|preview| preview.params.subject != subject);
            self.attempts
                .retain(|attempt| attempt.request.subject != subject);
        }
    }

    pub fn subject(
        &self,
        chat: &super::transcript::Key,
        readable: Readable,
    ) -> Option<&SessionRef> {
        if readable != Readable::Ready {
            return None;
        }
        self.subjects
            .iter()
            .find(|s| &s.chat == chat && s.readable == readable)?
            .subject
            .as_ref()?
            .as_ref()
    }

    /// A draw may ask repeatedly: only begin records that a read actually started.
    pub fn subject_request(
        &self,
        chat: &super::transcript::Key,
        readable: Readable,
        now: Instant,
    ) -> Option<SubjectRead> {
        if readable != Readable::Ready {
            return None;
        }
        if self.subjects.iter().any(|s| {
            &s.chat == chat
                && s.readable == readable
                && (s.loading || s.subject.is_some() || s.retry_at.is_some_and(|at| now < at))
        }) {
            return None;
        }
        Some(SubjectRead {
            chat: chat.clone(),
            readable,
            number: self.number + 1,
        })
    }

    /// Discards a subject learned under a different readiness, so late replies
    /// cannot enable commands on a chat whose runner cannot be read.
    pub fn set_readable(&mut self, chat: &super::transcript::Key, readable: Readable) {
        self.subjects
            .retain(|s| &s.chat != chat || s.readable == readable);
    }

    pub fn begin_subject(&mut self, read: &SubjectRead) {
        self.number = read.number;
        if let Some(held) = self
            .subjects
            .iter_mut()
            .find(|s| s.chat == read.chat && s.readable == read.readable)
        {
            held.loading = true;
            held.number = read.number;
            return;
        }
        self.subjects.retain(|s| s.chat != read.chat);
        self.subjects.push(ChatSubject {
            chat: read.chat.clone(),
            readable: read.readable,
            subject: None,
            failed: None,
            loading: true,
            number: read.number,
            retry_at: None,
        });
    }

    pub fn apply_subject(
        &mut self,
        read: &SubjectRead,
        result: Result<Option<SessionRef>, Failure>,
        now: Instant,
    ) {
        let Some(held) = self.subjects.iter_mut().find(|s| {
            s.chat == read.chat && s.readable == read.readable && s.number == read.number
        }) else {
            return;
        };
        held.loading = false;
        match result {
            Ok(subject) => {
                held.subject = Some(subject);
                held.failed = None;
            }
            Err(failure) => {
                // A refusal provides no session reference to derive from the chat key.
                if matches!(failure, Failure::Refused(_)) {
                    held.subject = Some(None);
                }
                held.retry_at = Some(now + Duration::from_secs(2));
                held.failed = Some(failure);
            }
        }
    }

    pub fn list(&self, subject: &Subject) -> Option<&CommandList> {
        self.lists.iter().find(|l| &l.subject == subject)
    }

    pub fn list_request(&self, subject: &Subject, now: Instant) -> Option<ListRequest> {
        if self.list(subject).is_some_and(|l| {
            l.loading
                || (l.reply.is_some() && l.failed.is_none() && !l.stale)
                || l.retry_at.is_some_and(|at| now < at)
        }) {
            return None;
        }
        Some(ListRequest::new(subject.clone()))
    }

    pub fn begin_list(&mut self, request: &ListRequest) {
        if let Some(list) = self.lists.iter_mut().find(|l| l.subject == request.subject) {
            list.loading = true;
        } else {
            self.lists.push(CommandList {
                subject: request.subject.clone(),
                reply: None,
                failed: None,
                loading: true,
                retry_at: None,
                stale: false,
            });
        }
    }

    pub fn apply_list(
        &mut self,
        request: &ListRequest,
        result: Result<ListReply, Failure>,
        now: Instant,
    ) {
        let Some(list) = self.lists.iter_mut().find(|l| l.subject == request.subject) else {
            return;
        };
        list.loading = false;
        match result {
            Ok(reply) => {
                list.reply = Some(reply);
                list.failed = None;
                list.retry_at = None;
                list.stale = false;
            }
            Err(failure) => {
                list.failed = Some(failure);
                list.retry_at = Some(now + Duration::from_secs(2));
            }
        }
    }

    /// Marks `subject`'s list to be read again, as the palette does each time
    /// it opens, keeping the last one shown meanwhile.
    pub fn refresh_list(&mut self, subject: &Subject) {
        if let Some(list) = self.lists.iter_mut().find(|l| &l.subject == subject) {
            list.stale = true;
        }
    }

    pub fn preview(&self, params: &AppPreviewRequest) -> Option<&CommandPreview> {
        self.previews.iter().find(|p| &p.params == params)
    }

    /// Call only for visible commands in an active window. A preview is read
    /// when none is held, when the chat changed since ([`Self::invalidate`]),
    /// or [`PREVIEW_RETRY`] after a failure; never just because time passed.
    /// The limit is shared by argument variants so editing an argument cannot
    /// flood the same command.
    pub fn preview_request(&self, params: &AppPreviewRequest, now: Instant) -> Option<PreviewRead> {
        if let Some(held) = self.preview(params) {
            let due = if held.failed.is_some() {
                now.saturating_duration_since(held.started) >= PREVIEW_RETRY
            } else {
                held.reply.is_none() || held.dirty
            };
            if !due {
                return None;
            }
        }
        if self.previews.iter().any(|p| {
            p.params.subject == params.subject
                && p.params.module == params.module
                && p.params.id == params.id
                && now.saturating_duration_since(p.started) < PREVIEW_INTERVAL
        }) {
            return None;
        }
        Some(self.visible_preview_read(params))
    }

    /// A caller that tracks control visibility can read once on entry (or
    /// after a stale run), without the chat palette's time-based throttling.
    pub fn visible_preview_read(&self, params: &AppPreviewRequest) -> PreviewRead {
        PreviewRead {
            params: params.clone(),
            number: self.number + 1,
            revision: self.preview(params).map_or(0, |p| p.revision),
        }
    }

    pub fn begin_preview(&mut self, read: &PreviewRead, now: Instant) {
        self.number = read.number;
        if let Some(preview) = self.previews.iter_mut().find(|p| p.params == read.params) {
            preview.started = now;
            preview.requested = read.number;
            preview.loading = true;
        } else {
            self.previews.push(CommandPreview {
                params: read.params.clone(),
                reply: None,
                failed: None,
                loading: true,
                dirty: false,
                started: now,
                requested: read.number,
                applied: 0,
                revision: read.revision,
            });
        }
    }

    pub fn apply_preview(&mut self, read: &PreviewRead, result: Result<Preview, Failure>) {
        let Some(preview) = self.previews.iter_mut().find(|p| p.params == read.params) else {
            return;
        };
        if read.number < preview.applied {
            return;
        }
        preview.applied = read.number;
        preview.loading = read.number < preview.requested;
        match result {
            Ok(reply) => {
                preview.reply = Some(reply);
                preview.failed = None;
                preview.dirty = read.revision != preview.revision;
            }
            Err(failure) => preview.failed = Some(failure),
        }
    }

    /// A chat change voids a held version for running, but not for display.
    pub fn invalidate(&mut self, subject: &Subject) {
        for preview in self
            .previews
            .iter_mut()
            .filter(|p| &p.params.subject == subject)
        {
            preview.revision += 1;
            preview.dirty = true;
        }
    }

    pub fn listed_command(&self, params: &AppPreviewRequest) -> Option<&Command> {
        self.list(&params.subject)?
            .reply
            .as_ref()?
            .commands
            .iter()
            .find(|c| c.module == params.module && c.command.id == params.id)
            .map(|c| &c.command)
    }

    /// The version a new press may confirm. Unsettled attempts must be tried
    /// again under their old id rather than accidentally running twice.
    pub fn runnable(&self, params: &AppPreviewRequest) -> Option<&Preview> {
        let command = self.listed_command(params)?;
        if !command.offers_run()
            || self.attempts.iter().any(|a| {
                matches!(
                    a.state,
                    AttemptState::Waiting
                        | AttemptState::Refused {
                            try_again: true,
                            ..
                        }
                ) && a.request.subject == params.subject
                    && a.request.module == params.module
                    && a.request.id == params.id
            })
        {
            return None;
        }
        let held = self.preview(params)?;
        let preview = held.reply.as_ref()?;
        if held.dirty || !preview.available {
            return None;
        }
        params.check(command).ok()?;
        cortexkit_role_user_commands::validate_version(&preview.version).then_some(preview)
    }

    pub fn run_request(&self, params: &AppPreviewRequest) -> Option<AppRunRequest> {
        let preview = self.runnable(params)?;
        Some(AppRunRequest::new(
            params.clone(),
            &preview.version,
            super::attempt().1,
        ))
    }

    pub fn attempt(&self, id: &str) -> Option<&Attempt> {
        self.attempts.iter().find(|a| a.request.request_id == id)
    }

    /// There is no timer or background path to a retry: only another person press.
    pub fn try_again_request(&self, id: &str) -> Option<AppRunRequest> {
        let attempt = self.attempt(id)?;
        matches!(
            attempt.state,
            AttemptState::Refused {
                try_again: true,
                ..
            }
        )
        .then(|| attempt.request.clone())
    }

    pub fn begin_run(&mut self, request: &AppRunRequest) {
        if let Some(attempt) = self
            .attempts
            .iter_mut()
            .find(|a| a.request.request_id == request.request_id)
        {
            attempt.state = AttemptState::Waiting;
        } else {
            self.attempts.push(Attempt {
                request: request.clone(),
                state: AttemptState::Waiting,
                lost: false,
            });
        }
    }

    pub fn apply_run(&mut self, id: &str, result: Result<RunReply, Failure>) {
        if let Some(subject) = self.record_run_reply(id, result) {
            self.invalidate(&subject);
        }
    }

    /// An inline control refreshes only the preview it submitted, not every
    /// other visible command for the same subject.
    pub fn apply_inline_run(
        &mut self,
        id: &str,
        shown: Option<&AppPreviewRequest>,
        result: Result<RunReply, Failure>,
    ) {
        if self.record_run_reply(id, result).is_some()
            && let Some(preview) = self.previews.iter_mut().find(|p| Some(&p.params) == shown)
        {
            preview.revision += 1;
            preview.dirty = true;
        }
    }

    fn record_run_reply(&mut self, id: &str, result: Result<RunReply, Failure>) -> Option<Subject> {
        let attempt = self
            .attempts
            .iter_mut()
            .find(|a| a.request.request_id == id && a.state == AttemptState::Waiting)?;
        let stale = matches!(&result, Ok(reply) if reply.outcome == "preview_stale")
            || matches!(&result, Err(f) if f.code() == Some("preview_stale"));
        let not_ready = matches!(&result, Ok(reply) if reply.outcome == "not_ready");
        attempt.state = if stale {
            AttemptState::Stale
        } else if not_ready {
            AttemptState::NotReady
        } else {
            match result {
                Ok(reply) => AttemptState::Answered(reply),
                Err(failure) => {
                    attempt.lost |= failure.outcome_unknown();
                    let try_again = attempt.lost && failure.leaves_open();
                    AttemptState::Refused {
                        failure: if try_again && !failure.outcome_unknown() {
                            // What this try says about itself doesn't hold
                            // for the one that was lost.
                            Failure::Call {
                                message: format!("lost before, and now: {failure:?}"),
                                outcome_unknown: true,
                            }
                        } else {
                            failure
                        },
                        try_again,
                    }
                }
            }
        };
        (stale || not_ready).then(|| attempt.request.subject.clone())
    }
}

/// A `commands.list` answer, read command by command: one this app can't
/// read, such as one for a subject kind newer than it, is left out and
/// logged, and the rest still show.
pub fn decode_list(body: &[u8]) -> Result<ListReply, Failure> {
    #[derive(serde::Deserialize)]
    struct Rows {
        commands: Vec<Value>,
    }
    let rows: Rows = decode(body)?;
    let commands = rows
        .commands
        .into_iter()
        .filter_map(|row| match serde_json::from_value::<ListedCommand>(row) {
            Ok(command) => Some(command),
            Err(error) => {
                crate::log_line!("commands: left out a command this app can't read: {error}");
                None
            }
        })
        .collect();
    Ok(ListReply::new(commands))
}

/// The commands for `request`'s subject; see [`decode_list`].
pub async fn fetch_list(
    consumer: &subc_client_rs::SubcConsumer,
    request: &ListRequest,
) -> Result<ListReply, Failure> {
    decode_list(&send(consumer, Op::OccipitalCommandsList, request).await?)
}

pub async fn fetch<T: DeserializeOwned>(
    consumer: &subc_client_rs::SubcConsumer,
    op: Op,
    params: &impl serde::Serialize,
) -> Result<T, Failure> {
    decode(&send(consumer, op, params).await?)
}

/// One call. A run is sent once: the shared call path sends a request again
/// only on Prefrontal's `store_busy`, which says nothing ran, and a run goes
/// to Occipital. A run may wait up to five minutes on its module's own
/// approval, so it gets [`RUN_TIMEOUT`].
async fn send(
    consumer: &subc_client_rs::SubcConsumer,
    op: Op,
    params: &impl serde::Serialize,
) -> Result<Vec<u8>, Failure> {
    let (target, identity, body) = super::request(op, params);
    let mut options = super::call_options();
    if op == Op::OccipitalCommandsRun {
        options.timeout = RUN_TIMEOUT;
    }
    super::call(consumer, target, identity, body, options)
        .await
        .map_err(Failure::from_call)
}

pub async fn fetch_subject(
    conn: &super::conn::Conn,
    read: &SubjectRead,
) -> Result<Option<SessionRef>, Failure> {
    let params = details_request(&read.chat.1, &read.chat.0);
    let bytes = conn
        .call(Op::OccipitalSessionDetails, &params, super::call_options())
        .await
        .map_err(Failure::from_call)?;
    decode_subject(&bytes)
}

#[cfg(test)]
mod tests {
    /// A command this app can't read, here one for a subject kind newer than
    /// it, leaves the list without it rather than failing the whole list.
    #[test]
    fn a_command_this_app_cant_read_is_left_out_of_the_list() {
        let mut body: Value = serde_json::from_slice(&sample("05-list-opencode2.json")).unwrap();
        let commands = body["result"]["commands"].as_array_mut().unwrap();
        let count = commands.len();
        assert!(count > 1, "the sample lists several commands");
        let mut newer = commands[0].clone();
        // A kind no released user-commands version names, so the crate's
        // own list type refuses it whatever version the app is on.
        newer["command"]["subject"] = json!("galaxy");
        commands.push(newer);
        let bytes = serde_json::to_vec(&body).unwrap();
        assert!(
            decode::<ListReply>(&bytes).is_err(),
            "the crate's own type refuses the whole list"
        );
        let list = decode_list(&bytes).expect("the readable commands");
        assert_eq!(list.commands.len(), count);
    }

    use super::*;

    /// Occipital's two tagged recordings of the commands calls it passes on
    /// to Magic Context, each a request file beside its reply. v1 was taken
    /// against Magic Context's first build. It also holds the same calls made
    /// from the phone through Callosum (the `phone-*` files) and a flush
    /// preview that can't run because every queued drop is still in recent
    /// work. v2 was taken against the build whose preview versions leave out
    /// token counts. The desktop's own calls are tested against both.
    const SETS: [&str; 2] = ["phone-commands-v1", "phone-commands-v2"];

    fn sample_in(set: &str, name: &str) -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(set)
                .join(name),
        )
        .unwrap()
    }

    /// The phone's calls (`phone-*`) were recorded only into v1.
    fn phone(set: &str, stem: &str) -> bool {
        set == SETS[0] || !stem.starts_with("phone-")
    }

    fn sample(name: &str) -> Vec<u8> {
        sample_in(SETS[0], name)
    }

    fn value_in(set: &str, name: &str) -> Value {
        serde_json::from_slice(&sample_in(set, name)).unwrap()
    }

    fn subject() -> Subject {
        Subject::session(
            decode_subject(&sample("02-details-opencode2.json"))
                .unwrap()
                .unwrap(),
        )
    }

    fn params() -> AppPreviewRequest {
        AppPreviewRequest::new("magic-context", "flush", subject(), serde_json::Map::new())
    }

    fn ready() -> (Commands, AppPreviewRequest, Instant) {
        let mut all = Commands::default();
        let params = params();
        let now = Instant::now();
        let list = ListRequest::new(subject());
        all.begin_list(&list);
        all.apply_list(&list, decode(&sample("05-list-opencode2.json")), now);
        let read = all.preview_request(&params, now).unwrap();
        all.begin_preview(&read, now);
        all.apply_preview(&read, Ok(Preview::new("v1", true)));
        (all, params, now)
    }

    fn refused(code: &str) -> Failure {
        Failure::Refused(ErrorBody::new(code, "refused"))
    }

    fn assert_request(set: &str, op: Op, params: &impl serde::Serialize, file: &str) {
        let (target, _, body) = super::super::request(op, params);
        assert_eq!(op.module(), "occipital");
        assert!(matches!(
            target,
            subc_protocol::RouteTarget::ManagementSurface { .. }
        ));
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            value_in(set, file)
        );
    }

    #[test]
    fn tagged_desktop_requests_and_subjects_are_verbatim() {
        for set in SETS {
            for stem in ["01-details-broca", "02-details-opencode2", "03-details-pi"] {
                let request = value_in(set, &format!("{stem}.request.json"));
                let p = &request["params"];
                assert_request(
                    set,
                    Op::OccipitalSessionDetails,
                    &details_request(
                        p["session"].as_str().unwrap(),
                        p["harness"].as_str().unwrap(),
                    ),
                    &format!("{stem}.request.json"),
                );
                let triple = decode_subject(&sample_in(set, &format!("{stem}.json")))
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    serde_json::to_value(triple).unwrap(),
                    value_in(set, &format!("{stem}.json"))["result"]["subject"]
                );
            }
            assert_request(
                set,
                Op::OccipitalCommandsList,
                &ListRequest::new(subject()),
                "05-list-opencode2.request.json",
            );
            assert_request(
                set,
                Op::OccipitalCommandsPreview,
                &params(),
                "06-preview-flush.request.json",
            );
            let unknown = AppPreviewRequest::new(
                "no-such-module",
                "flush",
                subject(),
                serde_json::Map::new(),
            );
            assert_request(
                set,
                Op::OccipitalCommandsPreview,
                &unknown,
                "09-unknown-module.request.json",
            );
            let stale = value_in(set, "08-run-flush-stale.request.json");
            let run = AppRunRequest::new(
                params(),
                stale["params"]["preview_version"].as_str().unwrap(),
                stale["params"]["request_id"].as_str().unwrap(),
            );
            assert_request(
                set,
                Op::OccipitalCommandsRun,
                &run,
                "08-run-flush-stale.request.json",
            );
            let preview: Preview =
                decode(&sample_in(set, "10-preview-flush-available.json")).unwrap();
            let scheduled = value_in(set, "11-run-flush-scheduled.request.json");
            let triple = scheduled["params"]["subject"].clone();
            let p = AppPreviewRequest::new(
                "magic-context",
                "flush",
                serde_json::from_value(triple).unwrap(),
                serde_json::Map::new(),
            );
            let run = AppRunRequest::new(
                p,
                preview.version,
                scheduled["params"]["request_id"].as_str().unwrap(),
            );
            assert_request(
                set,
                Op::OccipitalCommandsRun,
                &run,
                "11-run-flush-scheduled.request.json",
            );
            assert_request(
                set,
                Op::OccipitalCommandsRun,
                &run,
                "12-run-flush-repeat.request.json",
            );
        }
    }

    #[test]
    fn every_tagged_reply_decodes_in_its_live_envelope() {
        for set in SETS {
            for stem in [
                "01-details-broca",
                "02-details-opencode2",
                "03-details-pi",
                "phone-01-details",
            ]
            .into_iter()
            .filter(|stem| phone(set, stem))
            {
                assert!(
                    decode_subject(&sample_in(set, &format!("{stem}.json")))
                        .unwrap()
                        .is_some()
                );
            }
            for (stem, code) in [
                ("04-details-opencode1", "invalid_request"),
                ("09-unknown-module", "unknown_command"),
            ] {
                assert_eq!(
                    decode::<Value>(&sample_in(set, &format!("{stem}.json")))
                        .unwrap_err()
                        .code(),
                    Some(code)
                );
            }
            for stem in ["05-list-opencode2", "phone-02-list"]
                .into_iter()
                .filter(|stem| phone(set, stem))
            {
                assert_eq!(
                    decode::<ListReply>(&sample_in(set, &format!("{stem}.json")))
                        .unwrap()
                        .commands
                        .len(),
                    2
                );
            }
            for stem in [
                "06-preview-flush",
                "07-preview-status",
                "10-preview-flush-available",
                "phone-03-preview-flush",
                "phone-04-preview-status",
            ]
            .into_iter()
            .filter(|stem| phone(set, stem))
            {
                let preview: Preview = decode(&sample_in(set, &format!("{stem}.json"))).unwrap();
                assert!(!preview.version.is_empty());
            }
            for (stem, outcome) in [
                ("08-run-flush-stale", "preview_stale"),
                ("11-run-flush-scheduled", "scheduled"),
                ("12-run-flush-repeat", "scheduled"),
            ] {
                assert_eq!(
                    decode::<RunReply>(&sample_in(set, &format!("{stem}.json")))
                        .unwrap()
                        .outcome,
                    outcome
                );
            }
            assert_eq!(
                sample_in(set, "11-run-flush-scheduled.json"),
                sample_in(set, "12-run-flush-repeat.json")
            );
            assert_eq!(decode_subject(br#"{"result":{"usage":{}}}"#).unwrap(), None);
            assert!(matches!(
                decode::<Preview>(br#"{"version":"bare","available":true}"#),
                Err(Failure::Invalid(_))
            ));
        }
    }

    /// Occipital's third recording: AFT's status on an OpenCode 2 and a Broca
    /// chat, and Magic Context's Summarize history (`wrapup`), the first
    /// command with a setting. Its request carries the setting the person
    /// chose, and each command's list entry names the setting the sheet asks
    /// for. The two "not here" answers read in the app's own words.
    #[test]
    fn third_recording_reads_settings_and_not_here_answers() {
        const SET: &str = "phone-commands-v3";
        for stem in ["01-list-opencode2", "02-list-broca"] {
            let list = decode_list(&sample_in(SET, &format!("{stem}.json"))).unwrap();
            let ids: Vec<_> = list
                .commands
                .iter()
                .map(|listed| (listed.module.as_str(), listed.command.id.as_str()))
                .collect();
            assert_eq!(
                ids,
                [
                    ("aft", "status"),
                    ("magic-context", "flush"),
                    ("magic-context", "status"),
                    ("magic-context", "wrapup"),
                ]
            );
            let wrapup = &list.commands[3].command;
            assert_eq!(confirmation(wrapup), Confirmation::Hold);
            let [setting] = wrapup.args.as_slice() else {
                panic!("one setting: {:?}", wrapup.args);
            };
            assert_eq!(
                (
                    setting.key.as_str(),
                    setting.label.as_str(),
                    &setting.default
                ),
                (
                    "messages_to_keep",
                    "Keep the newest N messages",
                    &Some(json!(20))
                )
            );
            assert_eq!(confirmation(&list.commands[0].command), Confirmation::NoRun);
        }
        // The preview request carries the setting exactly as recorded.
        let request = value_in(SET, "06-preview-wrapup-opencode2.request.json");
        let params: AppPreviewRequest = serde_json::from_value(request["params"].clone()).unwrap();
        assert_eq!(params.args.get("messages_to_keep"), Some(&json!(20)));
        assert_request(
            SET,
            Op::OccipitalCommandsPreview,
            &params,
            "06-preview-wrapup-opencode2.request.json",
        );
        for stem in [
            "03-preview-aft-status-opencode2",
            "04-preview-aft-status-broca",
            "06-preview-wrapup-opencode2",
        ] {
            let preview: Preview = decode(&sample_in(SET, &format!("{stem}.json"))).unwrap();
            assert!(preview.available, "{stem}");
            assert!(
                preview.facts.is_some_and(|facts| !facts.is_empty()),
                "{stem}"
            );
        }
        for (stem, words) in [
            (
                "05-preview-aft-status-not-bound",
                "This chat has no project for it to read.",
            ),
            (
                "07-preview-wrapup-not-managed",
                "Not managed for this chat.",
            ),
        ] {
            let preview: Preview = decode(&sample_in(SET, &format!("{stem}.json"))).unwrap();
            assert!(!preview.available, "{stem}");
            assert_eq!(reason_words(preview.reason.as_deref().unwrap()), words);
        }
    }

    /// The settings of Magic Context's "Edit project memory" and "Run dreamer
    /// task now", as its tagged commands declare them.
    fn memory_edit_args() -> Vec<Arg> {
        serde_json::from_value(json!([
            {"key": "id", "kind": "number", "label": "Memory id"},
            {"default": "", "key": "content", "kind": "text", "label": "New text (empty keeps it)"},
            {"default": "keep", "key": "category", "kind": "choice", "label": "Category",
             "options": [{"label": "Keep current", "value": "keep"}, {"label": "Naming", "value": "swe:naming"}]},
            {"default": -1, "key": "importance", "kind": "number", "label": "Importance 0-100 (-1 keeps it)"},
            {"key": "verbose", "kind": "toggle", "label": "Verbose"}
        ]))
        .unwrap()
    }

    /// A setting left at its default isn't sent, so the module applies it
    /// and the sheet shares the lists' preview; a changed one is sent as its
    /// kind; a setting with no default must be given before anything is
    /// asked; and a value not of its kind is caught here, never sent.
    #[test]
    fn settings_send_only_what_differs_from_the_defaults() {
        let list = decode_list(&sample_in("phone-commands-v3", "01-list-opencode2.json")).unwrap();
        let wrapup = &list.commands[3].command.args;
        let opened: Vec<_> = wrapup.iter().map(given_default).collect();
        assert_eq!(opened, [Given::Typed("20".into())]);
        assert_eq!(settings(wrapup, &opened), Ok(serde_json::Map::new()));
        let typed = |text: &str| settings(wrapup, &[Given::Typed(text.into())]);
        assert_eq!(typed("50").unwrap()["messages_to_keep"], json!(50));
        assert_eq!(typed(" 20.0 "), Ok(serde_json::Map::new()));
        assert_eq!(typed(""), Ok(serde_json::Map::new()));
        assert_eq!(typed("2.5").unwrap()["messages_to_keep"], json!(2.5));
        for bad in ["2o", "inf", "NaN"] {
            assert_eq!(
                typed(bad),
                Err(Unready::Wrong {
                    key: "messages_to_keep".into(),
                    words: "Type a number"
                }),
                "{bad}"
            );
        }

        let args = memory_edit_args();
        let mut given: Vec<_> = args.iter().map(given_default).collect();
        let needed = settings(&args, &given).unwrap_err();
        assert_eq!(
            needed.words(),
            "Fill in \u{201c}Memory id\u{201d} to see what this would do."
        );
        given[0] = Given::Typed("482".into());
        // A switch always holds a value, so it is sent even with no default.
        assert_eq!(
            Value::Object(settings(&args, &given).unwrap()),
            json!({"id": 482, "verbose": false})
        );
        given[1] = Given::Typed("New words".into());
        given[2] = Given::Choice(Some("swe:naming".into()));
        given[3] = Given::Typed("80".into());
        assert_eq!(
            Value::Object(settings(&args, &given).unwrap()),
            json!({"id": 482, "content": "New words", "category": "swe:naming", "importance": 80, "verbose": false})
        );
        given[1] = Given::Typed("x".repeat(2001));
        assert!(matches!(
            settings(&args, &given),
            Err(Unready::Wrong { key, .. }) if key == "content"
        ));

        let task: Vec<Arg> =
            serde_json::from_value(json!([{"key": "task", "kind": "choice", "label": "Task",
            "options": [{"label": "Classify memories", "value": "classify-memories"}]}]))
            .unwrap();
        let opened: Vec<_> = task.iter().map(given_default).collect();
        assert_eq!(
            settings(&task, &opened).unwrap_err().words(),
            "Choose \u{201c}Task\u{201d} to see what this would do."
        );
    }

    #[test]
    fn only_occipital_chats_get_subjects_and_refusals_never_invent_one() {
        let mut all = Commands::default();
        let now = Instant::now();
        let chat = ("opencode".into(), "session".into());
        assert!(
            all.subject_request(&chat, Readable::Unrecorded, now)
                .is_none()
        );
        assert!(
            all.subject_request(&chat, Readable::Unsupported, now)
                .is_none()
        );
        let read = all.subject_request(&chat, Readable::Ready, now).unwrap();
        assert_eq!(
            all.subject_request(&chat, Readable::Ready, now)
                .unwrap()
                .number,
            read.number
        );
        assert!(all.subjects.is_empty());
        all.begin_subject(&read);
        assert!(all.subject_request(&chat, Readable::Ready, now).is_none());
        all.apply_subject(
            &read,
            decode_subject(&sample("04-details-opencode1.json")),
            now,
        );
        assert_eq!(all.subjects[0].subject, Some(None));
        assert!(all.subject(&chat, Readable::Ready).is_none());
        assert!(
            all.subject_request(&chat, Readable::Ready, now + Duration::from_secs(3))
                .is_none()
        );
        all.set_readable(&chat, Readable::Unrecorded);
        all.apply_subject(
            &read,
            Ok(Some(SessionRef::new("wrong", "wrong", "wrong"))),
            now,
        );
        assert!(all.subjects.is_empty());
    }

    #[test]
    fn list_failure_keeps_last_good_and_empty_is_not_never_read() {
        let mut all = Commands::default();
        let now = Instant::now();
        let read = all.list_request(&subject(), now).unwrap();
        assert!(all.lists.is_empty());
        all.begin_list(&read);
        assert!(all.list(&subject()).unwrap().reply.is_none());
        all.apply_list(&read, Ok(ListReply::new(vec![])), now);
        assert_eq!(
            all.list(&subject())
                .unwrap()
                .reply
                .as_ref()
                .unwrap()
                .commands
                .len(),
            0
        );
        all.begin_list(&read);
        all.apply_list(&read, Err(refused("unavailable")), now);
        assert_eq!(
            all.list(&subject())
                .unwrap()
                .reply
                .as_ref()
                .unwrap()
                .commands
                .len(),
            0
        );
    }

    #[test]
    fn preview_checks_are_pure_and_rate_limit_is_per_command() {
        let (mut all, params, now) = ready();
        assert!(
            all.preview_request(&params, now + Duration::from_millis(499))
                .is_none()
        );
        let mut changed = params.clone();
        changed.args.insert("different".into(), json!(true));
        assert!(
            all.preview_request(&changed, now + Duration::from_millis(499))
                .is_none()
        );
        let at = now + PREVIEW_INTERVAL;
        // A held, current preview isn't read again just because time passed.
        assert!(all.preview_request(&params, at).is_none());
        all.invalidate(&params.subject);
        let read = all.preview_request(&params, at).unwrap();
        assert_eq!(
            all.preview_request(&params, at).unwrap().number,
            read.number
        );
        assert!(!all.preview(&params).unwrap().loading);
        all.begin_preview(&read, at);
        assert!(all.preview_request(&params, at).is_none());
        assert!(all.preview(&params).unwrap().loading);
        assert_eq!(
            all.preview(&params)
                .unwrap()
                .reply
                .as_ref()
                .unwrap()
                .version,
            "v1"
        );
    }

    #[test]
    fn a_list_is_read_again_on_refresh_and_a_failed_preview_waits_before_its_retry() {
        let (mut all, params, now) = ready();
        assert!(all.list_request(&params.subject, now).is_none());
        all.refresh_list(&params.subject);
        let read = all.list_request(&params.subject, now).unwrap();
        all.begin_list(&read);
        assert!(all.list(&params.subject).unwrap().reply.is_some());
        all.apply_list(&read, Ok(ListReply::new(vec![])), now);
        assert!(all.list_request(&params.subject, now).is_none());

        all.invalidate(&params.subject);
        let read = all
            .preview_request(&params, now + PREVIEW_INTERVAL)
            .unwrap();
        all.begin_preview(&read, now + PREVIEW_INTERVAL);
        all.apply_preview(&read, Err(refused("unavailable")));
        // The failed read left the chat's change unanswered, so the preview is
        // still dirty; only the wait after a failure holds the next read back.
        let failed_at = now + PREVIEW_INTERVAL;
        assert!(all.preview(&params).unwrap().dirty);
        assert!(
            all.preview_request(&params, failed_at + PREVIEW_INTERVAL)
                .is_none()
        );
        assert!(
            all.preview_request(&params, failed_at + PREVIEW_RETRY)
                .is_some()
        );
    }

    #[test]
    fn preview_older_reply_cannot_replace_newer_or_clear_invalidation() {
        let (mut all, params, now) = ready();
        all.invalidate(&params.subject);
        let older = all
            .preview_request(&params, now + PREVIEW_INTERVAL)
            .unwrap();
        all.begin_preview(&older, now + PREVIEW_INTERVAL);
        let newer = all
            .preview_request(&params, now + PREVIEW_INTERVAL * 2)
            .unwrap();
        all.begin_preview(&newer, now + PREVIEW_INTERVAL * 2);
        all.apply_preview(&newer, Ok(Preview::new("newer", true)));
        all.apply_preview(&older, Ok(Preview::new("older", true)));
        assert_eq!(
            all.preview(&params)
                .unwrap()
                .reply
                .as_ref()
                .unwrap()
                .version,
            "newer"
        );
        assert!(!all.preview(&params).unwrap().loading);
        all.invalidate(&params.subject);
        all.apply_preview(&newer, Ok(Preview::new("before-invalidation", true)));
        assert!(all.preview(&params).unwrap().dirty);
        assert!(all.run_request(&params).is_none());
    }

    #[test]
    fn try_again_preserves_the_complete_body_and_request_id() {
        for failure in [
            refused("command_outcome_unknown"),
            Failure::from_call(subc_client_rs::CallError::OutcomeUnknown("lost".into())),
        ] {
            let (mut all, params, _) = ready();
            let run = all.run_request(&params).unwrap();
            assert!(cortexkit_role_user_commands::validate_request_id(
                &run.request_id
            ));
            all.begin_run(&run);
            assert!(all.run_request(&params).is_none());
            assert!(all.try_again_request(&run.request_id).is_none());
            all.apply_run(&run.request_id, Err(failure));
            assert!(all.run_request(&params).is_none());
            let retry = all.try_again_request(&run.request_id).unwrap();
            assert_eq!(retry, run);
            all.begin_run(&retry);
            all.apply_run(&run.request_id, Ok(RunReply::new("scheduled")));
            assert!(
                matches!(all.attempt(&run.request_id).unwrap().state, AttemptState::Answered(ref r) if r.outcome == "scheduled")
            );
            assert!(all.try_again_request(&run.request_id).is_none());
        }
    }

    /// Both codes prove that nothing ran, so the next press is a new
    /// request. After an answer was lost they prove it of the repeat alone:
    /// the first try keeps its id until it is answered.
    #[test]
    fn a_run_that_never_ran_starts_anew_unless_an_answer_to_it_was_lost() {
        for code in ["command_unavailable", "unavailable"] {
            let (mut all, params, _) = ready();
            let first = all.run_request(&params).unwrap();
            all.begin_run(&first);
            all.apply_run(&first.request_id, Err(refused(code)));
            assert!(all.try_again_request(&first.request_id).is_none());
            let second = all.run_request(&params).unwrap();
            assert_ne!(first.request_id, second.request_id, "{code}");

            all.begin_run(&second);
            all.apply_run(&second.request_id, Err(refused("command_outcome_unknown")));
            let not_sent = Failure::Call {
                message: "no link".into(),
                outcome_unknown: false,
            };
            for failure in [refused(code), not_sent] {
                let again = all.try_again_request(&second.request_id).unwrap();
                all.begin_run(&again);
                all.apply_run(&second.request_id, Err(failure));
                assert!(all.run_request(&params).is_none());
                let AttemptState::Refused { failure, try_again } =
                    &all.attempt(&second.request_id).unwrap().state
                else {
                    panic!("still open")
                };
                assert!(try_again);
                assert!(failure.words().starts_with("No answer came back"));
            }
            let again = all.try_again_request(&second.request_id).unwrap();
            assert_eq!(again, second);
            all.begin_run(&again);
            all.apply_run(&second.request_id, Err(refused("invalid_params")));
            assert!(all.try_again_request(&second.request_id).is_none());
            assert!(all.run_request(&params).is_some(), "it was answered");
        }
    }

    #[test]
    fn stale_voids_the_press_and_next_press_uses_new_id_and_version() {
        let (mut all, params, now) = ready();
        let first = all.run_request(&params).unwrap();
        all.begin_run(&first);
        all.apply_run(&first.request_id, Ok(RunReply::new("preview_stale")));
        assert_eq!(
            all.attempt(&first.request_id).unwrap().state,
            AttemptState::Stale
        );
        assert!(all.try_again_request(&first.request_id).is_none());
        assert!(all.run_request(&params).is_none());
        let read = all
            .preview_request(&params, now + PREVIEW_INTERVAL)
            .unwrap();
        all.begin_preview(&read, now + PREVIEW_INTERVAL);
        all.apply_preview(&read, Ok(Preview::new("v2", true)));
        let second = all.run_request(&params).unwrap();
        assert_ne!(first.request_id, second.request_id);
        assert_eq!(second.preview_version, "v2");
        assert_eq!(first.preview_version, "v1");
        assert!(RUN_TIMEOUT > Duration::from_secs(300));
    }

    /// `not_ready` means nothing ran: like a
    /// stale preview, the press is spent, the preview is read again, and the
    /// next press runs under a new id.
    #[test]
    fn not_ready_rereads_the_preview_and_next_press_uses_a_new_id() {
        let (mut all, params, now) = ready();
        let first = all.run_request(&params).unwrap();
        all.begin_run(&first);
        all.apply_run(&first.request_id, Ok(RunReply::new("not_ready")));
        assert_eq!(
            all.attempt(&first.request_id).unwrap().state,
            AttemptState::NotReady
        );
        assert!(all.try_again_request(&first.request_id).is_none());
        assert!(
            all.run_request(&params).is_none(),
            "waits for the new preview"
        );
        let read = all
            .preview_request(&params, now + PREVIEW_INTERVAL)
            .unwrap();
        all.begin_preview(&read, now + PREVIEW_INTERVAL);
        all.apply_preview(&read, Ok(Preview::new("v2", true)));
        let second = all.run_request(&params).unwrap();
        assert_ne!(first.request_id, second.request_id);
    }
    #[test]
    fn confirmation_uses_strictest_effect_and_unknown_effects_never_run() {
        let list: ListReply = decode(&sample("05-list-opencode2.json")).unwrap();
        let mut command = list.commands[0].command.clone();
        assert_eq!(confirmation(&command), Confirmation::Hold);
        assert_eq!(confirmation(&list.commands[1].command), Confirmation::NoRun);
        for (effect, expected) in [
            ("reversible", Confirmation::Press),
            ("ends", Confirmation::Hold),
            ("narrow", Confirmation::Hold),
            ("writes_files", Confirmation::Hold),
            ("context_change", Confirmation::Hold),
            ("spend", Confirmation::Hold),
            ("destroys", Confirmation::HoldThenConfirm),
            ("widen", Confirmation::HoldThenModuleApproval),
            ("unknown", Confirmation::NoRun),
            ("read", Confirmation::NoRun),
        ] {
            command.effects = vec![effect.into()];
            assert_eq!(confirmation(&command), expected, "{effect}");
        }
        command.effects = vec!["widen".into(), "destroys".into(), "reversible".into()];
        assert_eq!(confirmation(&command), Confirmation::HoldThenConfirm);
        let (mut all, params, _) = ready();
        all.lists[0].reply.as_mut().unwrap().commands[0]
            .command
            .effects
            .push("future_effect".into());
        assert!(all.run_request(&params).is_none());
    }

    #[test]
    fn refusal_codes_and_module_detail_survive_without_offering_unsafe_retries() {
        for code in [
            "invalid_params",
            "unknown_command",
            "unknown_subject",
            "caller_not_admitted",
            "command_reply_invalid",
            "command_refused",
            "future_code",
        ] {
            let failure: Failure = decode::<Preview>(&serde_json::to_vec(&json!({"code": code, "message": "no", "detail": {"moduleCode": "future_module_code"}, "future": true})).unwrap()).unwrap_err();
            assert_eq!(failure.code(), Some(code));
            assert!(!failure.outcome_unknown() && !failure.leaves_open());
            let Failure::Refused(body) = failure else {
                panic!("not a refusal")
            };
            assert_eq!(body.detail.unwrap()["moduleCode"], "future_module_code");
        }
    }

    #[test]
    fn module_names_and_effect_words_read_as_words() {
        assert_eq!(module_name("magic-context"), "Context and Memory Manager");
        assert_eq!(module_name("aft"), "Agent Foundational Toolkit");
        assert_eq!(module_name("plexus_watch"), "Plexus Watch");
        assert_eq!(
            effect_words("context_change"),
            Some("Changes what the Fonso works from")
        );
        assert_eq!(effect_words("teleport"), None);
    }

    #[test]
    fn reason_words_name_the_cause_and_unknown_codes_are_generic() {
        for (code, words) in [
            ("nothing_to_land", "Nothing is waiting to land."),
            (
                "queued_in_recent_tail",
                "What's queued is all recent work, which a flush keeps for now.",
            ),
            (
                "thinking_hold",
                "Recent thinking would be lost. This clears after the next turn.",
            ),
            (
                "summary_running",
                "A summary is about to land, and this goes with it.",
            ),
            ("not_managed", "Not managed for this chat."),
            ("not_bound", "This chat has no project for it to read."),
        ] {
            assert_eq!(reason_words(code), words);
        }
        for code in ["thinking_hold", "summary_running", "not_managed"] {
            assert_eq!(
                outcome_words(code),
                format!("{} Nothing ran.", reason_words(code))
            );
        }
        assert_eq!(
            outcome_words("scheduled"),
            "Done. It takes effect on the next request."
        );
        assert_eq!(
            outcome_words("approval_unavailable"),
            "The approval couldn't be shown. Nothing ran."
        );
        assert_eq!(
            outcome_words("approval_busy"),
            "Another approval is waiting. Nothing ran. Try again later."
        );
        assert_eq!(reason_words("future"), "Not available right now.");
        assert_eq!(
            outcome_words("future"),
            "It ended with an answer this app doesn't know."
        );
        assert_eq!(refusal_words("future"), "It refused this.");
        assert_eq!(
            refused("unavailable").words(),
            "It couldn't be taken right now. Nothing ran."
        );
        let unknown = Failure::Call {
            message: "lost".into(),
            outcome_unknown: true,
        };
        assert_eq!(
            unknown.words(),
            "No answer came back, so it may have run. Try again checks without running it twice."
        );
    }
}
