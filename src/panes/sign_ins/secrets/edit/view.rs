use std::rc::Rc;

use alfonso_core::sign_ins::secrets::{Kind, edit as rules};
use alfonso_core::wire::secrets::Entry;
use rune::{El, Key, Mods, TextEdit, Tx, col, el, row, text};

use super::{Form, Review, editor_is_current};
use crate::panes::sign_ins::{
    list::{command, waiting_command},
    note,
    session::{DISMISSES, ENDS, action, action_with_hint, input, input_row},
};
use crate::state::{App, WindowId};
use crate::ui::{
    action::{Size, Weight},
    scale::{QUESTION, S8, TEXT},
};

pub(in super::super) const SAVE: &str = "secret-edit-save";
const CANCEL: &str = "secret-edit-cancel";
const ADD: &str = "secret-edit-add-website";
const FIELD_WIDTH: f32 = 328.;
const WEBSITE_NOTE: &str = "website-change-explanation";

pub(in super::super) fn button_key(name: &str, part: rules::Part) -> String {
    let part = if part == rules::Part::Websites {
        "websites"
    } else {
        "material"
    };
    format!("secret-edit-{part}-{name}")
}

pub(super) fn field_key(opening: u64, index: usize) -> String {
    format!("secret-edit-field-{opening}-{index}")
}

pub(in super::super) fn used_on(s: &App, window: WindowId, entry: &Entry, destination: &str) -> El {
    let label = "Used on";
    let value = destination.strip_prefix("Used on ").unwrap_or(destination);
    fact_or_form(s, window, entry, rules::Part::Websites, label, value, label)
}

pub(in super::super) fn key_fact(s: &App, window: WindowId, entry: &Entry) -> Option<El> {
    if !super::declared(s) {
        return None;
    }
    let (part, label, field) = match entry.kind {
        Kind::AgentApiKey => (rules::Part::Key, "Key", "New key"),
        Kind::SiteLogin => (rules::Part::Password, "Password", "New password"),
        _ => return None,
    };
    Some(fact_or_form(
        s,
        window,
        entry,
        part,
        label,
        "Hidden, also from Fonsos",
        field,
    ))
}

fn fact_or_form(
    s: &App,
    window: WindowId,
    entry: &Entry,
    part: rules::Part,
    label: &str,
    value: &str,
    field_label: &str,
) -> El {
    let page = &s.panes.sign_ins.secrets;
    if let Some(form) = page
        .edit
        .as_ref()
        .filter(|form| form.part == part && form.name() == entry.name && form.window == window)
    {
        return draw(s, form, field_label);
    }
    let action = (super::declared(s) && page.edit.is_none())
        .then(|| page.book.reviewed_edit(&entry.name, part))
        .flatten()
        .map(|drawn| {
            command(
                s,
                part.button(),
                Weight::Plain,
                Size::Compact,
                !page.fills_in() && page.question.is_none() && super::enabled(s),
                move |s: &mut App, tx: &mut Tx| super::open(s, part, &drawn, tx),
            )
            .key(button_key(&entry.name, part))
        });
    super::super::detail::fact_with(s, label, value, action)
}

fn draw(s: &App, form: &Form, label: &str) -> El {
    let page = &s.panes.sign_ins.secrets;
    let opening = form.opening;
    let part = form.part;
    let websites = part == rules::Part::Websites;
    let editable = !page.busy && form.read_back.is_none();
    let review = super::enabled(s)
        .then(|| form.review(&page.book))
        .flatten()
        .map(Rc::new);
    let shown = page.book.reviewed_edit(form.name(), part);
    let shown = shown.as_ref().unwrap_or(&form.shown);
    let draft = websites.then(|| form.websites(shown, page.book.takes_ports()));
    let fields =
        form.fields
            .iter()
            .enumerate()
            .fold(col().min_w(0.).gap(S8), |area, (index, edit)| {
                let spoken = if websites {
                    format!("Website {} of {}", index + 1, form.fields.len())
                } else {
                    label.to_owned()
                };
                let field = field(s, form, index, &spoken, editable, review.clone());
                let remove = (websites && form.fields.len() > 1).then(|| {
                    command(
                        s,
                        "Remove",
                        Weight::Plain,
                        Size::Compact,
                        editable,
                        move |s: &mut App, tx: &mut Tx| remove(s, tx, opening, index),
                    )
                    .key(format!("secret-edit-remove-website-{index}"))
                    .label(format!("Remove {spoken}"))
                });
                let problem = draft.as_ref().and_then(|draft| draft.problems[index]);
                area.child(
                    row()
                        .key(format!("website-row-{index}"))
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(field)
                        .children(remove),
                )
                .children(
                    problem
                        .filter(|_| !edit.text.is_empty() || form.key_touched)
                        .map(|words| {
                            problem_line(s, words).key(format!("website-problem-{index}"))
                        }),
                )
            });

    let mut body = fields;
    if let Some(draft) = draft {
        body = body.child(
            row().key("add-website-row").min_w(0.).child(
                command(
                    s,
                    "Add another host",
                    Weight::Plain,
                    Size::Compact,
                    editable && form.fields.len() < rules::MAX_WEBSITES,
                    move |s: &mut App, tx: &mut Tx| add(s, tx, opening),
                )
                .key(ADD),
            ),
        );
        body = body.child(website_note(s, &draft));
        if draft.too_many_additions {
            body = body
                .child(problem_line(s, rules::TOO_MANY_ADDITIONS).key("website-addition-limit"));
        }
    } else if let Some(words) = shown.keeps.and_then(|kept| rules::keeps(kept, part)) {
        body = body.child(note(s, &words).key("replacement-keeps-permissions"));
    }

    let buttons = row()
        .key("edit-secret-buttons")
        .min_w(0.)
        .gap(S8)
        .child(action_with_hint(
            s,
            waiting_command(
                s,
                (part.save(), "Saving…"),
                ENDS,
                review.is_some(),
                form.feedback,
                move |s: &mut App, tx: &mut Tx| super::save(s, review.as_deref(), opening, tx),
            )
            .key(SAVE),
            Some("Enter"),
        ))
        .child(action(
            s,
            "Cancel",
            CANCEL,
            DISMISSES,
            Some("Esc"),
            page.busy,
            super::cancel,
        ));
    let problem = form.note.as_deref().or_else(|| {
        (!websites && form.key_touched)
            .then(|| rules::replacement(shown, &form.fields[0].text).err())
            .flatten()
    });
    let status = if form.feedback.busy() {
        form.previous_note
            .as_deref()
            .map_or_else(el, |words| problem_line(s, words).opacity(0.55))
    } else {
        problem.map_or_else(el, |words| problem_line(s, words))
    };
    row()
        .min_w(0.)
        .gap(S8)
        .child(note(s, label).w(100.).shrink().pt(S8))
        .child(
            body.grow(1.)
                .min_w(0.)
                .shrink()
                .child(buttons)
                .child(status.key("edit-secret-result").min_h(QUESTION.line_height)),
        )
}

fn website_note(s: &App, draft: &rules::WebsiteChanges) -> El {
    let height = 2. * TEXT.line_height;
    let slot = col().key(WEBSITE_NOTE).w_full().min_w(0.).h(height);
    let spoken = website_words(&draft.added, &draft.removed, usize::MAX, usize::MAX);
    if spoken.is_empty() {
        return slot;
    }
    let room = rune::memo::layout_size(WEBSITE_NOTE).map_or(FIELD_WIDTH, |[width, _]| width);
    let fits = |words: &str| rune::text::measure(words, &[], TEXT, Some(room)).1 <= height;
    let mut visible = website_words(&draft.added, &draft.removed, 3, 40);
    if !fits(&visible) {
        for width in (1..=40).rev() {
            visible = website_words(&draft.added, &draft.removed, 1, width);
            if fits(&visible) {
                break;
            }
        }
    }
    slot.label(spoken)
        .role("label")
        .child(note(s, &visible).a11y_hidden())
}

pub(in super::super) fn website_words(
    added: &[String],
    removed: &[String],
    most: usize,
    length: usize,
) -> String {
    let added = website_names(added, most, length);
    let removed = website_names(removed, most, length);
    match (added, removed) {
        (Some(added), Some(removed)) => format!(
            "Fonsos ask before they use the key on {added}. On {removed} they can’t use it any more."
        ),
        (Some(added), None) => format!("Fonsos ask before they use the key on {added}."),
        (None, Some(removed)) => format!("Fonsos can’t use the key on {removed} any more."),
        (None, None) => String::new(),
    }
}

fn website_names(names: &[String], most: usize, length: usize) -> Option<String> {
    let mut shown: Vec<_> = names
        .iter()
        .take(most)
        .map(|name| {
            let count = name.chars().count();
            if count <= length {
                name.clone()
            } else {
                let tail: String = name.chars().skip(count - length + 1).collect();
                format!("…{tail}")
            }
        })
        .collect();
    let more = names.len().saturating_sub(most);
    if more == 1 {
        shown.push("1 website more".into());
    } else if more > 1 {
        shown.push(format!("{more} websites more"));
    }
    let (last, first) = shown.split_last()?;
    Some(if first.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", first.join(", "))
    })
}

fn problem_line(s: &App, words: &str) -> El {
    text(words.to_owned())
        .font(QUESTION)
        .color(s.palette.danger)
        .min_w(0.)
        .wrap_anywhere()
        .role("status")
}

fn field(
    s: &App,
    form: &Form,
    index: usize,
    label: &str,
    editable: bool,
    review: Option<Rc<Review>>,
) -> El {
    let opening = form.opening;
    let window = form.window;
    let secret = form.part != rules::Part::Websites;
    let mut field = input(
        s,
        &form.fields[index],
        &field_key(opening, index),
        label,
        "",
    );
    if secret {
        field = field
            .secure()
            .a11y_value(alfonso_core::sign_ins::words::HIDDEN_VALUE);
    }
    if editable {
        field = field
            .on_edit(move |s: &mut App| {
                s.editor_or_spare(|s| {
                    let page = &mut s.panes.sign_ins.secrets;
                    if page.busy || !editor_is_current(page, window, opening) {
                        return None;
                    }
                    page.edit.as_mut()?.fields.get_mut(index)
                })
            })
            .on_input_change(move |s: &mut App, tx: &mut Tx| {
                changed(s, tx, opening);
            });
    } else {
        field = field.read_only(true);
    }
    if secret {
        field = field.on_focus_change(move |s: &mut App, focused: bool, _: &mut Tx| {
            let page = &mut s.panes.sign_ins.secrets;
            if !focused
                && editor_is_current(page, window, opening)
                && let Some(form) = &mut page.edit
                && !form.fields[0].text.is_empty()
            {
                form.key_touched = true;
            }
        });
    }
    field = field.on_input_key(move |s: &mut App, event, tx| {
        if event.mods != Mods::default() {
            return false;
        }
        match event.key {
            Key::Enter if !tx.key_repeat() => super::save(s, review.as_deref(), opening, tx),
            Key::Escape if !tx.key_repeat() => super::cancel(s, tx),
            Key::Enter | Key::Escape => {}
            _ => return false,
        }
        true
    });
    if s.panes.sign_ins.secrets.pictured() && index == usize::from(form.fields.len() > 1) {
        // The picture starts with the keyboard in this field. The virtual
        // row may mount after the window has picked its initial focus.
        let key = field_key(opening, index);
        field = field.on_mount(move |_: &mut App, tx: &mut Tx| {
            tx.focus_when_shown(key.clone(), true);
        });
    }
    input_row(s, field).max_w(FIELD_WIDTH)
}

fn changed<'a>(s: &'a mut App, tx: &Tx, opening: u64) -> Option<&'a mut Form> {
    let page = &s.panes.sign_ins.secrets;
    if page.busy || !editor_is_current(page, s.windows.id_of(tx.window_key()), opening) {
        return None;
    }
    let generation = s.panes.sign_ins.open_personal_form();
    let form = s.panes.sign_ins.secrets.edit.as_mut()?;
    form.changed(generation);
    Some(form)
}

fn add(s: &mut App, tx: &mut Tx, opening: u64) {
    let Some(form) = changed(s, tx, opening) else {
        return;
    };
    if form.fields.len() >= rules::MAX_WEBSITES {
        return;
    }
    form.fields.push(TextEdit::default());
    crate::ui::focus(tx, field_key(opening, form.fields.len() - 1));
}

fn remove(s: &mut App, tx: &mut Tx, opening: u64, index: usize) {
    let Some(form) = changed(s, tx, opening) else {
        return;
    };
    if form.fields.len() <= 1 || index >= form.fields.len() {
        return;
    }
    form.fields.remove(index);
    crate::ui::focus(tx, field_key(opening, index.min(form.fields.len() - 1)));
}
