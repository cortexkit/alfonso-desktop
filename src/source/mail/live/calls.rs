use alfonso_core::panes::details_dialog::mail::{
    self as page, Answer, Read, Refusal, Request, Source, SourceRead, WiderAccess, service,
};
use alfonso_core::wire::{self, mail};
use serde::de::DeserializeOwned;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Call, Offer, Offers};
use crate::state::App;

type ReadReply<T> = Result<T, mail::Error>;

struct Names<'a>(&'a App);

impl service::Names for Names<'_> {
    fn computer(&self, id: &str) -> page::Computer {
        let data = &self.0.data;
        let here = data.project_computers.this_computer() == Some(id);
        let name = data
            .machines()
            .label(id, None)
            .or_else(|| here.then(|| data.this_label().map(str::to_owned)).flatten())
            .unwrap_or_else(|| {
                if here {
                    "this computer".into()
                } else {
                    "another computer".into()
                }
            });
        page::Computer {
            id: id.into(),
            name,
            here,
        }
    }

    fn agent(&self, id: &str) -> page::Agent {
        let name = self
            .0
            .agent(id)
            .map(|agent| agent.name.as_str())
            .filter(|name| !name.trim().is_empty() && *name != id)
            .unwrap_or("Another Fonso")
            .to_owned();
        page::Agent {
            id: id.into(),
            name,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Checks {
    source: Source,
    picker: Offer,
    state: Offer,
    fleet: Offer,
}

pub(super) enum Job {
    Overview(mail::Scope, Offer),
    Addresses(Checks, String, Vec<page::SavedAssignment>),
    Prepare(Box<service::ReviewRequest>, Offer, Offer),
    Commit(mail::Commit, Offer),
    Result(mail::ResultRequest, Offer),
    Gap(mail::GapSeen, Source, Offer),
    AskAutomation {
        epoch: Option<u64>,
        until: std::time::Instant,
    },
    Refused(Answer),
}

pub(super) enum Reply {
    Overview(ReadReply<mail::Assignments>),
    Addresses(Box<SourceBatch>),
    Prepared(Box<PreparedReply>),
    Commit(ReadReply<mail::Outcome>),
    Result(ReadReply<mail::Outcome>),
    Gap(ReadReply<mail::GapAcknowledged>),
    Automation(wire::permission_setup::mail::Answer),
    Refused(Answer),
}

pub(super) struct PreparedReply {
    request: service::ReviewRequest,
    answer: ReadReply<mail::Prepared>,
    wider_access: Option<WiderAccess>,
}

pub(super) struct SourceBatch {
    source: Source,
    machine: String,
    addresses: ReadReply<mail::Addresses>,
    permission: Option<wire::permission_setup::mail::Answer>,
    fleet: Option<mail::Assignments>,
    checks: Vec<(page::Revision, Option<ReadReply<mail::SourceState>>)>,
}

impl Job {
    pub(super) fn for_call(
        data: &super::super::Data,
        call: &Call,
        machine: &str,
        offers: Offers,
    ) -> Self {
        let inbox = data.inbox(&call.agent);
        let rows = inbox.and_then(|inbox| match &inbox.assignments {
            Read::Known(rows) => Some(rows),
            _ => None,
        });
        match &call.request {
            Request::AskAutomation { epoch, until } => Self::AskAutomation {
                epoch: *epoch,
                until: *until,
            },
            Request::Overview { agent } => Self::Overview(
                mail::Scope {
                    agent_id: Some(agent.clone()),
                },
                offers.registry_read,
            ),
            Request::Addresses { source, .. } => {
                let offer = offers.source(*source);
                Self::Addresses(
                    Checks {
                        source: *source,
                        picker: offer.addresses,
                        state: offer.state,
                        fleet: offers.registry_read,
                    },
                    machine.into(),
                    rows.into_iter()
                        .flat_map(|rows| &rows.rows)
                        .filter(|row| row.mailbox.source == *source)
                        .cloned()
                        .collect(),
                )
            }
            Request::Prepare(request) => {
                let rows = if request.change == page::Change::LiftLimit {
                    inbox.and_then(|inbox| inbox.assignments.last())
                } else {
                    rows
                };
                match rows
                    .zip(inbox)
                    .ok_or(Refusal::Changed)
                    .and_then(|(rows, inbox)| {
                        service::ReviewRequest::new(request.clone(), &inbox.addresses, rows)
                    }) {
                    Ok(review) => {
                        Self::Prepare(Box::new(review), offers.prepare, offers.gmail.addresses)
                    }
                    Err(refusal) => Self::Refused(Answer::Prepared(Box::new(Err(refusal)))),
                }
            }
            Request::Commit(commit) => Self::Commit(
                mail::Commit {
                    review_id: commit.review.id.clone(),
                    digest: commit.review.digest.clone(),
                    request_id: commit.request_id.clone(),
                },
                offers.commit,
            ),
            Request::Result { request_id } => Self::Result(
                mail::ResultRequest {
                    request_id: request_id.clone(),
                },
                offers.result,
            ),
            Request::GapSeen(gap) => {
                let source = rows
                    .and_then(|rows| {
                        rows.rows.iter().find(|row| {
                            row.key == gap.assignment && row.mailbox.computer.id == machine
                        })
                    })
                    .map(|row| row.mailbox.source);
                match source.zip(service::decimal(&gap.assignment).ok()) {
                    Some((source, expected_revision)) => Self::Gap(
                        mail::GapSeen {
                            assignment_id: gap.assignment.assignment_id.clone(),
                            expected_revision,
                            gap_id: gap.gap_id.clone(),
                        },
                        source,
                        offers.source(source).gap,
                    ),
                    None => Self::Refused(Answer::GapSeen(Err(Refusal::Changed))),
                }
            }
        }
    }

    pub(super) async fn run(self, consumer: &SubcConsumer, epoch: u64) -> Reply {
        match self {
            Self::AskAutomation {
                epoch: pressed,
                until,
            } => {
                use wire::permission_setup::mail;
                let answer = if pressed == Some(epoch) {
                    mail::ask(consumer, epoch, until).await
                } else {
                    mail::Answer::Failed
                };
                Reply::Automation(answer)
            }
            Self::Overview(scope, offer) => {
                Reply::Overview(send(consumer, epoch, scope.read(), offer, false).await)
            }
            Self::Addresses(checks, machine, rows) => {
                Reply::Addresses(Box::new(checks.read(consumer, epoch, machine, rows).await))
            }
            Self::Prepare(review, offer, gmail_addresses) => {
                let prepare = send(consumer, epoch, review.wire.request(), offer, false);
                let (answer, wider_access) = if review.wire.change == mail::Change::LiftLimit {
                    let (answer, access) = tokio::join!(
                        prepare,
                        wider_access(consumer, epoch, &review.wire.agent_id, gmail_addresses),
                    );
                    (answer, Some(access))
                } else {
                    (prepare.await, None)
                };
                Reply::Prepared(Box::new(PreparedReply {
                    request: *review,
                    answer,
                    wider_access,
                }))
            }
            Self::Commit(req, offer) => {
                Reply::Commit(send(consumer, epoch, req.request(), offer, true).await)
            }
            Self::Result(req, offer) => {
                Reply::Result(send(consumer, epoch, req.request(), offer, false).await)
            }
            Self::Gap(req, source, offer) => Reply::Gap(
                send(
                    consumer,
                    epoch,
                    req.request(source.provider()),
                    offer,
                    false,
                )
                .await,
            ),
            Self::Refused(answer) => Reply::Refused(answer),
        }
    }
}

impl Reply {
    pub(super) fn land(self, s: &App, call: &Call) -> Answer {
        let names = Names(s);
        match self {
            Self::Automation(answer) => Answer::Automation(answer),
            Self::Overview(value) => Answer::Overview(
                value
                    .map_err(|error| service::refusal(&error, &names))
                    .and_then(|value| service::assignments(&call.agent, value, &names)),
            ),
            Self::Addresses(batch) => {
                let permission = batch
                    .permission
                    .map(|answer| (batch.machine.clone(), answer));
                let read = batch.land(s, &call.agent);
                match permission {
                    Some((computer, permission)) => Answer::AppleAddresses {
                        read,
                        computer,
                        permission,
                    },
                    None => Answer::Addresses(Ok(read)),
                }
            }
            Self::Prepared(result) => {
                let PreparedReply {
                    request,
                    answer,
                    wider_access,
                } = *result;
                Answer::Prepared(Box::new(
                    answer
                        .map_err(|error| service::refusal(&error, &names))
                        .and_then(|value| request.prepared(value, &names))
                        .map(|mut prepared| {
                            prepared.wider_access = wider_access;
                            prepared
                        }),
                ))
            }
            Self::Commit(value) => Answer::Commit(service::outcome(&call.agent, value, &names)),
            Self::Result(Ok(value)) => {
                Answer::Result(service::outcome(&call.agent, Ok(value), &names))
            }
            Self::Result(Err(_)) => Answer::Result(page::Outcome::Unknown),
            Self::Gap(value) => Answer::GapSeen(
                value
                    .map(|_| ())
                    .map_err(|error| service::refusal(&error, &names)),
            ),
            Self::Refused(answer) => answer,
        }
    }
}

async fn wider_access(
    consumer: &SubcConsumer,
    epoch: u64,
    agent: &str,
    gmail_addresses: Offer,
) -> WiderAccess {
    if consumer.current_epoch() != epoch {
        return WiderAccess::default();
    }
    let gmail = wire::plugin_access::list(agent);
    let apple = wire::ability_access::list(agent);
    let (gmail, apple, addresses) = tokio::join!(
        gmail.call(consumer),
        apple.call(consumer),
        send(
            consumer,
            epoch,
            mail::addresses_request(mail::Provider::Gmail),
            gmail_addresses,
            false
        ),
    );
    WiderAccess {
        gmail: gmail
            .map(|body| mail::gmail_permission(&body))
            .unwrap_or_default(),
        apple_mail: apple
            .map(|body| mail::apple_mail_permission(&body))
            .unwrap_or_default(),
        gmail_account: addresses.ok().and_then(mail::gmail_account),
    }
}

impl Checks {
    async fn read(
        self,
        consumer: &SubcConsumer,
        epoch: u64,
        machine: String,
        rows: Vec<page::SavedAssignment>,
    ) -> SourceBatch {
        let source = self.source.provider();
        let fleet = async {
            if self.picker != Offer::Ready {
                return None;
            }
            send(
                consumer,
                epoch,
                mail::Scope::default().read(),
                self.fleet,
                false,
            )
            .await
            .ok()
        };
        let state = async {
            let mut checks = Vec::new();
            for row in rows {
                let answer = if row.mailbox.computer.id != machine {
                    None
                } else if let Ok(request) = row.key.source_request() {
                    Some(send(consumer, epoch, request.request(source), self.state, false).await)
                } else {
                    Some(Err(mail::Error::Unreadable))
                };
                checks.push((row.key, answer));
            }
            checks
        };
        let ((addresses, permission), fleet, checks) = tokio::join!(
            picker_addresses(
                cfg!(target_os = "macos") && self.source == Source::AppleMail,
                move || send(
                    consumer,
                    epoch,
                    mail::addresses_request(source),
                    self.picker,
                    false,
                ),
                move || wire::permission_setup::mail::status(consumer, epoch),
            ),
            fleet,
            state,
        );
        SourceBatch {
            source: self.source,
            machine,
            addresses,
            permission,
            fleet,
            checks,
        }
    }
}

async fn picker_addresses<AddressRead, PermissionRead>(
    look_up_permission: bool,
    mut addresses: impl FnMut() -> AddressRead,
    permission: impl FnOnce() -> PermissionRead,
) -> (
    ReadReply<mail::Addresses>,
    Option<wire::permission_setup::mail::Answer>,
)
where
    AddressRead: Future<Output = ReadReply<mail::Addresses>>,
    PermissionRead: Future<Output = wire::permission_setup::mail::Answer>,
{
    use wire::permission_setup::mail::Answer as Permission;

    let first = addresses().await;
    // Whatever keeps the source from reading, the code is the same; the detail
    // names it.
    let reason = match &first {
        Err(mail::Error::Refused(error)) if look_up_permission => error
            .detail
            .as_ref()
            .and_then(|detail| detail.reason.as_ref()),
        _ => None,
    };
    match reason {
        Some(mail::Reason::PermissionMissing) => match permission().await {
            // Permission may have changed between the two reads. If the second
            // read still fails, report it without starting the lookup over.
            Permission::Granted => (addresses().await, None),
            answer => (first, Some(answer)),
        },
        Some(mail::Reason::MailClosed) => (first, Some(Permission::MailClosed)),
        _ => (first, None),
    }
}

impl SourceBatch {
    fn land(self, s: &App, agent: &str) -> SourceRead {
        use service::Names as _;
        let names = Names(s);
        let computer = names.computer(&self.machine);
        let held = s
            .data
            .mail
            .inbox(agent)
            .and_then(|inbox| inbox.sources.get(self.source).last());
        let addresses = match self.addresses {
            Ok(value) if value.source == self.source.provider() => {
                service::addresses(value, self.fleet, &computer, &names)
            }
            Err(mail::Error::Refused(error))
                if matches!(
                    error.code,
                    mail::RefusalCode::UnknownOperation | mail::RefusalCode::TooOld
                ) =>
            {
                page::Addresses {
                    rows: Vec::new(),
                    incomplete: vec![computer.clone()],
                    not_yet: false,
                }
            }
            _ => page::Addresses {
                rows: held
                    .into_iter()
                    .flat_map(|read| &read.addresses.rows)
                    .cloned()
                    .map(|mut row| {
                        row.availability = page::Availability::Unknown;
                        row
                    })
                    .collect(),
                not_yet: held.is_some_and(|read| read.addresses.not_yet),
                incomplete: vec![computer.clone()],
            },
        };
        let checks = self
            .checks
            .into_iter()
            .map(|(key, value)| {
                let status = match value {
                    Some(Ok(value)) => {
                        if let Some(check) = service::check(&key, value, self.source, &names) {
                            return check;
                        }
                        page::Status::Unknown
                    }
                    Some(Err(mail::Error::Refused(error)))
                        if matches!(
                            error.code,
                            mail::RefusalCode::TooOld | mail::RefusalCode::UnknownOperation
                        ) =>
                    {
                        page::Status::TooOld
                    }
                    Some(Err(_)) => page::Status::Unknown,
                    None => page::Status::FonsoElsewhere(computer.clone()),
                };
                let prior = held.and_then(|read| read.checks.iter().find(|check| check.key == key));
                let mut problems = vec![status];
                problems.extend(
                    prior
                        .into_iter()
                        .flat_map(|check| check.problems.iter())
                        .filter(|status| matches!(status, page::Status::Missed(_)))
                        .cloned(),
                );
                page::Check {
                    key,
                    last_checked: prior.and_then(|check| check.last_checked),
                    checks_less_often: false,
                    problems,
                }
            })
            .collect();
        SourceRead { addresses, checks }
    }
}

async fn send<T: DeserializeOwned>(
    consumer: &SubcConsumer,
    epoch: u64,
    request: wire::Request,
    offer: Offer,
    confirm: bool,
) -> ReadReply<T> {
    if offer == Offer::Old {
        return Err(mail::Error::Refused(mail::Refusal::from_parts(
            "unknown_operation".into(),
            String::new(),
            None,
        )));
    }
    if offer != Offer::Ready || consumer.current_epoch() != epoch {
        return Err(mail::Error::Unreadable);
    }
    let (target, identity, body) = request;
    let options = if confirm {
        wire::operation_options(wire::Op::MailCommit, wire::call_options(), Some(true))
    } else {
        wire::call_options()
    };
    // Open separately from sending: no call helper can repeat a commit or
    // acknowledgement, even if a route happens to close during a press.
    let answer = match consumer.open_route(target, identity, options.clone()).await {
        Ok(route) if consumer.current_epoch() == epoch => {
            consumer.request(&route, body, options).await
        }
        _ => return Err(mail::Error::Unreadable),
    };
    match answer {
        Ok(bytes) => mail::decode(&bytes),
        Err(CallError::Module(error)) => Err(mail::Error::Refused(mail::Refusal::from_parts(
            error.code,
            error.message,
            error.detail,
        ))),
        Err(_) => Err(mail::Error::Unreadable),
    }
}

#[cfg(test)]
#[tokio::test]
async fn mail_picker_checks_status_only_for_local_permission_and_retries_a_grant_once() {
    use std::cell::Cell;
    use wire::permission_setup::mail::Answer as Permission;

    let denied = Some(Permission::Denied);
    let closed = Some(Permission::MailClosed);
    for (local_apple, reason, granted, reads, statuses, expected) in [
        (true, "permission_missing", true, 2, 1, None),
        (true, "permission_missing", false, 1, 1, denied),
        (true, "mail_closed", true, 1, 0, closed),
        (true, "not_readable", true, 1, 0, None),
        (false, "permission_missing", true, 1, 0, None),
        (false, "mail_closed", true, 1, 0, None),
    ] {
        let address_calls = Cell::new(0);
        let status_calls = Cell::new(0);
        // Even if the second read repeats the refusal, there is no third read.
        let (reply, permission) = picker_addresses(
            local_apple,
            || async {
                address_calls.set(address_calls.get() + 1);
                mail::decode(
                    format!(
                        r#"{{"error":{{"code":"source_unavailable","message":"refused","detail":{{"retryable":true,"reason":"{reason}"}}}}}}"#
                    )
                    .as_bytes(),
                )
            },
            || async {
                status_calls.set(status_calls.get() + 1);
                if granted {
                    Permission::Granted
                } else {
                    Permission::Denied
                }
            },
        )
        .await;
        assert!(
            matches!(reply, Err(mail::Error::Refused(error)) if error.code == mail::RefusalCode::SourceUnavailable)
        );
        assert_eq!(address_calls.get(), reads);
        assert_eq!(status_calls.get(), statuses);
        assert_eq!(permission, expected, "{local_apple} {reason} {granted}");
    }
}
