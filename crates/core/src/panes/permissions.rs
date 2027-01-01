//! What the Permissions pane shows on this computer, and what its keyboard reaches.

use crate::clock::Zone;
use crate::computer_labels;
use crate::gate::Operation;
use crate::model::{Model, ago_phrase, left_phrase};
use crate::panes::empty::Empty;
use crate::panes::projects::placement::Labels;
pub(crate) use crate::permission_words::BLOCK_KEPT;
use crate::wire::health::ModuleNames;
pub use crate::wire::permissions::revocable;
use crate::wire::permissions::{
    Effect, EmailAccount, EmailRecipients, Grant, Holder, Identity, Inventory, PENDING,
    Permissions, RemovalScope, Revoke, Saved, ScopeKind,
};

mod about;
mod card;
mod computers;
pub mod display;
pub mod elsewhere;
pub mod everywhere;
pub mod history;
mod last_read;
mod linked;
pub mod unpaired;
pub use linked::filter;
mod mail;
pub use mail::Connections;
mod retention;
mod review;
mod spoken;

pub use about::About;
pub use card::{
    Card, ComputerLine, FAILED_ELSEWHERE, INCOMPLETE, STATUS_UNAVAILABLE, Scopes, SharedRow,
    scopes, shared_row, starts_unfolded,
};
pub use computers::{
    Machines, NO_CONFIRMATION, REVOKE_PENDING, THIS_COMPUTER, UNKNOWN_COMPUTER, answered_line,
    grant_word, reason_sentence, removal_word,
};
pub use retention::{Message, NOT_CONFIRMED, Removals, SENDING};
pub use review::{
    CANCEL, CLOSE, Choice, FOOTER, HEADER, INVALIDATED, ON_ALL_COMPUTERS, ON_THIS_COMPUTER,
    REVOKE_EVERYWHERE, REVOKE_HERE, Review, TITLE, UNKNOWN_HOLDER, WARNING,
    shared_revoke_operation,
};

/// Whether the pane lists `holder`'s permissions. `alfonso` is the Alfonso
/// of the group the pane sits in: a group is the part of a page about one
/// Alfonso, so there the pane lists only what that Alfonso holds and what
/// its workers hold, as the pane already names a worker by the Alfonso it
/// works for. Outside any group (`None`) it lists every permission on this
/// computer.
fn lists(holder: &Holder, alfonso: Option<&str>) -> bool {
    match (alfonso, holder) {
        (None, _) => true,
        (Some(alfonso), Holder::Agent { id: agent, .. } | Holder::Worker(agent)) => {
            agent == alfonso
        }
        (Some(_), _) => false,
    }
}

/// A module's name from the catalog, then the app's fleet names if the
/// catalog has no name. For unknown modules, make words from the id.
fn module_name(names: &ModuleNames, module: &str) -> String {
    names
        .display_name(module)
        .or_else(|| names.own_name(module))
        .or_else(|| crate::module_names::plain(module))
        .map_or_else(
            || crate::panes::settings::module_own_name(module),
            str::to_owned,
        )
}

/// The name in "Everyone in \u{2026}" for a holder of one project folder:
/// the name the permissions module gives the folder, or the folder's own
/// last name, so a folder path ending in a separator still names its folder.
/// The folder may be on another computer, so both separators count,
/// whatever system this app runs on.
fn project_name(root: &str, label: &Option<String>) -> String {
    if let Some(name) = label.as_deref().filter(|name| !name.is_empty()) {
        return name.into();
    }
    let separator = |c: char| c == '/' || c == '\\';
    let trimmed = root.trim_end_matches(separator);
    let last = trimmed.rsplit(separator).next().unwrap_or_default();
    if last.is_empty() {
        root.into()
    } else {
        last.into()
    }
}

/// The Fonso id carried by this permission holder, whether agent or worker.
fn holder_agent(holder: &Holder) -> Option<&str> {
    match holder {
        Holder::Agent { id, .. } | Holder::Worker(id) => Some(id),
        _ => None,
    }
}

/// The self-reported label can never stand in for the installation's id.
pub fn installed_module_name(holder: &Holder) -> Option<String> {
    let Holder::InstalledModule { id, label } = holder else {
        return None;
    };
    Some(match label.as_deref().filter(|label| *label != id) {
        Some(label) => format!("{label} ({id}), a module you installed"),
        None => format!("{id}, a module you installed"),
    })
}

/// Removing a denial may let the installed module work in chats again.
pub fn installed_module_denial(grant: &Grant) -> bool {
    grant.effect == Effect::Deny && matches!(grant.holder, Holder::InstalledModule { .. })
}

/// Who holds a group of permissions, in words. A Fonso the app has no name
/// for, because it is gone or lives on a computer this app can't see, is "A
/// Fonso": its id says nothing to the person.
fn holder_name(holder: &Holder, model: &Model) -> String {
    let name = |agent: &str| {
        model
            .agent(agent)
            .map_or_else(|| "A Fonso".into(), |a| a.name.clone())
    };
    match holder {
        Holder::Agent { id, workers: false } => name(id),
        // A permission the agent holds for its workers as well as itself is
        // a different permission from one it holds alone, so it is named
        // apart, in the words the Secrets page uses for the same coverage.
        Holder::Agent { id, workers: true } => format!("{} and its workers", name(id)),
        Holder::Worker(head) => format!(
            "A worker of {}",
            model.agent(head).map_or("a Fonso", |a| a.name.as_str())
        ),
        Holder::Flow { id, version } => format!("The automation {id}, version {version}"),
        Holder::Operator => "You".into(),
        Holder::Any { label } => label
            .as_deref()
            .filter(|label| !label.is_empty())
            .unwrap_or("any Fonso")
            .into(),
        // Everyone working in one project folder, named by the permissions
        // module, or by the folder's own last name.
        Holder::Project { root, label } => format!("Everyone in {}", project_name(root, label)),
        // The permissions module names a module from its own declared name;
        // one that declared none, or an older permissions module, leaves
        // only the id.
        Holder::Module { id, label } => label.clone().unwrap_or_else(|| id.clone()),
        Holder::InstalledModule { .. } => installed_module_name(holder).unwrap(),
        Holder::Enrolled { name, label } => label.clone().unwrap_or_else(|| name.clone()),
        // A paired computer's program, named by the permissions module with
        // the computer and the program.
        Holder::Federated { label, .. } => label
            .clone()
            .unwrap_or_else(|| "A program on a paired computer".into()),
        Holder::Other {
            label: Some(label), ..
        } => label.clone(),
        Holder::Other { kind, .. } if kind.is_empty() => {
            "Something this app doesn\u{2019}t recognize".into()
        }
        Holder::Other { kind, .. } => format!("Held by a {}", kind.replace('_', " ")),
    }
}

/// The permissions in the order the pane shows them: by holder
/// ([`Holder::is`]), in the order holders first appear, and within one
/// holder the dangerous ones first. A group is named as its newest grant
/// that carries a name names its holder, since a paired computer's program
/// can be renamed, and its older grants carry no name. An agent's
/// permissions for itself and its workers sit right before those it holds
/// alone, the pair at the place of whichever appears first, so the two
/// headings read together whatever order the rows were listed in.
fn ordered<'a>(inventory: &'a Inventory, alfonso: Option<&str>) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = Vec::new();
    for grant in inventory
        .shown()
        .filter(|grant| lists(&grant.holder, alfonso))
    {
        match groups
            .iter_mut()
            .find(|(holder, _)| holder.is(&grant.holder))
        {
            Some((_, grants)) => grants.push(grant),
            None => groups.push((grant.holder.clone(), vec![grant])),
        }
    }
    for (holder, grants) in &mut groups {
        if let Some(named) = newest_named(grants.iter().copied()) {
            holder.clone_from(named);
        }
        linked::order(grants, |grant| (0, *grant));
    }
    paired(groups)
}

/// `groups` with each agent's group for itself and its workers moved to
/// sit right before its group for itself alone, at the place of whichever
/// of the two came first.
fn paired<T>(groups: Vec<(Holder, T)>) -> Vec<(Holder, T)> {
    let mut left: Vec<Option<(Holder, T)>> = groups.into_iter().map(Some).collect();
    let mut paired = Vec::with_capacity(left.len());
    for at in 0..left.len() {
        let Some(group) = left[at].take() else {
            continue;
        };
        let Holder::Agent { id, workers } = &group.0 else {
            paired.push(group);
            continue;
        };
        let partner = Holder::Agent {
            id: id.clone(),
            workers: !workers,
        };
        let other = left[at + 1..]
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|(holder, _)| *holder == partner))
            .and_then(Option::take);
        match (other, *workers) {
            (Some(alone), true) => paired.extend([group, alone]),
            (Some(with_workers), false) => paired.extend([with_workers, group]),
            (None, _) => paired.push(group),
        }
    }
    paired
}

fn newest_named<'a>(grants: impl Iterator<Item = &'a Grant>) -> Option<&'a Holder> {
    grants
        .filter(|grant| grant.holder.label().is_some())
        .max_by_key(|grant| grant.granted_at)
        .map(|grant| &grant.holder)
}

/// A pending removal must still be under the heading the person saw.
/// A newer grant can rename a paired program without changing the grant
/// being removed. Use the same tie order as the list, before sorting by risk.
pub fn group_name(held: &Permissions, model: &Model, grant: &Grant) -> String {
    let named = held.inventory.as_ref().and_then(|inventory| {
        newest_named(inventory.shown().filter(|row| row.holder.is(&grant.holder)))
    });
    holder_name(named.unwrap_or(&grant.holder), model)
}

/// Borrow the rows: rechecking a single press should not copy every grant.
type Group<'a> = (Holder, Vec<&'a Grant>);

/// [`ordered`]'s groups split by holder kind: those held by anything but a
/// worker, then those held by agents' workers, whatever gave them.
fn sections<'a>(
    inventory: &'a Inventory,
    alfonso: Option<&str>,
) -> (Vec<Group<'a>>, Vec<Group<'a>>) {
    ordered(inventory, alfonso)
        .into_iter()
        .partition(|(holder, _)| !matches!(holder, Holder::Worker(_)))
}

/// Every permission shown, in order, which the arrow keys move through:
/// the workers' only while their section is open.
fn flat<'a>(
    inventory: &'a Inventory,
    alfonso: Option<&str>,
    workers_open: bool,
) -> impl Iterator<Item = &'a Grant> {
    let (given, workers) = sections(inventory, alfonso);
    let workers = if workers_open { workers } else { Vec::new() };
    given
        .into_iter()
        .chain(workers)
        .flat_map(|(_, grants)| grants)
}

/// How long `grant` lasts, in words. A grant that ends with its holder says
/// so, as well as any expiry it has, since either can end it first. Only a
/// worker is named as what ends: a grant held by a Fonso can end with one
/// program run, while the Fonso goes on.
fn lasts(grant: &Grant, now: i64) -> String {
    let worker = matches!(grant.holder, Holder::Worker(_));
    match (grant.expires_at, grant.ends_with_holder) {
        (Some(at), true) if worker => {
            format!("{}, or when this worker ends", left_phrase(at, now))
        }
        (Some(at), true) => format!("{}, or earlier by itself", left_phrase(at, now)),
        (Some(at), false) => left_phrase(at, now),
        (None, true) if worker => "Until this worker ends".into(),
        (None, true) => "Ends by itself".into(),
        (None, false) if matches!(grant.holder, Holder::Flow { .. }) => {
            "While this automation version is installed".into()
        }
        (None, false) => "Until revoked".into(),
    }
}

/// The word a row that doesn't grant access shows beside its name: a
/// standing denial, or an answer this app doesn't know, which must never
/// read as access. None for a grant.
fn refusal(effect: &Effect) -> Option<&'static str> {
    match effect {
        Effect::Allow => None,
        Effect::Deny => Some("Not allowed"),
        Effect::Unknown(_) => Some("Unknown answer"),
    }
}

/// The line under a permission: how long it lasts, when it was set, what
/// it is limited to and which module keeps it, by the module's plain name.
/// Only a grant says "granted".
fn detail(grant: &Grant, names: &ModuleNames, now: i64, shared: Option<&SharedRow>) -> String {
    let historical = matches!(shared, Some(SharedRow::Card(card)) if card.historical);
    let mut detail = Vec::new();
    if !historical {
        detail.push(lasts(grant, now));
    }
    let verb = match (historical, refusal(&grant.effect)) {
        (true, None) => "Granted",
        (false, None) => "granted",
        (true, Some(_)) => "Set",
        (false, Some(_)) => "set",
    };
    if about::believable(grant.granted_at, now) {
        detail.push(format!("{verb} {}", ago_phrase(now, grant.granted_at)));
    }
    if !grant.methods.is_empty() {
        detail.push(format!("{} only", grant.methods.join(", ")));
    }
    detail.push(format!("kept by {}", module_name(names, &grant.module)));
    detail.join(" \u{b7} ")
}

/// What a permission is for, as its card names it: the site without its
/// scheme, the app or the action.
pub fn subject_text(grant: &Grant) -> String {
    if let Some(reply) = reply_title(grant) {
        return reply;
    }
    grant
        .subject
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedRows {
    pub subject: String,
    pub scope: String,
    pub also_ends: Vec<(String, Option<String>)>,
    pub others_stay: bool,
}

fn same_scope(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// A separate action still belongs to the module that lists it. The review
/// names the module's actual consequences, not ones guessed from its scope.
pub fn linked_rows(grant: &Grant) -> Option<LinkedRows> {
    if grant.ends_with_row.is_none() && grant.dependents.is_empty() {
        return None;
    }
    let subject = subject_text(grant);
    let scope = scope_line(&grant.scope);
    let others_stay = grant.ends_with_row.is_some() && !scope.is_empty();
    let also_ends = grant
        .dependents
        .iter()
        .map(|child| {
            // A provider can give every action the repository's name as its
            // subject. In that case the scope is the action's actual name.
            if child.subject == grant.subject
                && !child.scope.trim().is_empty()
                && !same_scope(&child.scope, &grant.scope)
            {
                return (scope_line(&child.scope), None);
            }
            let scope = (!child.scope.trim().is_empty() && !same_scope(&child.scope, &grant.scope))
                .then(|| scope_line(&child.scope));
            (child.subject.clone(), scope)
        })
        .collect();
    Some(LinkedRows {
        subject,
        scope,
        also_ends,
        others_stay,
    })
}

/// A reply permission names the inbox people write to, not the sending account.
pub fn reply_title(grant: &Grant) -> Option<String> {
    let ScopeKind::Email(Some(email)) = grant.scope_kind.as_ref()? else {
        return None;
    };
    let [address] = email.from.as_slice() else {
        return None;
    };
    (email.recipients == EmailRecipients::Replies)
        .then(|| format!("Reply to emails sent to {address}"))
}

/// The generic mail label is the same for every account. Only the typed
/// scope identifies whose mail this rule covers and who can receive it.
fn scope_words(grant: &Grant, machines: &Machines, shown: &Shown<'_>) -> String {
    let Some(ScopeKind::Email(email)) = &grant.scope_kind else {
        return about::covers(grant);
    };
    let Some(email) = email else {
        // One that counts on several computers is for an address, not for a
        // sign-in on this one, so it brings no scope: its words name both.
        if grant.shared.is_some() {
            return scope_line(&grant.scope);
        }
        return "Email permission details are unavailable.".into();
    };
    let (method, account) = match &email.account {
        EmailAccount::Gmail { address, .. } => ("Gmail", address),
        EmailAccount::AppleMail { address, .. } => ("Apple Mail", address),
    };
    let computer = shown
        .computers
        .and_then(|labels| labels.machine(&email.computer))
        .map_or_else(|| machines.unnamed(&email.computer), str::to_owned);
    let connection = shown
        .connections
        .label(grant)
        .map(|name| format!("\n{name}"))
        .unwrap_or_default();
    let to = match &email.recipients {
        EmailRecipients::Exact(address) => address.clone(),
        EmailRecipients::Domain(domain) => format!("Anyone at {domain}"),
        EmailRecipients::Anyone => "Anyone".into(),
        EmailRecipients::Replies => {
            return if email.from.as_slice() == [account.as_str()] {
                format!("{method} · {computer}{connection}")
            } else {
                format!("{method} · {account} · {computer}{connection}")
            };
        }
    };
    format!(
        "{method} · {account} · {computer}{connection}\nFrom: {}\nTo: {to}",
        email.from.join(", ")
    )
}

/// What a permission covers, as a line of its own. Cingulate words it as a
/// phrase ("the site … in the agent browser"), so a first word in plain
/// lower case starts with a capital. A phrase that starts with a name, such
/// as "clio-example[bot] can …", keeps it as written.
fn scope_line(scope: &str) -> String {
    let first = scope
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_end_matches([',', '.', ':', ';']);
    if !first.is_empty() && first.chars().all(|c| c.is_ascii_lowercase()) {
        let mut chars = scope.chars();
        chars
            .next()
            .into_iter()
            .flat_map(char::to_uppercase)
            .chain(chars)
            .collect()
    } else {
        scope.to_string()
    }
}

/// What the page says when a module left out permissions it couldn't read,
/// such as the kinds of change a Fonso may always make in one calendar.
pub const LEFT_OUT: &str =
    "Some permissions couldn\u{2019}t be read. They don\u{2019}t count until they can.";

/// What the pane says before the first read answers.
pub const READING: &str = "Reading…";
pub const NOTHING_FOUND: &str = "No permissions match this search.";

/// Whether the permissions agents gave their own workers are shown. They
/// start folded so the permissions the person gave are easier to find.
#[derive(Clone, Copy, Default)]
pub struct Workers {
    /// Whether the worker groups are visible under their heading.
    pub open: bool,
}

impl Workers {
    /// Opens or folds the workers' section without moving the cursor.
    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// Opens or folds from the keyboard, starting navigation over.
    pub fn toggle_from_key(&mut self, cursor: &mut Option<usize>) {
        self.toggle();
        *cursor = None;
    }
}

/// Shortcuts particular to the Permissions pane, apart from navigation.
pub enum Key {
    /// Opens or folds permissions held by agents' workers.
    ToggleWorkers,
    /// Revokes the permission reached.
    Revoke,
}

/// Resolves a permission shortcut by its unmodified key name.
pub fn key(key: &str) -> Option<Key> {
    match key {
        "e" => Some(Key::ToggleWorkers),
        "x" | "delete" | "backspace" => Some(Key::Revoke),
        _ => None,
    }
}

/// The operation a press on Revoke names to the input gate.
pub fn revoke_operation(grant: &Grant) -> Operation {
    Operation {
        kind: "permissions.revoke",
        target: format!("{}/{}", grant.module, grant.id),
        choice: "revoke".into(),
    }
}

/// How a revoke of `grant` is going, in the words its row shows where its
/// Revoke button was: what this app's last revoke of it came to, or that a
/// saved revoke waits for it, as the list says. None when it can be revoked.
fn revoke_status(held: &Permissions, grant: &Grant) -> Option<String> {
    held.revoke_of(grant)
        .map(|outcome| match outcome {
            Revoke::CheckNotCompleted if grant.effect != Effect::Allow => BLOCK_KEPT.into(),
            other => other.words(),
        })
        .or_else(|| grant.revoke_pending.then(|| PENDING.into()))
}

/// The page's notice for a revoke cingulate saved to apply later: what
/// cingulate said it waits for, as it is, or, when it said nothing that can
/// be shown, a line naming the module that applies it by `module`, its plain
/// name, and the computer it is on when this app knows more than one.
fn saved_line(saved: &Saved, module: &str) -> String {
    if let Some(message) = &saved.message {
        return message.clone();
    }
    match &saved.computer {
        Some(computer) => {
            format!("Revoke pending on {computer}. {module} applies it as soon as it can.")
        }
        None => format!("Revoke pending. {module} applies it as soon as it can."),
    }
}

/// The permission reached, excluding workers while their section is folded.
/// `alfonso` is the Alfonso of the pane's group, as [`view`] takes it.
pub fn picked(
    held: &Permissions,
    alfonso: Option<&str>,
    workers: Workers,
    cursor: Option<usize>,
) -> Option<Grant> {
    let at = cursor?;
    flat(held.inventory.as_ref()?, alfonso, workers.open)
        .nth(at)
        .cloned()
}

/// Moves among the displayed permissions. The smallest and largest steps
/// go to the ends; no permissions leaves the cursor where it was.
pub fn step(
    held: &Permissions,
    alfonso: Option<&str>,
    workers: Workers,
    cursor: Option<usize>,
    by: isize,
) -> Option<usize> {
    let count = held.inventory.as_ref().map_or(0, |inventory| {
        inventory
            .shown()
            .filter(|grant| lists(&grant.holder, alfonso))
            .filter(|grant| workers.open || !matches!(grant.holder, Holder::Worker(_)))
            .count()
    });
    super::asks::step(cursor, count, by).or(cursor)
}

/// The Permissions pane has one list form, with a notice before any reply
/// is held. Even an empty successful reply draws its list and count.
pub enum View {
    /// No read has answered.
    Reading,
    /// The read's reason, with no earlier inventory to show.
    Failed(String),
    /// The inventory as last read, boxed as it is far larger than the
    /// other forms.
    List(Box<List>),
}

/// The ordered contents of the full permissions list.
pub struct List {
    /// The header count includes folded permissions.
    pub count: String,
    /// The line that offers to confirm every permission that waits for the
    /// person on this computer, while more than one does.
    pub confirm: Option<everywhere::ConfirmAll>,
    /// A notice for each revoke cingulate saved to apply later, which the
    /// page shows over the list, in sight wherever the list is scrolled:
    /// the module that holds the grant may be down, and then its rows may
    /// not be listed. Two saved revokes that read alike show one notice, and
    /// one whose module has a line in `missing` that says the same shows
    /// none.
    pub saved: Vec<String>,
    /// That some permissions were left out ([`LEFT_OUT`]), then a line per
    /// module whose permissions couldn't be read now: that they aren't shown,
    /// or when those shown were read.
    pub missing: Vec<String>,
    /// At least one computer didn't list all of its modules. Even a search
    /// with no matches can't say that nothing fits yet.
    pub catalog_incomplete: bool,
    /// The permissions not held by workers, grouped by holder.
    pub given: Vec<HolderGroup>,
    /// The fold for agents' own workers, if any hold permissions.
    pub workers: Option<WorkersSection>,
    /// What the list says when the inventory lists nothing, no module was
    /// missing or left any out, and no notice shows.
    pub empty: Option<Empty>,
    /// A note after the list when the latest read failed.
    pub stale: Option<&'static str>,
}

impl List {
    /// The page before any permission is known.
    fn empty() -> Self {
        Self {
            count: "0".into(),
            confirm: None,
            saved: Vec::new(),
            missing: Vec::new(),
            catalog_incomplete: false,
            given: Vec::new(),
            workers: None,
            empty: None,
            stale: None,
        }
    }
}

/// A holder's heading and the permission cards under it.
pub struct HolderGroup {
    pub holder: Holder,
    pub name: String,
    /// The Fonso whose avatar belongs beside the heading, if this is its group.
    pub agent: Option<String>,
    /// The heading stands for every Fonso, as far as that is known
    /// ([`everywhere::Everywhere::mark`]).
    pub everyone: bool,
    pub rows: Vec<Row>,
    /// The removals of this holder's shared permissions that left the list
    /// before every computer confirmed them. They are not cards: the
    /// keyboard doesn't stop on them and no count includes them.
    pub notices: Vec<Notice>,
}

/// A shared permission whose removal no read has confirmed, though its row
/// left the list, was replaced, or its module stopped answering and its
/// earlier rows aren't shown: what it was as last reviewed or seen, and
/// that it may still be in effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub identity: Identity,
    pub subject: String,
    pub scope: String,
    /// [`NOT_CONFIRMED`].
    pub sentence: &'static str,
}

/// The disclosure heading for permissions given to agents' workers, and
/// the groups that are drawn beneath it while it is open.
pub struct WorkersSection {
    pub open: bool,
    pub heading: String,
    /// The line under the heading that says what a worker's permission is
    /// and when it ends.
    pub explanation: &'static str,
    /// The disclosure button's spoken label, including its count.
    pub label: String,
    pub groups: Vec<HolderGroup>,
}

/// One permission card, with the scope and duration stated separately.
pub struct Row {
    pub id: everywhere::RowId,
    /// The provider's explicit dependency, local to the row's computer.
    pub ends_with_row: Option<String>,
    pub has_dependents: bool,
    pub service_id: Option<String>,
    /// The holder as the row's name says it, which only the heading shows.
    pub holder: String,
    /// Another row of this holder is for the same thing, so only the scope
    /// tells the two apart.
    pub alike: bool,
    /// Position among visible permissions, for the keyboard cursor.
    pub index: usize,
    /// The keyboard cursor is on this card.
    pub reached: bool,
    /// What the permission is for: the site, the app or the action.
    pub subject: String,
    pub installed_module: Option<String>,
    /// Why what was allowed doesn't work now, in its module's words.
    pub problem: Option<String>,
    /// The chip's word on a permission that is marked dangerous.
    pub danger: Option<&'static str>,
    /// The words for a standing refusal, where the card records a "no"
    /// and not a permission.
    pub refusal: Option<&'static str>,
    pub scope: String,
    /// How long it lasts, how old it is, and how and by whom it was given.
    pub detail: String,
    pub date: Option<display::Date>,
    /// That the row is as its module last gave it, and since when, before
    /// `detail`; none on a row the module gave in this read.
    pub unchecked: Option<String>,
    /// How a revoke is going, or that a saved revoke waits for it; while
    /// this is shown there is no revoke button.
    pub status: Option<String>,
    pub revoke: Option<RevokeControl>,
    /// The control's resting caption, even while a revoke is being checked.
    pub revoke_label: Option<&'static str>,
    /// What a permission shared across computers shows of them and of its
    /// removals; none for an ordinary permission.
    pub shared: Option<SharedRow>,
    /// Whether it waits for the person, is a "no" on several computers, or
    /// is stopped by one ([`everywhere::Everywhere::mark`]).
    pub standing: Option<everywhere::Standing>,
    /// What it is about, for the row's icon where `service` gives no logo.
    pub about: About,
    /// The full name of the plugin for the service `subject` names, as far
    /// as that is known (the same).
    pub service: Option<String>,
    /// Where the permission counts, once the page lists another computer's
    /// under the same heading: "only on this computer". It ends the line of
    /// `detail`.
    pub only: Option<String>,
    /// The other computer the row comes from; none for this computer's.
    pub there: Option<elsewhere::Place>,
}

impl Row {
    /// A linked action need not repeat the scope stated on its group's first row.
    pub fn repeats_scope_of(&self, first: &str) -> bool {
        same_scope(&self.scope, first)
    }

    /// A linked action follows its parent or an action with the same parent.
    /// Ids are meaningful only within the same module on the same computer.
    pub fn continues(&self, before: &Self) -> bool {
        self.ends_with_row.as_ref().is_some_and(|parent| {
            self.id.module == before.id.module
                && self.there.as_ref().map(|one| &one.machine)
                    == before.there.as_ref().map(|one| &one.machine)
                && ((before.has_dependents && &before.id.id == parent)
                    || before.ends_with_row.as_ref() == Some(parent))
        })
    }
}

/// The button for taking away one standing permission.
pub struct RevokeControl {
    /// What the button shows and says to a screen reader.
    pub label: &'static str,
    /// The exact grant the button was drawn for, even if the list changes.
    pub grant: Grant,
}

/// What the pane is drawn for: the Alfonso of the group it sits in, if it
/// sits in one, and the modules' names to say which one couldn't be read.
pub struct Shown<'a> {
    /// The group's Alfonso, whose permissions alone the pane lists; `None`
    /// outside any group, where it lists every permission on this computer.
    pub alfonso: Option<&'a str>,
    pub names: &'a ModuleNames,
    /// Computer names already known to Projects, if the inventory has mail rules.
    pub computers: Option<&'a Labels>,
    /// What each computer is called, by its machine id.
    pub called: &'a computer_labels::Machines<'a>,
    pub connections: Connections<'a>,
    /// This computer's name, when the app knows other computers to tell it
    /// from; none when this computer is the only one.
    pub computer: Option<&'a str>,
    /// The time zone the words about an earlier read name its time in.
    pub zone: Zone,
}

/// Builds the list from the last good inventory and names holders from the
/// fleet model. `now` is Unix milliseconds for the relative times shown.
pub fn view(
    held: &Permissions,
    model: &Model,
    shown: Shown,
    workers: Workers,
    cursor: Option<usize>,
    now: i64,
) -> View {
    view_of(
        held,
        &Removals::default(),
        model,
        shown,
        workers,
        cursor,
        now,
    )
}

/// The number of permissions the Fonso's page would list with the workers
/// unfolded. No inventory, or one missing modules, has no count yet.
pub fn count_for(held: &Permissions, alfonso: &str) -> Option<usize> {
    let inventory = held
        .inventory
        .as_ref()
        .filter(|inventory| !inventory.catalog_incomplete)?;
    let (given, workers) = sections(inventory, Some(alfonso));
    Some(
        given
            .iter()
            .chain(&workers)
            .map(|(_, rows)| rows.len())
            .sum(),
    )
}

/// [`view`], with the app's record of removals of permissions shared
/// across computers: each shared card reads its removals from it, and a
/// removal whose row left the list before it was confirmed stays as a
/// notice in its holder's group.
pub fn view_of(
    held: &Permissions,
    removals: &Removals,
    model: &Model,
    shown: Shown,
    workers: Workers,
    cursor: Option<usize>,
    now: i64,
) -> View {
    let Some(inventory) = &held.inventory else {
        return held.failed.clone().map_or(View::Reading, View::Failed);
    };
    let (given, worker_groups) = sections(inventory, shown.alfonso);
    let mut saved: Vec<String> = Vec::new();
    for line in held
        .saved
        .iter()
        .filter(|saved| lists(&saved.holder, shown.alfonso))
        // The line over a module's rows as last read already says that a
        // revoke waits for it. Words of the service's own say more.
        .filter(|saved| {
            saved.message.is_some() || !last_read::has_rows(inventory, &saved.module, &shown)
        })
        // While the row of a finished removal is still listed, it says what
        // the notice would.
        .filter(|saved| !saved.over || !inventory.shown().any(|grant| saved.names(grant)))
        .map(|saved| saved_line(saved, &module_name(shown.names, &saved.module)))
    {
        if !saved.contains(&line) {
            saved.push(line);
        }
    }
    let machines = Machines::of(inventory, shown.called);
    type Noticed<'a> = Vec<(&'a Identity, &'a Grant)>;
    let (given_notices, worker_notices): (Noticed, Noticed) = removals
        .notices(inventory)
        .into_iter()
        .filter(|(_, row)| lists(&row.holder, shown.alfonso))
        .partition(|(_, row)| !matches!(row.holder, Holder::Worker(_)));
    let noticed = !given_notices.is_empty() || !worker_notices.is_empty();
    let mut index = 0;
    let mut groups = |groups: Vec<Group<'_>>, notices: Noticed| {
        let mut built: Vec<(Holder, HolderGroup)> = groups
            .into_iter()
            .map(|(holder, grants)| {
                let spoken = holder_name(&holder, model);
                let subjects: Vec<_> = grants.iter().map(|grant| subject_text(grant)).collect();
                let repeats = linked::repeated(&subjects);
                let group = HolderGroup {
                    holder: holder.clone(),
                    name: holder_name(&holder, model),
                    agent: holder_agent(&holder).map(str::to_owned),
                    everyone: false,
                    rows: grants
                        .iter()
                        .copied()
                        .zip(subjects)
                        .zip(repeats)
                        .map(|((grant, subject), alike)| {
                            let status = revoke_status(held, grant);
                            let shared = shared_row(
                                held,
                                removals,
                                &machines,
                                grant,
                                shown.names.permissions_revoke_all(),
                            );
                            // An ellipsis promises a question. An ordinary local
                            // revoke or removal of a refusal still acts at once.
                            let revoke_label = (grant.ordinary()
                                && !inventory.module_omitted(&grant.module))
                            .then(|| {
                                if installed_module_denial(grant)
                                    || grant.removal_note.is_some()
                                    || grant.ends_with_row.is_some()
                                    || !grant.dependents.is_empty()
                                {
                                    "Revoke…"
                                } else if grant.effect == Effect::Deny {
                                    "Remove"
                                } else {
                                    "Revoke"
                                }
                            });
                            let row = Row {
                                id: everywhere::RowId::of_grant(grant),
                                ends_with_row: grant.ends_with_row.clone(),
                                has_dependents: !grant.dependents.is_empty(),
                                service_id: grant.service.clone(),
                                holder: spoken.clone(),
                                alike,
                                index,
                                reached: cursor == Some(index),
                                subject,
                                installed_module: installed_module_name(&grant.holder),
                                problem: grant.problem.clone(),
                                danger: grant.danger.then_some("Dangerous"),
                                refusal: refusal(&grant.effect),
                                scope: scope_words(grant, &machines, &shown),
                                detail: detail(grant, shown.names, now, shared.as_ref()),
                                date: display::Date::of(
                                    grant.granted_at,
                                    grant.expires_at.filter(|_| {
                                        !matches!(&shared, Some(SharedRow::Card(card)) if card.historical)
                                    }),
                                    now,
                                    shown.zone,
                                ),
                                unchecked: last_read::unchecked(
                                    held,
                                    inventory,
                                    grant,
                                    shared.as_ref(),
                                    now,
                                    &shown,
                                ),
                                shared,
                                standing: None,
                                about: About::of(grant),
                                service: grant.plugin.clone(),
                                only: None,
                                there: None,
                                // A shared row is removed per computer,
                                // never by this single-target button.
                                revoke: revoke_label.filter(|_| status.is_none()).map(|label| RevokeControl {
                                    label,
                                    grant: grant.clone(),
                                }),
                                revoke_label,
                                status,
                            };
                            index += 1;
                            row
                        })
                        .collect(),
                    notices: Vec::new(),
                };
                (holder, group)
            })
            .collect();
        // A notice stays with the holder it was given to, under a heading
        // of its own once that holder lists nothing else.
        for (identity, row) in notices {
            let notice = Notice {
                identity: identity.clone(),
                subject: subject_text(row),
                scope: scope_words(row, &machines, &shown),
                sentence: NOT_CONFIRMED,
            };
            match built.iter_mut().find(|(holder, _)| holder.is(&row.holder)) {
                Some((_, group)) => group.notices.push(notice),
                None => built.push((
                    row.holder.clone(),
                    HolderGroup {
                        holder: row.holder.clone(),
                        name: holder_name(&row.holder, model),
                        agent: holder_agent(&row.holder).map(str::to_owned),
                        everyone: false,
                        rows: Vec::new(),
                        notices: vec![notice],
                    },
                )),
            }
        }
        built
            .into_iter()
            .map(|(_, group)| group)
            .collect::<Vec<_>>()
    };
    let given = groups(given, given_notices);
    let worker_count: usize = worker_groups.iter().map(|(_, grants)| grants.len()).sum();
    let workers = (worker_count > 0 || !worker_notices.is_empty()).then(|| {
        let groups = if workers.open {
            groups(worker_groups, worker_notices)
        } else {
            Vec::new()
        };
        workers_section(workers.open, worker_count, groups)
    });
    // Notices are not permissions: no count includes them.
    let count = given.iter().map(|group| group.rows.len()).sum::<usize>() + worker_count;
    let bare = count == 0 && !noticed;
    // A module that couldn't be read may hold this Alfonso's permissions
    // too, so it is named in a group as well.
    let missing =
        catalog_line(held, shown.computer, now)
            .into_iter()
            .chain(inventory.incomplete.then(|| LEFT_OUT.to_owned()))
            .chain(inventory.missing.iter().filter_map(|missing| {
                last_read::missing_line(missing, inventory, bare, now, &shown)
            }))
            .collect();
    View::List(Box::new(List {
        count: count.to_string(),
        confirm: None,
        saved,
        missing,
        catalog_incomplete: inventory.catalog_incomplete,
        given,
        workers,
        empty: (bare
            && inventory.missing.is_empty()
            && !inventory.incomplete
            && !inventory.catalog_incomplete)
            .then(no_permissions),
        stale: held
            .failed
            .is_some()
            .then_some("Showing the permissions as last read. The latest read failed."),
    }))
}

fn catalog_line(held: &Permissions, name: Option<&str>, now: i64) -> Option<String> {
    let since = held.catalog_since()?;
    let name = name.unwrap_or("This computer");
    let state = if now.saturating_sub(since) >= 5 * 60_000 {
        "hasn’t started everything yet"
    } else {
        "is still starting"
    };
    Some(format!(
        "{name} {state}, so some of its permissions may be missing here."
    ))
}

/// What the page says when it lists nothing.
fn no_permissions() -> Empty {
    Empty::new(
        "No standing permissions",
        "Fonsos ask each time they need one.",
        "No standing permissions. Fonsos ask each time they need one.",
    )
}

/// The heading over the permissions Fonsos gave their workers, `count` of
/// them, with their `groups` while it is open.
fn workers_section(open: bool, count: usize, groups: Vec<HolderGroup>) -> WorkersSection {
    WorkersSection {
        open,
        heading: format!("Given to workers · {count}"),
        explanation: "Fonsos gave these to their own workers",
        label: format!("Given to workers, {count}. Fonsos gave these to their own workers."),
        groups,
    }
}

/// The review of the shared permission `grant` for `scope`, naming its
/// holder as the list's heading names its group; none when Revoke… isn't
/// offered for it or for that scope.
pub fn review_of(
    held: &Permissions,
    removals: &Removals,
    model: &Model,
    called: &computer_labels::Machines<'_>,
    grant: &Grant,
    scope: RemovalScope,
    revoke_all: bool,
) -> Option<Review> {
    let inventory = held.inventory.as_ref()?;
    let holder = group_name(held, model, grant);
    review::review(
        held,
        removals,
        &Machines::of(inventory, called),
        grant,
        &holder,
        scope,
        revoke_all,
    )
}

#[cfg(test)]
mod failed_tests;
#[cfg(test)]
mod installed_module_tests;
#[cfg(test)]
mod recorded;
#[cfg(test)]
mod tests;
