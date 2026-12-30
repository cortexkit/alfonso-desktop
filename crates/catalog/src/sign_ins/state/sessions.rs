mod access_card;
mod other_account;

use std::borrow::Cow;
use std::collections::HashMap;

use subc_client_rs::CallError;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::actions::{has_row_action, refusal};
use super::{Effect, Generation, Input, RowKey, State, WriteBody, WriteId, WriteKind};
use crate::connect::Need;
use crate::gate::{Operation, Refusal as GateRefusal};
use crate::panes::catalog::review::rescope;
use crate::sign_ins::add_permission::ADD_PERMISSION;
use crate::sign_ins::rows::RowAction;
use crate::sign_ins::{PageLink, key_name, sign_in_page, words};
use crate::wire::connect::{Answer, Service};
use crate::wire::connectors::{Kind, LostLogin, RefusalCode, ReplyError};
use crate::wire::login::create::{
    GOOGLE_WORKSPACE, KeyText, Personal, PersonalRefusal, client, eligible_entry, eligible_service,
    personal_need, personal_request, reviewed_scopes,
};
use crate::wire::login::{
    self, AccountId, Event, Failure, Mode, Note, Provider, ProviderMode, Session, Start, server,
};
use crate::wire::projects::review::{Connector as ReviewedConnector, Scope};
use crate::wire::sealed::{LoginSubmission, SecretText};
use crate::wire::{Request, out_of_reach};

pub use access_card::Ending;

pub type Reply<'a> = Result<&'a [u8], &'a CallError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    Escape,
    Panel,
    Row,
    Place,
    Window,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelPhase {
    Starting,
    Live(Mode),
    Failed {
        mode: Option<Mode>,
        key_rejected: bool,
    },
    /// The person signed in with another account than the saved one, so the
    /// vault saved nothing: the panel asks whether to replace the account
    /// ([`Panel::account_question`]).
    AccountChanged,
    UnknownMode,
}

/// A session watch belongs to the exact start that adopted the vault's id.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionWatch {
    start: WriteId,
    session: String,
}

impl SessionWatch {
    pub(super) fn new(start: WriteId, session: String) -> Self {
        Self { start, session }
    }

    pub(super) fn is_for(&self, start: WriteId, session: &str) -> bool {
        self.start == start && self.session == session
    }

    pub fn generation(&self) -> Generation {
        self.start.generation
    }

    pub fn request(&self) -> Request {
        login::watch_request(&self.session)
    }
}

/// The button the person pressed, independent of the provider's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectMethod {
    SignIn,
    AddKey { media: Option<bool> },
}

#[derive(Clone)]
struct NewKey {
    id: String,
    media: Option<bool>,
}

/// How a card's row connects its need.
#[derive(Clone)]
enum Connecting {
    /// The provider's own browser or device sign-in.
    SignIn,
    /// A single key, typed into the vault's own step.
    Key(NewKey),
    /// A new sign-in to the generic MCP server at the need's exact address,
    /// kept under the credential id [`server::new_id`] names for it.
    Server { resource: String, id: String },
}

#[derive(Clone)]
enum Form {
    Row {
        /// Boxed: a row's facts, a synced name's values among them, would
        /// make every other form as large.
        key: Box<RowKey>,
        action: RowAction,
        /// What the installed plugins of the row's service need, with that
        /// service, for a sign-in made again: a plugin installed after it
        /// has none of its permissions yet.
        needed: Option<(&'static str, Vec<String>)>,
    },
    Add {
        entry: Provider,
        /// The id the key or the account is added under: the entry's own,
        /// or the entry's with the name typed into the list's Name field,
        /// as [`key_name::start_id`] builds it.
        id: String,
        /// That name, when one was typed.
        name: Option<String>,
        device: bool,
        account_id: Option<String>,
        /// The person's answer to whether the new key also serves voice and
        /// media; `None` for an entry the vault doesn't ask it for.
        media: Option<bool>,
    },
    Restore(LostLogin),
    /// Keep the card's whole need, reference and server address included,
    /// for matching the open panel to its row, even for browser sign-ins,
    /// which must not send the reference to the vault.
    Connect {
        need: Need,
        how: Connecting,
    },
    /// A card row's saved account signed in to again to allow the plugin
    /// update's new permissions `scopes`, under the row's need. `account`
    /// is the saved sign-in's id.
    ///
    /// An approval card's button makes the same sign-in, for all the
    /// permissions the card lists. `card` is then that card's id, which its
    /// need has as its reference too.
    Rescope {
        need: Need,
        account: String,
        scopes: Vec<Scope>,
        card: Option<String>,
    },
    /// A sign-in made with the person's own OAuth app. It keeps none of the
    /// request it sent, which held the app's secret, so nothing on its panel
    /// can send it again: a new one is reviewed and pressed afresh.
    Personal {
        /// The caller's token for the card or form the sign-in was reviewed
        /// in.
        opening: u64,
        /// The permissions it asked for, for an install card's need.
        scopes: Vec<String>,
        /// The credential id the request named; the vault's done event must
        /// name the same one.
        id: String,
        /// The install card's need, for which the panel answers and ends as
        /// a card's sign-in does. None for Google Workspace added on its
        /// own, which ends in the Sign-ins & keys list as an added account
        /// does.
        need: Option<Need>,
    },
}

impl Form {
    fn row_id(&self) -> Option<&str> {
        match self {
            Self::Row { key, .. } => Some(key.id()),
            Self::Add { .. }
            | Self::Restore(_)
            | Self::Connect { .. }
            | Self::Rescope { .. }
            | Self::Personal { .. } => None,
        }
    }

    /// Whether the form asks for a key rather than a sign-in, known before
    /// the vault answers.
    fn types_key(&self) -> bool {
        match self {
            Self::Row { action, .. } => *action == RowAction::ReplaceKey,
            Self::Add { entry, .. } => entry.mode == ProviderMode::Key,
            Self::Connect { how, .. } => matches!(how, Connecting::Key(_)),
            Self::Restore(_) | Self::Rescope { .. } | Self::Personal { .. } => false,
        }
    }

    /// Whether the sign-in belongs to an install card, which shows its
    /// ending on its own row rather than in the Sign-ins & keys list.
    fn started_on_card(&self) -> bool {
        matches!(
            self,
            Self::Connect { .. } | Self::Rescope { .. } | Self::Personal { need: Some(_), .. }
        )
    }

    /// The `login.start` this form sends; with `replace_account`, one that
    /// may save another account in place of the saved one. None for a form
    /// that sends no such request.
    fn request(&self, replace_account: bool) -> Option<Request> {
        let start = self.start()?;
        if replace_account {
            login::replace_account_request(start)
        } else {
            Some(login::start_request(start))
        }
    }

    /// The sign-in this form starts. None for a generic MCP server's row
    /// whose address can't be used: such a row is never signed in to again
    /// by its id alone.
    fn start(&self) -> Option<Start<'_>> {
        Some(match self {
            Self::Row {
                key,
                needed: Some((provider, scopes)),
                ..
            } => Start::Rescope {
                provider,
                id: key.id(),
                resource: None,
                scopes: scopes.iter().map(String::as_str).collect(),
            },
            Self::Row { key, .. } => match key.server() {
                None => Start::Replace {
                    id: key.id(),
                    synced: key.set().map(|items| login::Synced {
                        provider: key.catalog(),
                        items,
                    }),
                },
                Some(resource) => Start::ReplaceServer {
                    id: key.id(),
                    resource: resource?,
                },
            },
            Self::Add {
                entry,
                id,
                device,
                account_id,
                media,
                ..
            } => Start::Add {
                provider: &entry.provider,
                id,
                device: *device,
                account_id: account_id.as_deref(),
                media: *media,
            },
            Self::Restore(lost) => {
                let sign_in = lost.sign_in.as_ref()?;
                Start::Restore {
                    provider: &sign_in.provider,
                    id: &lost.id,
                    resource: sign_in.resource.as_deref(),
                }
            }
            Self::Connect {
                need,
                how: Connecting::SignIn,
            } => Start::Connect {
                provider: &need.provider,
            },
            Self::Connect {
                need,
                how: Connecting::Key(key),
            } => Start::ConnectKey {
                provider: &need.provider,
                connect_ref: &need.connect_ref,
                id: &key.id,
                media: key.media,
            },
            Self::Connect {
                how: Connecting::Server { resource, id },
                ..
            } => Start::Server { resource, id },
            Self::Rescope {
                need,
                account,
                scopes,
                ..
            } => Start::Rescope {
                provider: &need.provider,
                id: account,
                resource: need.resource.as_deref(),
                scopes: scopes.iter().map(|scope| scope.scope.as_str()).collect(),
            },
            // Its request is built only by the press that reviewed it.
            Self::Personal { .. } => return None,
        })
    }

    fn operation(&self, retry: Option<&str>, name: &str) -> Operation {
        let (target, choice) = match self {
            Self::Rescope {
                account, scopes, ..
            } => {
                let scopes: Vec<&str> = scopes.iter().map(|scope| scope.scope.as_str()).collect();
                let mut operation = rescope::operation(account, &scopes);
                if let Some(retry) = retry {
                    operation.choice = retry.into();
                }
                return operation;
            }
            Self::Row {
                key,
                needed: Some((_, scopes)),
                ..
            } => {
                let scopes: Vec<&str> = scopes.iter().map(String::as_str).collect();
                let mut operation = rescope::operation(key.id(), &scopes);
                operation.choice = retry.unwrap_or(words::SIGN_IN_AGAIN).into();
                return operation;
            }
            Self::Row { key, action, .. } => (
                match key.server().flatten() {
                    Some(resource) => framed(key.id(), resource),
                    None => key.id().into(),
                },
                retry.unwrap_or(if *action == RowAction::SignInAgain {
                    words::SIGN_IN_AGAIN
                } else {
                    "Replace the key"
                }),
            ),
            // The press authorises the exact id the key is added under, so
            // a press for one name never adds the key under another.
            Self::Add { id, .. } => (id.clone(), retry.unwrap_or(name)),
            Self::Restore(lost) => {
                let sign_in = lost.sign_in.as_ref().expect("a restore has a sign-in");
                // A restore is a different press from replacing a saved
                // login, and an absent resource can't stand for a sent one.
                let target = framed(
                    "restore",
                    &serde_json::json!([lost.id, sign_in.provider, sign_in.resource]).to_string(),
                );
                (target, retry.unwrap_or(words::SIGN_IN_AGAIN))
            }
            // A server's name is only for showing: two rows may share one,
            // and a title may arrive later. The press authorises the exact
            // server address in `target` and the button that was pressed.
            Self::Connect {
                how: Connecting::Server { resource, .. },
                ..
            } => (
                framed(server::PROVIDER, resource),
                retry.unwrap_or(crate::connect::SIGN_IN),
            ),
            Self::Connect { need, .. } => (need.provider.clone(), retry.unwrap_or(name)),
            // Never pressed through here: it has no plain request, so a
            // start stops before asking the gate.
            Self::Personal { id, .. } => (id.clone(), retry.unwrap_or(name)),
        };
        Operation {
            kind: "login.start",
            target,
            choice: choice.into(),
        }
    }
}

/// Bind the sign-in press to this exact server. Prefixing the first part
/// with its byte length keeps two different pairs from naming one target.
pub(super) fn framed(first: &str, address: &str) -> String {
    format!("{}:{first}{address}", first.len())
}

/// How a panel's `problem` sentence was worded, kept so a later display
/// name for a server sign-in can be put into the same sentence without
/// touching its session, phase or need.
#[derive(Clone, Copy)]
enum ProblemSource {
    Refusal(RefusalCode),
    Failure { reason: Failure, mode: Mode },
}

impl ProblemSource {
    fn of_write<T>(result: &Result<Result<T, ReplyError>, &CallError>) -> Option<Self> {
        match result {
            Ok(Err(ReplyError::Refused { code, .. })) => Some(Self::Refusal(*code)),
            _ => None,
        }
    }

    fn words(self, provider: &str, name: &str) -> Cow<'static, str> {
        match self {
            Self::Refusal(code) => words::refusal(code, provider, Some(name)),
            Self::Failure { reason, mode } => words::failure(reason, mode, provider),
        }
    }
}

pub struct Panel {
    start: WriteId,
    form: Form,
    name: String,
    provider: String,
    phase: PanelPhase,
    session: Option<Session>,
    completion: Option<WriteId>,
    completion_answered: bool,
    can_retry: bool,
    problem: Option<Cow<'static, str>>,
    problem_source: Option<ProblemSource>,
    secret: Option<SecretText>,
    /// The saved sign-in this one is made again for.
    saved: Option<other_account::Saved>,
    /// The person allowed this very session to replace the saved account.
    replaces_account: bool,
    /// Assigned mail can renew a sign-in, but never replace its account.
    mail: bool,
    question: Option<words::AccountQuestion>,
    /// The person opened the sign-in's page in the browser, or copied its
    /// link for one.
    page_opened: bool,
}

pub enum MailAnswer {
    Mailbox(String),
    AnotherMailbox,
    NoIdentity,
}

impl Panel {
    pub fn id(&self) -> WriteId {
        self.start
    }

    pub fn row_id(&self) -> Option<&str> {
        self.form.row_id()
    }

    pub fn phase(&self) -> &PanelPhase {
        &self.phase
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Whether the sign-in is over without having saved anything, and only its
    /// words are left. It then holds up no other: the next one takes its
    /// place.
    pub fn ended(&self) -> bool {
        matches!(
            self.phase,
            PanelPhase::Failed { .. } | PanelPhase::UnknownMode
        )
    }

    /// Whether the person finishes the sign-in outside the app now: its page
    /// was opened, or it shows a code to type on one.
    pub fn in_browser(&self) -> bool {
        match self.phase {
            PanelPhase::Live(Mode::Device) => self.page_opened || self.device_code().is_some(),
            PanelPhase::Live(Mode::Loopback | Mode::Paste) => self.page_opened,
            _ => false,
        }
    }

    /// Whether this is the step for a key typed here, rather than a sign-in
    /// that goes on in the browser.
    pub fn types_key(&self) -> bool {
        matches!(
            self.phase,
            PanelPhase::Live(Mode::Key)
                | PanelPhase::Failed {
                    key_rejected: true,
                    ..
                }
        ) || self.form.types_key()
    }

    /// The question whether the account the person just used may replace the
    /// saved one, while the panel asks it.
    pub fn account_question(&self) -> Option<&words::AccountQuestion> {
        self.question.as_ref()
    }

    pub fn words(&self) -> Option<words::PanelWords> {
        let mode = match self.phase {
            // The question has its own words.
            PanelPhase::Starting | PanelPhase::AccountChanged => return None,
            PanelPhase::Live(mode) => mode,
            PanelPhase::Failed {
                key_rejected: true, ..
            } => Mode::Key,
            PanelPhase::Failed { .. } | PanelPhase::UnknownMode => Mode::Unknown,
        };
        let mut wording = words::panel(mode, &self.name, &self.provider);
        if matches!(
            self.phase,
            PanelPhase::Failed {
                key_rejected: false,
                ..
            }
        ) && let Some(problem) = &self.problem
        {
            wording.text = problem.clone();
        }
        Some(wording)
    }

    pub fn account_id(&self) -> Option<&str> {
        match &self.form {
            Form::Add { account_id, .. } => account_id.as_deref(),
            Form::Row { .. }
            | Form::Restore(_)
            | Form::Connect { .. }
            | Form::Rescope { .. }
            | Form::Personal { .. } => None,
        }
    }

    /// The card's need, server address included, for a sign-in a card's
    /// Connect row started, or one that adds new permissions to a saved
    /// account from a card's row.
    pub fn connect(&self) -> Option<&Need> {
        match &self.form {
            Form::Connect { need, .. }
            | Form::Rescope { need, .. }
            | Form::Personal {
                need: Some(need), ..
            } => Some(need),
            Form::Row { .. }
            | Form::Add { .. }
            | Form::Restore(_)
            | Form::Personal { need: None, .. } => None,
        }
    }

    /// The caller's token for the card or form a sign-in made with the
    /// person's own OAuth app was reviewed in, so that a card can tell its
    /// own sign-in from another card's with an equal need. None for any
    /// other sign-in.
    pub fn opening(&self) -> Option<u64> {
        match self.form {
            Form::Personal { opening, .. } => Some(opening),
            Form::Row { .. }
            | Form::Add { .. }
            | Form::Restore(_)
            | Form::Connect { .. }
            | Form::Rescope { .. } => None,
        }
    }

    pub fn restores_lost_login(&self) -> bool {
        matches!(self.form, Form::Restore(_))
    }

    pub(super) fn restoring(&self, id: &str) -> bool {
        matches!(&self.form, Form::Restore(lost) if lost.id == id)
    }

    /// Whether the page the vault gave carries the device code in its
    /// address, so opening it is all the person does.
    pub fn code_in_page(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.mode == Mode::Device && session.url_complete.is_some())
    }

    pub fn start_again_label(&self) -> Option<&'static str> {
        match self.phase {
            PanelPhase::Failed { key_rejected, .. } if self.can_retry => {
                Some(if key_rejected || self.row_id().is_none() {
                    words::TRY_AGAIN
                } else {
                    words::SIGN_IN_AGAIN
                })
            }
            _ => None,
        }
    }

    pub fn page(&self) -> Option<PageLink> {
        sign_in_page(self.session.as_ref()?)
    }

    /// Copy the verification page, not a link with the device code embedded,
    /// when the provider supplies both. Other modes need the full sign-in URL.
    pub fn copy_link(&self) -> Option<PageLink> {
        let session = self.session.as_ref()?;
        if session.mode == Mode::Device && session.user_code.is_some() && session.url.is_some() {
            return PageLink::https(session.url.as_deref()?);
        }
        self.page()
    }

    /// Never paint a sign-in URL's query or a completed device link.
    pub fn verification_page(&self) -> Option<&str> {
        let session = self.session.as_ref()?;
        let raw = session.url.as_deref()?;
        (session.mode == Mode::Device && self.copy_link().is_some() && !raw.contains(['?', '#']))
            .then_some(raw)
    }

    pub fn device_code(&self) -> Option<&str> {
        let session = self.session.as_ref()?;
        (session.mode == Mode::Device)
            .then_some(session.user_code.as_deref())
            .flatten()
    }

    pub fn submission(&self) -> Option<LoginSubmission> {
        if self.completion.is_some() {
            return None;
        }
        match self.phase {
            PanelPhase::Live(Mode::Key) => Some(LoginSubmission::Key),
            PanelPhase::Live(Mode::Paste | Mode::Loopback) => Some(LoginSubmission::Callback),
            _ => None,
        }
    }

    pub fn has_secret(&self) -> bool {
        self.secret.as_ref().is_some_and(|text| !text.is_empty())
    }

    fn fail(
        &mut self,
        mode: Option<Mode>,
        key_rejected: bool,
        problem: Cow<'static, str>,
        source: Option<ProblemSource>,
    ) {
        self.phase = PanelPhase::Failed { mode, key_rejected };
        self.session = None;
        self.completion = None;
        self.problem = Some(problem);
        self.problem_source = source;
        self.secret = None;
    }
}

#[derive(Default)]
pub(super) struct Sessions {
    panel: Option<Panel>,
    cancelled: HashMap<WriteId, Form>,
    /// The vault refused the name a key or an account from the Add dialog's
    /// list was to be kept under, until the window takes it to show by the
    /// Name field.
    name_refused: Option<NameRefused>,
    /// The card row's need whose saved account last took a plugin update's
    /// new permissions, with that account's id, until another sign-in
    /// starts or the place closes.
    rescoped: Option<(Need, String)>,
    /// The last sign-in that ended well for each need, until the place
    /// closes.
    granted: Vec<Granted>,
    /// Only the current personal sign-in review may consume a press.
    review: Option<PersonalReview>,
    /// A later review cannot reuse a serial, even across a disconnect.
    reviews: u64,
    /// A panel closed before the vault answered. Do not start a second
    /// personal sign-in until the first answers or its link goes away.
    detached: Option<WriteId>,
    /// The sign-in that ended well last, until the window takes it.
    finished: Option<Finished>,
    /// How the last sign-in an approval card's button started ended, with the
    /// card's id, until the window takes it.
    card_ended: Option<(String, Ending)>,
    /// A sign-in of the list's own ended, or a key was saved with something to
    /// say about it, and the list may not have been in sight since: the row
    /// it opened, or the line that says why it ended, waits for the person.
    unseen: bool,
}

/// A sign-in that ended well, for the need it was started for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Granted {
    need: Need,
    /// The vault id of the account.
    pub account: String,
    /// The permissions it asked for.
    pub scopes: Vec<String>,
    /// It was made again for them, rather than made from the need's own card
    /// with the person's own app.
    pub again: bool,
    /// The number of the last read of the vault's list asked before it
    /// ended.
    read: u64,
}

/// A sign-in or a key the vault says is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    /// The vault id it is kept under.
    pub id: String,
    /// The account, as the provider names it for a person; none for a key.
    pub name: Option<String>,
    /// The service it is for, as the Add dialog names it.
    pub service: String,
    /// The Add dialog started it, rather than a row's Sign in again or a
    /// card.
    pub added: bool,
}

/// The vault refused to add a catalog entry's key or account under the name
/// the Add dialog's list sent: one under that name exists, or the vault
/// doesn't keep one under such a name. Sending the same name again can't
/// help, so the list shows why by its Name field. Only a press after the name
/// changed sends again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameRefused {
    /// The catalog entry's id.
    pub entry: String,
    /// The name sent; None when the key or the account was to be kept
    /// under the entry's own id.
    pub name: Option<String>,
    /// The line to show under the Name field.
    pub words: Cow<'static, str>,
}

/// Where a sign-in made with the person's own OAuth app comes from, as the
/// person reviewed it. Holds no client values: those exist only when the
/// press builds the request.
#[derive(Clone, Copy)]
pub enum PersonalOrigin<'a> {
    /// A new Google Workspace sign-in added on its own, under the catalog
    /// entry with exactly this id and the name picked in Add, if any.
    Add {
        entry_id: &'a str,
        label: Option<&'a str>,
    },
    /// A sign-in an install card's reviewed plugin needs.
    Connect(PersonalConnect<'a>),
}

/// What an install card showed for a personal sign-in.
#[derive(Clone, Copy)]
pub struct PersonalConnect<'a> {
    /// The card's need, which names the provider. It must name no server
    /// address.
    pub need: &'a Need,
    /// The vault's current `connect.describe` answer, keyed by provider.
    pub described: &'a Answer,
    /// The reviewed plugin's connector, whose listed permissions are the only
    /// ones the sign-in may ask for.
    pub connector: &'a ReviewedConnector,
    /// The permissions the person reviewed, in the connector's order.
    pub scopes: &'a [String],
    pub target: ConnectTarget<'a>,
}

/// Whether an install card's personal sign-in saves a new account or signs
/// in again to one the person picked.
#[derive(Clone, Copy)]
pub enum ConnectTarget<'a> {
    /// A new account under the catalog entry with exactly this id.
    New { entry_id: &'a str },
    /// The saved account this row key was taken from.
    Replace { key: &'a RowKey },
}

/// Everything the caller saw when the person reviewed a personal sign-in,
/// given again, freshly, when the person presses to start it.
#[derive(Clone, Copy)]
pub struct PersonalFacts<'a> {
    /// The caller's token for the one card or form the review was shown in.
    pub opening: u64,
    /// The caller's count of changes to the client id and secret fields.
    pub field_revision: u64,
    pub origin: PersonalOrigin<'a>,
}

/// A personal sign-in the person reviewed, which a press may start only
/// while every fact it was made from still holds. It holds no secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonalReview {
    generation: Generation,
    serial: u64,
    reviewed: Reviewed,
}

/// The comparable facts of a review: equal at review and at press, or the
/// press starts nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reviewed {
    opening: u64,
    field_revision: u64,
    origin: PersonalSource,
    target: PersonalTarget,
    scopes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PersonalSource {
    Add {
        name: String,
    },
    Connect {
        need: Need,
        service: Service,
        /// Boxed: the connector would make every other origin as large.
        connector: Box<ReviewedConnector>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PersonalTarget {
    /// The catalog entry exactly as it was matched: any change to it, even
    /// one that leaves it eligible, makes the review stale.
    New {
        entry: Provider,
        /// The account to create. Unlike the catalog id, this includes
        /// the name chosen for a second account.
        id: String,
    },
    Replace {
        key: Box<RowKey>,
        /// The account as the person saw it, which its row key leaves out.
        identity: Option<String>,
        label: Option<String>,
        name: String,
    },
}

/// Why a personal sign-in can't be reviewed or started. Carries none of the
/// values given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewRefusal {
    /// The Sign-ins & keys state is closed, the link to the vault is down,
    /// or the review was made on an earlier link.
    NotCurrent,
    /// The vault's list isn't read on this link, is being read again, or
    /// isn't one this app can act on.
    Inventory,
    /// The vault's catalog isn't read on this link, or a newer read of it
    /// hasn't answered or failed.
    Catalog,
    /// No catalog entry, or more than one, has exactly the reviewed id and
    /// provider.
    EntryMatch,
    /// A saved sign-in or key already has the id a new account would be
    /// saved under.
    IdTaken,
    /// No single listed row matches the picked account's row key.
    RowMissing,
    RowNotAccount,
    /// The picked row's vault provider isn't the need's.
    RowProvider,
    /// The picked row is for one server address.
    RowResource,
    /// The picked row is a synced name, or one whose computers disagree.
    RowSynced,
    RowConflict,
    /// The picked row offers no sign-in again.
    RowAction,
    /// The reviewed connector lists no permissions.
    ConnectorScopes,
    /// The reviewed permissions aren't exactly the connector's, in its order.
    ScopesDiffer,
    /// A rule the request itself must meet.
    Request(PersonalRefusal),
    /// The press names no review, or not the one the state holds.
    NoReview,
    /// A sign-in is open, or an automation's key is being added in
    /// Flows.
    PanelOpen,
    /// An earlier personal sign-in left its panel before the vault answered
    /// its start, and that answer hasn't come yet.
    StartOutstanding,
    /// The fresh facts aren't the reviewed ones.
    Changed,
    /// The person's app values were given for signing in again to a saved
    /// account, which reuses the app it was saved with.
    ClientOnReplace,
    /// The input gate didn't take the press: nothing was authorized or sent.
    Gate(GateRefusal),
}

impl From<PersonalRefusal> for ReviewRefusal {
    fn from(refusal: PersonalRefusal) -> Self {
        Self::Request(refusal)
    }
}

impl Sessions {
    pub(super) fn is_passive(&self) -> bool {
        self.panel.is_none() && self.cancelled.is_empty()
    }
}

fn fold(text: &str) -> String {
    text.nfd()
        .filter(|ch| !is_combining_mark(*ch))
        .flat_map(char::to_lowercase)
        .collect()
}

impl State {
    pub fn add_entries(&self, filter: &str) -> impl Iterator<Item = &Provider> {
        let filter = fold(filter.trim());
        self.providers()
            .unwrap_or_default()
            .iter()
            .filter(move |entry| {
                !self.unrecognised()
                    // This picker has no server address to send with login.start.
                    && !entry.resource_required
                    && words::add_mode(entry.mode).is_some()
                    && (filter.is_empty()
                        || fold(&entry.display_name).contains(&filter)
                        || fold(&entry.provider).contains(&filter))
            })
    }

    pub fn panel(&self) -> Option<&Panel> {
        self.sessions.panel.as_ref()
    }

    /// Whether a sign-in or a key's step is open. The vault takes one at a
    /// time, so no other starts until it ends. One that failed is over.
    pub fn sign_in_open(&self) -> bool {
        self.panel().is_some_and(|panel| !panel.ended())
    }

    /// Whether another sign-in or key than the one for `need` is open here
    /// or in Flows, so that one for `need` can't start.
    pub fn another_open(&self, need: &Need) -> bool {
        self.flow_key_busy()
            || self
                .panel()
                .is_some_and(|panel| !panel.ended() && panel.connect() != Some(need))
    }

    /// Whether the list has something to show of a sign-in that ended while
    /// it may have been out of sight.
    pub fn unseen(&self) -> bool {
        self.sessions.unseen
    }

    /// The list was in sight, so the person saw how the last sign-in ended.
    pub fn seen(&mut self) {
        self.sessions.unseen = false;
    }

    /// Opens the row `id` with `notes` on it, for a key or sign-in the vault
    /// just saved. The row waits until the vault lists it, and for the person
    /// while the list is out of sight.
    pub(super) fn show_saved(&mut self, id: String, notes: Vec<Cow<'static, str>>) {
        self.done.insert(id.clone(), notes);
        self.opened_row = Some(id);
        self.sessions.unseen = true;
        self.drop_confirmations();
    }

    /// Lets go of a sign-in that failed, for the one the person starts now.
    pub fn let_go_of_failure(&mut self) {
        if let Some(panel) = self.sessions.panel.take_if(|panel| panel.ended()) {
            // How an approval card's sign-in ended is for its card.
            self.card_lost(&panel);
        }
    }

    /// The person left the page and its sign-in goes on, or how it ended
    /// waits for them. Everything else the page had open is let go of, a code
    /// typed and not sent included.
    pub fn step_away(&mut self) {
        self.drop_confirmations();
        if let Some(panel) = &mut self.sessions.panel {
            panel.secret = None;
        }
        if self.sessions.unseen {
            return;
        }
        if self.panel().and_then(Panel::row_id).is_none() {
            self.opened_row = None;
        }
        self.done.clear();
        self.row_notice.clear();
        self.moves.forget_said();
        self.list_notice = None;
    }

    /// The vault's sentence a person reads before typing the key `panel`
    /// asks for, from the catalog's entry for that key (`login.providers`),
    /// word for word. None when `panel` doesn't belong to one catalog key
    /// entry, or that entry gives no readable note.
    pub fn panel_key_note<'a>(&'a self, panel: &'a Panel) -> Option<&'a str> {
        match &panel.form {
            Form::Add { entry, .. } => entry.note.as_deref(),
            Form::Connect { need, .. } => self.connect_key_entry(&need.provider)?.note.as_deref(),
            Form::Row { key, .. } => {
                let catalog = self.providers()?;
                // A key added from the catalog is kept under the entry's id,
                // or that id with a name after a colon.
                let mut by_id = catalog.iter().filter(|entry| {
                    entry.mode == ProviderMode::Key && key_name::under_entry(&entry.id, key.id())
                });
                match (by_id.next(), by_id.next()) {
                    (Some(entry), None) => return entry.note.as_deref(),
                    (None, None) => {}
                    _ => return None,
                }
                // A key saved under another id matches by the provider the
                // row names, never by a sign-in account's service alone,
                // and never when more than one key entry answers.
                let row = self.row(key.id())?;
                if row.kind != Kind::ApiKey {
                    return None;
                }
                let provider = row
                    .provider
                    .as_deref()
                    .or(row.fusiform_provider_id.as_deref())?;
                let mut matching = catalog
                    .iter()
                    .filter(|entry| entry.mode == ProviderMode::Key && entry.provider == provider);
                let entry = matching.next()?;
                if matching.next().is_some() {
                    return None;
                }
                entry.note.as_deref()
            }
            Form::Restore(_) | Form::Rescope { .. } | Form::Personal { .. } => None,
        }
    }

    /// A press on Continue for the catalog entry `entry_id`. `media` is the
    /// voice-and-media switch's position; it is sent only for an entry the
    /// vault asks it for, and ignored for any other.
    pub fn start_add(
        &mut self,
        entry_id: &str,
        device: bool,
        account_id: &str,
        media: bool,
        input: Input<'_>,
    ) -> Option<Effect> {
        self.start_add_named(entry_id, device, account_id, "", media, input)
    }

    /// [`Self::start_add`] with the list's Name field as typed: a key or an
    /// account is added under the entry's id and that name. A name the
    /// vault doesn't keep a key or an account under, or a name for an entry
    /// of a mode this app doesn't know, starts nothing.
    pub fn start_add_named(
        &mut self,
        entry_id: &str,
        device: bool,
        account_id: &str,
        name: &str,
        media: bool,
        input: Input<'_>,
    ) -> Option<Effect> {
        if self.sign_in_open() {
            return None;
        }
        let entry = self
            .add_entries("")
            .find(|entry| entry.id == entry_id)?
            .clone();
        let named = key_name::name(name).ok()?;
        if named.is_some() && key_name::Kind::of(entry.mode).is_none() {
            return None;
        }
        // A key of several values is added only through its form's
        // `key.create`: the vault refuses a sign-in for it, and a sign-in
        // is never what such an entry falls back to.
        if crate::sign_ins::key_fields::several_values(&entry) {
            return None;
        }
        if device && (entry.mode != ProviderMode::Browser || !entry.device_option) {
            return None;
        }
        let account_id = match entry.account_id {
            AccountId::Required if !account_id.trim().is_empty() => Some(account_id.trim().into()),
            AccountId::None => None,
            AccountId::Required | AccountId::Unknown => return None,
        };
        let media = entry.media_choice.then_some(media);
        let name = entry.display_name.clone();
        let provider = self
            .catalog_name(&entry.provider)
            .unwrap_or(&name)
            .to_owned();
        self.start(
            Form::Add {
                id: key_name::start_id(&entry.id, named),
                name: named.map(str::to_owned),
                entry,
                device,
                account_id,
                media,
            },
            name,
            provider,
            None,
            false,
            input,
        )
    }

    pub fn start_row(
        &mut self,
        key: &RowKey,
        action: RowAction,
        input: Input<'_>,
    ) -> Option<Effect> {
        let opened = self.opened_row() == Some(key.id());
        self.start_row_as(key, action, opened, input)
    }

    /// Sign in again for the row `key` from another page, which offers it for
    /// a working sign-in too, as the row does once it is open. The row opens
    /// when the sign-in starts, and not before.
    pub fn start_row_from_afar(&mut self, key: &RowKey, input: Input<'_>) -> Option<Effect> {
        self.start_row_as(key, RowAction::SignInAgain, true, input)
    }

    fn start_row_as(
        &mut self,
        key: &RowKey,
        action: RowAction,
        opened: bool,
        input: Input<'_>,
    ) -> Option<Effect> {
        if self.sign_in_open() || !matches!(action, RowAction::SignInAgain | RowAction::ReplaceKey)
        {
            return None;
        }
        let row = self.live_row(key)?;
        if !has_row_action(row, opened, action.clone()) {
            return None;
        }
        let name = self.names.name(row).to_owned();
        let provider = self.provider_of(row).to_owned();
        // A server's own sign-in and a synced name are each changed in their
        // own way, which carries no permissions.
        let needed =
            (action == RowAction::SignInAgain && key.server().is_none() && key.set().is_none())
                .then(|| self.needed_scopes(row))
                .flatten()
                .map(|(provider, scopes)| (provider, scopes.to_vec()));
        self.start(
            Form::Row {
                key: Box::new(key.clone()),
                action,
                needed,
            },
            name,
            provider,
            None,
            false,
            input,
        )
    }

    /// A press on a card's Sign in… (or, for a provider whose single key is
    /// typed into the vault's own step, Add key…) for `need`. A sign-in that
    /// failed or that this app can't finish gives way to the new one; any
    /// other open sign-in keeps its place and the press starts nothing.
    ///
    /// A single key must name its entry from the vault. Send the voice
    /// and media answer only when that entry asks for one.
    ///
    /// A generic MCP server's need signs in to its exact address under the
    /// id [`server::new_id`] gives it, and only by a browser sign-in; with
    /// no address a sign-in may be started for, nothing starts. An address
    /// never goes with any other provider's sign-in.
    pub fn start_connect(
        &mut self,
        need: &Need,
        name: &str,
        method: ConnectMethod,
        input: Input<'_>,
    ) -> Option<Effect> {
        // A sign-in made with the person's own app never gives way to a
        // plain one for the same need, which would not ask for the
        // permissions reviewed.
        if let Some(panel) = self.panel()
            && (!panel.ended()
                || (panel.connect() == Some(need) && matches!(panel.form, Form::Personal { .. })))
        {
            return None;
        }
        if (need.provider == server::PROVIDER) != need.resource.is_some() {
            return None;
        }
        let how = match (method, need.resource.as_deref()) {
            (ConnectMethod::SignIn, None) => Connecting::SignIn,
            (ConnectMethod::SignIn, Some(resource)) => Connecting::Server {
                resource: resource.into(),
                id: server::new_id(resource)?,
            },
            (ConnectMethod::AddKey { .. }, Some(_)) => return None,
            (ConnectMethod::AddKey { media }, None) => {
                let entry = self.connect_key_entry(&need.provider)?;
                if !entry.fields.is_empty() || entry.id.is_empty() {
                    return None;
                }
                Connecting::Key(NewKey {
                    id: entry.id.clone(),
                    media: media.filter(|_| entry.media_choice),
                })
            }
        };
        // A generic MCP server's own name is for showing only: never the
        // vault's "MCP server" or "mcp", and never sent in any request.
        let name = if need.provider == server::PROVIDER {
            crate::connect::server_name(Some(name), need.resource.as_deref())
        } else {
            name.to_owned()
        };
        self.start(
            Form::Connect {
                need: need.clone(),
                how,
            },
            name.clone(),
            name,
            None,
            false,
            input,
        )
    }

    /// Shows `name` (or the address's host when `name` names no service) on
    /// an open generic MCP server sign-in panel for `need`, rewording its
    /// words and its problem sentence. Its session, phase, need and start
    /// stay as they were. True when a word on the panel changed.
    pub fn reword_connect_server(&mut self, need: &Need, name: &str) -> bool {
        if need.provider != server::PROVIDER {
            return false;
        }
        let shown = crate::connect::server_name(Some(name), need.resource.as_deref());
        let Some(panel) = self
            .sessions
            .panel
            .as_mut()
            .filter(|panel| panel.connect() == Some(need))
        else {
            return false;
        };
        if panel.name == shown && panel.provider == shown {
            return false;
        }
        panel.name = shown.clone();
        panel.provider = shown;
        if let Some(source) = panel.problem_source {
            panel.problem = Some(source.words(&panel.provider, &panel.name));
        }
        true
    }

    /// A press on Continue under a connected card row whose plugin update
    /// asks for new permissions: signs in to the saved account
    /// `account_id` again, asking only for `scopes`, which the review
    /// listed under `need`. `name` is the service's, as the row shows it.
    /// Only Google Workspace and Slack are signed in to again this way, and
    /// only an account the Sign-ins & keys list holds for that service. A
    /// failed sign-in gives way to the new one; any other open sign-in keeps
    /// its place and the press starts nothing.
    pub fn start_rescope(
        &mut self,
        need: &Need,
        name: &str,
        account_id: &str,
        scopes: Vec<Scope>,
        input: Input<'_>,
    ) -> Option<Effect> {
        self.rescope(need, name, account_id, scopes, None, input)
    }

    /// A press on Add permission, for permissions a plugin already installed
    /// needs: the same sign-in as [`State::start_rescope`]'s, under the same
    /// conditions, its press named by its own button.
    pub fn start_add_permission(
        &mut self,
        need: &Need,
        name: &str,
        account_id: &str,
        scopes: Vec<Scope>,
        input: Input<'_>,
    ) -> Option<Effect> {
        let pressed = Some(ADD_PERMISSION);
        self.rescope(need, name, account_id, scopes, pressed, input)
    }

    /// Signs in again to `account_id` for `scopes`. `pressed` is the words of
    /// the button, where it isn't Continue.
    fn rescope(
        &mut self,
        need: &Need,
        name: &str,
        account_id: &str,
        scopes: Vec<Scope>,
        pressed: Option<&str>,
        input: Input<'_>,
    ) -> Option<Effect> {
        if self.sign_in_open() {
            return None;
        }
        if !rescope::PROVIDERS.contains(&need.provider.as_str())
            || need.resource.is_some()
            || scopes.is_empty()
            || scopes.len() > rescope::MOST_SCOPES
            || scopes
                .iter()
                .enumerate()
                .any(|(at, scope)| scopes[..at].iter().any(|kept| kept.scope == scope.scope))
        {
            return None;
        }
        let saved = rescope::accounts(self, &need.provider)?;
        if !saved.iter().any(|account| account.id == account_id) {
            return None;
        }
        self.start(
            Form::Rescope {
                need: need.clone(),
                account: account_id.into(),
                scopes,
                card: None,
            },
            name.into(),
            name.into(),
            pressed,
            false,
            input,
        )
    }

    /// The id of the saved account that last took new permissions from
    /// `need`'s card row, until another sign-in starts.
    pub fn rescoped(&self, need: &Need) -> Option<&str> {
        self.sessions
            .rescoped
            .as_ref()
            .filter(|(done, _)| done == need)
            .map(|(_, account)| account.as_str())
    }

    /// The last sign-in for `need` that ended well and asked for its
    /// permissions, until the place closes or another one for `need` starts.
    pub fn granted(&self, need: &Need) -> Option<&Granted> {
        self.sessions
            .granted
            .iter()
            .find(|granted| granted.need == *need)
    }

    /// Whether the rows held were read after `granted` ended, so that what
    /// they say of its account counts.
    pub fn list_read_since(&self, granted: &Granted) -> bool {
        self.latest_good_list()
            .is_some_and(|(number, _, _)| number > granted.read)
    }

    /// The catalog's key row for `provider`, as an install card's Add key…
    /// takes it: the one that lists fields, for a key of several values,
    /// else the first key row. None while the catalog isn't read.
    pub fn connect_key_entry(&self, provider: &str) -> Option<&Provider> {
        let mut keys = self
            .providers()?
            .iter()
            .filter(|entry| entry.provider == provider && entry.mode == ProviderMode::Key);
        keys.clone()
            .find(|entry| !entry.fields.is_empty())
            .or_else(|| keys.next())
    }

    /// Whether the Add dialog's list shows the Name field for the catalog
    /// entry `entry`: always for a single key, added by the vault's own key
    /// step; for a browser or code sign-in only while the vault's list
    /// already holds an account for the entry, since a first account needs
    /// no name. A key of several values has its own form with its own name.
    pub fn takes_name(&self, entry: &Provider) -> bool {
        match key_name::Kind::of(entry.mode) {
            Some(key_name::Kind::Key) => !crate::sign_ins::key_fields::several_values(entry),
            Some(key_name::Kind::Account) => self.holds_key(&entry.id),
            None => false,
        }
    }

    /// Whether the vault's list holds a key or an account for the catalog
    /// entry `entry_id`, under its own id or under a name. False while the
    /// list isn't read.
    pub fn holds_key(&self, entry_id: &str) -> bool {
        self.rows().is_some_and(|rows| {
            key_name::holds_key(entry_id, rows.iter().map(|row| row.id.as_str()))
        })
    }

    /// The name the Add dialog's Name field starts with for the catalog
    /// entry `entry_id`: the first free `key-N` (`account-N` for a browser
    /// or code sign-in) once the vault's list holds one for it; none while
    /// it holds none, or while the catalog or the list isn't read.
    pub fn free_name(&self, entry_id: &str) -> Option<String> {
        let kind = self
            .providers()?
            .iter()
            .find(|entry| entry.id == entry_id)
            .and_then(|entry| key_name::Kind::of(entry.mode))?;
        let rows = self.rows()?;
        key_name::free_name(kind, entry_id, rows.iter().map(|row| row.id.as_str()))
    }

    /// The vault's refusal of the name the Add dialog's list last sent, for
    /// the window to show once.
    pub fn take_name_refused(&mut self) -> Option<NameRefused> {
        self.sessions.name_refused.take()
    }

    /// The sign-in that ended well since the last call, for the window to
    /// act on once.
    pub fn take_finished(&mut self) -> Option<Finished> {
        self.sessions.finished.take()
    }

    /// The vault must still offer exactly the sign-in drawn on the lost row.
    pub fn can_restore(&self, drawn: &LostLogin) -> bool {
        self.current_lost_login(drawn)
            && !self.actions.dropping_lost(&drawn.id)
            && drawn.sign_in.as_ref().is_some_and(|sign_in| {
                !sign_in.provider.trim().is_empty()
                    && (sign_in.provider != server::PROVIDER
                        || sign_in.resource.as_deref().is_some_and(server::admissible))
            })
    }

    pub fn start_lost_login(&mut self, drawn: &LostLogin, input: Input<'_>) -> Option<Effect> {
        let name = crate::sign_ins::other_computers::lost_name(drawn, self.providers());
        if self.sign_in_open() || !self.can_restore(drawn) {
            return None;
        }
        self.start(
            Form::Restore(drawn.clone()),
            name.clone(),
            name,
            None,
            false,
            input,
        )
    }

    pub fn start_again(&mut self, id: WriteId, input: Input<'_>) -> Option<Effect> {
        let panel = self.panel().filter(|panel| panel.start == id)?;
        let label = panel.start_again_label()?;
        if let Form::Row { key, action, .. } = &panel.form {
            let row = self.live_row(key)?;
            if !has_row_action(row, self.opened_row() == Some(key.id()), action.clone()) {
                return None;
            }
        }
        if let Form::Restore(lost) = &panel.form
            && !self.can_restore(lost)
        {
            return None;
        }
        self.start(
            panel.form.clone(),
            panel.name.clone(),
            panel.provider.clone(),
            Some(label),
            false,
            input,
        )
    }

    /// Starts `form`'s sign-in on the press `input` carries. `retry` is the
    /// words pressed when they aren't the form's own. `replace_account` is
    /// the person's yes to another account, for this one session.
    fn start(
        &mut self,
        form: Form,
        name: String,
        provider: String,
        retry: Option<&str>,
        replace_account: bool,
        input: Input<'_>,
    ) -> Option<Effect> {
        let request = form.request(replace_account)?;
        if !self.current(self.generation)
            || self.unrecognised()
            || self.flow_key_busy()
            || input
                .gate
                .press(&form.operation(retry, &name), input.press, input.now)
                .is_err()
        {
            return None;
        }
        let id = self.next_id();
        let saved = self.saved_for(&form);
        let body = WriteBody::Plain(request);
        // Another sign-in started, so a personal one reviewed before it is
        // no longer what the person is about to send.
        self.sessions.review = None;
        self.sessions.unseen = false;
        self.let_go_of_failure();
        self.drop_confirmations();
        self.sessions.name_refused = None;
        self.sessions.rescoped = None;
        if let Form::Connect { need, .. } | Form::Rescope { need, .. } = &form {
            self.sessions
                .granted
                .retain(|granted| granted.need != *need);
        }
        if let Some(row_id) = form.row_id() {
            self.opened_row = Some(row_id.into());
            self.row_notice.remove(row_id);
        } else if !form.started_on_card() {
            self.list_notice = None;
        }
        // What an approval card asks for can change, so it is asked again
        // only by a press on the card.
        let can_retry = form.card().is_none();
        self.sessions.panel = Some(Panel {
            start: id,
            form,
            name,
            provider,
            phase: PanelPhase::Starting,
            session: None,
            completion: None,
            completion_answered: false,
            can_retry,
            problem: None,
            problem_source: None,
            secret: None,
            saved,
            replaces_account: replace_account,
            mail: false,
            question: None,
            page_opened: false,
        });
        Some(Effect::Write {
            id,
            kind: WriteKind::Start,
            body,
        })
    }

    pub fn start_reply(&mut self, id: WriteId, reply: Reply<'_>) -> Vec<Effect> {
        // The answer to a personal start whose panel already left: it only
        // lets another personal sign-in be pressed. It is not read, adopts
        // no session and is watched by nothing, even while the list or
        // catalog is unrecognised; a session the vault opened for it is
        // left to expire.
        if self.sessions.detached == Some(id) {
            self.sessions.detached = None;
            return Vec::new();
        }
        if self.flows.started(id) {
            return self.flow_start_reply(id, reply).into_iter().collect();
        }
        if !self.current(id.generation) || self.unrecognised() {
            return Vec::new();
        }
        // Whether the list showed the Name field for the entry an Add form
        // started, read before the panel is borrowed to change it: a
        // refusal of the entry's own id then belongs under that field too.
        let named_entry = matches!(
            self.sessions.panel.as_ref().map(|panel| &panel.form),
            Some(Form::Add { entry, .. }) if self.takes_name(entry)
        );
        let Some(panel) = self
            .sessions
            .panel
            .as_mut()
            .filter(|panel| panel.start == id && panel.phase == PanelPhase::Starting)
        else {
            return Vec::new();
        };
        let session = match reply.map(login::decode_start) {
            Ok(Ok(session)) => session,
            other => {
                if let Ok(Err(ReplyError::Refused { code, .. })) = &other
                    && let Form::Add { entry, name, .. } = &panel.form
                    && (named_entry || name.is_some())
                    && let Some(kind) = key_name::Kind::of(entry.mode)
                    && let Some(words) = name_refusal(kind, code, name.as_deref(), &panel.provider)
                {
                    crate::log_line!("vault refused a new sign-in's name: {code:?}");
                    self.sessions.name_refused = Some(NameRefused {
                        entry: entry.id.clone(),
                        name: name.clone(),
                        words,
                    });
                    // Nothing started, so there is nothing to cancel: the
                    // list takes the sign-in's place, its Name field showing
                    // why.
                    self.sessions.panel = None;
                    return Vec::new();
                }
                if matches!(
                    other,
                    Ok(Err(ReplyError::Refused {
                        code: RefusalCode::ProviderRequired | RefusalCode::ScopeNotAllowed,
                        ..
                    }))
                ) {
                    panel.can_retry = false;
                }
                let gone = matches!(panel.form, Form::Rescope { .. })
                    && matches!(
                        other,
                        Ok(Err(ReplyError::Refused {
                            code: RefusalCode::NotFound,
                            ..
                        }))
                    );
                let source = (!gone && !matches!(panel.form, Form::Rescope { .. }))
                    .then(|| ProblemSource::of_write(&other))
                    .flatten();
                let (problem, reread) = write_failure(
                    other.map(|result| result.map(drop)),
                    &panel.provider,
                    Some(&panel.name),
                );
                // The saved account the person picked left the vault: say
                // which, and read the list again so the pick goes with it.
                let (problem, reread) = if gone {
                    (rescope::GONE.into(), true)
                } else {
                    (problem, reread)
                };
                panel.fail(None, false, problem, source);
                return reread.then(|| self.reread_list()).into_iter().collect();
            }
        };
        if session.mode == Mode::Unknown {
            crate::log_line!("vault sign-in mode: unknown");
            panel.phase = PanelPhase::UnknownMode;
            panel.session = Some(session);
            return Vec::new();
        }
        panel.phase = PanelPhase::Live(session.mode);
        let watch = SessionWatch {
            start: id,
            session: session.session.clone(),
        };
        // A start authorises the session, not a browser or clipboard action.
        panel.session = Some(session);
        vec![Effect::WatchSession(watch)]
    }

    /// Takes what the vault says of the sign-in `watch` follows. The read of
    /// the vault's list it calls for, if any, is after one that ended well.
    pub fn session_reply(&mut self, watch: &SessionWatch, body: Reply<'_>) -> Option<Effect> {
        if self.flows.watches(watch) {
            self.flow_session_reply(body);
            return None;
        }
        let read = self.reads.list_issued();
        let panel = self.watched_panel(watch)?;
        let mode = panel
            .session
            .as_ref()
            .expect("a watched panel has a session")
            .mode;
        match body.map(login::decode_event) {
            Ok(Ok(Event::Waiting)) => {}
            Ok(Ok(Event::Done {
                id,
                identity,
                notes,
                automations_waiting,
                automations_kept,
            })) => {
                // These sign-ins must keep the id they named; a different
                // id in the vault's answer cannot show that one as done.
                let asked = match &panel.form {
                    Form::Personal { id, .. } => Some(id),
                    Form::Restore(lost) => Some(&lost.id),
                    _ => None,
                };
                if asked.is_some_and(|asked| *asked != id) {
                    crate::log_line!("vault sign-in ended: unknown");
                    panel.fail(Some(mode), false, words::UNKNOWN_ENDING.into(), None);
                    return None;
                }
                for note in &notes {
                    if *note == Note::Unknown {
                        crate::log_line!("vault sign-in note: unknown");
                    } else {
                        crate::log_line!("vault sign-in note: {note:?}");
                    }
                }
                let mut notes = words::done_notes(&notes, &panel.name);
                notes.extend(words::automations_waiting(automations_waiting));
                notes.extend(words::automations_kept(automations_kept));
                let from_card = panel.form.started_on_card();
                let card = panel.form.card().map(str::to_owned);
                let rescoped = match &panel.form {
                    Form::Rescope {
                        need,
                        account,
                        card: None,
                        ..
                    } => Some((need.clone(), account.clone())),
                    _ => None,
                };
                let granted = match &panel.form {
                    Form::Rescope {
                        need,
                        account,
                        scopes,
                        card: None,
                    } => Some(Granted {
                        need: need.clone(),
                        account: account.clone(),
                        scopes: scopes.iter().map(|scope| scope.scope.clone()).collect(),
                        again: true,
                        read,
                    }),
                    Form::Personal {
                        need: Some(need),
                        scopes,
                        ..
                    } => Some(Granted {
                        need: need.clone(),
                        account: id.clone(),
                        scopes: scopes.clone(),
                        again: false,
                        read,
                    }),
                    _ => None,
                };
                self.sessions.finished = Some(Finished {
                    id: id.clone(),
                    name: identity.email.or(identity.org_name),
                    service: panel.name.clone(),
                    added: match panel.form {
                        Form::Add { .. } | Form::Personal { need: None, .. } => true,
                        Form::Row { .. }
                        | Form::Restore(_)
                        | Form::Connect { .. }
                        | Form::Rescope { .. }
                        | Form::Personal { .. } => false,
                    },
                });
                self.sessions.panel = None;
                if rescoped.is_some() {
                    self.sessions.rescoped = rescoped;
                }
                if let Some(card) = card {
                    self.sessions.card_ended = Some((card, Ending::Saved));
                }
                // What the vault holds now is asked for, as nothing says that
                // its own notice of the change is still to come.
                let effect = self.reread_list();
                if let Some(granted) = granted {
                    let held = &mut self.sessions.granted;
                    held.retain(|one| one.need != granted.need);
                    held.push(granted);
                }
                // A card's sign-in ends on the card: its row turns to
                // Connected once the vault's list says so, and the Sign-ins
                // & keys list opens nothing for it.
                if !from_card {
                    self.show_saved(id, notes);
                }
                return Some(effect);
            }
            Ok(Ok(Event::Failed {
                reason,
                message,
                missing_scopes,
            })) => {
                if reason == Failure::Unknown {
                    crate::log_line!("vault sign-in ended: unknown");
                } else {
                    crate::log_line!("vault sign-in ended: {reason:?}");
                }
                if reason == Failure::AccountChanged && self.ask_about_account(message.as_deref()) {
                    return None;
                }
                let panel = self.sessions.panel.as_mut()?;
                let problem = match &panel.form {
                    Form::Rescope {
                        scopes, card: None, ..
                    } => rescope::failure(reason, &missing_scopes, scopes),
                    Form::Row {
                        needed: Some(_), ..
                    }
                    | Form::Rescope { card: Some(_), .. }
                        if reason == Failure::ScopeNotGranted =>
                    {
                        rescope::failure(reason, &missing_scopes, &[])
                    }
                    _ => None,
                }
                .unwrap_or_else(|| words::failure(reason, mode, &panel.provider));
                let source = (!matches!(panel.form, Form::Rescope { .. }))
                    .then_some(ProblemSource::Failure { reason, mode });
                panel.fail(
                    Some(mode),
                    reason == Failure::KeyRejected && mode == Mode::Key,
                    problem,
                    source,
                );
            }
            Ok(Ok(Event::Unknown) | Err(_)) | Err(_) => {
                crate::log_line!("vault sign-in ended: unknown");
                panel.fail(Some(mode), false, words::UNKNOWN_ENDING.into(), None);
            }
        }
        None
    }

    /// A stream that ends without a terminal event cannot leave controls for
    /// a session whose outcome the window no longer knows.
    pub fn session_watch_ended(&mut self, watch: &SessionWatch) {
        if self.flows.watches(watch) {
            self.flow_watch_ended();
            return;
        }
        self.session_reply(watch, Ok(br#"{"event":"unknown"}"#));
    }

    /// Marks only the Google sign-in the Mail page opened, before its start
    /// leaves the app. It still starts through the same sign-in gate.
    pub fn hold_mail_sign_in(&mut self, start: WriteId, credential: Option<&str>) -> bool {
        let Some(panel) = self.sessions.panel.as_mut().filter(|panel| {
            panel.start == start && panel.phase == PanelPhase::Starting && !panel.replaces_account
        }) else {
            return false;
        };
        let google = "oauth:google-workspace";
        panel.mail = match (&panel.form, credential) {
            (
                Form::Row {
                    key,
                    action: RowAction::SignInAgain,
                    ..
                },
                Some(id),
            ) => key.id() == id && (id == google || id.starts_with("oauth:google-workspace:")),
            (Form::Add { entry, .. }, None) => {
                entry.id == google && entry.provider == "google-workspace"
            }
            _ => false,
        };
        panel.mail
    }

    pub fn mail_sign_in_reply(
        &mut self,
        watch: &SessionWatch,
        body: &[u8],
    ) -> Option<(WriteId, MailAnswer)> {
        let panel = self.watched_panel(watch).filter(|panel| panel.mail)?;
        let answer = match login::decode_event(body).ok()? {
            Event::Done { id, identity, .. } => {
                let expected_id = match &panel.form {
                    Form::Row { key, .. } => key.id(),
                    Form::Add { id, .. } => id,
                    _ => return None,
                };
                if id == expected_id {
                    identity
                        .email
                        .filter(|email| !email.trim().is_empty())
                        .map_or(MailAnswer::NoIdentity, MailAnswer::Mailbox)
                } else {
                    MailAnswer::NoIdentity
                }
            }
            Event::Failed {
                reason: Failure::AccountChanged,
                ..
            } => MailAnswer::AnotherMailbox,
            _ => return None,
        };
        Some((panel.start, answer))
    }

    fn watched_panel(&mut self, watch: &SessionWatch) -> Option<&mut Panel> {
        if !self.current(watch.generation()) || self.unrecognised() {
            return None;
        }
        self.sessions.panel.as_mut().filter(|panel| {
            panel.start == watch.start
                && panel
                    .session
                    .as_ref()
                    .is_some_and(|session| session.session == watch.session)
                && matches!(panel.phase, PanelPhase::Live(_))
        })
    }

    pub fn set_secret(&mut self, id: WriteId, text: SecretText) -> bool {
        let Some(panel) = self
            .sessions
            .panel
            .as_mut()
            .filter(|panel| panel.start == id && panel.submission().is_some())
        else {
            return false;
        };
        panel.secret = Some(text);
        true
    }

    pub fn submit(&mut self, id: WriteId, input: Input<'_>) -> Option<Effect> {
        if !self.current(id.generation) || self.unrecognised() {
            return None;
        }
        let panel = self
            .sessions
            .panel
            .as_mut()
            .filter(|panel| panel.start == id)?;
        let secret = panel.secret.take().filter(|text| !text.is_empty())?;
        let submission = panel.submission()?;
        let session = &panel.session.as_ref()?.session;
        let choice = match submission {
            LoginSubmission::Key => words::SAVE_KEY,
            LoginSubmission::Callback => "Submit the code or address",
        };
        input
            .gate
            .press(
                &session_op("login.complete", session, choice),
                input.press,
                input.now,
            )
            .ok()?;
        let body = WriteBody::Secret(secret.encode_login_complete(session, submission).ok()?);
        let id = self.next_id();
        let panel = self
            .sessions
            .panel
            .as_mut()
            .expect("the input belongs to the current panel");
        panel.completion = Some(id);
        panel.completion_answered = false;
        panel.problem = None;
        panel.problem_source = None;
        Some(Effect::Write {
            id,
            kind: WriteKind::Complete,
            body,
        })
    }

    pub fn complete_reply(&mut self, id: WriteId, body: Reply<'_>) -> Option<Effect> {
        if self.flows.saved(id) {
            return self.flow_complete_reply(body);
        }
        if !self.current(id.generation) || self.unrecognised() {
            return None;
        }
        let panel = self
            .sessions
            .panel
            .as_mut()
            .filter(|panel| panel.completion == Some(id) && !panel.completion_answered)?;
        panel.completion_answered = true;
        let result = body.map(login::decode_ack);
        if matches!(result, Ok(Ok(()))) {
            // The watch decides the outcome, not the acknowledgment.
            return None;
        }
        let source = ProblemSource::of_write(&result);
        let (problem, reread) = write_failure(result, &panel.provider, Some(&panel.name));
        match result {
            Ok(Err(ReplyError::Refused {
                code: RefusalCode::LoginSessionUnknown,
                ..
            })) => {
                panel.fail(
                    panel.session.as_ref().map(|session| session.mode),
                    false,
                    problem,
                    source,
                );
            }
            _ => {
                if matches!(
                    result,
                    Ok(Err(ReplyError::Refused {
                        code: RefusalCode::CallbackInvalid,
                        ..
                    }))
                ) {
                    panel.completion = None;
                }
                panel.problem = Some(problem);
                panel.problem_source = source;
            }
        }
        reread.then(|| self.reread_list())
    }

    pub fn press_page(&mut self, id: WriteId, input: Input<'_>) -> Option<Effect> {
        let page = self.pressed_panel(id, input)?.page()?;
        self.sessions.panel.as_mut()?.page_opened = true;
        Some(Effect::OpenPage(page))
    }

    pub fn press_copy_link(&mut self, id: WriteId, input: Input<'_>) -> Option<Effect> {
        let link = self.pressed_panel(id, input)?.copy_link()?;
        self.sessions.panel.as_mut()?.page_opened = true;
        Some(Effect::CopyText(link.as_str().into()))
    }

    /// The panel `id`, for a press that helps with its sign-in and sends the
    /// vault nothing.
    fn pressed_panel(&self, id: WriteId, input: Input<'_>) -> Option<&Panel> {
        (self.current(id.generation) && !self.unrecognised()).then_some(())?;
        input.gate.check_press(input.press, input.now).ok()?;
        self.panel().filter(|panel| panel.id() == id)
    }

    pub fn press_copy_code(&self, id: WriteId, input: Input<'_>) -> Option<Effect> {
        self.pressed_panel(id, input)?
            .device_code()
            .map(|code| Effect::CopyText(code.into()))
    }

    pub fn close(&mut self, what: Close, input: Input<'_>) -> Option<Effect> {
        self.drop_confirmations();
        let leaving = matches!(what, Close::Place | Close::Window);
        let closing_panel = what != Close::Row || self.panel().and_then(Panel::row_id).is_some();
        let can_cancel = self.current(self.generation) && !self.unrecognised();
        let mut effect = None;
        if closing_panel && let Some(panel) = self.sessions.panel.as_mut() {
            panel.secret = None;
            if can_cancel && let Some(session) = &panel.session {
                let operation = session_op("login.cancel", &session.session, "Cancel");
                if input.gate.press(&operation, input.press, input.now).is_ok() {
                    let body = WriteBody::Plain(login::cancel_request(&session.session));
                    let form = panel.form.clone();
                    let id = self.next_id();
                    self.sessions.cancelled.insert(id, form);
                    effect = Some(Effect::Write {
                        id,
                        kind: WriteKind::Cancel,
                        body,
                    });
                } else if !leaving {
                    return None;
                }
            }
            if let Some(panel) = self.sessions.panel.take() {
                self.detach_start(&panel);
            }
        }
        if what == Close::Row
            && let Some(id) = self.opened_row.take()
        {
            self.done.remove(&id);
            self.row_notice.remove(&id);
            self.homes.row_closed(&id);
            self.moves.row_closed(&id);
        }
        if leaving {
            self.open = false;
            self.forget_create();
            self.kept_keys.clear();
            self.reads.watch = None;
            self.actions.clear_pending();
            self.moves = Default::default();
            self.sessions.cancelled.clear();
            self.sessions.name_refused = None;
            self.sessions.rescoped = None;
            self.sessions.granted.clear();
            self.sessions.review = None;
            self.sessions.unseen = false;
            // A closed page takes no answers, so the unanswered start's
            // answer could never come to release it.
            self.sessions.detached = None;
            self.opened_row = None;
            self.done.clear();
            self.row_notice.clear();
            self.list_notice = None;
            if self.flows.wanted() {
                self.recover_admission();
            }
        }
        effect
    }

    pub fn cancel_reply(&mut self, id: WriteId, body: Reply<'_>) -> Option<Effect> {
        if !self.current(id.generation) {
            return None;
        }
        let form = self.sessions.cancelled.remove(&id)?;
        let result = body.map(login::decode_ack);
        if matches!(result, Ok(Ok(()))) {
            return None;
        }
        // A sign-in again names its row by the name the list shows; a new
        // sign-in has no row yet, so its refusal says "This".
        let name = form
            .row_id()
            .and_then(|id| self.row(id))
            .map(|row| self.names.name(row));
        let (problem, reread) = write_failure(result, "The vault", name);
        self.notice(&form, problem);
        reread.then(|| self.reread_list())
    }

    pub(super) fn retire_session(&mut self) {
        self.sessions.cancelled.clear();
        self.sessions.review = None;
        if !self.connected {
            // The link is gone: an unanswered start's answer can't come on
            // it, and a new link starts afresh.
            self.sessions.detached = None;
        }
        if let Some(panel) = self.sessions.panel.take() {
            self.detach_start(&panel);
            self.card_lost(&panel);
            let ending = match panel.phase {
                // Its reason stays until the person has seen it, though its
                // step can't be used again on another link.
                PanelPhase::Failed { .. } => panel.problem.clone(),
                PanelPhase::AccountChanged => None,
                _ => Some(words::refusal(
                    RefusalCode::LoginSessionUnknown,
                    "The vault",
                    None,
                )),
            };
            if let Some(ending) = ending {
                self.sessions.unseen |= !panel.form.started_on_card();
                self.notice(&panel.form, ending);
            }
        }
    }

    /// Keeps the start of a personal panel that is leaving before the vault
    /// answered it, while its link is still the current one.
    fn detach_start(&mut self, panel: &Panel) {
        if matches!(panel.form, Form::Personal { .. })
            && panel.phase == PanelPhase::Starting
            && self.current(panel.start.generation)
        {
            self.sessions.detached = Some(panel.start);
        }
    }

    /// An earlier form left before its start was answered on this link.
    /// Check before taking the new form's fields, so the person need not
    /// enter them again. The press itself makes the same check.
    pub fn personal_start_pending(&self) -> bool {
        self.sessions
            .detached
            .is_some_and(|start| self.current(start.generation))
    }

    fn notice(&mut self, form: &Form, problem: Cow<'static, str>) {
        if let Some(id) = form.row_id() {
            self.row_notice.insert(id.into(), problem);
        } else if !form.started_on_card() {
            // A card's sign-in shows its own ending on the card's row while
            // the card is open, never in the Sign-ins & keys list.
            self.list_notice = Some(problem);
        }
    }
}

/// The line a start from the Add dialog's list refused for its name shows
/// under the Name field, or None for a refusal about anything else. The
/// vault refuses a name it doesn't keep a key or an account under as
/// invalid parameters, which says something else when no name was sent.
fn name_refusal(
    kind: key_name::Kind,
    code: &RefusalCode,
    name: Option<&str>,
    provider: &str,
) -> Option<Cow<'static, str>> {
    match code {
        RefusalCode::Exists => Some(key_name::taken(kind, name, provider)),
        RefusalCode::InvalidParams if name.is_some() => Some(key_name::NOT_ALLOWED.into()),
        _ => None,
    }
}

/// Reviewing and pressing a sign-in made with the person's own OAuth app.
/// A review is checked against the vault's current list and catalog and the
/// caller's facts, and kept; a press takes it out and checks every fact
/// again before anything may be authorized or sent.
impl State {
    /// Reviews a personal sign-in and keeps it as the only one, in place of
    /// any earlier review, which is dropped even when this one is refused.
    /// Each review gets a new serial, even with the same facts.
    pub fn review_personal(
        &mut self,
        facts: PersonalFacts<'_>,
    ) -> Result<PersonalReview, ReviewRefusal> {
        self.sessions.review = None;
        let reviewed = self.personal_facts(facts)?;
        self.sessions.reviews += 1;
        let review = PersonalReview {
            generation: self.generation,
            serial: self.sessions.reviews,
            reviewed,
        };
        self.sessions.review = Some(review.clone());
        Ok(review)
    }

    /// The person closed or cancelled the review.
    pub fn drop_personal_review(&mut self) {
        self.sessions.review = None;
    }

    /// The card or form the caller gave `opening` to no longer owns what
    /// was reviewed or started in it, as when a card is closed or replaced,
    /// even by one with an equal need. Its review is dropped, and its
    /// personal panel, in whatever phase, leaves without a cancel; a vault
    /// session it had is left to expire. Cancels it sent earlier are
    /// forgotten, so their answers show nothing. Nothing is sent, and any
    /// other sign-in, panel or cancel is kept.
    ///
    /// The caller must call this before handling another event or showing
    /// the sign-in to another card.
    pub fn invalidate_personal_opening(&mut self, opening: u64) {
        if self
            .sessions
            .review
            .as_ref()
            .is_some_and(|review| review.reviewed.opening == opening)
        {
            self.sessions.review = None;
        }
        if self.panel().and_then(Panel::opening) == Some(opening)
            && let Some(panel) = self.sessions.panel.take()
        {
            self.detach_start(&panel);
        }
        self.sessions.cancelled.retain(
            |_, form| !matches!(form, Form::Personal { opening: owner, .. } if *owner == opening),
        );
    }

    /// The checks a press on a reviewed personal sign-in makes before the
    /// input gate. The review is taken out of the state whatever the outcome,
    /// so it is used at most once. It passes only when `review` is the one
    /// held, it was made on this link, no sign-in is open, no earlier
    /// personal start that left its panel is still unanswered, and the
    /// caller's fresh facts still review to exactly the same facts.
    fn check_personal_press(
        &mut self,
        review: &PersonalReview,
        facts: PersonalFacts<'_>,
    ) -> Result<PersonalReview, ReviewRefusal> {
        let held = self
            .sessions
            .review
            .take()
            .filter(|held| held == review)
            .ok_or(ReviewRefusal::NoReview)?;
        if held.generation != self.generation {
            return Err(ReviewRefusal::NotCurrent);
        }
        if self.sign_in_open() || self.flow_key_busy() {
            return Err(ReviewRefusal::PanelOpen);
        }
        if self.personal_start_pending() {
            return Err(ReviewRefusal::StartOutstanding);
        }
        if self.personal_facts(facts)? != held.reviewed {
            return Err(ReviewRefusal::Changed);
        }
        Ok(held)
    }

    /// A press on Start for a reviewed personal sign-in, with the person's
    /// app values moved out of their fields: both for a new account, none
    /// for signing in again, where the vault reuses the saved account's app.
    ///
    /// The review is taken out of the state first, whatever the outcome.
    /// Every reviewed fact and the app values are checked against the
    /// caller's fresh ones before the input gate is asked, once, to let the
    /// press through. Only then is the request built, its body moved into
    /// the one write returned; the state keeps no copy of it. A refusal
    /// sends nothing, opens no panel and leaves no review to press again.
    pub fn press_personal(
        &mut self,
        review: &PersonalReview,
        facts: PersonalFacts<'_>,
        client_id: Option<KeyText>,
        client_secret: Option<KeyText>,
        input: Input<'_>,
    ) -> Result<Effect, ReviewRefusal> {
        let review = self.check_personal_press(review, facts)?;
        let target = personal_target(&review, facts, client_id, client_secret)?;
        input
            .gate
            .press(&personal_operation(&review), input.press, input.now)
            .map_err(ReviewRefusal::Gate)?;
        let body = WriteBody::Key(personal_request(target)?);
        let Reviewed {
            opening,
            origin,
            target,
            scopes,
            ..
        } = review.reviewed;
        let credential = match target {
            PersonalTarget::New { id, .. } => id,
            PersonalTarget::Replace { key, .. } => key.id().to_owned(),
        };
        let (need, name, provider) = match origin {
            PersonalSource::Add { name } => {
                let provider = self
                    .catalog_name(GOOGLE_WORKSPACE)
                    .unwrap_or(&name)
                    .to_owned();
                (None, name, provider)
            }
            PersonalSource::Connect { need, service, .. } => (
                Some(need),
                service.display_name.clone(),
                service.display_name,
            ),
        };
        let id = self.next_id();
        self.sessions.unseen = false;
        self.let_go_of_failure();
        self.drop_confirmations();
        if need.is_none() {
            self.list_notice = None;
        }
        self.sessions.panel = Some(Panel {
            start: id,
            form: Form::Personal {
                opening,
                scopes,
                id: credential,
                need,
            },
            name,
            provider,
            phase: PanelPhase::Starting,
            session: None,
            completion: None,
            completion_answered: false,
            can_retry: false,
            problem: None,
            problem_source: None,
            secret: None,
            saved: None,
            replaces_account: false,
            mail: false,
            question: None,
            page_opened: false,
        });
        Ok(Effect::Write {
            id,
            kind: WriteKind::Start,
            body,
        })
    }

    /// The facts `facts` review to against the current state, or why they
    /// can't be reviewed.
    fn personal_facts(&self, facts: PersonalFacts<'_>) -> Result<Reviewed, ReviewRefusal> {
        if !self.current(self.generation) {
            return Err(ReviewRefusal::NotCurrent);
        }
        if !self.rows_writable() || self.rows().is_none() {
            return Err(ReviewRefusal::Inventory);
        }
        let (origin, target, scopes) = match facts.origin {
            PersonalOrigin::Add { entry_id, label } => {
                let entry = self.personal_entry(entry_id, GOOGLE_WORKSPACE)?;
                let id = crate::wire::login::create::add_account_id(&entry, label)?;
                (
                    PersonalSource::Add {
                        name: entry.display_name.clone(),
                    },
                    PersonalTarget::New { entry, id },
                    Vec::new(),
                )
            }
            PersonalOrigin::Connect(connect) => {
                let provider = personal_need(connect.need)?;
                let service = eligible_service(connect.described, provider)?;
                reviewed_scopes(connect.scopes)?;
                bound_scopes(connect.connector, connect.scopes)?;
                let target = match connect.target {
                    ConnectTarget::New { entry_id } => PersonalTarget::New {
                        entry: self.personal_entry(entry_id, provider)?,
                        id: entry_id.to_owned(),
                    },
                    ConnectTarget::Replace { key } => self.personal_replace(key, provider)?,
                };
                (
                    PersonalSource::Connect {
                        need: connect.need.clone(),
                        service: service.clone(),
                        connector: Box::new(connect.connector.clone()),
                    },
                    target,
                    connect.scopes.to_vec(),
                )
            }
        };
        // Check the exact destination, not the catalog id. The first
        // account is expected to exist when adding a second one.
        if let PersonalTarget::New { id, .. } = &target
            && self
                .rows()
                .unwrap_or_default()
                .iter()
                .any(|row| row.id == *id)
        {
            return Err(ReviewRefusal::IdTaken);
        }
        Ok(Reviewed {
            opening: facts.opening,
            field_revision: facts.field_revision,
            origin,
            target,
            scopes,
        })
    }

    /// The one entry of this link's catalog with exactly `id` and
    /// `provider`, when it is eligible for a new personal sign-in.
    fn personal_entry(&self, id: &str, provider: &str) -> Result<Provider, ReviewRefusal> {
        let catalog = self.current_providers().ok_or(ReviewRefusal::Catalog)?;
        let mut matching = catalog
            .iter()
            .filter(|entry| entry.id == id && entry.provider == provider);
        let (Some(entry), None) = (matching.next(), matching.next()) else {
            return Err(ReviewRefusal::EntryMatch);
        };
        eligible_entry(entry, provider)?;
        Ok(entry.clone())
    }

    /// The saved account `key` names, when it is the only listed row with
    /// its id and can be signed in to again with the person's own app for
    /// `provider`. Its id is never looked up in the catalog: a saved
    /// account's id need not be the catalog entry's.
    fn personal_replace(
        &self,
        key: &RowKey,
        provider: &str,
    ) -> Result<PersonalTarget, ReviewRefusal> {
        if key.id().is_empty() {
            return Err(PersonalRefusal::ReplaceId.into());
        }
        let row = self.live_row(key).ok_or(ReviewRefusal::RowMissing)?;
        let listed = self.rows().unwrap_or_default();
        if listed.iter().filter(|row| row.id == key.id()).count() != 1 {
            return Err(ReviewRefusal::RowMissing);
        }
        let refused = [
            (row.kind == Kind::Account, ReviewRefusal::RowNotAccount),
            (
                row.provider.as_deref() == Some(provider),
                ReviewRefusal::RowProvider,
            ),
            (row.resource.is_none(), ReviewRefusal::RowResource),
            (row.sync.is_none(), ReviewRefusal::RowSynced),
            (row.sync_conflict.is_none(), ReviewRefusal::RowConflict),
            // As if the account were open in the card, wherever the
            // Sign-ins & keys list has its own open row.
            (
                has_row_action(row, true, RowAction::SignInAgain),
                ReviewRefusal::RowAction,
            ),
        ]
        .into_iter()
        .find_map(|(holds, refusal)| (!holds).then_some(refusal));
        if let Some(refusal) = refused {
            return Err(refusal);
        }
        Ok(PersonalTarget::Replace {
            key: Box::new(key.clone()),
            identity: row.identity.clone(),
            label: row.label.clone(),
            name: row.name.clone(),
        })
    }
}

/// The reviewed permissions are exactly the connector's scopes, in its
/// order and byte for byte; never their labels.
fn bound_scopes(connector: &ReviewedConnector, scopes: &[String]) -> Result<(), ReviewRefusal> {
    let listed = connector
        .scopes
        .as_deref()
        .ok_or(ReviewRefusal::ConnectorScopes)?;
    if listed.len() != scopes.len()
        || listed
            .iter()
            .zip(scopes)
            .any(|(listed, scope)| listed.scope != *scope)
    {
        return Err(ReviewRefusal::ScopesDiffer);
    }
    Ok(())
}

/// The request a checked review makes with the caller's app values, before
/// anything is authorized. The values are refused here as the request
/// builder would refuse them, so that a press the gate lets through always
/// builds. Only the vault's description comes from the fresh facts: the
/// review keeps the one service it found there, not the whole answer.
fn personal_target<'a>(
    review: &'a PersonalReview,
    facts: PersonalFacts<'a>,
    client_id: Option<KeyText>,
    client_secret: Option<KeyText>,
) -> Result<Personal<'a>, ReviewRefusal> {
    let reviewed = &review.reviewed;
    match (&reviewed.origin, &reviewed.target, facts.origin) {
        (
            PersonalSource::Add { .. },
            PersonalTarget::New { entry, .. },
            PersonalOrigin::Add { label, .. },
        ) => {
            client(client_id.as_ref(), client_secret.as_ref())?;
            Ok(Personal::AddNew {
                entry,
                label,
                client_id,
                client_secret,
            })
        }
        (
            PersonalSource::Connect { need, .. },
            PersonalTarget::New { entry, .. },
            PersonalOrigin::Connect(PersonalConnect { described, .. }),
        ) => {
            client(client_id.as_ref(), client_secret.as_ref())?;
            Ok(Personal::ConnectNew {
                need,
                entry,
                described,
                scopes: &reviewed.scopes,
                client_id,
                client_secret,
            })
        }
        (
            PersonalSource::Connect { need, .. },
            PersonalTarget::Replace { key, .. },
            PersonalOrigin::Connect(PersonalConnect { described, .. }),
        ) => {
            if client_id.is_some() || client_secret.is_some() {
                return Err(ReviewRefusal::ClientOnReplace);
            }
            Ok(Personal::ConnectReplace {
                need,
                described,
                id: key.id(),
                scopes: &reviewed.scopes,
            })
        }
        // The press check found the fresh facts review to exactly these, so
        // the origins agree and an added account is always a new one.
        _ => Err(ReviewRefusal::Changed),
    }
}

/// What the input gate authorizes for a press on `review`: a `login.start`
/// of exactly the credential id the request names, with a choice that names
/// the review by its link and serial, which stand for every reviewed fact,
/// and spells out the caller's tokens, the origin, the action, the provider
/// and the permissions, as the compact JSON array
/// `["personal-app",generation,serial,opening,field_revision,"add"|"connect","new"|"replace",provider,scopes]`.
/// It holds no app value and no account's name or identity.
fn personal_operation(review: &PersonalReview) -> Operation {
    let reviewed = &review.reviewed;
    let (origin, provider) = match &reviewed.origin {
        PersonalSource::Add { .. } => ("add", GOOGLE_WORKSPACE),
        PersonalSource::Connect { need, .. } => ("connect", need.provider.as_str()),
    };
    let (action, target) = match &reviewed.target {
        PersonalTarget::New { id, .. } => ("new", id.as_str()),
        PersonalTarget::Replace { key, .. } => ("replace", key.id()),
    };
    let choice = serde_json::to_string(&(
        "personal-app",
        review.generation.0,
        review.serial,
        reviewed.opening,
        reviewed.field_revision,
        origin,
        action,
        provider,
        &reviewed.scopes,
    ))
    .expect("numbers and text encode");
    Operation {
        kind: "login.start",
        target: target.into(),
        choice,
    }
}

pub(super) fn write_failure(
    result: Result<Result<(), ReplyError>, &CallError>,
    provider: &str,
    name: Option<&str>,
) -> (Cow<'static, str>, bool) {
    match result {
        Err(error) => (out_of_reach("The vault", error).into(), false),
        Ok(Err(error)) => refusal(error, provider, name),
        Ok(Ok(())) => unreachable!("handled acknowledgments do not show a failure"),
    }
}

pub(super) fn session_op(kind: &'static str, session: &str, choice: &str) -> Operation {
    Operation {
        kind,
        target: session.into(),
        choice: choice.into(),
    }
}

#[cfg(test)]
mod tests;
