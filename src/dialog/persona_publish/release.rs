//! The final review of a written release folder, and Publish publicly.
//!
//! Review release, on the written folder's manifest, asks the Catalog
//! service to check the folder once (`catalog.preview_release`); a read
//! that failed offers Check again, which only reads again. The review
//! shows what a publication would upload, under which publisher and to
//! which registry, and Review files lists the folder's files and the
//! digests the service gave. Publish publicly is a separate, final press:
//! it passes the input gate with exactly the publication core names for
//! it and sends one `catalog.publish_release` quoting the digest the
//! review showed. Nothing is ever sent again by itself; a press on a
//! dialog that was replaced, over a connection that was replaced since the
//! dialog opened, or with a digest the review no longer holds, sends
//! nothing. The rules are core's
//! (`alfonso_core::panes::persona_publish::release`).

use alfonso_core::panes::persona_authoring::ComputerId;
use alfonso_core::panes::persona_editor::save::{CLOSE, NOT_CONNECTED};
use alfonso_core::panes::persona_publish::prepare::{self as prepare_rules, Stage as Prepared};
use alfonso_core::panes::persona_publish::release::{
    self as rules, Line, Release, Review, ReviewFailure,
};
use alfonso_core::wire::persona_authoring::publish::PreparedRelease;
use alfonso_core::wire::projects::release::{ReleaseReview, Sha256};
use rune::{El, TextStyle, Tx, col, row, text};

use super::prepare::{LABEL_COLUMN, VALUE};
use super::{
    BUTTON_MAX, INSET, LINE, Opened, STRONG, View, button, check_again_button, close_button,
    dialog_mut, dialog_of, key, source, words,
};
use crate::dialog::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::panes::catalog::personas::HERE;
use crate::state::{App, InWindow, WindowId};
use crate::ui::SEMIBOLD;
use crate::ui::action::{self, Size, Weight};

/// The review's body: its least height (it grows for longer words) and the room
/// above its first row.
const REVIEW_HEIGHT: f32 = 298.;
const REVIEW_ABOVE: f32 = 22.;
/// The warning over the review: its height, corner, the room at its left,
/// above its first line and between its lines, and its words' type.
const WARNING_HEIGHT: f32 = 64.;
const WARNING_RADIUS: f32 = 9.;
const WARNING_INSET: f32 = 12.;
const WARNING_ABOVE: f32 = 10.;
const WARNING_GAP: f32 = 3.3;
const WARNING_HEAD_SIZE: f32 = 13.5;
const WARNING_HEAD: TextStyle = TextStyle::new(WARNING_HEAD_SIZE, SEMIBOLD).lh(18.);
/// The room above the release's packages, between the rows under them,
/// above Review files and above the note that the computer will ask.
const PACKAGES_ABOVE: f32 = 20.;
const ROW_GAP: f32 = 3.;
const DETAILS_ABOVE: f32 = 7.5;
const BUTTON_ABOVE: f32 = 15.5;
const CONFIRM_ABOVE: f32 = 16.3;
/// The room above the words that say where a pressed publication stands.
const STAGE_ABOVE: f32 = 12.;
/// Review files' rows: the room between them and above them, and the type
/// of a row's label, set on the same line as its value.
const FILES_GAP: f32 = 6.;
const FILES_ABOVE: f32 = 18.;
const ROW_LABEL: TextStyle = TextStyle::new(super::LINE_SIZE, SEMIBOLD).lh(18.);
/// The room above a publication's answer, under its headline and between
/// its packages.
const OUTCOME_ABOVE: f32 = 21.;
const OUTCOME_GAP: f32 = 8.;
/// A body's least height when it is only a note.
const NOTE_HEIGHT: f32 = 139.;

// --- Presses ----------------------------------------------------------------------

/// Review release, on the written folder's manifest: shows the final
/// review, and on its first press asks the service to check the folder.
pub(super) fn review_release_button(s: &InWindow, opened: &Opened) -> FootAction {
    let (window, serial) = (s.id(), opened.serial);
    button(
        s,
        serial,
        "review-release",
        rules::REVIEW_RELEASE,
        Weight::Primary,
        true,
        move |s: &mut App, _: &mut Tx| review_release(s, window, serial),
    )
}

/// Whether the connection dialog `opened` opened over was replaced since,
/// so what it shows may no longer hold. When it was, the dialog says so.
fn reconnected(opened: &mut Opened, generation: u64) -> bool {
    if opened.generation == generation {
        return false;
    }
    opened.problem = Some(prepare_rules::reconnected(opened.computer.as_deref()));
    true
}

/// Shows dialog `serial`'s final review, from the written folder's
/// manifest. The first press makes the review of the written folder, under
/// the publisher its preparation went out under, and reads it; later
/// presses show the same review again and read nothing. After the
/// connection the dialog opened over was replaced it reads and shows
/// nothing, and says so.
fn review_release(s: &mut App, window: WindowId, serial: u64) {
    let generation = s.data.persona_list.generation;
    let Some(opened) = dialog_mut(s, window, serial) else {
        return;
    };
    if opened.view != View::Prepare {
        return;
    }
    let Some((written, publisher)) = opened.preparation.prepared() else {
        return;
    };
    let made = opened
        .release
        .is_none()
        .then(|| Release::new(written, publisher));
    if reconnected(opened, generation) {
        return;
    }
    let fresh = made.is_some();
    if let Some(made) = made {
        opened.release = Some(made);
    }
    opened.view = View::Review;
    opened.problem = None;
    if fresh {
        source::read_review(s, window, serial);
    }
}

#[cfg(test)]
pub(crate) fn review_release_as_drawn(s: &mut App, window: WindowId, serial: u64) {
    review_release(s, window, serial);
}

/// Back, drawn on view `from`: from Review files to the review, and from
/// the review to the written folder's manifest. The review stays while a
/// publication waits for its answer, so where it stands stays in sight;
/// Review files goes back to it even then. A press drawn on a view no
/// longer shown does nothing.
fn back(s: &mut App, window: WindowId, serial: u64, from: View) {
    let Some(opened) = dialog_mut(s, window, serial) else {
        return;
    };
    let waiting = opened
        .release
        .as_ref()
        .is_some_and(|release| release.stage().waiting());
    opened.view = match (opened.view, from) {
        (View::Files, View::Files) => View::Review,
        (View::Review, View::Review) if !waiting => View::Prepare,
        _ => return,
    };
    opened.problem = None;
}

#[cfg(test)]
pub(crate) fn back_as_drawn(s: &mut App, window: WindowId, serial: u64, from: View) {
    back(s, window, serial, from);
}

/// Review files, drawn on the review whose release digest is `drawn`: the
/// folder's files and the digests the review gave. A press drawn on a view
/// no longer shown, or with a review no longer held, does nothing.
fn review_files(s: &mut App, window: WindowId, serial: u64, drawn: &Sha256) {
    let Some(opened) = dialog_mut(s, window, serial) else {
        return;
    };
    let reviewed = opened.release.as_ref().is_some_and(
        |release| matches!(release.review(), Review::Ready(review) if review.digest() == drawn),
    );
    if reviewed && opened.view == View::Review {
        opened.view = View::Files;
    }
}

#[cfg(test)]
pub(crate) fn review_files_as_drawn(s: &mut App, window: WindowId, serial: u64, drawn: &Sha256) {
    review_files(s, window, serial, drawn);
}

/// Check again under a review that couldn't be read: reads it once more,
/// over the connection the dialog opened over. It sends nothing else.
fn check_again(s: &mut App, window: WindowId, serial: u64) {
    let generation = s.data.persona_list.generation;
    let Some(opened) = dialog_mut(s, window, serial) else {
        return;
    };
    let failed = opened
        .release
        .as_ref()
        .is_some_and(Release::may_check_again);
    if opened.view != View::Review || !failed || reconnected(opened, generation) {
        return;
    }
    source::read_review(s, window, serial);
}

#[cfg(test)]
pub(crate) fn check_review_again_as_drawn(s: &mut App, window: WindowId, serial: u64) {
    check_again(s, window, serial);
}

/// A fresh request key for one press.
fn fresh_key() -> String {
    alfonso_core::wire::outbox::new_id()
}

/// Publish publicly, drawn with the review whose release digest is
/// `drawn`: builds the publication quoting that digest, passes the gate
/// with exactly that publication, and sends it once. A press that can't
/// back a publication says why and sends nothing; one drawn on a view no
/// longer shown does nothing at all.
fn publish(s: &mut App, window: WindowId, serial: u64, drawn: &Sha256, tx: &mut Tx) {
    let Some(opened) = dialog_of(s, window, serial) else {
        return;
    };
    let Some(release) = opened.release.as_ref() else {
        return;
    };
    if opened.view != View::Review {
        return;
    }
    let say = |s: &mut App, said: String| {
        if let Some(opened) = dialog_mut(s, window, serial) {
            opened.problem = Some(said);
        }
    };
    if opened.generation != s.data.persona_list.generation {
        let said = prepare_rules::reconnected(opened.computer.as_deref());
        say(s, said);
        return;
    }
    let request = match release.request(drawn, &fresh_key()) {
        Ok(request) => request,
        Err(problem) => {
            say(s, problem.words().to_owned());
            return;
        }
    };
    if !source::can_send(s) {
        say(s, NOT_CONNECTED.to_owned());
        return;
    }
    let operation = rules::operation(&ComputerId::new(HERE), &request);
    if !s.allows(&key(serial, "publish"), &operation, tx) {
        return;
    }
    let Some(opened) = dialog_mut(s, window, serial) else {
        return;
    };
    let Some(release) = opened.release.as_mut() else {
        return;
    };
    opened.problem = None;
    let ticket = release.sent(request.clone());
    source::send_publish(s, window, serial, ticket, &request);
}

#[cfg(test)]
pub(crate) fn publish_as_drawn(
    s: &mut App,
    window: WindowId,
    serial: u64,
    drawn: &Sha256,
    tx: &mut Tx,
) {
    publish(s, window, serial, drawn, tx);
}

// --- Drawing ----------------------------------------------------------------------

fn back_button(s: &InWindow, serial: u64, from: View, enabled: bool) -> FootAction {
    let window = s.id();
    button(
        s,
        serial,
        "back",
        rules::BACK,
        Weight::Plain,
        enabled,
        move |s: &mut App, _: &mut Tx| back(s, window, serial, from),
    )
}

fn publish_button(s: &InWindow, serial: u64, digest: &Sha256, enabled: bool) -> FootAction {
    let window = s.id();
    let digest = digest.clone();
    button(
        s,
        serial,
        "publish",
        rules::PUBLISH_PUBLICLY,
        Weight::Primary,
        enabled,
        move |s: &mut App, tx: &mut Tx| publish(s, window, serial, &digest, tx),
    )
}

/// One sentence of the review, whole however long, on as many lines as
/// it takes.
fn sentence(said: String, style: TextStyle, ink: rune::Color) -> El {
    words(said, style, ink).shrink().wrap_anywhere()
}

/// The dialog's frame while it shows the final review or Review files.
pub(super) fn frame(s: &InWindow, opened: &Opened, release: &Release) -> Frame {
    let p = &s.palette;
    let serial = opened.serial;
    let written = match opened.preparation.stage() {
        Prepared::Prepared(written) => Some(&**written),
        _ => None,
    };
    let (title, (body, actions)) = match (opened.view, release.review(), written) {
        (View::Files, Review::Ready(review), Some(written)) => (
            rules::files_title(&opened.title),
            files(s, opened, written, review),
        ),
        (_, Review::Ready(review), _) => {
            let shown = match release.outcome(&opened.title) {
                Some(answer) => outcome(s, opened, release, review, answer),
                None => final_review(s, opened, release, review, written),
            };
            (rules::publish_title(&opened.title), shown)
        }
        (_, Review::Failed(failure), _) => (
            rules::publish_title(&opened.title),
            failed(s, opened, release, failure),
        ),
        (_, Review::Reading, _) => (
            rules::publish_title(&opened.title),
            super::publisher::note(
                s,
                serial,
                rules::checking(opened.computer.as_deref()),
                None,
                None,
                vec![back_button(s, serial, opened.view, true)],
            ),
        ),
    };
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions = actions;
    Frame {
        width: opened.width(),
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        // Long names and digests may make the review taller than a small
        // window.
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .key(key(serial, "body"))
            .w_full()
            .min_w(0.)
            .child(body),
        foot,
    }
}

/// The review's words under its rows: why the last press sent nothing, or
/// where a pressed publication stands.
fn stage_words(opened: &Opened, release: &Release) -> Option<(String, bool)> {
    let stage = release.stage();
    opened
        .problem
        .clone()
        .map(|problem| (problem, true))
        .or_else(|| {
            stage
                .words(
                    &opened.title,
                    release.folder().publisher(),
                    opened.computer.as_deref(),
                )
                .map(|said| (said, stage.alert()))
        })
}

/// The final review: the warning, each package at its version, where it goes,
/// its license and source, what it was copied from, Review files, and the note
/// that the computer will ask the person to confirm.
fn final_review(
    s: &InWindow,
    opened: &Opened,
    release: &Release,
    review: &ReleaseReview,
    written: Option<&PreparedRelease>,
) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let (window, serial) = (s.id(), opened.serial);
    let warning = col()
        .w_full()
        .min_w(0.)
        .min_h(WARNING_HEIGHT)
        .px(WARNING_INSET)
        .pt(WARNING_ABOVE)
        .pb(WARNING_ABOVE)
        .gap(WARNING_GAP)
        .radius(WARNING_RADIUS)
        .fill(p.ask_wash)
        .role("note")
        .child(sentence(rules::ANYONE.into(), WARNING_HEAD, p.ask_ink))
        .child(sentence(rules::CHECK_PRIVATE.into(), LINE, p.ask_ink));
    let packages = review.packages().iter().map(|package| {
        sentence(
            rules::package_line(package.name.as_str(), package.version.as_str()),
            STRONG,
            p.ink,
        )
    });
    let publisher = release.folder().publisher();
    let mut details = vec![sentence(
        rules::publish_to(&publisher.registry),
        LINE,
        p.ink,
    )];
    if let Some(written) = written {
        let manifest = written.manifest();
        if let Some(notes) = written.changes() {
            details.push(sentence(super::rules::CHANGES.into(), STRONG, p.ink));
            for line in notes.lines() {
                details.push(sentence(format!("• {line}"), LINE, p.ink));
            }
        }
        details.push(sentence(
            rules::license_line(&manifest.license, &manifest.source),
            LINE,
            p.ink_3,
        ));
        if let Some(original) = &manifest.forked_from {
            details.push(sentence(
                rules::fork_of(original.name.as_str(), original.version.as_str()),
                LINE,
                p.ink_3,
            ));
        }
    }
    let (_, files_width) = action::draw(
        p,
        rules::REVIEW_FILES,
        Weight::Plain,
        Size::Form,
        None,
        BUTTON_MAX,
    );
    let digest = review.digest().clone();
    let review_files_button = crate::ui::pressable(
        action::button(p, rules::REVIEW_FILES, Weight::Plain, Size::Form, true)
            .key(key(serial, "review-files"))
            .w(files_width)
            .tab_index(BODY_TAB),
        move |s: &mut App, _: &mut Tx| review_files(s, window, serial, &digest),
    );
    let said = stage_words(opened, release);
    let body = col()
        .key(key(serial, "review"))
        .w_full()
        .min_w(0.)
        .min_h(REVIEW_HEIGHT)
        .px(INSET)
        .pt(REVIEW_ABOVE)
        .child(warning)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .pt(PACKAGES_ABOVE)
                .gap(ROW_GAP)
                .children(packages),
        )
        .child(
            col()
                .w_full()
                .min_w(0.)
                .pt(DETAILS_ABOVE)
                .gap(ROW_GAP)
                .children(details),
        )
        .child(row().pt(BUTTON_ABOVE).child(review_files_button))
        .child(col().w_full().min_w(0.).pt(CONFIRM_ABOVE).child(sentence(
            rules::CONFIRM.into(),
            LINE,
            p.ink_3,
        )))
        .children(said.map(|(said, alert)| {
            let line = sentence(said, LINE, if alert { p.danger } else { p.ink });
            col().w_full().min_w(0.).pt(STAGE_ABOVE).child(if alert {
                line.role("alert")
            } else {
                line
            })
        }));
    let waiting = release.stage().waiting();
    let actions = vec![
        back_button(s, serial, opened.view, !waiting),
        publish_button(s, serial, review.digest(), !waiting),
    ];
    (body, actions)
}

/// The publication's answer, package by package: `headline`, then the
/// words for each package, from core's `Release::outcome`. A publication
/// some of whose packages aren't confirmed published offers Publish
/// publicly again, which asks for the same release.
fn outcome(
    s: &InWindow,
    opened: &Opened,
    release: &Release,
    review: &ReleaseReview,
    (headline, lines): (String, Vec<String>),
) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let serial = opened.serial;
    let done = release.stage().done();
    let packages = lines.into_iter().map(|words| sentence(words, LINE, p.ink));
    let said = stage_words(opened, release)
        .or_else(|| (!done).then(|| (rules::PARTLY_ADVICE.to_owned(), false)));
    let body = col()
        .key(key(serial, "outcome"))
        .w_full()
        .min_w(0.)
        .min_h(NOTE_HEIGHT)
        .px(INSET)
        .pt(OUTCOME_ABOVE)
        .child(sentence(headline, STRONG, p.ink))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .pt(OUTCOME_GAP)
                .gap(ROW_GAP)
                .children(packages),
        )
        .children(said.map(|(said, alert)| {
            col().w_full().min_w(0.).pt(STAGE_ABOVE).child(sentence(
                said,
                LINE,
                if alert { p.danger } else { p.ink_3 },
            ))
        }));
    let mut actions = vec![close_button(s, serial, CLOSE)];
    if !done {
        actions.push(publish_button(s, serial, review.digest(), true));
    }
    (body, actions)
}

/// The review that couldn't be read: why, and Check again.
fn failed(
    s: &InWindow,
    opened: &Opened,
    release: &Release,
    failure: &ReviewFailure,
) -> (El, Vec<FootAction>) {
    let (window, serial) = (s.id(), opened.serial);
    let computer = opened.computer.as_deref();
    // After the connection was replaced, Check again says so in place of
    // the failure's advice.
    let advice = match (&opened.problem, failure) {
        (Some(problem), _) => problem.clone(),
        (None, ReviewFailure::Refused(refusal)) => {
            rules::refused(refusal, release.folder().publisher(), computer)
        }
        (None, ReviewFailure::NoAnswer) => rules::REVIEW_FAILED_ADVICE.to_owned(),
    };
    let (body, actions) = super::publisher::note(
        s,
        serial,
        rules::review_failed_headline(computer),
        Some(advice),
        None,
        vec![
            back_button(s, serial, opened.view, true),
            check_again_button(s, serial, move |s: &mut App, _: &mut Tx| {
                check_again(s, window, serial)
            }),
        ],
    );
    (body.role("alert"), actions)
}

/// Review files: the folder's files, each package's archive digest, the
/// release's digest that a publication quotes, and the folder.
fn files(
    s: &InWindow,
    opened: &Opened,
    written: &PreparedRelease,
    review: &ReleaseReview,
) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let serial = opened.serial;
    let rows = rules::file_lines(written, review)
        .into_iter()
        .map(|Line { label, value }| {
            row()
                .w_full()
                .min_w(0.)
                .child(
                    row()
                        .w(LABEL_COLUMN)
                        .child(text(label.to_owned()).font(ROW_LABEL).color(p.ink)),
                )
                .child(words(value, VALUE, p.ink).grow(1.).shrink().wrap_anywhere())
        });
    let body = col()
        .key(key(serial, "files"))
        .w_full()
        .min_w(0.)
        .min_h(REVIEW_HEIGHT)
        .px(INSET)
        .pt(FILES_ABOVE)
        .gap(FILES_GAP)
        .children(rows);
    (body, vec![back_button(s, serial, opened.view, true)])
}

// --- Sample states ---

/// The final review of Reviewer's release over the Catalog with Reviewer
/// picked: the form filled in, the folder written and checked. Stand-ins for
/// the service's answers land; nothing is sent.
pub(crate) fn publish_scene(s: &mut App) {
    super::prepare::scene(s, source::SCENE_PUBLISHER, super::prepare::filled);
    let window = s.windows.first_id();
    let serial = match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::PersonaPublish(opened)) => opened.serial,
        _ => return,
    };
    source::land_scene_release(
        s,
        window,
        serial,
        source::SCENE_PREPARED,
        source::SCENE_REVIEW,
    );
}
