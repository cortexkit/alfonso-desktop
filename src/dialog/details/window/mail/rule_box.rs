//! The receiving rule card: chips and one literal subject, with the result
//! explained under the fields.

use alfonso_core::panes::details_dialog::mail::{self as rules, Field, Limits};
use rune::{El, Key, Mods, TextEdit, Tx, col, row, text, text_input};

use super::super::super::draw::wrap;
use super::super::cards::line;
use super::{Editor, editor_mut, shown};
use crate::dialog::BODY_TAB;
use crate::icons;
use crate::menu::{self, Item};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size};
use crate::ui::kit;
use crate::ui::scale::{
    BODY, CONTROL_REGULAR, CONTROL_SMALL, DETAILS_ROW_PAD, META, RADIUS_CONTROL, S4, S6, S8, S10,
    S16, TEXT, pill,
};

pub(super) const ADD: &str = "mail-rule-add";
const NAME: f32 = 112.;
const FIELD: f32 = 128.;

fn field_key(which: Field) -> &'static str {
    match which {
        Field::From => "mail-rule-field-from",
        Field::Subject => "mail-rule-field-subject",
    }
}

pub(super) fn draw(
    s: &InWindow,
    editor: &Editor,
    limits: Limits,
    says: String,
    apple: Option<String>,
    enabled: bool,
) -> El {
    let p = &s.palette;
    let draft = &editor.change.draft;
    let add = draft.missing().next().is_some().then(|| {
        let open = s
            .window()
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(ADD));
        let button = action::opens_menu(p, rules::ADD_RULE, Size::Form)
            .key(ADD)
            .shrink_by(0.)
            .tab_index(BODY_TAB);
        if enabled {
            menu::trigger(crate::ui::pressable(button, open_menu), open)
        } else {
            action::dim_waiting(button)
        }
    });
    let says = row()
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(DETAILS_ROW_PAD)
        .gap(S16)
        .center_y()
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S4)
                .child(wrap(says, TEXT.size, p.ink_2))
                .children(apple.map(|line| wrap(line, TEXT.size, p.ink_2))),
        )
        .children(add);
    let issue = |field| {
        editor
            .refusal
            .as_ref()
            .filter(|refusal| refusal.field() == Some(field))
            .map(rules::Refusal::words)
            .or_else(|| draft.issue(field, limits).map(rules::Invalid::words))
    };
    let from = draft.from.as_ref().map(|chips| {
        let field = row()
            .min_w(0.)
            .flex_wrap()
            .gap(S6)
            .center_y()
            .children(chips.iter().map(|address| chip(s, address, enabled)))
            .child(input(s, &editor.from, Field::From, enabled).w(FIELD));
        rule(s, Field::From, field, issue(Field::From), enabled)
    });
    let subject = draft.subject.as_ref().map(|_| {
        rule(
            s,
            Field::Subject,
            input(s, &editor.subject, Field::Subject, enabled),
            issue(Field::Subject),
            enabled,
        )
    });
    let rows: Vec<_> = from.into_iter().chain(subject).collect();
    if rows.is_empty() {
        return says;
    }
    col()
        .w_full()
        .min_w(0.)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .px(S16)
                .py(DETAILS_ROW_PAD)
                .gap(S8)
                .children(rows),
        )
        .child(line(s))
        .child(says)
}

fn rule(s: &App, which: Field, value: El, issue: Option<String>, enabled: bool) -> El {
    let p = &s.palette;
    let name = which.name();
    let remove = kit::icon_button(
        s,
        format!("Remove this rule, {name}"),
        &icons::MINUS,
        false,
        enabled,
        move |s, tx| change_field(s, which, false, tx),
    )
    .key(format!("mail-rule-remove-{name}"))
    .radius(pill(CONTROL_SMALL))
    .fill(p.sheet_2)
    .shrink_by(0.)
    .tab_index(BODY_TAB)
    .help("Remove this rule");
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .min_h(CONTROL_REGULAR)
                .gap(S8)
                .center_y()
                .child(
                    text(name)
                        .font(BODY)
                        .color(p.ink_3)
                        .nowrap()
                        .w(NAME)
                        .shrink_by(0.),
                )
                .child(value.grow(1.).min_w(0.).shrink())
                .child(remove),
        )
        .children(issue.map(|line| wrap(line, TEXT.size, p.danger).pl(NAME + S8).role("status")))
}

fn chip(s: &App, address: &str, enabled: bool) -> El {
    let p = &s.palette;
    let taken = address.to_owned();
    let remove = kit::icon_button(
        s,
        format!("Remove {address}"),
        &icons::X,
        false,
        enabled,
        move |s, tx| {
            if let Some(editor) = editor_mut(s, tx.window_key())
                && editor.sent.is_none()
                && let Some(chips) = &mut editor.change.draft.from
            {
                chips.retain(|one| *one != taken);
                editor.invalidate();
                crate::ui::focus_when_shown(tx, field_key(Field::From));
                tx.instant();
            }
        },
    )
    .key(format!("mail-rule-address-{address}"))
    .size(CONTROL_SMALL - S6, CONTROL_SMALL - S6)
    .tab_index(BODY_TAB);
    let face = row()
        .min_w(0.)
        .gap(S4)
        .child(
            text(address.to_owned())
                .font(META)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(remove);
    crate::ui::filter_chip(face, true, p).min_w(0.).shrink()
}

fn input(s: &InWindow, edit: &TextEdit, which: Field, enabled: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let field = text_input(edit, BODY)
        .key(field_key(which))
        .label(which.name())
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .h(CONTROL_REGULAR)
        .align_y(rune::Align::Center)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .read_only(!enabled)
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| edit_of(s, window, which))
        .on_input_change(move |s, tx| changed(s, which, false, tx));
    if which != Field::From {
        return field;
    }
    field
        .placeholder(rules::ADD_ADDRESS, p.ink_3)
        .on_input_key(|s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
            if ev.key != Key::Enter || ev.mods != Mods::default() {
                return false;
            }
            changed(s, Field::From, true, tx);
            true
        })
        .on_input_paste(|s: &mut App, content, tx| {
            if let Some(editor) = editor_mut(s, tx.window_key())
                && editor.sent.is_none()
            {
                let start = editor.from.anchor.min(editor.from.focus);
                let end = editor.from.anchor.max(editor.from.focus);
                let mut value = editor.from.text.clone();
                if value.is_char_boundary(start) && value.is_char_boundary(end) {
                    value.replace_range(start..end, content.text());
                    editor.from.replace_text(&value);
                }
            }
            changed(s, Field::From, true, tx);
            true
        })
}

fn edit_of(s: &mut App, window: WindowId, which: Field) -> &mut TextEdit {
    let editor = editor_mut(s, window).expect("the mounted field has a Mail editor");
    match which {
        Field::From => &mut editor.from,
        Field::Subject => &mut editor.subject,
    }
}

pub(super) fn changed(s: &mut App, which: Field, submit: bool, tx: &mut Tx) {
    let limits = shown(s, tx.window_key())
        .and_then(|opened| s.data.mail.inbox(opened.agent()))
        .and_then(|inbox| inbox.overview.as_ref())
        .map_or_else(Limits::default, |overview| overview.limits);
    let Some(editor) = editor_mut(s, tx.window_key()).filter(|editor| editor.sent.is_none()) else {
        return;
    };
    let draft = &mut editor.change.draft;
    match which {
        Field::From => {
            draft.typed(&editor.from.text, limits);
            if submit {
                draft.make_chips(limits);
            }
            if editor.from.text != draft.typed_from {
                editor.from.replace_text(&draft.typed_from);
                editor.from.set_caret(draft.typed_from.len());
            }
        }
        Field::Subject => draft.subject = Some(editor.subject.text.clone()),
    }
    editor.invalidate();
    tx.instant();
}

pub(super) fn menu(editor: &Editor) -> menu::Opened {
    let items = editor
        .change
        .draft
        .missing()
        .map(|field| {
            Item::action(format!("{}…", field.name()), move |s, tx| {
                change_field(s, field, true, tx)
            })
        })
        .collect();
    menu::Opened::new(ADD.into(), rules::ADD_RULE, items)
}

fn open_menu(s: &mut App, tx: &mut Tx) {
    let Some(editor) =
        shown(s, tx.window_key()).and_then(|opened| opened.window.mail.editor.as_ref())
    else {
        return;
    };
    menu(editor).show(s, tx);
}

fn change_field(s: &mut App, which: Field, show: bool, tx: &mut Tx) {
    let Some(editor) = editor_mut(s, tx.window_key()).filter(|editor| editor.sent.is_none()) else {
        return;
    };
    if show {
        editor.change.draft.add(which);
        crate::ui::focus_when_shown(tx, field_key(which));
    } else {
        editor.change.draft.remove(which);
        *match which {
            Field::From => &mut editor.from,
            Field::Subject => &mut editor.subject,
        } = TextEdit::new("");
        crate::ui::focus_when_shown(tx, ADD);
    }
    editor.invalidate();
    tx.instant();
}
