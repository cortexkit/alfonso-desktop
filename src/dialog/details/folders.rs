use std::rc::Rc;

use alfonso_core::{panes::details_dialog::folders as rules, wire::projects::Write};
use rune::{El, FileDialogOptions, FileDialogResult, GrowthSpec, Tx, col, el, row};

use super::window::cards::{card, glyph, listed, title, under};
use super::{Call, Opened, Reading, draw, opened, opened_mut, send};
use crate::state::{InWindow, WindowId};
use crate::ui::scale::{BODY, DETAILS_ROW_GAP, DETAILS_ROW_PAD, S4, S6, S8, S10, S16};
use crate::{dialog::Weight, icons, state::App, ui::icon};

mod there;
pub(super) use there::{Feedback, poll_feedback};
pub(super) use there::{
    begin_reads as begin_reads_there, changed as changed_there, listed as listed_there,
    reads_due as reads_due_there, resolved, shown as shown_there,
};
#[cfg(test)]
pub(crate) use there::{press_remove, resolve_request};

pub(super) const PICK: &str = "details-folder-pick";
pub(super) const ADD: &str = "details-folder-add";
const CANCEL: &str = "details-folder-cancel";
const REMOVE: &str = "details-folder-remove";

/// What a press on a row's Remove does.
type Press = Box<dyn Fn(&mut App, &mut Tx)>;

/// A row's Remove: whether it can act, and what a press does.
type RemoveButton = (bool, crate::ui::action::Waiting, Press);

fn remove_key(path: &str) -> String {
    format!("{REMOVE}-{path}")
}

fn project_id<'a>(s: &App, opened: &'a Opened) -> Option<&'a str> {
    let id = opened.original.project_id.as_deref()?;
    (s.agent(opened.agent())?.project_id.as_deref() == Some(id)
        && super::local_agent(s, opened.agent()))
    .then_some(id)
}

fn working_root<'a>(s: &'a App, opened: &Opened, id: &str) -> Option<&'a str> {
    let details = s.data.details.by_agent.get(opened.agent())?;
    if details.project.as_ref()?.id != id {
        return None;
    }
    details.working_root.as_deref()
}

fn choose(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let Some(id) = project_id(s, opened) else {
        return;
    };
    if s.windows.get(tx.window_key()).gate.looks_only() || !opened.folders.can_pick(id) {
        return;
    }
    let (opening, phase) = (opened.opening.clone(), opened.phase);
    // The picker answers in a later frame: what it picked goes to the
    // dialog of the window that asked, and nowhere once that has closed.
    let window = s.windows.id_of(tx.window_key());
    opened_mut(s, window).unwrap().folders.picker_problem = None;
    tx.open_folder(
        FileDialogOptions {
            title: rules::PICK_TITLE.into(),
            ..Default::default()
        },
        move |s: &mut App, result, tx| picked(s, window, result, &opening, phase, tx),
    );
}

fn picked(
    s: &mut App,
    window: WindowId,
    result: FileDialogResult,
    opening: &str,
    phase: usize,
    tx: &mut Tx,
) {
    let result = crate::panes::projects::picked_path(result);
    if !s.windows.has(window) {
        return;
    }
    let Some(opened) =
        opened(s, window).filter(|held| held.opening == opening && held.phase == phase)
    else {
        return;
    };
    let Some(id) = project_id(s, opened).map(str::to_owned) else {
        return;
    };
    let path = match result {
        Ok(path) => path,
        Err(words) => {
            opened_mut(s, window).unwrap().folders.picker_problem = Some(words);
            None
        }
    };
    if let Some(path) = path
        && opened_mut(s, window).unwrap().folders.pick(&id, path)
        && s.windows.id(tx.window_key()) == Some(window)
    {
        crate::ui::focus_when_shown(tx, ADD);
        tx.instant();
    }
}

/// The system picker answers `path` for the dialog open in `window`, as
/// its callback would for a picker opened on this same page visit, for a
/// test.
#[cfg(test)]
pub(crate) fn pick_in(s: &mut App, window: WindowId, path: std::path::PathBuf, tx: &mut Tx) {
    let Some((opening, phase)) = opened(s, window).map(|held| (held.opening.clone(), held.phase))
    else {
        return;
    };
    picked(s, window, Ok(Some(path)), &opening, phase, tx);
}

pub(super) fn cancel(s: &mut App, tx: &mut Tx) -> bool {
    if !opened_mut(s, tx.window_key()).is_some_and(|held| {
        held.archive.is_none()
            && matches!(held.page, super::Page::Rows | super::Page::Identity(_))
            && held.folders.cancel()
    }) {
        return false;
    }
    crate::ui::focus_when_shown(tx, PICK);
    tx.instant();
    true
}

fn change(s: &mut App, path: Option<&str>, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let Some(id) = project_id(s, opened) else {
        return;
    };
    let (key, write): (String, Option<Write>) = match path {
        Some(path) => (
            remove_key(path),
            opened.folders.remove(id, path, working_root(s, opened, id)),
        ),
        None => (ADD.into(), opened.folders.add(id)),
    };
    let Some(write) = write else { return };
    if !s.allows(&key, &write.operation(), tx) {
        return;
    }
    opened_mut(s, tx.window_key())
        .unwrap()
        .folders
        .start_change(path.is_none());
    send(s, Call::FolderWrite(write), tx);
}

/// Whether `key` is the button that adds a folder.
pub(super) fn adds(key: &str) -> bool {
    key == PICK || key == super::browse::OPEN
}

pub(super) fn keys(s: &App, held: &Opened) -> Vec<String> {
    if there::shown(s, held) {
        return there::keys(s, held);
    }
    let Some(id) = project_id(s, held).filter(|id| held.folders.available(id)) else {
        return Vec::new();
    };
    if held.folders.picked().is_some() {
        return vec![ADD.into(), CANCEL.into()];
    }
    let roots = held
        .folders
        .project(id)
        .and_then(|p| p.roots.as_deref())
        .unwrap_or_default();
    rules::StartingFolder::find(roots, working_root(s, held, id))
        .rows(roots)
        .filter(|f| f.can_remove())
        .map(|f| remove_key(f.path))
        .chain(std::iter::once(PICK.into()))
        .collect()
}

/// What is known of the project's folders on this computer: why there are
/// none to show, or the project's name with its folders.
fn local<'a>(
    s: &App,
    opened: &'a Opened,
) -> Result<(&'a str, &'a str, &'a [String]), &'static str> {
    let held = &opened.folders;
    let id = project_id(s, opened).ok_or(if opened.original.project_id.is_none() {
        rules::NO_PROJECT
    } else {
        rules::FAILED
    })?;
    let project = held.project(id).ok_or(match held.listing {
        Reading::Queued | Reading::InFlight => rules::READING,
        _ => rules::FAILED,
    })?;
    let roots = project.roots.as_deref().ok_or(rules::FAILED)?;
    Ok((id, project.name.as_str(), roots))
}

/// How many folders the project has where the Alfonso works; none while that
/// isn't known.
pub(super) fn count(s: &App, opened: &Opened) -> Option<usize> {
    if there::shown(s, opened) {
        there::count(s, opened)
    } else {
        local(s, opened).ok().map(|(_, _, roots)| roots.len())
    }
}

/// Add a folder…, beside the page's title.
pub(super) fn head_action(s: &InWindow, opened: &Opened, tab: i32) -> Option<El> {
    if super::elsewhere::folders(s, opened).is_some() {
        return None;
    }
    if there::shown(s, opened) {
        return there::add_control(s, opened, tab);
    }
    let (id, ..) = local(s, opened).ok()?;
    opened
        .folders
        .picked()
        .is_none()
        .then(|| pick_control(s, opened.folders.can_pick(id), tab))
}

fn pick_control(s: &App, enabled: bool, tab: i32) -> El {
    draw::button(s, PICK, rules::PICK, Weight::Plain, enabled, choose)
        .control
        .tab_index(tab)
}

/// The cards of the Folders page: every folder on a row of its own with its
/// whole path, then a folder picked and waiting to be added, and what the
/// last change came to.
pub(super) fn cards(s: &InWindow, opened: &Opened, tab: i32) -> Vec<El> {
    if let Some((words, control)) = super::elsewhere::folders(s, opened) {
        return vec![said(
            s,
            &words,
            super::elsewhere::in_place(s, "details-folders-there", control),
        )];
    }
    if there::shown(s, opened) {
        return there::cards(s, opened, tab);
    }
    let (id, name, roots) = match local(s, opened) {
        Ok(known) => known,
        Err(notice) => return vec![said(s, notice, None)],
    };
    let held = &opened.folders;
    let can_pick = held.can_pick(id);
    let starting = rules::StartingFolder::find(roots, working_root(s, opened, id));
    let list = if roots.is_empty() {
        said(s, rules::EMPTY, None)
    } else if roots.len() > 8 {
        card(s)
            .key("details-folders-row")
            .child(folder_list(roots, starting, name, can_pick, tab))
    } else {
        listed(
            s,
            starting.rows(roots).map(|folder| {
                let remove = local_remove(&folder, can_pick);
                folder_card(s, folder, name, remove, tab)
            }),
        )
        .key("details-folders-row")
    };
    let picked = held
        .picked()
        .map(|path| card(s).child(preview(s, path, name, held.available(id), tab)));
    let notice = held
        .notice_with_prompt(s.data.operator_prompt())
        .map(|notice| {
            if held.cannot_ask() {
                let first = held.cannot_ask_first().unwrap_or_default();
                let line = crate::ui::setup_offer::cannot_ask(s, &first, &notice);
                crate::ui::setup_offer::element(
                    s,
                    "details-folders-setup-operator-prompt",
                    &line,
                    |words| local_notice(s, held, words),
                )
            } else {
                local_notice(s, held, &notice)
            }
        });
    [list].into_iter().chain(picked).chain(notice).collect()
}

fn local_notice(s: &InWindow, held: &rules::Folders, notice: &str) -> El {
    let p = &s.palette;
    let ink = if held.refused() { p.danger } else { p.ink_3 };
    crate::ui::refusal_text(notice, !s.windows.get(s.id()).gate.looks_only(), |words| {
        draw::wrap(words, 12., ink)
    })
    .key("details-folder-notice")
}

/// The page's one card while there are no folders to list: why, in words.
fn said(s: &App, words: &str, action: Option<El>) -> El {
    said_dimmed(s, words, action, false)
}

fn said_dimmed(s: &App, words: &str, action: Option<El>, dim: bool) -> El {
    card(s)
        .key("details-folders-row")
        .child(fact_of(s, words, action, dim))
}

fn fact_of(s: &App, words: &str, action: Option<El>, dim: bool) -> El {
    row()
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(DETAILS_ROW_PAD)
        .gap(DETAILS_ROW_GAP)
        .center_y()
        .child(glyph(s, &icons::FOLDER))
        .child(
            draw::wrap(words, 12., s.palette.ink_2)
                .grow(1.)
                .shrink()
                .opacity(if dim { 0.55 } else { 1. }),
        )
        .children(action)
}

/// A folder's row on the page, with room for its whole path.
fn folder_card(
    s: &App,
    folder: rules::Folder<'_>,
    project: &str,
    remove: Option<RemoveButton>,
    tab: i32,
) -> El {
    let shown = alfonso_core::visible_text::folder(folder.path);
    let spoken = alfonso_core::visible_text::spoken(&shown);
    // The folder it starts in can't be removed: the words stand in the
    // button's place.
    let starts = folder.starts().then(|| {
        rune::text(alfonso_core::panes::details_dialog::window::STARTS)
            .font(BODY)
            .color(s.palette.ink_3)
            .nowrap()
            .shrink_by(0.)
    });
    row()
        .key(format!("details-folder-{}", folder.path))
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(DETAILS_ROW_PAD)
        .gap(DETAILS_ROW_GAP)
        .center_y()
        .child(glyph(s, &icons::FOLDER))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(1.)
                .child(
                    title(s, shown.to_string())
                        .wrap()
                        .wrap_anywhere()
                        .max_lines(3)
                        .label(spoken),
                )
                .child(under(s, folder.detail(project))),
        )
        .children(starts)
        .children(remove.map(|remove| remove_control(s, folder.path, remove, tab)))
}

fn folder_list(
    roots: &[String],
    starting: rules::StartingFolder,
    name: &str,
    enabled: bool,
    tab: i32,
) -> El {
    let roots: Rc<[String]> = Rc::from(roots);
    let keys = Rc::clone(&roots);
    let name = name.to_owned();
    col()
        .key("details-folders-list")
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            roots.len(),
            LONG_ROW,
            move |_: &App, i| keys[i].clone().into(),
            move |s: &App, i| {
                let folder = starting.row(&roots, i);
                let remove = local_remove(&folder, enabled);
                col()
                    .w_full()
                    .h(LONG_ROW)
                    .center_y()
                    .child(long_folder(s, folder, &name, remove, tab))
            },
        )
}

/// The height of each row of a long list, which is the same for all.
const LONG_ROW: f32 = 52.;

/// One row of a long list. All are of one height, so a long path is cut here
/// and said in full by its help.
fn long_folder(
    s: &App,
    folder: rules::Folder<'_>,
    project: &str,
    remove: Option<RemoveButton>,
    tab: i32,
) -> El {
    let whole = alfonso_core::visible_text::folder(folder.path).to_string();
    folder_row(s, folder, project, remove, tab)
        .px(S16)
        .help(whole)
}

/// The Remove of a folder on this computer: on every folder but the one
/// the Alfonso starts in.
fn local_remove(folder: &rules::Folder<'_>, enabled: bool) -> Option<RemoveButton> {
    let path = folder.path.to_owned();
    folder.can_remove().then(|| {
        let press: Press = Box::new(move |s, tx| change(s, Some(&path), tx));
        (enabled, crate::ui::action::Waiting::Ready, press)
    })
}

fn folder_row(
    s: &App,
    folder: rules::Folder<'_>,
    project: &str,
    remove: Option<RemoveButton>,
    tab: i32,
) -> El {
    let p = &s.palette;
    let mut path_line = row()
        .gap(S4)
        .min_w(0.)
        .shrink()
        .center_y()
        .child(folder_line(folder.path, 13., p.ink));
    if folder.starts() {
        path_line = path_line.child(crate::ui::label(
            format!("· {}", rules::STARTS),
            12.,
            crate::ui::REGULAR,
            p.ink_3,
        ));
    }
    let detail = folder.detail(project);
    let remove = remove.map(|remove| remove_control(s, folder.path, remove, tab));
    row()
        .key(format!("details-folder-{}", folder.path))
        .min_w(0.)
        .w_full()
        .gap(S10)
        .center_y()
        .child(icon(&icons::FOLDER, 15., p.ink_3).a11y_hidden())
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .child(path_line)
                .child(draw::line(detail, 12., p.ink_3)),
        )
        .children(remove)
}

fn remove_control(s: &App, path: &str, (enabled, wait, press): RemoveButton, tab: i32) -> El {
    draw::feedback_action(
        s,
        REMOVE,
        (rules::REMOVE, "Removing…"),
        Weight::Plain,
        enabled,
        wait,
        press,
    )
    .control
    .key(remove_key(path))
    .label(if wait.words(rules::REMOVE, "Removing…") == rules::REMOVE {
        rules::remove_label(&alfonso_core::visible_text::spoken(
            &alfonso_core::visible_text::folder(path),
        ))
    } else {
        "Removing…".into()
    })
    .tab_index(tab)
}

fn folder_line(path: &str, size: f32, ink: rune::Color) -> El {
    let shown = alfonso_core::visible_text::folder(path);
    draw::line(&shown, size, ink).label(alfonso_core::visible_text::spoken(&shown))
}

fn preview(s: &App, path: &str, project: &str, enabled: bool, tab: i32) -> El {
    let p = &s.palette;
    col()
        .key("details-folder-preview")
        .min_w(0.)
        .w_full()
        .gap(S8)
        .px(S8)
        .py(S8)
        .radius(8.)
        .fill(p.sheet_2)
        .child(draw::line(rules::add_to(project), 12., p.ink_2))
        .child(
            row()
                .min_w(0.)
                .w_full()
                .gap(S8)
                .px(S8)
                .py(S6)
                .radius(6.)
                .fill(p.picked_wash)
                .center_y()
                .child(icon(&icons::FOLDER, 15., p.ink_3).a11y_hidden())
                .child(folder_line(rules::folder_name(path), 13., p.ink))
                .child(el().grow(1.))
                .child(folder_line(path, 12., p.ink_3)),
        )
        .child(
            row()
                .gap(S8)
                .child(
                    draw::button(s, ADD, rules::ADD, Weight::Primary, enabled, |s, tx| {
                        change(s, None, tx)
                    })
                    .control
                    .tab_index(tab),
                )
                .child(
                    draw::button(
                        s,
                        CANCEL,
                        super::rules::CANCEL,
                        Weight::Plain,
                        enabled,
                        |s, tx| {
                            cancel(s, tx);
                        },
                    )
                    .control
                    .tab_index(tab),
                ),
        )
}
