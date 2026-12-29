use std::borrow::Cow;

use crate::wire::connectors::RefusalCode;
use crate::wire::login::{Failure, Mode, Note, ProviderMode};

pub const EMPTY_LIST: &str = "No sign-ins or keys yet. Add one so your Fonsos can use a model.";
pub const UNREADABLE_LIST: &str = "The vault’s list couldn’t be read.";
pub const UNRECOGNISED_TITLE: &str = "Changes are made in a terminal on this computer for now";
pub const UNRECOGNISED_TEXT: &str = "The app shows what the vault holds. Signing in, replacing a key and removing aren’t available from the app on this computer yet.";
pub const UNRECOGNISED_COMMAND: &str = "ck auth login";

pub const SIGNING_IN: &str = "Signing in…";
/// The line beside a control that would start a sign-in or a new key while
/// another is open: the vault takes one at a time.
pub const ANOTHER_OPEN: &str =
    "Another sign-in is open. Finish or cancel it in Sign-ins & keys first.";
pub const FAILURE_TITLE: &str = "The sign-in wasn’t finished";
pub const UNKNOWN_ENDING: &str = "The sign-in didn’t finish. Nothing was changed.";
pub const SIGN_IN_AGAIN: &str = "Sign in again";
pub const TRY_AGAIN: &str = "Try again";
pub const ADD_TITLE: &str = "Add a sign-in or a key";
pub const ADD_SEARCH: &str = "Search providers";
/// The button that empties the Add dialog's search field.
pub const CLEAR_SEARCH: &str = "Clear search";
/// What a screen reader calls the Add dialog's list of the vault's catalog.
pub const PROVIDERS: &str = "Providers";
/// The heading over the Add dialog's two forms for a key the catalog
/// doesn't sign in for.
pub const OTHER_WAYS: &str = "Other ways to add";
/// The words before the choice of browser or code, for an entry that
/// offers both.
pub const SIGN_IN_WITH: &str = "Sign in with";
pub const ACCOUNT_ID: &str = "Account ID";
/// The empty Account ID field's placeholder.
pub const REQUIRED: &str = "Required";
/// The key hint for the arrows that move through the Add dialog's list.
pub const CHOOSE: &str = "Choose";
/// The button that leaves a step of the Add dialog for its list.
pub const BACK: &str = "Back";
pub const API_KEY: &str = "API key";
pub const KEY_PLACEHOLDER: &str = "Paste or type the key";
pub const CALLBACK: &str = "Or paste";
pub const CALLBACK_PLACEHOLDER: &str =
    "The code or address the page shows, if it doesn’t come back by itself";
pub const HIDDEN_VALUE: &str = "Hidden";
pub const CONTINUE: &str = "Continue";
pub const SAVE_KEY: &str = "Save the key";
pub const OPEN_PAGE: &str = "Open browser";
pub const COPY_LINK: &str = "Copy link";
pub const COPY_CODE: &str = "Copy the code";
pub const CANCEL: &str = "Cancel";
/// The two answers to a warning before a sign-in.
pub const KEY_INSTEAD: &str = "Use an API key instead";
pub const SIGN_IN_ANYWAY: &str = "Sign in anyway";
/// Stands in for a warning this version can't show; there is no Sign in
/// anyway beside it.
pub const UNREADABLE_WARNING: &str = "There’s a warning about this sign-in that this version of Alfonso can’t show. Update Alfonso, then try again.";
pub const CLOSE: &str = "Close";
/// The switch a new key's form shows when the vault asks whether the key
/// may also serve voice and media, and the quiet line under it.
pub const MEDIA_SWITCH: &str = "Also use this key for voice and media";
pub const MEDIA_NOTE: &str = "Your Fonsos can then use it to speak, listen and make pictures.";

// The three sentences below are new. The app's owner, who approves every
// sentence it shows, must approve them before a release that offers Add key…
// in Flows is turned on. Only the form that adds a key an automation waits
// for shows them; every other form keeps its own words for the same refusals.

/// The connection the automation waits for already has a key, so the vault
/// saved nothing.
pub const CONNECTION_HAS_KEY: &str = "This connection already has its key. Nothing was saved.";
/// The same refusal of a request sent again because the first answer to it
/// was lost: that first one may be what saved the connection's key.
pub const CONNECTION_HAS_A_KEY: &str =
    "This connection already has a key. It may be the one you just saved.";
/// The vault has as many sign-ins open as it allows, so it opened none.
pub const TOO_MANY_SIGN_INS: &str = "Too many sign-ins are open. Try again in a minute.";

/// How an entry of the add list is added, in the words at the end of its
/// row; the browser and code words also name the two ways of an entry that
/// offers both. No mode words means the entry is not offered in the list.
pub fn add_mode(mode: ProviderMode) -> Option<&'static str> {
    match mode {
        ProviderMode::Key => Some(API_KEY),
        ProviderMode::Device => Some("Code"),
        ProviderMode::Browser => Some("Browser"),
        ProviderMode::Unknown => None,
    }
}

/// The most of a search that the Add dialog's no-match line repeats.
const NO_MATCH_SHOWN: usize = 66;

/// The line in the Add dialog's list when the search finds no provider:
/// none while nothing is typed. A long search is cut short with an
/// ellipsis.
pub fn no_providers_match(query: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let mut shown: String = query.chars().take(NO_MATCH_SHOWN).collect();
    if shown.len() < query.len() {
        shown.push('…');
    }
    Some(format!("No providers match “{shown}”."))
}

/// The title of the Add dialog's step for the catalog entry `name`: adding
/// its key when `key`, else signing in to it.
pub fn add_step_title(key: bool, name: &str) -> String {
    if key {
        format!("Add a key for {name}")
    } else {
        format!("Sign in to {name}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelWords {
    pub title: Cow<'static, str>,
    pub text: Cow<'static, str>,
}

pub fn panel(mode: Mode, name: &str, provider: &str) -> PanelWords {
    let (title, text) = match mode {
        Mode::Key => (
            format!("A new key for {name}").into(),
            format!("The vault asks {provider} whether the key works before it saves it.").into(),
        ),
        Mode::Device => (
            format!("Type this code on {provider}’s page").into(),
            "Open the link on this or another device and enter the code there.".into(),
        ),
        Mode::Loopback => (
            format!("Finish signing in to {name} in your browser").into(),
            "Open the link and sign in within 5 minutes. On another computer, copy the final address back here even if the page doesn’t load.".into(),
        ),
        Mode::Paste => (
            format!("Finish signing in to {name} in your browser").into(),
            "Sign in on the page, then paste the code or address it shows. Finish within 5 minutes.".into(),
        ),
        Mode::Unknown => (FAILURE_TITLE.into(), UNKNOWN_ENDING.into()),
    };
    PanelWords { title, text }
}

/// The button that lets the account just used take the saved one's place.
pub const REPLACE_ACCOUNT: &str = "Replace and sign in";

/// What a sign-in made again asks when the person used another account than
/// the saved one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountQuestion {
    pub title: &'static str,
    pub text: String,
    /// What the answer means for the Fonsos' permissions.
    pub permissions: &'static str,
    /// Why the person signs in a second time.
    pub again: &'static str,
    /// The button that keeps the saved account.
    pub keep: String,
    pub replace: &'static str,
}

impl AccountQuestion {
    /// Only the vault knows which account the second sign-in used. A missing
    /// identity on the saved one isn't proof that the two accounts differ.
    pub(crate) fn with_message(mut self, message: Option<&str>) -> Self {
        if let Some(message) = message.map(str::trim).filter(|m| !m.is_empty()) {
            self.title = "Replace the saved sign-in?";
            self.text = message.into();
        }
        self
    }
}

/// The question about the saved `account`, or about one with no name.
pub fn account_question(account: Option<&str>) -> AccountQuestion {
    let (saved, keep) = match account {
        Some(account) => (
            format!("Alfonso keeps the sign-in of {account}."),
            format!("Keep {account}"),
        ),
        None => (
            "Alfonso keeps another account’s sign-in.".into(),
            "Keep the saved one".into(),
        ),
    };
    AccountQuestion {
        title: "You signed in with a different account",
        text: format!("{saved} Replace it with the account you just used?"),
        permissions: "What your Fonsos may do with this sign-in stays allowed, and then counts for the new account.",
        again: "You sign in once more in the browser, because nothing of the last sign-in was kept.",
        keep,
        replace: REPLACE_ACCOUNT,
    }
}

pub fn failure(reason: Failure, mode: Mode, provider: &str) -> Cow<'static, str> {
    match reason {
        Failure::Cancelled => "The sign-in was cancelled. Nothing was changed.".into(),
        Failure::Expired if mode == Mode::Device => {
            "It wasn’t finished in time, so the vault stopped waiting. Nothing was changed.".into()
        }
        Failure::Expired => {
            "It wasn’t finished within 5 minutes, so the vault stopped waiting. Nothing was changed.".into()
        }
        Failure::ProviderDenied => format!("{provider} refused the sign-in. Nothing was changed.").into(),
        Failure::CallbackInvalid => format!("{provider} didn’t accept that sign-in. Start it again.").into(),
        Failure::KeyRejected => format!("{provider} refused this key, so nothing was saved. Check the key and try again.").into(),
        Failure::Exists => "This is already in the vault. Nothing was changed.".into(),
        Failure::KindMismatch => "A key can’t replace a sign-in, or a sign-in a key. Nothing was changed.".into(),
        Failure::ProviderError => format!("{provider} didn’t answer as expected. Nothing was changed. Try again.").into(),
        Failure::StoreError => "The vault couldn’t save it. Nothing was changed. Try again.".into(),
        Failure::ScopeNotGranted => "Not every permission asked for was allowed. Nothing was changed.".into(),
        Failure::AccountChanged => "You signed in to a different account. Nothing was changed.".into(),
        Failure::ClientMismatch => format!("{provider} answered for a different sign-in app. Nothing was changed.").into(),
        Failure::RefreshTokenMissing => format!("{provider} didn’t give a lasting sign-in. Nothing was changed. Try again.").into(),
        Failure::ConnectRefBound | Failure::LoginSessionLimit | Failure::Unknown => {
            UNKNOWN_ENDING.into()
        }
    }
}

/// Which automations a replaced key stopped. Installing the same version again
/// asks for nothing, so what helps is a new one.
pub fn automations_waiting(count: u64) -> Option<Cow<'static, str>> {
    match count {
        0 => None,
        1 => Some("1 automation used the old key and needs your approval again. Ask the Fonso that set it up to install a new version.".into()),
        _ => Some(format!("{count} automations used the old key and need your approval again. Ask the Fonsos that set them up to install new versions.").into()),
    }
}

pub fn automations_kept(count: u64) -> Option<Cow<'static, str>> {
    match count {
        0 => None,
        1 => Some("1 automation goes on with the new key.".into()),
        _ => Some(format!("{count} automations go on with the new key.").into()),
    }
}

pub fn done_notes(notes: &[Note], name: &str) -> Vec<Cow<'static, str>> {
    let mut lines: Vec<_> = notes.iter().filter_map(|note| match note {
        Note::KeyUnvalidated => Some(format!("Saved. {name} has no way to check a key, so it was saved unchecked.").into()),
        Note::KeyCheckIncomplete => Some("Saved. The vault couldn’t finish checking this key.".into()),
        Note::KeyUnchecked => Some("Saved without checking the key.".into()),
        Note::PlanUnavailable => Some("The vault couldn’t find the plan. Set it yourself if you want it shown.".into()),
        Note::MediaDropped => Some("Saved. It isn’t used for voice and media.".into()),
        Note::ProviderIdsFailed => Some("Saved, but the vault couldn’t record which models it serves, so your Fonsos may not use it yet.".into()),
        Note::NoProviderIds => Some("Saved, but nothing says which models it serves, so your Fonsos may not use it yet.".into()),
        Note::Unknown => None,
    }).collect();
    if lines.is_empty() {
        lines.push("Saved.".into());
    }
    lines
}

/// The vault answered with a state newer than this app.
pub(super) const UNKNOWN_STATE: &str = "The vault reports a state this app doesn’t know.";

/// The vault gave no answer, or none this app can read.
pub(super) const UNREACHABLE: &str = "The vault can’t be reached right now.";

pub(super) const STATEMENT_OUTDATED: &str =
    "Nothing changed. Update Alfonso, then review the saved versions again.";

/// A change refused because another computer is about to keep the sign-in.
pub(super) const ALREADY_MOVING: &str = "It’s already on its way to another computer.";

/// What names a thing the page shows when the call that was refused has no
/// name for it.
const UNNAMED: &str = "This";

/// The sentence for a change the vault refused because the sign-in, key or
/// secret `name` (as the page names it) changed after the page last read
/// it. Every caller reads the list again after this refusal, so the page
/// does show the latest by the time the person reads the sentence.
pub fn changed_elsewhere(name: Option<&str>) -> String {
    let name = name.map(str::trim).filter(|name| !name.is_empty());
    format!(
        "{} changed somewhere else before your change arrived, so nothing was changed. This page now shows the latest. Try again.",
        name.unwrap_or(UNNAMED)
    )
}

/// Only the refusal code is needed; a wire message can echo a key or code.
/// `provider` names the service a sign-in is with; `name` is the sign-in,
/// key or secret the refused change was about, as the page names it, or
/// None where the caller has no name for it.
pub fn refusal(code: RefusalCode, provider: &str, name: Option<&str>) -> Cow<'static, str> {
    use RefusalCode::*;

    match code {
        ProviderRequired => {
            "The vault can’t tell how to sign in to this again. Remove it, then add it again."
        }
        NotFound => "This is no longer in the vault.",
        StatementOutdated => STATEMENT_OUTDATED,
        CredentialMoving => ALREADY_MOVING,
        InvalidParams => "The vault didn’t accept this request.",
        LoginProviderUnknown
        | LoginProviderUnsupported
        | OperatorOpNotAllowed
        | OpVersionUnsupported => {
            "This can’t be done from the app yet. Use ck auth in a terminal on this computer."
        }
        LoginSessionLimit => {
            "Four sign-ins are already running. Finish or cancel one, then try again."
        }
        LoginPortBusy => {
            "The vault couldn’t open the browser sign-in on this computer. Try again in a moment."
        }
        LoginSessionUnknown => "This sign-in has ended. Start it again.",
        ScopeNotAllowed => "The vault doesn’t allow one of the permissions asked for.",
        LoginSessionClosed => "The sign-in is already finishing.",
        CallbackInvalid => "That isn’t the code or address from the page. Paste it again.",
        ProviderError => return format!("{provider} didn’t start the sign-in. Try again.").into(),
        DiscoveryFailed => {
            return format!("{provider} can’t be reached right now. Try again later.").into();
        }
        DiscoveryUnusable => {
            return format!(
                "{provider} doesn’t describe its sign-in in a way CortexKit can use."
            )
            .into();
        }
        RegistrationUnsupported => {
            return format!("{provider} doesn’t let new programs sign in by themselves.").into();
        }
        RegistrationRefused => {
            return format!(
                "{provider} only lets in programs it has approved, and CortexKit isn’t one of them yet."
            )
            .into();
        }
        PkceUnsupported => {
            return format!(
                "{provider}’s sign-in is missing a protection that CortexKit needs."
            )
            .into();
        }
        AddressRefused => "This address can’t be used. It must start with https.",
        McpClientDocumentChanged => {
            "CortexKit’s own sign-in details don’t match. Update CortexKit."
        }
        LoginStartFailed | StoreError => "The vault couldn’t do this. Try again.",
        Exists => "This is already in the vault.",
        Conflict => return changed_elsewhere(name).into(),
        Fenced => "Another program is using the vault. Try again in a moment.",
        Corrupt => "The vault can’t read this.",
        // The vault's own sentence for a name whose computers disagree.
        SyncConflictUnresolved => "Resolve the different synced values before making this change.",
        NeedsReauth => "Sign in again first.",
        InvalidPlanTier => "The vault didn’t accept that plan.",
        DeclaredGrant => "This access belongs to its module, so it can’t be taken away here.",
        MemberGrantSharingSwitch => {
            "This access comes from the sharing switch, so it can’t be taken away here."
        }
        ConditionHomeOwned | RemoteRecordHomeWatch | CredentialIdIsRemote => {
            "This is managed on the computer that keeps it."
        }
        BusKeyReserved
        | ConnectRefBound
        | FleetKeyReserved
        | GatewayFixed
        | GithubAppCompanionProtected
        | InvalidCategoryName
        | InvalidPrincipal
        | InvalidProviderId
        | PhoneAccessOff
        | PolicyRootProtected
        | TransferKeyProtected
        | TransferKeyReserved
        | Unknown => "The vault refused this.",
    }
    .into()
}
