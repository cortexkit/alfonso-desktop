//! Writes and their readbacks go to the computer whose closed row was shown.

use alfonso_core::wire::{Op, ask_keep, ask_reopen, asks};

use super::{Data, Live, reach::WritePlace};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub id: String,
    pub agent: String,
    pub place: WritePlace,
    pub revision: u64,
}

impl Target {
    pub(crate) fn current(&self, data: &Data) -> bool {
        self.place == data.write_place(&self.agent)
    }
}

pub(crate) enum Action {
    Reopen,
    Park(ask_keep::Keep),
}

impl Action {
    pub(crate) fn op(&self) -> Op {
        match self {
            Self::Reopen => Op::CoreAskReopen,
            Self::Park(_) => Op::CoreAskKeepForLater,
        }
    }
}

pub(crate) struct Reply {
    pub target: Target,
    pub state: State,
}

pub(crate) enum State {
    Acknowledged(Box<ask_reopen::Reopened>),
    Readback {
        read: Result<asks::Record, String>,
        refusal: Option<ask_reopen::Refused>,
        parked: bool,
    },
    Refused(ask_reopen::Refused),
}

impl Live {
    pub(crate) fn change_closed_question(
        &self,
        data: &mut Data,
        target: Target,
        action: Action,
    ) -> bool {
        if !target.current(data)
            || target.place.computer().is_some_and(|computer| {
                data.offers_question_write(computer, action.op()) != Some(true)
            })
        {
            return false;
        }
        let Some(reached) = self.reach(data, &target.agent) else {
            return false;
        };
        if !target.current(data) || reached.conn.paired_fingerprint() != target.place.computer() {
            return false;
        }
        let Some(write) = self.write_to(data, &target.agent) else {
            return false;
        };
        if !data.begin_question_write(&target.id) {
            return false;
        }
        let out = self.out.clone();
        self.runtime.spawn(async move {
            use ask_reopen::Refused;
            let parked = matches!(&action, Action::Park(_));
            let refusal = match action {
                Action::Reopen => match ask_reopen::send(&write, &target.id, target.revision).await
                {
                    Ok(ack) => {
                        let guard = reached.clone();
                        let target = target.clone();
                        out.change(move |data| {
                            if guard.current(data) && target.current(data) {
                                data.closed_changes.push(Reply {
                                    target,
                                    state: State::Acknowledged(Box::new(ack)),
                                });
                            }
                        });
                        None
                    }
                    Err(why) => Some(why),
                },
                Action::Park(keep) => {
                    match ask_keep::send(&write, &target.id, &keep, Some(target.revision)).await {
                        Ok(_) => None,
                        Err(why) if why.revised => Some(Refused::Revised),
                        Err(why) if why.maybe_sent => Some(Refused::Unconfirmed),
                        Err(why) if why.missing => Some(Refused::Missing),
                        Err(why) => Some(Refused::Other(why.reason)),
                    }
                }
            };
            let state = match refusal {
                None | Some(Refused::Revised | Refused::Unconfirmed | Refused::NotClosed) => {
                    let read = asks::get_record(&reached.conn, &target.id).await;
                    State::Readback {
                        read,
                        refusal,
                        parked,
                    }
                }
                Some(why) => State::Refused(why),
            };
            out.change(move |data| {
                data.finish_question_write(&target.id);
                if reached.current(data) && target.current(data) {
                    if let State::Readback {
                        read: Ok(asks::Record::Open(row)),
                        ..
                    } = &state
                        && ask_reopen::confirmed_open(row, target.revision)
                    {
                        let computer = target.place.computer();
                        if data.asks.found_open(computer, (**row).clone()) {
                            data.ask_calls.reopened(&target.id);
                        }
                    }
                    data.closed_changes.push(Reply { target, state });
                } else {
                    data.closed_changes.push(Reply {
                        target,
                        state: State::Refused(Refused::Unconfirmed),
                    });
                }
            });
        });
        true
    }
}
