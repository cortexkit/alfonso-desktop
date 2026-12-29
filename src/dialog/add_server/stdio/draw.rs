//! What the stdio pages draw. The parts of the page a program is set up on
//! are in `form`, the review and the page after the save in `saving`, and the
//! sandbox page here. Drawing reads only; every press goes back to `super`.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use alfonso_core::panes::catalog::add_server::stdio::Reading;
use alfonso_core::panes::catalog::add_server::stdio::choices::{self, Offered, Sandbox};
use alfonso_core::panes::catalog::add_server::stdio::container::Container;
use alfonso_core::panes::catalog::add_server::stdio::form::Blocked;
use alfonso_core::panes::catalog::add_server::stdio::variables::{
    self, NO_SECRETS, SECRETS_UNCHECKED, Secrets,
};
use alfonso_core::wire::mcp_adapter::Access;
use rune::{Cursor, El, Key, Mods, TextEdit, Tx, col, el, row, text};

use super::super::Opened;
use super::super::draw::{
    CODE_RADIUS, HTTP_WIDTH, LABEL_COLUMN, body, boxed, button, foot, frame, input, labelled, note,
    plain, primary_action, problem, rule, strong, words,
};
use super::super::keys;
use super::{Argument, Changing, Fields, Page, Picks, Retry, Stdio, Typed};
use crate::dialog::{Foot, FootAction, Frame, Weight, foot_action};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{BODY, CONTROL_SMALL, RADIUS_CONTROL, S4, S8, S10, S12, TEXT};
use crate::ui::{action, icon};

mod form;
mod saving;
pub(in super::super) mod server;

pub(in super::super) use form::sections;

/// The sandboxes in the order the page offers them.
pub(super) const IN_ORDER: [Access; 3] = [
    Access::FoldersInternet,
    Access::FoldersOffline,
    Access::Full,
];

/// How big a choice's mark, a folder and a remove mark stand.
const MARK: f32 = 16.;
const SMALL_MARK: f32 = 15.;
/// The room between a mark and its words.
const MARK_GAP: f32 = 9.;
/// How tall one sandbox stands.
const CHOICE_HEIGHT: f32 = 24.;

pub(in super::super) fn draw(s: &InWindow, opened: &Opened, page: Page) -> Frame {
    let stdio = &opened.stdio;
    match (page, &stdio.changing, &stdio.install) {
        (Page::Sandbox, Some(changing), _) => sandbox(s, opened, changing),
        (Page::Review, ..) => saving::review(s, opened),
        (Page::Install, _, Some(install)) => saving::installing(s, opened, install),
        _ => super::super::page::draw(s, opened),
    }
}

/// A line under a field, in the fields' column.
fn under(line: El) -> El {
    row().w_full().min_w(0.).pl(LABEL_COLUMN + S10).child(line)
}

/// Why something couldn't be read, with Try again.
fn unread(s: &App, said: &'static str, key: &'static str, retry: Retry) -> El {
    unread_line(s, said, key, words::TRY_AGAIN, retry)
}

/// The same with the button called `label`.
fn unread_line(s: &App, said: &'static str, key: &'static str, label: &str, retry: Retry) -> El {
    col()
        .key(format!("{key}-line"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(problem(s, said))
        .child(row().child(button(
            s,
            key,
            label,
            action::Size::Compact,
            true,
            move |s: &mut App, tx: &mut Tx| super::try_again(s, retry, tx),
        )))
}

/// Core's sentence for what is wrong with one field, if it has one.
fn said(s: &App, blocked: Option<Blocked>) -> Option<El> {
    blocked
        .and_then(Blocked::words)
        .map(|words| under(problem(s, words)))
}

/// A round minus that removes what stands before it.
fn remove(
    s: &App,
    key: String,
    label: String,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    crate::ui::pressable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .size(CONTROL_SMALL, CONTROL_SMALL)
            .center()
            .radius(RADIUS_CONTROL)
            .cursor(Cursor::Pointer)
            .hover(p.sheet_3)
            .child(icon(&icons::CIRCLE_MINUS, SMALL_MARK, p.ink_3).a11y_hidden()),
        press,
    )
}

fn secrets_unread(s: &App) -> El {
    unread(s, SECRETS_UNCHECKED, keys::TRY_SECRETS, Retry::Secrets)
}

/// The sandbox as the review shows it: the one picked and what the program
/// can reach in it.
fn sandbox_section(s: &App, stdio: &Stdio) -> Vec<El> {
    let own = &stdio.form;
    let (sandbox, offered) = (own.sandbox(), own.offered());
    let stopped = own.sandbox_problem();
    let gone = matches!(stopped, Some(Blocked::SandboxUnavailable(_)));
    let title = sandbox.picked().map(|access| {
        let title = strong(s, choices::title_for(access, own.container()))
            .shrink()
            .key("add-server-sandbox");
        if gone {
            title.color(s.palette.faint_words())
        } else {
            title
        }
    });
    let mut parts = vec![labelled(
        s,
        words::SANDBOX,
        row().grow(1.).min_w(0.).gap(S8).center_y().children(title),
    )];
    if offered.reading() == Reading::Failed {
        parts.push(under(unread(
            s,
            choices::UNCHECKED,
            keys::TRY_SANDBOXES,
            Retry::Sandboxes,
        )));
    } else {
        parts.extend(said(s, stopped));
    }
    parts.extend(facts(
        s,
        sandbox.picked(),
        sandbox.folders(),
        offered,
        own.container(),
    ));
    parts
}

/// What the program can reach in the sandbox picked, with `folders`, or
/// without one the warning that it runs as the person, or that its `container`
/// keeps the server apart. Nothing for a sandbox this computer no longer
/// offers, which would not hold the program to any of it.
fn facts(
    s: &App,
    picked: Option<Access>,
    folders: &[String],
    offered: &Offered,
    container: Option<Container>,
) -> Vec<El> {
    let Some(access) = picked.filter(|access| offered.why_not(*access).is_none()) else {
        return Vec::new();
    };
    if let Some(words) = choices::kept_apart(access, container) {
        return vec![under(kept_apart(s, words))];
    }
    if let Some(words) = offered.notice(access, container) {
        return vec![notice(s, words)];
    }
    let fact = |label: &str, value: &str| {
        labelled(
            s,
            label,
            text(value.to_owned())
                .font(TEXT)
                .color(s.palette.ink_2)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
    };
    let written = choices::can_write(access, folders);
    [
        (words::CAN_READ, choices::can_read(access)),
        (words::CAN_WRITE, written.as_deref()),
        (words::INTERNET, choices::internet(access)),
    ]
    .into_iter()
    .filter_map(|(label, value)| Some(fact(label, value?)))
    .collect()
}

/// That the program's container keeps the server apart, under the choice called
/// that.
fn kept_apart(s: &App, words: &str) -> El {
    note(s, words).key("add-server-kept-apart")
}

/// A warning in a tinted box: that the program runs without a sandbox, or
/// that this computer can't give it a saved key.
fn notice(s: &App, words: &str) -> El {
    col()
        .key("add-server-notice")
        .role("note")
        .w_full()
        .min_w(0.)
        .padding(S12)
        .radius(CODE_RADIUS)
        .fill(s.palette.ask_wash)
        .child(note(s, words))
}

/// Server sandbox: the three sandboxes, each that this computer can't offer
/// with its reason, and the folders of a limited one.
fn sandbox(s: &InWindow, opened: &Opened, changing: &Changing) -> Frame {
    let stdio = &opened.stdio;
    let computer = crate::panes::catalog::approval_computer_name(s);
    let body = body().children(
        heading(stdio.form.name(), computer).map(|line| strong(s, &line).wrap_anywhere()),
    );
    let body = choosing(
        s,
        body,
        &changing.sandbox,
        stdio.form.offered(),
        stdio.form.container(),
        &changing.typed,
    )
    .children(stdio.picker_problem.map(|words| problem(s, words)));
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    foot.actions.push(
        foot_action(s, keys::SANDBOX_CANCEL, words::CANCEL, Weight::Plain).bind(|button| {
            button
                .focusable(true)
                .press_on_return()
                .on_press(super::leave_sandbox)
        }),
    );
    foot.actions.push(primary_action(
        s,
        keys::SANDBOX_DONE,
        words::DONE,
        true,
        super::keep_sandbox,
    ));
    frame(s, words::SANDBOX_TITLE.into(), HTTP_WIDTH, body, foot)
}

/// Adds to `body` what the sandbox page lets the person pick: the three
/// sandboxes, each that this computer can't offer with its reason, and the
/// folders of a limited one. `container` says what the command comes to when
/// its program is Docker or Podman.
fn choosing(
    s: &InWindow,
    mut body: El,
    sandbox: &Sandbox,
    offered: &Offered,
    container: Option<Container>,
    typed: &Typed,
) -> El {
    let window = s.id();
    let picked = sandbox.picked();
    // What a limited sandbox can't do says nothing where none is offered.
    let limited = IN_ORDER
        .into_iter()
        .any(|access| access.limited() && offered.why_not(access).is_none());
    if offered.reading() == Reading::Failed {
        body = body.child(unread(
            s,
            choices::UNCHECKED,
            keys::TRY_SANDBOXES,
            Retry::Sandboxes,
        ));
    }
    for (index, access) in IN_ORDER.into_iter().enumerate() {
        body = body.child(choice(
            s,
            access,
            choices::title_for(access, container),
            picked == Some(access),
            offered.available(access),
        ));
        // Two sandboxes missing for one reason say it once, under the second.
        let reason = offered.why_not(access);
        let again = IN_ORDER
            .get(index + 1)
            .is_some_and(|next| offered.why_not(*next) == reason);
        body = body.children(
            reason
                .filter(|_| !again)
                .map(|words| note(s, words).key(format!("{}-reason", keys::sandbox(access)))),
        );
        // The person reads what a container does before picking it, too.
        let apart = choices::kept_apart(access, container);
        body = body.children(
            apart
                .filter(|_| reason.is_none())
                .map(|words| kept_apart(s, words)),
        );
        if access == Access::FoldersOffline && limited {
            body = body.child(note(s, choices::NO_BROWSER).key("add-server-no-browser"));
        }
    }
    if picked.is_some_and(Access::limited) {
        body = body
            .child(rule(s))
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .child(strong(s, words::FOLDERS).shrink())
                    .child(el().grow(1.))
                    .child(button(
                        s,
                        keys::ADD_FOLDER,
                        words::ADD_FOLDER,
                        action::Size::Compact,
                        true,
                        |s: &mut App, tx: &mut Tx| super::pick_folder(s, Picks::SandboxFolder, tx),
                    )),
            )
            .children(folders(s, sandbox))
            .child(typed_folder(s, typed, window));
    }
    // What a container does stands under its choice already.
    let rest = picked.filter(|access| choices::kept_apart(*access, container).is_none());
    body.children(facts(s, rest, sandbox.folders(), offered, container))
}

/// The program's name and this computer's, as far as either is known.
pub(in super::super) fn heading(name: &str, computer: Option<String>) -> Option<String> {
    match (name.is_empty(), computer) {
        (false, Some(computer)) => Some(format!("{name} \u{b7} {computer}")),
        (false, None) => Some(name.to_owned()),
        (true, computer) => computer,
    }
}

/// One sandbox as a radio, called `title`. One this computer can't offer can't
/// be picked, and shows that it is when it was picked before.
fn choice(s: &App, access: Access, title: &'static str, picked: bool, available: bool) -> El {
    let p = &s.palette;
    let ink = match (available, picked) {
        (false, _) => p.faint_words(),
        (true, true) => p.picked_mark,
        (true, false) => p.ink_2,
    };
    let control = row()
        .key(keys::sandbox(access))
        .role("radio")
        .label(title)
        .checked(picked)
        .focusable(available)
        .disabled(!available)
        .w_full()
        .min_w(0.)
        .min_h(CHOICE_HEIGHT)
        .gap(MARK_GAP)
        .center_y()
        .cursor(crate::ui::hand_if(available))
        .child(
            icon(
                if picked {
                    &icons::CIRCLE_CHECK
                } else {
                    &icons::CIRCLE_DASHED
                },
                MARK,
                ink,
            )
            .a11y_hidden(),
        )
        .child(plain(s, title).color(ink).shrink());
    if available {
        crate::ui::pressable(control, move |s: &mut App, tx: &mut Tx| {
            super::pick_sandbox(s, access, tx)
        })
    } else {
        control
    }
}

/// The folders picked, or what having none means.
fn folders(s: &App, sandbox: &Sandbox) -> Vec<El> {
    if sandbox.folders().is_empty() {
        return vec![note(s, choices::NO_FOLDERS)];
    }
    sandbox
        .folders()
        .iter()
        .map(|folder| {
            let held = folder.clone();
            row()
                .key(format!("add-server-folder-{folder}"))
                .w_full()
                .min_w(0.)
                .gap(MARK_GAP)
                .center_y()
                .child(icon(&icons::FOLDER, SMALL_MARK, s.palette.ink_3).a11y_hidden())
                .child(plain(s, folder).grow(1.).shrink())
                .child(remove(
                    s,
                    keys::remove_folder(folder),
                    format!("Remove {folder}"),
                    move |s: &mut App, tx: &mut Tx| super::remove_folder(s, &held, tx),
                ))
        })
        .collect()
}

/// A folder's path typed instead of picked. Return in the field adds it, as
/// the button does.
fn typed_folder(s: &App, typed: &Typed, window: WindowId) -> El {
    let editor = input(
        s,
        &typed.edit,
        keys::FOLDER_PATH.to_owned(),
        words::FOLDER_PATH,
        false,
        move |s| super::typed(s, window).map(|typed| &mut typed.edit),
        move |s, _| super::typed_folder_edited(s, window),
    )
    .placeholder(words::FOLDER_PATH, s.palette.ink_3)
    .on_input_key(|s: &mut App, ev, tx: &mut Tx| {
        if ev.key != Key::Enter || ev.mods != Mods::default() {
            return false;
        }
        super::add_typed_folder(s, tx);
        true
    });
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
                .child(boxed(s, editor))
                .child(
                    button(
                        s,
                        keys::ADD_TYPED,
                        words::ADD_TYPED,
                        action::Size::Compact,
                        !typed.edit.text.is_empty(),
                        super::add_typed_folder,
                    )
                    .label(format!(
                        "{} {}",
                        words::ADD_TYPED,
                        words::FOLDER_PATH
                    )),
                ),
        )
        .children(typed.refused.then(|| {
            problem(
                s,
                alfonso_core::panes::catalog::add_server::stdio::form::FOLDER_RULE,
            )
        }))
}
