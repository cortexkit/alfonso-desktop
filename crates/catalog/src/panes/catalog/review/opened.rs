//! One opening of the review dialog, from its first frame to the end of the
//! approval it sends.
//!
//! The dialog opens at once on the package and version the person chose,
//! saying the review is being checked, and asks the computer for a review.
//! Changes reads the root package's comparison. Browsing asks for neither. A checked
//! review can be approved by one press of Install (or Update), which sends
//! exactly the review drawn under a key of its own; Cancel before that
//! sends nothing. What the press approves is checked again when it is
//! handled ([`Opened::dispatch`]), against what was last drawn and what the
//! computer has installed now.
//!
//! Each way a review or an approval can end has its own words and its own
//! way on ([`Ending`]): Try again asks for a new review after one got no
//! answer, Review again asks for a new one after the one shown can't be
//! approved any more, Check status reads how an approval whose answer was
//! lost ended. None of them sends an approval again. A review the service
//! changed or replaced is shown with what changed in it, and needs a new
//! press under a new key.

use super::approve_here::Graph;
use super::attempt::{Attempt, AttemptOrigin, Attempts, ReviewKey, Selections, State, Tuple};
use super::changes::{Difference, differences};
use super::inventory::Inventory;
use super::words::{self, Noun};
use super::{
    Affected, Answered, Asked, Assessment, Blocker, FleetChange, Invalid, Opening, Operation,
    Reviewed, Ticket,
};
use crate::gate;
use crate::wire::projects::review::{
    self as wire, Chunk, Code, Comparison, Failure, PackageRef, Refusal, Reply, Review, ReviewId,
    SourceRef,
};
use crate::wire::projects::{Request, installed_watch};

/// What the person can press besides approving and closing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Asks for a new review after the last request got no answer, or a
    /// module the packages need couldn't take part.
    TryAgain,
    /// Asks for a new review after the one shown can't be approved any more.
    ReviewAgain,
    /// Reads how the approval whose ending isn't known ended, by its key.
    CheckStatus,
}

impl Act {
    pub fn words(self) -> &'static str {
        match self {
            Self::TryAgain => words::TRY_AGAIN,
            Self::ReviewAgain => words::REVIEW_AGAIN,
            Self::CheckStatus => words::CHECK_STATUS,
        }
    }
}

/// Why an opening has no review the person can approve, and what recovers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The request for a review got no answer.
    NoAnswer,
    /// This computer's Fonsos and Projects doesn't prepare reviews.
    Unsupported,
    /// The review holds something only a newer Alfonso can show.
    AppTooOld,
    /// A module the packages need couldn't take part.
    ServiceUnavailable,
    /// Not every package could be checked, or the answer couldn't be read:
    /// with a line for each package the service named as unchecked
    /// ([`words::unchecked`]), empty when it named none.
    NotChecked(Vec<String>),
    TooLarge,
    /// A service supplied a review that the installer could not use.
    InvalidServiceReview,
    /// A script or file didn't match the review.
    Mismatch,
    Expired,
    /// The review changed or was replaced, and no replacement this opening
    /// can show came with it.
    Changed,
    /// The review belongs to a hiring proposal and is approved there.
    Proposal,
    /// The version installed now isn't known to be the one the review was
    /// checked against.
    Unverified,
    /// The service says an approval of this review is being saved.
    Applying,
    /// The service says the approval was refused, for this reason.
    NotSaved(Code),
    /// The service says the approval's key belongs to another request.
    Conflict,
    /// An ending specific to approving a release on this computer.
    LocalApproval(ApprovalStage, ApprovalEnding),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalStage {
    BeforePress,
    AfterPress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalEnding {
    /// The computer's list moved on: the release offered isn't the one
    /// reviewed any more.
    Changed,
    /// The computer the review was for, or its connection, isn't the one
    /// it was prepared on: its link or service was replaced, or it now goes
    /// by another name. No version is claimed to have changed.
    TargetChanged,
    UnableToReview,
    NotNeeded,
    LocalOnly,
    NotSent,
    OlderService,
    Refused(Code),
}

/// What a refusal answered: a request for a review or one of its reads,
/// which can't have saved anything, or an approval.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answering {
    Review,
    Approval,
}

impl Ending {
    fn cannot_ask(&self) -> bool {
        matches!(
            self,
            Self::NotSaved(Code::OperatorPresenceUnavailable)
                | Self::LocalApproval(
                    _,
                    ApprovalEnding::Refused(Code::OperatorPresenceUnavailable)
                )
        )
    }

    /// A refusal of a local approval never turns into a replacement review.
    /// Lack of protocol support is inferred only from our own prepare.
    pub fn approval_refusal(code: &Code, stage: ApprovalStage, preparing: bool) -> Self {
        use ApprovalEnding as Local;
        let reason = match code {
            Code::ReviewChanged | Code::ReviewReplaced | Code::ReplaceMismatch => Local::Changed,
            Code::ApprovalNotNeeded => Local::NotNeeded,
            Code::CallerForbidden { local_only: true } => Local::LocalOnly,
            Code::UnknownMethod | Code::InvalidParams if preparing => Local::OlderService,
            Code::ReviewIncomplete if stage == ApprovalStage::BeforePress => {
                return Self::NotChecked(Vec::new());
            }
            Code::ReviewExpired if stage == ApprovalStage::BeforePress => return Self::Expired,
            Code::ReviewTooLarge if stage == ApprovalStage::BeforePress => return Self::TooLarge,
            Code::ConsumerUnavailable if stage == ApprovalStage::BeforePress => {
                return Self::ServiceUnavailable;
            }
            Code::ConsumerContractViolation
            | Code::SourceUnknown
            | Code::SourceMismatch
            | Code::NotInReview
                if stage == ApprovalStage::BeforePress =>
            {
                return Self::Mismatch;
            }
            _ => Local::Refused(code.clone()),
        };
        Self::LocalApproval(stage, reason)
    }

    /// A refusal that invalidates the displayed mark without claiming success.
    pub fn refresh_inventory(&self) -> bool {
        matches!(self, Self::LocalApproval(_, ApprovalEnding::NotNeeded))
    }

    /// How a refused request for a review ends.
    pub(super) fn of_prepare(code: &Code) -> Self {
        Self::of_code(code, Answering::Review)
    }

    fn of_code(code: &Code, answering: Answering) -> Self {
        match code {
            Code::ReviewChanged | Code::ReviewReplaced | Code::ReplaceMismatch => Self::Changed,
            Code::ReviewExpired => Self::Expired,
            Code::ReviewIncomplete => Self::NotChecked(Vec::new()),
            Code::ReviewTooLarge => Self::TooLarge,
            Code::ConsumerContractViolation => Self::InvalidServiceReview,
            Code::SourceUnknown | Code::SourceMismatch | Code::NotInReview => Self::Mismatch,
            Code::ConsumerUnavailable => Self::ServiceUnavailable,
            Code::ReviewBoundToProposal => Self::Proposal,
            Code::UnknownMethod => Self::Unsupported,
            Code::AppTooOld => Self::AppTooOld,
            Code::ReviewApplying => Self::Applying,
            Code::RequestKeyConflict => Self::Conflict,
            Code::ApprovalNotNeeded
            | Code::CallerForbidden { .. }
            | Code::OperatorDeclined
            | Code::OperatorPresenceUnavailable
            | Code::OperatorPresenceBlocked
            | Code::OperatorTimedOut
            | Code::InvalidParams
            | Code::Unrecognized(_) => match answering {
                Answering::Approval => Self::NotSaved(code.clone()),
                Answering::Review => Self::NotChecked(Vec::new()),
            },
        }
    }

    fn of_invalid(invalid: &Invalid) -> Self {
        match invalid {
            Invalid::Refused(code) => Self::of_code(code, Answering::Review),
            Invalid::TooLarge => Self::TooLarge,
            Invalid::Malformed
            | Invalid::Range
            | Invalid::Digest
            | Invalid::NotText
            | Invalid::Comparison => Self::Mismatch,
        }
    }

    /// What recovers; none where only closing the dialog is left.
    pub fn act(&self) -> Option<Act> {
        match self {
            Self::NoAnswer | Self::ServiceUnavailable => Some(Act::TryAgain),
            Self::NotChecked(_)
            | Self::TooLarge
            | Self::InvalidServiceReview
            | Self::Mismatch
            | Self::Expired
            | Self::Changed
            | Self::Unverified
            | Self::LocalApproval(_, ApprovalEnding::NotSent)
            | Self::LocalApproval(
                _,
                ApprovalEnding::Refused(Code::ReviewExpired | Code::ReviewIncomplete),
            )
            | Self::NotSaved(_) => Some(Act::ReviewAgain),
            Self::Unsupported
            | Self::AppTooOld
            | Self::Proposal
            | Self::Applying
            | Self::Conflict
            | Self::LocalApproval(_, _) => None,
        }
    }

    /// Whether this ends an approval that went out, so closing the dialog
    /// only dismisses it.
    fn after_approval(&self) -> bool {
        matches!(
            self,
            Self::Applying
                | Self::NotSaved(_)
                | Self::Conflict
                | Self::LocalApproval(ApprovalStage::AfterPress, _)
        )
    }

    /// The line the dialog shows for it.
    pub fn label(&self, noun: Noun) -> String {
        self.label_on(noun, words::THIS_COMPUTER)
    }

    pub fn label_on(&self, noun: Noun, computer: &str) -> String {
        match self {
            Self::NoAnswer => words::NO_ANSWER,
            Self::Unsupported => words::UNSUPPORTED,
            Self::AppTooOld => words::APP_TOO_OLD,
            Self::ServiceUnavailable => words::SERVICE_UNAVAILABLE,
            Self::NotChecked(_) => super::NOT_CHECKED,
            Self::TooLarge => super::TOO_LARGE,
            Self::InvalidServiceReview => words::INVALID_SERVICE_REVIEW,
            Self::Mismatch => super::MISMATCH,
            Self::Expired => super::EXPIRED,
            Self::Changed => super::CHANGED,
            Self::Proposal => return words::proposal(noun),
            Self::Unverified => words::UNVERIFIED,
            Self::Applying => words::SAVING,
            Self::NotSaved(_) => words::NOT_SAVED,
            Self::Conflict => words::CONFLICT,
            Self::LocalApproval(_, reason) => match reason {
                ApprovalEnding::Changed | ApprovalEnding::TargetChanged => words::APPROVAL_CHANGED,
                ApprovalEnding::UnableToReview => super::NOT_CHECKED,
                ApprovalEnding::NotNeeded => return words::approval_not_needed(computer),
                ApprovalEnding::LocalOnly => return words::approval_local_only(computer),
                ApprovalEnding::NotSent => words::APPROVAL_NOT_SENT,
                ApprovalEnding::OlderService => words::APPROVAL_UNSUPPORTED,
                ApprovalEnding::Refused(code) => return words::approval_refused(code, computer),
            },
        }
        .into()
    }

    /// The quiet line under it, where it has one.
    pub fn aside(&self, operation: Operation) -> Option<&'static str> {
        match self {
            Self::NoAnswer => Some(words::nothing_sent(operation)),
            Self::Applying => Some(words::SAVING_ASIDE),
            Self::NotSaved(code) => words::refused_because(code),
            _ => None,
        }
    }
}

/// Whether a new review in the same opening names the one this ended as
/// the one it replaces. Only a new review asked for with Review again does,
/// and not after the service said the review changed with no successor the
/// opening could show, was already replaced, or that a replacement didn't
/// match it: then Review again asks afresh for the same change.
fn names_replaced(ending: &Ending, code: Option<&Code>) -> bool {
    ending.act() == Some(Act::ReviewAgain)
        && !matches!(
            code,
            Some(Code::ReviewChanged | Code::ReviewReplaced | Code::ReplaceMismatch)
        )
}

/// What the dialog says over a review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// This review changed or replaced the one shown before, and this is
    /// what differs from it; empty when this opening showed no review
    /// before.
    Changed(Vec<Difference>),
    /// The approval never left this computer; the same press sends it.
    NotSent,
}

enum Stage {
    /// The request for a review is out; or, with the id, the read of the
    /// review the service said replaced the one shown.
    Checking {
        ticket: Ticket,
        replacement: Option<ReviewId>,
    },
    /// A review is shown, with the key its approval would go out under.
    Reviewing {
        reviewed: Box<Reviewed>,
        key: String,
        notice: Option<Notice>,
    },
    /// No review can be approved; `replaces` is what Review again names.
    Ended {
        ending: Ending,
        replaces: Option<ReviewId>,
        /// A refused press changed nothing; retain the person’s choices in the review.
        review_for_setup: Option<Box<Reviewed>>,
    },
    /// The approval under `key` went out; how it stands is the session's
    /// ([`Attempts`]). The opening that sent it keeps the review it
    /// approved, so the same press can be made again if it never left;
    /// an opening that only shows another's approval has none.
    Attempt {
        key: String,
        reviewed: Option<Box<Reviewed>>,
    },
}

/// The facts a press is checked against when it is handled.
#[derive(Clone, Copy, Debug)]
pub struct Now<'a> {
    /// The connection to the opening's computer while it is up: which one,
    /// so a reconnect counts as a change.
    pub connection: Option<u64>,
    /// Proof about the local link on which an approval would be sent.
    pub origin: Option<&'a AttemptOrigin>,
    pub inventory: Inventory<'a>,
}

/// What a frame drew: the approval its Install would send, when it drew
/// Install ready, and what that rested on. A press carries it to
/// [`Opened::dispatch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    opening: u64,
    revision: u64,
    tuple: Option<Tuple>,
    connection: Option<u64>,
    inventory: u64,
    origin: Option<AttemptOrigin>,
}

impl Drawn {
    /// The review, connection and installed list that this approval rests on.
    pub fn revisions(&self) -> (u64, Option<u64>, u64) {
        (self.revision, self.connection, self.inventory)
    }

    /// The approval the frame's Install would send; none when it drew no
    /// Install ready to press.
    pub fn tuple(&self) -> Option<&Tuple> {
        self.tuple.as_ref()
    }
}

/// Why a press sent nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The frame drew no Install ready to press.
    NotShown,
    /// Something changed since the frame was drawn: the review, its key,
    /// the dialog, the connection or the installed list, even if it changed
    /// back. The next frame draws what stands now.
    Stale,
    /// An approval of this package on this computer hasn't ended.
    Pending,
    /// The installed list doesn't let the change go out: the review can't
    /// be approved any more.
    Unverified,
    /// The input gate didn't let the press through.
    Gate,
}

/// A request sent under an approval's key: the approval, or the read of how
/// it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub route: String,
    pub key: String,
    pub request: Request,
}

/// The line the dialog shows in place of a review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    /// Something is under way: a spinner rather than a mark.
    pub busy: bool,
    pub label: String,
    pub aside: Option<String>,
    pub act: Option<Act>,
}

/// The box over a review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub label: String,
    /// What changed, one sentence each.
    pub facts: Vec<String>,
    pub closing: Option<&'static str>,
}

/// The button that approves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirm {
    pub words: String,
    pub enabled: bool,
    /// Why it can't be pressed, when the review itself doesn't say.
    pub held: Option<&'static str>,
}

/// What the dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub heading: String,
    /// The package and the exact version the person chose.
    pub package: String,
    pub version: String,
    pub point: Option<Point>,
    cannot_ask: bool,
    pub banner: Option<Banner>,
    /// The checked review is drawn, from [`Opened::reviewed`].
    pub review: bool,
    /// Once the choice was saved: "Version 1.0.0 is selected for your
    /// computers."
    pub saved: Option<String>,
    pub confirm: Option<Confirm>,
    /// The words of the button that closes the dialog.
    pub close: &'static str,
}

/// Which of the dialog's controls has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// None of its controls: the dialog itself.
    Surface,
    Confirm,
    /// Cancel, Close or Done.
    Close,
    /// Try again, Review again or Check status.
    Act,
    /// A disclosure of the review (Details, Source code, Compare files).
    Disclosure,
}

/// What Return does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Confirm,
    Close,
    Act(Act),
    Disclosure,
}

impl View {
    pub fn use_operator_prompt(
        &mut self,
        prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
    ) {
        if self.cannot_ask
            && let Some(point) = &mut self.point
        {
            point.label =
                crate::wire::projects::cannot_ask_words(&point.label, prompt).into_owned();
        }
    }

    /// What Return does with `focus` on the keyboard: the focused control's
    /// own action. It approves only on Install (or Update) or on the dialog
    /// itself, and only while Install can be pressed.
    pub fn on_return(&self, focus: Focus) -> Option<Press> {
        let confirm = self
            .confirm
            .as_ref()
            .is_some_and(|confirm| confirm.enabled)
            .then_some(Press::Confirm);
        match focus {
            Focus::Surface | Focus::Confirm => confirm,
            Focus::Close => Some(Press::Close),
            Focus::Act => self.point.as_ref()?.act.map(Press::Act),
            Focus::Disclosure => Some(Press::Disclosure),
        }
    }
}

/// What Esc does: before an approval goes out it cancels the dialog; after,
/// it only dismisses it. Neither sends anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Cancel,
    Dismiss,
}

/// Where the keyboard goes once the dialog closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refocus {
    /// The control that opened the dialog.
    Opener,
    /// The package's page, when that control is gone.
    PackagePage,
}

pub fn refocus(opener_shown: bool) -> Refocus {
    if opener_shown {
        Refocus::Opener
    } else {
        Refocus::PackagePage
    }
}

/// One opening of the review dialog.
pub struct Opened {
    opening: Opening,
    local_approval: Option<LocalApproval>,
    /// The kind of package the dialog names: the catalog's until a review
    /// names it.
    noun: Noun,
    stage: Stage,
    /// Moves on with every change to what the dialog shows, so a press
    /// drawn before a change never acts on what replaced it.
    revision: u64,
    /// The last review this opening showed: the one a replacement is
    /// compared with, and the one Review again names as replaced.
    last: Option<(ReviewId, Assessment)>,
    /// The person ticked or unticked something in the review shown.
    picked: bool,
}

struct LocalApproval {
    computer: Option<String>,
    origin: AttemptOrigin,
    subject: PackageRef,
    minimum: Option<Affected>,
    saved: Option<Vec<PackageRef>>,
    inventory_revision: u64,
    suspended: bool,
    waiting_for_pin: bool,
}

impl LocalApproval {
    fn replaced_by(&self, current: &AttemptOrigin) -> bool {
        self.origin.connection != current.connection
            || self.origin.epoch != current.epoch
            || matches!((&self.origin.service, &current.service), (Some(a), Some(b))
                if a.incarnation != b.incarnation)
            || matches!((&self.origin.computer, &current.computer), (Some(a), Some(b)) if a != b)
    }
}

impl Opened {
    /// Opens the dialog for `opening`, of a package the catalog calls a
    /// `noun`: with the request for its review, or, while an approval of
    /// the package on that computer hasn't ended, on that approval's status
    /// with nothing to send.
    pub fn open(opening: Opening, noun: Noun, attempts: &Attempts) -> (Self, Option<Asked>) {
        let mut opened = Self::new(opening, noun);
        if opened.opening.operation == Operation::ApproveHere {
            opened.end(unable_to_review(), false);
            return (opened, None);
        }
        if opened.shows_unresolved(attempts) {
            return (opened, None);
        }
        let request = opened.opening.prepare(None);
        let asked = opened.ask(request, None);
        (opened, Some(asked))
    }

    /// Opens a review from a complete, current local inventory. A saved
    /// result may limit it to releases that result actually selected.
    pub fn open_approval(
        opening: Opening,
        noun: Noun,
        origin: AttemptOrigin,
        computer: Option<String>,
        inventory: &Inventory<'_>,
        saved: Option<Vec<PackageRef>>,
        attempts: &Attempts,
    ) -> Option<(Self, Option<Asked>)> {
        if opening.operation != Operation::ApproveHere {
            return None;
        }
        let subject = PackageRef {
            package: opening.package.clone(),
            version: opening.version.clone(),
        };
        let mut opened = Self::new(opening, noun);
        opened.local_approval = Some(LocalApproval {
            computer,
            origin,
            subject,
            minimum: None,
            saved,
            inventory_revision: inventory.revision,
            suspended: false,
            waiting_for_pin: false,
        });
        if opened.shows_unresolved(attempts) {
            return Some((opened, None));
        }
        let asked = opened.fresh_approval(inventory)?;
        Some((opened, Some(asked)))
    }

    /// View status reopens an exact unresolved attempt, even if its release
    /// is no longer listed or its original computer is not connected.
    pub fn resume_approval(attempts: &Attempts, key: &str, opening_id: u64) -> Option<Self> {
        let attempt = attempts.get(key)?;
        if attempt.tuple.operation != Operation::ApproveHere || !attempt.state.unresolved() {
            return None;
        }
        let mut opened = Self::new(
            Opening {
                route: attempt.tuple.route.clone(),
                operation: attempt.tuple.operation,
                package: attempt.tuple.package.clone(),
                version: attempt.tuple.version.clone(),
                id: opening_id,
            },
            attempt.noun,
        );
        opened.adopt(attempt);
        Some(opened)
    }

    fn fresh_approval(&mut self, inventory: &Inventory<'_>) -> Option<Asked> {
        let local = self.local_approval.as_mut()?;
        local.origin.service.as_ref()?;
        let minimum = inventory.affected_approval(&local.subject)?;
        if local
            .saved
            .as_ref()
            .is_some_and(|saved| !minimum.within(&local.subject, saved))
        {
            return None;
        }
        local.minimum = Some(minimum);
        local.inventory_revision = inventory.revision;
        local.suspended = false;
        local.waiting_for_pin = false;
        Some(self.ask(self.opening.prepare(None), None))
    }

    fn new(opening: Opening, noun: Noun) -> Self {
        Self {
            opening,
            local_approval: None,
            noun,
            stage: Stage::Ended {
                ending: Ending::NoAnswer,
                replaces: None,
                review_for_setup: None,
            },
            revision: 0,
            last: None,
            picked: false,
        }
    }

    /// The ending after an outstanding read or attempt has been settled.
    pub fn ending(&self) -> Option<&Ending> {
        match &self.stage {
            Stage::Ended { ending, .. } => Some(ending),
            _ => None,
        }
    }

    pub fn opening(&self) -> &Opening {
        &self.opening
    }

    /// Settings can open an update before Catalog has read the installed
    /// version. Only its initial review may wait for that first read. Once
    /// shown, a review must still be retired if its inventory goes stale.
    pub fn awaits_update_review(&self) -> bool {
        self.opening.operation == Operation::Update
            && matches!(
                self.stage,
                Stage::Checking {
                    replacement: None,
                    ..
                }
            )
    }

    pub fn review_key(&self) -> Option<ReviewKey> {
        if self.opening.operation.is_fleet() {
            return Some(ReviewKey::fleet(&self.opening.route, &self.opening.package));
        }
        let local = self.local_approval.as_ref()?;
        Some(ReviewKey::ApproveHere {
            route: self.opening.route.clone(),
            subject: local.subject.clone(),
            origin: local.origin.clone(),
        })
    }

    /// The key of a sent attempt, not the key of a review awaiting approval.
    pub fn attempt_key(&self) -> Option<&str> {
        match &self.stage {
            Stage::Attempt { key, .. } => Some(key),
            _ => None,
        }
    }

    /// The review shown, while one is.
    pub fn reviewed(&self) -> Option<&Reviewed> {
        match &self.stage {
            Stage::Reviewing { reviewed, .. } => Some(reviewed),
            _ => None,
        }
    }

    /// The review whose approval this opening sent, from that press on. None
    /// in an opening that only shows an approval sent from another.
    pub fn approved(&self) -> Option<&Reviewed> {
        match &self.stage {
            Stage::Attempt { reviewed, .. } => reviewed.as_deref(),
            _ => None,
        }
    }

    /// The key of the approval shown: the one the review shown would go out
    /// under, or the one that went out.
    pub fn key(&self) -> Option<&str> {
        match &self.stage {
            Stage::Reviewing { key, .. } | Stage::Attempt { key, .. } => Some(key),
            _ => None,
        }
    }

    fn set(&mut self, stage: Stage) {
        self.stage = stage;
        self.revision += 1;
    }

    fn take(&mut self) -> Stage {
        std::mem::replace(
            &mut self.stage,
            Stage::Ended {
                ending: Ending::NoAnswer,
                replaces: None,
                review_for_setup: None,
            },
        )
    }

    /// Whether an approval of this opening's package on its computer hasn't
    /// ended; if so, the dialog shows it, taking it on from the opening
    /// that sent it when it doesn't show it already.
    fn shows_unresolved(&mut self, attempts: &Attempts) -> bool {
        if self.opening.operation == Operation::ApproveHere && self.attempt_key().is_some() {
            // A receipt or a status view stays with the attempt it names.
            return false;
        }
        let Some(attempt) = self.review_key().and_then(|key| attempts.unresolved(&key)) else {
            return false;
        };
        if !matches!(&self.stage, Stage::Attempt { key, .. } if *key == attempt.tuple.request_key) {
            self.adopt(attempt);
        }
        true
    }

    /// Shows `attempt`, an approval of this opening's package on its
    /// computer that another opening sent. The dialog takes on that
    /// approval's own change, version and kind of package, for the words it
    /// shows and for what Try again or Review again asks for once it ended:
    /// a later version opened meanwhile never takes the credit for it. It
    /// keeps its own window, connection and id, and nothing of the other
    /// opening's review: no approval to send, and no review for a new one
    /// to name as the one it replaces.
    fn adopt(&mut self, attempt: &Attempt) {
        self.opening.operation = attempt.tuple.operation;
        let alone = attempt.of_package(&self.opening.package);
        self.opening.version = alone.tuple.version.clone();
        // Several updates sent together have no one kind; the package this
        // dialog is of keeps its own.
        if attempt.moved.is_empty() {
            self.noun = attempt.noun;
        }
        if attempt.tuple.operation == Operation::ApproveHere {
            self.local_approval = attempt.origin.clone().map(|origin| LocalApproval {
                computer: attempt.computer_name.clone(),
                origin,
                subject: attempt.subject(),
                minimum: None,
                saved: attempt.saved_limit.clone(),
                inventory_revision: 0,
                suspended: false,
                waiting_for_pin: false,
            });
        }
        self.last = None;
        self.set(Stage::Attempt {
            key: attempt.tuple.request_key.clone(),
            reviewed: None,
        });
    }

    fn ask(&mut self, request: Request, replacement: Option<ReviewId>) -> Asked {
        let ticket = Ticket::next();
        self.set(Stage::Checking {
            ticket,
            replacement,
        });
        Asked {
            ticket,
            route: self.opening.route.clone(),
            request,
        }
    }

    fn show(&mut self, reviewed: Reviewed, key: String, notice: Option<Notice>) {
        self.noun = Noun::of_review(&reviewed.review().subject.kind);
        self.last = Some((
            reviewed.review().review_id.clone(),
            reviewed.assessment().clone(),
        ));
        self.set(Stage::Reviewing {
            reviewed: Box::new(reviewed),
            key,
            notice,
        });
    }

    fn end(&mut self, ending: Ending, names: bool) {
        let replaces = self
            .last
            .as_ref()
            .filter(|_| names)
            .map(|(id, _)| id.clone());
        let review_for_setup = if ending.cannot_ask()
            && let Stage::Attempt { reviewed, .. } = &mut self.stage
        {
            reviewed.take()
        } else {
            None
        };
        self.set(Stage::Ended {
            ending,
            replaces,
            review_for_setup,
        });
    }

    pub fn can_resume_after_setup(&self) -> bool {
        matches!(
            &self.stage,
            Stage::Ended {
                review_for_setup: Some(_),
                ..
            }
        )
    }

    pub fn clear_cannot_ask(&mut self, fresh_key: impl FnOnce() -> String) -> bool {
        if !self.can_resume_after_setup() {
            return false;
        }
        let Stage::Ended {
            review_for_setup: Some(reviewed),
            ..
        } = self.take()
        else {
            unreachable!();
        };
        self.set(Stage::Reviewing {
            reviewed,
            key: fresh_key(),
            notice: None,
        });
        true
    }

    /// Takes the answer to the request for a review (or for its
    /// replacement) that `ticket` names, from `answered`: the read of a
    /// replacement the service named, when it named one. An answer this
    /// opening no longer waits for is dropped.
    pub fn prepared(
        &mut self,
        answered: &Answered,
        ticket: Ticket,
        reply: Reply<Review>,
        attempts: &Attempts,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        if self.opening.operation == Operation::ApproveHere || !self.waits_for(answered, ticket) {
            return None;
        }
        let replacement = match &self.stage {
            Stage::Checking { replacement, .. } => replacement.clone(),
            _ => None,
        };
        if self.shows_unresolved(attempts) {
            return None;
        }
        // The answer to the read of a replacement by its id. The review it
        // replaced is retired already, so a new review never names it.
        let by_id = replacement.is_some();
        match reply {
            Reply::Read(review) if by_id => {
                self.replace(review, replacement.as_ref(), keys);
                None
            }
            Reply::Read(review) => {
                let reviewed = Reviewed::new(self.opening.clone(), answered, review);
                self.show(reviewed, keys(), None);
                None
            }
            // A read by id answers with the review, or says the service has
            // no such review. One that says the review changed or was
            // replaced in turn can't come from it: neither the review it
            // carries nor the one it names is read or shown.
            Reply::Refused(Refusal::ReviewChanged(_) | Refusal::ReviewReplaced(_)) if by_id => {
                self.end(Ending::Changed, false);
                None
            }
            Reply::Refused(refusal) => self.refused(refusal, Answering::Review, !by_id, keys),
            Reply::Unreadable(Failure::TooLarge) => {
                self.end(Ending::TooLarge, !by_id);
                None
            }
            Reply::Unreadable(Failure::Malformed(_)) => {
                self.end(Ending::NotChecked(Vec::new()), !by_id);
                None
            }
            Reply::NoAnswer(_) => {
                self.end(Ending::NoAnswer, false);
                None
            }
        }
    }

    fn waits_for(&self, answered: &Answered, ticket: Ticket) -> bool {
        matches!(&self.stage, Stage::Checking { ticket: out, .. } if *out == ticket)
            && answered.route == self.opening.route
            && answered.opening == self.opening.id
    }

    /// Accepts only the pending local prepare's answer. A valid review may
    /// establish more marked dependencies than the inventory could offer,
    /// but it cannot contradict any current pin, mark or known parent link.
    pub fn prepared_approval(
        &mut self,
        answered: &Answered,
        ticket: Ticket,
        reply: Reply<Review>,
        inventory: &Inventory<'_>,
        keys: &mut dyn FnMut() -> String,
    ) {
        if self.approval_suspended() || !self.waits_for(answered, ticket) {
            return;
        }
        let Some(local) = &self.local_approval else {
            return;
        };
        let Some(minimum) = &local.minimum else {
            return;
        };
        let Some(graph) = Graph::read(inventory) else {
            self.end(Ending::Unverified, false);
            return;
        };
        if graph.affected(&local.subject).as_ref() != Some(minimum) {
            self.end(changed_approval(), false);
            return;
        }
        let ending = match reply {
            Reply::Read(review) => {
                let mut reviewed = Reviewed::new(self.opening.clone(), answered, review);
                if let Some(marked) = graph.verified_marks(
                    minimum,
                    local.saved.as_deref(),
                    reviewed.review(),
                    reviewed.assessment(),
                ) {
                    reviewed.marked = marked;
                    self.show(reviewed, keys(), None);
                    return;
                }
                unable_to_review()
            }
            Reply::Refused(refusal) => {
                Ending::approval_refusal(&refusal.code(), ApprovalStage::BeforePress, true)
            }
            Reply::Unreadable(Failure::TooLarge) => Ending::TooLarge,
            Reply::Unreadable(Failure::Malformed(_)) => unable_to_review(),
            Reply::NoAnswer(_) => Ending::NoAnswer,
        };
        self.end(ending, false);
    }

    /// The refusal of a request for a review, of one of its reads, or of
    /// its approval: the read of the replacement it names, when it names
    /// one. `may_name` is false where a new review must name no review as
    /// the one it replaces.
    fn refused(
        &mut self,
        refusal: Refusal,
        answering: Answering,
        may_name: bool,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        if self.opening.operation == Operation::ApproveHere {
            let stage = match answering {
                Answering::Review => ApprovalStage::BeforePress,
                Answering::Approval => ApprovalStage::AfterPress,
            };
            self.end(
                Ending::approval_refusal(&refusal.code(), stage, false),
                false,
            );
            return None;
        }
        match refusal {
            Refusal::ReviewChanged(Ok(review)) => {
                self.replace(*review, None, keys);
                None
            }
            // A change with no successor the opening can show is a refusal
            // of this review for good, never a reason to send it again; Review
            // again asks afresh, naming nothing.
            Refusal::ReviewChanged(Err(_)) => {
                self.end(Ending::Changed, false);
                None
            }
            // Only the review the service names, read by its id and checked
            // for this opening's change; never another.
            Refusal::ReviewReplaced(Ok(id)) => {
                let request = wire::get(&id);
                Some(self.ask(request, Some(id)))
            }
            Refusal::ReviewReplaced(Err(_)) => {
                self.end(Ending::Changed, false);
                None
            }
            refusal @ (Refusal::ReviewIncomplete(_) | Refusal::Code(_)) => {
                let code = refusal.code();
                let ending = self.refusal_ending(&refusal, answering);
                let names = may_name && names_replaced(&ending, Some(&code));
                self.end(ending, names);
                None
            }
        }
    }

    /// How a refusal other than a changed or replaced review ends this
    /// opening. An incomplete review's ending names what couldn't be
    /// checked, by the names of the review this opening shows.
    fn refusal_ending(&self, refusal: &Refusal, answering: Answering) -> Ending {
        let Refusal::ReviewIncomplete(entries) = refusal else {
            return Ending::of_code(&refusal.code(), answering);
        };
        let reviewed = match &self.stage {
            Stage::Reviewing { reviewed, .. }
            | Stage::Attempt {
                reviewed: Some(reviewed),
                ..
            } => Some(reviewed),
            _ => None,
        };
        let subject = reviewed.map(|reviewed| &reviewed.review().subject);
        Ending::NotChecked(words::unchecked(entries, subject))
    }

    /// Shows `review`, which the service says changed or replaced the one
    /// shown (named `named` when it was read by its id), with what differs
    /// from that one, when it is for this opening's change. Otherwise only
    /// Review again recovers.
    fn replace(
        &mut self,
        review: Review,
        named: Option<&ReviewId>,
        keys: &mut dyn FnMut() -> String,
    ) {
        let answered = Answered {
            route: self.opening.route.clone(),
            opening: self.opening.id,
        };
        let reviewed = Reviewed::new(self.opening.clone(), &answered, review);
        let same_intent = !reviewed
            .assessment()
            .blockers
            .iter()
            .any(|blocker| matches!(blocker, Blocker::NotThisOpening(_)));
        let as_named = named.is_none_or(|id| reviewed.review().review_id == *id);
        if !(same_intent && as_named) {
            // A changed review names the one it changed in the next one;
            // a replaced one is already retired.
            self.end(Ending::Changed, named.is_none());
            return;
        }
        let found = self
            .last
            .as_ref()
            .map(|(_, before)| differences(before, reviewed.assessment()))
            .unwrap_or_default();
        self.show(reviewed, keys(), Some(Notice::Changed(found)));
    }

    /// Try again or Review again: the request for a new review, in this
    /// opening, naming the review it replaces where one ended. None where
    /// neither is offered, or while an approval of the package on this
    /// computer hasn't ended.
    pub fn again(&mut self, attempts: &Attempts) -> Option<Asked> {
        if self.opening.operation == Operation::ApproveHere {
            // A new local review needs a fresh inventory and its original
            // saved-result limit, never a retry through the fleet path.
            return None;
        }
        let Stage::Ended {
            ending, replaces, ..
        } = &self.stage
        else {
            return None;
        };
        ending.act()?;
        let replaces = replaces.clone();
        if self.shows_unresolved(attempts) {
            return None;
        }
        let request = self.opening.prepare(replaces.as_ref());
        Some(self.ask(request, None))
    }

    /// Review again on a local approval never reuses a key or a replaced
    /// review. The original saved-result limit still applies after recovery.
    pub fn again_approval(&mut self, attempts: &Attempts, now: &Now<'_>) -> Option<Asked> {
        self.ending()?.act()?;
        let current = now.origin?;
        let local = self.local_approval.as_mut()?;
        if now.connection.is_none() || !local.origin.same_computer(current) {
            return None;
        }
        local.origin = current.clone();
        if self.shows_unresolved(attempts) {
            return None;
        }
        self.fresh_approval(&now.inventory)
    }

    fn reviewing(&mut self) -> Option<&mut Reviewed> {
        match &mut self.stage {
            Stage::Reviewing { reviewed, .. } => Some(reviewed),
            _ => None,
        }
    }

    /// Ends the review shown when a read ended it, `refusal` being the
    /// service's refusal of that read, if it was refused: the read of the
    /// replacement the refusal names, when it names one.
    fn read_ended(
        &mut self,
        refusal: Option<Refusal>,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        let invalid = self.reviewed()?.invalid()?.clone();
        match refusal {
            Some(refusal @ (Refusal::ReviewChanged(_) | Refusal::ReviewReplaced(_))) => {
                self.refused(refusal, Answering::Review, true, keys)
            }
            _ => {
                let ending = match &invalid {
                    Invalid::Refused(code) if self.opening.operation == Operation::ApproveHere => {
                        Ending::approval_refusal(code, ApprovalStage::BeforePress, false)
                    }
                    _ => Ending::of_invalid(&invalid),
                };
                let code = match &invalid {
                    Invalid::Refused(code) => Some(code),
                    _ => None,
                };
                let names = names_replaced(&ending, code);
                self.end(ending, names);
                None
            }
        }
    }

    /// Opens a script's disclosure ([`Reviewed::open_script`]).
    pub fn open_script(&mut self, source_ref: &SourceRef) -> Option<Asked> {
        if self.approval_read_blocked() {
            return None;
        }
        let asked = self.reviewing()?.open_script(source_ref);
        self.read_ended(None, &mut String::new);
        asked.filter(|_| self.reviewed().is_some())
    }

    pub fn close_script(&mut self, source_ref: &SourceRef) {
        if let Some(reviewed) = self.reviewing() {
            reviewed.close_script(source_ref);
        }
    }

    pub fn retry_script(&mut self, source_ref: &SourceRef) -> Option<Asked> {
        if self.approval_read_blocked() {
            return None;
        }
        self.reviewing()?.retry_script(source_ref)
    }

    /// Takes a script range's answer ([`Reviewed::script_answered`]): the
    /// next read, or the read of a replacement the service named when its
    /// refusal ended the review.
    pub fn script_answered(
        &mut self,
        answered: &Answered,
        ticket: Ticket,
        reply: Reply<Chunk>,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        if self.approval_suspended() {
            return None;
        }
        let refusal = refusal_of(&reply);
        let next = self.reviewing()?.script_answered(answered, ticket, reply);
        self.read_ended(refusal, keys).or(next)
    }

    /// Opens a comparison's disclosure ([`Reviewed::open_comparison`]).
    pub fn open_comparison(&mut self, package: &str) -> Option<Asked> {
        self.reviewing()?.open_comparison(package)
    }

    pub fn close_comparison(&mut self, package: &str) {
        if let Some(reviewed) = self.reviewing() {
            reviewed.close_comparison(package);
        }
    }

    pub fn retry_comparison(&mut self, package: &str) -> Option<Asked> {
        self.reviewing()?.retry_comparison(package)
    }

    /// Picks or unpicks option `id` of the list `key` in the review shown.
    /// Nothing is sent; the review stays. Only what Install would approve
    /// changes, so a press drawn before is refused as stale. A key belongs
    /// to exactly one approval, so when the approval under the review's key
    /// was pressed already but never left this computer, the new picks get
    /// a new key.
    pub fn toggle_pick(
        &mut self,
        list: &str,
        id: &str,
        attempts: &Attempts,
        keys: &mut dyn FnMut() -> String,
    ) -> bool {
        let Stage::Reviewing { reviewed, key, .. } = &mut self.stage else {
            return false;
        };
        if !reviewed.toggle_pick(list, id) {
            return false;
        }
        if attempts.get(key).is_some() {
            *key = keys();
        }
        self.revision += 1;
        self.picked = true;
        true
    }

    /// Whether the review waits with what the person ticked in it. Once an
    /// approval goes out with that, or the review ends, it doesn't.
    pub fn holds_picks(&self) -> bool {
        self.picked && matches!(self.stage, Stage::Reviewing { .. })
    }

    /// Allows the new access of the flow `package`, or takes that back
    /// ([`Reviewed::toggle_access`]), under the rules of
    /// [`Self::toggle_pick`].
    pub fn toggle_access(
        &mut self,
        package: &str,
        attempts: &Attempts,
        keys: &mut dyn FnMut() -> String,
    ) -> bool {
        let Stage::Reviewing { reviewed, key, .. } = &mut self.stage else {
            return false;
        };
        if !reviewed.toggle_access(package) {
            return false;
        }
        if attempts.get(key).is_some() {
            *key = keys();
        }
        self.revision += 1;
        self.picked = true;
        true
    }

    /// Takes a comparison's answer ([`Reviewed::comparison_answered`]): the
    /// read of a replacement the service named when its refusal ended the
    /// review.
    pub fn comparison_answered(
        &mut self,
        answered: &Answered,
        ticket: Ticket,
        reply: Reply<Comparison>,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        let refusal = refusal_of(&reply);
        self.reviewing()?
            .comparison_answered(answered, ticket, reply);
        self.read_ended(refusal, keys)
    }

    /// The version an update moves the package from, as the review's own
    /// row of it says; none for an add.
    fn moved_from<'a>(&self, reviewed: &'a Reviewed) -> Option<&'a str> {
        match reviewed
            .assessment()
            .line(&self.opening.package)?
            .change
            .as_ref()?
        {
            FleetChange::Updated { from } => Some(from),
            _ => None,
        }
    }

    fn installed_allows(&self, reviewed: &Reviewed, inventory: &Inventory<'_>) -> bool {
        if let Some(local) = &self.local_approval {
            let Some(minimum) = &local.minimum else {
                return false;
            };
            return Graph::read(inventory).is_some_and(|graph| {
                graph.affected(&local.subject).as_ref() == Some(minimum)
                    && graph
                        .verified_marks(
                            minimum,
                            local.saved.as_deref(),
                            reviewed.review(),
                            reviewed.assessment(),
                        )
                        .is_some_and(|marked| marked == reviewed.marked())
            });
        }
        inventory.allows(
            self.opening.operation,
            &self.opening.package,
            self.moved_from(reviewed),
        )
    }

    /// The poll step: follows what changed outside the dialog. An approval
    /// of the package on this computer that hasn't ended, from any window,
    /// is what the dialog shows. A review whose change the installed list
    /// no longer lets go out can't be approved any more. An approval that
    /// ended moves the dialog on, and may ask for the review that replaced
    /// the one approved.
    pub fn poll(
        &mut self,
        attempts: &Attempts,
        now: &Now<'_>,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        if self.shows_unresolved(attempts) {
            return None;
        }
        if self.opening.operation == Operation::ApproveHere && self.attempt_key().is_none() {
            self.check_local_review(now);
            return None;
        }
        match &self.stage {
            Stage::Reviewing { reviewed, .. }
                if reviewed.assessment().approvable()
                    && !self.installed_allows(reviewed, &now.inventory) =>
            {
                self.end(Ending::Unverified, true);
                None
            }
            Stage::Attempt { key, .. } => {
                let attempt = attempts.get(key);
                if let Some(local) = &mut self.local_approval
                    && let Some(origin) = attempt.and_then(|attempt| attempt.origin.as_ref())
                    && local.origin != *origin
                {
                    local.origin = origin.clone();
                }
                let state = attempt.map(|attempt| attempt.state.clone());
                self.approval_ended(state, keys)
            }
            _ => None,
        }
    }

    fn check_local_review(&mut self, now: &Now<'_>) {
        let Some(local) = &self.local_approval else {
            return;
        };
        let reviewed = match &self.stage {
            Stage::Checking { .. } => None,
            Stage::Reviewing { reviewed, .. } => Some(reviewed.as_ref()),
            Stage::Ended { .. } | Stage::Attempt { .. } => return,
        };
        if now.origin.is_none_or(|current| local.replaced_by(current)) {
            self.end(target_changed(), false);
            return;
        }
        let Some(graph) = Graph::read(&now.inventory) else {
            return;
        };
        // Retire the pending prepare as soon as its offer changes, even
        // if the old pins and marks return before its answer arrives.
        let same = match reviewed {
            Some(reviewed) => self.installed_allows(reviewed, &now.inventory),
            None => graph.affected(&local.subject) == local.minimum,
        };
        if !same {
            self.end(changed_approval(), false);
        }
    }

    fn approval_suspended(&self) -> bool {
        self.local_approval
            .as_ref()
            .is_some_and(|local| local.suspended)
    }

    fn approval_read_blocked(&self) -> bool {
        self.local_approval
            .as_ref()
            .is_some_and(|local| local.suspended || local.waiting_for_pin)
    }

    /// A different service cannot continue an open approval review. A sent
    /// attempt is not a review and still needs its own outcome.
    pub fn approval_service_changed(&mut self) {
        self.approval_target_changed();
    }

    /// Retires a review of an approval not sent yet whose computer or
    /// connection isn't the one it was prepared on: its link or service was
    /// replaced, or the computer now goes by a name other than the one the
    /// review shows. The review stays retired even if the name or link comes
    /// back; only a new review can be approved. An approval already sent
    /// keeps its own computer and its status reads.
    pub fn approval_target_changed(&mut self) {
        if self.local_approval.is_some()
            && matches!(self.stage, Stage::Checking { .. } | Stage::Reviewing { .. })
        {
            self.end(target_changed(), false);
        }
    }

    /// Retire pending read tickets when the inventory may have changed. If a fresh
    /// read proves the same review, resume each pending read at its exact
    /// offset with a new ticket. No write can be reissued here.
    pub fn poll_approval_reads(
        &mut self,
        now: &Now<'_>,
        failed: bool,
        refusal: Option<installed_watch::Refusal>,
        can_read: bool,
    ) -> Vec<Asked> {
        let Some(local) = &self.local_approval else {
            return Vec::new();
        };
        if !matches!(self.stage, Stage::Checking { .. } | Stage::Reviewing { .. }) {
            return Vec::new();
        }
        let Some(current) = now.origin.filter(|current| !local.replaced_by(current)) else {
            self.approval_service_changed();
            return Vec::new();
        };
        if let Some(refusal) = refusal {
            let code = match refusal {
                installed_watch::Refusal::NotOffered => Code::UnknownMethod,
                installed_watch::Refusal::Denied => Code::CallerForbidden { local_only: false },
            };
            self.end(
                Ending::approval_refusal(&code, ApprovalStage::BeforePress, true),
                false,
            );
            return Vec::new();
        }
        if failed {
            self.end(Ending::Unverified, false);
            return Vec::new();
        }

        let fresh = now.inventory.current_rows().is_some();
        let superseded = local.suspended
            || local.inventory_revision != now.inventory.revision
            || !local.origin.uninterrupted_with(current);
        if fresh {
            self.check_local_review(now);
            if self.ending().is_some() {
                return Vec::new();
            }
        }
        let local = self.local_approval.as_mut().expect("local review");
        if local.waiting_for_pin == can_read {
            // A paused module list blocks a gesture but need not retire a
            // read while the inventory is current and its watch has run
            // without interruption.
            local.waiting_for_pin = !can_read;
            self.revision += 1;
        }
        if !fresh || current.service.is_none() || (superseded && !can_read) {
            if !local.suspended {
                local.suspended = true;
                self.revision += 1;
            }
            return Vec::new();
        }
        local.origin.service.clone_from(&current.service);
        if current.computer.is_some() {
            local.origin.computer.clone_from(&current.computer);
        }
        if !superseded {
            return Vec::new();
        }
        local.suspended = false;
        local.inventory_revision = now.inventory.revision;
        self.revision += 1;
        match &mut self.stage {
            Stage::Checking { .. } => vec![self.ask(self.opening.prepare(None), None)],
            Stage::Reviewing { reviewed, .. } => reviewed.resume_source_reads(),
            Stage::Ended { .. } | Stage::Attempt { .. } => Vec::new(),
        }
    }

    fn approval_ended(
        &mut self,
        state: Option<State>,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        let sent_here = matches!(
            &self.stage,
            Stage::Attempt {
                reviewed: Some(_),
                ..
            }
        );
        match state? {
            State::Refused(refusal) if self.opening.operation == Operation::ApproveHere => {
                self.end(
                    Ending::approval_refusal(&refusal.code(), ApprovalStage::AfterPress, false),
                    false,
                );
                None
            }
            // Only the opening that sent the approval follows a review that
            // changed or replaced the one approved. An opening that only
            // shows the approval takes no review, and no right to approve
            // one, from it: it asks for a fresh review instead.
            State::Refused(Refusal::ReviewChanged(_) | Refusal::ReviewReplaced(_))
                if !sent_here =>
            {
                self.end(Ending::Changed, false);
                None
            }
            State::Refused(refusal) => self.refused(refusal, Answering::Approval, true, keys),
            State::StatusRefused(code) => {
                let ending = self.status_refused(&code);
                let names = names_replaced(&ending, Some(&code));
                self.end(ending, names);
                None
            }
            // The service has no record of it, and perhaps none of the
            // review either: Review again asks afresh for the same change.
            State::NeverArrived => {
                self.end(self.never_arrived(), false);
                None
            }
            State::Conflict => {
                self.end(Ending::Conflict, false);
                None
            }
            State::NotSent => {
                if self.opening.operation == Operation::ApproveHere {
                    self.end(self.not_sent(), false);
                    return None;
                }
                match self.take() {
                    Stage::Attempt {
                        key,
                        reviewed: Some(reviewed),
                    } => self.set(Stage::Reviewing {
                        reviewed,
                        key,
                        notice: Some(Notice::NotSent),
                    }),
                    _ => self.end(Ending::NoAnswer, false),
                }
                None
            }
            State::Sent
            | State::Applying
            | State::Lost
            | State::Checking
            | State::Applied { .. } => None,
        }
    }

    fn status_refused(&self, code: &Code) -> Ending {
        if self.opening.operation == Operation::ApproveHere {
            Ending::approval_refusal(code, ApprovalStage::AfterPress, false)
        } else {
            Ending::NotSaved(code.clone())
        }
    }

    /// How an approval ends that never reached the service.
    fn never_arrived(&self) -> Ending {
        if self.opening.operation == Operation::ApproveHere {
            self.not_sent()
        } else {
            Ending::NotSaved(Code::Unrecognized("unknown".into()))
        }
    }

    fn not_sent(&self) -> Ending {
        if self.opening.operation == Operation::ApproveHere {
            Ending::LocalApproval(ApprovalStage::AfterPress, ApprovalEnding::NotSent)
        } else {
            Ending::NoAnswer
        }
    }

    /// The approval the review shown would send now, before the facts of
    /// the moment are checked.
    fn tuple(&self) -> Option<Tuple> {
        let Stage::Reviewing { reviewed, key, .. } = &self.stage else {
            return None;
        };
        let approval = if self.opening.operation.is_fleet() {
            reviewed.approval()?
        } else {
            reviewed.approval_here()?
        };
        Some(Tuple {
            route: approval.route,
            operation: self.opening.operation,
            package: self.opening.package.clone(),
            version: self.opening.version.clone(),
            review_id: approval.review_id,
            review_digest: approval.review_digest,
            selections: approval
                .selections
                .map_or_else(Selections::none, Selections::picked),
            request_key: key.clone(),
        })
    }

    fn same_local_service(&self, now: &Now<'_>) -> bool {
        self.local_approval
            .as_ref()
            .zip(now.origin)
            .is_some_and(|(local, current)| {
                !local.suspended
                    && !local.waiting_for_pin
                    && local.origin.uninterrupted_with(current)
            })
    }

    fn blocker<'a>(
        &self,
        attempts: &'a Attempts,
        tuple: &Tuple,
        now: &Now<'_>,
    ) -> Option<&'a Attempt> {
        let reviewed = self.reviewed()?;
        attempts.blocker(tuple, now.origin, |name| {
            if tuple.operation.is_fleet() {
                reviewed
                    .review()
                    .packages
                    .iter()
                    .any(|row| row.name == name)
            } else {
                reviewed
                    .marked()
                    .iter()
                    .any(|release| release.package == name)
            }
        })
    }

    /// The pending attempt overlapping the review; never adopted unless
    /// it matches the opening's own identity.
    pub fn blocking_attempt<'a>(
        &self,
        attempts: &'a Attempts,
        now: &Now<'_>,
    ) -> Option<&'a Attempt> {
        self.blocker(attempts, &self.tuple()?, now)
    }

    /// The approval Install sends when pressed now, or why it can't be
    /// pressed, when the review itself doesn't say.
    fn ready(&self, attempts: &Attempts, now: &Now<'_>) -> Result<Tuple, Option<&'static str>> {
        let tuple = self.tuple().ok_or(None)?;
        if now.connection.is_none()
            || (!tuple.operation.is_fleet() && !self.same_local_service(now))
            || self.blocker(attempts, &tuple, now).is_some()
        {
            return Err(None);
        }
        match self.reviewed() {
            Some(reviewed) if self.installed_allows(reviewed, &now.inventory) => Ok(tuple),
            _ => Err(Some(words::UNVERIFIED)),
        }
    }

    /// What a frame drawn now draws, for its press to carry.
    pub fn drawn(&self, attempts: &Attempts, now: &Now<'_>) -> Drawn {
        Drawn {
            opening: self.opening.id,
            revision: self.revision,
            tuple: self.ready(attempts, now).ok(),
            connection: now.connection,
            inventory: now.inventory.revision,
            origin: if self.opening.operation == Operation::ApproveHere {
                now.origin.cloned()
            } else {
                None
            },
        }
    }

    /// The operation of the approval `drawn` drew, while a press on it could
    /// go out now; why not otherwise. It changes nothing.
    pub fn stands(
        &self,
        drawn: &Drawn,
        now: &Now<'_>,
        attempts: &Attempts,
    ) -> Result<gate::Operation, Held> {
        let shown = drawn.tuple.as_ref().ok_or(Held::NotShown)?;
        if drawn.opening != self.opening.id
            || drawn.revision != self.revision
            || self.tuple().as_ref() != Some(shown)
            || now.connection.is_none()
            || now.connection != drawn.connection
            || (!shown.operation.is_fleet()
                && (drawn.origin.as_ref() != now.origin || !self.same_local_service(now)))
        {
            return Err(Held::Stale);
        }
        if self.blocker(attempts, shown, now).is_some() {
            return Err(Held::Pending);
        }
        let reviewed = self.reviewed().ok_or(Held::Stale)?;
        if !self.installed_allows(reviewed, &now.inventory) {
            return Err(Held::Unverified);
        }
        if now.inventory.revision != drawn.inventory {
            return Err(Held::Stale);
        }
        Ok(shown.operation())
    }

    /// Install (or Update): sends exactly the approval `drawn` drew, once,
    /// when nothing it rested on has changed, the computer's installed
    /// list lets its change go out, and the input gate lets the press
    /// through (`allows`, given the operation it must authorize). Anything
    /// else sends nothing. A list that doesn't let the change go out ends
    /// the review: only a new one can be approved.
    pub fn dispatch(
        &mut self,
        drawn: &Drawn,
        now: &Now<'_>,
        attempts: &mut Attempts,
        allows: impl FnOnce(&gate::Operation) -> bool,
    ) -> Result<Sent, Held> {
        let shown = drawn.tuple.as_ref().ok_or(Held::NotShown)?;
        if let Err(why) = self.stands(drawn, now, attempts) {
            if why == Held::Unverified {
                if shown.operation.is_fleet() {
                    self.end(Ending::Unverified, true);
                } else {
                    self.check_local_review(now);
                }
            }
            return Err(why);
        }
        let reviewed = self.reviewed().ok_or(Held::Stale)?;
        if !allows(&shown.operation()) {
            return Err(Held::Gate);
        }
        let attempt = Attempt::submitting(
            shown.clone(),
            reviewed,
            self.noun,
            now.origin.cloned(),
            self.local_approval
                .as_ref()
                .and_then(|local| local.computer.clone()),
            self.local_approval
                .as_ref()
                .and_then(|local| local.saved.clone()),
        );
        if !attempts.bind(attempt) {
            return Err(Held::Stale);
        }
        let Stage::Reviewing { reviewed, key, .. } = self.take() else {
            unreachable!("a review is shown");
        };
        self.set(Stage::Attempt {
            key,
            reviewed: Some(reviewed),
        });
        Ok(Sent {
            route: shown.route.clone(),
            key: shown.request_key.clone(),
            request: shown.request(),
        })
    }

    /// Check status: the read of how the approval shown ended, by its own
    /// key, when its ending isn't known.
    pub fn check_status(&self, attempts: &mut Attempts) -> Option<Sent> {
        self.check_status_on(attempts, None)
    }

    pub fn check_status_on(
        &self,
        attempts: &mut Attempts,
        origin: Option<&AttemptOrigin>,
    ) -> Option<Sent> {
        let Stage::Attempt { key, .. } = &self.stage else {
            return None;
        };
        let (route, request) = attempts.check_status_on(key, origin)?;
        Some(Sent {
            route,
            key: key.clone(),
            request,
        })
    }

    /// What Esc does now.
    pub fn escape(&self) -> Leave {
        match &self.stage {
            Stage::Attempt { .. } => Leave::Dismiss,
            Stage::Ended { .. } if self.opening.operation == Operation::ApproveHere => {
                Leave::Dismiss
            }
            Stage::Ended { ending, .. } if ending.after_approval() => Leave::Dismiss,
            _ => Leave::Cancel,
        }
    }

    /// What the dialog shows now.
    pub fn view(&self, attempts: &Attempts, now: &Now<'_>) -> View {
        let operation = self.opening.operation;
        let local = operation == Operation::ApproveHere;
        let computer = self.computer();
        let heading = |after_press| words::approval_heading(computer, after_press);
        let confirmation = || {
            if local {
                words::approve_on(computer)
            } else {
                words::confirm(operation, &self.opening.version)
            }
        };
        let mut view = View {
            heading: if local {
                heading(false)
            } else {
                words::opening_heading(operation).into()
            },
            package: self.opening.package.clone(),
            version: self.opening.version.clone(),
            point: None,
            cannot_ask: false,
            banner: None,
            review: false,
            saved: None,
            confirm: Some(Confirm {
                words: confirmation(),
                enabled: false,
                held: None,
            }),
            close: words::CANCEL,
        };
        match &self.stage {
            Stage::Checking { .. } => {
                view.point = Some(Point {
                    busy: true,
                    label: if local {
                        words::APPROVAL_CHECKING_VERSION.into()
                    } else {
                        words::checking(self.noun)
                    },
                    aside: (!local).then(|| words::nothing_yet(operation).into()),
                    act: None,
                });
            }
            Stage::Reviewing { notice, .. } => {
                view.heading = if local {
                    heading(false)
                } else {
                    words::review_heading(operation, self.noun)
                };
                view.review = true;
                view.banner = notice.as_ref().map(|notice| self.banner(notice));
                if self.approval_suspended() {
                    view.point = Some(Point {
                        busy: true,
                        label: words::APPROVAL_CHECKING_VERSION.into(),
                        aside: None,
                        act: None,
                    });
                }
                let ready = self.ready(attempts, now);
                view.confirm = Some(Confirm {
                    words: confirmation(),
                    enabled: ready.is_ok(),
                    held: ready.err().flatten(),
                });
            }
            Stage::Ended { ending, .. } => {
                self.ended(ending, &mut view);
                if local
                    && *ending == Ending::Unverified
                    && now.inventory.current_rows().is_none()
                    && let Some(point) = &mut view.point
                {
                    point.act = None;
                }
            }
            Stage::Attempt { key, .. } => {
                view.heading = if local {
                    heading(true)
                } else {
                    words::attempt_heading(operation).into()
                };
                view.confirm = None;
                view.close = words::CLOSE;
                let attempt = attempts.get(key);
                if let Some(attempt) = attempt.filter(|_| local) {
                    self.view_local_attempt(attempt, now, &mut view);
                    return view;
                }
                let state = attempt.map(|attempt| &attempt.state);
                let pending = |act| Point {
                    busy: true,
                    label: words::SAVING.into(),
                    aside: Some(words::SAVING_ASIDE.into()),
                    act,
                };
                let lost = |busy, act| Point {
                    busy,
                    label: words::LOST.into(),
                    aside: Some(words::LOST_ASIDE.into()),
                    act,
                };
                match state {
                    Some(State::Sent) => view.point = Some(pending(None)),
                    Some(State::Applying) => view.point = Some(pending(Some(Act::CheckStatus))),
                    Some(State::Lost) | None => {
                        view.point = Some(lost(false, Some(Act::CheckStatus)))
                    }
                    Some(State::Checking) => view.point = Some(lost(true, None)),
                    Some(State::Applied { .. }) => {
                        view.saved = Some(words::selected(&self.opening.version));
                        view.close = words::DONE;
                    }
                    // Until the next poll step moves the dialog on, the
                    // ending is shown as it will be.
                    Some(State::Refused(refusal)) => self.ended(
                        &if local {
                            self.status_refused(&refusal.code())
                        } else {
                            self.refusal_ending(refusal, Answering::Approval)
                        },
                        &mut view,
                    ),
                    Some(State::StatusRefused(code)) => {
                        self.ended(&self.status_refused(code), &mut view)
                    }
                    Some(State::NeverArrived) => self.ended(&self.never_arrived(), &mut view),
                    Some(State::Conflict) => self.ended(&Ending::Conflict, &mut view),
                    Some(State::NotSent) => self.ended(&self.not_sent(), &mut view),
                }
            }
        }
        view
    }

    fn view_local_attempt(&self, attempt: &Attempt, now: &Now<'_>, view: &mut View) {
        let computer = attempt
            .computer_name
            .as_deref()
            .unwrap_or(words::THIS_COMPUTER);
        let verified = now.connection.is_some() && attempt.is_on(now.origin);
        view.heading = words::approval_heading(computer, true);
        let status = verified.then_some(Act::CheckStatus);
        let (busy, label, aside, act) = match &attempt.state {
            State::Sent => (true, words::approval_sent(computer), None, None),
            State::Applying if verified => (true, words::approval_applying(computer), None, status),
            State::Checking => (true, words::approval_checking(computer), None, None),
            // The computer hasn't said how the approval ended: only its
            // status is read, by the approval's own key, never the approval
            // sent again.
            State::Lost | State::Applying => (
                false,
                words::approval_unconfirmed(computer),
                Some(if verified {
                    words::APPROVAL_STATUS_ASIDE.into()
                } else {
                    words::approval_status_aside(computer, false)
                }),
                status,
            ),
            State::Applied { .. } => {
                let computer = attempt.receipt_computer(now.origin);
                view.heading = words::approval_heading(computer, true);
                view.saved = Some(words::approved_here(computer, &attempt.marked));
                view.close = words::DONE;
                return;
            }
            State::Refused(refusal) => {
                return self.ended(&self.status_refused(&refusal.code()), view);
            }
            State::StatusRefused(code) => return self.ended(&self.status_refused(code), view),
            State::NeverArrived => return self.ended(&self.never_arrived(), view),
            State::Conflict => return self.ended(&Ending::Conflict, view),
            State::NotSent => return self.ended(&self.not_sent(), view),
        };
        view.point = Some(Point {
            busy,
            label,
            aside,
            act,
        });
    }

    fn ended(&self, ending: &Ending, view: &mut View) {
        let operation = self.opening.operation;
        view.cannot_ask = matches!(
            ending,
            Ending::LocalApproval(
                _,
                ApprovalEnding::Refused(Code::OperatorPresenceUnavailable)
            )
        );
        view.point = Some(Point {
            busy: *ending == Ending::Applying,
            label: ending.label_on(self.noun, self.computer()),
            aside: match ending {
                Ending::NoAnswer if operation == Operation::ApproveHere => None,
                // The review named one computer; so does what it says once
                // that computer's list moved on.
                Ending::LocalApproval(_, ApprovalEnding::Changed) => {
                    Some(words::approval_changed_aside(self.computer()))
                }
                Ending::LocalApproval(_, ApprovalEnding::TargetChanged) => {
                    Some(words::APPROVAL_TARGET_CHANGED_ASIDE.into())
                }
                // What couldn't be checked, one package to a line.
                Ending::NotChecked(lines) if !lines.is_empty() => Some(lines.join("\n")),
                _ => ending.aside(operation).map(str::to_owned),
            },
            act: ending.act(),
        });
        if operation == Operation::ApproveHere {
            view.heading = words::approval_heading(self.computer(), ending.after_approval());
            view.confirm = None;
            view.close = words::CLOSE;
        } else if ending.after_approval() {
            view.heading = words::attempt_heading(operation).into();
            view.confirm = None;
            view.close = words::CLOSE;
        } else {
            view.heading = words::opening_heading(operation).into();
            view.confirm = Some(Confirm {
                words: words::confirm(operation, &self.opening.version),
                enabled: false,
                held: None,
            });
            view.close = words::CANCEL;
        }
    }

    fn computer(&self) -> &str {
        self.local_approval
            .as_ref()
            .and_then(|local| local.computer.as_deref())
            .unwrap_or(words::THIS_COMPUTER)
    }

    fn banner(&self, notice: &Notice) -> Banner {
        match notice {
            Notice::Changed(found) => Banner {
                label: super::CHANGED.into(),
                facts: found.iter().map(Difference::words).collect(),
                closing: Some(words::REVISED),
            },
            Notice::NotSent => Banner {
                label: words::nothing_sent(self.opening.operation).into(),
                facts: Vec::new(),
                closing: None,
            },
        }
    }
}

fn unable_to_review() -> Ending {
    Ending::LocalApproval(ApprovalStage::BeforePress, ApprovalEnding::UnableToReview)
}

fn target_changed() -> Ending {
    Ending::LocalApproval(ApprovalStage::BeforePress, ApprovalEnding::TargetChanged)
}

fn changed_approval() -> Ending {
    Ending::LocalApproval(ApprovalStage::BeforePress, ApprovalEnding::Changed)
}

/// The refusal in `reply`, kept apart before the reply is taken, so the
/// review it names can be followed.
fn refusal_of<T>(reply: &Reply<T>) -> Option<Refusal> {
    match reply {
        Reply::Refused(refusal) => Some(refusal.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
