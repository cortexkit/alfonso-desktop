//! Preparing a private persona for the Catalog, from its Catalog card's
//! Publish…: the publisher it will be published under, chosen from the
//! names the Catalog service verified on this computer and never typed;
//! the release's version, license, source and changes; and Prepare preview, which
//! writes a release folder and publishes nothing. The release's manifest
//! is shown before anything else happens to it.
//!
//! The dialog reads the verified publishers when it opens ([`source`]).
//! One is shown as it is and several are offered in a picker
//! ([`publisher`]); none, or a read that failed, shows a smaller note of
//! its own, and a failed read's Check again only reads again. Prepare
//! preview sends one `persona.publish_prepare` through the input gate,
//! with the operation core names for it ([`prepare`]); nothing is ever sent
//! again by itself. The rules are core's
//! (`alfonso_core::panes::persona_publish::prepare`).
//!
//! Once the folder is written and its manifest read, Review release asks
//! the Catalog service to check the folder, and the final review shows
//! what a publication would upload ([`release`]). Publish publicly is a
//! separate, final press that sends one `catalog.publish_release` through
//! the input gate, quoting the digest that review gave; it too is never
//! sent again by itself (`alfonso_core::panes::persona_publish::release`).

mod prepare;
mod publisher;
mod release;
pub(crate) mod source;
#[cfg(test)]
tests_in! { persona: mod tests; }

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::persona_editor::save::{CHECK_AGAIN, CLOSE};
use alfonso_core::panes::persona_publish::prepare::{
    self as rules, Choice, Form, Preparation, Stage,
};
use alfonso_core::panes::persona_publish::prepare_title;
use alfonso_core::panes::persona_publish::release::Release;
use alfonso_core::wire::persona_authoring::SlotReference;
use rune::{El, TextEdit, TextStyle, Tx, col, text};

use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::{REGULAR, SEMIBOLD};

#[cfg(test)]
pub(crate) use prepare::prepare_as_drawn;
pub(crate) use prepare::{prepare_scene, publisher_pick_scene};
#[cfg(test)]
pub(crate) use publisher::{check_again_as_drawn, pick_as_drawn};
pub(crate) use publisher::{publisher_error_scene, publisher_none_scene};
pub(crate) use release::publish_scene;
#[cfg(test)]
pub(crate) use release::{
    back_as_drawn, check_review_again_as_drawn, publish_as_drawn, review_files_as_drawn,
    review_release_as_drawn,
};

/// The widths of the three views: the preparation's form, the smaller notes
/// when there is no publisher to choose, and the final review.
const FORM_WIDTH: f32 = 626.;
const NOTE_WIDTH: f32 = 535.;
const REVIEW_WIDTH: f32 = 634.;
/// The widest a foot button grows.
const BUTTON_MAX: f32 = 240.;
/// The room at the sides of the body.
const INSET: f32 = 22.;
/// The type of the dialog's words.
const LINE_SIZE: f32 = 13.;
const LINE: TextStyle = TextStyle::new(LINE_SIZE, REGULAR).lh(20.);
const STRONG_SIZE: f32 = 14.;
const STRONG: TextStyle = TextStyle::new(STRONG_SIZE, SEMIBOLD).lh(18.);

/// The count of dialogs this run of the app opened, so that no two share a
/// serial: a press or an answer meant for one never reaches another.
static SERIALS: AtomicU64 = AtomicU64::new(0);

/// The preparation of one kept version of a private persona.
pub struct Opened {
    serial: u64,
    /// The kept version the release is made of.
    slot: SlotReference,
    /// The persona's title, and the name of the computer it is kept on.
    title: String,
    computer: Option<String>,
    /// The connection to this computer the Catalog's card was drawn over. A
    /// press after it was replaced sends nothing.
    generation: u64,
    /// The control the keyboard goes back to when the dialog closes.
    pub(crate) return_focus: Option<String>,
    preparation: Preparation,
    fields: Fields,
    /// Why the last press sent nothing.
    problem: Option<String>,
    /// The final review of the written folder, from the first press of
    /// Review release on.
    release: Option<Release>,
    /// Which of the dialog's views is shown.
    view: View,
}

impl Opened {
    /// Whether the author has entered any release details but has not
    /// yet sent the publication.
    pub(super) fn holds_changes(&self) -> bool {
        use alfonso_core::panes::persona_publish::release::Stage;
        Field::ALL
            .iter()
            .any(|field| !self.fields.get(*field).text.trim().is_empty())
            && (self.release.as_ref()).is_none_or(|release| matches!(release.stage(), Stage::Ready))
    }
}

/// The dialog's views, in the order the person goes through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum View {
    /// The publishers, the form, and once written, the folder's manifest.
    Prepare,
    /// The final review, and Publish publicly.
    Review,
    /// The files and digests of the release, from Review files.
    Files,
}

/// The text fields of the release's details.
#[derive(Default)]
struct Fields {
    version: TextEdit,
    license: TextEdit,
    source: TextEdit,
    changes: TextEdit,
}

/// One of the text fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Version,
    License,
    Source,
    Changes,
}

impl Field {
    const ALL: [Field; 4] = [
        Field::Version,
        Field::License,
        Field::Source,
        Field::Changes,
    ];

    fn words(self) -> &'static str {
        match self {
            Field::Version => rules::VERSION,
            Field::License => rules::LICENSE,
            Field::Source => rules::SOURCE,
            Field::Changes => rules::CHANGES,
        }
    }

    fn part(self) -> &'static str {
        match self {
            Field::Version => "version",
            Field::License => "license",
            Field::Source => "source",
            Field::Changes => "changes",
        }
    }
}

impl Fields {
    fn get(&self, field: Field) -> &TextEdit {
        match field {
            Field::Version => &self.version,
            Field::License => &self.license,
            Field::Source => &self.source,
            Field::Changes => &self.changes,
        }
    }

    fn get_mut(&mut self, field: Field) -> &mut TextEdit {
        match field {
            Field::Version => &mut self.version,
            Field::License => &mut self.license,
            Field::Source => &mut self.source,
            Field::Changes => &mut self.changes,
        }
    }

    fn form(&self) -> Form {
        Form {
            version: self.version.text.clone(),
            license: self.license.text.clone(),
            source: self.source.text.clone(),
            changes: self.changes.text.clone(),
        }
    }
}

impl Opened {
    fn new(slot: SlotReference, title: &str, computer: Option<String>, generation: u64) -> Self {
        Self {
            serial: SERIALS.fetch_add(1, Ordering::Relaxed) + 1,
            slot,
            title: title.to_owned(),
            computer,
            generation,
            return_focus: None,
            preparation: Preparation::new(),
            fields: Fields::default(),
            problem: None,
            release: None,
            view: View::Prepare,
        }
    }

    #[cfg(test)]
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    /// Types `typed` into field `field`, as a scene fills the form in.
    pub(crate) fn typed(mut self, field: Field, typed: &str) -> Self {
        *self.fields.get_mut(field) = TextEdit::new(typed);
        self
    }

    fn width(&self) -> f32 {
        if self.release.is_some() && self.view != View::Prepare {
            return REVIEW_WIDTH;
        }
        match (self.preparation.choice(), self.preparation.stage()) {
            (_, Stage::Unchanged) => NOTE_WIDTH,
            (_, Stage::Prepared(_)) | (Choice::One(_) | Choice::Several { .. }, _) => FORM_WIDTH,
            _ => NOTE_WIDTH,
        }
    }
}

pub(super) fn key(serial: u64, part: &str) -> String {
    format!("persona-publish-{serial}-{part}")
}

fn is(dialog: &Dialog, serial: u64) -> bool {
    matches!(dialog, Dialog::PersonaPublish(opened) if opened.serial == serial)
}

/// The dialog `serial` in window `window`, also under another one, where an
/// answer still lands in it.
fn dialog_mut(s: &mut App, window: WindowId, serial: u64) -> Option<&mut Opened> {
    match s.dialog_in_mut(window, |dialog| is(dialog, serial))? {
        Dialog::PersonaPublish(opened) => Some(&mut **opened),
        _ => None,
    }
}

fn dialog_of(s: &App, window: WindowId, serial: u64) -> Option<&Opened> {
    match s.dialog_in(window, |dialog| is(dialog, serial))? {
        Dialog::PersonaPublish(opened) => Some(&**opened),
        _ => None,
    }
}

/// The preparation of a release of the kept version `slot` of the private
/// persona `title`, kept on the computer named `computer`, over window
/// `which`; the keyboard goes back to `return_focus` when it closes. It
/// asks for the verified publishers at once.
pub(crate) fn open(
    s: &mut App,
    which: impl Which,
    slot: SlotReference,
    title: String,
    computer: Option<String>,
    return_focus: String,
) {
    let window = s.windows.id_of(which);
    let generation = s.data.persona_list.generation;
    let mut opened = Opened::new(slot, &title, computer, generation);
    opened.return_focus = Some(return_focus);
    let serial = opened.serial;
    s.open_dialog(window, Dialog::PersonaPublish(Box::new(opened)));
    source::read_publishers(s, window, serial);
}

// --- Drawing ----------------------------------------------------------------------

fn words(said: impl Into<String>, style: TextStyle, ink: rune::Color) -> El {
    text(said.into()).font(style).color(ink).min_w(0.)
}

/// A foot button of dialog `serial` that runs `act` on a press or Return.
fn button(
    s: &InWindow,
    serial: u64,
    part: &str,
    label: &str,
    weight: Weight,
    enabled: bool,
    act: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, label, weight, Size::Form, None, BUTTON_MAX);
    let control = action::button(p, label, weight, Size::Form, enabled)
        .key(key(serial, part))
        .tab_index(BODY_TAB);
    let control = if enabled {
        crate::ui::pressable(control, act)
    } else {
        control
    };
    FootAction::fixed(control, width)
}

/// Close, or Cancel: closes the dialog as Esc does.
fn close_button(s: &InWindow, serial: u64, label: &str) -> FootAction {
    button(
        s,
        serial,
        "close",
        label,
        Weight::Plain,
        true,
        crate::dialog::close_pressed,
    )
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let serial = opened.serial;
    if let Some(release) = opened.release.as_ref()
        && opened.view != View::Prepare
    {
        return release::frame(s, opened, release);
    }
    let (body, actions) = match (opened.preparation.choice(), opened.preparation.stage()) {
        (_, Stage::Prepared(written)) => {
            let (body, mut actions) = prepare::manifest(s, opened, written);
            actions.push(release::review_release_button(s, opened));
            (body, actions)
        }
        (_, Stage::Unchanged) => publisher::note(
            s,
            serial,
            rules::unchanged_headline(&opened.title),
            Some(rules::UNCHANGED_ADVICE.into()),
            None,
            vec![close_button(s, serial, CLOSE)],
        ),
        (Choice::One(_) | Choice::Several { .. }, _) => prepare::form(s, opened),
        (choice, _) => publisher::draw(s, opened, choice),
    };
    let title = prepare_title(&opened.title);
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions = actions;
    Frame {
        width: opened.width(),
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        // The form and the written notes can both exceed a small window.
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

/// Check again's words and key, shared by the views that offer it.
const CHECK_AGAIN_PART: &str = "check-again";

fn check_again_button(
    s: &InWindow,
    serial: u64,
    act: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> FootAction {
    button(
        s,
        serial,
        CHECK_AGAIN_PART,
        CHECK_AGAIN,
        Weight::Primary,
        true,
        act,
    )
}
