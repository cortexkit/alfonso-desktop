//! Reading what the installed programs need and what macOS allows them now,
//! and resolving one row for a press. Everything here only reads.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use subc_client_rs::{
    PermissionSetupError, PermissionSetupFeature, PermissionSetupInstallId,
    PermissionSetupInventoryModule, PermissionSetupInventoryReply, PermissionSetupInventoryRow,
    PermissionSetupModule, PermissionSetupPermission, PermissionSetupProgram,
    PermissionSetupResolveReply, PermissionSetupResolveRequest, PermissionSetupTarget,
    PermissionStatusPair, PermissionStatusReply, PermissionStatusRequest, PermissionStatusRow,
    PermissionStatusState, SubcConsumer,
};
use subc_protocol::RouteTarget;

use super::{Handoff, VerifiedFile, takes_file};
use crate::wire::{Op, Request, call_options, request};

/// The code Subconscious refuses a press with when the installed program is
/// no longer the one it verified.
const UNVERIFIED: &str = "installation_unverified";

/// The code for a row whose program or process is no longer the one listed.
const CHANGED: &str = "target_changed";

/// How often a check asks for the states when the programs changed under it.
const TRIES: usize = 2;

/// The calls a check and a press make, so a test can play back their answers.
pub trait Calls: Sync {
    fn inventory(
        &self,
    ) -> impl Future<Output = Result<PermissionSetupInventoryReply, PermissionSetupError>> + Send;

    /// Asks one module, at exactly the process `target` names, what macOS
    /// allows for `rows`. The error is for the log.
    fn status(
        &self,
        module: PermissionSetupModule,
        target: PermissionSetupTarget,
        rows: PermissionStatusRequest,
    ) -> impl Future<Output = Result<PermissionStatusReply, String>> + Send;

    fn resolve(
        &self,
        row: PermissionSetupResolveRequest,
    ) -> impl Future<Output = Result<PermissionSetupResolveReply, PermissionSetupError>> + Send;
}

impl Calls for SubcConsumer {
    async fn inventory(&self) -> Result<PermissionSetupInventoryReply, PermissionSetupError> {
        self.setup_inventory().await
    }

    async fn status(
        &self,
        module: PermissionSetupModule,
        target: PermissionSetupTarget,
        rows: PermissionStatusRequest,
    ) -> Result<PermissionStatusReply, String> {
        let (route, identity, body) = status_request(module, &rows);
        let bytes = self
            .call_with_target_pin(route, identity, target.into(), body, call_options())
            .await
            .map_err(|error| error.to_string())?;
        serde_json::from_slice(&bytes).map_err(|_| "an unreadable reply".into())
    }

    async fn resolve(
        &self,
        row: PermissionSetupResolveRequest,
    ) -> Result<PermissionSetupResolveReply, PermissionSetupError> {
        self.setup_resolve(row).await
    }
}

fn status_request(module: PermissionSetupModule, rows: &PermissionStatusRequest) -> Request {
    let (_, identity, body) = request(Op::PermissionStatus, &rows.params);
    let module_id = module.as_str().to_owned();
    (RouteTarget::ManagementSurface { module_id }, identity, body)
}

/// Why there are no rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// The connection to Subconscious is lost.
    NoLink,
    /// The Subconscious installed here doesn't serve the inventory.
    TooOld,
    /// Subconscious refused the inventory, or its answer couldn't be read.
    Unreadable,
    /// The inventory lists nothing.
    Empty,
}

impl From<PermissionSetupError> for Gone {
    fn from(error: PermissionSetupError) -> Self {
        match error {
            PermissionSetupError::Unsupported => Self::TooOld,
            // A lost connection is known from the connection itself. A call
            // that failed on a connection that stands says only this much.
            _ => Self::Unreadable,
        }
    }
}

/// The states one process of a module answered.
type Answers = (
    PermissionSetupModule,
    PermissionSetupTarget,
    Vec<PermissionStatusRow>,
);

/// What the programs need and, once a check has answered, what macOS allows
/// them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    inventory: PermissionSetupInventoryReply,
    /// None until a check has answered.
    answers: Option<Vec<Answers>>,
    /// What macOS's lists call the programs a check asked that of.
    names: Vec<(PermissionSetupProgram, String)>,
}

/// The names learned so far of what is installed here, for every later check.
/// A name belongs to one installation, whose id changes with an update, so
/// Subconscious is asked again only then.
#[derive(Clone, Default)]
pub struct Names(Arc<Mutex<Vec<(PermissionSetupProgram, PermissionSetupInstallId, String)>>>);

impl Names {
    fn of(&self, row: &VerifiedRow) -> Option<String> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.iter()
            .find(|(program, install, _)| *program == row.program && *install == row.install)
            .map(|(.., name)| name.clone())
    }

    fn keep(&self, row: &VerifiedRow, name: &str) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|(program, ..)| *program != row.program);
        held.push((row.program, row.install.clone(), name.to_owned()));
    }
}

impl Reading {
    /// The inventory alone: which rows there are, with no state known.
    pub fn listed(inventory: PermissionSetupInventoryReply) -> Self {
        Self {
            inventory,
            answers: None,
            names: Vec::new(),
        }
    }

    /// What a check found. `rows` are the states each of the inventory's
    /// processes answered.
    pub fn checked(inventory: PermissionSetupInventoryReply, answers: Vec<Answers>) -> Self {
        Self {
            inventory,
            answers: Some(answers),
            names: Vec::new(),
        }
    }

    /// The same check, with what macOS's lists call the programs.
    pub fn named(mut self, names: Vec<(PermissionSetupProgram, String)>) -> Self {
        self.names = names;
        self
    }

    /// What `program` is called in macOS's lists. None where the check
    /// couldn't tell.
    pub fn name_of(&self, program: PermissionSetupProgram) -> Option<&str> {
        self.names
            .iter()
            .find(|(named, _)| *named == program)
            .map(|(_, name)| name.as_str())
    }

    /// The same rows without their states, which are only as good as the
    /// moment they were asked for.
    pub fn without_states(&self) -> Self {
        Self::listed(self.inventory.clone())
    }

    /// This list with the states of `before`, where both are of the same
    /// processes: a list says nothing new about what macOS allows them.
    #[must_use]
    pub fn or_checked(self, before: &Self) -> Self {
        if self.answers.is_none() && self.inventory == before.inventory {
            before.clone()
        } else {
            self
        }
    }

    pub fn was_checked(&self) -> bool {
        self.answers.is_some()
    }

    /// Every row, with the process that serves it.
    pub fn rows(
        &self,
    ) -> impl Iterator<
        Item = (
            &PermissionSetupInventoryModule,
            &PermissionSetupInventoryRow,
        ),
    > {
        rows(&self.inventory)
    }

    /// Whether this check's own answer says that macOS allows `permission`.
    pub fn allows(&self, permission: PermissionSetupPermission) -> bool {
        self.rows()
            .filter(|(_, row)| row.permission == permission)
            .any(|(module, row)| {
                self.answer(module, row)
                    .is_some_and(|answer| answer.state == PermissionStatusState::Granted)
            })
    }

    /// What that very process answered for `row`, if it did.
    pub fn answer(
        &self,
        module: &PermissionSetupInventoryModule,
        row: &PermissionSetupInventoryRow,
    ) -> Option<&PermissionStatusRow> {
        self.answers
            .iter()
            .flatten()
            .find(|(id, target, _)| *id == module.module_id && *target == module.target)?
            .2
            .iter()
            .find(|answer| answer.feature == row.feature && answer.permission == row.permission)
    }

    /// An inventory may replace the process even if the permission and its
    /// installation have not changed.
    pub fn contains(&self, wanted: &VerifiedRow) -> bool {
        self.rows()
            .any(|(module, row)| VerifiedRow::of(module, row).as_ref() == Some(wanted))
    }

    /// What a check learned of the verified row, not of its replacement.
    pub fn answer_for(&self, wanted: &VerifiedRow) -> Option<&PermissionStatusRow> {
        let (module, row) = self
            .rows()
            .find(|(module, row)| VerifiedRow::of(module, row).as_ref() == Some(wanted))?;
        self.answer(module, row)
    }
}

fn rows(
    inventory: &PermissionSetupInventoryReply,
) -> impl Iterator<
    Item = (
        &PermissionSetupInventoryModule,
        &PermissionSetupInventoryRow,
    ),
> {
    inventory
        .modules
        .iter()
        .flat_map(|module| module.rows.iter().map(move |row| (module, row)))
}

/// The inventory, when it lists anything.
pub async fn list(calls: &impl Calls) -> Result<PermissionSetupInventoryReply, Gone> {
    let inventory = calls.inventory().await.map_err(|error| {
        crate::log_line!("computer permissions: no inventory: {error}");
        Gone::from(error)
    })?;
    if rows(&inventory).next().is_none() {
        return Err(Gone::Empty);
    }
    Ok(inventory)
}

/// One whole check: the inventory, each module's states, and the inventory
/// again. The states count only for the programs both inventories name. When
/// a program or its process changed in between, they are dropped and asked
/// for once more; after that they stay unknown. `known` are the names earlier
/// checks learned.
pub async fn check(calls: &impl Calls, known: &Names) -> Result<Reading, Gone> {
    let mut before = list(calls).await?;
    for _ in 0..TRIES {
        let answers = ask(calls, &before).await;
        let after = list(calls).await?;
        if programs(&before) == programs(&after) {
            let reading = Reading::checked(after, answers);
            let names = names(calls, &reading, known).await;
            return Ok(reading.named(names));
        }
        crate::log_line!("computer permissions: a program changed during the check");
        before = after;
    }
    Ok(Reading::checked(before, Vec::new()))
}

/// What macOS's lists call the programs the person may have to pick there: the
/// app a program is installed as, or its file. Only the installed file says
/// which, so Subconscious is asked where that is, a lookup that shows and
/// changes nothing: once for each program that isn't allowed something a file
/// can be picked for, and not again while `known` has its name.
async fn names(
    calls: &impl Calls,
    reading: &Reading,
    known: &Names,
) -> Vec<(PermissionSetupProgram, String)> {
    let mut names: Vec<(PermissionSetupProgram, String)> = Vec::new();
    let mut asked = HashSet::new();
    for (module, held) in reading.rows() {
        let allowed = reading
            .answer(module, held)
            .is_some_and(|answer| answer.state == PermissionStatusState::Granted);
        if allowed || !takes_file(held.permission) || asked.contains(held.program.as_str()) {
            continue;
        }
        let Some(row) = VerifiedRow::of(module, held) else {
            continue;
        };
        asked.insert(held.program.as_str());
        let mut name = known.of(&row);
        if name.is_none()
            && let Ok(file) = resolve(calls, &row).await
        {
            let listed = file.listed_as(held.program);
            known.keep(&row, listed);
            name = Some(listed.to_owned());
        }
        names.extend(name.map(|name| (held.program, name)));
    }
    names
}

/// Asks each module once, for all of its rows. A program that Subconscious
/// couldn't verify gets no file to offer, but what macOS allows it is asked
/// all the same: it can be allowed already. A module that fails leaves its
/// rows without an answer.
async fn ask(calls: &impl Calls, inventory: &PermissionSetupInventoryReply) -> Vec<Answers> {
    let mut answers = Vec::new();
    for module in &inventory.modules {
        let asked: Vec<_> = module
            .rows
            .iter()
            .filter_map(|row| PermissionStatusPair::new(row.feature, row.permission).ok())
            .collect();
        // No rows make no request.
        let Ok(rows) = PermissionStatusRequest::new(asked) else {
            continue;
        };
        match calls
            .status(module.module_id, module.target.clone(), rows)
            .await
        {
            Ok(reply) => {
                answers.push((module.module_id, module.target.clone(), reply.result.rows));
            }
            Err(error) => crate::log_line!(
                "computer permissions: {} gave no states: {error}",
                module.module_id.as_str()
            ),
        }
    }
    answers
}

/// What must stay the same for an answer to count: which process serves a
/// row, and which verified installation the row is about.
#[derive(PartialEq, Eq, Hash)]
struct Program<'a> {
    module: PermissionSetupModule,
    incarnation: &'a str,
    spawn: u64,
    feature: PermissionSetupFeature,
    permission: PermissionSetupPermission,
    install: Option<&'a str>,
}

fn programs(inventory: &PermissionSetupInventoryReply) -> HashSet<Program<'_>> {
    rows(inventory)
        .map(|(module, row)| Program {
            module: module.module_id,
            incarnation: &module.target.incarnation,
            spawn: module.target.spawn,
            feature: row.feature,
            permission: row.permission,
            install: row
                .install_id
                .as_ref()
                .map(PermissionSetupInstallId::as_str),
        })
        .collect()
}

/// One row whose program Subconscious verified, as a press names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedRow {
    pub(super) module: PermissionSetupModule,
    pub(super) target: PermissionSetupTarget,
    pub feature: PermissionSetupFeature,
    pub permission: PermissionSetupPermission,
    pub program: PermissionSetupProgram,
    install: PermissionSetupInstallId,
}

impl VerifiedRow {
    /// None for a row whose program Subconscious couldn't verify: there is
    /// no file to offer for it.
    pub fn of(
        module: &PermissionSetupInventoryModule,
        row: &PermissionSetupInventoryRow,
    ) -> Option<Self> {
        Some(Self {
            module: module.module_id,
            target: module.target.clone(),
            feature: row.feature,
            permission: row.permission,
            program: row.program,
            install: row.install_id.clone()?,
        })
    }

    /// Whether both rows are about one installed file. Mail and Messages, for
    /// example, share a program, so what is wrong with it counts for both.
    pub fn same_file(&self, other: &Self) -> bool {
        self.module == other.module
            && self.target == other.target
            && self.program == other.program
            && self.install == other.install
    }

    /// What the card beside System Settings is given for this row.
    pub fn handoff(&self, file: VerifiedFile) -> Handoff {
        Handoff {
            feature: self.feature,
            permission: self.permission,
            program: self.program,
            file,
        }
    }

    /// Includes the process and installation so confirmation of an old row
    /// cannot authorize a request after the module restarts or updates.
    pub(crate) fn request_scope(&self, epoch: u64) -> String {
        serde_json::json!([
            epoch,
            self.module.as_str(),
            self.target.incarnation,
            self.target.spawn,
            self.install.as_str(),
            self.feature.as_str(),
        ])
        .to_string()
    }
}

/// Why a press got no file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoFile {
    /// The installed program isn't one Subconscious can vouch for any more.
    Unverified,
    /// Anything else: the row changed, Subconscious was busy, or the
    /// connection was lost.
    Failed,
}

/// Why Subconscious gave no file for one row.
enum Refused {
    /// The row is out of date: the same program may stand in the inventory
    /// under another installation or process by now.
    Changed,
    No(NoFile),
}

impl Refused {
    fn why(self) -> NoFile {
        match self {
            Self::Changed => NoFile::Failed,
            Self::No(why) => why,
        }
    }
}

async fn file_of(calls: &impl Calls, row: &VerifiedRow) -> Result<VerifiedFile, Refused> {
    let request = PermissionSetupResolveRequest::new(
        row.module,
        row.target.clone(),
        row.feature,
        row.permission,
        row.install.clone(),
    )
    .map_err(|_| Refused::No(NoFile::Failed))?;
    match calls.resolve(request).await {
        Ok(reply) if reply.install_id == row.install && reply.program == row.program => {
            Ok(VerifiedFile::of(&reply))
        }
        Ok(_) => {
            crate::log_line!("computer permissions: the file asked for is another program's");
            Err(Refused::No(NoFile::Failed))
        }
        Err(error) => {
            crate::log_line!("computer permissions: no file for a program: {error}");
            Err(match error.code() {
                Some(UNVERIFIED) => Refused::No(NoFile::Unverified),
                Some(CHANGED) => Refused::Changed,
                _ => Refused::No(NoFile::Failed),
            })
        }
    }
}

/// Asks Subconscious for the file of exactly `row`, for the name its program
/// has in macOS's lists.
pub async fn resolve(calls: &impl Calls, row: &VerifiedRow) -> Result<VerifiedFile, NoFile> {
    file_of(calls, row).await.map_err(Refused::why)
}

/// The file for one press on `row`. A page can hold a row that is out of date
/// although nobody installed anything: when the person picks an app in one of
/// macOS's lists, macOS touches the app's files, and from then on they count as
/// another installation. So a row that is refused for that is looked up once
/// more, as the inventory lists the same program now.
pub async fn resolve_pressed(
    calls: &impl Calls,
    row: &VerifiedRow,
) -> Result<VerifiedFile, NoFile> {
    match file_of(calls, row).await {
        Err(Refused::Changed) => {}
        answer => return answer.map_err(Refused::why),
    }
    let inventory = list(calls).await.map_err(|_| NoFile::Failed)?;
    let same = |(module, now): &(
        &PermissionSetupInventoryModule,
        &PermissionSetupInventoryRow,
    )| {
        module.module_id == row.module
            && (now.feature, now.permission, now.program)
                == (row.feature, row.permission, row.program)
    };
    let (module, now) = rows(&inventory).find(same).ok_or(NoFile::Failed)?;
    let now = VerifiedRow::of(module, now).ok_or(NoFile::Unverified)?;
    resolve(calls, &now).await
}

#[cfg(test)]
mod tests;
