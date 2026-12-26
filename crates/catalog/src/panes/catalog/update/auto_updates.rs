//! What the app may say about the automatic updates switch, and when a person
//! may act on it. The switch is one value shared by every computer of a
//! fleet; this computer's service reports its copy with every inventory read.
//! The service orders changes by log position, so a higher position is newer
//! whatever the times say or the order the copies arrive in. A position
//! means something only in the registry that issued it: each fleet, and a
//! computer with no fleet, has its own log.
//!
//! The state keeps, for each fleet, the highest position it has seen (the
//! mark) for the life of the app process. It never lowers one and never saves
//! it, so a copy from before a reconnect, or a late reply, can never make an
//! older value look current. When a service's own log starts again lower,
//! that fleet's setting stays unavailable until the app restarts: unavailable
//! is the safe answer.
//!
//! A value is shown, and a change may be based on it, only while it is
//! published: read on the current connection, equal to its fleet's mark, and
//! not withdrawn since. Every withdrawal moves an availability serial on, and
//! the serial is part of the token a change is based on, so a token drawn
//! before a withdrawal never matches again. A read from another fleet than
//! the one shown withdraws it, so a token read for one fleet never acts on
//! another.
//!
//! A person's change of the switch goes through `prepare`, `consume` and
//! `outcome` (in change.rs): one change at a time for the whole app, based on
//! a token, and checked by a read before the next may start.
//!
//! This holds data only. Whether the inventory or a change's reply was read
//! at all, and what the person sees, is decided elsewhere.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::panes::catalog::review::ServiceContinuity;
use crate::wire::projects::automatic::Setting;

mod change;
pub use change::{AttemptId, Command, Prepared, ReadDemand, Refusal};

/// The facts about this computer's connection that decide whether a value
/// read over it still stands. Sampled fresh at every use, never kept. A
/// connection that has none of these (no live link, or the recorded replies
/// a screenshot is drawn from) leaves the setting unavailable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteFacts {
    /// Moves on with every change of link, even one that reuses an epoch.
    pub connection: u64,
    /// The transport's epoch, which a reconnect moves on.
    pub epoch: u64,
    /// The service's incarnation and the watch that has followed it without
    /// a break. None while the watch is down or a break is not yet handled.
    pub service: Option<ServiceContinuity>,
    /// The watch has reported a change or a resync the app has not yet
    /// handled.
    pub notice_pending: bool,
    pub notices: NoticeSerial,
}

/// Changes whenever the app handles a watch notice or resync, so a fact
/// sampled before one can be told apart from a fact sampled after it, even
/// once nothing is pending any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoticeSerial {
    /// Moves on each time the watch is started again.
    pub visit: u64,
    /// The last notice handled within that watch.
    pub seen: u64,
}

/// What a change of the switch is based on: the value shown, with the fleet
/// it belongs to, on the connection it was read over, at one availability
/// serial. Equal tokens mean nothing has been withdrawn in between.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    setting: Setting,
    connection: u64,
    epoch: u64,
    serial: u64,
}

impl Token {
    /// The value the token stands for, with its fleet.
    pub fn setting(&self) -> &Setting {
        &self.setting
    }

    /// The availability serial the token was drawn at. Any change of what
    /// may be shown moves the serial on before something else is shown, so
    /// no two different tokens share one: it can name the token, for
    /// example in the key of the control drawn for it.
    pub fn serial(&self) -> u64 {
        self.serial
    }
}

/// Orders the inventory reads that can carry the switch, by when they were
/// sent rather than when they answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Issue(u64);

/// One state per app, for this computer's connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoUpdates {
    /// Each fleet's mark, keyed by the fleet's id (None for a computer that
    /// belongs to no fleet).
    marks: BTreeMap<Option<String>, Mark>,
    published: Option<Published>,
    /// The setting to go on drawing while no value is published, because the
    /// link is new or a read failed: nothing has said yet that it changed.
    /// It is only for the eye. No token and no change is ever based on it.
    drawn: Option<Setting>,
    /// Moves on with every withdrawal.
    serial: u64,
    issued: u64,
    /// The one change sent and not yet answered, for the whole app.
    sent: Option<change::Attempt>,
    /// A change was answered after this read was sent. Until a read sent
    /// later is accepted, what the app holds may predate the change, so no
    /// new change may be based on it.
    verify_after: Option<Issue>,
    /// A change was answered after this read was sent, and no read sent
    /// later has come back yet, accepted or failed: what the app holds says
    /// nothing yet about what the change did.
    awaiting_after: Option<Issue>,
}

/// The highest position one fleet's registry has reported, with the value
/// it gave for it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mark {
    setting: Setting,
    /// Two different values were reported at this position. Nothing of
    /// this fleet can be shown until a read strictly above it.
    latched: Option<u64>,
}

/// A value an accepted read made available, and the connection it came over.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Published {
    setting: Setting,
    connection: u64,
    epoch: u64,
}

impl Published {
    fn over(&self, route: &RouteFacts) -> bool {
        self.connection == route.connection && self.epoch == route.epoch
    }
}

/// The key of the fleet `setting` belongs to.
fn fleet(setting: &Setting) -> Option<String> {
    setting.fleet().map(str::to_owned)
}

impl AutoUpdates {
    /// Numbers an inventory read as it is sent. Each number is higher than
    /// every one before it.
    pub fn issue(&mut self) -> Issue {
        self.issued += 1;
        Issue(self.issued)
    }

    /// The highest position seen for `fleet` (None for a computer in no
    /// fleet), with its value. It is not necessarily shown: see `token`.
    pub fn mark(&self, fleet: Option<&str>) -> Option<&Setting> {
        self.marks
            .get(&fleet.map(str::to_owned))
            .map(|mark| &mark.setting)
    }

    /// Whether a change has been sent and not yet answered.
    pub fn busy(&self) -> bool {
        self.sent.is_some()
    }

    /// Whether a change was answered and the read sent after the answer has
    /// not come back yet. Until it has, nothing held shows what the change
    /// did.
    pub fn awaiting_read(&self) -> bool {
        self.awaiting_after.is_some()
    }

    /// The value that may be shown and changed over `route`, or None while
    /// the setting is unavailable.
    pub fn token(&self, route: &RouteFacts) -> Option<Token> {
        let published = self.published.as_ref()?;
        let mark = self.marks.get(&fleet(&published.setting))?;
        (mark.latched.is_none() && published.over(route) && mark.setting == published.setting).then(
            || Token {
                setting: published.setting.clone(),
                connection: published.connection,
                epoch: published.epoch,
                serial: self.serial,
            },
        )
    }

    /// The value to draw whether or not it can be changed now: the one
    /// [`Self::token`] stands for, or the last one while it is being read
    /// again. None once a read, a change's answer or the service left it
    /// unknown.
    pub fn drawn(&self) -> Option<&Setting> {
        self.drawn.as_ref()
    }

    /// The availability serial as it stands ([`Token::serial`]).
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// Whether `token` is still the one `token(route)` gives.
    pub fn is_current(&self, token: &Token, route: &RouteFacts) -> bool {
        self.token(route).as_ref() == Some(token)
    }

    /// An inventory read was accepted over `route`. `issue` is the number it
    /// was given when it was sent. `setting` is its copy of the switch, or
    /// None when the reply left it out or gave one that can't be read; either
    /// makes the setting unavailable, never off.
    pub fn accepted(&mut self, issue: Issue, route: &RouteFacts, setting: Option<&Setting>) {
        // Only a read sent after a change's answer can reflect the change. A
        // read sent before it, however late it arrives, still updates the
        // value but never permits the next change.
        if self.verify_after.is_some_and(|after| issue > after) {
            self.verify_after = None;
        }
        self.came_back(issue);
        // A value read over an earlier connection stops counting at the
        // first read over the new one, and a value of one fleet at the first
        // read of another.
        if self.published.as_ref().is_some_and(|published| {
            !published.over(route)
                || setting.is_some_and(|read| read.fleet() != published.setting.fleet())
        }) {
            self.withdraw();
        }
        let Some(setting) = setting else {
            self.withdraw();
            return;
        };
        let key = fleet(setting);
        if let Some(mark) = self.marks.get_mut(&key)
            && let Some(latched) = mark.latched
        {
            // Repeating either side of the conflict settles nothing.
            if setting.position() <= latched {
                self.withdraw();
                return;
            }
            mark.latched = None;
        }
        match self.compare(setting) {
            Ordering::Greater => {
                self.withdraw();
                self.marks.insert(
                    key,
                    Mark {
                        setting: setting.clone(),
                        latched: None,
                    },
                );
                self.publish(setting, route);
            }
            Ordering::Equal if self.mark(setting.fleet()) == Some(setting) => {
                let shown = self
                    .published
                    .as_ref()
                    .is_some_and(|published| &published.setting == setting);
                if !shown {
                    self.withdraw();
                    self.publish(setting, route);
                }
            }
            Ordering::Equal => self.latch(setting),
            // An older copy, perhaps from before a reconnect, can never make
            // its value current again.
            Ordering::Less => self.withdraw(),
        }
    }

    /// No read can confirm the switch any more, as when the service refuses
    /// the watch: withdraw it, and stop waiting for a read after a change's
    /// answer.
    pub fn failed(&mut self) {
        self.withdraw();
        self.awaiting_after = None;
    }

    /// The inventory read numbered `issue` failed, or came back with no live
    /// link to tie its value to. The value shown so far may be out of date,
    /// so nothing may be based on it, but it stays drawn: the failure doesn't
    /// say that it changed. After a change whose answer left it unknown, it
    /// doesn't stay.
    /// It ends the wait for a read after a change's answer, if it was sent
    /// after that answer, but never permits the next change.
    pub fn read_failed(&mut self, issue: Issue) {
        let settled = self.sent.is_none() && self.awaiting_after.is_none();
        let drawn = self.drawn.take().filter(|_| settled);
        self.withdraw();
        self.drawn = drawn;
        self.came_back(issue);
    }

    /// A read numbered `issue` came back. One sent after a change's answer
    /// ends the wait for it.
    fn came_back(&mut self, issue: Issue) {
        if self.awaiting_after.is_some_and(|after| issue > after) {
            self.awaiting_after = None;
        }
    }

    /// A change's reply reported the switch at `setting`: the value it set,
    /// or the value it found when the switch had moved. That proves the
    /// switch of that fleet reached this position, so its mark rises to it
    /// and a value of that fleet read before stops being shown. It never
    /// makes a value available itself; only a read does. Nothing about
    /// another fleet changes.
    pub fn receipt(&mut self, setting: &Setting) {
        match self.compare(setting) {
            Ordering::Greater => {
                self.withdraw_fleet(setting.fleet());
                self.marks
                    .entry(fleet(setting))
                    .and_modify(|mark| mark.setting = setting.clone())
                    .or_insert_with(|| Mark {
                        setting: setting.clone(),
                        latched: None,
                    });
            }
            Ordering::Equal if self.mark(setting.fleet()) != Some(setting) => {
                self.latch(setting);
            }
            // A reply about an older position says nothing new.
            Ordering::Equal | Ordering::Less => {}
        }
    }

    /// Where `setting` stands against its fleet's mark. Any position is
    /// above no mark.
    fn compare(&self, setting: &Setting) -> Ordering {
        self.mark(setting.fleet())
            .map_or(Ordering::Greater, |mark| {
                setting.position().cmp(&mark.position())
            })
    }

    /// Two values were reported at `setting`'s position of its fleet.
    fn latch(&mut self, setting: &Setting) {
        if let Some(mark) = self.marks.get_mut(&fleet(setting)) {
            mark.latched = Some(setting.position());
        }
        self.withdraw_fleet(setting.fleet());
    }

    fn publish(&mut self, setting: &Setting, route: &RouteFacts) {
        self.published = Some(Published {
            setting: setting.clone(),
            connection: route.connection,
            epoch: route.epoch,
        });
        self.drawn = Some(setting.clone());
    }

    /// Withdraws what is shown only when it is a value of `fleet`.
    fn withdraw_fleet(&mut self, fleet: Option<&str>) {
        if self
            .published
            .as_ref()
            .is_some_and(|published| published.setting.fleet() == fleet)
        {
            self.withdraw();
        }
    }

    fn withdraw(&mut self) {
        self.drawn = None;
        if self.published.take().is_some() {
            self.serial += 1;
        }
    }
}

#[cfg(test)]
mod tests;
