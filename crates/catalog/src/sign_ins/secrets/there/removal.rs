//! A password listed by this vault but usable only on a different computer.
//! Never look up a local secret or a different computer by password name.

use super::{Owner, Password, State};
use crate::sign_ins::state::Input;
use crate::wire::{
    Op, Request,
    secrets::{DeleteStatement, Failure, delete::elsewhere_preview},
    vault_approval::Authority,
    vault_cards::{ApprovalRequest, home::Home},
};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Removal {
    computer: String,
    password: Password,
    home: Home,
    label: String,
    link: u64,
    choice: String,
}

/// A checked statement and the one listing for which it was requested.
pub struct Review {
    pub removal: Removal,
    statement: DeleteStatement,
}

impl State {
    /// Require one unambiguous entry, including when a vault accidentally
    /// lists the same address twice. No answer from its owner is needed.
    pub fn removal(
        &self,
        computer: &str,
        name: &str,
        owner: &dyn Fn(&str) -> Owner,
        link: u64,
    ) -> Option<Removal> {
        let home = self.local()?;
        let Authority::Confirm(here) = home.authority() else {
            return None;
        };
        if !self.may_delete()
            || computer.strip_prefix("fed-computer:") == Some(here.as_str())
            || home
                .member()
                .is_some_and(|member| member.strip_prefix("fed-computer:") != Some(here.as_str()))
        {
            return None;
        }
        let mut matches = self
            .there
            .iter()
            .filter(|row| row.computer == computer)
            .flat_map(|row| &row.passwords)
            .filter(|row| row.name == name);
        let password = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        let (_, _, bytes) = elsewhere_preview(computer, password).ok()?;
        let choice = format!("{link}:{here}:{:x}", Sha256::digest(&bytes));
        let who = owner(computer);
        let mut label = who.called().to_owned();
        // A missing name or two identical ones must not make two destructive
        // prompts indistinguishable. Use a short, unique part of the id.
        let same: Vec<_> = self
            .there
            .iter()
            .filter(|row| {
                row.computer != computer
                    && owner(&row.computer).called().eq_ignore_ascii_case(&label)
            })
            .collect();
        if !matches!(who, Owner::Named(_)) || !same.is_empty() {
            let id = computer.strip_prefix("fed-computer:")?;
            let suffix = id.get(id.len().checked_sub(8)?..)?;
            if same.iter().any(|row| row.computer.ends_with(suffix)) {
                return None;
            }
            label = format!("{label} ({suffix})");
        }
        Some(Removal {
            computer: computer.into(),
            password: password.clone(),
            home: home.clone(),
            label,
            link,
            choice,
        })
    }
}

impl Removal {
    pub fn computer(&self) -> &str {
        &self.computer
    }
    pub fn name(&self) -> &str {
        &self.password.name
    }
    pub fn subject(&self) -> String {
        format!("“{}” for {}", self.name(), self.label)
    }
    pub fn control(&self) -> String {
        format!("secrets-delete-there-{}", self.choice)
    }

    pub fn prepare(&self, input: Input<'_>) -> Option<Request> {
        let request = elsewhere_preview(&self.computer, &self.password).ok()?;
        super::super::authorize(
            input,
            Op::VaultSecretDelete.name(),
            &self.computer,
            &self.choice,
        )
        .then_some(request)
    }

    pub fn review(self, body: &[u8]) -> Result<Review, Failure> {
        let statement =
            DeleteStatement::decode_elsewhere(body, &self.computer, &self.password, &self.home)?;
        Ok(Review {
            removal: self,
            statement,
        })
    }
}

impl Review {
    pub fn control(&self) -> String {
        format!("secrets-confirm-there-{}", self.statement.request_id())
    }

    pub fn question(&self) -> (String, String) {
        let title = format!("Delete the saved sudo password {}?", self.removal.subject());
        let count = self.statement.items();
        let what = if count == 1 {
            "this copy".into()
        } else {
            format!("these {count} copies")
        };
        (
            title,
            format!(
                "Your computers will remove {what} when they sync. This won’t change the login password or delete a newer copy."
            ),
        )
    }

    pub fn commit(
        &self,
        current: &Removal,
        now: i64,
        input: Input<'_>,
    ) -> Result<Option<ApprovalRequest>, Failure> {
        if current != &self.removal {
            return Err(Failure::SetChanged);
        }
        let request = self.statement.commit(now, current.home.authority())?;
        let choice = format!("{}:{}", current.choice, self.statement.request_id());
        Ok(super::super::authorize(
            input,
            Op::VaultSecretDelete.name(),
            &current.computer,
            &choice,
        )
        .then_some(request))
    }
}
