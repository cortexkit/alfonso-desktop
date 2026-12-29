//! Deleting restore points (`backup.delete_restore_points`) and changing the
//! account's storage limit (`engram.quota_set`).
//!
//! A deletion is read first as a preview, which asks nothing of the person
//! and records nothing; the deletion itself then names the preview by its
//! digest, so engram removes exactly the points the person saw. engram asks
//! this computer's check before every deletion, even one from this app, and
//! before a limit lower than the one set.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Refusal, Request};
use crate::{gate::Operation, wire::Op};

/// Which restore points of one computer a deletion takes: exactly one of
/// engram's two ways of choosing them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Selector {
    /// These points, by generation.
    Generations(Vec<u64>),
    /// Every point taken strictly before this instant (Unix epoch
    /// milliseconds). engram takes the oldest 256 of them at a time and
    /// counts the rest in the answer's `remaining`.
    OlderThan(i64),
}

/// A deletion: a computer and which of its restore points.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Deletion {
    pub computer: String,
    pub selector: Selector,
}

impl Deletion {
    fn params(&self, request_key: &str) -> Value {
        let mut params = json!({"computer": self.computer, "requestKey": request_key});
        match &self.selector {
            Selector::Generations(generations) => params["generations"] = json!(generations),
            Selector::OlderThan(at) => params["olderThan"] = json!(at),
        }
        params
    }

    /// The preview: what the deletion would remove and what it would keep,
    /// with the digest a deletion of exactly that names. engram wants a
    /// request key on a preview too; each preview takes a new one, since a
    /// key used again would answer the first preview's view.
    pub fn preview(&self, request_key: &str) -> Request {
        let mut params = self.params(request_key);
        params["dryRun"] = json!(true);
        (Op::BackupDeleteRestorePoints, params)
    }

    /// The deletion of what the preview with `digest` showed, under a key of
    /// its own. Sent again after a lost answer with the same key and the
    /// same digest, it gets engram's first answer and deletes nothing twice.
    pub fn delete(&self, digest: &str, request_key: &str) -> Request {
        let mut params = self.params(request_key);
        params["dryRun"] = json!(false);
        params["viewDigest"] = json!(digest);
        (Op::BackupDeleteRestorePoints, params)
    }

    /// What a press on the box's delete button authorises: these restore
    /// points of this computer, as the preview named `digest` showed them.
    pub fn operation(&self, digest: &str) -> Operation {
        let which = match &self.selector {
            Selector::Generations(generations) => generations
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(","),
            Selector::OlderThan(at) => format!("before {at}"),
        };
        Operation {
            kind: Op::BackupDeleteRestorePoints.name(),
            target: format!("{}/{which}", self.computer),
            choice: digest.into(),
        }
    }
}

/// A deletion's answer, or its preview's.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// The points it removes, oldest first.
    pub delete: Vec<Doomed>,
    // engram lists here the chosen points that can't go, and sends the
    // list even when it is empty. One without it named none, and the line
    // that says why some stay is then left out.
    #[serde(default)]
    pub keep: Vec<Kept>,
    /// How many more points the date chose beyond those it removes.
    pub remaining: Option<u64>,
    /// Nothing of the computer stays in the cloud after exactly this
    /// deletion. engram says so only then, which it can only for a computer
    /// that was removed: the newest point of any other can't go.
    #[serde(default)]
    pub removes_last: bool,
    /// The most storage the deletion frees, once engram's nightly cleanup
    /// has run: other points can hold some of the same data. Absent when the
    /// size of any point isn't known.
    pub frees_about_bytes: Option<u64>,
    /// The digest a deletion of exactly this preview names. Only a preview
    /// has it.
    pub view_digest: Option<String>,
    /// A deletion's answer says whether it removed anything; a preview has
    /// none.
    pub deleted: Option<bool>,
}

/// A restore point a deletion removes.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Doomed {
    pub generation: u64,
    /// What only this point holds, when known.
    pub new_bytes: Option<u64>,
}

/// A chosen restore point that can't go, and why: `newest`, `in_use`,
/// `holds_last_copy`, `removing`, `changed` or `not_available`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Kept {
    pub generation: u64,
    pub reason: String,
}

impl Refusal {
    /// The restore points a refused deletion names, with why each can't go.
    /// engram names them whenever the points no longer stand as the preview
    /// showed them; any other refusal names none.
    pub fn ranks(&self) -> Vec<Kept> {
        self.detail
            .as_ref()
            .and_then(|detail| detail.get("ranks"))
            .and_then(|ranks| serde_json::from_value(ranks.clone()).ok())
            .unwrap_or_default()
    }

    /// What the account already stores, which a refused lower limit names.
    pub fn used_bytes(&self) -> Option<u64> {
        self.detail.as_ref()?.get("usedBytes")?.as_u64()
    }
}

/// Sets the account's storage limit. engram raises it at once, and asks
/// this computer's check before lowering it.
pub fn quota_set(quota_bytes: u64) -> Request {
    (Op::BackupQuotaSet, json!({"quotaBytes": quota_bytes}))
}

/// What a press on the limit's Save authorises: this limit, in bytes.
pub fn quota_operation(quota_bytes: u64) -> Operation {
    Operation {
        kind: Op::BackupQuotaSet.name(),
        target: "storage limit".into(),
        choice: quota_bytes.to_string(),
    }
}

/// `engram.quota_set`'s answer: the limit now set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaAnswer {
    pub quota_bytes: Option<u64>,
}
