//! What the change of an installed server's sandbox draws: the page that
//! picks the sandbox, and the review with Apply and restart. Every sentence
//! is core's (`alfonso_core::panes::catalog::add_server::stdio::side`).

use alfonso_core::panes::catalog::add_server::stdio::side::{
    self, APPLY, Approval, Blocked, CHECK_AGAIN, CHOOSE_TITLE, Progress, READING, REVIEW_TITLE,
    Review, SETTINGS_UNREAD, Sides, UNREAD,
};
use alfonso_core::panes::catalog::review::words::THIS_COMPUTER;
use alfonso_core::panes::plan_change::APPLYING;

use super::super::super::draw::status;
use super::super::server::{self, Server};
use super::saving::fact;
use super::*;
use crate::source::connections::add_server as runtime;

pub(in super::super::super) fn draw(s: &InWindow, opened: &Opened, server: &Server) -> Frame {
    match &server.review {
        Some(review) => reviewing(s, opened, server, review),
        None => picking(s, server),
    }
}

/// Why something couldn't be read, with Try again: the adapter's list when
/// `list`, and its settings otherwise.
fn unread(s: &App, said: &str, list: bool) -> El {
    let key = if list {
        keys::TRY_SERVER
    } else {
        keys::TRY_SETTINGS
    };
    col()
        .key(format!("{key}-line"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(problem(s, said))
        .child(row().child(button(
            s,
            key,
            words::TRY_AGAIN,
            action::Size::Compact,
            true,
            move |s: &mut App, tx: &mut Tx| {
                server::read_again(s, tx, list, !list);
            },
        )))
}

/// Core's sentence for what stops the change, with Try again where another
/// read may mend it.
fn stopped(s: &App, blocked: Blocked) -> Option<El> {
    let words = blocked.words()?;
    Some(match blocked {
        Blocked::SettingsUnread => unread(s, SETTINGS_UNREAD, false),
        Blocked::SandboxUnread => unread(s, UNREAD, true),
        Blocked::SandboxesUnchecked => unread(s, choices::UNCHECKED, true),
        // Neither is a fault: the change only waits.
        Blocked::NotLoaded | Blocked::LevelChanging => status(s, words),
        _ => problem(s, words),
    })
}

/// The server's name and this computer's.
fn title_line(s: &App, server: &Server) -> Option<El> {
    let computer = crate::panes::catalog::approval_computer_name(s);
    heading(&server.name, computer).map(|line| strong(s, &line).wrap_anywhere())
}

/// The folder the program starts in, as the adapter has it. The person can't
/// change it here, and reads it where it is what stops the change.
fn starts_in<'a>(s: &'a App, sides: &'a Sides) -> Option<&'a str> {
    let server = sides.server()?;
    let overview = s.data.connections.overview.as_ref()?;
    let row = overview
        .connections
        .iter()
        .find(|row| row.local() && row.server.as_deref() == Some(server))?;
    match sides.side(row, true, None)?.sandbox {
        side::Shown::Current(current) => current.working_folder,
        _ => None,
    }
}

/// Server sandbox: the page the install's form opens, over the server's
/// entry in the settings.
fn picking(s: &InWindow, server: &Server) -> Frame {
    let sides = runtime::stdio::side::sides(s);
    let blocked = sides.review().err();
    let mut body = body().children(title_line(s, server));
    if let Some(sandbox) = sides.sandbox() {
        // The sandbox picked takes the keyboard when the page appears, or
        // the first one that can be picked.
        let first = sandbox
            .picked()
            .into_iter()
            .chain(IN_ORDER)
            .find(|access| sides.offered().available(*access))
            .map_or(keys::CANCEL.to_owned(), keys::sandbox);
        let (offered, container) = (sides.offered(), sides.container());
        body = choosing(s, body, sandbox, offered, container, &server.typed)
            .key("add-server-installed-sandbox")
            .on_mount(move |_: &mut App, tx: &mut Tx| {
                crate::ui::focus_when_shown(tx, first.clone());
            });
    }
    body = body.children(blocked.and_then(|blocked| {
        match blocked {
            Blocked::Reading => Some(status(s, READING)),
            // Said beside the sandboxes.
            Blocked::SandboxUnavailable(_) | Blocked::SandboxesUnchecked => None,
            Blocked::SandboxUnread if sides.offered().reading() == Reading::Failed => None,
            Blocked::WorkingFolderOutside => Some(
                col()
                    .key("add-server-folder-outside")
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .children(
                        starts_in(s, sides)
                            .map(|folder| fact(s, words::WORKING_FOLDER, true, folder)),
                    )
                    .children(stopped(s, blocked)),
            ),
            _ => stopped(s, blocked),
        }
    }));
    let ready = server::may_review(sides, &server.typed);
    let done = primary_action(s, keys::SANDBOX_DONE, words::DONE, ready, server::done);
    frame(
        s,
        CHOOSE_TITLE.into(),
        HTTP_WIDTH,
        body,
        foot(s, false, (keys::CANCEL, words::CANCEL), Some(done)),
    )
}

/// Review sandbox changes: the program, its sandbox now and the one picked,
/// what pressing does, and how the press goes.
fn reviewing(s: &InWindow, opened: &Opened, server: &Server, review: &Review) -> Frame {
    let sides = runtime::stdio::side::sides(s);
    let progress = sides.progress();
    let approval = server::approval(s);
    let computer = crate::panes::catalog::approval_computer_name(s);
    let proposed = review.proposed();
    let container = review.container();
    let called = choices::title_for(proposed, container);
    let browser =
        choices::browser_note(proposed).filter(|_| sides.offered().why_not(proposed).is_none());
    let body = body()
        .children(title_line(s, server))
        .child(fact(s, words::PROGRAM, true, review.program()))
        .children(
            review
                .working_folder()
                .map(|folder| fact(s, words::WORKING_FOLDER, true, folder)),
        )
        .child(rule(s))
        .child(fact(
            s,
            words::CURRENT,
            true,
            choices::title_for(review.current(), container),
        ))
        .child(labelled(
            s,
            words::PROPOSED,
            strong(s, called)
                .key("add-server-proposed")
                .label(format!("{}: {called}", words::PROPOSED))
                .grow(1.)
                .shrink(),
        ))
        .children(facts(
            s,
            Some(proposed),
            review.folders(),
            sides.offered(),
            container,
        ))
        .children(browser.map(|words| note(s, words).key("add-server-no-browser")))
        .child(rule(s))
        .child(
            note(
                s,
                &review.note(computer.as_deref().unwrap_or(THIS_COMPUTER)),
            )
            .key("add-server-next"),
        )
        .children(standing(
            s,
            sides,
            progress,
            approval.as_ref().err().copied(),
        ));
    let back = progress == Progress::Idle;
    let press = apply_action(s, opened, approval);
    frame(
        s,
        REVIEW_TITLE.into(),
        HTTP_WIDTH,
        body,
        foot(s, back, (keys::CANCEL, words::CANCEL), Some(press)),
    )
}

/// Apply and restart. It is another button for each other approval, so a
/// press held while the page changes under it reaches neither.
fn apply_action(s: &App, opened: &Opened, approval: Result<Approval, Blocked>) -> FootAction {
    let ready = approval.is_ok();
    let revision = approval.as_ref().map_or(0, |approval| {
        let mut hash = DefaultHasher::new();
        (&approval.operation.target, &approval.operation.choice).hash(&mut hash);
        hash.finish()
    });
    let link = runtime::link(s);
    primary_action(s, keys::APPLY_SANDBOX, APPLY, ready, move |s, tx| {
        if let Ok(approved) = &approval {
            server::apply(s, approved, tx);
        }
    })
    .for_review(opened.core.opening(), revision, link, None, ready)
}

/// How the press goes, what the last one came to, and what else keeps the
/// button off.
fn standing(s: &App, sides: &Sides, progress: Progress, blocked: Option<Blocked>) -> Vec<El> {
    if let Some(words) = progress.words() {
        if !matches!(progress, Progress::Waiting | Progress::Unknown) {
            return vec![status(s, words)];
        }
        return vec![
            problem(s, words),
            row().key("add-server-check-sandbox-row").child(button(
                s,
                keys::CHECK_SANDBOX,
                CHECK_AGAIN,
                action::Size::Form,
                true,
                server::check_again,
            )),
        ];
    }
    let mut lines: Vec<El> = sides
        .said()
        .map(|said| problem(s, &said.words()))
        .into_iter()
        .collect();
    lines.extend(blocked.and_then(|blocked| match blocked {
        // A press made before the dialog was closed and opened again.
        Blocked::Busy => Some(status(s, APPLYING)),
        Blocked::Reading => Some(status(s, READING)),
        _ => stopped(s, blocked),
    }));
    lines
}
