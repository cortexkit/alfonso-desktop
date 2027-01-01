use crate::phrases::and_list;
use crate::wire::secret_rule;
use crate::wire::secrets::{
    DeleteStatement, Entry, Failure, FlowGrant, Grant, HostRule, SecretState, Unusable, UserTarget,
};

use super::{Kind, grant_live};

pub const EMPTY: &str = "No secrets are stored on this computer yet.";
pub const SEARCH: &str = "Search secrets";
pub const ADD: &str = "Add a secret…";
pub const CORRUPT: &str = "The computer can’t read this secret. Delete it and store it again.";
/// A forwarded list comes from the vault that serves this computer.
pub const NONE_LISTED: &str = "No active Fonso permissions listed by the vault.";
/// Even a complete local list cannot rule out permission on another computer.
pub const NONE_LISTED_HERE: &str = "No active Fonso permissions listed for this computer.";
pub const DELETE_ON_PHONE: &str = "Delete this secret on your phone.";
/// A key for a port or an IP address that the vault wouldn't take now.
pub const NO_PORTS: &str =
    "This computer’s Credential Vault can’t take a port or an IP address yet.";
const ADDRESS_REFUSED: &str =
    "This key can’t be used: its address isn’t allowed any more. Delete it and save it again.";
/// A sudo password in a vault that was restored onto another computer.
const OTHER_COMPUTER: &str = "This password belongs to another computer and can’t be used here. Delete it and store it again.";

/// Why the vault can read `entry` and still not use it, with what to do; none
/// where it gives no reason this app knows.
pub fn unusable(entry: &Entry) -> Option<&'static str> {
    match entry.unusable_reason? {
        Unusable::AddressRefused => Some(ADDRESS_REFUSED),
        Unusable::OtherComputer => Some(OTHER_COMPUTER),
        Unusable::Unknown => None,
    }
}

/// The line under a secret's name on its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateLine {
    pub words: String,
    /// The person has to do something about it, here.
    pub warns: bool,
}

/// What the vault says of `entry` that belongs under its name: that it can't
/// be used any more, or which computers don't hold it yet. `name_of` gives
/// the paired name of a computer by the vault's member id for it.
pub fn state_line(entry: &Entry, name_of: &dyn Fn(&str) -> Option<String>) -> Option<StateLine> {
    if let Some(words) = unusable(entry) {
        return Some(StateLine {
            words: words.into(),
            warns: true,
        });
    }
    let mut names: Vec<String> = Vec::new();
    let mut unpaired = 0;
    for member in &entry.waiting_computers {
        match name_of(member) {
            Some(name) => names.push(name),
            None => unpaired += 1,
        }
    }
    match unpaired {
        0 => {}
        1 => names.push(super::fleet::computer_in_sentence(None)),
        many => names.push(format!("{many} computers that aren’t paired here")),
    }
    (!names.is_empty()).then(|| StateLine {
        words: format!(
            "Not on {} yet: CortexKit there needs an update.",
            and_list(&names)
        ),
        warns: false,
    })
}

/// The Secrets page's opening lines. In fleet mode every computer keeps its
/// own copy, so the page names no one computer. Forwarded to one home
/// computer, `computer`, every use goes through that computer. In both, the
/// line about copies follows the vault's `secrets_sync` setting: `sync` is
/// None while it hasn't been read or couldn't be, and then nothing is
/// claimed. A sudo password works on its own computer alone, and the person
/// may keep any key or login on this one, so no line says every secret is on
/// every computer. In every mode a Fonso needs the person's approval before its
/// first use, which can last, so no line says each use is approved.
pub fn intro(fleet: bool, sync: Option<bool>, computer: &str) -> String {
    const APPROVAL: &str = "a Fonso needs your approval before it can use one.";
    const COPIED: &str = "API keys and site logins are copied to your other computers unless you keep them only here.";
    let kept = match (fleet, sync) {
        (true, Some(true)) => {
            format!("{COPIED} A Fonso needs your approval before it can use one.")
        }
        (true, Some(false)) => {
            format!("They aren’t copied to your other computers, and {APPROVAL}")
        }
        (true, None) => format!(
            "API keys and site logins may be copied to your other computers, and {APPROVAL}"
        ),
        (false, Some(true)) => format!("{COPIED} Uses go through {computer}, and {APPROVAL}"),
        (false, Some(false)) => format!("They’re kept on {computer}, and {APPROVAL}"),
        (false, None) => format!(
            "They’re kept on {computer} and may be copied to your other computers. A Fonso needs your approval before it can use one."
        ),
    };
    format!(
        "Secrets are API keys, website logins and sudo passwords your Fonsos can use without ever seeing them.\n{kept}"
    )
}

pub fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::AgentApiKey => "API key",
        Kind::SiteLogin => "Site login",
        Kind::LocalProgram => "Password for sudo",
        Kind::Unknown => "Unknown kind",
    }
}

pub fn group(kind: Kind) -> &'static str {
    match kind {
        Kind::AgentApiKey => "API KEYS",
        Kind::SiteLogin => "SITE LOGINS",
        Kind::LocalProgram => "PASSWORDS FOR SUDO",
        Kind::Unknown => "UNKNOWN KIND",
    }
}

/// Where a secret is used. Every rule of a key is named, each as
/// `<host>[:<port>]<path>`: the port and the path are part of what a Fonso may
/// reach with it.
pub fn destinations(entry: &Entry) -> String {
    let result = match entry.kind {
        Kind::AgentApiKey => {
            let rules: Vec<_> = entry.key_rules().iter().map(HostRule::text).collect();
            secret_rule::used_on_every(&rules)
        }
        Kind::SiteLogin if !entry.origins.is_empty() => {
            format!("Signs in at {}", entry.origins.join(", "))
        }
        Kind::SiteLogin => entry
            .origin
            .as_deref()
            .map_or_else(String::new, |site| format!("Signs in at {site}")),
        Kind::LocalProgram => return sudo_as(&entry.targets),
        Kind::Unknown => String::new(),
    };
    or_unknown_use(result)
}

/// The accounts sudo may run as with a password.
pub fn sudo_as(targets: &[UserTarget]) -> String {
    let each: Vec<_> = targets.iter().map(sudo_as_one).collect();
    or_unknown_use(each.join(" · "))
}

pub(super) fn sudo_as_one(target: &UserTarget) -> String {
    format!("For sudo as {}", target.user)
}

fn or_unknown_use(words: String) -> String {
    if words.is_empty() {
        "This app can’t show where it’s used.".into()
    } else {
        words
    }
}

/// The website whose own icon the secret's row shows, from the same
/// fields as its words ([`destinations`]): an API key's first host ("Used
/// on app.example.com") and a site login's first origin ("Signs in at
/// https://www.example.org"). None for other kinds, and for a host or
/// origin no icon may be asked of ([`crate::site_icons::host::website`]):
/// one on this computer or its own network, or an origin that isn't
/// `https`. A key for another port has none either: what answers there need
/// not be the website.
pub fn website(entry: &Entry) -> Option<String> {
    let first = match entry.kind {
        Kind::AgentApiKey => entry.key_rules().first().map(HostRule::address),
        Kind::SiteLogin => entry.origins.first().or(entry.origin.as_ref()).cloned(),
        Kind::LocalProgram | Kind::Unknown => None,
    }?;
    crate::site_icons::host::website(&first)
}

pub fn location(entry: &Entry) -> Option<String> {
    let location = entry.location.as_deref()?;
    Some(match location.split_once(':').unwrap_or((location, "")) {
        ("authorization_bearer", _) => "In the Authorization header, as a bearer token".into(),
        ("authorization_basic", user) => format!("Sign in as {user} with this token"),
        ("header", name) => format!("Key goes in the {name} header"),
        ("query", name) => format!("Key goes in the {name} query parameter"),
        ("json_pointer", pointer) => format!("Key goes in the JSON body at {pointer}"),
        _ => "Key goes in a place this app doesn’t know.".into(),
    })
}

/// Who the serving vault lists for this secret in forwarded mode.
pub fn who(entry: &Entry, now_ms: i64) -> String {
    if entry.state == SecretState::Corrupt {
        return CORRUPT.into();
    }
    let ordinary: Vec<_> = entry
        .grants
        .iter()
        .filter(|grant| grant_live(grant, now_ms))
        .collect();
    match (ordinary.as_slice(), entry.flow_grants.as_slice()) {
        ([], []) => NONE_LISTED.into(),
        ([], [flow]) => flow_holder(flow),
        ([grant], _) => format!(
            "{} may use it",
            match grant.scope.kind.as_str() {
                "head" => "A Fonso",
                "worker" => "A worker",
                _ => "Something on the computer",
            }
        ),
        ([], flows) => format!("{} may use it", flows.len()),
        (grants, _) => format!("{} may use it", grants.len()),
    }
}

pub fn holder(grant: &Grant, agent: Option<&str>) -> String {
    let who = match (grant.scope.kind.as_str(), agent) {
        ("head", Some(name)) => name.into(),
        ("head", None) => "A Fonso".into(),
        ("worker", Some(name)) => format!("A worker of {name}"),
        ("worker", None) if grant.agent_id.is_some() => {
            "A worker of a Fonso this app doesn’t know".into()
        }
        ("worker", None) => "A worker".into(),
        _ => "Something on the computer".into(),
    };
    if grant.coverage == "agent_and_workers" {
        format!("{who} and its workers")
    } else {
        who
    }
}

pub fn timing(grant: &Grant, now_ms: i64) -> String {
    timing_of(
        &grant.duration,
        grant.expires_at_ms,
        Some(last_used(grant.last_use_ms, now_ms)),
        now_ms,
    )
}

const UNTIL_REVOKED: &str = "Until you revoke it";

/// `timing` in a list of permissions, which says only what isn't so for every
/// one: a permission that lasts until it is revoked needn't say it.
pub fn listed_timing(timing: &str) -> String {
    timing
        .split(" · ")
        .filter(|part| *part != UNTIL_REVOKED)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// How long a grant lasts, when it ends and, where the vault can know it, the
/// `last_used` words about its use.
pub(super) fn timing_of(
    duration: &str,
    expires_at_ms: Option<i64>,
    last_used: Option<String>,
    now_ms: i64,
) -> String {
    let duration = match duration {
        "once" => Some("Once"),
        "hour" => Some("For an hour"),
        "session" => Some("For a day"),
        // The vault's one list of duration words, as on its cards.
        "permanent" => Some(UNTIL_REVOKED),
        _ => None,
    };
    let mut parts = duration.map(str::to_owned).into_iter().collect::<Vec<_>>();
    if let Some(expires) = expires_at_ms {
        parts.push(if expires <= now_ms {
            "Ended".into()
        } else {
            format!("Ends in {}", span(expires.saturating_sub(now_ms)))
        });
    }
    parts.extend(last_used);
    parts.join(" · ")
}

fn span(ms: i64) -> String {
    let mins = (ms / 60_000).max(1);
    match mins {
        1..=59 => format!("{mins} min"),
        60..=119 => "1 hour".into(),
        120..=1439 => format!("{} hours", mins / 60),
        _ => format!("{} days", mins / 1440),
    }
}

/// When a grant was last used. Without a time it wasn't yet, which only the
/// computer that the grant is on can say.
pub(super) fn last_used(last: Option<i64>, now_ms: i64) -> String {
    match last.map(|ms| now_ms.saturating_sub(ms)) {
        None => "Not used yet".into(),
        Some(age) if age < 60_000 => "Last used just now".into(),
        Some(age) => format!("Last used {} ago", span(age)),
    }
}

pub fn flow_holder(grant: &FlowGrant) -> String {
    flow_holder_of(&grant.flow)
}

pub(super) fn flow_holder_of(flow: &crate::wire::secrets::Flow) -> String {
    format!("The automation {} may use it", flow.flow_id)
}

pub fn flow_timing(grant: &FlowGrant, now_ms: i64) -> String {
    flow_timing_of(&grant.flow, &grant.methods, grant.last_use_ms, now_ms)
}

/// A flow grant's version, the methods it is limited to and its last use.
pub(super) fn flow_timing_of(
    flow: &crate::wire::secrets::Flow,
    methods: &[String],
    last_use_ms: Option<i64>,
    now_ms: i64,
) -> String {
    let mut parts = vec![format!("Version {}", flow.version)];
    if !methods.is_empty() {
        parts.push(format!("{} only", methods.join(", ")));
    }
    if last_use_ms.is_some() {
        parts.push(last_used(last_use_ms, now_ms));
    }
    parts.join(" · ")
}

/// A lost result and a storage error can both leave a saved secret.
pub const STORE_UNANSWERED: &str =
    "Couldn’t tell whether the secret was saved. Look at the list before trying again.";

/// Once a delete of the secret `name` got no answer that can be read.
pub fn delete_unanswered(name: &str) -> String {
    format!("Couldn’t tell whether {name} was deleted. Look at the list before trying again.")
}

pub fn refusal(error: &Failure) -> &'static str {
    match error.code() {
        Some("statement_outdated") => crate::sign_ins::words::STATEMENT_OUTDATED,
        Some("approval_declined") => "Verifying it’s you didn’t complete, so nothing was deleted.",
        Some("approval_unavailable") => {
            "The computer couldn’t ask you to verify it’s you, so nothing was deleted."
        }
        Some("secret_basic_auth_disabled") => "This computer doesn’t accept sign-in tokens yet.",
        Some("secret_local_programs_disabled") => "Turn on local programs for this vault first.",
        Some("approval_invalid") => {
            "The computer didn’t accept the approval. It may have expired or been answered already."
        }
        Some("name_exists" | "already_exists") => {
            "The computer already has a secret with this name. Choose another name."
        }
        Some("secret_setup_incomplete") => "The computer isn’t set up to store secrets yet.",
        Some("pending_limit") => {
            "Too many requests are waiting for an answer. Answer one, then try again."
        }
        Some("limit_exceeded") => "This is larger than the computer accepts.",
        Some("invalid_params") => {
            "The computer didn’t accept the request. This version of Alfonso may not match the computer’s."
        }
        Some("store_error") => "The computer couldn’t save that. Nothing changed. Try again.",
        Some("secret_home_elsewhere") => "The secrets are kept on another computer.",
        Some("remote_setup_incomplete") => {
            "The computer can’t tell which computer keeps the secrets."
        }
        Some("secret_port_unsupported") => NO_PORTS,
        Some("secret_multi_host_disabled") => "The vault can’t save a key for several hosts yet.",
        Some("not_found" | "unknown_method") => "The computer refused the request.",
        _ if *error == Failure::Unanswered => "The computer didn’t answer.",
        _ => "The computer refused the request.",
    }
}

/// The question before the secret `name` is deleted: its title, and the
/// sentence under it saying what goes. `computer` names the computer that
/// keeps the secrets; the line on how it checks that it's the person is
/// the app's to add. A synced secret's statement deletes it on all the
/// person's computers, and says so; with no statement, or one for a
/// secret kept on this computer alone, only that computer removes it.
pub fn delete_question(
    name: &str,
    computer: &str,
    statement: Option<&DeleteStatement>,
) -> (String, String) {
    match statement.filter(|statement| statement.all_computers()) {
        Some(statement) => {
            let mut words =
                "Every computer removes it for good, with every grant on it.".to_owned();
            // Each saved value is one computer's copy of the same value.
            if statement.items() >= 2 {
                words.push_str(&format!(
                    " It’s saved with the same value on {} computers.",
                    statement.items()
                ));
            }
            (format!("Delete {name} on all your computers?"), words)
        }
        None => (
            format!("Delete {name}?"),
            format!("{computer} removes it for good, with every grant on it."),
        ),
    }
}

/// What the page does after a refused delete, besides saying why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteRefused {
    /// The person's computers hold different values of the secret: the
    /// chooser of its versions opens, so the person keeps one first.
    ChooseVersion,
    /// The secret changed since the person reviewed it: the list is read
    /// again, so a fresh Delete reviews what is there now.
    ReadAgain,
}

/// The sentence for a delete of the secret `name` that was refused because
/// of what the secret holds, and what follows it; None for any other
/// refusal, which `refusal` words. `committed` says the refusal answered
/// the delete itself rather than the request for its statement: there,
/// `not_found` means the values the person reviewed are gone.
pub fn delete_refused(
    name: &str,
    error: &Failure,
    committed: bool,
) -> Option<(String, DeleteRefused)> {
    if error.code() == Some("sync_conflict_unresolved") {
        return Some((
            format!(
                "Your computers hold different versions of {name}, so nothing was deleted. Choose the one to keep first."
            ),
            DeleteRefused::ChooseVersion,
        ));
    }
    (*error == Failure::SetChanged || (committed && error.code() == Some("not_found"))).then(|| {
        (
            format!("{name} changed on another computer, so nothing was deleted. Review it again."),
            DeleteRefused::ReadAgain,
        )
    })
}

/// The byte floor a new service key is checked against in the app before
/// anything is sent, in UTF-8 bytes. The vault checks the same floor itself
/// and names it as `min_length` when it refuses a shorter key.
pub const MIN_SERVICE_KEY_BYTES: usize = 16;

/// The line for a service key shorter than [`MIN_SERVICE_KEY_BYTES`] bytes.
pub const TOO_SHORT: &str =
    "This key is too short. A Fonso can only use service keys with at least 16 characters.";
const PLACEHOLDER_TEXT: &str = "This isn’t a real key. Paste the key itself.";
const UNSENDABLE_CHARACTER: &str = "This key has a character that can’t be sent, such as a line break or an accent. Copy it again.";
const UNUSABLE_KEY: &str = "A Fonso couldn’t use this key.";

/// The too-short sentence for the vault's `min_length`, which the vault gives
/// in bytes and can change without this app changing.
pub fn too_short(min_length: u64) -> std::borrow::Cow<'static, str> {
    if min_length == MIN_SERVICE_KEY_BYTES as u64 {
        std::borrow::Cow::Borrowed(TOO_SHORT)
    } else {
        std::borrow::Cow::Owned(format!(
            "This key is too short. A Fonso can only use service keys with at least {min_length} characters."
        ))
    }
}

/// Why a `put` of a secret was refused. Only an API key (`Kind::AgentApiKey`)
/// takes the unusable-key sentences; the caller, which knows the placement,
/// leaves Basic sign-ins out of them too. A `secret_key_unusable` reason this
/// app doesn't know (or `too_short` without a `min_length` to say) says
/// "A Fonso couldn't use this key."; every other code and kind keeps the
/// general refusal.
pub fn put_refusal(kind: Kind, error: &Failure) -> std::borrow::Cow<'static, str> {
    use std::borrow::Cow;

    use crate::wire::secrets::KeyUnusable;

    if kind == Kind::LocalProgram && error.code() == Some("invalid_credential_id") {
        return Cow::Borrowed("Name the account sudo runs as.");
    }
    if kind == Kind::AgentApiKey && error.code() == Some("secret_key_unusable") {
        return match error.key_unusable() {
            Some(KeyUnusable::TooShort { min_length }) => too_short(min_length),
            Some(KeyUnusable::PlaceholderText) => Cow::Borrowed(PLACEHOLDER_TEXT),
            Some(KeyUnusable::UnsendableCharacter) => Cow::Borrowed(UNSENDABLE_CHARACTER),
            None => Cow::Borrowed(UNUSABLE_KEY),
        };
    }
    Cow::Borrowed(refusal(error))
}

/// The page's hint while a secret's name has values from more than one of
/// the person's computers.
pub const VERSIONS_HINT: &str = "Fonsos can use these secrets without seeing their values.";
