//! Drawing a new project's Start with, and the fields of a folder the
//! computer makes: the GitHub choice and its notices, the address, the
//! name, where the folder goes, and the foot with Add. Every size comes
//! from the scale and every colour from the palette; the words are core's.

use alfonso_core::panes::projects::folders::{
    self as rules, KIND_AFTER, NewSource, Note, StartWith, destination,
    root::{self as root_words, First, Root, Step},
    vault::{self, State as Vault},
};
use rune::{El, Key, Mods, TextEdit, col, row, text_input};

use super::super::computers::words;
use super::super::draw::{Tone, button};
use super::*;
use crate::state::InWindow;
use crate::ui::SEMIBOLD;
use crate::ui::scale::{
    BODY, CODE, CONTROL_LARGE, PROJECTS_LABEL_TRACK, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6, S8,
    S10, S12, TEXT, TITLE,
};

/// How wide a label stands, so every value starts in one column.
pub(in crate::panes::projects) const LABEL: f32 = PROJECTS_LABEL_TRACK - S12;

/// The Name field of a folder the computer makes.
pub(in crate::panes::projects) const NAME: &str = "projects-folder-name";
/// The Address field of a public repository.
pub(in crate::panes::projects) const ADDRESS: &str = "projects-folder-address";
/// What an empty Name field says.
pub(in crate::panes::projects) const NAME_PLACEHOLDER: &str = "Project name";
/// The widest a menu opened from the form's value column grows, in points: a
/// menu fills the column up to this.
pub(in crate::panes::projects) const MENU_WIDEST: f32 = 320.;

/// A row of the Project form: its label on the track, then its value.
pub(in crate::panes::projects) fn field(s: &App, label: &str, value: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(words(label, TEXT, s.palette.ink_3).w(LABEL))
        .child(row().grow(1.).min_w(0.).shrink().child(value))
}

/// Words under a value, on the value's track.
pub(in crate::panes::projects) fn hint(s: &App, said: impl Into<String>) -> El {
    words(said, TEXT, s.palette.ink_3)
        .pl(PROJECTS_LABEL_TRACK)
        .min_w(0.)
        .wrap_anywhere()
}

/// A value the person can't change here, in the box a choice or a field
/// draws, in the quiet ink when it only says what is missing.
fn boxed(s: &App, said: &str, quiet: bool) -> El {
    let p = &s.palette;
    row()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .min_h(CONTROL_LARGE)
        .px(S10)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .child(
            words(said, BODY, if quiet { p.ink_3 } else { p.ink })
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// A path, in the monospaced type paths take, on the paper a folder's
/// path stands on.
pub(in crate::panes::projects) fn path_box(s: &App, path: &str, quiet: bool) -> El {
    named_path(s, path, None, quiet)
}

/// A folder's path with the new folder's own name at its end in the heavier
/// weight; `name` is ignored when the path doesn't end with it.
pub(in crate::panes::projects) fn named_path(
    s: &App,
    path: &str,
    name: Option<&str>,
    quiet: bool,
) -> El {
    let p = &s.palette;
    let spans = name
        .filter(|name| !name.is_empty() && path.ends_with(name))
        .map(|name| vec![rune::Span::new(path.len() - name.len(), path.len()).weight(SEMIBOLD)])
        .unwrap_or_default();
    row()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .min_h(CONTROL_LARGE)
        .px(S10)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.paper)
        .child(
            // Paths are set in 12 point mono, the scale's CODE.
            words(path, CODE, if quiet { p.ink_3 } else { p.ink })
                .spans(spans)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// A notice: a bold first line and, where there is more to say, a line under
/// it, on its own fill with no outline; a warning in the warning fill and ink.
pub(in crate::panes::projects) fn notice(s: &App, note: &Note) -> El {
    let p = &s.palette;
    let (fill, title, body) = if note.warning {
        (p.ask_wash, p.ask_ink, p.ask_ink)
    } else {
        (p.neutral_wash, p.ink, p.ink)
    };
    let filled = col()
        .key("projects-folder-notice")
        .w_full()
        .min_w(0.)
        .gap(S2)
        .px(S12)
        .py(S12)
        .radius(RADIUS_CARD)
        .fill(fill)
        .child(words(&note.title, TITLE, title).min_w(0.).wrap_anywhere())
        .children(
            note.body
                .as_deref()
                // The service's advice quotes a command.
                .map(|said| {
                    crate::ui::refusal_text(said, true, |said| words(said, NOTICE_TEXT, body))
                        .min_w(0.)
                        .wrap_anywhere()
                }),
        );
    // A notice stands a little further from the rows around it than they stand from
    // each other.
    col().w_full().min_w(0.).py(S4).child(filled)
}

/// A notice's lines under its first: the form's body text, spaced at 20 points
/// for its 13 point text.
const NOTICE_TEXT: rune::TextStyle = BODY.lh(NOTICE_LINE);
/// The height of a notice's line under its first, in points.
const NOTICE_LINE: f32 = 20.;

/// The mark each Start with choice carries, in its field and its menu.
pub(in crate::panes::projects) fn start_icon(start: StartWith) -> &'static rune::Icon {
    match start {
        StartWith::ExistingFolder => &crate::icons::FOLDER,
        StartWith::NewEmptyFolder => crate::icons::module_icon(Some("folder-plus")),
        StartWith::GithubRepository => crate::icons::module_icon(Some("git-branch")),
        StartWith::PublicAddress => &crate::icons::GLOBE,
        StartWith::NoFolder => &crate::icons::MINUS,
    }
}

/// A choice that opens a menu, keyed by `action`, as wide as what it shows,
/// with `lead` before its words. While it takes no press it looks the same
/// and does nothing.
fn choice(
    s: &InWindow,
    pane: u64,
    action: Action,
    shown: &str,
    label: &str,
    on: bool,
    lead: Option<&'static rune::Icon>,
) -> El {
    let key = action.id();
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let button = crate::ui::picker::button(
        s,
        key,
        shown,
        lead.map(crate::ui::picker::Lead::Mark),
        format!("{label}: {shown}"),
        open,
        move |s: &mut App, tx| {
            if on {
                actions::activate(s, action.clone(), pane, tx);
            }
        },
    )
    .min_h(CONTROL_LARGE);
    if on {
        button
    } else {
        button
            .disabled(true)
            .focusable(false)
            .cursor(rune::Cursor::Default)
    }
}

/// The Start with row of a new project in a workspace that is already
/// there.
pub(in crate::panes::projects) fn start_field(s: &InWindow, pane: u64, form: &Form) -> El {
    let start = form.new.draft.start();
    let field = field(
        s,
        rules::START_WITH,
        choice(
            s,
            pane,
            Action::StartMenu,
            start.label(),
            rules::START_WITH,
            super::editable(s, form),
            Some(start_icon(start)),
        ),
    );
    // The width a menu opened from this column takes, read where the column is laid
    // out, so it can be as wide as the column.
    let number = form.number;
    field.on_layout_tx(move |s: &mut App, [_, _, width, _], tx| {
        let column = (width - PROJECTS_LABEL_TRACK).max(0.);
        let held = s
            .panes
            .projects
            .form
            .as_ref()
            .filter(|form| form.number == number)
            .map(|form| form.new.column);
        if let Some(held) = held.filter(|held| (held - column).abs() > 0.5) {
            s.panes
                .projects
                .form
                .as_mut()
                .expect("checked the form")
                .new
                .column = column;
            // A menu opened before the column was first laid out, as a
            // picture opens one, takes the column's width now.
            if held <= 0. {
                super::refit_menu(s, pane, tx);
            }
        }
    })
}

/// One of the form's text fields for a folder the computer makes.
fn input(s: &App, pane: u64, edit: &TextEdit, key: &'static str, label: &str, on: bool) -> El {
    if !on {
        return boxed(s, &edit.text, false);
    }
    let p = &s.palette;
    let address = key == ADDRESS;
    let placeholder = if address { "" } else { NAME_PLACEHOLDER };
    text_input(edit, BODY)
        .key(key)
        .label(label)
        .single_line()
        .placeholder(placeholder, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .h(CONTROL_LARGE)
        .align_y(rune::Align::Center)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .px(S10)
        .fill(p.sheet)
        .radius(RADIUS_CONTROL)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                let form = s.panes.projects.form.as_mut()?;
                Some(if address {
                    &mut form.new.address
                } else {
                    &mut form.new.name
                })
            })
        })
        .on_input_change(move |s: &mut App, _| super::edited(s, address))
        .on_input_key(move |s: &mut App, ev, tx| match ev.key {
            Key::Escape if ev.mods == Mods::default() => actions::back(s, pane, tx),
            Key::Tab if !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo => {
                super::super::draw::focus_next(s, pane, ev.mods.shift, tx)
            }
            Key::Enter if ev.mods == Mods::default() => {
                if !tx.key_repeat() {
                    // Return in a field adds what the form shows now, as
                    // Add does.
                    let window = s.windows.id_of(tx.window_key());
                    if let Some(review) = s
                        .panes
                        .projects
                        .form_in(window, pane)
                        .map(|form| form.review)
                    {
                        actions::activate(s, Action::SubmitForm(review), pane, tx);
                    }
                }
                true
            }
            _ => false,
        })
}

/// What the GitHub choice shows now.
fn vault_state(s: &App, form: &Form) -> Vault {
    let caller = super::principal(s).unwrap_or_default();
    form.new.draft.github.state(
        &caller,
        &s.panes.projects.folders.owner.cooldowns,
        crate::gate::now(s),
    )
}

/// What the GitHub choice draws, by its state.
struct Github {
    state: Vault,
    /// The GitHub App row shows.
    accounts: bool,
    /// The Repository row shows: not while GitHub asks to wait, nor for an
    /// account that can't read files.
    repositories: bool,
    /// The Name row shows.
    rest: bool,
    /// The Folder row shows: once an account that can read files is
    /// chosen.
    folder: bool,
    /// A repository is chosen: the Kind row and the foot's line show.
    chosen: bool,
}

impl Github {
    fn of(s: &App, form: &Form) -> Self {
        let state = vault_state(s, form);
        let listed = !form.new.draft.github.accounts().is_empty();
        let accounts = match &state {
            Vault::AccountsFailed
            | Vault::NoAccounts
            | Vault::SignIn
            | Vault::Offline
            | Vault::NotTrusted => false,
            Vault::Wait { .. } => listed,
            _ => true,
        };
        let repositories = accounts && !matches!(state, Vault::Access { .. } | Vault::Wait { .. });
        let rest = repositories && !matches!(state, Vault::RepositoriesFailed);
        let folder = rest
            && matches!(
                state,
                Vault::ReadingRepositories | Vault::ChooseRepository | Vault::Chosen
            );
        let chosen = matches!(state, Vault::Chosen);
        Self {
            state,
            accounts,
            repositories,
            rest,
            folder,
            chosen,
        }
    }

    fn connection_offer<'a>(
        &self,
        s: &'a App,
    ) -> Option<alfonso_core::sign_ins::connect_github::Words<'a>> {
        self.state.connection_offer(&s.data.github_connection.state)
    }
}

/// Whether Add may be pressed on the form's folder the computer makes.
pub(in crate::panes::projects) fn ready(s: &App, form: &Form) -> bool {
    super::editable(s, form)
        && s.panes.projects.sending.is_none()
        && super::clone_pause(s, form).is_none()
        && form.new.draft.source().is_ok()
        && matches!(
            root_words::first(form.new.draft.start(), super::root(s, form)),
            First::Job | First::Refresh
        )
        && (super::write_route(s, &super::computer(form)).is_some() || pictured_here(s, form))
        && super::principal(s)
            .is_some_and(|principal| form.picked().is_none() || super::may_pair(&principal))
}

/// A sample picture of the form on this computer, drawn as if connected:
/// only in a sample window with no connection, and never for a paired
/// computer, whose route the picture's link gives for real.
fn pictured_here(s: &App, form: &Form) -> bool {
    form.new.pictured
        && form.picked().is_none()
        && s.run().uses_sample_data()
        && s.sample()
        && s.live.is_none()
}

/// The rows after Start with for a folder the computer makes, then its
/// notices and its foot.
pub(in crate::panes::projects) fn fields(s: &InWindow, pane: u64, form: &Form) -> El {
    let p = &s.palette;
    let start = form.new.draft.start();
    let on = super::editable(s, form);
    let asking = form
        .new
        .parent
        .as_ref()
        .is_some_and(|parent| !matches!(parent.step(), Step::Refreshing { .. } | Step::Back));
    let mut rows = col().w_full().min_w(0.).gap(S10);
    if asking {
        return rows
            .children(parent(s, pane, form))
            .child(field(
                s,
                "Name",
                input(s, pane, &form.new.name, NAME, "Name", false),
            ))
            .child(foot(
                s,
                pane,
                form,
                Some(root_words::CHOOSE_FIRST.to_owned()),
                add(s, pane, form, false),
            ));
    }
    let github = (start == StartWith::GithubRepository).then(|| Github::of(s, form));
    if let Some(github) = &github {
        let picker = &form.new.draft.github;
        if github.accounts {
            // An account that can't read files isn't a choice that holds: the field asks
            // for one.
            let shown = picker
                .account()
                .filter(|account| account.contents_read)
                .map_or(vault::CHOOSE_ACCOUNT, |account| {
                    account.account_login.as_str()
                });
            rows = rows.child(field(
                s,
                vault::ACCOUNT,
                choice(
                    s,
                    pane,
                    Action::AccountMenu,
                    shown,
                    vault::ACCOUNT,
                    on && github.state.accounts_enabled(),
                    None,
                ),
            ));
            if let Some(reading) = github
                .state
                .reading()
                .filter(|_| picker.account().is_none())
            {
                rows = rows.child(hint(s, reading));
            }
        }
        if github.repositories {
            let value = if picker
                .account()
                .is_none_or(|account| !account.contents_read)
            {
                boxed(s, vault::CHOOSE_ACCOUNT_FIRST, true)
            } else {
                choice(
                    s,
                    pane,
                    Action::RepositoryMenu,
                    picker.repository().unwrap_or(vault::CHOOSE_REPOSITORY),
                    vault::REPOSITORY,
                    on && github.state.repositories_enabled(),
                    None,
                )
            };
            rows = rows.child(field(s, vault::REPOSITORY, value));
            if let Some(reading) = github
                .state
                .reading()
                .filter(|_| picker.account().is_some())
            {
                rows = rows.child(hint(s, reading));
            }
            // The list held is this computer's, so it says nothing of where
            // a project on another one would go.
            if form.picked().is_none()
                && let Some(project) = picker
                    .repository()
                    .and_then(|chosen| super::super::project_with(s, chosen))
            {
                rows = rows.child(hint(
                    s,
                    alfonso_core::sign_ins::connect_github::already_in(project),
                ));
            }
        }
    }
    if start == StartWith::PublicAddress {
        rows = rows.child(field(
            s,
            "Address",
            input(s, pane, &form.new.address, ADDRESS, "Address", on),
        ));
    }
    let rest = github.as_ref().is_none_or(|github| github.rest);
    if rest {
        rows = rows.child(field(
            s,
            "Name",
            input(s, pane, &form.new.name, NAME, "Name", on),
        ));
    }
    if github.as_ref().is_none_or(|github| github.folder) {
        rows = rows.child(field(s, "Folder", folder(s, form)));
    }
    // Until a repository is chosen, nothing is said of the kind and nothing stands
    // beside the buttons.
    let chosen = github.as_ref().is_none_or(|github| github.chosen);
    // What holds Add back, where a reason is shown; else the kind the project gets
    // once it is added.
    let note = clone_note(s, form)
        .or_else(|| form.new.note.clone())
        .or_else(|| form.new.draft.note());
    if let Some(offer) = github
        .as_ref()
        .and_then(|github| github.connection_offer(s))
    {
        let notice = col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .px(S12)
            .py(S12)
            .radius(RADIUS_CARD)
            .fill(p.neutral_wash)
            .children(
                offer
                    .title
                    .map(|title| words(title, TITLE, p.ink).min_w(0.).wrap_anywhere()),
            )
            .children(
                offer
                    .line
                    .map(|line| words(line, NOTICE_TEXT, p.ink).min_w(0.).wrap_anywhere()),
            )
            .child(
                row()
                    .min_w(0.)
                    .gap(S8)
                    .flex_wrap()
                    .children(offer.buttons.iter().map(|&action| {
                        button(
                            s,
                            pane,
                            action.label(),
                            Action::GithubConnection(action),
                            Tone::Plain,
                            on,
                        )
                    })),
            )
            .children(
                offer
                    .quiet
                    .map(|line| words(line, NOTICE_TEXT, p.ink_3).min_w(0.).wrap_anywhere()),
            );
        return rows
            .child(notice)
            .children(note.as_ref().map(|note| self::notice(s, note)))
            .children(
                super::super::forms::list_failed(s, form)
                    .then(|| super::super::forms::list_failed_row(s, pane)),
            )
            .child(foot(s, pane, form, None, None));
    }
    let vault_note = github.as_ref().and_then(|github| github.state.note());
    if rest && chosen && note.is_none() && vault_note.is_none() {
        rows = rows.child(field(
            s,
            "Kind",
            words(KIND_AFTER, TEXT, p.ink_3).min_w(0.).wrap_anywhere(),
        ));
    }
    rows = rows
        .children(vault_note.as_ref().map(|note| notice(s, note)))
        .children(note.as_ref().map(|note| notice(s, note)))
        .children(super::failure_project(s, form).map(|_| {
            row().child(button(
                s,
                pane,
                "Open project",
                Action::FolderFailureProject(form.review),
                Tone::Plain,
                on,
            ))
        }));
    // Where the folder goes isn't known until the list is read again.
    if super::super::forms::list_failed(s, form) {
        rows = rows.child(super::super::forms::list_failed_row(s, pane));
    }
    let check = github.as_ref().and_then(|github| {
        github
            .state
            .check_again()
            .or(form.new.check_clone_access.then_some(true))
    });
    let primary = match check {
        Some(enabled) => button(
            s,
            pane,
            vault::CHECK_AGAIN,
            Action::VaultCheckAgain(form.review),
            Tone::Plain,
            enabled && on,
        ),
        None => add(s, pane, form, ready(s, form)),
    };
    let said = (check.is_none() && chosen).then(|| foot_words(s, form).0);
    rows.child(foot(s, pane, form, said, primary))
}

fn clone_note(s: &App, form: &Form) -> Option<rules::Note> {
    let retry_after = match super::clone_pause(s, form) {
        Some(pause) => Some(pause.delay),
        None if form.new.clone_failure == Some(super::installation(form)?) => None,
        None => return None,
    };
    Some(rules::draft::rate_limited(retry_after))
}

/// The foot's line and the Add button's words for the form's choice.
fn foot_words(s: &App, form: &Form) -> (String, &'static str) {
    let source = match form.new.draft.start() {
        StartWith::NewEmptyFolder => NewSource::Empty,
        // Only whether it clones decides the words.
        _ => NewSource::Github {
            installation_id: 0,
            repository: String::new(),
        },
    };
    rules::draft::foot(
        &source,
        &super::computer_label(s, form),
        form.picked().is_some(),
    )
}

/// The Add button for a folder the computer makes.
fn add(s: &InWindow, pane: u64, form: &Form, enabled: bool) -> El {
    button(
        s,
        pane,
        foot_words(s, form).1,
        Action::SubmitForm(form.review),
        Tone::Strong,
        enabled,
    )
}

/// The form's foot: what it does, Cancel and the last button, under a
/// parent keyed by the change the form shows, so a press held while it
/// moves lands on nothing.
fn foot(
    s: &InWindow,
    pane: u64,
    form: &Form,
    said: Option<String>,
    primary: impl Into<Option<El>>,
) -> El {
    let p = &s.palette;
    let said = match said {
        Some(said) => words(said, TEXT, p.ink_3)
            .min_w(0.)
            .grow(1.)
            .shrink()
            .wrap_anywhere(),
        None => row().min_w(0.).grow(1.),
    };
    row()
        .key(format!("projects-review-{}-{}", form.number, form.review))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        // Space over the buttons, on top of the rows' own gap.
        .pt(S10)
        .child(said)
        .child(button(
            s,
            pane,
            "Cancel",
            Action::CancelForm,
            Tone::Plain,
            s.panes.projects.sending.is_none(),
        ))
        .children(primary.into())
}

/// Where the new folder goes: the workspace's folder exactly as the
/// computer spells it, then the name. A dash while the workspace's folder
/// isn't known.
fn folder(s: &App, form: &Form) -> El {
    match super::root(s, form) {
        Root::Present(root) => {
            let name = form.new.draft.name().text();
            let to = destination(root, name);
            named_path(
                s,
                &format!("{}{}{}", to.root, to.separator, to.name),
                Some(name),
                false,
            )
        }
        Root::Missing | Root::Unknown => path_box(s, "\u{2014}", true),
    }
}

/// The workspace has no folder for the new one to go in: the notice that
/// asks for one, and the Workspace row with Choose….
fn parent(s: &InWindow, pane: u64, form: &Form) -> Vec<El> {
    let Some((workspace, name)) = super::workspace(form) else {
        return Vec::new();
    };
    let label = super::computer_label(s, form);
    let chosen = form
        .new
        .parent
        .as_ref()
        .and_then(|parent| match parent.step() {
            Step::Review { folder }
            | Step::FinalCheck { folder, .. }
            | Step::Writing { folder } => Some(folder.clone()),
            _ => None,
        });
    let choosing = form
        .new
        .parent
        .as_ref()
        .is_some_and(|parent| matches!(parent.step(), Step::Choosing | Step::Review { .. }));
    let value = row()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(match &chosen {
            Some(folder) => path_box(s, folder, false),
            None => path_box(s, root_words::NO_FOLDER_SELECTED, true),
        })
        .child(button(
            s,
            pane,
            "Choose\u{2026}",
            Action::ChooseWorkspaceRoot,
            Tone::Plain,
            choosing && s.panes.projects.sending.is_none(),
        ));
    let mut said = vec![
        notice(s, &root_words::ask(name, &label)),
        field(s, root_words::WORKSPACE, value),
    ];
    if let Some(picked) = form.picked() {
        said.extend(super::super::paired_folders::form_review(
            s,
            pane,
            &picked.machine,
            workspace,
        ));
    }
    let target = Target::WorkspaceFolder(workspace.to_owned());
    said.extend(super::super::draw::feedback(s, pane, &target));
    said
}

/// The form's controls for a folder the computer makes, after Start
/// with, in the order Tab reaches them.
pub(super) fn controls(
    s: &App,
    form: &Form,
    editable: bool,
    keys: &mut Vec<(String, Option<Action>)>,
) {
    let entry = |action: Action| (action.id(), Some(action));
    let open = s.panes.projects.sending.is_none();
    let asking = form
        .new
        .parent
        .as_ref()
        .is_some_and(|parent| matches!(parent.step(), Step::Choosing | Step::Review { .. }));
    if asking {
        if open {
            keys.push(entry(Action::ChooseWorkspaceRoot));
        }
        if let (Some(picked), Some((workspace, _))) = (form.picked(), super::workspace(form)) {
            keys.extend(super::super::paired_folders::form_review_controls(
                s,
                form.window,
                form.pane,
                &picked.machine,
                workspace,
            ));
        }
        if open {
            keys.push(entry(Action::CancelForm));
        }
        return;
    }
    let start = form.new.draft.start();
    let github = (start == StartWith::GithubRepository).then(|| Github::of(s, form));
    if editable {
        if let Some(github) = &github {
            if github.accounts && github.state.accounts_enabled() {
                keys.push(entry(Action::AccountMenu));
            }
            let usable = form
                .new
                .draft
                .github
                .account()
                .is_some_and(|account| account.contents_read);
            if github.repositories && usable && github.state.repositories_enabled() {
                keys.push(entry(Action::RepositoryMenu));
            }
        }
        if start == StartWith::PublicAddress {
            keys.push((ADDRESS.into(), None));
        }
        if github.as_ref().is_none_or(|github| github.rest) {
            keys.push((NAME.into(), None));
        }
    }
    let offer = github
        .as_ref()
        .and_then(|github| github.connection_offer(s));
    if editable && let Some(offer) = &offer {
        keys.extend(
            offer
                .buttons
                .iter()
                .map(|&action| entry(Action::GithubConnection(action))),
        );
    }
    if editable && super::super::forms::list_failed(s, form) {
        keys.push(entry(Action::ReadFormAgain));
    }
    if editable && super::failure_project(s, form).is_some() {
        keys.push(entry(Action::FolderFailureProject(form.review)));
    }
    if open {
        keys.push(entry(Action::CancelForm));
    }
    if offer.is_some() {
        return;
    }
    match github.as_ref().and_then(|github| {
        github
            .state
            .check_again()
            .or(form.new.check_clone_access.then_some(true))
    }) {
        Some(enabled) => {
            if enabled && editable {
                keys.push(entry(Action::VaultCheckAgain(form.review)));
            }
        }
        None => {
            if ready(s, form) {
                keys.push(entry(Action::SubmitForm(form.review)));
            }
        }
    }
}
