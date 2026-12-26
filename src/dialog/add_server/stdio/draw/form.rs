//! The parts of the page a program is set up on, below the type and the paste
//! field: the program, its environment variables, its sandbox and the limits
//! under Advanced. What a read hasn't answered yet, or couldn't, is said in
//! the part that needs it.

use alfonso_core::panes::catalog::add_server::stdio::advanced::{self, Field};
use alfonso_core::panes::catalog::add_server::stdio::form::{CHECKING_NAMES, NAMES_UNCHECKED};
use alfonso_core::panes::catalog::add_server::stdio::variables::{KEY_UNCHECKED, SECRETS_UNREAD};

use super::super::super::draw::status;
use super::super::super::page::{card, line, line_of, section};
use super::*;

/// The least a variable's name and its value stand before the next part of
/// the row goes below.
const VALUE_LEAST: f32 = 150.;
/// The label's column under Advanced, which holds the longest of its labels.
const LIMIT_LABEL: f32 = 190.;
/// How wide one of its numbers stands, and the least beside its label.
const LIMIT_WIDTH: f32 = 80.;
const LIMIT_LEAST: f32 = 180.;

pub(in super::super::super) fn sections(s: &InWindow, opened: &Opened) -> Vec<El> {
    let window = s.id();
    let stdio = &opened.stdio;
    vec![
        program(s, stdio, window),
        variables(s, stdio, window),
        sandbox(s, stdio),
        advanced(s, stdio, window),
    ]
}

/// A field that says what is wrong with it once the person has left it.
fn leaving(editor: El, window: WindowId, key: String) -> El {
    editor.chain_on_focus_change(move |s: &mut App, on, _: &mut Tx| {
        if !on {
            super::super::field_left(s, window, &key);
        }
    })
}

/// Core's sentence for what is wrong with the field `key`, once it says so.
fn wrong(s: &App, stdio: &Stdio, key: &str, empty: bool, blocked: Option<Blocked>) -> Option<El> {
    blocked
        .filter(|_| stdio.seen.says(key, empty))
        .and_then(Blocked::words)
        .map(|words| problem(s, words))
}

fn program(s: &App, stdio: &Stdio, window: WindowId) -> El {
    let own = &stdio.form;
    let p = &s.palette;
    let name = leaving(
        input(
            s,
            &stdio.name,
            keys::PROGRAM_NAME.to_owned(),
            words::PROGRAM_NAME,
            false,
            move |s| super::super::held(s, window).map(|stdio| &mut stdio.name),
            move |s, _| super::super::name_edited(s, window),
        ),
        window,
        keys::PROGRAM_NAME.to_owned(),
    );
    let wrong_name = wrong(
        s,
        stdio,
        keys::PROGRAM_NAME,
        own.name().is_empty(),
        own.name_problem(),
    );
    let names = match own.names_problem() {
        Some(Blocked::NamesUnread) => Some(status(s, CHECKING_NAMES)),
        Some(_) => Some(unread(s, NAMES_UNCHECKED, keys::TRY_NAMES, Retry::Names)),
        None => None,
    };
    let command = leaving(
        input(
            s,
            &stdio.program,
            keys::PROGRAM.to_owned(),
            words::PROGRAM,
            false,
            move |s| super::super::held(s, window).map(|stdio| &mut stdio.program),
            move |s, _| super::super::program_edited(s, window),
        ),
        window,
        keys::PROGRAM.to_owned(),
    )
    .placeholder(words::PROGRAM_EXAMPLE, p.ink_3);
    let wrong_command = wrong(
        s,
        stdio,
        keys::PROGRAM,
        own.program().is_empty(),
        own.program_problem(),
    );
    section(s, words::SERVER, None).child(card(
        s,
        vec![
            line(
                s,
                words::PROGRAM_NAME,
                boxed(s, name),
                wrong_name.into_iter().chain(names),
            ),
            line(s, words::PROGRAM, boxed(s, command), wrong_command),
            arguments(s, stdio, window),
            working_folder(s, stdio, window),
        ],
    ))
}

/// The arguments, each in its own field with a button that removes it, and
/// below them the button that adds one.
fn arguments(s: &App, stdio: &Stdio, window: WindowId) -> El {
    let add = button(
        s,
        keys::ADD_ARGUMENT,
        words::ADD_ARGUMENT,
        action::Size::Compact,
        true,
        super::super::add_argument,
    );
    let fields = stdio
        .arguments
        .iter()
        .enumerate()
        .map(|(index, one)| argument(s, one, index + 1, window));
    line(
        s,
        words::ARGUMENTS,
        col()
            .grow(1.)
            .min_w(0.)
            .gap(S8)
            .children(fields)
            .child(row().child(add)),
        None,
    )
}

fn argument(s: &App, argument: &Argument, number: usize, window: WindowId) -> El {
    let id = argument.id;
    let editor = input(
        s,
        &argument.edit,
        keys::argument(id),
        &format!("Argument {number}"),
        false,
        move |s| {
            super::super::held(s, window)?
                .arguments
                .iter_mut()
                .find(|one| one.id == id)
                .map(|one| &mut one.edit)
        },
        move |s, _| super::super::argument_edited(s, window, id),
    );
    row()
        .key(format!("{}-row", keys::argument(id)))
        .w_full()
        .min_w(0.)
        .gap(S4)
        .center_y()
        .child(boxed(s, editor))
        .child(remove(
            s,
            keys::remove_argument(id),
            format!("Remove argument {number}"),
            move |s: &mut App, tx: &mut Tx| super::super::remove_argument(s, id, tx),
        ))
}

fn working_folder(s: &App, stdio: &Stdio, window: WindowId) -> El {
    let own = &stdio.form;
    let editor = leaving(
        input(
            s,
            &stdio.working_folder,
            keys::WORKING_FOLDER.to_owned(),
            words::WORKING_FOLDER,
            false,
            move |s| super::super::held(s, window).map(|stdio| &mut stdio.working_folder),
            move |s, _| super::super::working_folder_edited(s, window),
        ),
        window,
        keys::WORKING_FOLDER.to_owned(),
    )
    .placeholder(words::OPTIONAL, s.palette.ink_3);
    let choose = button(
        s,
        keys::CHOOSE_FOLDER,
        words::CHOOSE,
        action::Size::Compact,
        true,
        |s: &mut App, tx: &mut Tx| super::super::pick_folder(s, Picks::WorkingFolder, tx),
    )
    .label(format!("{} {}", words::CHOOSE, words::WORKING_FOLDER));
    let typed = !own.working_folder().is_empty();
    // A limited sandbox with no folder keeps the program out of the one typed.
    let unused = typed && own.sandbox().starts_in_temporary_folder();
    let wrong = stdio
        .picker_problem
        .map(|words| problem(s, words))
        .or_else(|| {
            wrong(
                s,
                stdio,
                keys::WORKING_FOLDER,
                !typed,
                own.working_folder_problem(),
            )
        });
    line(
        s,
        words::WORKING_FOLDER,
        row()
            .grow(1.)
            .min_w(0.)
            .gap(S8)
            .center_y()
            .child(boxed(s, editor))
            .child(choose),
        unused
            .then(|| note(s, choices::TEMPORARY_FOLDER).key("add-server-temporary"))
            .into_iter()
            .chain(wrong),
    )
}

/// The environment variables, a row for each, and what stops them.
fn variables(s: &App, stdio: &Stdio, window: WindowId) -> El {
    let own = &stdio.variables;
    let secrets = own.secrets();
    let stopped = stdio.variables_problem();
    let some = !stdio.fields.is_empty();
    let secret = stdio.fields.iter().any(|fields| fields.secret);
    let mut rows: Vec<El> = stdio
        .fields
        .iter()
        .enumerate()
        .map(|(index, fields)| {
            let said = said_of(s, stdio, fields, stopped);
            variable(s, fields, index + 1, secrets != Secrets::Off, said, window)
        })
        .collect();
    rows.push(row().child(button(
        s,
        keys::ADD_VARIABLE,
        words::ADD_VARIABLE,
        action::Size::Compact,
        true,
        super::super::add_variable,
    )));
    let all = stopped
        .filter(|stop| stop.row().is_none() && *stop != variables::Blocked::SecretsUnchecked)
        .and_then(|stop| stop.words());
    section(s, words::VARIABLES, Some(words::VARIABLES_NOTE))
        .children((some && secrets == Secrets::Off).then(|| notice(s, NO_SECRETS)))
        .children((secret && secrets == Secrets::Unread).then(|| status(s, SECRETS_UNREAD)))
        .children((secret && secrets == Secrets::Unchecked).then(|| secrets_unread(s)))
        .child(card(s, rows))
        .children(all.map(|words| problem(s, words)))
}

/// What a variable's row says: what is wrong with its fields once it says so,
/// or what stands in the way of its key, or else what became of its key in
/// the last save that stopped.
fn said_of(
    s: &App,
    stdio: &Stdio,
    fields: &Fields,
    stopped: Option<variables::Blocked>,
) -> Option<El> {
    let id = fields.id;
    let key = format!("add-server-variable-{id}-said");
    let own = stdio.variables.row_problem(fields.row);
    if let Some(blocked) = own {
        let (field, empty) = match blocked {
            variables::Blocked::ValueEmpty(_) => (keys::variable_value(id, fields.secret), true),
            variables::Blocked::NameEmpty(_) => (keys::variable_name(id), true),
            _ => (keys::variable_name(id), false),
        };
        return blocked
            .words()
            .filter(|_| stdio.seen.says(&field, empty))
            .map(|words| problem(s, words).key(key));
    }
    let here = stopped.filter(|stop| stop.row() == Some(fields.row));
    if matches!(here, Some(variables::Blocked::KeyUnchecked(_))) {
        return Some(unread_line(
            s,
            KEY_UNCHECKED,
            keys::CHECK_VAULT,
            words::CHECK_AGAIN,
            Retry::Vault,
        ));
    }
    here.and_then(variables::Blocked::words)
        .or_else(|| stdio.variables.said(fields.row))
        .map(|words| problem(s, words).key(key))
}

/// One variable: its name, its value, Secret, and the button that removes it.
/// `keeps` says whether this computer can give a program a saved key; where
/// it can't, Secret can't be ticked.
fn variable(
    s: &App,
    fields: &Fields,
    number: usize,
    keeps: bool,
    said: Option<El>,
    window: WindowId,
) -> El {
    let id = fields.id;
    let editor = |edit: &TextEdit, key: String, word: &str, secure: bool, value: bool| {
        let editor = input(
            s,
            edit,
            key.clone(),
            &format!("{word}, variable {number}"),
            secure,
            move |s| {
                let fields = super::super::fields(s, window, id)?;
                Some(if value {
                    &mut fields.value
                } else {
                    &mut fields.name
                })
            },
            move |s, _| {
                if value {
                    super::super::variable_value_edited(s, window, id);
                } else {
                    super::super::variable_name_edited(s, window, id);
                }
            },
        )
        .placeholder(word.to_owned(), s.palette.ink_3);
        row()
            .min_w(VALUE_LEAST)
            .grow(1.)
            .child(boxed(s, leaving(editor, window, key)))
    };
    let name = editor(
        &fields.name,
        keys::variable_name(id),
        words::VARIABLE_NAME,
        false,
        false,
    );
    let value = editor(
        &fields.value,
        // The protected editor and the plain one are never the same element,
        // so nothing of the one's state stays for the other.
        keys::variable_value(id, fields.secret),
        words::VARIABLE_VALUE,
        fields.secret,
        true,
    );
    col()
        .key(format!("add-server-variable-{id}"))
        .role("group")
        .label(format!("Variable {number}"))
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .gap(S8)
                .center_y()
                .child(name)
                .child(value)
                .child(
                    row()
                        .gap(S4)
                        .center_y()
                        .child(secret(s, fields, number, keeps))
                        .child(remove(
                            s,
                            keys::remove_variable(id),
                            format!("Remove variable {number}"),
                            move |s: &mut App, tx: &mut Tx| {
                                super::super::remove_variable(s, id, tx)
                            },
                        )),
                ),
        )
        .children(said)
}

/// Whether a variable's value is a secret, as a tick box.
fn secret(s: &App, fields: &Fields, number: usize, keeps: bool) -> El {
    let id = fields.id;
    let p = &s.palette;
    let ink = if keeps { p.ink } else { p.faint_words() };
    let tick = if fields.secret {
        row().size(MARK, MARK).center().child(
            row()
                .size(TICK, TICK)
                .radius(TICK_RADIUS)
                .fill(ink)
                .center()
                .child(icon(&icons::CHECK, S12, p.sheet)),
        )
    } else {
        row().child(icon(
            &icons::SQUARE,
            MARK,
            if keeps { p.ink_3 } else { p.ink_4 },
        ))
    };
    let secret = row()
        .key(keys::variable_secret(id))
        .role("checkbox")
        .label(format!("{}, variable {number}", words::SECRET))
        .checked(fields.secret)
        .focusable(keeps)
        .disabled(!keeps)
        .h(CONTROL_SMALL)
        .px(S4)
        .gap(S4)
        .center_y()
        .radius(RADIUS_CONTROL)
        .cursor(crate::ui::hand_if(keeps))
        .child(tick.a11y_hidden())
        .child(
            text(words::SECRET)
                .font(BODY)
                .color(ink)
                .nowrap()
                .a11y_hidden(),
        );
    if keeps {
        crate::ui::pressable(secret.hover(p.sheet_2), move |s: &mut App, tx: &mut Tx| {
            super::super::toggle_secret(s, id, tx)
        })
    } else {
        secret
    }
}

/// The sandbox picked and what the program can reach in it, with Change… to
/// its own page.
fn sandbox(s: &App, stdio: &Stdio) -> El {
    let own = &stdio.form;
    let (sandbox, offered) = (own.sandbox(), own.offered());
    let mut rows = Vec::new();
    match offered.reading() {
        Reading::Waiting => rows.push(status(s, words::READING)),
        Reading::Failed => rows.push(unread(
            s,
            choices::UNCHECKED,
            keys::TRY_SANDBOXES,
            Retry::Sandboxes,
        )),
        Reading::Read => {
            let stopped = own.sandbox_problem();
            let gone = matches!(stopped, Some(Blocked::SandboxUnavailable(_)));
            let title = sandbox.picked().map(|access| {
                let title = strong(s, choices::title(access)).key("add-server-sandbox");
                if gone {
                    title.color(s.palette.faint_words())
                } else {
                    title
                }
            });
            let change = offered.changeable(sandbox.picked()).then(|| {
                button(
                    s,
                    keys::CHANGE_SANDBOX,
                    words::CHANGE,
                    action::Size::Compact,
                    true,
                    super::super::change_sandbox,
                )
                .label(format!("{} {}", words::CHANGE, words::SANDBOX))
            });
            let said = stopped
                .and_then(Blocked::words)
                .map(|words| problem(s, words));
            rows.push(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .child(
                        row()
                            .w_full()
                            .min_w(0.)
                            .gap(S8)
                            .center_y()
                            .child(row().grow(1.).shrink().min_w(0.).children(title))
                            .children(change),
                    )
                    .children(said),
            );
            rows.extend(reach(s, sandbox, offered));
        }
    }
    section(s, words::SANDBOX, None).child(card(s, rows))
}

/// What the program can reach in the sandbox picked, or without one the
/// warning that it runs as the person. Nothing for a sandbox this computer no
/// longer offers, which would not hold the program to any of it.
fn reach(s: &App, sandbox: &Sandbox, offered: &Offered) -> Option<El> {
    let access = sandbox
        .picked()
        .filter(|access| offered.why_not(*access).is_none())?;
    if let Some(words) = offered.notice(access) {
        return Some(notice(s, words));
    }
    let written = choices::can_write(access, sandbox.folders());
    let facts = [
        (words::CAN_READ, choices::can_read(access)),
        (words::CAN_WRITE, written.as_deref()),
        (words::INTERNET, choices::internet(access)),
    ];
    let words = |value: &str| {
        text(value.to_owned())
            .font(TEXT)
            .color(s.palette.ink_2)
            .wrap_anywhere()
    };
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .children(facts.into_iter().filter_map(|(label, value)| {
                Some(
                    row()
                        .w_full()
                        .min_w(0.)
                        .flex_wrap()
                        .gap(S8)
                        .items_start()
                        .child(words(label).w(LABEL_COLUMN))
                        .child(
                            words(value?)
                                .color(s.palette.ink)
                                .min_w(LIMIT_LEAST)
                                .grow(1.),
                        ),
                )
            })),
    )
}

/// The line that opens the limits few people change, and the limits.
fn advanced(s: &App, stdio: &Stdio, window: WindowId) -> El {
    let open = stdio.advanced;
    let heading = crate::ui::kit::disclosure(
        s,
        advanced::HEADING,
        if open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        },
        open,
        super::super::toggle_advanced,
    )
    .key(keys::ADVANCED);
    let part = col().w_full().min_w(0.).gap(S8).child(row().child(heading));
    if !open {
        return part;
    }
    let mut rows: Vec<El> = Field::ALL
        .into_iter()
        .zip(&stdio.limits)
        .map(|(field, edit)| limit(s, stdio, field, edit, window))
        .collect();
    rows.push(remember(s, stdio.form.advanced().remember()));
    part.child(card(s, rows))
}

/// One limit: its number, and the unit after it.
fn limit(s: &App, stdio: &Stdio, field: Field, edit: &TextEdit, window: WindowId) -> El {
    let key = keys::limit(field);
    let editor = leaving(
        input(
            s,
            edit,
            key.to_owned(),
            &format!("{}, {}", field.label(), field.unit()),
            false,
            move |s| {
                super::super::held(s, window)
                    .and_then(|stdio| super::super::limit_mut(stdio, field))
            },
            move |s, _| super::super::limit_edited(s, window, field),
        ),
        window,
        key.to_owned(),
    );
    line_of(
        s,
        field.label(),
        LIMIT_LABEL,
        LIMIT_LEAST,
        row()
            .min_w(0.)
            .gap(S8)
            .center_y()
            .child(row().w(LIMIT_WIDTH).child(boxed(s, editor)))
            .child(
                text(field.unit())
                    .font(BODY)
                    .color(s.palette.ink_2)
                    .nowrap()
                    .a11y_hidden(),
            ),
        wrong(s, stdio, key, false, stdio.form.limit_problem(field)),
    )
}

fn remember(s: &App, on: bool) -> El {
    line_of(
        s,
        advanced::REMEMBER,
        LIMIT_LABEL,
        LIMIT_LEAST,
        crate::ui::kit::switch(
            s,
            advanced::REMEMBER,
            on,
            true,
            super::super::toggle_remember,
        )
        .key(keys::REMEMBER),
        Some(note(s, advanced::REMEMBER_NOTE)),
    )
}
