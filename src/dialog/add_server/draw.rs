//! What one opening of Install MCP server… draws for a server at an address
//! after the page it is set up on (`page`): the review with the picks and
//! Install server, and after the add either Sign in to ‹name› or the saved
//! page. The pages for a program run on this computer draw in `stdio`. The
//! parts they all share are here. Drawing reads only; every press goes back
//! to `super`.

use std::borrow::Cow;

use alfonso_core::connect::End;
use alfonso_core::panes::catalog::add_server::dialog::{Blocked, Method, Notice, Page, SavedKey};
use alfonso_core::panes::catalog::add_server::identity::Shows;
use alfonso_core::panes::catalog::add_server::local as adopt;
use alfonso_core::panes::catalog::add_server::receipt::{Saved, Stop};
use alfonso_core::panes::catalog::add_server::reserve::Held as Hold;
use alfonso_core::panes::catalog::add_server::{ALREADY_ADDED, IN_LIST, NAME_RULE, UNCONFIRMED};
use alfonso_core::sign_ins::words::HIDDEN_VALUE;
use alfonso_core::wire::connections::Health;
use alfonso_core::wire::connections::add_mcp::Refusal;
use rune::{Cursor, El, GrowthSpec, TextEdit, Tx, col, el, row, text, text_input};

use super::{Opened, keys};
use crate::dialog::{Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::source::connections::add_server as runtime;
use crate::state::{App, InWindow};
use crate::ui::action;
use crate::ui::icon;
use crate::ui::scale::{
    BODY, CODE, CONTROL_REGULAR, RADIUS_CONTROL, S6, S8, S10, S12, TEXT, TITLE,
};

/// The words the dialog says. Pages that show the same state use the same
/// words.
pub(crate) mod words {
    use alfonso_core::panes::catalog::add_server::stdio::variables;

    /// The Catalog's action that opens the dialog.
    pub(crate) const ENTRY: &str = alfonso_core::commands::INSTALL_SERVER;
    pub(crate) const TITLE: &str = "Install MCP server";
    pub(crate) const HTTP_TITLE: &str = "Install MCP server \u{b7} HTTP";
    pub(crate) const STDIO_TITLE: &str = "Install MCP server \u{b7} stdio";
    pub(crate) const TYPE: &str = "Type";
    pub(crate) const STDIO: &str = "stdio";
    pub(crate) const STDIO_NOTE: &str = "Runs a program on this computer.";
    pub(crate) const HTTP: &str = "HTTP";
    pub(crate) const HTTP_NOTE: &str = "Connects to a server at a URL.";
    pub(crate) const FILL_IN: &str = "Fill in from a configuration";
    pub(crate) const PASTE: &str = "Paste an mcp.json, a command or a URL";
    pub(crate) const OPEN_FILE: &str = "Open file\u{2026}";
    pub(crate) const CHOOSE_ENTRY: &str = "Choose the server to fill in.";
    pub(crate) const SERVER: &str = "Server";
    pub(crate) const ADDRESS: &str = "URL";
    pub(crate) const URL_EXAMPLE: &str = "https://mcp.example.com/mcp";
    /// The address on the review.
    pub(crate) const URL: &str = "Server URL";
    pub(crate) const BROWSER: &str = "Sign in through the browser";
    pub(crate) const BROWSER_NOTE: &str = "Sign in after you install the server.";
    pub(crate) const KEY: &str = "Use a header key";
    pub(crate) const KEY_NOTE: &str = "CortexKit keeps the key in the vault.";
    pub(crate) const NONE: &str = "No sign-in";
    pub(crate) const NONE_NOTE: &str = "Only for servers that don\u{2019}t require an account.";
    pub(crate) const HEADER: &str = "Header name";
    pub(crate) const KEY_FIELD: &str = "Key";
    pub(crate) const BACK: &str = "Back";
    pub(crate) const CANCEL: &str = "Cancel";
    pub(crate) const CONTINUE: &str = "Continue";
    pub(crate) const NAME: &str = "Server name";
    pub(crate) const SIGN_IN_ROW: &str = "Sign-in";
    pub(crate) const BROWSER_SHORT: &str = "Browser";
    pub(crate) const NONE_SHORT: &str = "None";
    pub(crate) const PICKS: &str = "Which Fonsos can use this server?";
    pub(crate) const NO_PICKS: &str = "No Fonso on this computer can be picked now.";
    pub(crate) const BROWSER_CONFIRM: &str = "This computer asks you to verify it\u{2019}s you. You\u{2019}ll sign in next. Changes made with these tools still need approval.";
    pub(crate) const KEY_CONFIRM: &str = "This computer asks you to verify it\u{2019}s you. The key is saved in the vault first, and a declined install won\u{2019}t remove it. Changes made with these tools still need approval.";
    pub(crate) const NONE_CONFIRM: &str = "This computer asks you to verify it\u{2019}s you. Changes made with these tools still need approval.";
    pub(crate) const ADD: &str = "Install server";
    pub(crate) const WAITING: &str =
        "An install for this address is waiting for its answer. Install server waits too.";
    pub(crate) const UNKNOWN: &str = "Couldn\u{2019}t check whether the server was installed. Check again reads your list once more.";
    pub(crate) const CHECK_AGAIN: &str = "Check again";
    pub(crate) const UNCERTAIN: &str =
        "No answer says whether the server was installed. Checking your list\u{2026}";
    pub(crate) const MAYBE_NOT_ADDED: &str = "The server may not have been installed.";
    pub(crate) const PICKS_CHANGED: &str =
        "A Fonso you picked changed or can\u{2019}t be picked now. Review the picks.";
    pub(crate) const REVIEW_PICKS: &str =
        "A Fonso you picked isn\u{2019}t in the fleet. Check the list again.";
    pub(crate) const CHECKING_KEY: &str = "Checking the saved key in the vault\u{2026}";
    pub(crate) const KEY_UNCHECKED: &str = "Couldn\u{2019}t check the saved key in the vault.";
    pub(crate) const SAVED_KEY: &str = "The key saved for this server will be used.";
    pub(crate) const DECLINED: &str =
        "You declined on this computer. The server wasn\u{2019}t installed.";
    pub(crate) const UNKNOWN_AGENT: &str =
        "A Fonso you picked isn\u{2019}t in the fleet. Check the list again.";
    pub(crate) const CANT_CONFIRM: &str = "This computer can\u{2019}t ask you to verify it\u{2019}s you now. The server wasn\u{2019}t installed.";
    pub(crate) const NOT_ADDED: &str = "Service Connections didn\u{2019}t install the server.";
    pub(crate) const NOT_RUNNING: &str =
        "Service Connections isn\u{2019}t running right now. The server wasn\u{2019}t installed.";
    pub(crate) const TOO_OLD: &str =
        "Service Connections on this computer can\u{2019}t install servers yet.";
    pub(crate) const KEY_SAVED: &str = "The key was saved, but the server wasn\u{2019}t installed.";
    pub(crate) const KEY_SAVED_EXISTS: &str = "The key was saved, and the server already exists.";
    pub(crate) const STOP_NOTHING: &str = variables::STOP_NOTHING;
    pub(crate) const STOP_MAYBE: &str = variables::STOP_MAYBE;
    pub(crate) const STOP_NOT_USED: &str = variables::STOP_NOT_USED;
    pub(crate) const STOP_ALREADY: &str = variables::STOP_ALREADY;
    pub(crate) const STOP_CONFLICT: &str = "The vault holds a different key under this server\u{2019}s name. The server wasn\u{2019}t installed.";
    pub(crate) const SIGN_IN_TITLE: &str = "Sign in to";
    pub(crate) const SIGN_IN_NOTE: &str = "The server was installed. Sign in through your browser before the selected Fonsos can use it.";
    pub(crate) const SIGN_IN_WAITING: &str = "Waiting for the server to show in your list\u{2026}";
    pub(crate) const SIGN_IN_UNCHECKED: &str = "Couldn\u{2019}t check your list for the server.";
    pub(crate) const SIGN_IN_GONE: &str =
        "This server was removed or replaced. Nothing starts from here.";
    pub(crate) const SIGN_IN_UNCLEAR: &str =
        "Couldn\u{2019}t tell which server this is. Open it in Sign-ins & keys.";
    pub(crate) const ACTIVE: &str = "The server is connected.";
    pub(crate) const PENDING: &str = "The server is saved, and not connected yet.";
    pub(crate) const STATUS: &str = "The server is in your list.";
    pub(crate) const SIGN_IN: &str = "Sign in\u{2026}";
    pub(crate) const NOT_NOW: &str = "Not now";
    pub(crate) const DONE: &str = "Done";
    /// While a press installs a program this computer runs.
    pub(crate) const WAITING_PROGRAM: &str =
        "An install of this program is waiting for its answer. Install server waits too.";
    pub(crate) const CLOSE: &str = "Close";
    // The stdio pages' labels and buttons. Every other sentence on those
    // pages is core's (`alfonso_core::panes::catalog::add_server::stdio`).
    pub(crate) const PROGRAM_NAME: &str = "Name";
    pub(crate) const PROGRAM: &str = "Program";
    pub(crate) const PROGRAM_EXAMPLE: &str = "npx";
    pub(crate) const ARGUMENTS: &str = "Arguments";
    pub(crate) const ADD_ARGUMENT: &str = "+ Add argument";
    pub(crate) const WORKING_FOLDER: &str = "Working folder";
    pub(crate) const OPTIONAL: &str = "Optional";
    pub(crate) const CHOOSE: &str = "Choose\u{2026}";
    pub(crate) const SANDBOX: &str = "Sandbox";
    pub(crate) const READING: &str = "Reading\u{2026}";
    pub(crate) const CHANGE: &str = "Change\u{2026}";
    pub(crate) const CAN_READ: &str = "Can read";
    pub(crate) const CAN_WRITE: &str = "Can write to";
    pub(crate) const INTERNET: &str = "Internet";
    pub(crate) const REVIEW_TITLE: &str = "Review program and sandbox";
    pub(crate) const SAVE_PROGRAM: &str = "Save program";
    pub(crate) const TRY_AGAIN: &str = "Try again";
    pub(crate) const SANDBOX_TITLE: &str = "Server sandbox";
    pub(crate) const FOLDERS: &str = "Selected folders";
    pub(crate) const ADD_FOLDER: &str = "Add folder\u{2026}";
    pub(crate) const FOLDER_PATH: &str = "Folder\u{2019}s full path";
    pub(crate) const ADD_TYPED: &str = "Add";
    pub(crate) const ENVIRONMENT: &str = "Environment";
    pub(crate) const VARIABLES: &str = "Environment variables";
    pub(crate) const VARIABLES_NOTE: &str =
        "The program gets these when it starts. Secret values are kept in the vault.";
    pub(crate) const ADD_VARIABLE: &str = "+ Add variable";
    pub(crate) const VARIABLE_NAME: &str = "Name";
    pub(crate) const VARIABLE_VALUE: &str = "Value";
    pub(crate) const SECRET: &str = "Secret";
    pub(crate) const CURRENT: &str = "Current";
    pub(crate) const PROPOSED: &str = "Proposed";
    pub(crate) const DONE_NOTE: &str = "The server was saved. It isn\u{2019}t connected yet.";
}

/// How wide the pages after the first stand.
pub(super) const HTTP_WIDTH: f32 = 620.;
/// How wide a field's label stands, beside the field.
pub(super) const LABEL_COLUMN: f32 = 116.;
/// How tall a field stands.
pub(super) const FIELD_HEIGHT: f32 = 30.;
/// The room around the dialog's body.
const BODY_INSET: f32 = 20.;
/// The corners of the picks' list.
const CARD_RADIUS: f32 = 9.;
/// The corners of a notice.
pub(super) const CODE_RADIUS: f32 = 7.;
/// The room between a pick's check, creature and name.
const PICK_GAP: f32 = 9.;
/// The corners of a pick's filled check.
const CHECK_RADIUS: f32 = 3.;
/// How tall one pick stands.
const PICK_HEIGHT: f32 = 32.;
/// From how many Alfonsos on the picks build only the rows in sight.
const VIRTUAL_AT: usize = 40;
/// How big an avatar stands in the picks.
const AVATAR: f32 = 22.;

/// The dialog's frame for the page it shows.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    if let Some(server) = &opened.server {
        return super::stdio::draw_server(s, opened, server);
    }
    if let Some(page) = opened.stdio.page() {
        return super::stdio::draw(s, opened, page);
    }
    match opened.core.page() {
        Page::Form => super::page::draw(s, opened),
        Page::Review => review(s, opened),
        Page::SignIn => sign_in(s, opened),
        Page::Done => done(s, opened),
    }
}

pub(super) fn frame(s: &App, title: String, width: f32, body: El, foot: Foot) -> Frame {
    Frame {
        width,
        label: title.clone(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

/// A step's foot: Back where the step has one, Cancel, and its own action.
pub(super) fn foot(
    s: &App,
    back: bool,
    cancel: (&'static str, &str),
    primary: Option<FootAction>,
) -> Foot {
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    if back {
        foot.leading = Some(back_action(s));
    }
    foot.actions.push(cancel_action(s, cancel.0, cancel.1));
    foot.actions.extend(primary);
    foot
}

pub(super) fn body() -> El {
    col().w_full().min_w(0.).padding(BODY_INSET).gap(S12)
}

pub(super) fn strong(s: &App, words: &str) -> El {
    text(words.to_owned())
        .font(TITLE)
        .color(s.palette.ink)
        .min_w(0.)
        .wrap()
}

pub(super) fn plain(s: &App, words: &str) -> El {
    text(words.to_owned())
        .font(BODY)
        .color(s.palette.ink)
        .min_w(0.)
        .wrap_anywhere()
}

pub(super) fn note(s: &App, words: &str) -> El {
    text(words.to_owned())
        .font(TEXT)
        .color(s.palette.ink_2)
        .w_full()
        .min_w(0.)
        .wrap()
}

/// A line in the form error style: what stopped, said without quoting
/// anything imported.
pub(super) fn problem(s: &App, words: &str) -> El {
    text(words.to_owned())
        .key(format!("add-server-problem-{words}"))
        .font(TEXT)
        .color(s.palette.danger)
        .w_full()
        .min_w(0.)
        .wrap()
        .role("status")
}

pub(super) fn status(s: &App, words: &str) -> El {
    note(s, words)
        .key(format!("add-server-status-{words}"))
        .role("status")
}

pub(super) fn rule(s: &App) -> El {
    el().w_full().h(1.).fill(s.palette.rule)
}

/// `control` with its label before it, in the column the fields line up on.
pub(super) fn labelled(s: &App, label: &str, control: El) -> El {
    row()
        .key(format!("add-server-row-{label}"))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(
            text(label.to_owned())
                .font(BODY)
                .color(s.palette.ink_2)
                .w(LABEL_COLUMN)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
                .a11y_hidden(),
        )
        .child(control)
}

/// A text field in its frame, with its label before it. `access` finds its
/// editor; `edited` hears each change.
pub(super) fn field(
    s: &App,
    edit: &TextEdit,
    key: &'static str,
    label: &str,
    secure: bool,
    access: impl Fn(&mut App) -> Option<&mut TextEdit> + 'static,
    edited: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let input = input(s, edit, key.to_owned(), label, secure, access, edited);
    labelled(s, label, boxed(s, input))
}

/// The editor of a text field, spoken as `label`, for [`boxed`] to frame.
pub(super) fn input(
    s: &App,
    edit: &TextEdit,
    key: String,
    label: &str,
    secure: bool,
    access: impl Fn(&mut App) -> Option<&mut TextEdit> + 'static,
    edited: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let p = &s.palette;
    let mut input = text_input(edit, BODY)
        .key(key)
        .label(label.to_owned())
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .on_edit(move |s: &mut App| s.editor_or_spare(&access))
        .on_input_change(edited);
    if secure {
        input = input.secure().a11y_value(HIDDEN_VALUE);
    }
    input
}

/// The frame a text field's editor stands in.
pub(super) fn boxed(s: &App, input: El) -> El {
    let p = &s.palette;
    row()
        .grow(1.)
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_within_ring(2., 0., p.control_ring)
        .child(input)
}

/// A value the review shows beside its label.
fn fact(s: &App, label: &str, value: &str) -> El {
    labelled(s, label, plain(s, value).grow(1.).shrink())
}

/// A plain command within the body, in the Ask dialog's button style:
/// `size` tall, the form height for an answer standing on its own line and
/// the row height beside a field. A click still moves the keyboard onto it,
/// as it always has, while the focus ring shows only for the keyboard.
pub(super) fn button(
    s: &App,
    key: &'static str,
    label: &str,
    size: action::Size,
    enabled: bool,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let control = action::button(&s.palette, label, action::Weight::Plain, size, enabled)
        .key(key)
        .focus_on_press();
    if enabled {
        crate::ui::pressable(control, press)
    } else {
        control
    }
}

pub(super) fn cancel_action(s: &App, key: &'static str, label: &str) -> FootAction {
    foot_action(s, key, label, Weight::Plain).bind(|button| {
        button
            .focusable(true)
            .press_on_return()
            .on_press(crate::dialog::close_pressed)
    })
}

pub(super) fn primary_action(
    s: &App,
    key: &'static str,
    label: &str,
    ready: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    let weight = if ready {
        Weight::Primary
    } else {
        Weight::Preparing
    };
    foot_action(s, key, label, weight).bind(move |button| {
        button
            .focusable(ready)
            .disabled(!ready)
            .cursor(crate::ui::hand_if(ready))
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if ready {
                    press(s, tx);
                }
            })
    })
}

/// How big Back's arrow stands.
const BACK_ICON: f32 = 14.;

fn back_action(s: &App) -> FootAction {
    let p = &s.palette;
    let label = crate::ui::scale::LABEL;
    let width =
        crate::dialog::line_width(words::BACK, label.size, label.line_px(), crate::ui::MEDIUM)
            + BACK_ICON
            + S6
            + 2. * S8;
    let control = row()
        .key(keys::BACK)
        .role("button")
        .label(words::BACK)
        .focusable(true)
        .h(CONTROL_REGULAR)
        .px(S8)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .hover(p.sheet_3)
        .cursor(Cursor::Pointer)
        .child(icon(&icons::CHEVRON_LEFT, BACK_ICON, p.ink_2).a11y_hidden())
        .child(text(words::BACK).font(label).color(p.ink).nowrap());
    FootAction::fixed(crate::ui::pressable(control, super::back), width)
}

/// The review: the name, the address and the way, the picks, and Add
/// server, with what stands in its way.
fn review(s: &InWindow, opened: &Opened) -> Frame {
    if opened.core.local_mode().is_some() {
        return local_review(s, opened);
    }
    let window = s.id();
    let core = &opened.core;
    let candidates = super::offered(s, opened);
    let hold = super::hold(s, opened);
    let link = runtime::link(s);
    let approval = core.approval(hold, &candidates, link);
    let way = match core.method() {
        Method::Browser => words::BROWSER_SHORT.to_owned(),
        Method::Key => format!("{} \u{b7} {}", words::KEY, core.header_name()),
        Method::Anonymous => words::NONE_SHORT.to_owned(),
    };
    let mut body = body()
        .child(field(
            s,
            &opened.name,
            keys::NAME,
            words::NAME,
            false,
            move |s| super::held_mut(s, window).map(|opened| &mut opened.name),
            move |s, _| super::name_edited(s, window),
        ))
        .children(matches!(approval, Err(Blocked::Name)).then(|| problem(s, NAME_RULE)))
        .child(fact(s, words::URL, core.url()))
        .child(fact(s, words::SIGN_IN_ROW, &way))
        .child(rule(s))
        .child(strong(s, words::PICKS))
        .child(picks(s, opened, &candidates));
    body = body.child(note(
        s,
        match core.method() {
            Method::Browser => words::BROWSER_CONFIRM,
            Method::Key => words::KEY_CONFIRM,
            Method::Anonymous => words::NONE_CONFIRM,
        },
    ));
    body = body.children(standing(s, opened, hold, approval.as_ref().err()));
    // A picture has no daemon link; it shows Add server as a link has it.
    let ready = approval.is_ok() || (opened.picture && approval == Err(Blocked::NoLink));
    let revision = core.revision();
    let add = primary_action(s, keys::ADD, words::ADD, ready, move |s, tx| {
        if let Ok(approved) = &approval {
            super::add(s, approved, revision, link, tx);
        }
    })
    .for_review(core.opening(), revision, link, None, ready);
    frame(
        s,
        words::HTTP_TITLE.into(),
        HTTP_WIDTH,
        body,
        foot(s, !core.pending(), (keys::CANCEL, words::CANCEL), Some(add)),
    )
}

/// The review in local mode: the name, the program, the picks and Add, for
/// a program already set up in this computer's MCP server settings. There
/// is no earlier page, so no Back.
fn local_review(s: &InWindow, opened: &Opened) -> Frame {
    let window = s.id();
    let core = &opened.core;
    let Some(local) = core.local_mode() else {
        return review(s, opened);
    };
    let candidates = super::offered(s, opened);
    let link = runtime::link(s);
    let approval = super::local_approval(s, opened, &candidates, link);
    let body = body()
        .child(field(
            s,
            &opened.name,
            keys::NAME,
            adopt::NAME,
            false,
            move |s| super::held_mut(s, window).map(|opened| &mut opened.name),
            move |s, _| super::name_edited(s, window),
        ))
        .children(matches!(approval, Err(Blocked::Name)).then(|| problem(s, adopt::NAME_RULE)))
        .child(labelled(
            s,
            adopt::PROGRAM,
            text(local.program().to_owned())
                .key("add-server-program")
                .font(CODE)
                .color(s.palette.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        ))
        .child(rule(s))
        .child(strong(s, adopt::PICKS))
        .child(picks(s, opened, &candidates))
        .child(note(
            s,
            if core.picks().is_empty() {
                adopt::NO_PICKS
            } else {
                adopt::WITH_PICKS
            },
        ))
        .children(standing(s, opened, None, approval.as_ref().err()));
    // A picture has no daemon link; it shows Add as a link has it.
    let ready = approval.is_ok() || (opened.picture && approval == Err(Blocked::NoLink));
    let revision = core.revision();
    let label = if local.retry() {
        adopt::TRY_AGAIN
    } else {
        adopt::INSTALL_NOW
    };
    let add = primary_action(s, keys::ADD, label, ready, move |s, tx| {
        if let Ok(approved) = &approval {
            super::add_local(s, approved, revision, link, tx);
        }
    })
    .for_review(core.opening(), revision, link, None, ready);
    frame(
        s,
        adopt::title(local.server()),
        HTTP_WIDTH,
        body,
        foot(s, false, (keys::CANCEL, words::CANCEL), Some(add)),
    )
}

/// The Alfonsos that may be picked, in the fleet's order with those picked
/// when the page opened first, each by its avatar and name, with its
/// workspace to tell same-named ones apart. A fleet longer than a few screens builds only the rows in sight, as the
/// dialog scrolls.
pub(super) fn picks(
    s: &InWindow,
    opened: &Opened,
    candidates: &[alfonso_core::panes::catalog::add_server::picks::Candidate],
) -> El {
    let p = &s.palette;
    if candidates.is_empty() {
        return note(s, words::NO_PICKS);
    }
    let window = s.id();
    let candidates = opened.listed(candidates.to_vec());
    let count = candidates.len();
    let list = col()
        .key("add-server-picks")
        .role("group")
        .label(if opened.core.local_mode().is_some() {
            adopt::PICKS
        } else {
            words::PICKS
        })
        .w_full()
        .min_w(0.)
        .padding(S6)
        .radius(CARD_RADIUS)
        .border(1., p.rule)
        .border_layout();
    if count <= VIRTUAL_AT {
        return list.children(
            candidates
                .iter()
                .map(|candidate| pick(s, opened, candidate)),
        );
    }
    let ids: Vec<String> = candidates.iter().map(|pick| pick.id.clone()).collect();
    list.growth(GrowthSpec::default()).virtual_rows(
        count,
        PICK_HEIGHT,
        move |_: &App, index| Cow::Owned(format!("add-server-pick-slot-{}", ids[index])),
        move |s: &App, index| {
            let s = &InWindow::new(s, window);
            let Some(opened) = super::opened(s, window) else {
                return el().h(PICK_HEIGHT);
            };
            match opened.listed(super::offered(s, opened)).get(index) {
                // The slot's key goes to the row's wrapper; the check
                // inside keeps its own.
                Some(candidate) => col().w_full().child(pick(s, opened, candidate)),
                None => el().h(PICK_HEIGHT),
            }
        },
    )
}

fn pick(
    s: &InWindow,
    opened: &Opened,
    candidate: &alfonso_core::panes::catalog::add_server::picks::Candidate,
) -> El {
    let p = &s.palette;
    let picked = opened.picks().iter().any(|pick| pick.id == candidate.id);
    let label = match &candidate.workspace {
        Some(space) => format!("{} \u{b7} {space}", candidate.name),
        None => candidate.name.clone(),
    };
    let agent = s.model.agents.iter().find(|agent| agent.id == candidate.id);
    let check = if picked {
        row()
            .size(14., 14.)
            .radius(CHECK_RADIUS)
            .fill(p.ink)
            .center()
            .child(icon(&icons::CHECK, 12., p.sheet))
    } else {
        row().child(icon(&icons::SQUARE, 16., p.ink_3))
    };
    let id = candidate.id.clone();
    let control = row()
        .key(keys::pick(&candidate.id))
        .role("checkbox")
        .label(label)
        .checked(picked)
        .focusable(true)
        .w_full()
        .min_w(0.)
        .h(PICK_HEIGHT)
        .px(S8)
        .gap(PICK_GAP)
        .center_y()
        .radius(RADIUS_CONTROL)
        .hover(p.sheet_2)
        .cursor(Cursor::Pointer)
        .child(check.a11y_hidden())
        .children(agent.map(|agent| crate::ui::avatar(s, agent, AVATAR).a11y_hidden()))
        .child(plain(s, &candidate.name).shrink().truncate())
        .children(candidate.workspace.as_deref().map(|space| {
            text(space.to_owned())
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }));
    crate::ui::pressable(control, move |s: &mut App, tx: &mut Tx| {
        super::toggle_pick(s, &id, tx)
    })
}

/// What stands in Add server's way, or what the last press came to.
fn standing(s: &App, opened: &Opened, hold: Option<Hold>, blocked: Option<&Blocked>) -> Vec<El> {
    let core = &opened.core;
    let mut lines = Vec::new();
    match hold {
        Some(Hold::Waiting) => lines.push(status(s, words::WAITING)),
        Some(Hold::Unknown { checking }) => {
            lines.push(problem(s, words::UNKNOWN));
            lines.push(row().key("add-server-check_add-row").child(button(
                s,
                keys::CHECK_ADD,
                words::CHECK_AGAIN,
                action::Size::Form,
                !checking,
                super::check_add,
            )));
        }
        None => {}
    }
    match core.saved_key() {
        Some(SavedKey::Checking) => lines.push(status(s, words::CHECKING_KEY)),
        Some(SavedKey::Unchecked) => {
            lines.push(problem(s, words::KEY_UNCHECKED));
            lines.push(row().key("add-server-check_key-row").child(button(
                s,
                keys::CHECK_KEY,
                words::CHECK_AGAIN,
                action::Size::Form,
                true,
                super::check_key,
            )));
        }
        Some(SavedKey::Ready) => lines.push(status(s, words::SAVED_KEY)),
        None => {}
    }
    match blocked {
        Some(Blocked::Picks(_)) => lines.push(problem(s, words::PICKS_CHANGED)),
        Some(Blocked::ReviewPicks) => lines.push(problem(s, words::REVIEW_PICKS)),
        _ => {}
    }
    if let Some(notice) = core.notice() {
        // In local mode, the refusals of a local add say what happened to the
        // program; the rest say what any add's refusal says.
        let own = if core.local_mode().is_some() {
            adopt::refused
        } else {
            |_: &Refusal| None
        };
        lines.push(notice_line(s, notice, own));
    }
    lines
}

/// What the last press came to. `own` are the words the page has for a
/// refusal; without any it says what every install's refusal says.
pub(super) fn notice_line(
    s: &App,
    notice: &Notice,
    own: fn(&Refusal) -> Option<&'static str>,
) -> El {
    match notice {
        Notice::Stopped(stop) => problem(s, stopped(stop)),
        Notice::Refused { refusal, key_saved } => {
            if let Some(said) = own(refusal) {
                return problem(s, said);
            }
            let said = match refusal {
                Refusal::Declined => words::DECLINED,
                Refusal::AlreadyAdded { .. } => ALREADY_ADDED,
                Refusal::UnknownAgent => words::UNKNOWN_AGENT,
                Refusal::ConfirmationUnavailable => words::CANT_CONFIRM,
                Refusal::NotRunning => words::NOT_RUNNING,
                Refusal::TooOld => words::TOO_OLD,
                Refusal::InvalidRequest
                | Refusal::ServerNotConfigured
                | Refusal::ServerChanged
                | Refusal::AdapterUnavailable
                | Refusal::AdapterProtocolError
                | Refusal::NameInUse
                | Refusal::NeedsThisComputer
                | Refusal::Other => words::NOT_ADDED,
            };
            let key = match (refusal, key_saved) {
                (_, false) => None,
                (Refusal::AlreadyAdded { .. }, true) => Some(words::KEY_SAVED_EXISTS),
                (_, true) => Some(words::KEY_SAVED),
            };
            match key {
                Some(key) => problem(s, &format!("{said} {key}")),
                None => problem(s, said),
            }
        }
        Notice::NotSent {
            words: said,
            key_saved,
        } => {
            if *key_saved {
                problem(s, &format!("{said} {}", words::KEY_SAVED))
            } else {
                problem(s, said)
            }
        }
        Notice::Uncertain => status(s, words::UNCERTAIN),
        Notice::InList => status(s, IN_LIST),
        Notice::MaybeNotAdded => problem(s, words::MAYBE_NOT_ADDED),
    }
}

/// What a create that stopped the add says may be in the vault now.
fn stopped(stop: &Stop) -> &'static str {
    if *stop == Stop::Conflict {
        return words::STOP_CONFLICT;
    }
    match stop.saved() {
        Saved::Nothing => words::STOP_NOTHING,
        Saved::Maybe => words::STOP_MAYBE,
        Saved::NotUsed => words::STOP_NOT_USED,
        Saved::Already => words::STOP_ALREADY,
    }
}

/// Sign in to ‹name›, after a browser add: the exact address, and Sign in…
/// once the overview lists the server waiting for its sign-in and the
/// vault offers one. Not now closes it, starting nothing.
fn sign_in(s: &InWindow, opened: &Opened) -> Frame {
    let core = &opened.core;
    let name = core.added().map_or("", |added| added.plan.name.as_str());
    let url = core
        .identity()
        .map_or(core.url(), |identity| identity.url());
    let shows = core.identity().map(|identity| identity.shows());
    let row_end = opened
        .sign_in_need()
        .and_then(|need| crate::panes::sign_ins::connect_row_of(s, s.id(), &need))
        .map(|row| row.end);
    // The vault takes one sign-in at a time.
    let waits = opened
        .sign_in_need()
        .is_some_and(|need| s.panes.sign_ins.vault.another_open(&need));
    let mut body = body()
        .child(plain(s, url))
        .child(note(s, words::SIGN_IN_NOTE));
    match shows {
        Some(Shows::Waiting) => body = body.child(status(s, words::SIGN_IN_WAITING)),
        Some(Shows::Unchecked { checking }) => {
            body = body.child(problem(s, words::SIGN_IN_UNCHECKED)).child(
                row().key("add-server-check_list-row").child(button(
                    s,
                    keys::CHECK_LIST,
                    words::CHECK_AGAIN,
                    action::Size::Form,
                    !checking,
                    super::check_list,
                )),
            );
        }
        Some(Shows::SignIn) => match row_end {
            Some(End::Waiting) => {
                let step = opened
                    .sign_in_need()
                    .and_then(|need| crate::panes::sign_ins::connect_session(s, &need));
                body =
                    body.child(step.unwrap_or_else(|| status(s, alfonso_core::connect::WAITING)));
            }
            Some(End::Connected) => {
                body = body.child(status(s, alfonso_core::connect::CONNECTED));
            }
            Some(End::SignIn) if waits => {
                body = body.child(status(s, alfonso_core::sign_ins::words::ANOTHER_OPEN));
            }
            _ => {}
        },
        Some(Shows::Status(health)) => body = body.child(status(s, health_words(health))),
        Some(Shows::Unclear) => body = body.child(problem(s, words::SIGN_IN_UNCLEAR)),
        Some(Shows::Gone) => body = body.child(problem(s, words::SIGN_IN_GONE)),
        Some(Shows::Unconfirmed) => body = body.child(problem(s, UNCONFIRMED)),
        None => {}
    }
    let ready = core
        .identity()
        .is_some_and(|identity| identity.may_sign_in())
        && row_end == Some(End::SignIn)
        && !waits;
    let title = format!("{} {name}", words::SIGN_IN_TITLE);
    frame(
        s,
        title,
        HTTP_WIDTH,
        body,
        foot(
            s,
            false,
            (keys::NOT_NOW, words::NOT_NOW),
            Some(primary_action(
                s,
                keys::SIGN_IN,
                words::SIGN_IN,
                ready,
                super::sign_in,
            )),
        ),
    )
}

/// How an added server the overview lists in another state than waiting
/// for its sign-in shows: as it is, with no Sign in offer.
fn health_words(health: Health) -> &'static str {
    match health {
        Health::Active => words::ACTIVE,
        Health::Pending => words::PENDING,
        _ => words::STATUS,
    }
}

/// Added with a key or with no sign-in: saved, not connected yet.
fn done(s: &InWindow, opened: &Opened) -> Frame {
    let url = opened
        .core
        .added()
        .map_or(opened.core.url(), |added| added.plan.url.as_str());
    let body = body().child(plain(s, url)).child(note(s, words::DONE_NOTE));
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    foot.actions.push(
        foot_action(s, keys::DONE, words::DONE, Weight::Primary).bind(|button| {
            button
                .focusable(true)
                .press_on_return()
                .on_press(crate::dialog::close_pressed)
        }),
    );
    frame(s, words::HTTP_TITLE.into(), HTTP_WIDTH, body, foot)
}
