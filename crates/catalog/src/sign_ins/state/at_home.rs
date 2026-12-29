//! Changing a login here that another of the person's computers keeps. This
//! computer's vault has only a copy of it; the vault of its own computer, its
//! home, makes the change.
//!
//! A change is never based on the copy, which can be behind, and which its
//! vault marks as another saving (`incarnation`) than the login's own does.
//! When the copy's row opens, the login is read from its home over the pairing
//! with that computer, and the row's buttons act on what that read gave. The
//! same read shows what became of a change whose answer was lost. Nothing is
//! read at intervals: only when the row opens, after a change, and when the
//! link comes back.
//!
//! The window says how each computer can be reached ([`Reach`]) and runs the
//! calls ([`HomeCall`]).

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use super::actions::RowKey;
use super::{Effect, State, WriteId};
use crate::gate::Operation;
use crate::sign_ins::at_home::{Said, words};
use crate::sign_ins::plans::plan_name;
use crate::sign_ins::rows::{RowAction, RowButton, row_buttons};
use crate::sign_ins::uses::{Section, shows_plan};
use crate::wire::conn::PairedError;
use crate::wire::connectors::manage::{self, Answer, Change, HomeRead, Order, Refusal};
use crate::wire::connectors::{ConditionReason, Connector, Plan, State as RowState};

/// How the computer that keeps a login can be reached for a change now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// This app isn't paired with it, or it isn't known to share the changes.
    #[default]
    Unoffered,
    /// It is paired, but not connected.
    Away,
    /// It shares the changes, over the link of this number.
    Offered(u64),
}

/// A paired computer, by the fingerprint of its pairing, and one link to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeLink {
    pub computer: String,
    pub link: u64,
}

/// A call to the vault of the computer that keeps a login. Each goes once,
/// over exactly the link it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeCall {
    /// Its list, for the login `id`, as the read numbered `read`.
    Read {
        id: String,
        read: u64,
    },
    Change {
        write: WriteId,
        order: Order,
    },
}

/// What a row shows of how a login stands, where a copy can be behind.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Facts {
    state: RowState,
    condition: Option<ConditionReason>,
    plan: Option<(String, String)>,
}

impl Facts {
    fn of(row: &Connector) -> Self {
        let plan = row.plan.as_ref();
        Self {
            state: row.status.state,
            condition: row.condition.as_ref().map(|condition| condition.reason),
            plan: plan.map(|plan| (plan.tier.clone(), plan.source.clone())),
        }
    }
}

/// One login that another computer keeps, as this app last learned of it.
#[derive(Default)]
struct Login {
    computer: String,
    /// Its row in the list of its own vault.
    row: Option<Connector>,
    /// That vault doesn't list it any more.
    gone: bool,
    /// The link `row` was read over, while nothing says that it changed since.
    current: Option<u64>,
    /// The number of the read on its way.
    out: Option<u64>,
    /// A read is due as soon as the computer can be asked.
    owed: bool,
    failed: bool,
    /// What the copy here said at the last read. Until this computer's own
    /// list says something else, its row shows what the home said.
    seen: Option<Facts>,
    said: Option<Said>,
    /// A change whose answer was lost: the next read says what became of it.
    lost: Option<Change>,
}

struct Pending {
    id: String,
    to: HomeLink,
    change: Change,
}

#[derive(Default)]
pub(super) struct Homes {
    reach: HashMap<String, Reach>,
    /// The computers whose services turned out not to take changes from this
    /// app, each with the link that showed it.
    refused: HashMap<String, u64>,
    logins: HashMap<String, Login>,
    pending: HashMap<WriteId, Pending>,
    /// The open copy, and the link its login was last asked for over.
    opened: Option<(String, HomeLink)>,
    reads: u64,
}

impl Homes {
    /// The link to `computer`, while changes can go there.
    fn link(&self, computer: &str) -> Option<u64> {
        match self.reach.get(computer) {
            Some(Reach::Offered(link)) if self.refused.get(computer) != Some(link) => Some(*link),
            _ => None,
        }
    }

    fn login(&mut self, id: &str, computer: &str) -> &mut Login {
        let login = self.logins.entry(id.to_owned()).or_default();
        if login.computer != computer {
            *login = Login {
                computer: computer.to_owned(),
                ..Login::default()
            };
        }
        login
    }

    /// The row `id` closed: what was said about a press on it goes. Only that
    /// its login changed stays, while this computer's own list has yet to
    /// say so.
    pub(super) fn row_closed(&mut self, id: &str) {
        let Some(login) = self.logins.get_mut(id) else {
            return;
        };
        let known = login.row.as_ref().map(Facts::of) == login.seen;
        login
            .said
            .take_if(|said| *said != Said::Changed || (known && !login.gone));
    }
}

/// What an open copy offers.
#[derive(Clone, Debug, PartialEq)]
pub enum CopyFace<'a> {
    /// It is only read here, and changed on its own computer. `away`: only
    /// because that computer isn't connected.
    Read {
        away: bool,
    },
    /// It was removed there, and this computer's list has yet to say so.
    Removed,
    Changes(Box<Changes<'a>>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Changes<'a> {
    /// The login whose facts and buttons to show: as its own computer keeps
    /// it, or before the first answer the copy, standing in for it.
    pub login: Cow<'a, Connector>,
    /// What the buttons act on; none while they stand grey.
    pub key: Option<RowKey>,
    /// The change that waits for the person.
    pub waiting: Option<RowAction>,
    /// The computer didn't answer the last read.
    pub failed: bool,
}

/// The fingerprint of the paired computer that keeps the login of `copy`.
fn home(copy: &Connector) -> Option<&str> {
    copy.home_computer.as_deref()?.strip_prefix("fed-computer:")
}

/// The buttons that `login` has on its own computer, but for those that only
/// work there: a sign-in runs in the browser of the computer that keeps it,
/// and a new key is typed there. `copy` is the row they stand on, listed under
/// `section`.
pub fn buttons(
    login: &Connector,
    copy: &Connector,
    section: Section,
    catalog_name: Option<&str>,
) -> Vec<RowButton> {
    let mut buttons = row_buttons(login, true, catalog_name);
    buttons.retain(|button| match button.action {
        RowAction::SignInAgain | RowAction::ReplaceKey => false,
        RowAction::SetPlan => shows_plan(copy, section),
        _ => true,
    });
    buttons
}

fn action_of(change: &Change) -> RowAction {
    match change {
        Change::SignOut => RowAction::SignOut,
        Change::TurnOn => RowAction::TurnBackOn,
        Change::Remove => RowAction::Remove,
        Change::SetPlan(_) => RowAction::SetPlan,
        Change::ClearCondition => RowAction::ClearCondition,
    }
}

/// Whether the login stands as `change` wanted it: `row` is what its own
/// vault lists, none when it lists no such login.
fn holds(change: &Change, row: Option<&Connector>) -> bool {
    let Some(row) = row else {
        return *change == Change::Remove;
    };
    let by_person = row.plan.as_ref().filter(|plan| plan.source == "operator");
    match change {
        Change::Remove => false,
        Change::SignOut => row.status.state == RowState::SignedOut,
        Change::TurnOn => row.status.state != RowState::SignedOut,
        Change::ClearCondition => row.condition.is_none(),
        Change::SetPlan(tier) => by_person.map(|plan| &plan.tier) == tier.as_ref(),
    }
}

/// The operation that one press authorises: its target is the computer and
/// the login, its choice the whole request, so that a press made for one
/// saving of the login, one version or one plan is never spent on another.
pub(super) fn operation(to: &HomeLink, order: &Order) -> Operation {
    let (_, _, body) = order.request();
    Operation {
        kind: order.change.op().name(),
        target: serde_json::json!([to.computer, order.id]).to_string(),
        choice: String::from_utf8(body).expect("a request is JSON"),
    }
}

impl State {
    /// The computers whose links and offers this page needs: those that keep
    /// a login listed here as a copy, while `shown`, and in any case those
    /// that owe an answer.
    pub fn homes(&self, shown: bool) -> BTreeSet<String> {
        let copies = self.rows().filter(|_| shown && !self.unrecognised());
        let copies = copies.into_iter().flatten().filter_map(home);
        let owing = self.homes.pending.values().map(|pending| &pending.to);
        let owing = owing.map(|to| to.computer.as_str());
        let due = self.homes.logins.values();
        let due = due
            .filter(|login| login.out.is_some() || login.lost.is_some())
            .map(|login| login.computer.as_str());
        copies.chain(owing).chain(due).map(str::to_owned).collect()
    }

    /// Takes how each computer of [`Self::homes`] can be reached now, and
    /// gives the reads due: of the copy that opened, over a link that came
    /// back, and after a change. True when a row shows something else.
    pub fn follow_homes(&mut self, reach: HashMap<String, Reach>) -> (bool, Vec<Effect>) {
        let mut changed = self.homes.reach != reach;
        if changed {
            self.homes.reach = reach;
            // A link outlives a restart of the services behind it, and they
            // can be newer ones then.
            let reach = &self.homes.reach;
            self.homes.refused.retain(|computer, link| {
                reach
                    .get(computer)
                    .is_none_or(|reach| *reach == Reach::Offered(*link))
            });
        }
        let opened = self
            .opened_row()
            .filter(|_| !self.unrecognised())
            .and_then(|id| self.row(id))
            .and_then(|row| Some((row.id.clone(), home(row)?.to_owned())));
        let opened = opened.and_then(|(id, computer)| {
            let link = self.homes.link(&computer)?;
            Some((id, HomeLink { computer, link }))
        });
        if self.homes.opened != opened {
            if let Some((id, to)) = &opened {
                self.homes.login(id, &to.computer).owed = true;
            }
            self.homes.opened = opened;
            changed = true;
        }
        let homes = &mut self.homes;
        let mut effects = Vec::new();
        let due: Vec<_> = homes
            .logins
            .iter()
            .filter(|(_, login)| login.owed)
            .filter_map(|(id, login)| {
                let link = homes.link(&login.computer)?;
                Some((id.clone(), link))
            })
            .collect();
        for (id, link) in due {
            homes.reads += 1;
            let read = homes.reads;
            let login = homes.logins.get_mut(&id).expect("the read is this login's");
            login.owed = false;
            login.failed = false;
            login.current = None;
            login.out = Some(read);
            effects.push(Effect::AtHome {
                to: HomeLink {
                    computer: login.computer.clone(),
                    link,
                },
                call: HomeCall::Read { id, read },
            });
            changed = true;
        }
        if changed {
            self.recheck_confirmations();
        }
        (changed, effects)
    }

    /// Asks for the login of the copy `id` once more, after its computer
    /// didn't answer.
    pub fn read_home_again(&mut self, id: &str) {
        if let Some(login) = self.homes.logins.get_mut(id)
            && login.failed
        {
            login.owed = true;
        }
    }

    /// Takes the answer to the read `read` of the login `id` over `to`. An
    /// answer to any other read of it counts for nothing.
    pub fn home_read_reply(
        &mut self,
        to: &HomeLink,
        id: &str,
        read: u64,
        reply: Result<&[u8], &PairedError>,
    ) {
        let copy = self.row(id).map(Facts::of);
        let homes = &mut self.homes;
        let Some(login) = homes
            .logins
            .get_mut(id)
            .filter(|login| login.out == Some(read))
        else {
            return;
        };
        login.out = None;
        let (row, gone) = match manage::home_read(reply, id) {
            HomeRead::Kept(row) => (Some(*row), false),
            HomeRead::Gone => (None, true),
            HomeRead::NotServed => {
                homes.refused.insert(to.computer.clone(), to.link);
                homes.logins.remove(id);
                self.recheck_confirmations();
                return;
            }
            HomeRead::NotPaired => {
                login.said = Some(Said::NotPaired);
                homes.refused.insert(to.computer.clone(), to.link);
                self.recheck_confirmations();
                return;
            }
            HomeRead::Failed => {
                login.failed = true;
                self.recheck_confirmations();
                return;
            }
        };
        if let Some(change) = login.lost.take() {
            login.said = holds(&change, row.as_ref()).then_some(Said::Changed);
        }
        // Somebody else removed what the person wanted removed.
        if gone && matches!(login.said, Some(Said::Look { removing: true })) {
            login.said = Some(Said::Changed);
        }
        login.current = Some(to.link);
        login.seen = copy;
        login.row = row;
        login.gone = gone;
        self.recheck_confirmations();
    }

    /// Takes the answer to a change. The read of this computer's own list is
    /// due when it returns one.
    pub fn home_change_reply(
        &mut self,
        write: WriteId,
        reply: Result<&[u8], &PairedError>,
    ) -> Option<Effect> {
        let Pending { id, to, change } = self.homes.pending.remove(&write)?;
        let answer = manage::answer(&change, reply);
        let copy = self.row(&id).map(Facts::of);
        let name = self.plan_name(&id, &change);
        let login = self.homes.login(&id, &to.computer);
        let mut refused = false;
        let mut own_list = false;
        // The login as it was read stays good after a refusal that says that
        // nothing changed.
        let mut read = true;
        login.said = match answer {
            Answer::Done => {
                login.apply(&change, name);
                login.seen = copy;
                Some(Said::Changed)
            }
            Answer::Unknown => {
                login.lost = Some(change);
                Some(Said::Unknown)
            }
            Answer::NotSent => Some(Said::NotSent),
            Answer::NotShared => {
                refused = true;
                None
            }
            Answer::Refused(Refusal::Changed) => Some(Said::Look {
                removing: change == Change::Remove,
            }),
            Answer::Refused(Refusal::KeptElsewhere) => {
                own_list = true;
                None
            }
            Answer::Refused(Refusal::NotPaired) => {
                refused = true;
                Some(Said::NotPaired)
            }
            Answer::Refused(refusal) => {
                read = false;
                Some(match refusal {
                    Refusal::Check(refusal, message) => Said::Check {
                        refusal,
                        message,
                        removing: change == Change::Remove,
                    },
                    Refusal::Sync { message, .. } => Said::Sync(message),
                    _ => Said::Refused,
                })
            }
        };
        if refused {
            login.current = None;
            self.homes.refused.insert(to.computer, to.link);
        } else if read {
            login.current = None;
            login.owed = true;
        }
        self.recheck_confirmations();
        own_list.then(|| self.reread_list())
    }

    /// What the plan that `change` sets is called, until the list of the
    /// login's own vault names it.
    fn plan_name(&self, id: &str, change: &Change) -> Option<String> {
        let Change::SetPlan(Some(tier)) = change else {
            return None;
        };
        let provider = self.row(id)?.fusiform_provider_id.as_deref()?;
        let plans = self.price_read(provider).last_good?;
        let plan = plans
            .iter()
            .find(|plan| plan.provider_id == provider && plan.tier == *tier)?;
        Some(plan_name(plan).into_owned())
    }

    /// This computer's own list was read again. A copy that says something
    /// new, or the same as its login's own computer, speaks for itself again.
    pub(super) fn follow_copies(&mut self) {
        let rows: HashMap<&str, (&str, Facts)> = self
            .rows()
            .unwrap_or_default()
            .iter()
            .filter_map(|row| Some((row.id.as_str(), (home(row)?, Facts::of(row)))))
            .collect();
        let mut ended = Vec::new();
        for (id, login) in &self.homes.logins {
            let agrees = |copy: &Facts| {
                login.seen.as_ref() != Some(copy)
                    || login
                        .row
                        .as_ref()
                        .is_some_and(|row| Facts::of(row) == *copy)
            };
            match rows.get(id.as_str()) {
                Some((computer, _)) if *computer != login.computer => {
                    ended.push((id.clone(), true))
                }
                Some((_, copy)) if login.seen.is_some() && agrees(copy) => {
                    ended.push((id.clone(), false));
                }
                Some(_) => {}
                None => ended.push((id.clone(), true)),
            }
        }
        for (id, gone) in ended {
            if gone {
                self.homes.logins.remove(&id);
            } else if let Some(login) = self.homes.logins.get_mut(&id) {
                login.seen = None;
                login.said.take_if(|said| *said == Said::Changed);
            }
        }
    }

    /// The login that `id`, a copy here, is of, as a press may act on it now:
    /// read over the link there is, with nothing on its way.
    fn home_row(&self, id: &str) -> Option<(HomeLink, &Connector)> {
        let homes = &self.homes;
        let computer = home(self.row(id).filter(|_| !self.unrecognised())?)?;
        let login = homes
            .logins
            .get(id)
            .filter(|login| login.computer == computer)?;
        let link = homes.link(computer)?;
        // One change at a time goes to a computer: it asks the person about
        // each, and two questions at once couldn't be told apart.
        let busy = homes
            .pending
            .values()
            .any(|pending| pending.to.computer == computer);
        let ready = login.current == Some(link) && login.out.is_none() && !login.owed && !busy;
        let to = HomeLink {
            computer: computer.to_owned(),
            link,
        };
        Some((to, login.row.as_ref().filter(|_| ready)?))
    }

    /// What a control on the copy `id` acts on: the login on its own
    /// computer. None while nothing can be changed there.
    pub fn home_key(&self, id: &str) -> Option<RowKey> {
        let (to, row) = self.home_row(id)?;
        Some(RowKey::at_home(self.generation, row, to))
    }

    /// The row that `key` names, a login on another computer, if it is still
    /// as it was then.
    pub(super) fn matching_home_row(&self, key: &RowKey) -> Option<&Connector> {
        (self.home_key(key.id()).as_ref() == Some(key)).then_some(())?;
        self.home_row(key.id()).map(|(_, row)| row)
    }

    /// Counts the change as sent, and gives the call that sends it.
    pub(super) fn send_home(&mut self, to: HomeLink, order: Order) -> Effect {
        let write = self.next_id();
        if let Some(login) = self.homes.logins.get_mut(&order.id) {
            login.said = None;
        }
        self.homes.pending.insert(
            write,
            Pending {
                id: order.id.clone(),
                to: to.clone(),
                change: order.change.clone(),
            },
        );
        Effect::AtHome {
            to,
            call: HomeCall::Change { write, order },
        }
    }

    /// What the open copy `copy` offers.
    pub fn copy_face<'a>(&'a self, copy: &'a Connector) -> CopyFace<'a> {
        let away = CopyFace::Read { away: true };
        let read = CopyFace::Read { away: false };
        let Some(computer) = home(copy).filter(|_| !self.unrecognised()) else {
            return read;
        };
        let homes = &self.homes;
        let login = homes
            .logins
            .get(&copy.id)
            .filter(|login| login.computer == computer);
        if let Some(login) = login
            && login.gone
        {
            return match login.said {
                Some(Said::Changed) => CopyFace::Removed,
                _ => read,
            };
        }
        if homes.reach.get(computer) == Some(&Reach::Away) {
            return away;
        }
        if homes.link(computer).is_none() {
            return read;
        }
        let row = login.and_then(|login| login.row.as_ref());
        let waiting = homes
            .pending
            .values()
            .find(|pending| pending.id == copy.id)
            .map(|pending| action_of(&pending.change));
        CopyFace::Changes(Box::new(Changes {
            login: row.map_or_else(
                || {
                    Cow::Owned(Connector {
                        home_computer: None,
                        ..copy.clone()
                    })
                },
                Cow::Borrowed,
            ),
            key: self.home_key(&copy.id),
            waiting,
            failed: login.is_some_and(|login| login.failed && !login.owed),
        }))
    }

    /// The row `row` as the list shows it: a copy whose login its own computer
    /// said more about than this computer's list knows shows that.
    pub fn shown<'a>(&self, row: &'a Connector) -> Cow<'a, Connector> {
        let login = home(row).and_then(|computer| {
            let login = self.homes.logins.get(&row.id)?;
            (login.computer == computer && login.seen.as_ref() == Some(&Facts::of(row)))
                .then_some(login)
        });
        match login.and_then(|login| login.row.as_ref()) {
            Some(login) if Facts::of(login) != Facts::of(row) => Cow::Owned(Connector {
                status: login.status.clone(),
                condition: login.condition.clone(),
                plan: login.plan.clone(),
                ..row.clone()
            }),
            _ => Cow::Borrowed(row),
        }
    }

    /// The line under the copy `id`: what became of the last press on it.
    /// While a change waits for the person its open row says so in the place
    /// of the button; a closed one (`closed`) says it here. `computer` is what
    /// the computer that keeps the login is called.
    pub fn home_notice(&self, id: &str, closed: bool, computer: Option<&str>) -> Option<String> {
        let homes = &self.homes;
        if closed && homes.pending.values().any(|pending| pending.id == id) {
            return Some(crate::panes::computer_check::WAITING.into());
        }
        let login = homes.logins.get(id)?;
        let said = login.said.as_ref()?;
        // The new state is visible in the open row. Only a removal leaves
        // no row on the other computer to show in place of our stale copy.
        if !closed && *said == Said::Changed && !login.gone && login.row.is_some() {
            return None;
        }
        Some(words::said(said, computer))
    }
}

impl Login {
    /// What the vault's yes to `change` says of the login, before the list is
    /// read again.
    fn apply(&mut self, change: &Change, plan: Option<String>) {
        if *change == Change::Remove {
            self.row = None;
            self.gone = true;
            return;
        }
        let Some(row) = &mut self.row else {
            return;
        };
        match change {
            Change::SignOut => row.status.state = RowState::SignedOut,
            Change::TurnOn => row.status.state = RowState::Ok,
            Change::ClearCondition => row.condition = None,
            Change::SetPlan(Some(tier)) => {
                row.plan = Some(Plan {
                    tier: tier.clone(),
                    name: plan,
                    source: "operator".into(),
                });
            }
            // Which plan the vault finds, only its list says.
            Change::SetPlan(None) | Change::Remove => {}
        }
    }
}
