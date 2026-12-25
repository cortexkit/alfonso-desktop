//! The addresses held while a press's writes are out, one hold per exact
//! address, apart from any dialog: the runtime keeps them, so a write never
//! moves with a dialog to another window, and closing the dialog doesn't
//! end what the press started.
//!
//! A hold starts before the first write. For a new key that is the key's
//! create; a create the vault answers with a good [`Receipt`] for an
//! opening that still shows the same request hands over to the add. A
//! create that stops ([`Stop`]) and an opening that changed or closed
//! before the add end the hold at once: no add went or will go, so nothing
//! is read to settle it.
//!
//! A definite answer to the add ends the hold too. An add that is lost,
//! unreadable or contradicting is uncertain: when its request has ended,
//! one overview read follows, even with no window showing the Catalog. The
//! first answer to a read sent after that settles the add and ends the
//! hold, saying only whether a server added at the address is in the list,
//! never that this press put it there. A failed read leaves the add
//! unknown and the hold kept; only the person's Check again reads again.

use subc_client_rs::CallError;

use super::receipt::{self, Receipt, Stop};
use super::{Approval, Plan, Way};
use crate::panes::connections::tools::shared::Stamp;
use crate::wire::Request;
use crate::wire::connections::Overview;
use crate::wire::connections::add_mcp::{self, Outcome, Refusal};
use crate::wire::connectors::Connector;
use crate::wire::login::create::{self, KeyRequest, KeyText};

/// One press's writes, numbered in the order presses were made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AttemptId(u64);

/// What the runtime does next, in order.
#[derive(Debug)]
pub enum Step {
    /// Send the key's create for the attempt.
    Create {
        attempt: AttemptId,
        request: KeyRequest,
    },
    /// Send the add for the attempt, waiting as long as
    /// [`add_mcp::options`] says.
    Add {
        attempt: AttemptId,
        request: Request,
    },
    /// Read the overview once, and hand the read's stamp back.
    ReadOverview(Why),
    /// Every loaded or in-flight list of what an Alfonso may use is out of
    /// date: the server may have been added, for picked Alfonsos and the
    /// others alike. Visible lists are read again.
    StaleAccess,
    /// Tell the opening that pressed.
    Report(Report),
    /// The uncertain add at `url` is settled: a server added at the address
    /// is in the list, or isn't. The hold is over.
    Settled { url: String, in_list: bool },
}

/// Why the overview is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// To settle the uncertain add at this address: the read's stamp goes
    /// to [`Reservations::settle_sent`].
    Settle { url: String },
    /// After a success: the read's stamp goes to the opening that pressed,
    /// which follows the added server's row.
    Added { opening: u64, attempt: AttemptId },
}

/// What one attempt came to, for the opening that pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub opening: u64,
    pub attempt: AttemptId,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// No add went: the create stopped, or the opening changed or closed
    /// before the add.
    Stopped(Stop),
    /// Added, as the server `connection_id`.
    Added { connection_id: String },
    /// Service Connections added nothing. `receipt` names the key an
    /// earlier create in this press kept, if it did.
    Refused {
        refusal: Refusal,
        receipt: Option<Receipt>,
    },
    /// The add never left this computer: nothing was added. `words` say
    /// why.
    NotSent { words: String },
    /// No telling whether the server was added; the overview is read once
    /// to settle it.
    Uncertain,
}

/// How an address's hold shows in any opening reviewing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// A press's writes are out, or the read settling its add: Add waits.
    Waiting,
    /// The add's outcome is unknown: the read settling it failed. Check
    /// again reads the overview once more, never anything else; `checking`
    /// while that read is out.
    Unknown { checking: bool },
}

/// Why a press started nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The address is held by another press.
    Busy,
    /// This app wouldn't send the add, or a new key came without one.
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Out {
    None,
    /// Asked for and not yet sent.
    Asked,
    Sent(Stamp),
}

#[derive(Debug)]
enum Stage {
    Creating,
    Adding { receipt: Option<Receipt> },
    Settling(Settle),
}

/// An uncertain add's settling.
#[derive(Debug)]
struct Settle {
    /// The first read sent to settle it since the add ended or the link
    /// last changed: only answers to it, or to a read sent later, count.
    /// None while no such read was sent, when no answer counts.
    after: Option<Stamp>,
    /// The latest read whose answer was judged: an answer to that read or
    /// an older one is passed over.
    judged: Option<Stamp>,
    /// The read sent to settle it that is still current.
    out: Out,
    /// A read failed, or was lost with the link: the add is unknown.
    failed: bool,
}

#[derive(Debug)]
struct Hold {
    attempt: AttemptId,
    opening: u64,
    plan: Plan,
    stage: Stage,
}

/// Every address held, at most one hold each.
#[derive(Debug, Default)]
pub struct Reservations {
    holds: Vec<Hold>,
    attempts: u64,
}

impl Reservations {
    /// How the hold on `url` shows, if it is held.
    pub fn held(&self, url: &str) -> Option<Held> {
        let hold = self.holds.iter().find(|hold| hold.plan.url == url)?;
        Some(match &hold.stage {
            Stage::Settling(Settle {
                failed: true, out, ..
            }) => Held::Unknown {
                checking: *out != Out::None,
            },
            _ => Held::Waiting,
        })
    }

    /// The press `approval` was let through: holds its address and sends
    /// its first write, the key's create for a new key (`key`, which is
    /// dropped for any other way) or else the add. The attempt's number
    /// comes back with the step.
    pub fn start(
        &mut self,
        approval: &Approval,
        key: Option<KeyText>,
    ) -> Result<(AttemptId, Step), Refused> {
        let plan = &approval.plan;
        if self.held(&plan.url).is_some() {
            return Err(Refused::Busy);
        }
        let credential_id = add_mcp::credential_id(&plan.url);
        // The add is built before anything goes, so an add this app would
        // refuse never leaves a key behind.
        let add = plan
            .add_request(credential_id.as_deref())
            .map_err(|_| Refused::Invalid)?;
        self.attempts += 1;
        let attempt = AttemptId(self.attempts);
        let (stage, step) = match (&plan.way, key) {
            (Way::NewKey { .. }, Some(key)) if !key.is_blank() => {
                let name = add_mcp::key_name(&plan.url).ok_or(Refused::Invalid)?;
                let request = create::apikey_request(&name, key, None);
                (Stage::Creating, Step::Create { attempt, request })
            }
            (Way::NewKey { .. }, _) => return Err(Refused::Invalid),
            (_, _) => (
                Stage::Adding { receipt: None },
                Step::Add {
                    attempt,
                    request: add,
                },
            ),
        };
        self.holds.push(Hold {
            attempt,
            opening: approval.opening,
            plan: plan.clone(),
            stage,
        });
        Ok((attempt, step))
    }

    fn take(&mut self, attempt: AttemptId) -> Option<Hold> {
        let at = self.holds.iter().position(|hold| hold.attempt == attempt)?;
        Some(self.holds.swap_remove(at))
    }

    fn hold_mut(&mut self, attempt: AttemptId) -> Option<&mut Hold> {
        self.holds.iter_mut().find(|hold| hold.attempt == attempt)
    }

    fn report(hold: &Hold, what: What) -> Step {
        Step::Report(Report {
            opening: hold.opening,
            attempt: hold.attempt,
            what,
        })
    }

    /// The attempt's first write couldn't be sent: there was no link. No
    /// write went, so the hold ends.
    pub fn not_dispatched(&mut self, attempt: AttemptId, words: String) -> Vec<Step> {
        match self.holds.iter().find(|hold| hold.attempt == attempt) {
            Some(Hold {
                stage: Stage::Creating | Stage::Adding { .. },
                ..
            }) => {}
            _ => return Vec::new(),
        }
        let hold = self.take(attempt).expect("the hold just found");
        let what = match hold.stage {
            Stage::Creating => What::Stopped(Stop::NotSent),
            _ => What::NotSent { words },
        };
        vec![Self::report(&hold, what)]
    }

    /// The key's create for `attempt` answered with `reply`. `held` is the
    /// vault's list the app holds now. `current` says the opening that
    /// pressed still shows exactly the request it approved, in the same
    /// window and link, with every pick as it was. Only then does the add
    /// go, naming the key the create kept.
    pub fn created(
        &mut self,
        attempt: AttemptId,
        reply: Result<&[u8], &CallError>,
        held: Option<&[Connector]>,
        current: bool,
    ) -> Vec<Step> {
        let Some(hold) = self
            .hold_mut(attempt)
            .filter(|hold| matches!(hold.stage, Stage::Creating))
        else {
            return Vec::new();
        };
        let credential_id = add_mcp::credential_id(&hold.plan.url).unwrap_or_default();
        let checked = receipt::check(reply, &credential_id, held).and_then(|receipt| {
            if current {
                Ok(receipt)
            } else {
                Err(Stop::Changed)
            }
        });
        let add = checked.and_then(|receipt| {
            hold.plan
                .add_request(Some(receipt.credential_id()))
                .map(|request| (receipt, request))
                .map_err(|_| Stop::Changed)
        });
        match add {
            Ok((receipt, request)) => {
                hold.stage = Stage::Adding {
                    receipt: Some(receipt),
                };
                vec![Step::Add { attempt, request }]
            }
            Err(stop) => {
                let hold = self.take(attempt).expect("the hold just found");
                vec![Self::report(&hold, What::Stopped(stop))]
            }
        }
    }

    /// The add for `attempt` ended with `reply`.
    pub fn added(&mut self, attempt: AttemptId, reply: Result<Vec<u8>, CallError>) -> Vec<Step> {
        let Some(hold) = self
            .hold_mut(attempt)
            .filter(|hold| matches!(hold.stage, Stage::Adding { .. }))
        else {
            return Vec::new();
        };
        let Stage::Adding { receipt } = &hold.stage else {
            unreachable!("filtered to an add");
        };
        let credential = receipt.as_ref().map(Receipt::credential_id);
        let outcome = match hold.plan.auth(credential) {
            Ok(auth) => add_mcp::reply(auth, reply),
            Err(_) => Outcome::Uncertain,
        };
        if outcome == Outcome::Uncertain {
            hold.stage = Stage::Settling(Settle {
                after: None,
                judged: None,
                out: Out::Asked,
                failed: false,
            });
            let url = hold.plan.url.clone();
            return vec![
                Self::report(hold, What::Uncertain),
                Step::ReadOverview(Why::Settle { url }),
            ];
        }
        let mut hold = self.take(attempt).expect("the hold just found");
        let receipt = match &mut hold.stage {
            Stage::Adding { receipt } => receipt.take(),
            _ => None,
        };
        match outcome {
            Outcome::Added(added) => vec![
                Self::report(
                    &hold,
                    What::Added {
                        connection_id: added.connection_id,
                    },
                ),
                Step::ReadOverview(Why::Added {
                    opening: hold.opening,
                    attempt,
                }),
                Step::StaleAccess,
            ],
            Outcome::Refused(refusal) => {
                vec![Self::report(&hold, What::Refused { refusal, receipt })]
            }
            Outcome::NotSent { words } => vec![Self::report(&hold, What::NotSent { words })],
            Outcome::Uncertain => unreachable!("handled above"),
        }
    }

    fn settling(&mut self, url: &str) -> Option<&mut Settle> {
        self.holds
            .iter_mut()
            .find(|hold| hold.plan.url == url)
            .and_then(|hold| match &mut hold.stage {
                Stage::Settling(settle) => Some(settle),
                _ => None,
            })
    }

    /// The overview read settling the add at `url` was sent, as `sent`.
    pub fn settle_sent(&mut self, url: &str, sent: Stamp) {
        if let Some(settle) = self.settling(url) {
            settle.after.get_or_insert(sent);
            settle.out = Out::Sent(sent);
        }
    }

    /// The overview read settling the add at `url` couldn't be sent. The
    /// add stays unknown.
    pub fn settle_unsent(&mut self, url: &str) {
        if let Some(settle) = self.settling(url) {
            settle.out = Out::None;
            settle.failed = true;
        }
    }

    /// Check again on an unknown add at `url`: one more overview read,
    /// while no read sent to settle it is current still. Nothing else is
    /// ever sent for it.
    pub fn check_again(&mut self, url: &str) -> Vec<Step> {
        if let Some(settle) = self.settling(url)
            && settle.failed
            && settle.out == Out::None
        {
            settle.out = Out::Asked;
            return vec![Step::ReadOverview(Why::Settle { url: url.into() })];
        }
        Vec::new()
    }

    /// An overview read stamped `sent` answered, or failed (`None`). It
    /// settles each uncertain add it counts for: the hold ends and the
    /// address is said to be in the list or not. A failure leaves those
    /// adds unknown. It counts only when it was sent at or after the first
    /// read sent to settle the add, and after every read already judged for
    /// it: an older answer arriving late, whatever it says, is passed over.
    pub fn overview_answered(&mut self, sent: Stamp, overview: Option<&Overview>) -> Vec<Step> {
        let mut steps = Vec::new();
        let mut settled = Vec::new();
        for hold in &mut self.holds {
            let Stage::Settling(settle) = &mut hold.stage else {
                continue;
            };
            let counted = settle.after.is_some_and(|after| sent >= after)
                && settle.judged.is_none_or(|judged| sent > judged);
            if !counted {
                continue;
            }
            settle.judged = Some(sent);
            match overview {
                Some(overview) => {
                    settled.push((hold.attempt, add_mcp::in_list(overview, &hold.plan.url)))
                }
                None => {
                    settle.failed = true;
                    // A read sent no later than this one can't settle the
                    // add any more, so it no longer holds Check again back.
                    if matches!(settle.out, Out::Sent(out) if out <= sent) {
                        settle.out = Out::None;
                    }
                }
            }
        }
        for (attempt, in_list) in settled {
            let hold = self.take(attempt).expect("the hold just found");
            steps.push(Step::Settled {
                url: hold.plan.url,
                in_list,
            });
            if in_list {
                steps.push(Step::StaleAccess);
            }
        }
        steps
    }
    /// The daemon link changed or went. A read sent on the old link to
    /// settle an add can no longer answer for it: its answer, if one still
    /// comes, is passed over, and so is every answer to a read sent before
    /// the change. An add being settled is unknown from here, and only the
    /// person's Check again reads again, on the new link; nothing is sent
    /// by itself. A create or an add still out is left to its own
    /// completion, which the runtime hands over however its call ends.
    pub fn link_changed(&mut self) {
        for hold in &mut self.holds {
            if let Stage::Settling(settle) = &mut hold.stage {
                // The next read sent to settle it sets where counting
                // starts again; it is sent after every read before now.
                settle.after = None;
                settle.out = Out::None;
                settle.failed = true;
            }
        }
    }
}
