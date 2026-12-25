//! The hint that a Fonso needs a permission: which programs wait for one now,
//! shown once a feature, and which of them the person closed.

use std::collections::HashSet;

use subc_client_rs::{
    PermissionSetupPermission, PermissionSetupRequestId, PermissionSetupWatchSnapshot,
};

use super::{Feature, TITLE};

/// The button that leads to the page.
pub const SET_UP: &str = "Set up\u{2026}";
/// What the hint's x is called.
pub const CLOSE: &str = "Close";

/// One feature that waits for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub feature: Feature,
    permissions: Vec<PermissionSetupPermission>,
    /// The open requests it stands for.
    ids: Vec<PermissionSetupRequestId>,
}

impl Hint {
    /// "Computer Use needs a permission on this Mac". The words name no
    /// Fonso: Subconscious doesn't say which one asked.
    pub fn words(&self) -> String {
        let needs = match self.feature {
            Feature::MailAndMessages => "need",
            _ => "needs",
        };
        let what = match self.permissions.len() {
            0 | 1 => "a permission".to_owned(),
            n => format!("{n} permissions"),
        };
        format!("{} {needs} {what} on this Mac", self.feature.name())
    }

    /// The second line of its notification.
    pub fn notification_body() -> String {
        format!("Set it up in Settings, under {TITLE}.")
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.ids.iter().map(PermissionSetupRequestId::as_str)
    }
}

/// The hints of the open requests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hints {
    /// None while the watch isn't open: then nothing is known of them.
    listed: Option<Vec<Hint>>,
    /// The requests whose hint the person closed. An id is given once, so
    /// one the service no longer lists is forgotten.
    closed: HashSet<PermissionSetupRequestId>,
}

impl Hints {
    /// Takes the whole list of open requests, or that the watch was lost.
    /// Returns whether anything a reader could see changed.
    pub fn take(&mut self, snapshot: Option<&PermissionSetupWatchSnapshot>) -> bool {
        let before = (self.listed.is_some(), self.shown());
        self.listed = snapshot.map(|snapshot| {
            let ids: HashSet<_> = snapshot.requests.iter().map(|r| &r.request_id).collect();
            self.closed.retain(|id| ids.contains(id));
            let mut hints: Vec<Hint> = Vec::new();
            for request in &snapshot.requests {
                let feature = Feature::of(request.feature);
                let at = hints.iter().position(|hint| hint.feature == feature);
                let hint = match at {
                    Some(at) => &mut hints[at],
                    None => {
                        hints.push(Hint {
                            feature,
                            permissions: Vec::new(),
                            ids: Vec::new(),
                        });
                        hints.last_mut().expect("just added")
                    }
                };
                hint.ids.push(request.request_id.clone());
                for permission in &request.permissions {
                    if !hint.permissions.contains(permission) {
                        hint.permissions.push(*permission);
                    }
                }
            }
            hints.sort_by_key(|hint| hint.feature);
            hints
        });
        before != (self.listed.is_some(), self.shown())
    }

    /// The hints to show, in the page's order: those with a request the
    /// person hasn't closed.
    pub fn shown(&self) -> Vec<Hint> {
        self.listed
            .iter()
            .flatten()
            .filter(|hint| hint.ids.iter().any(|id| !self.closed.contains(id)))
            .cloned()
            .collect()
    }

    /// Whether the open requests are known, so a notification can tell a new
    /// one from one that waited already.
    pub fn known(&self) -> bool {
        self.listed.is_some()
    }

    /// The person closed the hint for `feature`: the requests it stands for
    /// now stay closed, and only a new one brings it back.
    pub fn close(&mut self, feature: Feature) -> bool {
        let Some(hint) = self
            .listed
            .iter()
            .flatten()
            .find(|hint| hint.feature == feature)
        else {
            return false;
        };
        let before = self.closed.len();
        self.closed.extend(hint.ids.iter().cloned());
        self.closed.len() != before
    }
}

/// Open requests for other parts' tests, each as (id, feature, permissions).
#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use serde_json::json;

    use super::PermissionSetupWatchSnapshot;

    pub fn requests(open: &[(&str, &str, &[&str])]) -> PermissionSetupWatchSnapshot {
        let requests: Vec<_> = open
            .iter()
            .enumerate()
            // Two requests of one feature come from two processes.
            .map(|(spawn, (id, feature, permissions))| {
                json!({
                    "request_id": id, "module_id": "cerebellum",
                    "target": {"incarnation": "d1", "spawn": spawn},
                    "feature": feature, "permissions": permissions, "remaining_ms": 300_000,
                })
            })
            .collect();
        let body = json!({"op": "permission.setup_watch", "requests": requests});
        serde_json::from_value(body).expect("the client library reads it")
    }
}
