//! The preparation's form: the publisher, the package the release is
//! named as, and the version, license, source and changes the person types; the
//! words under it that say where a pressed preparation stands; and, once
//! the folder is written, its manifest.
//!
//! Prepare preview builds the one `persona.publish_prepare` the form
//! stands for (core's `Preparation::request`), passes the input gate with
//! exactly that request, and sends it once. A press on a dialog that was
//! replaced, or over a connection to this computer that was replaced since
//! the dialog opened, sends nothing.

use alfonso_core::panes::persona_authoring::ComputerId;
use alfonso_core::panes::persona_editor::save::{CANCEL, CLOSE, NOT_CONNECTED};
use alfonso_core::panes::persona_publish::prepare::{self as rules, Line};
use alfonso_core::panes::persona_publish::release::manifest_note;
use alfonso_core::wire::persona_authoring::private::RequestKey;
use alfonso_core::wire::persona_authoring::publish::PreparedRelease;
use rune::{El, TextStyle, Tx, col, row, text, text_input};

use super::publisher::{open_menu_for_scene, publisher_row};
use super::{
    Field, INSET, LINE, Opened, STRONG, View, button, close_button, dialog_mut, dialog_of, key,
    source, words,
};
use crate::dialog::{BODY_TAB, Dialog, FootAction};
use crate::panes::catalog::personas::HERE;
use crate::state::{App, InWindow, WindowId};
use crate::ui::SEMIBOLD;
use crate::ui::action::Weight;
use crate::ui::scale::{BODY, RADIUS_CONTROL, S6, S8, S10, TITLE};

/// The room each row's label takes before its control, a field's height and the
/// room between rows.
pub(super) const LABEL_COLUMN: f32 = 110.;
pub(super) const FIELD_HEIGHT: f32 = 31.;
const ROW_GAP: f32 = 15.;
/// Room above a row's label, which sets it half as far below the middle of its
/// field.
const LABEL_NUDGE: f32 = 1.;
/// The form's body: its least height (it grows for longer words), the
/// room above its first row and above the note under the rows.
const FORM_HEIGHT: f32 = 334.;
const FORM_ABOVE: f32 = 22.;
const NOTE_ABOVE: f32 = 22.5;
/// The room above the words that say where a pressed preparation stands.
const STAGE_ABOVE: f32 = 12.;
/// A value in a field or in the manifest's rows.
pub(super) const VALUE: TextStyle = BODY;
/// The room between the manifest's rows, and above them, and the type of a
/// row's label, set on the same line as its value.
const MANIFEST_GAP: f32 = 6.;
const MANIFEST_ABOVE: f32 = 18.;
const ROW_LABEL: TextStyle = TextStyle::new(super::LINE_SIZE, SEMIBOLD).lh(18.);

/// A row of the form: `label` in its column, then `control`. The control
/// speaks its own label.
pub(super) fn labelled(s: &InWindow, label: &str, control: El) -> El {
    let label = text(label.to_owned())
        .font(TITLE)
        .color(s.palette.ink)
        .a11y_hidden();
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .child(
            // The label's own box keeps to its words, so nothing measured of
            // it runs into the field beside it.
            row().w(LABEL_COLUMN).pt(LABEL_NUDGE).child(label),
        )
        .child(control.grow(1.).min_w(0.).shrink())
}

/// A field's box: white with a hairline, as a value to fill reads.
fn field_box(s: &InWindow) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
}

/// The field `field` of dialog `serial` in window `window`, or none when
/// that dialog has closed or been replaced.
fn field_mut(
    s: &mut App,
    window: WindowId,
    serial: u64,
    field: Field,
) -> Option<&mut rune::TextEdit> {
    dialog_mut(s, window, serial).map(|opened| opened.fields.get_mut(field))
}

/// What a text field's change reaches: the field of the dialog it was
/// drawn for, or nothing when that dialog was replaced since.
#[cfg(test)]
pub(crate) fn field_as_drawn(
    s: &mut App,
    window: WindowId,
    serial: u64,
    field: Field,
) -> Option<&mut rune::TextEdit> {
    field_mut(s, window, serial, field)
}

/// A text field the person types in.
fn text_field(s: &InWindow, opened: &Opened, field: Field) -> El {
    let p = &s.palette;
    let (window, serial) = (s.id(), opened.serial);
    let input = text_input(opened.fields.get(field), VALUE)
        .key(key(serial, field.part()))
        .label(field.words())
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .no_focus_ring()
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| s.editor_or_spare(move |s| field_mut(s, window, serial, field)))
        .on_input_change(move |s: &mut App, _: &mut Tx| {
            // What the last press said no longer holds once the form changed.
            if let Some(opened) = dialog_mut(s, window, serial)
                && opened.problem.is_some()
            {
                opened.problem = None;
            }
        });
    if field == Field::Changes {
        let input = input.return_inserts_newline(true).w_full();
        return col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .px(S10)
                    .py(S8)
                    .radius(RADIUS_CONTROL)
                    .fill(p.raised)
                    .border(1., p.control_rule)
                    .border_layout()
                    .focus_within_ring(2., 0., p.control_ring)
                    .child(rune::auto_grow(input, 3, 6)),
            )
            .child(text(rules::CHANGES_HINT).font(LINE).color(p.ink_3).wrap());
    }
    let input = input.single_line();
    let input = if field == Field::Version {
        input.placeholder(rules::NEXT_VERSION, p.ink_3)
    } else {
        input
    };
    field_box(s)
        .focus_within_ring(2., 0., p.control_ring)
        .child(input)
}

/// What the person sees of a value they can't change: in a box with no
/// fill, so it doesn't read as a field to type in.
fn read_only(s: &InWindow, label: &str, value: String) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .border(1., p.rule_2)
        .border_layout()
        .label(format!("{label}, {value}"))
        .child(
            words(value, VALUE, p.ink_2)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}

/// The form, with the publisher picked or shown, and its foot.
pub(super) fn form(s: &InWindow, opened: &Opened) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let (window, serial) = (s.id(), opened.serial);
    let computer = opened.computer.as_deref();
    let stage = opened.preparation.stage();
    let package = labelled(
        s,
        rules::PACKAGE,
        read_only(s, rules::PACKAGE, rules::package_shown(&opened.slot.slug)),
    );
    let fields = Field::ALL.map(|field| labelled(s, field.words(), text_field(s, opened, field)));
    let said = opened
        .problem
        .clone()
        .map(|problem| (problem, true))
        .or_else(|| {
            stage
                .words(&opened.title, computer)
                .map(|said| (said, stage.alert()))
        });
    let body = col()
        .key(key(serial, "form"))
        .w_full()
        .min_w(0.)
        .min_h(FORM_HEIGHT)
        .px(INSET)
        .pt(FORM_ABOVE)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(ROW_GAP)
                .child(publisher_row(s, opened))
                .child(package)
                .children(fields),
        )
        .child(
            col().w_full().min_w(0.).pt(NOTE_ABOVE).child(
                words(rules::prepare_note(computer), LINE, p.ink_3)
                    .shrink()
                    .wrap(),
            ),
        )
        .children(said.map(|(said, alert)| {
            let line = words(said, LINE, if alert { p.danger } else { p.ink })
                .shrink()
                .wrap();
            col().w_full().min_w(0.).pt(STAGE_ABOVE).child(if alert {
                line.role("alert")
            } else {
                line
            })
        }));
    let actions = vec![
        close_button(s, serial, CANCEL),
        button(
            s,
            serial,
            "prepare",
            rules::PREPARE_PREVIEW,
            Weight::Primary,
            !stage.waiting(),
            move |s: &mut App, tx: &mut Tx| prepare(s, window, serial, tx),
        ),
    ];
    (body, actions)
}

/// The written release's manifest, every member in a row, and the folder.
/// Under it, that nothing is published yet while no publication may have
/// reached the Catalog, otherwise where the publication stands; and why the
/// last press sent nothing.
pub(super) fn manifest(
    s: &InWindow,
    opened: &Opened,
    release: &PreparedRelease,
) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let serial = opened.serial;
    let (note, alert) = manifest_note(
        opened.release.as_ref(),
        &opened.title,
        opened.computer.as_deref(),
    );
    let note = words(note, LINE, if alert { p.danger } else { p.ink_3 })
        .shrink()
        .wrap();
    let problem = opened.problem.clone().map(|problem| {
        col()
            .w_full()
            .min_w(0.)
            .pt(STAGE_ABOVE)
            .child(words(problem, LINE, p.danger).shrink().wrap().role("alert"))
    });
    let rows = rules::manifest_lines(release)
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
        .key(key(serial, "manifest"))
        .w_full()
        .min_w(0.)
        .min_h(FORM_HEIGHT)
        .px(INSET)
        .pt(FORM_ABOVE)
        .child(
            words(
                rules::prepared_headline(opened.computer.as_deref()),
                STRONG,
                p.ink,
            )
            .shrink()
            .wrap(),
        )
        .child(
            col()
                .w_full()
                .min_w(0.)
                .pt(MANIFEST_ABOVE)
                .gap(MANIFEST_GAP)
                .children(rows),
        )
        .child(col().w_full().min_w(0.).pt(NOTE_ABOVE).child(if alert {
            note.role("alert")
        } else {
            note
        }))
        .children(problem);
    (body, vec![close_button(s, serial, CLOSE)])
}

/// A fresh request key for one press.
fn fresh_key() -> RequestKey {
    RequestKey::new(&alfonso_core::wire::outbox::new_id()).expect("a new id is never empty")
}

/// Prepare preview: builds the request the form stands for, passes the
/// gate with exactly that request, and sends it once. A form that can't
/// back a request says why and sends nothing. A press drawn on a form that
/// no longer stands, once the folder is written or found unchanged, does
/// nothing at all.
fn prepare(s: &mut App, window: WindowId, serial: u64, tx: &mut Tx) {
    let Some(opened) = dialog_of(s, window, serial) else {
        return;
    };
    let stage = opened.preparation.stage();
    if opened.view != View::Prepare || (!opened.preparation.editable() && !stage.waiting()) {
        return;
    }
    let say = |s: &mut App, said: String| {
        if let Some(opened) = dialog_mut(s, window, serial) {
            opened.problem = Some(said);
        }
    };
    if opened.generation != s.data.persona_list.generation {
        let said = rules::reconnected(opened.computer.as_deref());
        say(s, said);
        return;
    }
    let form = opened.fields.form();
    let request = match opened
        .preparation
        .request(&opened.slot.digest, &form, fresh_key())
    {
        Ok(request) => request,
        Err(problem) => {
            say(s, problem.message());
            return;
        }
    };
    if !source::can_send(s) {
        say(s, NOT_CONNECTED.to_owned());
        return;
    }
    let operation = rules::operation(&ComputerId::new(HERE), &request);
    if !s.allows(&key(serial, "prepare"), &operation, tx) {
        return;
    }
    let Some(opened) = dialog_mut(s, window, serial) else {
        return;
    };
    opened.problem = None;
    let ticket = opened.preparation.sent(request.clone());
    // From now on the folder belongs to the publisher the request names, so
    // no menu of the names may stay open to pick another.
    let anchor = key(serial, "publisher");
    if s.windows
        .get(window)
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&anchor))
    {
        *s.windows.get_mut(window).menu = None;
    }
    source::send_prepare(s, window, serial, ticket, &request);
}

#[cfg(test)]
pub(crate) fn prepare_as_drawn(s: &mut App, window: WindowId, serial: u64, tx: &mut Tx) {
    prepare(s, window, serial, tx);
}

// --- Sample states ---

/// The dialog for Reviewer over the Catalog with Reviewer picked, filled
/// by `fill`, with `publishers` standing in for the service's answer to
/// the read of the verified publishers. Nothing is sent.
pub(super) fn scene(s: &mut App, publishers: &str, fill: impl FnOnce(Opened) -> Opened) {
    use crate::panes::catalog::persona_scenes::{self as catalog, COMPUTER, reviewer};
    catalog::private(s);
    let window = s.windows.first_id();
    let generation = s.data.persona_list.generation;
    let opened = fill(Opened::new(
        reviewer(),
        "Reviewer",
        Some(COMPUTER.into()),
        generation,
    ));
    let serial = opened.serial;
    s.open_dialog(window, Dialog::PersonaPublish(Box::new(opened)));
    source::land_scene_publishers(s, window, serial, publishers);
}

/// The form filled in with sample values.
pub(super) fn filled(opened: Opened) -> Opened {
    opened
        .typed(Field::Version, "1.0.0")
        .typed(Field::License, "MIT")
        .typed(Field::Source, "https://example.org/reviewer")
        .typed(Field::Changes, "Checks project guidelines before reviewing a change.\nPoints to the affected lines in each comment.")
}

/// The form with Studio's one verified publisher.
pub(crate) fn prepare_scene(s: &mut App) {
    scene(s, source::SCENE_ONE, filled);
}

/// The form with two verified publishers and their picker open.
pub(crate) fn publisher_pick_scene(s: &mut App) {
    scene(s, source::SCENE_SEVERAL, filled);
    open_menu_for_scene(s);
}
