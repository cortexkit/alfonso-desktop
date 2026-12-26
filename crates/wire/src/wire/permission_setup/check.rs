//! Reading what the installed programs need and what macOS allows them now,
//! and resolving one row for a press. Everything here only reads.

use std::collections::HashSet;

use subc_client_rs::{
    PermissionSetupError, PermissionSetupFeature, PermissionSetupInstallId,
    PermissionSetupInventoryModule, PermissionSetupInventoryReply, PermissionSetupInventoryRow,
    PermissionSetupModule, PermissionSetupPermission, PermissionSetupProgram,
    PermissionSetupResolveReply, PermissionSetupResolveRequest, PermissionSetupTarget,
    PermissionStatusPair, PermissionStatusReply, PermissionStatusRequest, PermissionStatusRow,
    PermissionStatusState, SubcConsumer,
};
use subc_protocol::RouteTarget;

use super::{Handoff, VerifiedFile};
use crate::wire::{Op, Request, call_options, request};

/// The code Subconscious refuses a press with when the installed program is
/// no longer the one it verified.
const UNVERIFIED: &str = "installation_unverified";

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
}

impl Reading {
    /// The inventory alone: which rows there are, with no state known.
    pub fn listed(inventory: PermissionSetupInventoryReply) -> Self {
        Self {
            inventory,
            answers: None,
        }
    }

    /// What a check found. `rows` are the states each of the inventory's
    /// processes answered.
    pub fn checked(inventory: PermissionSetupInventoryReply, answers: Vec<Answers>) -> Self {
        Self {
            inventory,
            answers: Some(answers),
        }
    }

    /// The same rows without their states, which are only as good as the
    /// moment they were asked for.
    pub fn without_states(&self) -> Self {
        Self::listed(self.inventory.clone())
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
/// for once more; after that they stay unknown.
pub async fn check(calls: &impl Calls) -> Result<Reading, Gone> {
    let mut before = list(calls).await?;
    for _ in 0..TRIES {
        let answers = ask(calls, &before).await;
        let after = list(calls).await?;
        if programs(&before) == programs(&after) {
            return Ok(Reading::checked(after, answers));
        }
        crate::log_line!("computer permissions: a program changed during the check");
        before = after;
    }
    Ok(Reading::checked(before, Vec::new()))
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
    module: PermissionSetupModule,
    target: PermissionSetupTarget,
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

    /// What the card beside System Settings is given for this row.
    pub fn handoff(&self, file: VerifiedFile) -> Handoff {
        Handoff {
            feature: self.feature,
            permission: self.permission,
            program: self.program,
            file,
        }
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

/// Asks Subconscious for the file of exactly `row`, for one press.
pub async fn resolve(calls: &impl Calls, row: &VerifiedRow) -> Result<VerifiedFile, NoFile> {
    let request = PermissionSetupResolveRequest::new(
        row.module,
        row.target.clone(),
        row.feature,
        row.permission,
        row.install.clone(),
    )
    .map_err(|_| NoFile::Failed)?;
    match calls.resolve(request).await {
        Ok(reply) if reply.install_id == row.install && reply.program == row.program => {
            Ok(VerifiedFile::of(&reply))
        }
        Ok(_) => {
            crate::log_line!("computer permissions: the answer to a press names another program");
            Err(NoFile::Failed)
        }
        Err(error) => {
            crate::log_line!("computer permissions: a press got no file: {error}");
            Err(if error.code() == Some(UNVERIFIED) {
                NoFile::Unverified
            } else {
                NoFile::Failed
            })
        }
    }
}

#[cfg(test)]
mod tests;
