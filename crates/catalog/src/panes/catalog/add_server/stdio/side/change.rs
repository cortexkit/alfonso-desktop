//! Accepting a local server whose entry in the settings changed since the
//! person installed it.
//!
//! Until the person accepts the entry as it is now, no Fonso can use the
//! server. The page shows the program that was accepted and the one there is
//! now, and says which other parts changed, never a value of one. One press
//! authorises one `connections.accept_mcp_change` of exactly the entry shown,
//! by its digest, so an entry that changed since is refused. Service
//! Connections has the person verify that it's them.
//!
//! A lost answer is read back from the overview, whose row no longer carries
//! a `change` once the entry is accepted. Nothing is sent again.
//!
//! Accepting ends every rule that always allows a tool of the server, because
//! the person gave it for the earlier program. The card says so where there is
//! one, which one read of the connection's rules tells.
//!
//! After an acceptance the page waits for the server's tools: until a tool
//! list that was read after it says that it was read, or couldn't be. A row
//! that has a `change` again ends the wait, too, and gets its card.

use std::ops::Range;

use super::super::super::field;
use super::super::entry::shown;
use super::removal::because;
use super::*;
use crate::panes::connections::tools::shared::Stamp;
use crate::wire::Op;
use crate::wire::connection_rules::{Listed, RuleEffect};
use crate::wire::connections::Overview;
use crate::wire::connections::add_mcp::digest_ok;
use crate::wire::connections::local_server::{Answer as Written, Change, Refusal};
use crate::wire::connections::tools::Listing;

/// How such a server stands, in the place of "Running".
pub const WAITS: &str = "Waits for your review";
pub const TITLE: &str = "Its program changed";
pub const LINE: &str = "Fonsos can\u{2019}t use this server until you accept the change.";
/// The labels of the two command lines.
pub const ACCEPTED: &str = "Accepted";
pub const NOW: &str = "Now";
/// The parts that changed beside the command line, and the same where the
/// command line is as it was.
pub const VARIABLES_TOO: &str = "Its variables changed, too.";
pub const FOLDER_TOO: &str = "The folder it runs in changed, too.";
pub const VARIABLES: &str = "Its variables changed.";
pub const FOLDER: &str = "The folder it runs in changed.";
/// When only something changed that this app has no words for.
pub const SETTINGS: &str = "Its settings changed.";
pub const ACCEPT: &str = "Accept the change\u{2026}";
/// Under the card's buttons, when a rule always allows a tool of the server.
pub const RULES_END: &str =
    "\u{201c}Always allow\u{201d} for its tools ends when you accept. Fonsos ask you again.";
/// Once accepted, until its tools were read, or couldn't be.
pub const READING_TOOLS: &str = "Accepted. Reading its tools\u{2026}";
/// When the entry changed between the page and the press.
pub const CHANGED_AGAIN: &str = "The program changed again. Look at it once more.";
/// An acceptance that ended with everything as it was.
pub const NOTHING_ACCEPTED: &str = "Nothing was accepted.";
/// The entry was the accepted one already, so nobody was asked.
pub const UNCHANGED: &str = "Nothing changed. This is the program you accepted before.";
/// While a lost answer is read back.
pub const ASKING: &str = "Checking whether the change was accepted\u{2026}";
pub const NOT_ACCEPTED: &str = "No answer came. The change isn\u{2019}t accepted.";
pub const CANT_TELL: &str = "Couldn\u{2019}t tell whether the change was accepted.";

/// One command line of the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub label: &'static str,
    pub line: String,
    /// The parts of the line that the other one doesn't have.
    pub marks: Vec<Range<usize>>,
}

/// The card over a server whose entry waits to be accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub programs: Vec<Program>,
    /// What else changed.
    pub also: Vec<&'static str>,
    /// How far a press is, or what the last one came to.
    pub said: Option<String>,
    pub accept: Button,
    /// Whether accepting ends a rule that always allows one of its tools
    /// ([`RULES_END`]).
    pub rules_end: bool,
}

/// What one press on Accept the change… approves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    connection: String,
    digest: String,
    /// What the input gate is asked for.
    pub operation: Operation,
}

/// How far the press on one server is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// The request is out.
    Out,
    /// Accepted. Only an overview read at the stamp or later says what became
    /// of the server, and once one did (`seen`), its tools are waited for.
    Accepted { from: Option<Stamp>, seen: bool },
    /// It was the accepted one already. An overview read at the stamp or
    /// later says when another change waits.
    Unchanged(Option<Stamp>),
    /// The answer was lost.
    Settling(Option<Stamp>),
    /// Nothing was accepted, in these words.
    Said(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Accepting {
    press: u64,
    digest: String,
    step: Step,
}

/// What one read of a connection's rules says, for the entry that the card
/// shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rules {
    number: u64,
    digest: String,
    /// Whether one always allows a tool. False until it answered.
    allows: bool,
}

/// The two command lines, each with the parts the other doesn't have. `was`
/// is none when nothing is known of it, and then nothing is compared.
fn programs(was: Option<(&str, &[String])>, now: (&str, &[String])) -> Vec<Program> {
    let line = |label, (command, args): (&str, &[String]), changed: &[bool]| {
        let mut line = String::new();
        let mut marks = Vec::new();
        for (at, part) in std::iter::once(command)
            .chain(args.iter().map(String::as_str))
            .enumerate()
        {
            if at > 0 {
                line.push(' ');
            }
            let start = line.len();
            line.push_str(&shown(part));
            if changed.get(at) == Some(&true) {
                marks.push(start..line.len());
            }
        }
        Program { label, line, marks }
    };
    let Some(was) = was else {
        return vec![line(NOW, now, &[])];
    };
    let (old, new) = changed(was.1, now.1);
    let command = was.0 != now.0;
    let with = |args: Vec<bool>| std::iter::once(command).chain(args).collect::<Vec<_>>();
    vec![line(ACCEPTED, was, &with(old)), line(NOW, now, &with(new))]
}

/// The most pairs of arguments that are compared one by one.
const COMPARED: usize = 40_000;

/// Which of the arguments `old` and `new` have no counterpart in the other
/// list, in order: those outside a longest common run through both. Lists
/// too long to compare are marked whole between their common ends.
fn changed(old: &[String], new: &[String]) -> (Vec<bool>, Vec<bool>) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    let mut marks = (vec![false; old.len()], vec![false; new.len()]);
    marks.0[start..old.len() - end].fill(true);
    marks.1[start..new.len() - end].fill(true);
    if a.len().saturating_mul(b.len()) > COMPARED {
        return marks;
    }
    // `common[i][j]`: how many arguments `a[i..]` and `b[j..]` share in order.
    let mut common = vec![vec![0_usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i][j] = if a[i] == b[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            marks.0[start + i] = false;
            marks.1[start + j] = false;
            (i, j) = (i + 1, j + 1);
        } else if common[i + 1][j] >= common[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    marks
}

/// What the card shows of `change` for a server that runs `now`, none when
/// the overview doesn't name its program.
fn contents(change: &Change, now: Option<(&str, &[String])>) -> (Vec<Program>, Vec<&'static str>) {
    let was = change
        .reviewed
        .as_ref()
        .map(|reviewed| (reviewed.command.as_str(), reviewed.args.as_slice()));
    let Some(words) = &change.differs else {
        // Nothing is said of the rest here, since nobody told.
        let was = was
            .zip(now)
            .filter(|(was, now)| was != now)
            .map(|(was, _)| was);
        return (
            now.map_or_else(Vec::new, |now| programs(was, now)),
            Vec::new(),
        );
    };
    let line = change.differs_in("command") || change.differs_in("args");
    let rows = match now {
        Some(now) if line => programs(was, now),
        _ => Vec::new(),
    };
    let mut also = Vec::new();
    for (word, too, alone) in [
        ("env", VARIABLES_TOO, VARIABLES),
        ("cwd", FOLDER_TOO, FOLDER),
    ] {
        if change.differs_in(word) {
            also.push(if line { too } else { alone });
        }
    }
    if !line && also.is_empty() {
        if words.is_empty() {
            return (now.map_or_else(Vec::new, |now| programs(None, now)), also);
        }
        also.push(SETTINGS);
    }
    (rows, also)
}

fn now(row: &Connection) -> Option<(&str, &[String])> {
    Some((row.command.as_deref()?, row.args.as_slice()))
}

impl Sides {
    /// The card over the server of `row`, or none when nothing of it waits to
    /// be accepted.
    pub(super) fn card(&self, row: &Connection) -> Option<Card> {
        let change = row.change.as_ref()?;
        let (programs, also) = contents(change, now(row));
        let said =
            self.accepts
                .get(&row.connection_id)
                .and_then(|accepting| match &accepting.step {
                    Step::Out => Some(crate::panes::computer_check::WAITING.to_owned()),
                    Step::Settling(_) => Some(ASKING.to_owned()),
                    Step::Said(words) => Some(words.clone()),
                    Step::Accepted { .. } | Step::Unchanged(_) => None,
                });
        Some(Card {
            programs,
            also,
            said,
            accept: Button {
                label: ACCEPT,
                enabled: self.acceptance(row).is_some(),
            },
            rules_end: self
                .rules
                .get(&row.connection_id)
                .is_some_and(|rules| rules.allows),
        })
    }

    /// Whether the change of `row` is accepted, and its tools are waited for.
    pub(super) fn accepted(&self, row: &Connection) -> bool {
        self.pressed_as(row, |step| matches!(step, Step::Accepted { .. }))
    }

    /// Whether the last press found the program accepted already.
    pub(super) fn unchanged(&self, row: &Connection) -> bool {
        self.pressed_as(row, |step| matches!(step, Step::Unchanged(_)))
    }

    fn pressed_as(&self, row: &Connection, is: impl Fn(&Step) -> bool) -> bool {
        self.accepts
            .get(&row.connection_id)
            .is_some_and(|accepting| is(&accepting.step))
    }

    /// The read of the rules of the server of `row`, once for each entry that
    /// waits to be accepted. The answer goes to [`Sides::rules_answered`].
    pub fn ask_rules(&mut self, row: &Connection) -> Option<Request> {
        row.change.as_ref()?;
        self.link?;
        let digest = row.server_digest.clone().unwrap_or_default();
        let held = self.rules.get(&row.connection_id);
        if held.is_some_and(|rules| rules.digest == digest) {
            return None;
        }
        let number = self.number();
        self.rules.insert(
            row.connection_id.clone(),
            Rules {
                number,
                digest,
                allows: false,
            },
        );
        Some(Request::ReadRules {
            number,
            connection: row.connection_id.clone(),
        })
    }

    /// The rules read as `number`, or none when they couldn't be: then the
    /// card says nothing of them. True when it says something new.
    pub fn rules_answered(&mut self, number: u64, listed: Option<&Listed>) -> bool {
        // A rule for every action names no tool, and it stays.
        let allows = listed.is_some_and(|listed| {
            listed
                .rules
                .iter()
                .any(|rule| rule.effect == RuleEffect::Allow && rule.action != "*")
        });
        self.rules
            .values_mut()
            .find(|rules| rules.number == number)
            .is_some_and(|rules| std::mem::replace(&mut rules.allows, allows) != allows)
    }

    /// The daemon link changed, or no window shows a local server any more:
    /// the rules are read again.
    pub(super) fn forget_rules(&mut self) {
        self.rules.clear();
    }

    /// No window shows a local server any more: what the last press came to
    /// was read.
    pub(super) fn forget_said(&mut self) {
        self.accepts
            .retain(|_, one| !matches!(one.step, Step::Said(_) | Step::Unchanged(_)));
    }

    /// What Accept the change… approves now for the server of `row`, or none
    /// while it can't be pressed: without a program to look at, too.
    pub fn acceptance(&self, row: &Connection) -> Option<Approval> {
        row.change.as_ref()?;
        self.link?;
        let (command, args) = now(row)?;
        let digest = row
            .server_digest
            .as_deref()
            .filter(|digest| digest_ok(digest))?;
        let waits = self
            .accepts
            .get(&row.connection_id)
            .is_none_or(|accepting| matches!(accepting.step, Step::Said(_)));
        if !waits || self.removing(row.server.as_deref()?) {
            return None;
        }
        let mut choice = String::new();
        field(&mut choice, digest);
        field(&mut choice, command);
        for arg in args {
            field(&mut choice, arg);
        }
        Some(Approval {
            connection: row.connection_id.clone(),
            digest: digest.to_owned(),
            operation: Operation {
                kind: Op::ConnectionsAcceptMcpChange.name(),
                target: row.connection_id.clone(),
                choice,
            },
        })
    }

    /// The press the input gate let through for `approval`, which the caller
    /// made from the newest row: gives the one acceptance to send.
    pub fn press_acceptance(&mut self, approval: &Approval) -> Request {
        let press = self.number();
        self.accepts.insert(
            approval.connection.clone(),
            Accepting {
                press,
                digest: approval.digest.clone(),
                step: Step::Out,
            },
        );
        Request::Accept {
            press,
            connection: approval.connection.clone(),
            digest: approval.digest.clone(),
        }
    }

    /// `connections.accept_mcp_change` of `press` answered.
    pub fn acceptance_answered(&mut self, press: u64, answer: Written) -> Vec<Request> {
        if answer == Written::Declined {
            self.accepts.retain(|_, accepting| accepting.press != press);
            return Vec::new();
        }
        let Some(accepting) = self
            .accepts
            .values_mut()
            .find(|accepting| accepting.press == press && accepting.step == Step::Out)
        else {
            return Vec::new();
        };
        accepting.step = match answer {
            Written::Done => Step::Accepted {
                from: None,
                seen: false,
            },
            Written::Unchanged => Step::Unchanged(None),
            Written::Lost | Written::Declined => Step::Settling(None),
            Written::NotSent(why) => Step::Said(format!("{NOTHING_ACCEPTED} {why}")),
            Written::Refused(Refusal::ServerChanged) => Step::Said(CHANGED_AGAIN.into()),
            Written::Refused(refusal) => Step::Said(because(NOTHING_ACCEPTED, refusal)),
        };
        vec![Request::ReadOverview(press)]
    }

    /// The overview read that [`Request::ReadOverview`] asked for went out at
    /// `at`, or couldn't (`went` false).
    pub(super) fn acceptance_overview_sent(&mut self, press: u64, at: Stamp, went: bool) {
        for accepting in self.accepts.values_mut() {
            if accepting.press != press {
                continue;
            }
            match &mut accepting.step {
                Step::Settling(_) if !went => accepting.step = Step::Said(CANT_TELL.into()),
                Step::Accepted { from, .. } | Step::Unchanged(from) | Step::Settling(from) => {
                    *from = Some(at)
                }
                Step::Out | Step::Said(_) => {}
            }
        }
    }

    /// An overview read sent at `sent` answered, or failed (none). True when
    /// a page shows something new.
    pub(super) fn acceptance_overview(&mut self, sent: Stamp, overview: Option<&Overview>) -> bool {
        let before = self.accepts.len();
        let mut changed = false;
        self.accepts.retain(|connection, accepting| {
            // An older read says nothing of the press.
            match &accepting.step {
                Step::Out => return true,
                Step::Accepted { from, .. } | Step::Unchanged(from) | Step::Settling(from)
                    if from.is_none_or(|from| sent < from) =>
                {
                    return true;
                }
                _ => {}
            }
            let Some(overview) = overview else {
                if matches!(accepting.step, Step::Settling(_)) {
                    accepting.step = Step::Said(CANT_TELL.into());
                    changed = true;
                }
                return true;
            };
            let Some(row) = overview
                .connections
                .iter()
                .find(|row| row.connection_id == *connection)
            else {
                return false;
            };
            let waits = row.change.is_some();
            let same = row.server_digest.as_deref() == Some(accepting.digest.as_str());
            match &mut accepting.step {
                // A change that waits by now is a newer one, and gets its card.
                Step::Accepted { seen, .. } => {
                    changed |= !std::mem::replace(seen, true);
                    !waits
                }
                Step::Unchanged(_) => !waits,
                Step::Settling(_) if waits => {
                    accepting.step = Step::Said(NOT_ACCEPTED.into());
                    changed = true;
                    true
                }
                // It was accepted after all: its tools are waited for as well.
                // Another entry means that the person put the old one back.
                Step::Settling(_) if !same => false,
                Step::Settling(from) => {
                    accepting.step = Step::Accepted {
                        from: *from,
                        seen: true,
                    };
                    changed = true;
                    true
                }
                Step::Said(words) => waits && (same || words == CHANGED_AGAIN),
                Step::Out => true,
            }
        });
        changed || self.accepts.len() != before
    }

    /// The tool list of the server of `connection`, read at `sent`, answered
    /// with `listing`, or couldn't be read (none). True when that ends the
    /// wait for the tools of an accepted program: the page then shows them, or
    /// says why it can't.
    pub fn acceptance_listed(
        &mut self,
        connection: &str,
        sent: Stamp,
        listing: Option<Listing>,
    ) -> bool {
        let ends = listing != Some(Listing::Pending)
            && self.accepts.get(connection).is_some_and(|accepting| {
                matches!(accepting.step, Step::Accepted { from: Some(from), seen: true }
                    if sent > from)
            });
        ends && self.accepts.remove(connection).is_some()
    }
}
