//! What the review with Save program draws, and the page after the save.

use alfonso_core::panes::catalog::add_server::dialog::Notice;
use alfonso_core::panes::catalog::add_server::local::LocalApproval;
use alfonso_core::panes::catalog::add_server::stdio::choices;
use alfonso_core::panes::catalog::add_server::stdio::form::{
    Blocked as FormBlocked, NAMES_UNCHECKED,
};
use alfonso_core::panes::catalog::add_server::stdio::install::{self, Install, Shows};
use alfonso_core::panes::catalog::add_server::stdio::save::{self, Blocked, Progress};
use alfonso_core::panes::catalog::add_server::stdio::variables::{self, NO_SECRETS, Row, Secrets};
use alfonso_core::panes::persona_config::SAVING;
use alfonso_core::panes::settings::safety;
use rune::{El, col, row, text};

use super::super::super::draw::{LABEL_COLUMN, cancel_action, notice_line, picks, status};
use super::super::saving;
use super::*;
use crate::source::connections::add_server as runtime;

/// One fact of the review beside its label, which several lines may share:
/// the lines after the first leave `label` out. The value is spoken with its
/// label.
pub(super) fn fact(s: &App, label: &str, shown: bool, value: &str) -> El {
    beside(
        s,
        if shown { label } else { "" },
        plain(s, value)
            .label(format!("{label}: {value}"))
            .grow(1.)
            .shrink(),
    )
}

/// `control`, which may take several lines, with `label` before its first.
fn beside(s: &App, label: &str, control: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .items_start()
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

/// Review program and sandbox: exactly what Save program writes, what stops
/// it, and how the press goes.
pub(super) fn review(s: &InWindow, opened: &Opened) -> Frame {
    let stdio = &opened.stdio;
    let own = &stdio.form;
    let approval = saving::save_approval(s, opened);
    let computer = crate::panes::catalog::approval_computer_name(s);
    let folder = if own.sandbox().starts_in_temporary_folder() {
        choices::TEMPORARY_FOLDER
    } else {
        own.working_folder()
    };
    let sandbox = own.sandbox();
    let browser = sandbox
        .picked()
        .filter(|access| own.offered().available(*access))
        .and_then(choices::browser_note);
    let body = body()
        .children(heading(own.name(), computer).map(|line| strong(s, &line).wrap_anywhere()))
        .child(fact(
            s,
            words::PROGRAM,
            true,
            &save::program_line(own.program(), own.args()),
        ))
        .children((!folder.is_empty()).then(|| fact(s, words::WORKING_FOLDER, true, folder)))
        .children(variables(s, stdio))
        .child(rule(s))
        .children(sandbox_section(s, stdio))
        .children(browser.map(|words| note(s, words).key("add-server-no-browser")))
        .children(limits(s, stdio))
        .child(rule(s))
        .child(note(s, save::next_line(&stdio.variables)).key("add-server-next"))
        .children(standing(s, opened, approval.as_ref().err().copied()));
    // A picture has no daemon link; it shows the button as a link has it.
    let ready = approval.is_ok() || (opened.picture && approval == Err(Blocked::NoLink));
    let link = runtime::link(s);
    // The button is another one for each other approval, so a press held
    // while the page changes under it reaches neither.
    let revision = approval.as_ref().map_or(0, |approval| {
        let mut hash = DefaultHasher::new();
        (&approval.operation.target, &approval.operation.choice).hash(&mut hash);
        hash.finish()
    });
    let pending = stdio.saving().attempt().is_some();
    let press = primary_action(
        s,
        keys::SAVE_PROGRAM,
        words::SAVE_PROGRAM,
        ready,
        move |s, tx| {
            if let Ok(approved) = &approval {
                saving::save(s, approved, tx);
            }
        },
    )
    .for_review(opened.core.opening(), revision, link, None, ready);
    frame(
        s,
        words::REVIEW_TITLE.into(),
        HTTP_WIDTH,
        body,
        foot(s, !pending, (keys::CANCEL, words::CANCEL), Some(press)),
    )
}

/// The limits the person changed under Advanced. Without any the review says
/// nothing of them, as nothing of them is written.
fn limits(s: &App, stdio: &Stdio) -> Vec<El> {
    let lines = stdio.form.advanced().limits().lines();
    if lines.is_empty() {
        return Vec::new();
    }
    std::iter::once(rule(s))
        .chain(
            lines
                .iter()
                .map(|(label, value)| fact(s, label, true, value)),
        )
        .collect()
}

/// The variables, a secret one without its value, each with what became of
/// its key under it, or why it stops the save.
fn variables(s: &App, stdio: &Stdio) -> Vec<El> {
    let stopped = stdio.variables_problem();
    let line = |index: usize, one: &Row| {
        let id = one.id();
        let here = stopped.filter(|stop| stop.row() == Some(id));
        let unread = matches!(here, Some(variables::Blocked::KeyUnchecked(_)));
        let said = here
            .filter(|_| !unread)
            .and_then(variables::Blocked::words)
            .or_else(|| stdio.variables.said(id));
        col()
            .key(format!("add-server-review-variable-{index}"))
            .role("group")
            .label(one.name().to_owned())
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(fact(s, words::ENVIRONMENT, index == 0, &one.line()))
            .children(said.map(|words| {
                under(problem(s, words).key(format!("add-server-review-variable-{index}-said")))
            }))
            .children(unread.then(|| {
                under(unread_line(
                    s,
                    variables::KEY_UNCHECKED,
                    keys::CHECK_VAULT,
                    words::CHECK_AGAIN,
                    Retry::Vault,
                ))
            }))
    };
    let mut lines: Vec<El> = stdio
        .variables
        .rows()
        .iter()
        .enumerate()
        .map(|(index, one)| line(index, one))
        .collect();
    // What was held as a secret is gone, and only the form can fill it in
    // again.
    let erased = stdio.variables.secrets() == Secrets::Off
        && matches!(stopped, Some(variables::Blocked::ValueEmpty(_)));
    match stopped.filter(|stop| stop.row().is_none()) {
        Some(variables::Blocked::SecretsUnchecked) => lines.push(under(secrets_unread(s))),
        Some(stop) => lines.extend(stop.words().map(|words| under(problem(s, words)))),
        None if erased => lines.push(notice(s, NO_SECRETS)),
        None => {}
    }
    lines
}

/// How the press on Save program goes, what the last one came to, and what
/// else keeps the button off.
fn standing(s: &App, opened: &Opened, blocked: Option<Blocked>) -> Vec<El> {
    let stdio = &opened.stdio;
    let progress = stdio
        .saving()
        .attempt()
        .and_then(|attempt| saving::saves(s).progress(attempt));
    let said = match progress {
        Some(Progress::KeepingKeys | Progress::Planning | Progress::Applying { asks: false }) => {
            return vec![status(s, SAVING)];
        }
        Some(Progress::Applying { asks: true }) => {
            return vec![status(s, safety::waiting())];
        }
        Some(Progress::Checking) => return vec![status(s, save::CHECKING)],
        Some(Progress::Unsure { waiting }) => {
            let words = if waiting {
                save::STILL_ASKING
            } else {
                save::CANT_TELL
            };
            return vec![
                problem(s, words),
                row().key("add-server-check-save-row").child(button(
                    s,
                    keys::CHECK_SAVE,
                    save::CHECK_AGAIN,
                    action::Size::Form,
                    true,
                    saving::check_save,
                )),
            ];
        }
        None => stdio.saving().said(),
    };
    let mut lines: Vec<El> = said
        .map(|why| problem(s, why.words()))
        .into_iter()
        .collect();
    let own = &stdio.form;
    if own.names_problem() == Some(FormBlocked::NamesUnchecked) {
        lines.push(unread(s, NAMES_UNCHECKED, keys::TRY_NAMES, Retry::Names));
    }
    // The sandbox and the variables say theirs where they stand.
    let field = own
        .name_problem()
        .or_else(|| own.program_problem())
        .or_else(|| own.working_folder_problem());
    lines.extend(
        field
            .and_then(FormBlocked::words)
            .map(|words| problem(s, words)),
    );
    if let Some(blocked @ (Blocked::Held | Blocked::LevelChanging)) = blocked {
        lines.extend(blocked.words().map(|words| status(s, words)));
    }
    lines
}

/// The start of a page that comes by itself, when an answer arrives: its key
/// is `name`, and as it appears the control `first` takes the keyboard, since
/// the one that had it is gone.
fn arriving(s: &App, install: &Install, name: &'static str, first: String) -> El {
    let computer = crate::panes::catalog::approval_computer_name(s);
    body()
        .key(name)
        .on_mount(move |_: &mut App, tx: &mut Tx| {
            crate::ui::focus_when_shown(tx, first.clone());
        })
        .children(heading(install.name(), computer).map(|line| strong(s, &line).wrap_anywhere()))
}

/// The page after the save: which Alfonsos may use the program, and Install
/// server once this computer has loaded it. Nothing leads back, because the
/// program is saved.
pub(super) fn installing(s: &InWindow, opened: &Opened, install: &Install) -> Frame {
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    // Nothing is left to press, so the page only says why.
    let shows = install.shows();
    if matches!(shows, Shows::Changed | Shows::Installed) {
        let why = match (shows.words(), install.notice()) {
            (Some(words), _) => problem(s, words),
            (None, Some(notice)) => said(s, notice),
            // Installed by this page's own press while another dialog stood
            // over it, so it didn't close.
            (None, None) => status(s, words::STATUS),
        };
        let body = arriving(s, install, "add-server-over", keys::CLOSE.into()).child(why);
        foot.actions
            .push(cancel_action(s, keys::CLOSE, words::CLOSE));
        return frame(s, words::STDIO_TITLE.into(), HTTP_WIDTH, body, foot);
    }
    let candidates = super::super::super::offered(s, opened);
    let first = candidates
        .first()
        .map_or(keys::CANCEL.to_owned(), |candidate| {
            keys::pick(&candidate.id)
        });
    let link = runtime::link(s);
    let approval = saving::install_approval(s, install, &candidates, link);
    let body = arriving(s, install, "add-server-installing", first)
        .child(note(s, install::CHOOSE_WHO))
        .child(rule(s))
        .child(strong(s, words::PICKS))
        .child(picks(s, opened, &candidates))
        .child(note(s, install.asks()))
        .children(waiting(s, install, approval.as_ref().err()))
        .children(
            install
                .closing()
                .map(|words| note(s, words).key("add-server-closing")),
        );
    let ready =
        approval.is_ok() || (opened.picture && matches!(approval, Err(install::Blocked::NoLink)));
    foot.actions
        .push(cancel_action(s, keys::CANCEL, words::CANCEL));
    foot.actions
        .push(install_action(s, opened, install, approval, link, ready));
    frame(s, words::STDIO_TITLE.into(), HTTP_WIDTH, body, foot)
}

fn install_action(
    s: &App,
    opened: &Opened,
    install: &Install,
    approval: Result<LocalApproval, install::Blocked>,
    link: Option<u64>,
    ready: bool,
) -> FootAction {
    let revision = install.revision();
    primary_action(s, keys::ADD, words::ADD, ready, move |s, tx| {
        if let Ok(approved) = &approval {
            saving::install(s, approved, revision, link, tx);
        }
    })
    .for_review(opened.core.opening(), revision, link, None, ready)
}

/// What keeps Install server off, and what the last press came to.
fn waiting(s: &App, install: &Install, blocked: Option<&install::Blocked>) -> Vec<El> {
    let mut lines = Vec::new();
    let shows = install.shows();
    match (shows, shows.words()) {
        (Shows::Waiting, Some(words)) => lines.push(status(s, words)),
        (_, Some(words)) => {
            lines.push(problem(s, words));
            lines.push(row().key("add-server-try-loading-row").child(button(
                s,
                keys::TRY_LOADING,
                words::TRY_AGAIN,
                action::Size::Form,
                true,
                saving::try_loading,
            )));
        }
        _ => {}
    }
    match blocked {
        Some(install::Blocked::Picks(_)) => lines.push(problem(s, words::PICKS_CHANGED)),
        Some(install::Blocked::ReviewPicks) => lines.push(problem(s, words::REVIEW_PICKS)),
        _ => {}
    }
    let notice = install.notice();
    let out = matches!(blocked, Some(install::Blocked::Held))
        || (shows == Shows::Pressed && notice.is_none());
    if out {
        lines.push(status(s, words::WAITING_PROGRAM));
    }
    lines.extend(notice.map(|notice| said(s, notice)));
    lines
}

/// What the last press on Install server came to. A program just saved has
/// words of its own for some refusals.
fn said(s: &App, notice: &Notice) -> El {
    notice_line(s, notice, install::refused)
}
