//! Draw the schema's form using actual pointers at the selected level: a
//! setting's row on its module's page, and the values of a setting that
//! has many on its own page.

use std::rc::Rc;

use alfonso_core::panes::settings::models::kinds::Kind;
use alfonso_core::panes::settings::{
    self as rules, dependencies, editing, forms, rows, setup, words,
};
use alfonso_core::wire::settings::{DraftKey, DraftPart, EditAction, Field, FieldKind, Schema};
use rune::{Align, Cursor, El, GrowthSpec, Key, Mods, Side, TextStyle, Tx, col, el, row, text};
use serde_json::Value;

use super::pages::personal::{self, Bound, act, act_stage};
use super::{editor, line, models};
use crate::menu::{Item, Opened};
use crate::palette::Palette;
use crate::source::settings_reads::Driver;
use crate::state::{App, Which, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::kit::Tone;
use crate::ui::scale::{
    self, CONTROL_SMALL, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, S16, S24, SETTINGS_ROW_MIN,
};
use crate::ui::{MEDIUM, REGULAR, icon};
use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::routing::OrderRule;

pub(super) mod notes;
pub(super) mod order;
mod paths;
pub(super) mod schedule;
mod source_mark;
#[cfg(test)]
pub(in crate::panes::settings) use source_mark::mark_key as source_mark_key;
mod table;
mod values;
pub(super) use table::{table, table_row_key};
pub(super) use values::values;

pub(super) fn control_key(pane: u64, path: &str) -> String {
    format!("settings-value-{pane}-{path}")
}

pub(super) fn row_key(pane: u64, path: &str) -> String {
    format!("settings-field-{pane}-{path}")
}

/// The key of the room beside the control of the row at `path` that holds
/// the mark saying where its value comes from.
pub(super) fn source_key(pane: u64, path: &str) -> String {
    format!("settings-source-{pane}-{path}")
}

/// Where a folded pane's row starts its words, after the changed bar's
/// three points: twelve points in from the card's edge.
pub(super) const FOLDED_ROW_START: f32 = 9.;

/// One setting's row on its section's card, for the module and level of
/// `key`.
pub(super) fn field(
    s: &App,
    window: WindowId,
    key: &DraftKey,
    pane: u64,
    width: f32,
    field: &Field,
) -> El {
    let view = View {
        s,
        window,
        key,
        pane,
        width,
    };
    view.field(
        field,
        &field.pointer,
        forms::Position::Row,
        &super::routing::row_title(s, key, field),
        Face::Full,
    )
}

struct View<'a> {
    s: &'a App,
    /// The window the form is drawn in, whose opened descriptions and
    /// entries it shows.
    window: WindowId,
    key: &'a DraftKey,
    pane: u64,
    width: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    /// A setting's row on its section's card.
    Full,
    /// A member of a group of named settings, inside its row.
    Member,
}

/// What a row's ↺ arrow does.
enum Arrow {
    /// Takes out the value set at the level shown.
    Clear(rows::Clear),
    /// Sets the default at the level shown, for a value it inherits.
    Reset(rows::DefaultReset),
}

/// How wide a text field draws `text` (its value, or the hint when empty):
/// wide enough to show it whole, from the usual width up to `room`.
impl View<'_> {
    /// The settings page as the window the form is drawn in shows it.
    fn own(&self) -> &super::Views {
        &self.s.windows.get(self.window).panes.settings
    }

    /// What a control on the setting at `path` acts on, as drawn now.
    fn target(&self, path: &str) -> Bound {
        Bound::new(self.s, self.window, self.key, path)
    }

    /// The project whose personal settings `key` drafts, by the scope label
    /// its words and speech name it with ([`personal::scope_label`]). None
    /// for any other draft.
    fn personal_label(&self) -> Option<String> {
        personal::scope_label(self.s, self.key)
    }

    /// Whether the rows of `key` are the person's own settings for a
    /// project held by a draft that lost its proof of the project for
    /// good: they show what the person's file saves, never the draft's
    /// edits, and can't be changed until the draft is discarded.
    fn frozen(&self) -> bool {
        matches!(self.key.part, DraftPart::PersonalProject(_))
            && self
                .s
                .data
                .settings
                .drafts
                .get(self.key)
                .is_some_and(editing::Draft::personal_stranded)
    }
}

/// What a control on the setting at `path` in `key`'s draft acts on, as
/// drawn now.
pub(super) fn target(s: &App, key: &DraftKey, path: &str) -> editing::Target {
    editing::Target::new(
        &s.data.settings,
        super::press_context(s, key, path),
        key,
        path,
    )
}

fn text_width(text: &str, room: f32) -> f32 {
    const USUAL: f32 = 80.;
    // The field's padding and border on both sides, and room for the caret.
    const EDGES: f32 = 22.;
    let words = rune::text::measure(text, &[], scale::BODY, None).0;
    (words.ceil() + EDGES).clamp(USUAL, room.max(USUAL))
}

impl View<'_> {
    fn schema(&self) -> &Schema {
        self.s.data.settings.schemas[&self.key.module_id]
            .as_ref()
            .expect("mounted form schema")
    }

    fn level_line(
        &self,
        field: &Field,
        path: &str,
        role: rows::RowRole,
    ) -> Option<rows::LevelLine> {
        let state = &self.s.data.settings;
        let (listing, _) = Driver::level_registry(&self.s.data);
        let workspaces = listing
            .and_then(|list| list.workspaces.as_deref())
            .unwrap_or_default();
        let module = self.module_title();
        Some(
            rows::LevelRows::new(
                state,
                Driver::level_reads(&self.s.data),
                self.key,
                workspaces,
            )?
            .line(field, path, role, &module),
        )
    }

    fn issue(&self, path: &str) -> Option<&str> {
        if let Some(words) = super::views(self.s, self.window).picker_problems.get(&(
            self.pane,
            self.key.clone(),
            path.to_owned(),
        )) {
            return Some(words);
        }
        self.s
            .data
            .settings
            .drafts
            .get(self.key)?
            .issues()
            .values()
            .find(|issue| issue.path == path)
            .map(|issue| issue.reason.as_str())
            // An issue with no words (an emptied box of the number Fonsos
            // go by) holds back review but shows nothing on the row.
            .filter(|reason| !reason.is_empty())
    }

    fn writable(&self, path: &str) -> bool {
        let review = Driver::level_review(&self.s.data);
        // The person's own settings for a project change only under the
        // page's authority, and neither draft of a project's page changes
        // while the other claims it.
        let page = match personal::press(self.s, self.window, self.key) {
            Some(press) => personal::stands(self.s, self.window, &press),
            None => !matches!(self.key.part, DraftPart::PersonalProject(_)),
        };
        page && !self.frozen()
            && !review.sibling_claims(&self.s.data.settings, self.key)
            && self.s.data.settings.show_pairs.contains_key(self.key)
            && editing::allowed_field(self.schema(), &self.key.level, path).is_some()
            && (!review.locked_for(self.key, Driver::owner(self.s, self.window))
                || super::review::quiet_behind_apply(self.s, self.window, self.key))
            // AI Model Routing's own page holds a change of these settings.
            && !super::routing_page::locks(self.s, self.key)
            // A setting that needs what this computer lacks keeps its value
            // but can't be changed until the need is met.
            && !self.needs().greyed(path)
            // Routing's global pay-per-token fallback, and an account
            // choice whose choices aren't listed, have no control.
            && super::routing::changeable(self.s, self.key, self.schema(), path)
    }

    /// What the module's settings need that this computer lacks, as the
    /// daemon said with the settings the level shows.
    fn needs(&self) -> dependencies::Needs<'_> {
        let shown = Driver::level_reads(&self.s.data).shown(&self.s.data.settings, self.key);
        dependencies::Needs::new(
            self.schema(),
            shown.map_or(&[][..], |show| show.dependencies.as_slice()),
        )
    }

    /// Why the list at `path`, inside another list's item, can't be
    /// changed at the level shown.
    fn list_refusal(&self, path: &str) -> Option<String> {
        rows::LevelRows::new(
            &self.s.data.settings,
            Driver::level_reads(&self.s.data),
            self.key,
            &[],
        )?
        .list_refusal(path)
    }

    /// The most a text field may take: the row's width less its padding and,
    /// in a list, the item's handle and Remove. Beside a setting's words it
    /// leaves the words most of the row, as a field under them needn't.
    fn text_room(&self, in_list: bool) -> f32 {
        let row = self.width - 32.;
        if in_list {
            row - 140.
        } else if self.width < 440. {
            row - 40.
        } else {
            row * 0.55
        }
    }

    fn field(
        &self,
        field: &Field,
        path: &str,
        position: forms::Position,
        title: &str,
        face: Face,
    ) -> El {
        let Some(mut marks) = self.level_line(field, path, rows::RowRole::Field(position)) else {
            return el();
        };
        let frozen = self.frozen();
        if frozen {
            // Only what the person's own file saves at the member's exact
            // place, else the member's default: never the stranded draft's
            // edits, and nothing to take out or put back.
            let saved = Driver::level_reads(&self.s.data)
                .shown(&self.s.data.settings, self.key)
                .and_then(|show| rules::project_rows::saved(show, path))
                .cloned();
            marks.tag = Some(if saved.is_some() {
                rows::Tag::SetHere
            } else {
                rows::Tag::Default
            });
            marks.preview = rows::Preview::Value(saved.or_else(|| field.default.clone()));
            marks.source = None;
            marks.remove = false;
            marks.clear = None;
            marks.reset = None;
        }
        let s = self.s;
        let p = &s.palette;
        let pane = self.pane;
        let shape = forms::form(field, position);
        let full = face == Face::Full;
        // A setting whose values open their own page says only its own
        // sentence; what each of its values means is said on that page. A
        // preferred account order on the Routing page says instead what the
        // order does under the account selection that applies to it.
        let opens = rows::opens_page(field);
        let description = super::routing::order_about(s, self.key, self.schema(), path)
            .map(str::to_owned)
            .or_else(|| {
                if opens {
                    field.description.clone()
                } else {
                    rows::description(field)
                }
            });
        let value = match &marks.preview {
            rows::Preview::Value(value) => value.as_ref(),
            rows::Preview::ReadingAbove => None,
        };
        let is_key = shape == forms::Form::Key;
        // A value the reply left out, or one this setting doesn't take, has
        // no working control: a switch would read it as Off.
        let tag = marks.tag.clone();
        let usable = tag.as_ref().is_none_or(rows::Tag::usable);
        let key_is_opaque = is_key
            && matches!(
                s.data.settings.credential_keys.line(value),
                setup::KeyLine::ReadOnly { .. }
            );
        let enabled =
            self.writable(path) && marks.preview.notice().is_none() && !key_is_opaque && usable;
        let invalid = self.issue(path).filter(|_| !frozen);
        // A setting that needs what this computer lacks, or that sits in a
        // group that does, is greyed: its words and value take the faint
        // ink and it has no control. Its own need is said under it.
        let needs = self.needs();
        let greyed = needs.greyed(path);
        let need_lines = needs.lines(path);
        // A group that holds one setting, with nothing of its own to say
        // here, is drawn as that setting's row. The group's key stays
        // around the row, so a search or a pick that names the group still
        // finds it, and the setting's control, help, source, reset and
        // warnings act at the setting's own pointer.
        let notes = notes::of(s, self.key, path);
        let said = !notes.is_empty()
            || marks.preview.notice().is_some()
            || marks.change_at.is_some()
            || invalid.is_some()
            || !need_lines.is_empty();
        if let Some((group, only, at)) = self.single_control(path, said) {
            let mut leaf = only.clone();
            leaf.description = rows::single_control_help(group, title, only);
            return col()
                .w_full()
                .min_w(0.)
                .key(row_key(pane, path))
                .child(self.field(&leaf, &at, position, &rules::label_of(only), face));
        }
        let (ink, value_ink) = if greyed {
            (p.ink_3, p.ink_3)
        } else {
            (p.ink, p.ink_2)
        };
        // A setting with many values says how many, and its values have a
        // page of their own.
        let (control, detail, note) = if marks.preview.notice().is_some() {
            (None, None, None)
        } else if !usable {
            // No control and no value: one the reply wrote wrong is never
            // shown as if it were the setting's. The tag and the line under
            // the words say why, with the way to read it again.
            (None, None, None)
        } else if opens {
            (
                Some(self.opener(field, path, title, value, !frozen)),
                None,
                None,
            )
        } else {
            match shape {
                forms::Form::Scalar(scalar) if enabled => (
                    Some(self.scalar(field, path, title, (value, false), scalar, None)),
                    None,
                    None,
                ),
                forms::Form::Json if enabled => {
                    let draft = s.data.settings.drafts.get(self.key);
                    let json = draft.and_then(|draft| draft.json_text(path));
                    let details = json.map(|text| {
                        editor::json(
                            &crate::state::InWindow::new(s, self.window),
                            pane,
                            self.key,
                            path,
                            title,
                            text,
                            draft.is_some_and(|draft| {
                                draft
                                    .json_candidate(self.schema(), &self.key.level, path)
                                    .is_some()
                            }),
                        )
                    });
                    let toggle = json.is_none().then(|| {
                        let target = self.target(path);
                        let path = path.to_owned();
                        activate(
                            command(p, "Edit…", Weight::Plain, Size::Compact, true)
                                .label(format!("Edit {title}")),
                            control_key(pane, &path),
                            move |s, tx| {
                                act(s, tx.window_key(), &target, |draft| draft.open_json(&path));
                                crate::ui::focus_when_shown(
                                    tx,
                                    format!("settings-json-{pane}-{path}"),
                                );
                            },
                        )
                    });
                    (
                        Some(
                            row()
                                .gap(S8)
                                .min_w(0.)
                                .shrink()
                                .center_y()
                                .child(value_text(field, value, p))
                                .children(toggle),
                        ),
                        details,
                        None,
                    )
                }
                forms::Form::Key => {
                    let (control, note) = self.credential(path, title, value, enabled);
                    (Some(control), None, note)
                }
                forms::Form::Object | forms::Form::Switches | forms::Form::Group => {
                    (None, Some(self.members(field, path)), None)
                }
                forms::Form::ReadOnly(why) => {
                    (Some(value_in(field, value, value_ink)), None, Some(why))
                }
                _ => (Some(value_in(field, value, value_ink)), None, None),
            }
        };
        // The number Fonsos go by for unanswered questions has its slider
        // under the row's words, drawn whenever the row shows its value and
        // moving only while the row's box takes typing.
        let detail = if super::autonomy::drawn(self.key, field, path) && control.is_some() && !opens
        {
            Some(super::autonomy::slider(
                s,
                self.window,
                pane,
                self.target(path).target,
                title,
                value,
                enabled,
            ))
        } else {
            detail
        };
        let changed = full && !frozen && self.changed(path);
        let words = col()
            .min_w(0.)
            .grow(1.)
            .shrink()
            .gap(S2)
            .child({
                let title = line(title, 14., MEDIUM, ink)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere();
                match &notes.tag {
                    Some(tag) => row()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(title)
                        .child(notes::tag(s, tag)),
                    None => title,
                }
            })
            .children(description.as_deref().map(|text| described(text, p)))
            .children(need_lines.iter().map(|text| secondary(text, p)))
            // The tag beside the value says whose it is. Where the person's
            // change takes the value out, this says whose value shows then.
            .children(
                marks
                    .source
                    .as_deref()
                    .filter(|_| tag == Some(rows::Tag::Edited))
                    .map(|text| secondary(text, p)),
            )
            .children(self.why_none(tag.as_ref(), path))
            .children(
                super::routing::why_fixed(s, self.key, self.schema(), path)
                    .map(|why| secondary(why, p)),
            )
            .children(
                super::routing::follows_line(s, self.key, self.schema(), field, path, tag.as_ref())
                    .map(|line| secondary(line, p)),
            )
            .children(
                super::routing::direction_note(s, self.key, self.schema(), path)
                    .map(|note| secondary(note, p)),
            )
            .children(
                super::routing::list_lines(s, self.key, path)
                    .into_iter()
                    .map(|line| secondary(line, p)),
            )
            .children(marks.change_at.map(|text| secondary(text, p)))
            .children(field.deprecated.then(|| secondary("Deprecated", p)))
            .children(
                marks
                    .preview
                    .notice()
                    .or(note)
                    .map(|text| secondary(text, p)),
            )
            .children(invalid.map(|why| danger(why, p)))
            // What an update brought to the setting.
            .children(notes.lines.iter().map(|note| {
                notes::line(
                    s,
                    note,
                    &notes::At {
                        pane,
                        path,
                        module: &self.key.module_id,
                        title,
                        value,
                        enabled,
                        target: self.target(path),
                    },
                )
            }))
            // What a change someone made in the settings file sets, while
            // it waits for approval.
            .children(
                s.data
                    .settings_waiting
                    .waiting
                    .marks(&self.key.module_id, &self.key.level)
                    .remove(path)
                    // The service's own sentence says that the line waits.
                    .filter(|_| !notes.waits())
                    .map(|words| super::file_change::mark(&words, p)),
            )
            // When a change takes effect, said once the row is changed.
            .children(
                marks
                    .applies
                    .as_deref()
                    .filter(|_| changed)
                    .map(|text| applies_note(text, p)),
            );
        // A routing account order changes only through its own page's
        // controls, which keep to the order's rules; its row has no arrow.
        let order = super::routing::order_rule(s, self.key, path) != OrderRule::Generic;
        let arrow = (enabled && !order)
            .then(|| {
                marks
                    .clear
                    .map(Arrow::Clear)
                    .or(marks.reset.map(Arrow::Reset))
            })
            .flatten()
            .map(|arrow| self.arrow(field, path, title, arrow));
        // Where the value comes from shows as a quiet mark, in a room every
        // row with a control keeps, so controls and arrows line up; a tag
        // that asks for attention keeps its words before the arrow, and its
        // room stays empty. A value the person's own file saves for a
        // project says so by that project's name.
        let source = tag.as_ref().and_then(|tag| {
            let quiet = tag.quiet(&self.key.level)?;
            Some(match (tag, self.personal_label()) {
                (rows::Tag::SetHere, Some(label)) => {
                    let said = personal::saved_in(&label);
                    rows::source::Quiet {
                        tip: Some(said.clone()),
                        spoken: said,
                        ..quiet
                    }
                }
                _ => quiet,
            })
        });
        let tag_mark = if source.is_some() {
            None
        } else {
            tag_of(s, tag.as_ref())
        };
        let has_controls = control.is_some() || arrow.is_some() || tag_mark.is_some();
        let mark_key = source_key(pane, path);
        let slot = has_controls.then(|| source_mark::slot(s, source.as_ref(), mark_key.clone()));
        let controls = row()
            .min_w(0.)
            .shrink()
            .min_h(28.)
            .gap(S6)
            .center_y()
            .children(tag_mark)
            .children(arrow)
            .children(slot)
            .children(control);
        let heading = if has_controls && self.width < 440. {
            col()
                .w_full()
                .min_w(0.)
                .gap(S6)
                .child(words)
                .child(controls)
        } else {
            row()
                .w_full()
                .min_w(0.)
                .gap(S24)
                .center_y()
                .child(words)
                .children(has_controls.then_some(controls))
        };
        let folded = super::fit(self.pane).folded;
        // The Fonso browser setting says under it whether Google Chrome is
        // ready on this computer.
        let browser =
            (full && self.key.module_id == rules::browser::MODULE && path == rules::browser::MODE)
                .then(|| super::browser::status(s, self.window, pane, value))
                .flatten();
        let content = col()
            .w_full()
            .min_w(0.)
            // A row keeps its minimum height, its words centred, however short they
            // are.
            .min_h(if full { SETTINGS_ROW_MIN } else { 0. })
            .justify_center()
            .gap(S8)
            // A row's changed bar takes the first points of its left room. A folded
            // pane's rows keep less room around their words.
            .pl(if !full {
                S8
            } else if folded {
                FOLDED_ROW_START
            } else {
                13.
            })
            .pr(if !full {
                S8
            } else if folded {
                S12
            } else {
                S16
            })
            .py(if !full {
                S6
            } else if folded {
                S10
            } else {
                S12
            })
            .child(heading)
            .children(browser)
            .children(detail);
        let body = if full {
            washed(content, changed, p)
        } else {
            row().w_full().min_w(0.).child(content)
        };
        let target =
            (opens && !frozen).then(|| Page::Values(self.key.module_id.clone(), path.to_owned()));
        let body = body
            .key(row_key(pane, path))
            .role("group")
            .label(title)
            // A greyed row takes the keyboard, so a screen reader reads why
            // it can't be changed, its group's reason included.
            .focusable(
                greyed
                    || invalid.is_some()
                        && matches!(
                            shape,
                            forms::Form::Object | forms::Form::Switches | forms::Form::Group
                        ),
            );
        // A screen reader hears where the value comes from in words, the
        // module's default included, before why a greyed row can't change.
        let said = source.as_ref().map(|source| source.spoken.as_str());
        let reasons = greyed.then(|| needs.reasons(path).join(" "));
        let body = match (said, reasons) {
            (Some(said), Some(why)) => body.description(format!("{said}. {why}")),
            (Some(said), None) => body.description(said),
            (None, Some(why)) => body.description(why),
            (None, None) => body,
        };
        // The mark's words show while the pointer rests on the row, and at
        // once while the keyboard is on the row's control.
        let at = ResetTarget {
            key: self.key.clone(),
            pane,
            path: path.to_owned(),
        };
        let keyboard = s.panes.settings.source_focus.as_ref() == Some(&at)
            && !*s.windows.get(self.window).pointer_led;
        let body = match source.and_then(|source| source.tip) {
            Some(tip) => body.help(tip).help_anchor(mark_key).help_open(keyboard),
            None => body,
        }
        .on_focus_within_change(move |s: &mut App, on, _| {
            mark(&mut s.panes.settings.source_focus, &at, on)
        });
        // A scene puts the keyboard on this row's control, with its ring,
        // once the row is laid out, as a Tab to it would.
        let body = if s.panes.settings.scene_focus.as_deref() == Some(path) {
            let control = control_key(pane, path);
            body.on_layout_tx(move |s: &mut App, _, tx| {
                if s.panes.settings.scene_focus.take().is_some() {
                    tx.focus(control.clone(), true);
                }
            })
        } else {
            body
        };
        body.min_h(if full { 56. } else { 37. })
            .cursor(if target.is_some() {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if let Some(page) = &target {
                    super::go(s, pane, page.clone(), tx);
                }
            })
    }

    /// The name of the module whose settings the form shows, as the person
    /// reads it.
    fn module_title(&self) -> String {
        rules::module_row(&self.s.data.settings, &self.key.module_id)
            .map(|row| rules::module_title(row, &self.s.data.module_names))
            .unwrap_or_default()
    }

    /// Why the row at `path` has no value this app can use, and the link
    /// that reads its module's settings at this scope again. Nothing for a
    /// row whose value can be used.
    fn why_none(&self, tag: Option<&rows::Tag>, path: &str) -> Option<El> {
        let tag = tag.filter(|tag| !tag.usable())?;
        let module = self.module_title();
        let p = &self.s.palette;
        Some(
            row()
                .min_w(0.)
                .shrink()
                .flex_wrap()
                .gap(S4)
                .center_y()
                .children(tag.reason(&module).map(|why| secondary(why, p)))
                .child(read_again(
                    self.s,
                    self.key,
                    read_again_key(self.pane, path),
                    &module,
                )),
        )
    }

    /// Whether the person changed this row and hasn't had it approved: an
    /// edit at or inside it, or typing that is still being finished.
    fn changed(&self, path: &str) -> bool {
        let Some(draft) = self.s.data.settings.drafts.get(self.key) else {
            return false;
        };
        draft
            .held()
            .iter()
            .any(|edit| under(path, &edit.path) || under(&edit.path, path))
            || draft.typed_text(path).is_some()
            || draft
                .issues()
                .values()
                .any(|issue| under(path, &issue.path))
    }

    /// The end of a row whose values open their own page: how many it
    /// holds, and a chevron. A row that can't open its page now (`active`
    /// false) still says what it holds.
    fn opener(
        &self,
        field: &Field,
        path: &str,
        title: &str,
        value: Option<&Value>,
        active: bool,
    ) -> El {
        let p = &self.s.palette;
        // A routing account order says what it holds in its own words, the
        // same its page's summary uses, never by listing account ids.
        let summary = super::routing::order_caption(self.s, self.key, path)
            .or_else(|| {
                // A count of unnamed entries omits the audio settings, even
                // when the person has changed both of them.
                (self.key.module_id == "colliculus"
                    && path == "/privacy"
                    && !field.children.is_empty())
                .then(|| "Spelling hints and other media".to_owned())
            })
            .unwrap_or_else(|| rows::count_summary(field, value));
        let page = Page::Values(self.key.module_id.clone(), path.to_owned());
        let pane = self.pane;
        let face = row()
            .role("link")
            .label(format!("{title}: {summary}"))
            .focusable(true)
            .cursor(Cursor::Pointer)
            .min_w(0.)
            .shrink()
            .gap(S6)
            .center_y()
            .child(
                line(&summary, 13., REGULAR, p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .child(icon(&crate::icons::CHEVRON_RIGHT, 15., p.ink_4).a11y_hidden());
        if !active {
            return face.focusable(false).cursor(Cursor::Default);
        }
        activate(face, control_key(pane, path), move |s, tx| {
            super::go(s, pane, page.clone(), tx)
        })
    }

    /// The setting drawn in place of the group at `path`, with the group as
    /// its module declares it and the setting's pointer: the group's one
    /// setting ([`rows::single_control`]), while the setting shows by the
    /// rule a press on it meets ([`rows::member_shows`]) and the group has
    /// nothing of its own to say at the level shown. `said` is whether the
    /// group's row has a notice, a reason it can't be changed here, a
    /// problem or a need to tell; a change waiting in the settings file or
    /// a line of Routing's at the group keeps it too. None draws the group
    /// as it is.
    fn single_control(&self, path: &str, said: bool) -> Option<(&Field, &Field, String)> {
        let s = self.s;
        let schema = self.schema();
        let group = editing::known_field(schema, path)?;
        let only = rows::single_control(group)?;
        let at = rows::member_path(group, path, only);
        let quiet = !said
            && !s
                .data
                .settings_waiting
                .waiting
                .marks(&self.key.module_id, &self.key.level)
                .contains_key(path)
            && super::routing::why_fixed(s, self.key, schema, path).is_none()
            && super::routing::direction_note(s, self.key, schema, path).is_none()
            && super::routing::list_lines(s, self.key, path).is_empty()
            && !rows::outside_project(schema, &self.key.level, &at);
        if !quiet {
            return None;
        }
        let rows = rows::LevelRows::new(
            &s.data.settings,
            Driver::level_reads(&s.data),
            self.key,
            &[],
        );
        let value_of = |at: &str| rows.as_ref().and_then(|rows| rows.value(at));
        let sight = rows::Sight {
            at: super::depth(s),
            reveal: self.reveal(),
            value_of: &value_of,
        };
        rows::member_shows(schema, path, group, only, &sight).then_some((group, only, at))
    }

    /// The setting a search led this module's page to, which shows
    /// whatever the switch shows.
    fn reveal(&self) -> Option<&str> {
        self.own()
            .reveal
            .as_ref()
            .filter(|reveal| reveal.module == self.key.module_id)
            .map(|reveal| reveal.path.as_str())
    }

    fn members(&self, field: &Field, path: &str) -> El {
        let p = &self.s.palette;
        let rows = rows::LevelRows::new(
            &self.s.data.settings,
            Driver::level_reads(&self.s.data),
            self.key,
            &[],
        );
        let value_of = |at: &str| rows.as_ref().and_then(|rows| rows.value(at));
        let sight = rows::Sight {
            at: super::page_depth(self.s, self.window),
            reveal: self.reveal(),
            value_of: &value_of,
        };
        col()
            .w_full()
            .min_w(0.)
            .padding(S4)
            .radius(8.)
            .fill(p.sheet_2)
            .children(
                field
                    .children
                    .iter()
                    // The same rule decides whether a press on a member
                    // still reaches it ([`super::act`]). Only a project's
                    // page draws a member only a project can change.
                    .filter(|child| rows::member_shows(self.schema(), path, field, child, &sight))
                    .filter(|child| {
                        !rows::outside_project(
                            self.schema(),
                            &self.key.level,
                            &rows::member_path(field, path, child),
                        )
                    })
                    .map(|child| {
                        self.field(
                            child,
                            &rows::member_path(field, path, child),
                            forms::Position::Row,
                            &rules::label_of(child),
                            Face::Member,
                        )
                    }),
            )
    }

    /// The reset arrow: it shows only while pressing it would change the
    /// value, and says what it puts back.
    fn arrow(&self, field: &Field, path: &str, title: &str, arrow: Arrow) -> El {
        let p = &self.s.palette;
        let target = ResetTarget {
            key: self.key.clone(),
            pane: self.pane,
            path: path.into(),
        };
        let id = target.anchor();
        let (spoken, edit) = arrow_says(self.s, self.key, field, arrow);
        let control = self.target(path);
        let focus = target.clone();
        let hover = target;
        let face = icon_button(reset_icon(), p)
            .label(format!("{title}. {spoken}"))
            .on_hover_change(move |s: &mut App, over, _| {
                mark(&mut s.panes.settings.reset_hover, &hover, over)
            })
            .on_focus_within_change(move |s: &mut App, on, _| {
                mark(&mut s.panes.settings.reset_focus, &focus, on)
            });
        activate(face, id, move |s, tx| {
            act_stage(s, tx.window_key(), &control, edit.clone());
        })
    }
    fn scalar(
        &self,
        field: &Field,
        path: &str,
        title: &str,
        (value, show_default): (Option<&Value>, bool),
        kind: forms::Scalar,
        list: Option<(&str, usize, usize, bool)>,
    ) -> El {
        let p = &self.s.palette;
        let address =
            list.map(|(parent, index, len, ordered)| (parent.to_owned(), index, len, ordered));
        let control = control_key(self.pane, path);
        let window = self.window;
        // A list's item acts only while its place still holds the item as
        // drawn; typing in it follows the text box, which keeps its words.
        let typing = self.target(path);
        let pressed = match list {
            Some(_) => typing.clone().item(value.cloned()),
            None => typing.clone(),
        };
        let set = move |s: &mut App, value: Value| {
            if let Some((parent, index, _, _)) = &address {
                act(s, window, &pressed, |draft| {
                    draft.list_edit(parent, editing::ListEdit::Set(*index, value))
                });
            } else {
                act_stage(s, window, &pressed, EditAction::Set(value));
            }
        };
        let reorder = list
            .filter(|(_, _, _, ordered)| *ordered)
            .map(|(parent, index, len, _)| {
                (
                    self.target(&item_path(parent, index)).item(value.cloned()),
                    parent.to_owned(),
                    index,
                    len,
                    self.pane,
                )
            });
        let keys = move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
            reorder
                .as_ref()
                .is_some_and(|target| reorder_key(s, target, ev, tx))
        };
        let fallback = (show_default && value.is_none())
            .then_some(field.default.as_ref())
            .flatten();
        match kind {
            // This setting controls a download on this computer. An ordinary
            // list of ids can't tell whether the model is installed or can run.
            _ if list.is_none()
                && self.key.part == DraftPart::Module
                && self.key.level == alfonso_core::wire::settings::Level::User
                && self.key.module_id == "colliculus"
                && path == "/local_speech_model" =>
            {
                let opener = control.clone();
                let change =
                    crate::ui::action::button(p, "Change…", Weight::Plain, Size::Compact, true)
                        .focus_on_press()
                        .label(format!("Change {title}"))
                        .has_popup(rune::HasPopup::Dialog);
                activate_with(
                    change,
                    control,
                    move |s, tx| {
                        crate::dialog::speech_model::open(s, &opener, tx);
                    },
                    keys,
                )
            }
            forms::Scalar::Path(kind) => self.path_control(path, title, value, kind, list, keys),
            // A list's item keeps the text box: the control drafts a
            // setting's own value, never one item of a list.
            forms::Scalar::Schedule if list.is_none() => {
                self.schedule_control(path, title, value, keys)
            }
            forms::Scalar::Model if !self.types_model(path) => {
                let label = value.and_then(Value::as_str).unwrap_or(words::CHOOSE);
                let shown = (value, label);
                models::control(self.s, self.key, self.pane, path, shown, list, keys)
            }
            _ if self.picks_model(field, path) => {
                // A value set by hand that isn't among a setting's own
                // models reads as a prompt, as in a menu. One provider's
                // model reads by its id, whether or not it is listed here.
                let current = value
                    .or(fallback)
                    .filter(|value| field.choices.is_empty() || field.choices.contains(value));
                let label = current.map_or_else(
                    || words::CHOOSE.to_owned(),
                    |value| match value.as_str() {
                        Some(id) if field.choices.is_empty() => id.to_owned(),
                        _ => rows::choice_label(field, value),
                    },
                );
                let label = if label.is_empty() {
                    words::EMPTY_BOX
                } else {
                    &label
                };
                let shown = (value, label);
                models::control(self.s, self.key, self.pane, path, shown, list, keys)
            }
            forms::Scalar::Switch => {
                let Some(current) = value.or(fallback) else {
                    // A switch no one has set has neither On nor Off: it
                    // reads "Not set" until the person picks one.
                    let anchor = control.clone();
                    return activate_with(
                        dropdown(rules::NOT_SET, p).label(title),
                        control,
                        move |s, tx| unset_switch_menu(anchor.clone(), set.clone()).show(s, tx),
                        keys,
                    );
                };
                let on = current == &Value::Bool(true);
                activate_with(
                    switch(on, p).label(title).focusable(true).opacity(
                        if show_default && value.is_none() {
                            0.5
                        } else {
                            1.
                        },
                    ),
                    control,
                    move |s, _| set(s, Value::Bool(!on)),
                    keys,
                )
            }
            forms::Scalar::Menu => {
                let options = field.choices.clone();
                let unmet = unmet_choices(&self.needs(), field, path);
                let selection =
                    value.and_then(|value| options.iter().position(|choice| choice == value));
                // An unset choice, or a new key's blank that is none of the
                // choices, reads as a prompt in the dropdown, never as "Not
                // set" drawn like a button or as nothing at all.
                let current = value
                    .or(fallback)
                    .filter(|value| options.contains(value))
                    .map_or_else(
                        || words::CHOOSE.into(),
                        |value| rows::choice_label(field, value),
                    );
                let anchor = control.clone();
                let field = field.clone();
                activate_with(
                    dropdown(&current, p).label(title),
                    control,
                    move |s, tx| {
                        choice_menu(anchor.clone(), &field, selection, &unmet, set.clone())
                            .show(s, tx);
                    },
                    keys,
                )
            }
            _ => {
                let typed = self
                    .s
                    .data
                    .settings
                    .drafts
                    .get(self.key)
                    .and_then(|draft| draft.typed_text(path));
                let numeric = matches!(field.kind, FieldKind::Number | FieldKind::Integer);
                let settles = (numeric || kind == forms::Scalar::Union)
                    && typed.is_some()
                    && self.issue(path).is_none();
                // The number Fonsos go by shows the stop its slider's knob
                // is held at, and otherwise its exact number in full.
                let level = super::autonomy::drawn(self.key, field, path);
                let held = level
                    .then(|| super::autonomy::held(self.s, window, &typing.target))
                    .flatten();
                let text = held
                    .map(|at| at.to_string())
                    .or_else(|| typed.map(str::to_owned))
                    .or_else(|| {
                        value.map(|value| {
                            level
                                .then(|| super::autonomy::text_of(value))
                                .flatten()
                                .unwrap_or_else(|| rows::field_text(field, value))
                        })
                    })
                    .unwrap_or_default();
                // The faint words in an empty box: the default it falls back
                // to, "Empty" for a text set to nothing, or "Not set".
                let hint = match (fallback, value) {
                    (Some(fallback), _) => rows::field_text(field, fallback),
                    (None, Some(Value::String(text))) if text.is_empty() => words::EMPTY_BOX.into(),
                    (None, None) if list.is_none() => rules::NOT_SET.into(),
                    _ => String::new(),
                };
                let width = text_width(
                    if text.is_empty() { &hint } else { &text },
                    self.text_room(list.is_some()),
                );
                let list = list.map(|(parent, index, _, _)| (parent.to_owned(), index));
                let text = if numeric && typed.is_none() {
                    crate::ui::number_edit::app_digits(&text)
                } else {
                    text
                };
                let input = editor::Input {
                    name: control,
                    label: title.into(),
                    text,
                    invalid: self.issue(path).is_some(),
                };
                let settle = settles.then(|| typing.clone());
                let boxed = input.boxed(
                    self.s,
                    self.pane,
                    width,
                    &hint,
                    numeric,
                    move |s, text| {
                        act(s, window, &typing, |draft| {
                            if let Some((parent, index)) = &list {
                                draft.list_edit(parent, editing::ListEdit::Type(*index, &text))
                            } else {
                                draft.type_value(typing.path(), &text)
                            }
                        });
                    },
                    keys,
                );
                match settle {
                    Some(settle) => boxed.on_focus_within_change(move |s: &mut App, focused, _| {
                        if !focused {
                            act(s, window, &settle, |draft| {
                                draft.settle_typing(settle.path())
                            });
                        }
                    }),
                    None if self.types_model(path) => {
                        boxed.on_focus_within_change(move |s: &mut App, focused, _| {
                            if !focused && let Some(own) = s.windows.find_mut(window) {
                                own.panes.settings.typed_model = None;
                            }
                        })
                    }
                    None => boxed,
                }
            }
        }
    }

    /// Whether the person asked to type the id of the model at `path`, as
    /// where nothing lists it or to add a thinking level: the setting has a
    /// text box then, until the keyboard leaves it.
    fn types_model(&self, path: &str) -> bool {
        self.own()
            .typed_model
            .as_ref()
            .is_some_and(|(key, at)| key == self.key && at == path)
    }

    /// Whether the setting `field` at `path` holds one of a closed set of
    /// models, or a model's id alone, and so opens the model dialog in place
    /// of its menu or text box. That dialog edits the draft of the page, so a
    /// row of the person's own settings for a project keeps its control.
    fn picks_model(&self, field: &Field, path: &str) -> bool {
        self.key.part == DraftPart::Module
            && !self.types_model(path)
            && matches!(
                Kind::of(path, field),
                Some(Kind::Closed(_) | Kind::Of(_) | Kind::Id)
            )
    }

    fn credential(
        &self,
        path: &str,
        title: &str,
        value: Option<&Value>,
        enabled: bool,
    ) -> (El, Option<&'static str>) {
        let key = self.key.clone();
        let path = path.to_owned();
        let p = &self.s.palette;
        let base = row().min_w(0.).shrink().gap(S8).center_y();
        let seen = (key.clone(), path.clone());
        // The key row in sight is recorded for the window that drew it, so
        // that window's poll reads the vault's keys.
        let window = self.window;
        let base = base.on_layout_tx(move |s: &mut App, _, _| {
            let Some(own) = s.windows.find(window) else {
                return;
            };
            let own = &own.panes.settings;
            if own.seen_keys.borrow_mut().insert(seen.clone()) {
                *own.key_row.borrow_mut() = Some(seen.clone());
                s.wake_for_poll();
            }
        });
        match self.s.data.settings.credential_keys.line(value) {
            setup::KeyLine::Key {
                text,
                warning,
                can_pick,
            } => {
                let pane = self.pane;
                let pick = (enabled && can_pick).then(|| {
                    activate(
                        action(words::PICK_KEY, p).label(format!("{} {title}", words::PICK_KEY)),
                        control_key(pane, &path),
                        move |s, tx| {
                            Driver::refresh_keys(s);
                            super::nav::open_keys(s, pane, key.clone(), path.clone(), tx);
                        },
                    )
                });
                (
                    base.children(text.map(|text| secondary(text, p)))
                        .children(pick),
                    warning,
                )
            }
            setup::KeyLine::ReadOnly { notice, .. } => (base, Some(notice)),
        }
    }
}

const LIST_PITCH: f32 = 41.;
/// An ordered list's item a reorder moves: what it acts on (the item, as
/// drawn), the list's pointer, the item's index, the list's length and the
/// pane.
type Reorder = (Bound, String, usize, usize, u64);

fn item_path(path: &str, index: usize) -> String {
    editing::join(path, &index.to_string())
}

fn reorder_handle(p: &Palette, target: Reorder) -> El {
    let (_, list, index, _, pane) = &target;
    let key = handle_key(*pane, list, *index);
    let label = format!("Move item {}", index + 1);
    let face = action(&format!("⠿  {}", index + 1), p);
    let drag_target = target.clone();
    face.key(key)
        .label(label)
        .on_key(move |s: &mut App, ev, tx| reorder_key(s, &target, ev, tx))
        .on_drag(move |s: &mut App, drag, tx| {
            if drag.phase == rune::Phase::Up && !drag.cancelled() {
                reorder(s, &drag_target, (drag.dy / LIST_PITCH).round() as isize, tx);
            }
        })
}

/// The buttons that move an ordered list's item up or down by one, for a
/// pointer and a screen reader as Alt and the arrows do for the keyboard.
/// Only the ways the item can go are offered.
fn move_buttons(p: &Palette, target: &Reorder, item: &str) -> Vec<El> {
    let (_, list, index, len, pane) = target;
    [(words::MOVE_UP, -1isize), (words::MOVE_DOWN, 1)]
        .into_iter()
        .filter(|(_, by)| forms::reorder_target(*index, *len, *by).is_some())
        .map(|(way, by)| {
            let target = target.clone();
            activate(
                command(p, way, Weight::Plain, Size::Compact, true)
                    .label(words::move_named(way, item)),
                move_key(*pane, list, *index, by),
                move |s, tx| reorder(s, &target, by, tx),
            )
        })
        .collect()
}

pub(super) fn move_key(pane: u64, list: &str, index: usize, by: isize) -> String {
    format!("settings-move-{by}-{pane}-{}", item_path(list, index))
}

fn handle_key(pane: u64, list: &str, index: usize) -> String {
    format!("settings-reorder-{pane}-{}", item_path(list, index))
}

fn reorder_key(s: &mut App, target: &Reorder, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods
        != (Mods {
            alt: true,
            ..Mods::default()
        })
    {
        return false;
    }
    let by = match ev.key {
        Key::Up => -1,
        Key::Down => 1,
        _ => return false,
    };
    reorder(s, target, by, tx);
    true
}

fn reorder(s: &mut App, (target, list, index, len, pane): &Reorder, by: isize, tx: &mut Tx) {
    let Some(to) = forms::reorder_target(*index, *len, by) else {
        return;
    };
    if act(s, tx.window_key(), target, |draft| {
        draft.list_edit(list, editing::ListEdit::Move { from: *index, to })
    }) == Some(true)
    {
        tx.scroll_into_view_in(
            super::scroll(*pane, "page"),
            row_key(*pane, &item_path(list, to)),
        );
        crate::ui::focus_when_shown(tx, handle_key(*pane, list, to));
    }
}

fn value_template_allows(field: &Field, key: &DraftKey) -> bool {
    field.layers.is_empty() || field.layers.iter().any(|layer| layer == key.level.layer())
}

/// The values of the choice at `path` in `key`'s settings that need what
/// this computer lacks, each as its text with the line that says why.
pub(super) fn unmet_values(s: &App, key: &DraftKey, path: &str) -> Vec<(String, String)> {
    let reads = Driver::level_reads(&s.data);
    let Some(level) = rows::LevelRows::new(&s.data.settings, reads, key, &[]) else {
        return Vec::new();
    };
    let Some(Ok(schema)) = s.data.settings.schemas.get(&key.module_id) else {
        return Vec::new();
    };
    let Some(field) = editing::known_field(schema, path) else {
        return Vec::new();
    };
    unmet_choices(&level.needs(), field, path)
        .into_iter()
        .filter_map(|(at, why)| Some((field.choices.get(at)?.as_str()?.to_owned(), why)))
        .collect()
}

/// The values of the choice at `path` that need what this computer lacks,
/// each by its place among the choices, with the line that says why.
fn unmet_choices(
    needs: &dependencies::Needs<'_>,
    field: &Field,
    path: &str,
) -> Vec<(usize, String)> {
    needs
        .values(path)
        .into_iter()
        .filter_map(|(value, why)| {
            Some((
                field.choices.iter().position(|choice| choice == value)?,
                why,
            ))
        })
        .collect()
}

/// The menu a choice opens, on the current choice so Down moves on from
/// it. A value in `unmet` can't be picked and says why under its name;
/// any other says what the module's description of that choice says. A
/// setting already at that value keeps it and shows it as picked.
pub(super) fn choice_menu(
    anchor: String,
    field: &Field,
    selection: Option<usize>,
    unmet: &[(usize, String)],
    set: impl Fn(&mut App, Value) + Clone + 'static,
) -> Opened {
    let items = field
        .choices
        .iter()
        .enumerate()
        .map(|(at, value)| {
            let picked = value.clone();
            let set = set.clone();
            let mut item =
                Item::action(rows::choice_label(field, value), move |s, _| set(s, picked));
            item.disabled = unmet.iter().any(|(unmet, _)| *unmet == at);
            item
        })
        .collect();
    let descriptions = (0..field.choices.len())
        .filter_map(|at| {
            let unmet = unmet.iter().find(|(unmet, _)| *unmet == at);
            let said = field.choice_descriptions.get(at).cloned().flatten();
            Some((at, unmet.map(|(_, why)| why.clone()).or(said)?))
        })
        .collect();
    Opened::new(anchor, "Choices", items)
        .checked(selection)
        .highlight_checked()
        .descriptions(descriptions)
}

/// The menu of a switch no one has set: On and Off, neither picked.
pub(super) fn unset_switch_menu(
    anchor: String,
    set: impl Fn(&mut App, Value) + Clone + 'static,
) -> Opened {
    let items = [(words::SWITCH_ON, true), (words::SWITCH_OFF, false)]
        .into_iter()
        .map(|(name, on)| {
            let set = set.clone();
            Item::action(name, move |s, _| set(s, Value::Bool(on)))
        })
        .collect();
    Opened::new(anchor, "Choices", items).highlight_first()
}

/// Opens the choice menu of the setting at `path` on the module page a
/// scene shows, as a press on its control would.
pub(super) fn scene_choice_menu(s: &mut App, key: &DraftKey, path: &str) {
    let Some(pane) = s
        .view_of(s.windows.first_id())
        .root
        .panes()
        .into_iter()
        .find_map(|(id, part)| (part == crate::views::Component::Settings).then_some(id))
    else {
        return;
    };
    let Some(Ok(schema)) = s.data.settings.schemas.get(&key.module_id) else {
        return;
    };
    let Some(field) = editing::known_field(schema, path) else {
        return;
    };
    let reads = Driver::level_reads(&s.data);
    let Some(level) = rows::LevelRows::new(&s.data.settings, reads, key, &[]) else {
        return;
    };
    let value = level.value(path);
    let selection = value
        .as_ref()
        .and_then(|value| field.choices.iter().position(|choice| choice == value));
    let unmet = unmet_choices(&level.needs(), field, path);
    let pressed = Bound::new(s, s.windows.first_id(), key, path);
    let window = s.windows.first_id();
    let menu = choice_menu(
        control_key(pane, path),
        field,
        selection,
        &unmet,
        move |s: &mut App, value| {
            act_stage(s, window, &pressed, EditAction::Set(value));
        },
    );
    *s.windows.get_mut(s.windows.first_id()).menu = Some(menu);
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ResetTarget {
    pub key: DraftKey,
    pub pane: u64,
    pub path: String,
}

impl ResetTarget {
    pub(super) fn anchor(&self) -> String {
        format!("settings-reset-{}-{}", self.pane, self.path)
    }
}

pub(crate) fn draw_reset_card(s: &App, which: impl Which, cx: &rune::Cx<App>, layer: &mut Vec<El>) {
    if s.windows.get(which).menu.is_some() || s.windows.get(which).dialog.is_some() {
        return;
    }
    let state = &s.panes.settings;
    let Some(target) = state.reset_hover.as_ref().or(state.reset_focus.as_ref()) else {
        return;
    };
    let anchor = target.anchor();
    if cx.layout(&anchor).is_none() {
        return;
    }
    if !super::shows_draft(s, which, &target.key)
        || !s
            .shown_panes(which)
            .contains(&(target.pane, crate::views::Component::Settings))
    {
        return;
    }
    let Some(Ok(schema)) = s.data.settings.schemas.get(&target.key.module_id) else {
        return;
    };
    let Some(field) = editing::allowed_field(schema, &target.key.level, &target.path) else {
        return;
    };
    let view = View {
        s,
        window: s.windows.id_of(which),
        key: &target.key,
        pane: target.pane,
        width: 0.,
    };
    let Some(marks) = view.level_line(
        field,
        &target.path,
        rows::RowRole::Field(forms::Position::Row),
    ) else {
        return;
    };
    let Some(arrow) = marks
        .clear
        .map(Arrow::Clear)
        .or(marks.reset.map(Arrow::Reset))
    else {
        return;
    };
    let (says, _) = arrow_says(s, &target.key, field, arrow);
    let p = &s.palette;
    layer.push(
        col()
            .anchored_fit(anchor, Side::Bottom, Align::End, 3.)
            .hover_passes_below()
            .min_w(0.)
            .max_w(300.)
            .padding(S8)
            .radius(6.)
            .fill(p.popover)
            .border(1., p.rule)
            .border_layout()
            .child(line(says, 12., MEDIUM, p.ink).min_w(0.).wrap_anywhere()),
    );
}

/// What the arrow of the row at `key`'s draft says, as [`arrow_words`]
/// does: for the person's own settings for a project, that pressing it
/// takes the member out of those settings, named by the project.
fn arrow_says(s: &App, key: &DraftKey, field: &Field, arrow: Arrow) -> (String, EditAction) {
    if let Arrow::Clear(clear) = &arrow
        && let Some(value) = &clear.value
        && let Some(label) = personal::scope_label(s, key)
    {
        return (
            personal::remove_from(&label, &default_text(s, field, value)),
            EditAction::Remove,
        );
    }
    arrow_words(s, field, arrow)
}

/// What a row's arrow says, as its card and a screen reader say it ("Use
/// the default: 0.15"), and the change pressing it stages.
fn arrow_words(s: &App, field: &Field, arrow: Arrow) -> (String, EditAction) {
    match arrow {
        Arrow::Clear(clear) => {
            let shown = clear
                .value
                .as_ref()
                .map(|value| default_text(s, field, value));
            (clear.words(shown.as_deref()), EditAction::Remove)
        }
        Arrow::Reset(reset) => (
            words::use_default(&default_text(s, field, &reset.value)),
            reset.action,
        ),
    }
}

/// A default as its arrow names it: a key by its name in the vault, a list
/// by its items, an empty text as "empty", anything else as the row
/// writes it.
fn default_text(s: &App, field: &Field, value: &Value) -> String {
    match forms::form(field, forms::Position::Row) {
        forms::Form::Key => match s.data.settings.credential_keys.line(Some(value)) {
            setup::KeyLine::Key { text, warning, .. } => {
                text.or(warning).unwrap_or(words::NO_KEY).into()
            }
            setup::KeyLine::ReadOnly { notice, .. } => notice.into(),
        },
        forms::Form::List(_) => rows::count_summary(field, Some(value)),
        _ if value.as_str() == Some("") => words::EMPTY_TEXT.into(),
        _ => rows::spoken_value(field, Some(value)),
    }
}

fn mark(slot: &mut Option<ResetTarget>, target: &ResetTarget, on: bool) {
    if on && slot.as_ref() != Some(target) {
        *slot = Some(target.clone());
    }
    if !on && slot.as_ref() == Some(target) {
        *slot = None;
    }
}

fn value_text(field: &Field, value: Option<&Value>, p: &Palette) -> El {
    value_in(field, value, p.ink_2)
}

/// A value as words in `ink`: a greyed row's value takes the faint ink.
fn value_in(field: &Field, value: Option<&Value>, ink: rune::Color) -> El {
    line(rows::spoken_value(field, value), 13., REGULAR, ink)
        .min_w(0.)
        .shrink()
        .wrap_anywhere()
}

pub(super) fn secondary(text: impl Into<String>, p: &Palette) -> El {
    line(text, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()
}

pub(super) fn described(text: &str, p: &Palette) -> El {
    crate::ui::refusal_text(text, false, |plain| secondary(plain, p))
}

/// The tag beside a value saying where it stands, in the kit's tag: a
/// change, a broken rule or a value there is none of to use stands out
/// with a dot; whose value it is reads quietly. A value no one set has no
/// tag: its control, or the words in its place, already say Not set.
pub(super) fn tag_of(s: &App, tag: Option<&rows::Tag>) -> Option<El> {
    let p = &s.palette;
    let tone = match tag? {
        rows::Tag::NotSet => return None,
        rows::Tag::Edited => Tone::State {
            ink: p.ink_2,
            dot: Some(p.picked_mark),
        },
        rows::Tag::Invalid { .. } => Tone::State {
            ink: p.danger,
            dot: Some(p.danger),
        },
        rows::Tag::Unknown | rows::Tag::Unreadable | rows::Tag::Stale => Tone::State {
            ink: p.ink_2,
            dot: Some(p.warn),
        },
        rows::Tag::SetHere => Tone::Waiting,
        _ => Tone::Plain,
    };
    Some(crate::ui::kit::tag(s, tag?.words(), tone, None))
}

/// The link that reads the settings of `key`'s module at its scope again,
/// for a value the reply left out or a read that failed. `module` names
/// the module for a screen reader.
pub(super) fn read_again(s: &App, key: &DraftKey, id: String, module: &str) -> El {
    let p = &s.palette;
    let face = super::toolbar::styled(words::READ_AGAIN, scale::LABEL, p.link_ink)
        .role("link")
        .label(words::read_again_named(module))
        .focusable(true)
        .cursor(Cursor::Pointer);
    if Driver::level_retry_waiting(&s.data, key) {
        return crate::ui::action::dim_waiting(face.key(id));
    }
    let key = key.clone();
    activate(face, id, move |s, tx| {
        Driver::read_again(s, tx.window_key(), &key)
    })
}

/// The key of the Read again link on the row at `path`.
pub(super) fn read_again_key(pane: u64, path: &str) -> String {
    format!("settings-read-again-{pane}-{path}")
}

fn danger(why: &str, p: &Palette) -> El {
    line(why, 12., REGULAR, p.danger)
        .label(why)
        .min_w(0.)
        .wrap_anywhere()
}

pub(super) fn action(words: &str, p: &Palette) -> El {
    button(words, false, p)
        .role("button")
        .label(words)
        .focusable(true)
        .cursor(Cursor::Pointer)
}

/// A command drawn with the Ask dialog's button style, as every app command
/// is drawn. A click still moves the keyboard onto it, as Settings' buttons
/// always have, where the shared button takes the keyboard only from Tab.
/// It may narrow in a tight row; its words then give way at their end.
pub(super) fn command(p: &Palette, words: &str, weight: Weight, size: Size, enabled: bool) -> El {
    crate::ui::action::button(p, words, weight, size, enabled)
        .focus_on_press()
        .min_w(0.)
        .shrink()
}

/// A button that adds a key or an item: a plus before its words.
pub(super) fn add_action(words: &str, p: &Palette) -> El {
    let (face, _) = crate::ui::action::draw(
        p,
        words,
        Weight::Plain,
        Size::Compact,
        Some(&crate::icons::PLUS),
        crate::ui::scale::ACTION_MAX_WIDTH,
    );
    face.focusable(true)
        .focus_on_press()
        .cursor(crate::ui::hand_if(true))
        .min_w(0.)
        .shrink()
}

/// A custom control uses the same handler for pointer presses and Return.
pub(super) fn activate(
    face: El,
    key: impl Into<String>,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    activate_with(face, key, press, |_, _, _| false)
}

pub(super) fn activate_with(
    face: El,
    key: impl Into<String>,
    press: impl Fn(&mut App, &mut Tx) + 'static,
    other: impl Fn(&mut App, &rune::KeyEvent, &mut Tx) -> bool + 'static,
) -> El {
    let press = Rc::new(press);
    let pointer = press.clone();
    let key = key.into();
    face.key(key.clone())
        .on_press(move |s: &mut App, tx: &mut Tx| pointer(s, tx))
        .on_key(move |s: &mut App, event, tx| {
            if tx.focused() != Some(&key) {
                return false;
            }
            if event.key == Key::Enter && event.mods == Mods::default() {
                if !tx.key_repeat() {
                    press(s, tx);
                }
                true
            } else {
                other(s, event, tx)
            }
        })
}

/// A dropdown's face: its current choice and a chevron in a bordered field,
/// as the level picker at the top of a module's page shows it. The caller
/// gives it a key, a press and a spoken label. A field of a form has its own
/// face ([`crate::ui::menu_field`]).
pub(crate) fn dropdown(words: &str, p: &Palette) -> El {
    let choice = line(words, 13., MEDIUM, p.ink)
        .min_w(0.)
        .shrink()
        .truncate();
    row()
        .role("button")
        .label(words)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .shrink()
        .gap(S8)
        .px(S10)
        .py(5.)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(choice)
        .child(icon(&crate::icons::CHEVRON_DOWN, 13., p.ink_3).a11y_hidden())
}

pub(super) fn switch(on: bool, p: &Palette) -> El {
    row()
        .w(36.)
        .h(20.)
        .padding(S2)
        .center_y()
        .radius(10.)
        .fill(if on { p.picked_mark } else { p.rule_2 })
        .children(on.then(|| el().grow(1.)))
        .child(el().size(16., 16.).radius(8.).fill(p.sheet))
        .role("switch")
        .checked(on)
        .cursor(Cursor::Pointer)
}

pub(super) fn button(words: &str, selected: bool, p: &Palette) -> El {
    row()
        .h(CONTROL_SMALL)
        .min_w(0.)
        .shrink()
        .px(S8)
        .center_y()
        .radius(5.)
        .border(1., p.rule)
        .border_layout()
        .fill(if selected { p.sheet_3 } else { p.sheet })
        .focus_selected(selected)
        .focusable(false)
        .child(
            line(words, 12., REGULAR, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

/// Whether `path` is `parent` or lies inside it.
fn under(parent: &str, path: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

/// When a change on a row takes effect, in the accent's ink with the
/// refresh mark before it.
pub(super) fn applies_note(text: &str, p: &Palette) -> El {
    row()
        .min_w(0.)
        .gap(S4)
        .pt(S2)
        .center_y()
        .child(
            icon(
                crate::icons::module_icon(Some("refresh-cw")),
                12.,
                p.link_ink,
            )
            .a11y_hidden(),
        )
        .child(
            line(text, 12., REGULAR, p.link_ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// The mark on a reset arrow: an arrow turning back.
fn reset_icon() -> &'static rune::Icon {
    crate::icons::module_icon(Some("rotate-ccw"))
}

/// The mark on a bin that takes a key or an item out.
fn bin_icon() -> &'static rune::Icon {
    crate::icons::module_icon(Some("trash-2"))
}

/// A small button that is only a mark; the caller gives it a spoken label.
fn icon_button(mark: &'static rune::Icon, p: &Palette) -> El {
    row()
        .role("button")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(26., 26.)
        .center()
        .radius(RADIUS_CONTROL)
        .hover_fill(p.sheet_2)
        .child(icon(mark, 14., p.ink_3).a11y_hidden())
}

/// Words in the monospaced face, as a key a module names is written.
fn mono(words: &str, size: f32, ink: rune::Color) -> El {
    text(words)
        .font(TextStyle::new(size, REGULAR).mono().lh(size * 1.4))
        .color(ink)
        .label(words)
}

/// A row with the accent's wash and a bar down its left while it holds a
/// change not approved yet. The bar's room is there either way, so the
/// row's words don't move and its parts keep their place when it changes.
fn washed(body: El, changed: bool, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_stretch()
        .fill(if changed {
            p.picked_wash
        } else {
            rune::Color::TRANSPARENT
        })
        .child(
            col().w(3.).py(S10).child(
                el().w(3.)
                    .grow(1.)
                    .fill(if changed {
                        p.picked_mark
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .corners([0., 1.5, 1.5, 0.]),
            ),
        )
        .child(body)
}
