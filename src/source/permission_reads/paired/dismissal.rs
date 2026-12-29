//! Dismiss acknowledges a notice, not a permission. Even an old notice
//! gets a successful reply, so only a new list can take the row away.

use super::{App, Arc, CancelWrite, Data, Op, Operation, Route, json, route_now};
use alfonso_core::wire::{call, call_options, permissions::Restored, request};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    machine: Option<String>,
    link: (String, u64),
    notice: Restored,
}

pub(super) struct Sending {
    target: Target,
    pub(super) cancel: Arc<CancelWrite>,
}

impl Sending {
    pub(super) fn check(&self, data: &Data, machine: &str) {
        if paired(data, machine, self.target.notice)
            .is_none_or(|route| route.link() != self.target.link)
        {
            self.cancel.cancel();
        }
    }
}

fn paired(data: &Data, machine: &str, notice: Restored) -> Option<Route> {
    let schedule = data.permission_reads.paired.machines.get(machine)?;
    let route = route_now(data, machine)?;
    if schedule.unpaired
        || !schedule.current_over(&route)
        || schedule.held.inventory.as_ref()?.restored != Some(notice)
        || !super::super::elsewhere::connected(data, &route.fingerprint)
    {
        return None;
    }
    route.permissions(machine).ok()?.check_dismiss().ok()?;
    Some(route)
}

impl Target {
    pub(crate) fn for_notice(data: &Data, machine: Option<&str>, notice: Restored) -> Option<Self> {
        let reads = &data.permission_reads;
        let link = if let Some(machine) = machine {
            if reads.paired.machines.get(machine)?.dismissing.is_some() {
                return None;
            }
            paired(data, machine, notice)?.link()
        } else {
            if reads.down
                || !reads.notice_current
                || reads.dismissing.is_some()
                || !data.module_names.permissions_went_back()
                || data.permissions.failed.is_some()
                || data.permissions.inventory.as_ref()?.restored != Some(notice)
            {
                return None;
            }
            (String::new(), reads.link)
        };
        Some(Self {
            machine: machine.map(str::to_owned),
            link,
            notice,
        })
    }

    pub(crate) fn current(&self, data: &Data) -> bool {
        Self::for_notice(data, self.machine.as_deref(), self.notice).as_ref() == Some(self)
    }

    pub(crate) fn operation(&self) -> Operation {
        Operation {
            kind: Op::PermissionsWentBackSeen.name(),
            target: json!([self.machine, self.link]).to_string(),
            choice: self.notice.seen_params().to_string(),
        }
    }

    pub(crate) fn binding(&self) -> u64 {
        self.link.1
    }

    /// Only a press authorised by the input gate enters here. If the reply
    /// is lost, read that computer's permission list instead of sending
    /// Dismiss again. A new notice may have replaced the one we saw.
    pub(crate) fn send(self, s: &mut App) {
        if !self.current(&s.data) {
            return;
        }
        let Some(live) = s.live.as_ref() else {
            return;
        };
        let out = live.out.clone();
        let notice = self.notice;
        if let Some(machine) = self.machine.clone() {
            let Some(route) = paired(&s.data, &machine, notice) else {
                return;
            };
            let Some(schedule) = s.data.permission_reads.paired.machines.get_mut(&machine) else {
                return;
            };
            let cancel = Arc::new(CancelWrite::default());
            schedule.dismissing = Some(Sending {
                target: self.clone(),
                cancel: cancel.clone(),
            });
            schedule.changed = true;
            live.runtime.spawn(async move {
                let reply = match route.permissions(&machine) {
                    Ok(there) => there.dismiss(notice, &cancel).await,
                    Err(error) => Err(error),
                };
                out.change(move |data| {
                    let Some(schedule) = data.permission_reads.paired.machines.get_mut(&machine)
                    else {
                        return;
                    };
                    if schedule
                        .dismissing
                        .take_if(|sent| sent.target == self)
                        .is_some()
                    {
                        schedule.changed = true;
                        schedule.owe(false);
                        if reply.is_err() {
                            alfonso_core::log_line!(
                                "permissions: checking a paired notice after Dismiss did not answer"
                            );
                        }
                    }
                });
            });
        } else {
            let Some(consumer) = live.consumer.get().cloned() else {
                return;
            };
            s.data.permission_reads.dismissing = Some(notice);
            super::Shown::apply(&mut s.data.permissions, |_| true);
            live.runtime.spawn(async move {
                let (to, id, body) = request(Op::PermissionsWentBackSeen, &notice.seen_params());
                let result = call(&consumer, to, id, body, call_options()).await;
                out.change(move |data| {
                    if data.permission_reads.link == self.link.1 && data.permission_reads.dismissing == Some(notice) {
                        data.permission_reads.dismissing = None;
                        data.permission_reads.notice_current = false;
                        data.force_permission_read(true);
                        if result.is_err() { alfonso_core::log_line!("permissions: checking the local notice after Dismiss did not answer"); }
                    }
                });
            });
        }
    }
}
