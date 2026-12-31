//! What a vault approval card shows: the lines drawn for an agent's or a
//! flow's use of secrets or for access to the vault, worded as the phone
//! words them so a person reads the same request the same way on the phone
//! or on this computer.
//!
//! Every line comes from the vault's statement as decoded
//! ([`crate::wire::vault_cards`]), never from the card's own summary, since the
//! statement is what the approval grants.

use crate::wire::secret_rule::Rule;
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::{
    Coverage, FleetUse, ListedComputer, LocalTarget, LocalUse, SecretStatement, SecretUse,
    ServedComputer, StatementVersion, VaultCard,
};

/// Names the card refers to by id, as this app knows them.
pub trait Names {
    /// An agent's display name.
    fn agent(&self, id: &str) -> Option<String>;
    /// A paired computer's name, from its `fed-computer:` member id.
    fn computer(&self, member_id: &str) -> Option<String>;
    /// This computer's name: the cards this app reads were filed here.
    fn this_computer(&self) -> Option<String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultKind {
    Access,
    SecretUse,
    Flow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VaultView {
    pub kind: VaultKind,
    /// The question drawn in place of the card's generic prompt, when the
    /// statements say more than it does.
    pub header: Option<String>,
    /// When the request lapses: the earliest statement's deadline.
    pub deadline_ms: Option<i64>,
    pub items: Vec<ItemView>,
    /// A flow's version, as "Version 7" or "Version 7 on <computer>".
    pub flow_version: Option<String>,
    /// Why the card can't be allowed here, when its statements can't be read
    /// or disagree with it. It can still be declined.
    pub problem: Option<String>,
}

/// One request for a secret.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemView {
    pub request_id: String,
    /// When this request, not the containing card, can no longer be granted.
    pub expires_at: i64,
    pub agent: Option<AgentLine>,
    pub asked_from: Option<String>,
    /// The secret's name and, under it, its kind. An ssh key has none: its
    /// key line names it.
    pub secret: Option<(String, String)>,
    /// Where the secret goes, for the card's picture of the request. The
    /// rows and lines below still say it in full.
    pub place: Option<Place>,
    pub use_lines: Vec<String>,
    /// A program's rows, as label and value; the command's value is drawn
    /// monospaced.
    pub rows: Vec<(String, String)>,
    /// One run whose paths and argument lines must be shown separately.
    pub program_input: Option<ProgramInputView>,
    /// What the agent says about what sudo will do, drawn apart and softer
    /// than the facts above: the agent's claims, not the statement's facts.
    pub claims: Vec<String>,
    pub coverage: Option<String>,
    pub durations: Vec<Duration>,
    /// The signed records behind some of the durations, when the request
    /// offers them ([`FleetUse::records`]); empty on every other request.
    pub records: Vec<RecordView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramInputView {
    pub paths: Vec<String>,
    pub arguments: Vec<String>,
}

/// What allowing a request with one of its records means, where that differs
/// from what its other rows say.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordView {
    pub grant_id: String,
    pub duration: Duration,
    /// Whether it covers the Fonso's workers, too, and the line saying so.
    pub workers: bool,
    pub coverage: &'static str,
    /// What it lets them do, in place of [`ItemView::use_lines`], when it also
    /// covers signing in with a saved login: it names whom it covers, too.
    pub signs_in: Option<String>,
    computers: Vec<ListedComputer>,
}

/// The label of the row naming the one computer a request holds on.
pub const COMPUTER: &str = "Computer";
/// The same for a permission that holds on several.
pub const COMPUTERS: &str = "Computers";

impl RecordView {
    /// The row naming every computer the record holds on: its label, and the
    /// names in the order they are signed, but `holder`, the machine whose
    /// list holds the card, first. None when the record is for that computer
    /// alone, which the request's own Computer row names already.
    pub fn computers(&self, holder: Option<&str>) -> Option<(&'static str, Vec<&str>)> {
        let is_holder = |one: &&ListedComputer| Some(one.machine_id.as_str()) == holder;
        let rest = self.computers.iter().filter(|one| !is_holder(one));
        let listed: Vec<_> = self
            .computers
            .iter()
            .filter(is_holder)
            .chain(rest)
            .collect();
        if listed.iter().all(is_holder) {
            return None;
        }
        let label = if listed.len() == 1 {
            COMPUTER
        } else {
            COMPUTERS
        };
        Some((label, listed.iter().map(|one| one.label.as_str()).collect()))
    }
}

/// The place a request takes a secret to.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub kind: PlaceKind,
    pub name: String,
    /// What of it: the paths a rule covers, or the user a program runs as.
    pub under: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    /// One website, whose name is its host, with the port when it isn't the
    /// usual one.
    Site,
    /// More than one site, or any name under a domain.
    Sites,
    /// The server an ssh key logs in to.
    Server,
    /// The computer sudo runs on.
    Computer,
}

/// The place of a use this app can read; `computer` is the one sudo runs on.
fn place(use_: &SecretUse, computer: impl FnOnce() -> String) -> Option<Place> {
    let sites = |count: usize| Place {
        kind: PlaceKind::Sites,
        name: format!("{count} sites"),
        under: "Listed below".into(),
    };
    Some(match use_ {
        SecretUse::ApiKey { rules, .. } => match rules.as_slice() {
            [] => return None,
            [rule] => Place {
                kind: if rule.host.starts_with("*.") {
                    PlaceKind::Sites
                } else {
                    PlaceKind::Site
                },
                name: rule.address(),
                under: if rule.path_prefix.is_empty() {
                    "Every path".into()
                } else {
                    format!("Only {}", rule.path_prefix)
                },
            },
            many => sites(many.len()),
        },
        SecretUse::Login { origins } => match origins.as_slice() {
            [] => return None,
            [origin] => Place {
                kind: PlaceKind::Site,
                name: origin
                    .split_once("://")
                    .map_or(origin.as_str(), |(_, host)| host)
                    .to_owned(),
                under: "Signs in there".into(),
            },
            many => sites(many.len()),
        },
        SecretUse::Local(local) => match &local.target {
            LocalTarget::Sudo { user } => Place {
                kind: PlaceKind::Computer,
                name: computer(),
                under: format!("As {user}"),
            },
            LocalTarget::Ssh { user, host, port } => Place {
                kind: PlaceKind::Server,
                name: if *port == 22 {
                    host.clone()
                } else {
                    format!("{host}, port {port}")
                },
                under: format!("As {user}"),
            },
            LocalTarget::ProgramInput(_) => return None,
        },
        SecretUse::Other(_) => return None,
    })
}

/// Who asked, as a line, with the agent whose creature goes beside it when
/// this app knows them.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentLine {
    pub text: String,
    pub agent: Option<String>,
    /// A second line, for an id this app doesn't know.
    pub note: Option<String>,
}

/// The view of `vault`, a card's decoded payload. `head` is the Fonso the
/// card names as its subject, for the statements that name none: a flow's,
/// and a worker's request on this computer.
/// For a card from this computer's own list; see [`view_on`].
pub fn view(
    vault: &Result<VaultCard, String>,
    card_expires: Option<i64>,
    head: Option<&str>,
    names: &impl Names,
) -> VaultView {
    view_on(vault, card_expires, head, names, Route::Here)
}

/// The computer whose list holds a card, as a fleet card names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route<'a> {
    /// This computer's own list.
    Here,
    /// A paired computer's list, by the name the app shows for it once it
    /// has one.
    Paired(Option<&'a str>),
}

/// The label of the row naming the computer whose vault filed a fleet card.
pub const ISSUED_BY: &str = "Issued by";
/// What a fleet card's Computer row says for this computer.
pub const THIS_COMPUTER: &str = "This computer";
/// The same for a paired computer whose name isn't known yet.
pub const ANOTHER_COMPUTER: &str = "Another computer";
/// What a vault approval says when its card is gone and the read can't say why.
pub const LOOK_IN_PERMISSIONS: &str =
    "Couldn’t confirm the approval. Look in Permissions to see whether it counts.";

impl Route<'_> {
    /// The Computer row's value: this computer, the paired computer's name,
    /// or, before its name is known, another computer, never this one.
    pub fn row(self) -> String {
        match self {
            Self::Here => THIS_COMPUTER.to_owned(),
            Self::Paired(Some(name)) => name.to_owned(),
            Self::Paired(None) => ANOTHER_COMPUTER.to_owned(),
        }
    }

    /// The same inside a sentence: this computer, or another one, in lower
    /// case, a paired computer's name exactly as it is.
    pub fn in_sentence(self) -> String {
        match self {
            Self::Here | Self::Paired(None) => self.row().to_lowercase(),
            Self::Paired(Some(name)) => name.to_owned(),
        }
    }
}

/// The same, for a card held on `route`. Only a fleet card shows the
/// route: its Computer row and, for sudo, its question name it.
pub fn view_on(
    vault: &Result<VaultCard, String>,
    card_expires: Option<i64>,
    head: Option<&str>,
    names: &impl Names,
    route: Route<'_>,
) -> VaultView {
    let card = match vault {
        Ok(card) => card,
        Err(why) => {
            return VaultView {
                kind: VaultKind::SecretUse,
                header: None,
                deadline_ms: card_expires,
                items: Vec::new(),
                flow_version: None,
                problem: Some(why.clone()),
            };
        }
    };
    match card {
        VaultCard::SecretUse { items } => {
            let local = match items.as_slice() {
                [item] => match &item.decoded.use_ {
                    SecretUse::Local(local) => Some((local, &item.decoded)),
                    _ => None,
                },
                _ => None,
            };
            let header = if let Some((local, statement)) = local {
                local_header(local, statement, names)
            } else if let [item] = items.as_slice() {
                signs_in(&item.decoded)
                    .unwrap_or_else(|| wants(&item_view(&item.decoded, head, names)))
            } else {
                format!("A Fonso wants to use {} secrets", items.len())
            };
            VaultView {
                kind: VaultKind::SecretUse,
                header: Some(header),
                deadline_ms: deadline(items.iter().map(|i| &i.decoded), card_expires),
                items: items
                    .iter()
                    .map(|item| item_view(&item.decoded, head, names))
                    .collect(),
                flow_version: None,
                problem: None,
            }
        }
        VaultCard::FlowSecrets { flow, items } => {
            let asking = items
                .first()
                .and_then(|item| item.decoded.asking_member_id.as_deref());
            let version = match asking {
                Some(member) => format!(
                    "Version {} on {}",
                    flow.version,
                    names
                        .computer(member)
                        .unwrap_or_else(|| "another computer".into())
                ),
                None => format!("Version {}", flow.version),
            };
            VaultView {
                kind: VaultKind::Flow,
                header: None,
                deadline_ms: deadline(items.iter().map(|i| &i.decoded), card_expires),
                items: items
                    .iter()
                    .map(|item| item_view(&item.decoded, head, names))
                    .collect(),
                flow_version: Some(version),
                problem: None,
            }
        }
        VaultCard::Access(access) => VaultView {
            kind: VaultKind::Access,
            header: None,
            deadline_ms: Some(access.expires_at_ms),
            items: Vec::new(),
            flow_version: None,
            problem: None,
        },
        VaultCard::FleetSecretUse(fleet) => fleet_view(fleet, card_expires, names, route),
    }
}

/// A fleet card, shown as a secret-use card with its one statement. Its
/// rows name the computer whose list holds it, then the computer whose
/// vault filed it, before a program's own rows. A statement that names no
/// Fonso is the vault's own request: it shows no Fonso row, no line about
/// which Fonso or workers it covers, and, for an API key, no question saying
/// a Fonso wants it, so the card's own prompt asks.
fn fleet_view(
    fleet: &FleetUse,
    card_expires: Option<i64>,
    names: &impl Names,
    route: Route<'_>,
) -> VaultView {
    let statement = &fleet.item.decoded;
    let named = statement.agent_id.is_some();
    let header = match &statement.use_ {
        SecretUse::Local(local) => Some(match &local.target {
            LocalTarget::Sudo { .. } => sudo_question(&route.in_sentence()),
            _ => local_header(local, statement, names),
        }),
        _ => {
            signs_in(statement).or_else(|| named.then(|| wants(&item_view(statement, None, names))))
        }
    };
    let mut item = item_view(statement, None, names);
    if matches!(&statement.use_, SecretUse::Local(_)) {
        item.place = place(&statement.use_, || route.row());
    }
    if !named {
        item.agent = None;
        // A line saying the grant covers a Fonso or its workers would claim
        // one; a scope that names neither keeps its line.
        let claims_a_fonso = matches!(
            (
                statement.coverage,
                statement.scope.as_ref().map(|scope| scope.kind.as_str())
            ),
            (Some(Coverage::AgentAndWorkers), _) | (Some(Coverage::Scope), Some("head" | "worker"))
        );
        if claims_a_fonso {
            item.coverage = None;
        }
    }
    // A card that offers records doesn't name the computer that filed it,
    // which is the one whose list holds it.
    let issuer = match route {
        _ if !fleet.offers_records() => issued_by(&fleet.computer),
        Route::Here => names.this_computer().unwrap_or_else(|| route.row()),
        Route::Paired(_) => route.row(),
    };
    item.records = fleet
        .records
        .iter()
        .map(|record| RecordView {
            grant_id: record.grant_id.clone(),
            duration: record.duration,
            workers: record.workers,
            coverage: match record.workers {
                true => coverage_line(Coverage::AgentAndWorkers, None),
                false => coverage_line(Coverage::Scope, Some("head")),
            },
            signs_in: item.agent.as_ref().and_then(|agent| {
                let workers = if record.workers {
                    " and its workers"
                } else {
                    ""
                };
                may_sign_in(statement, &format!("{}{workers}", agent.text))
            }),
            computers: record.computers.clone(),
        })
        .collect();
    for record in &fleet.records {
        if !item.durations.contains(&record.duration) {
            item.durations.push(record.duration);
        }
    }
    item.durations = narrowest_first(&item.durations);
    let computer = if item.program_input.is_some() {
        match route {
            Route::Here => names.this_computer().unwrap_or_else(|| issuer.clone()),
            Route::Paired(name) => name.map_or_else(|| issuer.clone(), str::to_owned),
        }
    } else {
        route.row()
    };
    let shows_issuer = item.program_input.is_none() || computer != issuer;
    item.rows = std::iter::once((COMPUTER.to_string(), computer))
        .chain(shows_issuer.then(|| (ISSUED_BY.to_string(), issuer)))
        .chain(match &statement.use_ {
            SecretUse::Local(local) => program_rows(local),
            _ => Vec::new(),
        })
        .collect();
    VaultView {
        kind: VaultKind::SecretUse,
        header,
        deadline_ms: deadline(std::iter::once(statement), card_expires),
        items: vec![item],
        flow_version: None,
        problem: None,
    }
}

/// The computer whose vault filed a fleet card, as the grant cards name a
/// computer: its name, and its short id beside a name another computer in
/// the list shares, unless the name is one Approvals made up.
pub fn issued_by(computer: &ServedComputer) -> String {
    if computer.clash && computer.name_source != "unknown" {
        format!("{} \u{b7} {}", computer.name, computer.short_id)
    } else {
        computer.name.clone()
    }
}

/// The question of a request to use the saved login `name`, which says where
/// it signs in when that is one address. Of an `https` address only the host
/// shows, with a port that isn't the usual one; any other address shows
/// whole, since what is typed there can be read on the way.
pub(crate) fn sign_in_question<S: AsRef<str>>(name: &str, origins: &[S]) -> String {
    let site = match origins {
        [origin] => {
            let origin = origin.as_ref();
            let host = origin.strip_prefix("https://");
            let host = host.map(|host| host.strip_suffix(":443").unwrap_or(host));
            format!(" to {}", host.unwrap_or(origin))
        }
        _ => String::new(),
    };
    format!("Sign in{site} with the saved login \u{201c}{name}\u{201d}?")
}

/// [`sign_in_question`] for a statement about a saved login.
fn signs_in(statement: &SecretStatement) -> Option<String> {
    match (&statement.use_, &statement.secret) {
        (SecretUse::Login { origins }, Some(secret)) if !origins.is_empty() => {
            Some(sign_in_question(&secret.name, origins))
        }
        _ => None,
    }
}

/// What `statement` lets `who` do when its yes also covers signing in with a
/// saved login; none for any other statement, whose words stay as they were.
fn may_sign_in(statement: &SecretStatement, who: &str) -> Option<String> {
    match (&statement.use_, &statement.secret) {
        (SecretUse::Login { origins }, Some(secret)) if statement.sign_in => Some(
            crate::saved_login_sign_in::sentence(who, origins, &secret.name),
        ),
        _ => None,
    }
}

/// The question of a request for one secret, by the name of a Fonso this
/// app knows.
fn wants(item: &ItemView) -> String {
    match &item.agent {
        Some(AgentLine {
            text,
            agent: Some(_),
            ..
        }) => format!("{text} wants to use a secret"),
        _ => "A Fonso wants to use a secret".to_owned(),
    }
}

impl VaultView {
    /// Puts the name of the job under the worker that asks.
    pub fn with_job(mut self, job: Option<&str>) -> Self {
        let workers = self.items.iter_mut().filter_map(|item| item.agent.as_mut());
        for line in workers.filter(|line| line.agent.is_some()) {
            if line.note.is_none() {
                line.note = job.map(|job| format!("Its job: {job}"));
            }
        }
        self
    }
}

fn deadline<'a>(
    statements: impl Iterator<Item = &'a SecretStatement>,
    card_expires: Option<i64>,
) -> Option<i64> {
    statements
        .map(|statement| statement.request_expires_at_ms)
        .min()
        .or(card_expires)
}

fn item_view(statement: &SecretStatement, head: Option<&str>, names: &impl Names) -> ItemView {
    let worker = statement
        .scope
        .as_ref()
        .is_some_and(|scope| scope.kind == "worker");
    let agent = match (&statement.flow, head) {
        // A flow's statements name no agent; the card's subject does.
        (Some(_), Some(head)) => Some(agent_line(Some(head), false, names)),
        (Some(_), None) => None,
        // A worker's request on this computer names only that a worker asks,
        // and the card's subject names its Fonso. Where the request itself
        // is no worker's, the subject never fills in for a missing name.
        (None, head) => {
            let id = statement.agent_id.as_deref().or(head.filter(|_| worker));
            Some(agent_line(id, worker, names))
        }
    };
    let asked_from = statement.asking_member_id.as_deref().map(|member| {
        names.computer(member).map_or_else(
            || "Asked from another computer".to_string(),
            |name| format!("Asked from {name}"),
        )
    });
    // A statement that names nobody has nobody to say it of.
    let who = agent.as_ref().filter(|_| statement.agent_id.is_some());
    let signs_in = who.and_then(|who| may_sign_in(statement, &who.text));
    let program_input = match &statement.use_ {
        SecretUse::Local(LocalUse {
            target: LocalTarget::ProgramInput(run),
            ..
        }) => Some(ProgramInputView {
            paths: std::iter::once(&run.path)
                .chain(&run.file)
                .cloned()
                .collect(),
            arguments: run.argument_lines.clone(),
        }),
        _ => None,
    };
    ItemView {
        request_id: statement.request_id.clone(),
        expires_at: statement.request_expires_at_ms,
        agent,
        asked_from,
        secret: statement.secret.as_ref().map(|secret| {
            // A stored Sign-ins & keys entry is named by its label,
            // which is the part of its id after the provider. The
            // provider's default entry has none, and reads as the kind.
            let under = statement
                .credential_id
                .as_deref()
                .and_then(entry_label)
                .map_or_else(
                    || kind_label(&secret.kind).to_string(),
                    |label| format!("Key: {label}"),
                );
            (secret.name.clone(), under)
        }),
        place: place(&statement.use_, || computer_name(names)),
        use_lines: match (&statement.use_, &statement.secret, signs_in) {
            (SecretUse::Local(local), Some(secret), _) if program_input.is_some() => vec![format!(
                "{} gets “{}” itself. CortexKit can’t check what it does with it.",
                local.program,
                crate::visible_text::confirmation(&secret.name)
            )],
            (_, _, Some(sentence)) => vec![sentence],
            _ => use_lines(&statement.use_, statement.version),
        },
        rows: match &statement.use_ {
            SecretUse::Local(local) => local_rows(local, names),
            _ => Vec::new(),
        },
        program_input,
        claims: match &statement.use_ {
            SecretUse::Local(local) => local_claims(local),
            _ => Vec::new(),
        },
        coverage: statement.coverage.map(|coverage| {
            coverage_line(
                coverage,
                statement.scope.as_ref().map(|scope| scope.kind.as_str()),
            )
            .to_string()
        }),
        durations: narrowest_first(&statement.durations),
        records: Vec::new(),
    }
}

fn agent_line(id: Option<&str>, worker: bool, names: &impl Names) -> AgentLine {
    let Some(id) = id else {
        return AgentLine {
            text: "No Fonso was named".into(),
            agent: None,
            note: None,
        };
    };
    match (names.agent(id), worker) {
        (Some(name), false) => AgentLine {
            text: name,
            agent: Some(id.into()),
            note: None,
        },
        (Some(name), true) => AgentLine {
            text: format!("A worker of {name}"),
            agent: Some(id.into()),
            note: None,
        },
        (None, false) => AgentLine {
            text: id.into(),
            agent: None,
            note: Some("Not one of your Fonsos.".into()),
        },
        (None, true) => AgentLine {
            text: "A worker of a Fonso this computer doesn\u{2019}t know".into(),
            agent: None,
            note: None,
        },
    }
}

/// The label of a Sign-ins & keys entry: what its id holds after the kind
/// and the provider, as `work` in `apikey:openai:work`. The provider's
/// default entry, `apikey:openai`, has none.
pub fn entry_label(id: &str) -> Option<&str> {
    let mut parts = id.splitn(3, ':');
    let (_kind, _provider) = (parts.next()?, parts.next()?);
    parts.next().filter(|label| !label.is_empty())
}

/// The secret's kind under its name.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "agent_api_key" => "API key",
        "site_login" => "Site login",
        "local_program" => "Password for sudo",
        _ => "Unknown kind",
    }
}

/// Where and how the secret is used. A version 1 or 2 statement covers one
/// host and path; version 3 lists rules exactly as signed, and version 4
/// whichever of the two forms it was written in.
pub fn use_lines(use_: &SecretUse, version: StatementVersion) -> Vec<String> {
    let extended = extended(use_, version);
    match use_ {
        SecretUse::ApiKey {
            rules, location, ..
        } => {
            let (first, then) = location_lines(location);
            let mut lines: Vec<String> = first.into_iter().collect();
            if extended {
                for rule in rules {
                    lines.push(rule.text());
                    if let Some(domain) = rule.host.strip_prefix("*.") {
                        lines.push(format!("Covers any one name directly under {domain}."));
                    }
                }
            } else {
                lines.extend(rules.iter().map(Rule::used_on));
            }
            lines.extend(then);
            lines
        }
        SecretUse::Login { origins } => {
            if extended {
                origins.clone()
            } else {
                origins
                    .iter()
                    .map(|origin| format!("Signs in at {origin}."))
                    .collect()
            }
        }
        // A program's facts are rows ([`local_rows`]) and its key's lines.
        SecretUse::Local(local) => local_lines(local),
        // Its use is opaque: claiming a host or a header for it would be a guess.
        SecretUse::Other(_) => Vec::new(),
    }
}

/// Whether a statement's use is in the extended form. A version 4 statement
/// writes the simple form exactly when it names one fixed host, or one
/// origin, which the reader has checked.
fn extended(use_: &SecretUse, version: StatementVersion) -> bool {
    match (version, use_) {
        (StatementVersion::V3, _) => true,
        (StatementVersion::V4, SecretUse::ApiKey { rules, .. }) => {
            rules.len() > 1 || rules.iter().any(|rule| rule.host.starts_with("*."))
        }
        (StatementVersion::V4, SecretUse::Login { origins }) => origins.len() > 1,
        _ => false,
    }
}

/// The computer a program runs on: the computer whose approval module
/// (Cingulate) filed the card. This app reads only this computer's cards, so
/// it is this computer.
fn computer_name(names: &impl Names) -> String {
    names
        .this_computer()
        .unwrap_or_else(|| "this computer".into())
}

/// Where ssh logs in: the user, `@` and the host, an IPv6 host in brackets,
/// and the port only when it isn't ssh's own.
fn ssh_target(user: &str, host: &str, port: u64) -> String {
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if port == 22 {
        format!("{user}@{host}")
    } else {
        format!("{user}@{host}:{port}")
    }
}

fn local_header(local: &LocalUse, statement: &SecretStatement, names: &impl Names) -> String {
    match &local.target {
        LocalTarget::Sudo { .. } => sudo_question(&computer_name(names)),
        LocalTarget::Ssh { user, host, port } => {
            format!(
                "Log in to {} with the ssh key?",
                ssh_target(user, host, *port)
            )
        }
        LocalTarget::ProgramInput(_) => {
            let password = crate::visible_text::confirmation(
                statement
                    .secret
                    .as_ref()
                    .map_or("", |secret| secret.name.as_str()),
            );
            let program = &local.program;
            match statement.agent_id.as_deref() {
                Some(id) => {
                    let who = names
                        .agent(id)
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| "A Fonso".into());
                    let who = crate::visible_text::confirmation(&who);
                    format!("{who} wants to run {program} with “{password}”")
                }
                None => format!("Run {program} with “{password}”?"),
            }
        }
    }
}

pub(crate) fn sudo_question(computer: &str) -> String {
    format!("Use the sudo password on {computer}?")
}

/// The program's rows, the same five for sudo and ssh.
fn local_rows(local: &LocalUse, names: &impl Names) -> Vec<(String, String)> {
    let mut rows = vec![("Computer".to_string(), computer_name(names))];
    rows.extend(program_rows(local));
    rows
}

/// The rows after the computer's: what runs, as whom, and where.
fn program_rows(local: &LocalUse) -> Vec<(String, String)> {
    let target = match &local.target {
        LocalTarget::Sudo { user } => user.clone(),
        LocalTarget::Ssh { user, host, port } => ssh_target(user, host, *port),
        LocalTarget::ProgramInput(_) => return vec![("Folder".into(), local.workdir.clone())],
    };
    [
        ("Program", local.program.clone()),
        ("Command", local.command.clone()),
        ("Target", target),
        ("Folder", local.workdir.clone()),
    ]
    .into_iter()
    .map(|(label, value)| (label.to_string(), value))
    .collect()
}

/// The lines after the rows: whom sudo runs as, or which key signs.
fn local_lines(local: &LocalUse) -> Vec<String> {
    match (&local.target, &local.key) {
        (LocalTarget::Sudo { user }, _) => {
            vec![format!(
                "Runs as {user}, outside {module}\u{2019}s sandbox.",
                module = crate::module_names::AFT
            )]
        }
        (LocalTarget::Ssh { .. }, Some(key)) => {
            let mut lines = vec![
                format!("Key: {}", key.credential_id),
                key.fingerprint.clone(),
            ];
            if git_over_ssh(&local.command) {
                lines.push("git over ssh".into());
            }
            lines
        }
        (LocalTarget::Ssh { .. }, None) | (LocalTarget::ProgramInput(_), _) => Vec::new(),
    }
}

/// What the agent says about sudo's command, as its own claims.
fn local_claims(local: &LocalUse) -> Vec<String> {
    // A Fonso may leave either empty.
    let said = |words: &Option<String>| words.clone().filter(|words| !words.trim().is_empty());
    let mut claims = Vec::new();
    if let Some(purpose) = said(&local.purpose) {
        claims.push(format!("The Fonso says: {purpose}"));
    }
    if let Some(expects) = said(&local.expects) {
        claims.push(format!("The Fonso expects: {expects}"));
    }
    claims.extend(local.undoable.as_deref().map(|undoable| {
        match undoable {
            "yes" => "The Fonso says this can be undone.",
            "no" => "The Fonso says this can\u{2019}t be undone.",
            _ => "The Fonso says it doesn\u{2019}t know whether this can be undone.",
        }
        .to_string()
    }));
    claims
}

/// Whether an ssh command is only git talking to a server: `ssh` with no
/// options but `-T`, `-q` and `-p <port>`, a host, and exactly
/// `git-receive-pack <path>` or `git-upload-pack <path>`, with nothing a
/// shell would read as more than words.
pub fn git_over_ssh(command: &str) -> bool {
    if command.chars().any(|c| {
        matches!(
            c,
            ';' | '&' | '|' | '`' | '$' | '(' | ')' | '<' | '>' | '\\' | '\n'
        )
    }) {
        return false;
    }
    let mut words = command.split_whitespace();
    if words.next() != Some("ssh") {
        return false;
    }
    let mut host = None;
    while let Some(word) = words.next() {
        match word {
            "-T" | "-q" => {}
            "-p" => {
                if !words.next().is_some_and(|port| port.parse::<u16>().is_ok()) {
                    return false;
                }
            }
            option if option.starts_with('-') => return false,
            word => {
                host = Some(word);
                break;
            }
        }
    }
    let rest: Vec<&str> = words.collect();
    host.is_some() && matches!(rest.as_slice(), ["git-receive-pack" | "git-upload-pack", _])
}

/// The location's sentence, as (drawn before the hosts, drawn after them):
/// a Basic sign-in names the user first, every other location follows.
pub(crate) fn location_lines(location: &str) -> (Option<String>, Option<String>) {
    if let Some(user) = location.strip_prefix("authorization_basic:") {
        return (Some(format!("Sign in as {user} with this token")), None);
    }
    let line = if location == "authorization_bearer" {
        "Key goes in the Authorization header, as a bearer token".to_string()
    } else if let Some(name) = location.strip_prefix("header:") {
        format!("Key goes in the {name} header")
    } else if let Some(name) = location.strip_prefix("query:") {
        format!("Key goes in the {name} query parameter")
    } else if let Some(pointer) = location.strip_prefix("json_pointer:") {
        format!("Key goes in the JSON body at {pointer}")
    } else {
        location.to_string()
    };
    (None, Some(line))
}

fn coverage_line(coverage: Coverage, scope_kind: Option<&str>) -> &'static str {
    match (coverage, scope_kind) {
        (Coverage::AgentAndWorkers, _) => "Covers the Fonso and all its workers.",
        (Coverage::Scope, Some("head")) => "Covers only this Fonso, not its workers.",
        (Coverage::Scope, Some("worker")) => "Covers only this worker.",
        (Coverage::Scope, _) => "Covers only what asked.",
    }
}

/// A GitHub permission as a person reads it: "pull_requests" is "Pull requests".
/// A duration chip's label: the Credential Vault's one list for every
/// surface, the words of its own computer-check sentence. `session` lasts
/// 24 hours, so it reads "For a day".
pub fn duration_label(duration: Duration) -> &'static str {
    match duration {
        Duration::Once => "Once",
        Duration::Hour => "For an hour",
        Duration::Session => "For a day",
        Duration::Permanent => "Until you revoke it",
        Duration::Version => "Until its next version",
    }
}

fn rank(duration: &Duration) -> u8 {
    match duration {
        Duration::Once => 0,
        Duration::Hour => 1,
        Duration::Session => 2,
        Duration::Permanent => 3,
        Duration::Version => 4,
    }
}

fn narrowest_first(durations: &[Duration]) -> Vec<Duration> {
    let mut sorted = durations.to_vec();
    sorted.sort_by_key(rank);
    sorted
}

/// The durations every switched-on item offers, narrowest first. Empty when
/// they share none, or none is switched on.
pub fn shared_durations(items: &[ItemView], included: &[String]) -> Vec<Duration> {
    let mut on = items
        .iter()
        .filter(|item| included.contains(&item.request_id));
    let Some(first) = on.next() else {
        return Vec::new();
    };
    let rest: Vec<_> = on.collect();
    first
        .durations
        .iter()
        .copied()
        .filter(|duration| rest.iter().all(|item| item.durations.contains(duration)))
        .collect()
}

/// The duration to show picked: the person's choice while it is still
/// offered, else the narrowest offered.
pub fn picked(shared: &[Duration], chosen: Option<Duration>) -> Option<Duration> {
    chosen
        .filter(|chosen| shared.contains(chosen))
        .or_else(|| shared.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::consent::card;
    use serde_json::Value;

    struct Known;

    impl Names for Known {
        fn agent(&self, id: &str) -> Option<String> {
            (id == "agent-A").then(|| "Alma".into())
        }
        fn computer(&self, _: &str) -> Option<String> {
            None
        }
        fn this_computer(&self) -> Option<String> {
            Some("studio".into())
        }
    }

    fn listed(bytes: &[u8]) -> crate::wire::consent::Card {
        let value: Value = serde_json::from_slice(bytes).unwrap();
        card(&value["reply"]["result"]["records"][0]).unwrap()
    }

    /// The heading names the Fonso when this app knows it. A request from
    /// one it doesn't know says "A Fonso", never the bare id.
    #[test]
    fn a_secret_use_card_names_who_asks_and_reads_as_the_phone_reads_it() {
        let card = listed(fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json"));
        let mut unknown = card.clone();
        let Ok(VaultCard::SecretUse { items }) = unknown.vault.as_mut().unwrap() else {
            panic!("a secret-use card")
        };
        items[0].decoded.agent_id = Some("agent-unknown".into());
        let unknown = super::view(unknown.vault.as_ref().unwrap(), None, None, &Known);
        assert_eq!(
            unknown.header.as_deref(),
            Some("A Fonso wants to use a secret")
        );
        let view = view(card.vault.as_ref().unwrap(), card.expires_at, None, &Known);
        assert_eq!(view.header.as_deref(), Some("Alma wants to use a secret"));
        let item = &view.items[0];
        assert_eq!(item.agent.as_ref().unwrap().text, "Alma");
        assert_eq!(item.secret, Some(("key".into(), "API key".into())));
        assert_eq!(
            item.use_lines,
            [
                "Used on x.test, under /repos/a",
                "Key goes in the X-Api-Key header"
            ]
        );
        assert_eq!(
            item.coverage.as_deref(),
            Some("Covers only this Fonso, not its workers.")
        );
        assert_eq!(
            item.durations,
            [
                Duration::Once,
                Duration::Hour,
                Duration::Session,
                Duration::Permanent
            ]
        );
        assert_eq!(view.deadline_ms, Some(1_700_000_600_000));
    }

    /// A saved login's card asks what the yes does; every other secret keeps
    /// its question.
    #[test]
    fn a_saved_logins_card_asks_to_sign_in_where_it_does() {
        let card = listed(fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json"));
        let asks = |origins: &[&str]| {
            let mut vault = card.vault.clone().unwrap();
            let Ok(VaultCard::SecretUse { items }) = &mut vault else {
                panic!("a secret-use card")
            };
            items[0].decoded.use_ = SecretUse::Login {
                origins: origins.iter().map(|&origin| origin.into()).collect(),
            };
            view(&vault, None, None, &Known).header.unwrap()
        };
        for (origins, question) in [
            (
                &["https://example.com"][..],
                "Sign in to example.com with the saved login \u{201c}key\u{201d}?",
            ),
            (
                &["https://example.com:443"],
                "Sign in to example.com with the saved login \u{201c}key\u{201d}?",
            ),
            (
                &["https://example.com:8443"],
                "Sign in to example.com:8443 with the saved login \u{201c}key\u{201d}?",
            ),
            (
                &["http://nas.example:5000"],
                "Sign in to http://nas.example:5000 with the saved login \u{201c}key\u{201d}?",
            ),
            (
                &["https://a.test", "https://b.test"],
                "Sign in with the saved login \u{201c}key\u{201d}?",
            ),
            (&[], "Alma wants to use a secret"),
        ] {
            assert_eq!(asks(origins), question);
        }
    }

    #[test]
    fn a_flow_reads_its_version_and_its_head() {
        let card = listed(fixture_bytes!(
            "desktop-dev-cards-v1/flow-install-list.json"
        ));
        let flow = view(
            card.vault.as_ref().unwrap(),
            card.expires_at,
            Some("agent-A"),
            &Known,
        );
        assert_eq!(flow.flow_version.as_deref(), Some("Version 7"));
        assert_eq!(flow.items.len(), 2);
        assert_eq!(flow.items[0].agent.as_ref().unwrap().text, "Alma");
        assert!(flow.items[0].coverage.is_none());
    }

    #[test]
    fn locations_and_rules_read_in_the_phones_words() {
        let api = |rules: &[(&str, &str)], location: &str| SecretUse::ApiKey {
            rules: rules
                .iter()
                .map(|(host, path)| Rule::of(host, path))
                .collect(),
            location: location.into(),
            methods: Vec::new(),
        };
        assert_eq!(
            use_lines(
                &api(&[("x.test", "")], "authorization_bearer"),
                StatementVersion::V1
            ),
            [
                "Used on x.test, every path",
                "Key goes in the Authorization header, as a bearer token"
            ]
        );
        assert_eq!(
            use_lines(
                &api(&[("x.test", "/a")], "authorization_basic:bot"),
                StatementVersion::V2
            ),
            ["Sign in as bot with this token", "Used on x.test, under /a"]
        );
        assert_eq!(
            use_lines(
                &api(&[("*.x.test", ""), ("y.test", "/b")], "query:key"),
                StatementVersion::V3
            ),
            [
                "*.x.test",
                "Covers any one name directly under x.test.",
                "y.test/b",
                "Key goes in the key query parameter"
            ]
        );
        assert_eq!(
            use_lines(
                &SecretUse::Login {
                    origins: vec!["https://x.test".into()]
                },
                StatementVersion::V1
            ),
            ["Signs in at https://x.test."]
        );
    }

    /// Two places that differ only in the port are two lines, on a card and
    /// in the count of its sites.
    #[test]
    fn places_that_differ_in_the_port_alone_stay_two_lines() {
        use crate::wire::secret_rule::Port;
        let at = |port| Rule {
            port: Port::new(port),
            ..Rule::of("nas.home.example", "/v1")
        };
        let both = SecretUse::ApiKey {
            rules: vec![at(443), at(8443)],
            location: "authorization_bearer".into(),
            methods: Vec::new(),
        };
        let lines = [
            "nas.home.example/v1",
            "nas.home.example:8443/v1",
            "Key goes in the Authorization header, as a bearer token",
        ];
        assert_eq!(use_lines(&both, StatementVersion::V3), lines);
        assert_eq!(use_lines(&both, StatementVersion::V4), lines);
        assert_eq!(place(&both, String::new).unwrap().name, "2 sites");
        let one = SecretUse::ApiKey {
            rules: vec![at(8443)],
            location: "authorization_bearer".into(),
            methods: Vec::new(),
        };
        assert_eq!(
            use_lines(&one, StatementVersion::V1)[0],
            "Used on nas.home.example:8443, under /v1"
        );
        let place = place(&one, String::new).unwrap();
        assert_eq!(
            (&*place.name, &*place.under),
            ("nas.home.example:8443", "Only /v1")
        );
    }

    fn served(bytes: &[u8]) -> crate::wire::consent::Card {
        let value: Value = serde_json::from_slice(bytes).unwrap();
        card(&value["result"]["records"][0]).unwrap()
    }

    /// sudo through the vault reads as the phone reads it: its question,
    /// its five rows, whom it runs as, and the agent's claims apart.
    #[test]
    fn a_sudo_card_reads_its_rows_and_the_agents_claims() {
        let card = served(fixture_bytes!(
            "local-secret-cards-served-v1.3/sudo-vault-list-pending.json"
        ));
        let view = view(card.vault.as_ref().unwrap(), card.expires_at, None, &Known);
        assert_eq!(view.problem, None);
        assert_eq!(
            view.header.as_deref(),
            Some("Use the sudo password on studio?")
        );
        let item = &view.items[0];
        assert_eq!(item.secret.as_ref().unwrap().1, "Password for sudo");
        let rows: Vec<&str> = item.rows.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(rows, ["Computer", "Program", "Command", "Target", "Folder"]);
        assert_eq!(item.rows[0].1, "studio");
        assert_eq!(
            item.use_lines,
            ["Runs as root, outside Agent Foundational Toolkit\u{2019}s sandbox."]
        );
        assert_eq!(item.claims.len(), 3);
        assert!(item.claims[0].starts_with("The Fonso says: "));
        assert_eq!(item.durations, [Duration::Once]);
    }

    #[test]
    fn a_fonsos_empty_words_make_no_claim() {
        let said = |purpose: &str, expects: &str| {
            local_claims(&LocalUse {
                program: "sudo".into(),
                command: "id".into(),
                workdir: "/".into(),
                target: LocalTarget::Sudo {
                    user: "root".into(),
                },
                purpose: Some(purpose.into()),
                expects: Some(expects.into()),
                undoable: None,
                key: None,
            })
        };
        assert!(said("", " ").is_empty());
        assert_eq!(said("", "A user id"), ["The Fonso expects: A user id"]);
    }

    /// An ssh key's card names its target in the question, has no secret
    /// row, and lists the key and its fingerprint.
    #[test]
    fn an_ssh_card_names_its_target_and_its_key() {
        let card = served(fixture_bytes!(
            "local-secret-cards-served-v1.3/ssh-vault-list-pending.json"
        ));
        let view = view(card.vault.as_ref().unwrap(), card.expires_at, None, &Known);
        assert_eq!(view.problem, None);
        let header = view.header.unwrap();
        assert!(header.starts_with("Log in to ") && header.ends_with(" with the ssh key?"));
        let item = &view.items[0];
        assert_eq!(item.secret, None);
        assert!(item.use_lines[0].starts_with("Key: "));
        assert!(item.use_lines[1].starts_with("SHA256:"));
        assert!(item.claims.is_empty());
        assert_eq!(
            item.durations,
            [Duration::Once, Duration::Hour, Duration::Session]
        );
    }

    #[test]
    fn an_ssh_target_brackets_ipv6_and_names_only_another_port() {
        assert_eq!(ssh_target("alice", "127.0.0.1", 22), "alice@127.0.0.1");
        assert_eq!(ssh_target("alice", "::1", 22), "alice@[::1]");
        assert_eq!(ssh_target("git", "x.test", 2222), "git@x.test:2222");
    }

    /// Only git talking to a server reads as "git over ssh".
    #[test]
    fn git_over_ssh_is_only_git_with_nothing_else() {
        assert!(git_over_ssh(
            "ssh -T git@x.test git-upload-pack 'org/repo.git'"
        ));
        assert!(git_over_ssh(
            "ssh -q -p 2222 git@x.test git-receive-pack repo.git"
        ));
        assert!(!git_over_ssh("ssh alice@127.0.0.1"));
        assert!(!git_over_ssh(
            "ssh -o ProxyCommand=x git@x.test git-upload-pack r"
        ));
        assert!(!git_over_ssh("ssh git@x.test git-upload-pack r; rm -rf ~"));
        // Each of these still has the right words, so only the shell's
        // characters tell them apart.
        assert!(!git_over_ssh("ssh git@x.test git-upload-pack $(id)"));
        assert!(!git_over_ssh("ssh git@x.test git-upload-pack r;id"));
        assert!(!git_over_ssh("ssh git@x.test git-upload-pack `id`"));
        assert!(!git_over_ssh("ssh git@x.test git-upload-pack r extra"));
        assert!(!git_over_ssh("ssh -p port git@x.test git-upload-pack r"));
    }

    #[test]
    fn durations_are_the_ones_every_switched_on_request_shares() {
        let item = |id: &str, durations: &[Duration]| ItemView {
            expires_at: i64::MAX,
            request_id: id.into(),
            agent: None,
            asked_from: None,
            place: None,
            secret: None,
            rows: Vec::new(),
            program_input: None,
            claims: Vec::new(),
            use_lines: Vec::new(),
            coverage: None,
            durations: durations.to_vec(),
            records: Vec::new(),
        };
        let items = [
            item("a", &[Duration::Once, Duration::Hour]),
            item("b", &[Duration::Hour, Duration::Permanent]),
        ];
        let both = ["a".to_string(), "b".to_string()];
        assert_eq!(shared_durations(&items, &both), [Duration::Hour]);
        assert_eq!(
            shared_durations(&items, &["a".to_string()]),
            [Duration::Once, Duration::Hour]
        );
        assert!(shared_durations(&items, &[]).is_empty());
        assert_eq!(
            picked(&[Duration::Once, Duration::Hour], Some(Duration::Hour)),
            Some(Duration::Hour)
        );
        assert_eq!(
            picked(&[Duration::Once], Some(Duration::Hour)),
            Some(Duration::Once)
        );
    }
}
/// What a card says while the vault waits for the computer's check.
pub const CONFIRMATION_WAITING: &str = "Verify it\u{2019}s you to continue.";

/// The line a secret-use or flow-install card shows when this
/// computer holds the vault but doesn't approve its requests itself. The
/// vault's own refusal of an approval says the same, for a press made just
/// before approving here was switched off.
pub const APPROVING_OFF: &str =
    "Approving vault requests on this computer is off. Answer this on your phone.";

pub fn not_home_words(computer: Option<&str>) -> String {
    match computer {
        Some(name) => format!(
            "Approve this on {name} or on your phone. This computer can’t approve for {name}'s vault."
        ),
        None => "Approve this on the computer that holds your vault, or on your phone.".into(),
    }
}

pub fn confirmation_words(
    refusal: &crate::wire::vault_cards::ConfirmationRefusal,
    deleting: bool,
    computer: Option<&str>,
) -> String {
    if let crate::wire::vault_cards::ConfirmationRefusal::NotHome { .. } = refusal {
        return not_home_words(computer);
    }
    let words = confirmation_check_words(refusal).unwrap_or_default();
    if let crate::wire::vault_cards::ConfirmationRefusal::Declined {
        reason: "person", ..
    } = refusal
    {
        let outcome = if deleting {
            "Nothing was deleted."
        } else {
            "Nothing was allowed."
        };
        format!("{words} {outcome}")
    } else {
        words
    }
}

/// What happened in the computer's check, without saying which operation
/// did not go ahead. Recovery dialogs add the outcome of their own step.
pub fn confirmation_check_words(
    refusal: &crate::wire::vault_cards::ConfirmationRefusal,
) -> Option<String> {
    use crate::wire::vault_cards::ConfirmationRefusal::*;
    Some(match refusal {
        Declined {
            reason: "person", ..
        } => "You didn’t confirm.".into(),
        Declined { .. } => match refusal.retry_after_ms() {
            Some(ms) => format!(
                "This computer stopped asking. Try again in {} s.",
                ms.div_ceil(1000)
            ),
            None => "This computer stopped asking. Try again.".into(),
        },
        Unavailable {
            reason: "unsupported_platform",
        } => "This computer can’t confirm approvals yet.".into(),
        Unavailable { .. } => {
            "This computer couldn’t ask you to verify it’s you. Try again in a moment.".into()
        }
        NotHome { .. } => return None,
    })
}

#[test]
fn vault_confirmation_refusal_words_hide_internal_reasons_and_members() {
    use crate::wire::vault_cards::ConfirmationRefusal::*;
    let declined = Declined {
        reason: "person",
        retry_after_ms: None,
    };
    assert_eq!(
        confirmation_words(&declined, false, None),
        "You didn’t confirm. Nothing was allowed."
    );
    assert_eq!(
        confirmation_words(&declined, true, None),
        "You didn’t confirm. Nothing was deleted."
    );
    let stopped = Declined {
        reason: "route_closed",
        retry_after_ms: None,
    };
    assert_eq!(
        confirmation_words(&stopped, false, None),
        "This computer stopped asking. Try again."
    );
    let backoff = Declined {
        reason: "backoff",
        retry_after_ms: Some(2001),
    };
    assert_eq!(
        confirmation_words(&backoff, false, None),
        "This computer stopped asking. Try again in 3 s."
    );
    let unsupported = Unavailable {
        reason: "unsupported_platform",
    };
    assert_eq!(
        confirmation_words(&unsupported, false, None),
        "This computer can’t confirm approvals yet."
    );
    let busy = Unavailable {
        reason: "queue_full",
    };
    assert_eq!(
        confirmation_words(&busy, false, None),
        "This computer couldn’t ask you to verify it’s you. Try again in a moment."
    );
    let remote = NotHome {
        remedy_member: "fed-computer:00000000000000000000000000000021".into(),
    };
    assert_eq!(
        confirmation_words(&remote, false, Some("test-vm")),
        "Approve this on test-vm or on your phone. This computer can’t approve for test-vm's vault."
    );
    assert_eq!(
        confirmation_words(&remote, false, None),
        "Approve this on the computer that holds your vault, or on your phone."
    );
}
