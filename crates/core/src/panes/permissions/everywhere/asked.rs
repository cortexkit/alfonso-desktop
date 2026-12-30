//! The dialog that confirms permissions or lifts a "no", from the press that
//! opens it to the end of the one that signs.
//!
//! It holds what Approvals prepared for exactly the rows in it, and nothing
//! else may be signed ([`crate::permission_sign`]). When anything that rests
//! on changes, the prepared records go at once: rows that changed leave the
//! dialog, the others are prepared again, and the person presses again on
//! what then stands there.
//!
//! A Save that switches plugins on for a Fonso opens it as well, with what
//! was prepared for those plugins already in it ([`Asked::switching`]). Where a
//! press alone is enough for that, its main button says what the press does
//! and nothing asks the person after it. Once such a press came to nothing, the
//! dialog asks for the check from then on.

use std::sync::Arc;

use crate::panes::approval_key::{
    CANT_CONFIRM_NOW, DECLINED_APPROVAL, READING, vault_kept::NO_PASSWORD,
};
use crate::panes::lasting::{CHECK_NOW, Computers, NOT_PREPARED, PREPARING, Sentence, Who};
use crate::permission_sign::plugins::Fonso;
use crate::permission_sign::prepare::{self, LeftOut, Prepared};
use crate::permission_sign::publish::Outcome;
use crate::permission_sign::{Action, Refusal, SignError, Target};
use crate::wire::permissions::{Effect, Inventory};

use super::{RowId, listed};

/// Sentences that share a line about their computers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub sentences: Vec<Sentence>,
    /// The computers' names, or, for a "no", what lifting it there does.
    pub computers: String,
}

/// The dialog's main button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Main {
    pub words: &'static str,
    /// It takes a press now.
    pub ready: bool,
    /// The press has this computer check that it's the person.
    pub checks: bool,
}

/// The dialog in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedView {
    pub title: String,
    /// The rows that left it since it opened, a line for each reason.
    pub left_out: Vec<String>,
    pub groups: Vec<Group>,
    /// Why more stands here than was pressed.
    pub together: Option<&'static str>,
    pub after: Option<&'static str>,
    /// What is going on, or why the last press came to nothing.
    pub note: Option<Note>,
    /// Nothing could be prepared, and it can be tried once more.
    pub try_again: bool,
    /// The main button; none once there is nothing to press for.
    pub main: Option<Main>,
    /// The signed records are on their way, so closing the dialog no longer
    /// cancels anything.
    pub sending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub words: String,
    /// It says why something didn't work, rather than what is going on.
    pub warns: bool,
}

const TOGETHER: &str = "These belong together.";
/// What lifting a "no" also does while it stops a Fonso's own permission.
const FREES: &str =
    "A permission that this \u{201c}no\u{201d} stops counts again, without asking you.";
const THEY_COUNT: &str = "They then count on all of these computers.";
const IT_COUNTS: &str = "It then counts on all of these computers.";
/// While the first answer about a "no" is on its way.
pub const PREPARING_LIFT: &str = "Preparing\u{2026}";
/// Lifting a "no" couldn't be prepared.
pub const LIFT_NOT_PREPARED: &str = "Couldn\u{2019}t prepare this.";
/// The main button where the press alone is enough, which is so only for one
/// plugin that is switched on.
pub const TURN_ON: &str = "Turn on";
/// While this computer asks the person.
pub const WAITING: &str = "Waiting for you to verify it\u{2019}s you\u{2026}";
/// While the signed records are on their way.
pub const SENDING: &str = "Sending\u{2026}";
/// No answer says whether the signed records arrived. Nothing goes again.
pub const UNKNOWN: &str = "Approvals didn\u{2019}t confirm that this arrived. The Permissions \
                           page shows what counts now.";
pub const REFUSED: &str = "Approvals didn\u{2019}t accept this. Nothing was changed.";
pub const NOT_SENT: &str = "Couldn\u{2019}t reach Approvals. Nothing was sent.";
pub const NOT_SIGNED: &str = "This couldn\u{2019}t be signed. Nothing was sent.";
/// The list or the connection changed while this computer asked the person.
pub const CHANGED: &str = "Something changed while you were asked. Nothing was signed.";
/// The prepared records can't be sent any more, or this computer's clock says
/// so.
pub const EXPIRED: &str = "This was prepared too long ago, or this computer\u{2019}s clock is \
                           wrong. Close this and try again.";
pub const NOT_SET_UP: &str = "Approvals aren\u{2019}t set up on this computer yet. Set them up on \
                              the Computers page first.";
pub const VAULT_TOO_OLD: &str = "This can\u{2019}t be signed on this computer yet. The Credential \
                                 Vault needs an update.";
/// Service Connections didn't take what was signed, because a plugin was
/// updated meanwhile or a press alone is no longer enough here. What it
/// prepared anew stands in the dialog.
pub const CHANGED_SINCE: &str = "Something changed after you confirmed. Read this again before \
                                 you turn it on.";
pub const TOO_MANY: &str = "These are too many to confirm at once. Confirm them one at a time.";

/// Whether this computer could sign now, for a draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanSign {
    /// After this computer checked that it's the person.
    Yes,
    /// By the press alone, which nothing asks about any more.
    ByPress,
    /// Whether approvals are set up here is being read.
    Checking,
    NotSetUp,
    /// Set up, or meant to be, and not usable just now.
    NotNow,
    Refused(Refusal),
}

/// What stands in the dialog for one record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub sentences: Vec<Sentence>,
    /// The computers it is for; none for a "no" on every one the person has.
    pub computers: Option<Computers>,
    /// How many of its rows were pressed.
    pub pressed: usize,
}

enum Step {
    /// What stands in the dialog has to be prepared.
    Due,
    Reading(u64),
    /// Nothing could be prepared, for the reason in these words.
    Failed {
        words: &'static str,
        try_again: bool,
    },
    Ready(Arc<Prepared>),
    /// The person is asked. The second value is held here alone, so the
    /// signature is wanted only while this step lasts.
    Checking(Arc<Prepared>, Arc<()>),
    Sending(Arc<Prepared>),
    /// The records went out and nothing says what became of them.
    Unknown,
    /// Every row left the dialog.
    Over,
    /// A picture's made-up records, which nothing can sign.
    Sample(Vec<Shown>, Option<String>),
}

/// The plugins one Save switches on for a Fonso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switched {
    pub fonso: Fonso,
    /// Their packages, one permission for each.
    pub packages: Vec<String>,
}

/// The dialog's own state.
pub struct Asked {
    action: Action,
    targets: Vec<Target>,
    /// The plugins it is about, in place of rows of the list.
    switched: Option<Switched>,
    step: Step,
    /// How many answers were asked for: an earlier one says nothing any more.
    asked: u64,
    /// How many permissions changed since the dialog opened.
    changed: usize,
    /// Rows whose module couldn't prepare them, with that module's id.
    left_out: Vec<(LeftOut, String)>,
    /// Why the last press came to nothing.
    note: Option<&'static str>,
    /// The computers of a "no" on every one, as its row names them.
    everywhere: Option<Computers>,
    /// The "no" stops a permission in the list, which counts again without it.
    frees: bool,
    /// The last press was enough by itself, or that of a picture would be.
    by_press: bool,
    /// No press is enough by itself in this dialog any more.
    asks_check: bool,
}

impl Asked {
    /// The dialog for the rows `pressed` of `inventory`; none when `action`
    /// can't be asked for any of them.
    pub fn new(action: Action, pressed: &[RowId], inventory: &Inventory) -> Option<Self> {
        let mut targets: Vec<Target> = Vec::new();
        for id in pressed {
            if let Some(target) = listed(inventory, id).and_then(|grant| Target::of(grant, action))
                && !targets.contains(&target)
                && targets.len() < action.most()
            {
                targets.push(target);
            }
        }
        (!targets.is_empty()).then(|| {
            let mut asked = Self {
                action,
                targets,
                switched: None,
                step: Step::Due,
                asked: 0,
                changed: 0,
                left_out: Vec::new(),
                note: None,
                everywhere: None,
                frees: false,
                by_press: false,
                asks_check: false,
            };
            asked.everywhere = asked.named_by_the_row(inventory);
            asked.frees = asked.stops_a_permission(inventory);
            asked
        })
    }

    /// The dialog for the plugins that a Save switches on for `fonso`, with
    /// what was `prepared` for them. `again` when the person confirmed an
    /// earlier one that then didn't count any more: that is confirmed with the
    /// check, whatever was enough before.
    pub fn switching(fonso: Fonso, prepared: Prepared, again: bool) -> Self {
        let packages = prepared.records.iter().map(|one| one.of().to_owned());
        Self {
            action: Action::SwitchOn,
            targets: Vec::new(),
            switched: Some(Switched {
                fonso,
                packages: packages.collect(),
            }),
            step: Step::Ready(Arc::new(prepared)),
            asked: 0,
            changed: 0,
            left_out: Vec::new(),
            note: again.then_some(CHANGED_SINCE),
            everywhere: None,
            frees: false,
            by_press: false,
            asks_check: again,
        }
    }

    /// The plugins it is about; none for rows of the Permissions page.
    pub fn switched(&self) -> Option<&Switched> {
        self.switched.as_ref()
    }

    /// The plugins it is about can't be switched on from here any more, so
    /// nothing in it is to be signed. A call already on its way isn't touched.
    pub fn leaves(&mut self) -> bool {
        let Some(switched) = &mut self.switched else {
            return false;
        };
        if matches!(self.step, Step::Sending(_) | Step::Unknown | Step::Over) {
            return false;
        }
        self.changed += std::mem::take(&mut switched.packages).len();
        self.step = Step::Over;
        true
    }

    /// How many permissions it is about, before any is prepared.
    fn about(&self) -> usize {
        let plugins = self.switched.as_ref().map_or(0, |one| one.packages.len());
        self.targets.len() + plugins
    }

    /// A picture's dialog with the made-up `records`, of which `changed` rows
    /// left, after a press that ended as `note` says. Nothing in it can be
    /// signed.
    pub fn sample(
        action: Action,
        records: Vec<Shown>,
        lets: Option<String>,
        changed: usize,
        note: Option<&'static str>,
    ) -> Self {
        Self {
            action,
            targets: Vec::new(),
            switched: None,
            step: Step::Sample(records, lets),
            asked: 0,
            changed,
            left_out: Vec::new(),
            note,
            everywhere: None,
            frees: false,
            by_press: false,
            asks_check: false,
        }
    }

    /// A picture's dialog ([`Self::sample`]) for which the press alone is enough.
    pub fn sample_by_press(self) -> Self {
        Self {
            by_press: true,
            ..self
        }
    }

    /// Whether the check is asked for here whatever this computer's second key
    /// could sign.
    pub fn asks_check(&self) -> bool {
        self.asks_check
    }

    pub fn action(&self) -> Action {
        self.action
    }

    /// A number that is another one for each set of prepared records, so that
    /// a button drawn for one never takes the end of a press on another.
    pub fn revision(&self) -> u64 {
        self.asked
    }

    /// The rows that are still in it.
    pub fn rows(&self) -> Vec<RowId> {
        self.targets.iter().map(RowId::of_target).collect()
    }

    /// The computers the list knows for a "no" on every one; none while it
    /// knows none.
    fn named_by_the_row(&self, inventory: &Inventory) -> Option<Computers> {
        let row = listed(inventory, &RowId::of_target(self.targets.first()?))?;
        let shared = row.shared.as_ref().filter(|shared| shared.every_computer)?;
        if shared.computers.is_empty() {
            return None;
        }
        let named = shared.computers.iter().filter_map(|one| one.name.clone());
        let names: Vec<String> = named.collect();
        Some(Computers {
            unknown: shared.computers.len() - names.len(),
            names,
            asked: "this computer".into(),
        })
    }

    /// Whether lifting this "no" lets a Fonso act without asking: a permission
    /// of its own that the "no" stopped counts again.
    fn stops_a_permission(&self, inventory: &Inventory) -> bool {
        self.action == Action::Lift
            && inventory.shown().any(|grant| {
                grant.effect == Effect::Allow
                    && self.targets.iter().any(|no| {
                        grant.module == no.module && grant.stopped_by.as_ref() == Some(&no.id)
                    })
            })
    }

    /// The rows to prepare now, and the number their answer comes back with.
    pub fn begin_read(&mut self) -> Option<(u64, Vec<Target>)> {
        if !matches!(self.step, Step::Due) {
            return None;
        }
        self.asked += 1;
        self.step = Step::Reading(self.asked);
        Some((self.asked, self.targets.clone()))
    }

    /// The answer to the reading numbered `asked`. An earlier one's is
    /// dropped. Returns whether anything changed.
    pub fn read_finished(
        &mut self,
        asked: u64,
        answer: Result<Prepared, prepare::Refusal>,
    ) -> bool {
        if !matches!(self.step, Step::Reading(number) if number == asked) {
            return false;
        }
        self.step = match answer {
            Ok(prepared) if self.is_answered_by(&prepared) => Step::Ready(Arc::new(prepared)),
            Err(prepare::Refusal::Rows(why, rows)) => {
                let mut at = 0;
                self.targets.retain(|target| {
                    let stays = !rows.contains(&at);
                    at += 1;
                    if !stays {
                        match why {
                            LeftOut::Changed => self.changed += 1,
                            _ => self.left_out.push((why, target.module.clone())),
                        }
                    }
                    stays
                });
                self.again()
            }
            Err(prepare::Refusal::TooLarge) => Step::Failed {
                words: TOO_MANY,
                try_again: false,
            },
            Ok(_) | Err(prepare::Refusal::Failed) => Step::Failed {
                words: match self.action {
                    Action::Confirm | Action::SwitchOn | Action::AddRule => NOT_PREPARED,
                    Action::Lift => LIFT_NOT_PREPARED,
                },
                try_again: true,
            },
        };
        true
    }

    /// Whether `prepared` is for all that the dialog is about and nothing else.
    fn is_answered_by(&self, prepared: &Prepared) -> bool {
        let fonso = self.switched.as_ref().map(|one| &one.fonso.id);
        let plugins = self.switched.iter().flat_map(|one| &one.packages);
        prepared.targets == self.targets
            && prepared.switches() == fonso.map(String::as_str)
            && (fonso.is_none() || prepared.records.iter().map(|one| one.of()).eq(plugins))
    }

    fn again(&self) -> Step {
        if self.about() == 0 {
            Step::Over
        } else {
            Step::Due
        }
    }

    /// Try again, after nothing could be prepared.
    pub fn try_again(&mut self) -> bool {
        let failed = matches!(
            self.step,
            Step::Failed {
                try_again: true,
                ..
            }
        );
        if failed {
            self.step = self.again();
        }
        failed
    }

    /// Compares the dialog with the list and the connection as they are now.
    /// Rows the list no longer shows as they were leave it, and whatever was
    /// prepared goes with them, or with the connection it was read over: what
    /// is left is prepared again. A call already on its way isn't touched.
    /// Returns whether anything changed.
    pub fn compare(&mut self, inventory: Option<&Inventory>, epoch: Option<u64>) -> bool {
        if matches!(
            self.step,
            Step::Sending(_) | Step::Unknown | Step::Over | Step::Sample(..)
        ) {
            return false;
        }
        let mut changed = false;
        if let Some(inventory) = inventory {
            let gone: Vec<Target> = self
                .targets
                .iter()
                .filter(|target| {
                    let now = listed(inventory, &RowId::of_target(target));
                    now.and_then(|grant| Target::of(grant, self.action))
                        .as_ref()
                        != Some(*target)
                })
                .cloned()
                .collect();
            if !gone.is_empty() {
                self.changed += self.permissions_of(&gone);
                self.targets.retain(|target| !gone.contains(target));
                self.put_aside();
                self.step = self.again();
                changed = true;
            }
            let everywhere = self.named_by_the_row(inventory);
            if everywhere != self.everywhere {
                self.everywhere = everywhere;
                changed = true;
            }
            let frees = self.stops_a_permission(inventory);
            if frees != self.frees {
                self.frees = frees;
                changed = true;
            }
        }
        if self
            .prepared()
            .is_some_and(|held| Some(held.epoch) != epoch)
        {
            changed |= self.put_aside();
        }
        changed
    }

    /// How many permissions leave with the rows `gone`: every one of the
    /// records they belong to, as far as the dialog has shown them. Rows of
    /// one of those records that stay are prepared again.
    fn permissions_of(&self, gone: &[Target]) -> usize {
        let Some(prepared) = self.prepared() else {
            return gone.len();
        };
        let stays =
            |record: &&prepare::Record| record.pressed(&self.targets) > record.pressed(gone);
        let left = prepared.records.iter().filter(|one| one.pressed(gone) > 0);
        let left = left.map(|record| {
            if stays(&record) {
                record.pressed(gone)
            } else {
                record.lines.len()
            }
        });
        left.sum::<usize>().max(1)
    }

    /// Drops what was prepared and any check under way, because the dialog is
    /// covered or something it rests on is gone. It is prepared again once
    /// that can be done. Returns whether there was anything to drop.
    pub fn put_aside(&mut self) -> bool {
        match self.step {
            Step::Checking(..) => self.note = Some(CHANGED),
            Step::Ready(_) | Step::Reading(_) | Step::Failed { .. } => {}
            _ => return false,
        }
        self.step = Step::Due;
        true
    }

    /// What stands in the dialog to be signed, while a press on it counts.
    pub fn ready(&self) -> Option<&Arc<Prepared>> {
        match &self.step {
            Step::Ready(prepared) => Some(prepared),
            _ => None,
        }
    }

    /// What was pressed for while the person is asked, and what the wanted
    /// signature belongs to.
    pub fn checking(&self) -> Option<(&Arc<Prepared>, &Arc<()>)> {
        match &self.step {
            Step::Checking(prepared, opening) => Some((prepared, opening)),
            _ => None,
        }
    }

    fn prepared(&self) -> Option<&Arc<Prepared>> {
        match &self.step {
            Step::Ready(prepared) | Step::Checking(prepared, _) | Step::Sending(prepared) => {
                Some(prepared)
            }
            _ => None,
        }
    }

    /// The press was used, for `opening`, and the person is asked, unless it
    /// was enough by itself (`by_press`).
    pub fn check_started(&mut self, opening: Arc<()>, by_press: bool) {
        if let Step::Ready(prepared) = &self.step {
            self.step = Step::Checking(prepared.clone(), opening);
            self.by_press = by_press;
            self.note = None;
        }
    }

    /// A press came to nothing, before the check or after it. What stands in
    /// the dialog stays, unless it is what changed. Returns whether the second
    /// key gave no signature that counts, so that what is known of it has to be
    /// read again.
    pub fn refused(&mut self, why: Refusal) -> bool {
        let unsigned = matches!(why, Refusal::Unsigned(_) | Refusal::SignatureDoesNotVerify);
        let not_enough = unsigned && self.by_press && matches!(self.step, Step::Checking(..));
        self.asks_check |= not_enough;
        self.note = Some(match why {
            _ if not_enough => CHECK_NOW,
            Refusal::Unsigned(SignError::Cancelled) => DECLINED_APPROVAL,
            Refusal::Unsigned(SignError::Unavailable | SignError::KeyGone) => CANT_CONFIRM_NOW,
            Refusal::Unsigned(SignError::NoPassword) => NO_PASSWORD,
            Refusal::Unsigned(SignError::NotSignable) | Refusal::VaultTooOld => VAULT_TOO_OLD,
            Refusal::NoKey => NOT_SET_UP,
            Refusal::Unaskable | Refusal::TooMany => TOO_MANY,
            Refusal::NoList => VAULT_TOO_OLD,
            Refusal::Expired => EXPIRED,
            Refusal::Changed => CHANGED,
            Refusal::Unsigned(SignError::Failed)
            | Refusal::SignatureDoesNotVerify
            | Refusal::Gate(_) => NOT_SIGNED,
        });
        let changed = matches!(why, Refusal::Changed | Refusal::Expired);
        if let Step::Checking(prepared, _) | Step::Ready(prepared) = &self.step {
            self.step = if changed {
                Step::Due
            } else {
                Step::Ready(prepared.clone())
            };
        }
        not_enough
    }

    /// The signed records go out.
    pub fn sending(&mut self) {
        if let Step::Checking(prepared, _) = &self.step {
            self.step = Step::Sending(prepared.clone());
        }
    }

    /// What became of the call. True when everything arrived, which ends the
    /// dialog.
    pub fn sent(&mut self, outcome: Outcome) -> bool {
        if !matches!(self.step, Step::Sending(_)) {
            return false;
        }
        match outcome {
            Outcome::Taken => return true,
            Outcome::Unknown => self.step = Step::Unknown,
            Outcome::Refused | Outcome::NotSent => {
                // Approvals may want the check by now, which is always enough.
                let not_enough = outcome == Outcome::Refused && self.by_press;
                self.asks_check |= not_enough;
                self.note = Some(match outcome {
                    _ if not_enough => CHECK_NOW,
                    Outcome::Refused => REFUSED,
                    _ => NOT_SENT,
                });
                self.step = Step::Due;
            }
        }
        false
    }

    fn shown(&self) -> (Vec<Shown>, Option<&str>) {
        if let Step::Sample(records, lets) = &self.step {
            return (records.clone(), lets.as_deref());
        }
        let Some(prepared) = self.prepared() else {
            return (Vec::new(), None);
        };
        let shown = prepared
            .records
            .iter()
            .map(|record| Shown {
                sentences: (record.lines.iter())
                    .map(|line| Sentence {
                        service: prepared.switches().map(|_| record.of().to_owned()),
                        ..sentence(line)
                    })
                    .collect(),
                computers: record.computers.as_deref().map(computers),
                pressed: match prepared.switches() {
                    // One permission was asked for, and one stands there.
                    Some(_) => record.lines.len(),
                    None => record.pressed(&prepared.targets),
                },
            })
            .collect();
        (shown, prepared.lets.as_deref())
    }

    /// `module` gives a module's plain name, and `at` the words for a moment
    /// in milliseconds from which something can be done.
    pub fn view(
        &self,
        sign: CanSign,
        module: &dyn Fn(&str) -> String,
        at: &dyn Fn(i64) -> String,
    ) -> AskedView {
        let (shown, lets) = self.shown();
        let standing: usize = shown.iter().map(|one| one.sentences.len()).sum();
        let left = if shown.is_empty() {
            self.about()
        } else {
            standing
        };
        let opened = left + self.changed + self.left_out.len();
        // With nothing left the title still says what was asked.
        let named = if left == 0 { opened } else { left };
        let (note, try_again, ready) = self.going(sign, !shown.is_empty());
        let over = matches!(self.step, Step::Over | Step::Unknown)
            || matches!(self.step, Step::Failed { .. });
        let by_press = match self.step {
            Step::Checking(..) | Step::Sending(_) | Step::Sample(..) => self.by_press,
            _ => sign == CanSign::ByPress,
        };
        AskedView {
            title: self.action.question(named, lets),
            left_out: self.left_out_lines(left, opened, module, at),
            together: shown
                .iter()
                .any(|one| one.pressed < one.sentences.len())
                .then_some(TOGETHER),
            after: match (self.action, standing) {
                (Action::Lift, _) | (_, 0) => None,
                (Action::Confirm | Action::SwitchOn | Action::AddRule, 1) => Some(IT_COUNTS),
                (Action::Confirm | Action::SwitchOn | Action::AddRule, _) => Some(THEY_COUNT),
            },
            groups: self.groups(shown, lets),
            note,
            try_again,
            main: (!over).then_some(Main {
                words: match self.action {
                    _ if by_press => TURN_ON,
                    Action::Confirm | Action::SwitchOn | Action::AddRule => "Confirm",
                    Action::Lift => "Allow again",
                },
                ready,
                checks: !by_press,
            }),
            sending: matches!(self.step, Step::Sending(_)),
        }
    }

    /// What the dialog says is going on, whether it offers another try, and
    /// whether its main button takes a press.
    fn going(&self, sign: CanSign, shown: bool) -> (Option<Note>, bool, bool) {
        let says = |words: &str, warns| {
            Some(Note {
                words: words.to_owned(),
                warns,
            })
        };
        let last = self.note.map(|words| Note {
            words: words.to_owned(),
            warns: true,
        });
        match &self.step {
            Step::Due | Step::Reading(_) => {
                let words = match self.action {
                    Action::Confirm | Action::SwitchOn | Action::AddRule => PREPARING,
                    Action::Lift => PREPARING_LIFT,
                };
                (last.or(says(words, false)), false, false)
            }
            Step::Failed { words, try_again } => (says(words, true), *try_again, false),
            Step::Checking(..) if self.by_press => (says(SENDING, false), false, false),
            Step::Checking(..) => (says(WAITING, false), false, false),
            Step::Sending(_) => (says(SENDING, false), false, false),
            Step::Unknown => (says(UNKNOWN, true), false, false),
            Step::Over => (last, false, false),
            Step::Sample(..) => (last, false, shown),
            Step::Ready(_) => match sign {
                CanSign::Yes | CanSign::ByPress => (last, false, true),
                CanSign::Checking => (says(READING, false), false, false),
                CanSign::NotSetUp | CanSign::Refused(Refusal::NoKey) => {
                    (says(NOT_SET_UP, true), false, false)
                }
                CanSign::NotNow => (says(CANT_CONFIRM_NOW, true), false, false),
                CanSign::Refused(Refusal::VaultTooOld) => (says(VAULT_TOO_OLD, true), false, false),
                CanSign::Refused(Refusal::Unaskable) => (says(TOO_MANY, true), false, false),
                CanSign::Refused(Refusal::Expired) => (says(EXPIRED, true), false, false),
                // The next comparison with the list or a press finds out
                // what changed.
                CanSign::Refused(_) => (last, false, false),
            },
        }
    }

    fn left_out_lines(
        &self,
        left: usize,
        opened: usize,
        module: &dyn Fn(&str) -> String,
        at: &dyn Fn(i64) -> String,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        match (self.changed, left) {
            (0, _) => {}
            (1, 0) if opened == 1 => {
                lines.push("It changed meanwhile. Nothing was signed.".to_owned());
            }
            (changed, 0) if opened == changed => {
                lines.push("All of them changed meanwhile. Nothing was signed.".to_owned());
            }
            (1, _) => lines
                .push("1 of them changed meanwhile and isn\u{2019}t in here any more.".to_owned()),
            (changed, _) => lines.push(format!(
                "{changed} of them changed meanwhile and aren\u{2019}t in here any more."
            )),
        }
        let mut seen: Vec<&(LeftOut, String)> = Vec::new();
        for one in &self.left_out {
            if seen.contains(&one) {
                continue;
            }
            seen.push(one);
            let count = self.left_out.iter().filter(|other| *other == one).count();
            let name = module(&one.1);
            let why = match one.0 {
                LeftOut::Unreachable => format!("{name} doesn\u{2019}t answer right now."),
                LeftOut::NotReady => "You can take this back in a moment.".to_owned(),
                LeftOut::DatedAhead(from) => format!(
                    "The device that didn\u{2019}t allow this has a wrong clock. You can take it \
                     back from {}.",
                    at(from)
                ),
                LeftOut::NotProvided | LeftOut::Changed => {
                    format!("{name} needs an update before this can be done here.")
                }
            };
            lines.push(match (left, opened == count) {
                (0, true) => format!("{why} Nothing was signed."),
                _ if count == 1 => format!("1 of them isn\u{2019}t in here any more. {why}"),
                _ => format!("{count} of them aren\u{2019}t in here any more. {why}"),
            });
        }
        lines
    }

    fn groups(&self, shown: Vec<Shown>, lets: Option<&str>) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        for record in shown {
            let on = record.computers.as_ref().or(self.everywhere.as_ref());
            let on = on.map(Computers::words);
            let computers = match self.action {
                Action::Confirm | Action::SwitchOn | Action::AddRule => on.unwrap_or_default(),
                // Lifting a "no" allows nothing new: the person is asked
                // again, or an earlier yes that it stopped counts again. The
                // computers of one that holds on every computer aren't always
                // known, and no words stand for all.
                Action::Lift => {
                    let mut words = format!(
                        "This \u{201c}no\u{201d} goes away on {}. {} will ask you the next time.",
                        on.as_deref().unwrap_or("every computer it holds on"),
                        lets.unwrap_or("They")
                    );
                    if self.frees {
                        words.push(' ');
                        words.push_str(FREES);
                    }
                    words
                }
            };
            match groups.iter_mut().find(|group| group.computers == computers) {
                Some(group) => group.sentences.extend(record.sentences),
                None => groups.push(Group {
                    sentences: record.sentences,
                    computers,
                }),
            }
        }
        groups
    }
}

fn sentence(line: &prepare::Line) -> Sentence {
    Sentence {
        words: line.words.clone(),
        who: match &line.who {
            prepare::Who::Fonso(id) => Some(Who::Fonsos(vec![id.clone()])),
            prepare::Who::Everyone => Some(Who::Everyone),
            prepare::Who::Other => None,
        },
        service: None,
    }
}

fn computers(all: &[prepare::Computer]) -> Computers {
    let named = all.iter().filter(|one| one.named);
    let names: Vec<String> = named.map(|one| one.label.clone()).collect();
    Computers {
        unknown: all.len() - names.len(),
        names,
        asked: "this computer".into(),
    }
}

#[cfg(test)]
mod tests;
