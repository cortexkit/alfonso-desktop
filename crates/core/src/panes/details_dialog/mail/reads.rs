use super::{
    Addresses, Assignment, Limit, Limits, Mailbox, Overview, Revision, Rule, Source, Status,
};

/// A failed refresh isn't a report that the saved rows have gone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Read<T> {
    #[default]
    Unread,
    Known(T),
    Failed(Option<T>),
}

impl<T: PartialEq> Read<T> {
    pub fn hold<E>(&mut self, answer: Result<T, E>) -> bool {
        match answer {
            Ok(answer) if matches!(self, Self::Known(held) if *held == answer) => false,
            Ok(answer) => {
                *self = Self::Known(answer);
                true
            }
            Err(_) if matches!(self, Self::Failed(_)) => false,
            Err(_) => {
                let last = match std::mem::take(self) {
                    Self::Known(last) => Some(last),
                    _ => None,
                };
                *self = Self::Failed(last);
                true
            }
        }
    }

    pub fn last(&self) -> Option<&T> {
        match self {
            Self::Unread => None,
            Self::Known(read) => Some(read),
            Self::Failed(last) => last.as_ref(),
        }
    }

    pub fn known(&self) -> bool {
        matches!(self, Self::Known(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedAssignment {
    pub key: Revision,
    pub mailbox: Mailbox,
    pub rule: Rule,
    pub pending: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Assignments {
    pub rows: Vec<SavedAssignment>,
    pub limit: Limit,
    pub limits: Limits,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub key: Revision,
    pub last_checked: Option<i64>,
    pub checks_less_often: bool,
    /// A gap can coexist with a problem that prevents a check right now.
    pub problems: Vec<Status>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceRead {
    pub addresses: Addresses,
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sources {
    pub gmail: Read<SourceRead>,
    pub apple: Read<SourceRead>,
}

impl Sources {
    pub fn get(&self, source: Source) -> &Read<SourceRead> {
        match source {
            Source::Gmail => &self.gmail,
            Source::AppleMail => &self.apple,
        }
    }

    pub fn get_mut(&mut self, source: Source) -> &mut Read<SourceRead> {
        match source {
            Source::Gmail => &mut self.gmail,
            Source::AppleMail => &mut self.apple,
        }
    }

    pub fn addresses(&self) -> Addresses {
        let mut out = Addresses {
            not_yet: (self.gmail.last()).is_some_and(|read| read.addresses.not_yet),
            ..Default::default()
        };
        for source in [&self.gmail, &self.apple] {
            if let Some(read) = source.last() {
                out.rows
                    .extend(read.addresses.rows.iter().cloned().map(|mut row| {
                        if !source.known() {
                            if !out.incomplete.contains(&row.mailbox.computer) {
                                out.incomplete.push(row.mailbox.computer.clone());
                            }
                            row.availability = super::Availability::Unknown;
                        } else if out.not_yet && row.availability == super::Availability::UseGmail {
                            // Gmail can't take the address yet, so it's no
                            // way out for a Google account in Apple Mail.
                            row.availability = super::Availability::NotYet;
                        }
                        row
                    }));
                for computer in &read.addresses.incomplete {
                    if !out.incomplete.contains(computer) {
                        out.incomplete.push(computer.clone());
                    }
                }
            }
        }
        out.sort();
        out
    }

    pub fn join(
        &self,
        assigned: &Read<Assignments>,
        previous: Option<&Overview>,
    ) -> Option<Overview> {
        let assignments = assigned.last()?;
        let next = Overview {
            assignments: assignments
                .rows
                .iter()
                .map(|row| self.join_row(row, assigned.known()))
                .collect(),
            limit: assignments.limit.clone(),
            limits: assignments.limits,
        };
        Some(match previous {
            Some(held) => held.refresh(next),
            None => next,
        })
    }

    fn join_row(&self, row: &SavedAssignment, assignment_known: bool) -> Assignment {
        let source = self.get(row.mailbox.source);
        let check = source
            .last()
            .and_then(|read| read.checks.iter().find(|check| check.key == row.key));
        let problem = check.filter(|_| source.known()).map(|check| {
            check
                .problems
                .iter()
                .min_by_key(|status| status.priority())
                .cloned()
                .unwrap_or(Status::Ok)
        });
        let state = match (assignment_known, row.pending, problem) {
            (true, _, Some(Status::TooOld)) => Status::TooOld,
            (true, true, _) => Status::Pending,
            (true, false, Some(status)) => status,
            _ => Status::Unknown,
        };
        Assignment {
            key: row.key.clone(),
            mailbox: row.mailbox.clone(),
            rule: row.rule.clone(),
            state,
            last_checked: check.and_then(|check| check.last_checked),
            checks_less_often: check.is_some_and(|check| check.checks_less_often),
        }
    }
}

impl Status {
    fn priority(&self) -> u8 {
        match self {
            Self::TooOld => 0,
            Self::Pending => 1,
            Self::SignInNeeded(_)
            | Self::MailClosed
            | Self::PermissionMissing(_)
            | Self::ClockWrong
            | Self::FonsoElsewhere(_) => 2,
            Self::LimitReached { .. } | Self::Unreachable(_) | Self::Starting => 3,
            Self::Unknown => 4,
            Self::Missed(_) => 5,
            Self::Ok => 6,
        }
    }
}
