//! The review of a Settings module's draft, drawn in the window whose press
//! of Review… began it. It shows each change the daemon's plan makes, what
//! is saved now beside what the draft would save, with lists written out
//! whole, where each value comes from, where and when each change applies
//! and the projects the plan names; each setting's exact path shows behind
//! a disclosure. The window checks that Apply was pressed for the plan
//! shown and authorizes one approval. A module edit can ask for confirmation
//! on this computer. Changes to the daemon itself can also go to a phone.
//!
//! After the saved settings changed under a review, the same dialog compares
//! the settings saved now with the draft; its Revise draft… moves the draft
//! onto exactly that read and goes back to editing, and plans and sends
//! nothing.
//!
//! The dialog holds only which review or comparison it was opened for. The
//! plan, the draft and the read stay in the one shared review
//! (`Driver::level_review`), so a dialog never keeps a copy that could
//! outlive them. Back to editing, Escape, the close button, another dialog
//! taking its place or its window closing gives back the unsent review or
//! the comparison it showed, and the draft stays.

use alfonso_core::gate::Operation;
use alfonso_core::panes::settings::review::{
    self as rules, Change, CompareId, CompareState, Owner, PlanId, Revision, Side,
};
use alfonso_core::panes::settings::words;
use alfonso_core::phrases::Sentences as _;
use alfonso_core::wire::settings::{DraftKey, Level};
use rune::{Color, Cursor, El, TextStyle, Tx, col, row};

use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::panes::settings::review as foot;
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{Size, Waiting, waiting_face};
use crate::ui::icon;
use crate::ui::scale::{
    CAPTION, CODE_SMALL, HEADING, LABEL, META, RADIUS_CARD, S2, S4, S8, S12, S16,
    SETTINGS_DIALOG_WIDTH, TEXT, TITLE,
};

/// Apply, while the plan it approves can be approved.
pub(crate) const APPLY: &str = "settings-approve";
/// Apply while nothing can be approved yet, or any more.
const APPLY_WAITING: &str = "settings-review-apply-waiting";
/// Back to editing.
pub(crate) const BACK: &str = "settings-cancel";
/// Revise draft…, in the comparison.
pub(crate) const REVISE: &str = "settings-review-revise";
/// Revise draft… while the read it would adopt isn't in.
const REVISE_WAITING: &str = "settings-review-revise-waiting";
/// Read again, in a comparison whose read failed.
pub(crate) const READ_AGAIN: &str = "settings-review-read-again";
/// The disclosure that shows and hides each change's exact path.
pub(crate) const EXACT: &str = "settings-review-exact";
/// The changes the plan makes, under the dialog's head.
pub(crate) const CARD: &str = "settings-review-card";
/// The line that says what the dialog waits for, which holds the keyboard
/// while the plan is made.
pub(crate) const STATUS: &str = "settings-review-status";
const APPLY_WAKE: rune::WakeKey = rune::WakeKey::new(0x5345_5452_4150_504c);

/// What a review dialog was opened for: the review its window began, or
/// the comparison its window opened after the saved settings changed. Each
/// press in the dialog names it, so a press made in a dialog of an earlier
/// review, or in another window's, acts on nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Shows {
    Review(PlanId),
    Compare(CompareId),
}

impl Shows {
    fn key(&self) -> &DraftKey {
        match self {
            Self::Review(plan) => &plan.key,
            Self::Compare(id) => &id.key,
        }
    }

    fn owner(&self) -> Owner {
        match self {
            Self::Review(plan) => plan.owner,
            Self::Compare(id) => id.owner,
        }
    }

    /// Whether the comparison `id` is this dialog's: the one it opened, or
    /// for a review, the comparison its review became once Subconscious
    /// refused it for saved settings that changed.
    fn compares(&self, id: &CompareId) -> bool {
        match self {
            Self::Review(plan) => id.key == plan.key && id.owner == plan.owner,
            Self::Compare(opened) => opened == id,
        }
    }
}

/// A review dialog over one window's Settings pane.
pub struct Opened {
    pub(crate) shows: Shows,
    /// The Settings pane under the dialog.
    pane: u64,
    /// Whether each change's exact path in the module's settings shows.
    exact: bool,
    apply_feedback: Waiting,
}

/// Shows the exact setting paths in the scene's open Settings review.
pub(crate) fn scene_show_exact(s: &mut App) {
    let Some(Dialog::SettingsReview(opened)) = &mut *s.windows.scene_mut().dialog else {
        panic!("the scene needs an open Settings review")
    };
    opened.exact = true;
}

/// Opens window `which`'s review of `key`'s draft over its Settings pane
/// `pane`: the review the window has under way, or its comparison with the
/// settings saved now. Says what it opened; nothing opens when neither is
/// this window's.
pub(crate) fn open(s: &mut App, which: impl Which, pane: u64, key: &DraftKey) -> Option<Shows> {
    if crate::panes::analytics::budget_shared::restore::reserved(s, key) {
        return None;
    }
    let window = s.windows.id_of(which);
    let owner = Driver::owner(s, window);
    let review = Driver::level_review(&s.data);
    let reads = Driver::level_reads(&s.data);
    let state = &s.data.settings;
    let shows = review
        .card(state, reads, key, owner)
        .map(|card| card.id)
        .or_else(|| {
            review
                .unsent()
                .filter(|plan| plan.key == *key && plan.owner == owner)
                .cloned()
        })
        .map(Shows::Review)
        .or_else(|| {
            review
                .comparison(state, reads, key, owner)
                .map(|comparison| Shows::Compare(comparison.id))
        })?;
    s.open_dialog(
        window,
        Dialog::SettingsReview(Box::new(Opened {
            shows: shows.clone(),
            pane,
            exact: false,
            apply_feedback: Waiting::Ready,
        })),
    );
    if !holds(s, window, &shows) {
        return None;
    }
    if !s.panes.settings.review_dialogs.contains(&shows) {
        s.panes.settings.review_dialogs.push(shows.clone());
    }
    Some(shows)
}

/// Whether window `which` holds a review dialog of `key`'s draft, on top or
/// under another dialog.
pub(crate) fn held(s: &App, which: impl Which, key: &DraftKey) -> bool {
    dialogs(s, s.windows.id_of(which)).any(|opened| opened.shows.key() == key)
}

/// Window `window`'s review dialogs, on top or under another dialog.
fn dialogs(s: &App, window: WindowId) -> impl Iterator<Item = &Opened> {
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::SettingsReview(opened) => Some(&**opened),
            _ => None,
        })
}

fn holds(s: &App, window: WindowId, shows: &Shows) -> bool {
    dialogs(s, window).any(|opened| opened.shows == *shows)
}

/// Whether window `which`'s top dialog is the review dialog opened for
/// `shows`: its presses act only then, never from under another dialog.
fn on_top(s: &App, which: impl Which, shows: &Shows) -> bool {
    matches!(
        &*s.windows.get(which).dialog,
        Some(Dialog::SettingsReview(opened)) if opened.shows == *shows
    )
}

fn begin_feedback(s: &mut App, shows: &Shows, tx: &mut Tx) {
    if !Driver::level_review(&s.data).locked(shows.key()) {
        return;
    }
    let now = crate::gate::now(s);
    if let Some(Dialog::SettingsReview(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog
        && opened.shows == *shows
    {
        opened.apply_feedback = Waiting::start(now);
        opened.apply_feedback.wake(now, APPLY_WAKE, tx);
    }
}

pub(super) fn poll_feedback(s: &mut App, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let dialog = &s.windows.get(tx.window_key()).dialog;
    let mut changed = false;
    let mut feedback = Waiting::Ready;
    if let Some(Dialog::SettingsReview(opened)) = &**dialog {
        let current = opened.apply_feedback;
        if Driver::level_review(&s.data).locked(opened.shows.key())
            && compared(s, &opened.shows).is_none()
        {
            feedback = current.advance(now);
        }
        if feedback != current
            && let Some(Dialog::SettingsReview(opened)) =
                &mut *s.windows.get_mut(tx.window_key()).dialog
        {
            opened.apply_feedback = feedback;
            changed = true;
        }
    }
    feedback.wake(now, APPLY_WAKE, tx);
    changed
}

/// Gives back what each review dialog showed once it is gone from the
/// window that opened it, however it went: closed, replaced by another
/// dialog or its window closed. Its review, while unsent, ends, and its
/// comparison closes; the draft stays, and a sent approval is left to
/// finish. A dialog still open, on top or covered, keeps what it shows.
/// Says whether anything changed.
pub(crate) fn reconcile(s: &mut App) -> bool {
    if s.panes.settings.review_dialogs.is_empty() {
        return false;
    }
    let gone: Vec<Shows> = s
        .panes
        .settings
        .review_dialogs
        .iter()
        .filter(|shows| {
            s.windows
                .numbered_id(shows.owner().0)
                .is_none_or(|window| !holds(s, window, shows))
        })
        .cloned()
        .collect();
    if gone.is_empty() {
        return false;
    }
    s.panes
        .settings
        .review_dialogs
        .retain(|shows| !gone.contains(shows));
    for shows in &gone {
        let window = s.windows.numbered_id(shows.owner().0);
        if let Some(plan) = unsent(s, shows) {
            Driver::update_level_review(s, |review| {
                review.cancel(&plan);
            });
        }
        if let (Some(window), Some(id)) = (window, compared(s, shows)) {
            Driver::close_comparison(s, window, &id);
        }
    }
    true
}

/// Window `tx`'s review dialog is closing by Back to editing, Escape or its
/// close button: its unsent review ends and its comparison closes, through
/// the press of the window that owns them. The draft stays.
pub(super) fn closing(s: &mut App, tx: &Tx) {
    let shows = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::SettingsReview(opened)) => opened.shows.clone(),
        _ => return,
    };
    if let Some(plan) = unsent(s, &shows) {
        Driver::cancel_level(s, &plan, tx);
    }
    if let Some(id) = compared(s, &shows) {
        Driver::close_comparison(s, tx.window_key(), &id);
    }
}

/// The review `shows` names while it is being made or shown and its
/// approval isn't out.
fn unsent(s: &App, shows: &Shows) -> Option<PlanId> {
    match shows {
        Shows::Review(plan) => Driver::level_review(&s.data)
            .unsent()
            .filter(|unsent| *unsent == plan)
            .cloned(),
        Shows::Compare(_) => None,
    }
}

/// The comparison `shows` names while it is open.
fn compared(s: &App, shows: &Shows) -> Option<CompareId> {
    Driver::level_review(&s.data)
        .comparisons()
        .find(|id| shows.compares(id))
}

/// Whether what `opened` showed in window `which` is over, so the dialog
/// closes: its review was applied, discarded, refused, set aside or ended
/// with its window's draft, or its comparison closed. A sent approval and a
/// refused one stay to say how it went.
pub(crate) fn over(s: &App, which: impl Which, opened: &Opened) -> bool {
    let review = Driver::level_review(&s.data);
    if Driver::owner(s, which) != opened.shows.owner() {
        return true;
    }
    let compared = review.comparisons().any(|id| opened.shows.compares(&id));
    match &opened.shows {
        Shows::Review(plan) => {
            review.retired(plan)
                || (review.unsent() != Some(plan) && !review.locked(&plan.key) && !compared)
        }
        Shows::Compare(_) => !compared,
    }
}

/// Where the keyboard goes once `opened` closes: Review… under it while the
/// draft is still there, else the Settings pane.
pub(crate) fn return_focus(s: &App, opened: &Opened) -> String {
    if s.data.settings.drafts.contains_key(opened.shows.key()) {
        foot::REVIEW.to_owned()
    } else {
        crate::holder::pane_key(opened.pane)
    }
}

/// What the dialog draws, from the shared review as it is now.
struct View {
    title: String,
    /// A warning over the changes: the saved settings changed.
    warning: Option<&'static str>,
    /// What the dialog waits for while there is nothing to show yet.
    status: Option<String>,
    changes: Vec<Change>,
    /// The word over the saved side: Saved, or Now saved in a comparison.
    saved: &'static str,
    /// The projects the plan names, by id.
    readers: Vec<String>,
    /// Refusals, and why an approval failed, in the danger ink.
    troubles: Vec<String>,
    /// What approving does, or what the sent approval waits for.
    sentence: Option<&'static str>,
    primary: Primary,
}

/// The foot's main button.
enum Primary {
    /// Apply, with what its press approves when it can be pressed.
    Apply {
        label: String,
        approve: Option<(PlanId, Operation)>,
        sent: bool,
    },
    /// Revise draft…, with the read it adopts once that read is in.
    Revise(Option<Revision>),
    /// Read again, for a comparison whose read failed.
    ReadAgain,
}

fn review_view(s: &App, plan: &PlanId, count: usize) -> View {
    let review = Driver::level_review(&s.data);
    let state = &s.data.settings;
    let reads = Driver::level_reads(&s.data);
    let key = &plan.key;
    let card = review
        .card(state, reads, key, plan.owner)
        .filter(|card| card.id == *plan);
    let apply = |approve: Option<(PlanId, Operation)>, sent: bool| Primary::Apply {
        label: words::apply_changes(count),
        approve,
        sent,
    };
    let Some(card) = card else {
        // Nothing to show yet: the plan is being made, or the approval's
        // answer was lost and a fresh read will say what happened.
        let status = if review.planning(key) && review.unsent() == Some(plan) {
            words::MAKING_THE_PLAN.to_owned()
        } else {
            review
                .notice(key)
                .or(review.set_aside(key))
                .unwrap_or(words::REVIEW_DRAFT_CHANGED)
                .to_owned()
        };
        return View {
            title: words::review_title(count),
            warning: None,
            status: Some(status),
            changes: Vec::new(),
            saved: words::SAVED,
            readers: Vec::new(),
            troubles: Vec::new(),
            sentence: None,
            primary: apply(None, review.locked(key)),
        };
    };
    let approve = card
        .approve
        .as_ref()
        .filter(|_| !card.sent)
        .map(|approve| (approve.plan.clone(), approve.operation.clone()));
    View {
        title: card.title,
        warning: None,
        status: None,
        changes: card.changes,
        saved: words::SAVED,
        readers: card.readers,
        troubles: card.refusals.into_iter().chain(card.failure).collect(),
        sentence: Some(card.sentence),
        primary: apply(approve, card.sent),
    }
}

fn compare_view(s: &App, key: &DraftKey, state: &CompareState, count: usize) -> View {
    let (warning, changes, primary) = match state {
        CompareState::Fresh(revision) => (
            words::SAVED_CHANGED_REVISE,
            rules::compared(&s.data.settings, Driver::level_reads(&s.data), key),
            Primary::Revise(Some(revision.clone())),
        ),
        CompareState::Reading => (
            words::SAVED_CHANGED_READING,
            Vec::new(),
            Primary::Revise(None),
        ),
        CompareState::Failed => (words::SAVED_CHANGED, Vec::new(), Primary::ReadAgain),
    };
    View {
        title: words::review_title(count),
        warning: Some(warning),
        status: None,
        changes,
        saved: words::NOW_SAVED,
        readers: Vec::new(),
        troubles: Vec::new(),
        sentence: None,
        primary,
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let window = s.id();
    let shows = &opened.shows;
    let key = shows.key();
    let review = Driver::level_review(&s.data);
    let count = s
        .data
        .settings
        .drafts
        .get(key)
        .map_or(0, |draft| draft.held().len());
    let comparison = review
        .comparison(
            &s.data.settings,
            Driver::level_reads(&s.data),
            key,
            shows.owner(),
        )
        .filter(|comparison| match shows {
            Shows::Compare(id) => comparison.id == *id,
            Shows::Review(plan) => review.unsent() != Some(plan),
        });
    let mut view = match (comparison, shows) {
        (Some(comparison), _) => compare_view(s, key, &comparison.state, count),
        (None, Shows::Review(plan)) => review_view(s, plan, count),
        (None, Shows::Compare(_)) => View {
            title: words::review_title(count),
            warning: Some(words::SAVED_CHANGED_READING),
            status: None,
            changes: Vec::new(),
            saved: words::NOW_SAVED,
            readers: Vec::new(),
            troubles: Vec::new(),
            sentence: None,
            primary: Primary::Revise(None),
        },
    };
    let visibility = Driver::review_visibility(&s.data, key);
    let complete = visibility.draft_edits_visible(&s.data.settings, key);
    let all_changes = view.changes.len();
    view.changes
        .retain(|change| visibility.edit_allowed(&key.module_id, &change.path));
    if !complete || view.changes.len() != all_changes {
        // A retained comparison or receipt can outlast the check. It may
        // not show withheld settings or offer to apply a partial list.
        match &mut view.primary {
            Primary::Apply { approve, .. } => *approve = None,
            Primary::Revise(revision) => *revision = None,
            Primary::ReadAgain => {}
        }
        view.troubles.clear();
        if crate::panes::settings::visibility(s).draft_edits_visible(&s.data.settings, key)
            && !Driver::remote_builds_draft_replaced(&s.data, key)
        {
            view.status = Some(alfonso_core::panes::settings::MODULE_READING.into());
        }
    }
    for change in &mut view.changes {
        change.name_models(&s.data.model_names);
    }
    let target = foot::target(s, window, key);
    let place = |reader: Option<&str>| match reader {
        Some(project) => foot::scope_name(s, window, &Level::Project(project.into())),
        None => foot::draft_scope(s, window, key),
    };
    let mut head = Head::new(s, view.title.clone());
    head.subtitle = Some(target.clone());
    let paths: std::collections::BTreeSet<&str> = view
        .changes
        .iter()
        .map(|change| change.path.as_str())
        .collect();
    let settings = paths.len();
    let mut body = col().key(CARD).w_full().min_w(0.).px(S16).py(S16).gap(S16);
    if let Some(warning) = view.warning {
        body = body.child(warning_note(s, warning));
    }
    if let Some(status) = &view.status {
        body = body.child(
            text_in(status, TEXT, p.ink_2)
                .key(STATUS)
                .role("status")
                .label(status)
                .focusable(true)
                .tab_index(BODY_TAB)
                .autofocus()
                .min_w(0.)
                .wrap(),
        );
    }
    let mut inherited = std::collections::BTreeSet::new();
    for (at, change) in view.changes.iter().enumerate() {
        let projects: Vec<_> = change
            .inherited_by
            .iter()
            .map(|id| {
                inherited.insert(id);
                place(Some(id))
            })
            .collect();
        let place = place(change.reader.as_deref());
        let block = change_block(s, change, view.saved, &place, &projects, opened.exact);
        body = body.child(if at == 0 {
            block
        } else {
            block
                .pt(S16)
                .border_sides([1., 0., 0., 0.], p.rule)
                .border_layout()
        });
    }
    let names: Vec<_> = view
        .readers
        .iter()
        .filter(|id| !inherited.contains(*id))
        .map(|id| place(Some(id)))
        .collect();
    if !names.is_empty() {
        body = body.child(note_line(
            s,
            &icons::FOLDER,
            &words::affects_projects(&names),
        ));
    }
    body = body.children(view.troubles.iter().map(|why| {
        text_in(why, TEXT, p.danger)
            .role("status")
            .label(why)
            .min_w(0.)
            .wrap_anywhere()
    }));
    if let Some(sentence) = view.sentence {
        body = body.child(
            text_in(sentence, TEXT, p.ink_3)
                .role("status")
                .label(sentence)
                .min_w(0.)
                .wrap(),
        );
    }
    if settings > 0 {
        body = body.child(disclosure(s, shows, settings, opened.exact));
    }
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    foot.note = (settings > 0 && matches!(view.primary, Primary::Apply { .. }))
        .then(|| words::review_reach(settings, view.readers.len()));
    let back = shows.clone();
    foot.actions.push(action(
        s,
        BACK,
        words::BACK_TO_EDITING,
        format!("{}, {target}", words::BACK_TO_EDITING),
        Weight::Plain,
        false,
        move |s: &mut App, tx: &mut Tx| {
            if on_top(s, tx.window_key(), &back) {
                super::close(s, tx);
            }
        },
    ));
    foot.actions.push(primary(
        s,
        shows,
        key,
        view.primary,
        &target,
        opened.apply_feedback,
    ));
    Frame {
        width: SETTINGS_DIALOG_WIDTH,
        label: format!("{}, {target}", view.title),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// The foot's main button for `primary`, pressable only while what it acts
/// on is there.
fn primary(
    s: &App,
    shows: &Shows,
    key: &DraftKey,
    primary: Primary,
    target: &str,
    feedback: Waiting,
) -> FootAction {
    let shows = shows.clone();
    match primary {
        Primary::Apply {
            label,
            approve: Some((plan, operation)),
            ..
        } => action(
            s,
            APPLY,
            &label,
            format!("{label}, {target}"),
            Weight::Primary,
            true,
            move |s: &mut App, tx: &mut Tx| {
                if on_top(s, tx.window_key(), &shows) {
                    Driver::approve_level(s, &plan, APPLY, operation.clone(), tx);
                    begin_feedback(s, &shows, tx);
                }
            },
        ),
        Primary::Apply {
            label,
            approve: None,
            sent,
        } => {
            if sent {
                let shown = feedback.words(&label, words::APPLYING);
                let (face, width) =
                    waiting_face(&s.palette, &label, shown, Weight::Primary, Size::Form, 240.);
                FootAction::fixed(
                    face.key(APPLY)
                        .label(format!("{shown}, {target}"))
                        .tab_index(BODY_TAB),
                    width,
                )
            } else {
                waiting(s, APPLY_WAITING, &label, target)
            }
        }
        Primary::Revise(Some(revision)) => action(
            s,
            REVISE,
            words::REVISE_DRAFT,
            format!("{} {target}", words::REVISE_DRAFT),
            Weight::Primary,
            true,
            move |s: &mut App, tx: &mut Tx| {
                if !on_top(s, tx.window_key(), &shows) {
                    return;
                }
                Driver::revise_level(s, tx.window_key(), &revision);
                // The draft moved onto the read the comparison showed, and
                // the person is back to editing; a new review is a new
                // press. A press that moved nothing leaves the comparison,
                // which shows the newer read.
                let open = Driver::level_review(&s.data)
                    .comparisons()
                    .any(|id| id == revision.compare);
                if !open {
                    super::close(s, tx);
                }
            },
        ),
        Primary::Revise(None) => waiting(s, REVISE_WAITING, words::REVISE_DRAFT, target),
        Primary::ReadAgain => {
            let key = key.clone();
            action(
                s,
                READ_AGAIN,
                words::READ_AGAIN,
                format!("{}, {target}", words::READ_AGAIN),
                Weight::Primary,
                false,
                move |s: &mut App, tx: &mut Tx| {
                    if on_top(s, tx.window_key(), &shows) {
                        Driver::read_again(s, tx.window_key(), &key);
                    }
                },
            )
        }
    }
}

/// A foot button that takes a press and Return, named for a screen reader
/// with what it acts on. `first` takes the keyboard when the dialog opens.
fn action(
    s: &App,
    key: &'static str,
    label: &str,
    spoken: String,
    weight: Weight,
    first: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(s, key, label, weight).bind(|button| {
        let button = button
            .label(spoken)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .tab_index(BODY_TAB)
            .press_on_return()
            .on_press(press);
        if first { button.autofocus() } else { button }
    })
}

/// A foot button that can't be pressed yet: it keeps its place, says what
/// it will do and takes no keyboard.
fn waiting(s: &App, key: &'static str, label: &str, target: &str) -> FootAction {
    let spoken = format!("{label}, {target}");
    foot_action(s, key, label, Weight::Preparing).bind(|button| {
        button
            .label(spoken)
            .disabled(true)
            .focusable(false)
            .cursor(Cursor::Default)
    })
}

fn text_in(value: &str, style: TextStyle, ink: Color) -> El {
    rune::text(value.to_owned()).font(style).color(ink)
}

/// One change: the settings over it, its name, what is saved beside what
/// the draft would save, then where and when it applies, the module's
/// reasons and the settings it shows or hides, and its exact path while
/// those show. A screen reader hears all of it as one group, which the
/// keyboard reaches with Tab, so a long list of changes scrolls into sight
/// one change at a time.
fn change_block(
    s: &App,
    change: &Change,
    saved: &str,
    place: &str,
    projects: &[String],
    exact: bool,
) -> El {
    let p = &s.palette;
    let trail = change.trail.join(" / ");
    let projects = (!projects.is_empty()).then(|| words::affects_projects(projects));
    let when = change
        .takes_effect
        .as_deref()
        .map(|when| words::applies_where(when, place));
    let spoken = {
        let mut said = Vec::new();
        if !trail.is_empty() {
            said.push(trail.clone());
        }
        said.push(change.label.clone());
        said.push(spoken_side(saved, &change.saved));
        said.push(spoken_side(words::YOUR_DRAFT, &change.draft));
        said.extend(when.clone());
        said.extend(projects.clone());
        if exact {
            said.push(change.path.clone());
        }
        said.sentences()
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .role("group")
        .label(spoken)
        .focusable(true)
        .tab_index(BODY_TAB)
        .children((!trail.is_empty()).then(|| {
            text_in(&trail.to_uppercase(), CAPTION, p.ink_3)
                .a11y_hidden()
                .min_w(0.)
                .wrap_anywhere()
        }))
        .child(
            text_in(&change.label, HEADING, p.ink)
                .a11y_hidden()
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S16)
                .items_start()
                .child(side(s, saved, &change.saved))
                .child(side(s, words::YOUR_DRAFT, &change.draft)),
        )
        .children(when.map(|when| note_line(s, &icons::CLOCK, &when)))
        .children(projects.map(|names| note_line(s, &icons::FOLDER, &names).a11y_hidden()))
        .children(
            change
                .reasons
                .iter()
                .chain(&change.also)
                .map(|line| text_in(line, TEXT, p.ink_3).min_w(0.).wrap_anywhere()),
        )
        .children(exact.then(|| {
            text_in(&change.path, CODE_SMALL, p.ink_2)
                .a11y_hidden()
                .min_w(0.)
                .wrap_anywhere()
        }))
}

/// One column of a change: its word over it, the value line by line, and
/// where the value comes from.
fn side(s: &App, word: &str, side: &Side) -> El {
    let p = &s.palette;
    col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(S4)
        .a11y_hidden()
        .child(text_in(word, META, p.ink_3))
        .child(
            col().w_full().min_w(0.).gap(S2).children(
                side.lines
                    .iter()
                    .map(|line| text_in(line, TITLE, p.ink).min_w(0.).wrap_anywhere()),
            ),
        )
        .children(
            side.source
                .as_deref()
                .map(|source| text_in(source, META, p.ink_3).min_w(0.).wrap_anywhere()),
        )
}

fn spoken_side(word: &str, side: &Side) -> String {
    let value = side.lines.join(", ");
    match &side.source {
        Some(source) => format!("{word}: {value}, {source}"),
        None => format!("{word}: {value}"),
    }
}

/// A line with a small glyph before it.
fn note_line(s: &App, glyph: &'static rune::Icon, words: &str) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .items_start()
        .child(row().pt(S2).child(icon(glyph, 14., p.ink_3).a11y_hidden()))
        .child(
            text_in(words, TEXT, p.ink_2)
                .label(words)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// The note over a comparison: the saved settings changed, and what the
/// person can do now. It holds the keyboard where the line saying the plan
/// was being made held it, so a Return still reaches nothing.
fn warning_note(s: &App, words: &str) -> El {
    let p = &s.palette;
    row()
        .key(STATUS)
        .w_full()
        .min_w(0.)
        .gap(S8)
        .padding(S12)
        .items_start()
        .radius(RADIUS_CARD)
        .fill(p.ask_wash)
        .role("status")
        .label(words)
        .focusable(true)
        .tab_index(BODY_TAB)
        .child(
            row()
                .pt(S2)
                .child(icon(&icons::TRIANGLE_ALERT, 14., p.ask_ink).a11y_hidden()),
        )
        .child(
            text_in(words, TEXT, p.ask_ink)
                .a11y_hidden()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap(),
        )
}

/// Show exact setting: each change's path in the module's settings, which
/// a press shows or hides again.
fn disclosure(s: &App, shows: &Shows, settings: usize, exact: bool) -> El {
    let p = &s.palette;
    let words = if exact {
        words::hide_exact(settings)
    } else {
        words::show_exact(settings)
    };
    let glyph = if exact {
        &icons::CHEVRON_UP
    } else {
        &icons::CHEVRON_DOWN
    };
    let shows = shows.clone();
    let face = row()
        .key(EXACT)
        .gap(S4)
        .center_y()
        .role("button")
        .label(words::show_exact(settings))
        .expanded(exact)
        .focusable(true)
        .tab_index(BODY_TAB)
        .cursor(Cursor::Pointer)
        .child(text_in(&words, LABEL, p.link_ink))
        .child(icon(glyph, 12., p.link_ink).a11y_hidden());
    row().child(crate::ui::pressable(
        face,
        move |s: &mut App, tx: &mut Tx| {
            if let Some(Dialog::SettingsReview(opened)) =
                &mut *s.windows.get_mut(tx.window_key()).dialog
                && opened.shows == shows
            {
                opened.exact = !opened.exact;
            }
        },
    ))
}
