//! The page beside the list down the left: a module's page, a setting's
//! own page, the page of a search's matches, or Appearance, under
//! Settings' bar and the page's title, with the foot that holds the
//! changes not approved yet.

use std::borrow::Cow;
use std::rc::Rc;

use alfonso_core::panes::settings::depth;
use alfonso_core::panes::settings::navigation::{self, Anchor, Crumb};
use alfonso_core::panes::settings::project_rows::{self, Item, Project};
use alfonso_core::panes::settings::{
    self as rules, Page, dependencies, editing, media_limits, rows, setup as features, words,
};
use alfonso_core::wire::mcp_adapter;
use alfonso_core::wire::settings::{DraftKey, Field, Level, Schema};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, row};

use super::{
    END, Edge, Fit, appearance, fields, folded, frame, go, key_for, line, note, note_with, notice,
    pick_key, project_name, query, review, scroll, select_level, views,
};
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{
    CONTROL_REGULAR, LABEL, PAGE as PAGE_TITLE, S2, S4, S6, S8, S10, S12, S16,
    SETTINGS_COLUMN_WIDTH, TEXT,
};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon};

pub(super) mod personal;

/// The setting that holds the local MCP servers.
const MCP_SERVERS: &str = "/servers";
/// The rounding of the white cards rows sit on.
pub(super) const CARD_RADIUS: f32 = 12.;
/// The room between one section and the next.
pub(super) const SECTION_GAP: f32 = 28.;
/// A 12-point breadcrumb at 1.45 line spacing.
const TRAIL_LINE: f32 = 17.4;

/// A page's title. Its lines stand as high as the scope button beside it,
/// so the title and the button share one line and the rows start right
/// below them.
pub(super) fn heading(title: &str, p: &crate::palette::Palette) -> El {
    super::toolbar::styled(title, PAGE_TITLE.lh(CONTROL_REGULAR), p.ink)
        .role("heading")
        .label(title)
        .min_w(0.)
        .wrap_anywhere()
}

/// The page column: Settings' bar, the shown page's title held over its
/// rows, the rows scrolling under it, and the foot that holds the changes
/// not approved yet.
pub(super) fn column(s: &InWindow, pane: u64, fit: Fit) -> El {
    let own = views(s, s.id());
    let searching = query(s, s.id());
    if searching.is_none() {
        own.record_search(s, Vec::new());
    }
    let width = fit.width;
    let shown = shown_page(s);
    let waiting = super::opening_page(s, s.id())
        .and_then(|page| crate::panes::first_picture::settings_body(s, pane, page));
    let opening = waiting.is_some();
    let page = waiting.unwrap_or_else(|| match (&searching, &shown) {
        (Some(_), _) => super::search_page::page(s, pane),
        // Spending is the list's link to Budgets in Analytics, never a page
        // a window shows ([`super::go`]).
        (None, Page::Appearance | Page::Spending) => appearance::page(s, pane, width),
        (None, Page::Setup) => super::setup_page::page(s, pane, width),
        (None, Page::ComputerPermissions) => super::computer_permissions::page(s, pane),
        (None, Page::Updates) => super::updates_page::page(s, pane, width),
        (None, Page::Safety) => super::safety_page::page(s, pane),
        (None, Page::Approval) => super::approval_page::page(s, pane),
        (None, Page::Module(id)) => match super::routing_page::shown(s, s.id()) {
            Some(tab) => super::routing_page::page(s, pane, fit, tab),
            None => module_page(s, pane, id, width),
        },
        (None, Page::Values(id, path)) => super::pinned_block(
            s,
            super::hideable(id, path),
            &format!("settings-values-{pane}"),
            values_page(s, pane, id, path, width),
        ),
        (None, Page::Check(id)) => super::check::page(s, pane, id),
        (None, Page::Licenses) => super::licenses_page::page(s, pane),
        (None, Page::License { name, version }) => {
            super::licenses_page::project_page(s, pane, name, version)
        }
    });
    let key = key_for(s, s.id());
    own.record_draw(s, key.clone().filter(|_| searching.is_none()));
    let foot = if opening {
        None
    } else if searching.is_none() && shown == Page::Safety {
        super::safety_page::foot(s, pane)
    } else {
        // A project's page holds two drafts, of the project file and of the
        // person's own settings for it, and never both claim it: the foot
        // offers the one that does.
        key.as_ref().and_then(|key| {
            let claim = Driver::level_review(&s.data).page_claim(&s.data.settings, key);
            review::foot(s, pane, claim.as_ref().unwrap_or(key))
        })
    };
    let held = head(s, pane, fit, &shown, searching.is_some());
    col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .h_full()
        .child(super::toolbar::bar(s, pane, fit))
        .children(
            (!opening)
                .then(|| super::approval_page::invite(s, s.id()))
                .flatten()
                .map(|offer| centred(offer, fit).pt(if fit.folded { S12 } else { S16 })),
        )
        .children(held.map(|held| {
            centred(held, fit)
                .pt(if fit.folded { S12 } else { S16 })
                .pb(S12)
        }))
        .child(
            col()
                .key(scroll(pane, "page"))
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .child(
                    centred(page.w_full().min_w(0.), fit)
                        .key("settings-results")
                        .pt(S4)
                        .pb(END),
                ),
        )
        .children(foot.map(|foot| review::frame_foot(foot, fit.side, &s.palette)))
        .children(
            (!opening)
                .then(|| super::routing_page::bar(s, pane, fit))
                .flatten(),
        )
}

/// `content` in the page's column: as wide as the pane allows up to the
/// column's width, centred, with the column's room on either side.
fn centred(content: El, fit: Fit) -> El {
    row().w_full().min_w(0.).justify_center().child(
        col()
            .w_full()
            .min_w(0.)
            .max_w(SETTINGS_COLUMN_WIDTH)
            .px(fit.side)
            .child(content),
    )
}

/// The page window `s` shows for the page it holds
/// ([`navigation::shown_page`]): a setting's own page in a map keyed by
/// project ids shows its module's page instead, unless it is a personal
/// setting of the proven project the window shows, at the level pages go
/// to. Never another project's settings, the map's own editor or a
/// project id.
fn shown_page(s: &InWindow) -> Page {
    page_for(s, s.id())
}

/// The page window `window` shows for the page it holds, as
/// [`shown_page`] gives it.
pub(super) fn page_for(s: &App, window: WindowId) -> Page {
    let own = views(s, window);
    // A page the Remote Builds rule withholds now shows Appearance instead.
    if super::withheld(s, &own.page) {
        return Page::Appearance;
    }
    let schema = own.page.module().and_then(|id| schema(s, id));
    let project = own
        .page
        .module()
        .and_then(|module| proven_project(s, module, &own.level));
    let page = navigation::shown_page(
        schema,
        &own.page,
        project.map(|project| project.id),
        super::depth(s),
    );
    // Another page would let go of the match that the person is at.
    if query(s, window).is_some() {
        return page;
    }
    opened(s, window, page)
}

/// The page that opens when window `window` goes to `page`: a module whose
/// one setting has a page of its own opens on that setting's page
/// ([`navigation::opens_on`]). Third-Party Harnesses' page keeps its place,
/// because it lists the programs of this computer above its settings.
pub(super) fn opened(s: &App, window: WindowId, page: Page) -> Page {
    let Page::Module(id) = &page else {
        return page;
    };
    if id == alfonso_core::wire::harness_programs::MODULE_ID {
        return page;
    }
    let level = &views(s, window).level;
    match schema(s, id).and_then(|schema| navigation::opens_on(schema, level, super::depth(s))) {
        Some(path) => Page::Values(id.clone(), path.to_owned()),
        None => page,
    }
}

/// The project whose personal settings window `s`'s pages of `module` at
/// `level` may show and change ([`personal::shown`]): never one a stranded
/// draft holds, whose rows only show what is saved.
fn proven_project<'a>(s: &'a App, module: &str, level: &'a Level) -> Option<Project<'a>> {
    personal::shown(s, module, level)
        .filter(|shown| !shown.stranded)
        .map(|shown| shown.project)
}

/// What stays over a page's rows while they scroll: the links to a
/// setting's parents, the page's title and, on a module's pages, the scope
/// picker at its end. None while the page has no title to show, as when
/// its module or setting is gone or not read yet. `shown` is the page
/// drawn, as [`shown_page`] gives it.
fn head(s: &InWindow, pane: u64, fit: Fit, shown: &Page, searching: bool) -> Option<El> {
    let p = &s.palette;
    let own = views(s, s.id());
    let (trail, title, scope) = if searching {
        (Vec::new(), words::SEARCH_RESULTS.to_owned(), false)
    } else {
        match shown {
            Page::Appearance => (Vec::new(), rules::APPEARANCE_TITLE.to_owned(), false),
            Page::Setup => (Vec::new(), rules::SETUP_TITLE.to_owned(), false),
            Page::ComputerPermissions => (
                Vec::new(),
                rules::computer_permissions::TITLE.to_owned(),
                false,
            ),
            Page::Updates => (Vec::new(), rules::updates::TITLE.to_owned(), false),
            Page::Safety => (Vec::new(), rules::safety::TITLE.to_owned(), false),
            Page::Approval => (Vec::new(), rules::approval::TITLE.to_owned(), false),
            Page::Licenses => (Vec::new(), rules::about::TITLE.to_owned(), false),
            Page::License { name, .. } => (navigation::licenses_trail(), name.clone(), false),
            Page::Spending => (
                Vec::new(),
                alfonso_core::panes::spending::TITLE.to_owned(),
                false,
            ),
            // The page keeps its title with its tabs once its module has gone.
            Page::Module(id)
                if display_module(s, id).is_none()
                    && super::routing_page::shown(s, s.id()).is_some() =>
            {
                (Vec::new(), super::routing_page::title(s), false)
            }
            Page::Module(id) => {
                let module = display_module(s, id)?;
                let settings = schema(s, id).is_some_and(|schema| !schema.fields.is_empty());
                (Vec::new(), module.title, module.gated && settings)
            }
            Page::Values(id, path) => {
                let module = display_module(s, id)?;
                let schema = schema(s, id)?;
                let field = editing::known_field(schema, path)?;
                let title = module.title;
                // On a project's page, a personal setting's own page names
                // the project in place of the map that holds it.
                let trail = match proven_project(s, id, &own.level) {
                    Some(project) => {
                        navigation::named_trail(Some(schema), &title, shown, project.name)
                    }
                    None => navigation::trail(Some(schema), &title, shown),
                };
                let title = if navigation::only_page(schema) == Some(path.as_str()) {
                    title
                } else {
                    super::routing::page_title(s, id, path, field)
                };
                (trail, title, module.gated)
            }
            Page::Check(id) => {
                let title = display_module(s, id).map_or_else(
                    || s.data.module_names.name(id).to_owned(),
                    |module| module.title,
                );
                (
                    navigation::trail(None, &title, shown),
                    rules::preview::TITLE.to_owned(),
                    false,
                )
            }
        }
    };
    // Updates and Computer permissions have Check again at the end of the title.
    let updates = !searching && *shown == Page::Updates;
    let permissions = !searching && *shown == Page::ComputerPermissions;
    // Settings protection says beside its title whether it is on.
    let standing = (!searching && *shown == Page::Approval)
        .then(|| super::approval_page::standing(s))
        .flatten();
    let title = heading(&title, p).max_lines(2).shrink();
    let help = (!searching).then(|| help_link(s, pane, shown)).flatten();
    let title = match standing.or(help) {
        Some(standing) => row()
            .min_w(0.)
            .shrink()
            .gap(S8)
            .child(title)
            .child(standing),
        None => title,
    };
    let name = row()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .center_y()
        .justify_between()
        // A very long title keeps to two lines so the rows keep their room;
        // a screen reader still hears all of it.
        .child(title)
        .children(scope.then(|| super::scope_picker::button(s, pane, fit.folded)))
        .children(updates.then(|| super::updates_page::check_again(s, pane)))
        .children(permissions.then(|| super::computer_permissions::check_again(s, pane)));
    let caption = (!searching && *shown == Page::Licenses).then(|| super::about_page::version(s));
    let name = match caption {
        Some(caption) => col().w_full().min_w(0.).gap(S6).child(name).child(caption),
        None => name,
    };
    Some(
        col()
            .key(format!("settings-head-{pane}"))
            .w_full()
            .min_w(0.)
            .gap(if fit.folded { S8 } else { S12 })
            .children(trail_links(s, pane, trail))
            .child(name),
    )
}

fn help_link(s: &InWindow, pane: u64, page: &Page) -> Option<El> {
    let url = rules::documentation::link(page, schema(s, page.module()?))?;
    let key = format!("settings-help-{pane}-{url}");
    let face = row()
        .key(key)
        .role("link")
        .label("Open documentation in the browser")
        .help(url.clone())
        .cursor(rune::Cursor::Pointer)
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .h(CONTROL_REGULAR)
        .center_y()
        .px(S6)
        .gap(S4)
        .hover_fill(s.palette.sheet_2)
        .child(
            super::toolbar::styled("Help", LABEL, s.palette.ink_2)
                .nowrap()
                .a11y_hidden(),
        )
        .child(icon(&crate::icons::EXTERNAL_LINK, 13., s.palette.ink_3).a11y_hidden());
    Some(crate::ui::pressable(
        face,
        move |s: &mut App, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            let now = page_for(s, window);
            if query(s, window).is_none()
                && let Some(id) = now.module()
                && rules::documentation::link(&now, schema(s, id)).as_ref() == Some(&url)
            {
                crate::panes::document::web(s, url.clone(), tx);
            }
        },
    ))
}

/// What a page says under its title, scrolling with its rows: what the
/// setting is for, and why it can't be changed on this computer.
fn about(about: Option<String>, needs: &[String], p: &crate::palette::Palette) -> Option<El> {
    (about.is_some() || !needs.is_empty()).then(|| {
        col()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .children(about.map(|about| {
                crate::ui::refusal_text(&about, false, |plain| {
                    line(plain, 13., REGULAR, p.ink_2).min_w(0.).wrap_anywhere()
                })
            }))
            .children(
                needs
                    .iter()
                    .map(|why| line(why, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()),
            )
    })
}

/// The way back over a setting's own page: an arrow, then a link to each of its
/// parents from the module down, each a step in the window's history. None on
/// a page with no parents.
fn trail_links(s: &App, pane: u64, trail: Vec<Crumb>) -> Option<El> {
    let p = &s.palette;
    if trail.is_empty() {
        return None;
    }
    let mut links = Vec::new();
    let only = trail.len() == 1;
    let arrow = || icon(&crate::icons::CHEVRON_LEFT, 14., p.ink_2).a11y_hidden();
    if let Some(up) = trail.last().filter(|_| !only).cloned() {
        // One page up. The last link does the same by keyboard.
        links.push(crate::ui::pressable(
            row()
                .key(format!("settings-crumb-{pane}-up"))
                .cursor(rune::Cursor::Pointer)
                .child(arrow())
                .a11y_hidden(),
            move |s: &mut App, tx: &mut Tx| super::places::follow(s, pane, &up, tx),
        ));
    }
    for (i, crumb) in trail.into_iter().enumerate() {
        if i > 0 {
            links.push(icon(&crate::icons::CHEVRON_RIGHT, 12., p.ink_4).a11y_hidden());
        }
        let face = row()
            .role("link")
            .label(words::back_to(&crumb.title))
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .min_w(0.)
            .shrink()
            .gap(S4)
            .center_y()
            .children(only.then(&arrow))
            .child(
                super::toolbar::styled(&crumb.title, TEXT.lh(TRAIL_LINE), p.ink_2)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            );
        links.push(fields::activate(
            face,
            crumb_key(pane, i),
            move |s: &mut App, tx| super::places::follow(s, pane, &crumb, tx),
        ));
    }
    Some(row().min_w(0.).shrink().gap(S8).center_y().children(links))
}

/// The key of the link to a page's `i`th parent, counted from the module.
pub(super) fn crumb_key(pane: u64, i: usize) -> String {
    format!("settings-crumb-{pane}-{i}")
}

fn schema<'a>(s: &'a App, id: &str) -> Option<&'a Schema> {
    s.data.settings.schemas.get(id)?.as_ref().ok()
}

fn display_module(s: &App, id: &str) -> Option<rules::ModuleEntry> {
    rules::displayed_module(&s.data.settings, &s.data.module_names, id)
}

pub(super) fn module_answered(s: &App, window: WindowId, id: &str) -> bool {
    let state = &s.data.settings;
    if matches!(state.modules, Some(Err(_))) {
        return true;
    }
    let Some(row) = rules::module_row(state, id) else {
        return state.modules.is_some();
    };
    if !row.gated {
        return true;
    }
    match state.schemas.get(id) {
        Some(Ok(schema)) if !schema.fields.is_empty() => {
            let key = DraftKey::new(id, views(s, window).level.clone());
            let reads = Driver::level_reads(&s.data);
            reads.shown(state, &key).is_some() || reads.status(&key).retry_reason().is_some()
        }
        Some(_) => true,
        None => false,
    }
}

/// A module's schema as its page lays out rows, without what the Remote
/// Builds rule hides now. Edits, plans and comparisons keep the schema as
/// read.
fn drawn_schema<'a>(s: &'a App, id: &str) -> Option<Cow<'a, Schema>> {
    super::visibility(s).schema(schema(s, id)?)
}

/// The notes a module's page and its settings' pages show over their
/// rows: a waiting file change, the module's state, refused project files,
/// a level that can't be read, and a file that can't be read. A level whose
/// latest read failed offers to read it again. The review of the draft is
/// a dialog of its own (`crate::dialog::settings_review`).
fn notes(s: &InWindow, pane: u64, key: &DraftKey) -> Vec<El> {
    let p = &s.palette;
    let state = &s.data.settings;
    let id = &key.module_id;
    let refused = rules::project_refusals(state, id, &|project| project_name(s, project));
    let reads = Driver::level_reads(&s.data);
    let shown = reads.shown(state, key);
    let status = reads.displayed_status(key);
    let module = rules::module_row(state, id);
    let mut notes = Vec::new();
    // The form still draws the values it read. Say they are not current
    // even if a fresh read hasn't failed with a reason of its own yet.
    if module.is_none() && shown.is_some() && status.retry_reason().is_none() {
        notes.push(note(reading(s), p));
    }
    notes.extend(super::routing_page::controls_off(s, key, p));
    notes.extend(super::file_change::banner(s, id));
    notes.extend(super::file_change::project_banner(s, key));
    notes.extend(
        module
            .and_then(|row| row.status_reason.as_deref())
            .map(|why| note(why, p)),
    );
    notes.extend(refused.summary.as_deref().map(|why| note(why, p)));
    // A refused user file can prevent both level reads from returning any
    // values. The separate list of modules can still identify the setting.
    let file = module.and_then(|row| rules::file_warning(row, shown));
    if let Some(why) = &file {
        notes.push(note_with(why, p, !s.window().gate.looks_only()));
    }
    if let Some(why) = status.retry_reason() {
        // After a conflict the draft's footer already offers the same read.
        let in_foot = state.drafts.get(key).is_some_and(|draft| {
            !draft.held().is_empty()
                && draft.issues().is_empty()
                && Driver::level_review(&s.data).available_visible(
                    state,
                    reads,
                    key,
                    Driver::owner(s, s.id()),
                    super::visibility(s),
                ) == Err(rules::review::Waiting::RereadFailed)
        });
        if !(in_foot && status == rules::levels::Status::GenerationMismatch
            || file.is_some() && status == rules::levels::Status::Failed)
        {
            notes.push(note(why, p));
        }
        if !in_foot {
            notes.push(read_again(s, pane, key));
        }
    }
    // Typing that withdrew an open review says so on the foot, where the
    // person reviews again; other notices say theirs here.
    notes.extend(
        Driver::level_review(&s.data)
            .notice(key)
            .filter(|why| *why != words::REVIEW_DRAFT_CHANGED)
            .map(|why| note(why, p)),
    );
    notes
}

/// What stands in place of a module's settings before they were read. Nothing
/// answers without a link, so nothing is being read then.
fn reading(s: &App) -> &'static str {
    if s.data.health.link_dropped() {
        alfonso_core::wire::reconnect::THERE_IS_NO_LINK
    } else {
        rules::MODULE_READING
    }
}

pub(super) fn module_page(s: &InWindow, pane: u64, id: &str, width: f32) -> El {
    let p = &s.palette;
    let state = &s.data.settings;
    let Some(module) = display_module(s, id) else {
        // Until Subconscious lists its modules, a module page is still
        // loading, as one whose schema hasn't been read is; it isn't gone.
        let words = match &state.modules {
            Some(Ok(_)) => rules::MODULE_GONE,
            Some(Err(why)) => why,
            None => rules::MODULE_READING,
        };
        return col().child(notice(s, pane, words));
    };
    let page = col()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .children(super::programs::part(s, pane, id, width));
    if !module.gated {
        // A saved name keeps the module in navigation, but doesn't say
        // whether its settings are still managed outside the app.
        if rules::module_row(state, id).is_none() {
            let words = match &state.modules {
                Some(Ok(_)) => rules::MODULE_GONE,
                Some(Err(why)) => why,
                None => reading(s),
            };
            return page.child(note(words, p));
        }
        return page.child(note(rules::MODULE_NOT_MANAGED, p)).children(
            (id == rules::MAGIC_CONTEXT).then(|| {
                row().child(
                    fields::button(rules::DASHBOARD_LABEL, false, p)
                        .key("settings-dashboard")
                        .role("button")
                        .label(rules::DASHBOARD_LABEL),
                )
            }),
        );
    }
    let key = DraftKey::new(id, views(s, s.id()).level.clone());
    let reads = Driver::level_reads(&s.data);
    let shown = reads.shown(state, &key);
    let status = reads.displayed_status(&key);
    let refused = rules::project_refusals(state, id, &|project| project_name(s, project));
    let mut page = page.children(notes(s, pane, &key));
    page = match state.schemas.get(id) {
        None => page.child(notice(s, pane, reading(s))),
        // Where the settings themselves couldn't be read either, the notes
        // above offer to read both again.
        Some(Err(why)) => {
            let again = status.retry_reason().is_none();
            page.child(undescribed(s, pane, &key, why, again))
        }
        Some(Ok(schema)) if schema.fields.is_empty() => {
            page.child(note(rules::MODULE_NO_SETTINGS, p))
        }
        Some(Ok(schema)) => {
            if shown.is_some() {
                page.child(form(s, pane, &key, schema, width))
            } else if status.retry_reason().is_some() {
                page
            } else {
                page.child(notice(s, pane, reading(s)))
            }
        }
    };
    if !refused.details.is_empty() {
        page = page
            .child(
                line(rules::REFUSED_HEADING, 15., SEMIBOLD, p.ink)
                    .pt(S12)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .children(refused.details.iter().map(|why| {
                // Selectable, so the person can copy the file's path to
                // find the file and fix it.
                note_with(why, p, !s.window().gate.looks_only())
            }));
    }
    page
}

/// One line of a page's list of rows: a section's heading, its feature's
/// switch, one setting's row on its section's card, or the line that says
/// how many settings the other levels add.
pub(super) enum FormLine {
    Heading {
        key: String,
        title: String,
        help: Option<String>,
        /// The line over the person's own settings for the project the
        /// page shows, when they are the section's first rows: drawn after
        /// the section's help, as its help is ([`FormLine::Note`]).
        note: Option<String>,
        /// What the section's group needs that this computer lacks, one
        /// line each, said once for all its rows.
        needs: Vec<String>,
        first: bool,
    },
    Feature {
        section: String,
    },
    /// The space over a card whose rows stand for their whole sections and so
    /// have no heading above them, by the key of the first of those sections.
    Gap(String),
    Row {
        key: DraftKey,
        field: Box<Field>,
        pick: usize,
        edge: Edge,
    },
    More(String),
    /// The line over a run of the person's own settings for the project a
    /// page shows, saying where they are saved, drawn as a section's help
    /// is. `key` is its section's and its place among the section's notes.
    Note {
        key: String,
        text: String,
    },
    /// One line for every setting only Everywhere can change, which a
    /// workspace's or a project's page leaves out: it links to Everywhere.
    Everywhere,
    /// The Routing page's note on an older pay-per-token setting for all
    /// providers still stored, by its value as a row would write it.
    Fallback(String),
    /// One of the Simple Routing page's links.
    Link {
        link: super::routing::Link,
        edge: Edge,
    },
}

/// The key of the heading over the Simple Routing page's links.
const LINKS_KEY: &str = "routing:links";

impl FormLine {
    /// What the line shows, found again among the lines another depth
    /// gives the page.
    pub(super) fn identity(&self) -> depth::Line {
        match self {
            Self::Heading { key, .. } | Self::Gap(key) => depth::Line::Heading(key.clone()),
            Self::Feature { section } => depth::Line::Feature(section.clone()),
            Self::Row { field, .. } => depth::Line::Field(field.pointer.clone()),
            Self::More(_) => depth::Line::More,
            Self::Note { key, .. } => depth::Line::Link(format!("personal-note:{key}")),
            Self::Everywhere => depth::Line::Everywhere,
            Self::Fallback(_) => depth::Line::Link("fallback".into()),
            Self::Link { link, .. } => depth::Line::Link(link.name().into()),
        }
    }
}

/// The lines of the page drawn last, kept while nothing they depend on
/// changes so a redraw doesn't copy every setting again.
pub(super) struct Form {
    version: String,
    lines: Rc<Vec<FormLine>>,
}

fn cached(s: &App, version: String, build: impl FnOnce() -> Vec<FormLine>) -> Rc<Vec<FormLine>> {
    let mut cache = s.panes.settings.form.borrow_mut();
    if let Some(form) = cache.as_ref().filter(|form| form.version == version) {
        return form.lines.clone();
    }
    let lines = Rc::new(build());
    *cache = Some(Form {
        version,
        lines: lines.clone(),
    });
    lines
}

/// The lines of a module's page at the switch's level: each section that
/// has a setting to show, as a heading over its rows, and the line that
/// says how many settings the other levels add.
fn module_lines(s: &App, window: WindowId, key: &DraftKey, schema: &Schema) -> Rc<Vec<FormLine>> {
    let at = super::page_depth(s, window);
    // A setting a search led to shows whatever the switch shows.
    let reveal = views(s, window)
        .reveal
        .as_ref()
        .filter(|reveal| reveal.module == key.module_id)
        .map(|reveal| reveal.path.clone());
    let reveal = reveal.as_deref();
    let routing_page = super::routing::page(s, key);
    // Rows laid out without the settings only a project can change, made
    // before the sections that point at them.
    let trimmed = rows::trimmed_rows(schema, &key.level);
    let mut sections = rules::form_sections(&schema.fields);
    if routing_page {
        // The Routing page never offers the global pay-per-token fallback;
        // its note names one still stored. Its sections take Routing's
        // order, every setting kept.
        for section in &mut sections {
            section
                .fields
                .retain(|field| field.pointer != rules::routing::GLOBAL_FALLBACK);
        }
        rules::routing::arrange(&mut sections);
    }
    let fallback = super::routing::stored_fallback(s, key, schema);
    let links = routing_page && rules::routing::links(at);
    // The settings hidden now because their schema shows them only while
    // another setting has a value it doesn't have, with the person's
    // unapproved changes counted, so a setting shows as soon as its
    // condition is edited to hold; and what the daemon says the groups
    // need.
    let level = rows::LevelRows::new(&s.data.settings, Driver::level_reads(&s.data), key, &[]);
    let hidden = level
        .as_ref()
        .map(rows::LevelRows::hidden)
        .unwrap_or_default();
    let needs = level.as_ref().map(rows::LevelRows::needs);
    sections.retain(|section| {
        section
            .group
            .is_none_or(|group| !hidden.contains(&group.pointer))
    });
    for section in &mut sections {
        section
            .fields
            .retain(|field| !hidden.contains(&field.pointer));
    }
    // A setting only Everywhere can change has no row on a workspace's or a
    // project's page, where it could only say so: one line at the page's
    // end links to Everywhere for all of them. A setting only a project can
    // change has no row on any other page, and says nothing there: a
    // search finds it and offers to pick a project. A row that holds some
    // such settings among others is laid out without them, so its depth
    // and the count of settings other depths add read only what it shows.
    let mut everywhere_only = false;
    for section in &mut sections {
        let parent = depth::section_level(section);
        section.fields.retain(|field| {
            // A map keyed by project ids never has a row of its own, here
            // or under Everywhere; on a project's page its place holds the
            // person's own settings for that project.
            if editing::personal::marked(field) {
                return true;
            }
            let only = rows::only_everywhere(schema, &key.level, &field.pointer);
            everywhere_only |= only && depth::row_shows(field, parent, at, reveal);
            !only && !rows::outside_project(schema, &key.level, &field.pointer)
        });
        for field in &mut section.fields {
            if let Some(kept) = trimmed.iter().find(|kept| kept.pointer == field.pointer) {
                *field = kept;
            }
        }
    }
    // On a project's page: the project whose own rows it shows, and the
    // draft of those rows.
    let personal = personal::shown(s, &key.module_id, &key.level);
    let project = personal.as_ref().map(|shown| shown.project);
    let personal_key = personal.as_ref().map(|shown| shown.key.clone());
    let stranded = personal.as_ref().is_some_and(|shown| shown.stranded);
    let needed: Vec<Vec<String>> = sections
        .iter()
        .map(|section| {
            needs
                .filter(|_| section.group.is_some())
                .map(|needs| needs.lines(&section.key))
                .unwrap_or_default()
        })
        .collect();
    // What is wrong with a group as a whole stands under its heading.
    let faulty: Vec<bool> = {
        let draft = s.data.settings.drafts.get(key);
        let issues = draft.map(|draft| draft.issues());
        let at = |path: &str| {
            (issues.as_ref()).is_some_and(|all| all.values().any(|issue| issue.path == path))
        };
        sections.iter().map(|section| at(&section.key)).collect()
    };
    let folds: Vec<bool> = sections
        .iter()
        .map(|section| folded(s, window, &section.key))
        .collect();
    // The schema's digest stays as read when the rule leaves rows out, so
    // the lines kept for it say which rows it left out too, and the answer
    // the rows it can hide were drawn with ([`super::pin_key`]).
    let shows = super::visibility(s).cache_key(&key.module_id);
    let proof = super::drawn_account(s, &key.module_id);
    let version = format!(
        "module#{}#{}#{at:?}#{:?}#{folds:?}#{faulty:?}#{hidden:?}#{needed:?}#{reveal:?}#{routing_page}#{fallback:?}#{project:?}#{stranded}#{shows}#{proof:?}",
        key.module_id, schema.schema_digest, key.level
    );
    cached(s, version, || {
        let mut lines = Vec::new();
        let mut pick = 0;
        if let Some(value) = fallback {
            lines.push(FormLine::Fallback(value));
        }
        // Rows that stand for their whole section share a card without a
        // heading while they follow each other.
        let mut lone: Vec<(DraftKey, Field)> = Vec::new();
        // Voice and Media's privacy page has two of its settings beside it, so
        // it is never its section's only row.
        let brings_shortcuts = |field: &Field| {
            key.module_id == "colliculus" && field.pointer == "/privacy" && rows::opens_page(field)
        };
        let marks = folds.iter().zip(&faulty);
        for ((section, (folded, faulty)), needed) in sections.iter().zip(marks).zip(needed) {
            let items = project_rows::section(schema, section, project, at, reveal);
            let feature = features::group_features(&schema.fields)
                .any(|feature| feature.group == section.key);
            if items.is_empty() {
                continue;
            }
            let only = match &items[..] {
                [Item::Setting(only)] if !brings_shortcuts(only) => Some(*only),
                _ => None,
            };
            let bare = !feature && !folded && !faulty && needed.is_empty();
            if let Some(row) = only
                .filter(|_| bare)
                .and_then(|only| section.lone_row(only))
            {
                if lone.is_empty() && !lines.is_empty() {
                    lines.push(FormLine::Gap(section.key.clone()));
                }
                lone.push((key.clone(), row));
                continue;
            }
            card_rows(&mut lines, &mut lone, &mut pick);
            lines.push(FormLine::Heading {
                key: section.key.clone(),
                title: section.title.clone(),
                // Help that only repeats the heading says nothing, and a
                // section's only setting says itself what it does.
                help: section
                    .help
                    .filter(|help| !feature && !rules::repeats(help, &section.title))
                    .filter(|_| only.is_none_or(|only| only.description.is_none()))
                    .map(str::to_owned),
                note: None,
                needs: needed,
                first: lines.is_empty(),
            });
            if feature {
                lines.push(FormLine::Feature {
                    section: section.key.clone(),
                });
            }
            if *folded {
                continue;
            }
            // Rows stand on cards. The line over a run of the project's own
            // rows ends the card above it, and the run starts the next.
            let mut run: Vec<(DraftKey, Field)> = Vec::new();
            let mut notes = 0;
            for item in items {
                match item {
                    Item::Setting(field) if brings_shortcuts(field) => {
                        let value_of = |at: &str| level.as_ref().and_then(|rows| rows.value(at));
                        let sight = rows::Sight {
                            at,
                            reveal,
                            value_of: &value_of,
                        };
                        run.extend(
                            rows::voice_privacy::shortcuts(schema, &key.level, &sight)
                                .map(|row| (key.clone(), row)),
                        );
                        let mut other = field.clone();
                        other.title = Some("More privacy settings".into());
                        run.push((key.clone(), other));
                    }
                    Item::Setting(field) => run.push((key.clone(), field.clone())),
                    Item::Personal(row) => {
                        if let Some(personal) = &personal_key {
                            let mut field = row.field.clone();
                            field.pointer = row.path;
                            run.push((personal.clone(), field));
                        }
                    }
                    Item::Note(text) => {
                        // Straight under the heading, the line joins the
                        // section's help, after the section's own.
                        if run.is_empty()
                            && let Some(FormLine::Heading {
                                note: note @ None, ..
                            }) = lines.last_mut()
                        {
                            *note = Some(text);
                            continue;
                        }
                        card_rows(&mut lines, &mut run, &mut pick);
                        lines.push(FormLine::Note {
                            key: format!("{}#{notes}", section.key),
                            text,
                        });
                        notes += 1;
                    }
                }
            }
            card_rows(&mut lines, &mut run, &mut pick);
        }
        card_rows(&mut lines, &mut lone, &mut pick);
        if links {
            // Simple leaves the rules for tasks, providers and models out:
            // the page links to them, and to Spending.
            lines.push(FormLine::Heading {
                key: LINKS_KEY.into(),
                title: rules::routing::LINKS_HEADING.into(),
                help: None,
                note: None,
                needs: Vec::new(),
                first: lines.is_empty(),
            });
            let count = super::routing::Link::ALL.len();
            for (i, link) in super::routing::Link::ALL.into_iter().enumerate() {
                lines.push(FormLine::Link {
                    link,
                    edge: Edge::at(i, count),
                });
            }
        }
        if let Some(more) = depth::more_line(&project_rows::left_out(
            schema, &sections, project, at, reveal,
        )) {
            lines.push(FormLine::More(more));
        }
        if everywhere_only {
            lines.push(FormLine::Everywhere);
        }
        lines
    })
}

/// Puts the rows of `run` on one card, the keyboard's picks numbered on
/// from `pick`, and empties it.
fn card_rows(lines: &mut Vec<FormLine>, run: &mut Vec<(DraftKey, Field)>, pick: &mut usize) {
    let count = run.len();
    for (i, (key, field)) in run.drain(..).enumerate() {
        lines.push(FormLine::Row {
            key,
            field: Box::new(field),
            pick: *pick,
            edge: Edge::at(i, count),
        });
        *pick += 1;
    }
}

/// The key of the line over a run of a project's own rows.
pub(super) fn note_key(pane: u64, key: &str) -> String {
    format!("settings-personal-note-{pane}-{key}")
}

/// A setting the keyboard can pick on the page: its module and level, and
/// its pointer.
#[derive(Clone)]
pub(super) struct Target {
    key: DraftKey,
    path: String,
    opens: bool,
    /// The pointer of the control Return reaches: the setting's own, or,
    /// for a group drawn as its one setting's row, that setting's.
    control: String,
}

impl Target {
    /// The setting's pointer.
    pub(super) fn path(&self) -> &str {
        &self.path
    }

    /// The row as the window holds it when it is at this row.
    pub(super) fn anchor(&self) -> Anchor {
        Anchor {
            module: self.key.module_id.clone(),
            path: self.path.clone(),
        }
    }
}

/// The lines of window `which`'s module page as it draws them now, with the
/// module's id: none on any other page, or while a search shows.
pub(super) fn page_lines(s: &App, which: impl Which) -> Option<(String, Rc<Vec<FormLine>>)> {
    let window = s.windows.id_of(which);
    if query(s, window).is_some() {
        return None;
    }
    let (Page::Module(id), Some(key)) = (super::shown_page(s, window), key_for(s, window)) else {
        return None;
    };
    let schema = drawn_schema(s, id)?;
    Some((id.clone(), module_lines(s, window, &key, &schema)))
}

/// The rows the keys step through on window `which`'s module page, in the
/// order the page draws them: none on any other page, or while a search
/// shows, whose matches are picked by their own identity.
pub(super) fn pick_rows(s: &App, which: impl Which) -> Vec<Target> {
    let window = s.windows.id_of(which);
    let (lines, declared) = if let (Page::Module(id), Some(key)) =
        (super::shown_page(s, window), key_for(s, window))
        && let (Some(drawn), Some(declared)) = (drawn_schema(s, id), schema(s, id))
    {
        (module_lines(s, window, &key, &drawn), declared)
    } else {
        return Vec::new();
    };
    lines
        .iter()
        .filter_map(|line| match line {
            FormLine::Row { key, field, .. } => Some(Target {
                key: key.clone(),
                path: field.pointer.clone(),
                opens: rows::opens_page(field),
                // The group as its module declares it, every member
                // counted, decides whether its one setting stands in its
                // place.
                control: editing::known_field(declared, &field.pointer)
                    .and_then(rows::single_control)
                    .map_or_else(|| field.pointer.clone(), |only| only.pointer.clone()),
            }),
            _ => None,
        })
        .collect()
}

/// Return on a picked row: a setting whose values have their own page
/// opens it; any other row's control takes the keyboard.
pub(super) fn reach(s: &mut App, pane: u64, target: Target, tx: &mut Tx) {
    if target.opens {
        go(s, pane, Page::Values(target.key.module_id, target.path), tx);
    } else {
        crate::ui::focus_when_shown(tx, fields::control_key(pane, &target.control));
    }
}

/// The rows of a page, built only near sight.
fn lines_list(s: &InWindow, pane: u64, width: f32, lines: Rc<Vec<FormLine>>, list: &str) -> El {
    let window = s.id();
    let keys = lines.clone();
    let version = s
        .panes
        .settings
        .form
        .borrow()
        .as_ref()
        .map(|form| form.version.clone())
        .unwrap_or_default();
    col()
        .key(list_key(pane, list))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines.len(),
            74.,
            move |_: &App, i| line_key(pane, &keys[i]).into(),
            move |s, i| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Settings.built();
                draw_line(s, window, pane, width, &lines[i])
            },
        )
        .virtual_rows_version(&version)
}

/// The key of a page's list of rows: a module's, by its id, or the
/// search's matches.
pub(super) fn list_key(pane: u64, list: &str) -> String {
    format!("settings-form-{pane}-{list}")
}

pub(super) fn line_key(pane: u64, line: &FormLine) -> String {
    match line {
        FormLine::Heading { key, .. } | FormLine::Gap(key) => fields::row_key(pane, key),
        FormLine::Feature { section } => format!("settings-feature-line-{pane}-{section}"),
        FormLine::Row { pick, .. } => pick_key(pane, *pick),
        FormLine::More(_) => format!("settings-more-{pane}"),
        FormLine::Note { key, .. } => note_key(pane, key),
        FormLine::Everywhere => format!("settings-everywhere-line-{pane}"),
        FormLine::Fallback(_) => format!("settings-routing-note-{pane}"),
        FormLine::Link { link, .. } => format!("settings-routing-link-{pane}-{}", link.name()),
    }
}

/// The key of the link to Everywhere at the end of a narrower page.
pub(super) fn everywhere_key(pane: u64) -> String {
    format!("settings-everywhere-{pane}")
}

fn draw_line(
    s: &App,
    window: crate::state::WindowId,
    pane: u64,
    width: f32,
    line: &FormLine,
) -> El {
    let p = &s.palette;
    match line {
        FormLine::Heading {
            key,
            title,
            help,
            note,
            needs,
            first,
        } => {
            let issue = key_for(s, window).and_then(|draft| {
                s.data
                    .settings
                    .drafts
                    .get(&draft)?
                    .issues()
                    .values()
                    .find(|issue| issue.path == *key)
                    .map(|issue| issue.reason.clone())
            });
            // The running provider's Accounts heading links to Check a
            // task at every depth.
            let check = key_for(s, window)
                .filter(|draft| key == "/accounts" && super::routing::page(s, draft))
                .map(|draft| super::check::link(s, pane, &draft.module_id));
            let heading = col()
                .role("heading")
                .label(title)
                // A group that needs what this computer lacks says why once,
                // under its heading, which a screen reader can reach.
                .focusable(issue.is_some() || !needs.is_empty())
                .w_full()
                .min_w(0.)
                .pt(if *first { S4 } else { SECTION_GAP })
                .pb(S10)
                .gap(S2)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .justify_between()
                        .child(
                            super::line(title, 15., SEMIBOLD, p.ink)
                                .min_w(0.)
                                .shrink()
                                .wrap_anywhere(),
                        )
                        .children(check),
                )
                .children(help.iter().chain(note).map(|help| help_line(help, p)))
                .children(needs.iter().map(|why| {
                    super::line(why, 12., REGULAR, p.ink_3)
                        .min_w(0.)
                        .wrap_anywhere()
                }))
                .children(issue.map(|why| {
                    super::line(why, 12., REGULAR, p.danger)
                        .min_w(0.)
                        .wrap_anywhere()
                }));
            if needs.is_empty() {
                heading
            } else {
                heading.description(needs.join(" "))
            }
        }
        FormLine::Gap(_) => rune::el().w_full().h(SECTION_GAP),
        FormLine::Feature { section } => key_for(s, window)
            .and_then(|key| {
                let card = feature_card(s, window, &key, section)?;
                let name = format!("settings-feature-line-{pane}-{section}");
                let pinned = super::hideable(&key.module_id, section);
                let block = super::pinned_block(s, pinned, &name, card);
                // The list keys each line's outermost element by the line
                // itself, which would take the place of the pin's key, so a
                // pinned card sits one level inside, as a row's controls do
                // inside its frame.
                Some(if pinned {
                    col().w_full().min_w(0.).child(block)
                } else {
                    block
                })
            })
            .unwrap_or_else(rune::el),
        FormLine::Row {
            key, field, edge, ..
        } => {
            // Marked by the setting the window is at, not by a position
            // among rows that a refresh may have moved.
            let at = s.windows.get(window).panes.settings.anchor.as_ref();
            let picked =
                at.is_some_and(|at| at.module == key.module_id && at.path == field.pointer);
            let controls = super::pinned_block(
                s,
                super::hideable(&key.module_id, &field.pointer),
                &fields::row_key(pane, &field.pointer),
                fields::field(s, window, key, pane, width, field),
            );
            frame(controls, *edge, p).focus_selected(picked)
        }
        // The section's help line, under the rows above it.
        FormLine::Note { text, .. } => help_line(text, p).w_full().pt(S2).pb(S10),
        FormLine::More(more) => super::line(more, 12., REGULAR, p.ink_3)
            .pt(SECTION_GAP)
            .min_w(0.)
            .wrap_anywhere()
            .no_scroll_anchor(),
        FormLine::Everywhere => everywhere_line(s, pane),
        FormLine::Fallback(value) => key_for(s, window)
            .map(|key| super::routing::fallback_note(s, pane, &key, value))
            .unwrap_or_else(rune::el),
        FormLine::Link { link, edge } => super::routing::link_row(s, pane, *link, *edge),
    }
}

/// One line of a section's help under its heading: its own words, or the
/// line over the person's own settings for the project the page shows.
fn help_line(text: &str, p: &crate::palette::Palette) -> El {
    super::line(text, 12., REGULAR, p.ink_3)
        .label(text)
        .min_w(0.)
        .wrap_anywhere()
}

/// The one line for every setting only Everywhere can change, which a
/// workspace's or a project's page leaves out, with its link that switches
/// the window to Everywhere: a step in the window's history.
fn everywhere_line(s: &App, pane: u64) -> El {
    let p = &s.palette;
    let link = fields::activate(
        super::toolbar::styled(words::VIEW_EVERYWHERE, LABEL, p.link_ink)
            .role("link")
            .label(words::VIEW_EVERYWHERE)
            .focusable(true)
            .cursor(rune::Cursor::Pointer),
        everywhere_key(pane),
        move |s: &mut App, tx| {
            select_level(s, pane, Level::User, tx);
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        },
    );
    row()
        .w_full()
        .min_w(0.)
        .pt(S12)
        .gap(S8)
        .items_start()
        .no_scroll_anchor()
        .child(icon(&crate::icons::INFO, 14., p.ink_3).a11y_hidden())
        .child(
            row()
                .min_w(0.)
                .shrink()
                .flex_wrap()
                .gap(S4)
                .center_y()
                .child(super::toolbar::styled(
                    words::ONLY_UNDER_EVERYWHERE,
                    TEXT,
                    p.ink_2,
                ))
                .child(link),
        )
}

fn form(s: &InWindow, pane: u64, key: &DraftKey, schema: &Schema, width: f32) -> El {
    let Some(schema) = super::visibility(s).schema(schema) else {
        return col();
    };
    let lines = module_lines(s, s.id(), key, &schema);
    lines_list(s, pane, width, lines, &key.module_id)
}

/// The link under a note that says a level's settings couldn't be read,
/// which reads that module's settings at that scope again.
fn read_again(s: &InWindow, pane: u64, key: &DraftKey) -> El {
    row().min_w(0.).child(read_again_link(s, pane, key))
}

fn read_again_link(s: &InWindow, pane: u64, key: &DraftKey) -> El {
    let module = module_title(s, &key.module_id);
    fields::read_again(s, key, format!("settings-read-again-{pane}"), &module)
}

fn module_title(s: &App, id: &str) -> String {
    display_module(s, id)
        .map(|module| module.title)
        .unwrap_or_default()
}

/// What stands in place of a module's page while what its settings are
/// couldn't be read, with `why` as the reason kept: that it has none, or why
/// they couldn't be read. Under that stands Read again where `again` says so,
/// which reads them and their values.
fn undescribed(s: &InWindow, pane: u64, key: &DraftKey, why: &str, again: bool) -> El {
    let id = &key.module_id;
    let runs = s.data.module_names.runs(id);
    let why = match rules::undescribed(why, runs, &module_title(s, id)) {
        rules::Undescribed::NoSettings => return note(rules::MODULE_NO_SETTINGS, &s.palette),
        rules::Undescribed::Unread(why) => why,
    };
    let link = again.then(|| {
        row()
            .min_w(0.)
            .px(super::super::GUTTER)
            .child(read_again_link(s, pane, key))
    });
    col()
        .w_full()
        .min_w(0.)
        .child(notice(s, pane, &why))
        .children(link)
}

fn values_page(s: &InWindow, pane: u64, id: &str, path: &str, width: f32) -> El {
    let p = &s.palette;
    let state = &s.data.settings;
    if display_module(s, id).is_none() {
        // Not yet listed because the module list hasn't answered is loading,
        // not gone, as on a module's page ([`module_page`]).
        let words = if rules::module_list(state).is_err() {
            rules::MODULE_READING
        } else {
            rules::MODULE_GONE
        };
        return col().child(notice(s, pane, words));
    }
    // While the module's settings are being read the page says so; a read
    // that failed says why; settings read in full without this one say it
    // is gone. Each stays this page and offers no other setting's controls.
    let field = match state.schemas.get(id) {
        None => return col().child(notice(s, pane, reading(s))),
        Some(Err(why)) => {
            let key = DraftKey::new(id, views(s, s.id()).level.clone());
            return undescribed(s, pane, &key, why, true);
        }
        Some(Ok(schema)) => editing::known_field(schema, path),
    };
    let Some(field) = field else {
        return col().child(notice(s, pane, rules::SETTING_GONE));
    };
    // A member of the person's own settings for the project shown has its
    // page in that draft; any other setting's page is the level's.
    let level = &views(s, s.id()).level;
    let key = personal::member_key(s, id, level, path)
        .unwrap_or_else(|| DraftKey::new(id, level.clone()));
    // A setting only a project can change shows nothing of its values on
    // another level's page, only why: the scope button over the page, or a
    // search, leads back to a project.
    if schema(s, id).is_some_and(|schema| rows::outside_project(schema, level, path)) {
        return col()
            .w_full()
            .min_w(0.)
            .child(fields::secondary(words::ONLY_PROJECT, p));
    }
    let reads = Driver::level_reads(&s.data);
    let shown = reads.shown(state, &key);
    // A setting greyed on its module's page can't be changed on its own
    // page either; the page says why under its sentence.
    let needs = schema(s, id)
        .zip(shown)
        .map(|(schema, shown)| dependencies::Needs::new(schema, &shown.dependencies).reasons(path))
        .unwrap_or_default();
    let shown = shown.is_some();
    // Voice and Media's request limits say what they do in Desktop's own
    // words, which name what a limit is for. A preferred account order on
    // the Routing page says what the order does under the account
    // selection that applies to it, in place of the schema's sentence
    // about account ids.
    let sentence = if media_limits::is_limits(id, path) {
        Some(media_limits::words::LEAD.to_owned())
    } else if (id, path) == (mcp_adapter::MODULE_ID, MCP_SERVERS) {
        // The schema's own sentence is about the program that runs them.
        Some(words::MCP_SERVERS_ABOUT.to_owned())
    } else {
        schema(s, id)
            .and_then(|schema| super::routing::order_about(s, &key, schema, path))
            .map(str::to_owned)
            .or_else(|| field.description.clone())
            .or_else(|| rows::description(field))
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .children(about(sentence, &needs, p))
        .children(notes(s, pane, &key))
        .children(if shown {
            Some(fields::values(s, s.id(), &key, pane, width, field, path))
        } else {
            reads
                .displayed_status(&key)
                .retry_reason()
                .is_none()
                .then(|| notice(s, pane, rules::MODULE_READING))
        })
}

/// A section's feature switch: turning it on fills in the module's
/// recommended values, ready to review.
fn feature_card(s: &App, window: WindowId, key: &DraftKey, section: &str) -> Option<El> {
    let p = &s.palette;
    let schema = schema(s, &key.module_id)?;
    let cards: Vec<_> = features::group_features(&schema.fields)
        .filter(|feature| feature.group == section)
        .filter_map(|feature| {
            let switched = feature.switch(&s.data.settings, Driver::level_reads(&s.data), key);
            let (on, mut enabled, why) = match switched {
                features::GroupSwitch::None | features::GroupSwitch::Reading => return None,
                features::GroupSwitch::Editable { on } => (on, true, None),
                features::GroupSwitch::ReadOnly { on, why } => (
                    on,
                    false,
                    match why {
                        features::SwitchRefusal::ChangeAt(why) => why.map(String::from),
                        features::SwitchRefusal::ProvidedAbove(sources) => Some(
                            sources
                                .iter()
                                .map(|source| match *source {
                                    "user" => words::FROM_EVERYWHERE,
                                    "workspace" => words::FROM_UNNAMED_WORKSPACE,
                                    _ => rules::source_label(Some(source)),
                                })
                                .collect::<Vec<_>>()
                                .join(" · "),
                        ),
                        features::SwitchRefusal::Unavailable => None,
                    },
                ),
            };
            enabled &= !Driver::level_review(&s.data).locked_for(key, Driver::owner(s, window))
                && !super::routing_page::locks(s, key);
            let folded = feature.folds
                && s.panes
                    .settings
                    .feature_folds
                    .get(&feature.id)
                    .is_some_and(|fold| fold.folded);
            let help = schema
                .fields
                .iter()
                .find(|field| field.pointer == feature.id)
                .and_then(|field| field.description.as_deref());
            let count = schema
                .fields
                .iter()
                .find(|field| field.pointer == feature.id)
                .map_or(0, |field| field.children.len());
            let title = feature.title.clone();
            let turned_on = s.panes.settings.feature_turned_on.as_deref() == Some(&feature.id);
            let drawn = super::drawn_account(s, &key.module_id);
            let face = fields::switch(on, p)
                .label(&title)
                .focusable(enabled)
                .disabled(!enabled);
            let control = fields::activate(face, format!("settings-feature-{}", feature.id), {
                let key = key.clone();
                move |s: &mut App, tx: &mut Tx| {
                    if enabled {
                        press_feature_drawn(s, tx.window_key(), &key, &feature, on, drawn);
                    }
                }
            });
            Some(
                col()
                    .w_full()
                    .min_w(0.)
                    .px(S16)
                    .py(S12)
                    .gap(3.)
                    .radius(CARD_RADIUS)
                    .fill(p.raised)
                    .border(1., p.rule)
                    .border_layout()
                    .child(
                        row()
                            .w_full()
                            .min_w(0.)
                            .gap(S8)
                            .center_y()
                            .child(
                                line(title, 14., MEDIUM, p.ink)
                                    .min_w(0.)
                                    .grow(1.)
                                    .shrink()
                                    .truncate(),
                            )
                            .child(control),
                    )
                    .children(help.map(|help| fields::described(help, p)))
                    .children(
                        why.map(|why| line(why, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()),
                    )
                    .children(folded.then(|| {
                        line(words::feature_folded(count), 12., REGULAR, p.ink_3)
                            .min_w(0.)
                            .wrap_anywhere()
                    }))
                    .children((on && turned_on).then(|| {
                        line(words::FEATURE_TURNED_ON, 12., REGULAR, p.ink_3)
                            .min_w(0.)
                            .wrap_anywhere()
                    })),
            )
        })
        .collect();
    (!cards.is_empty()).then(|| col().w_full().min_w(0.).gap(S6).pb(S10).children(cards))
}

/// A press in window `which` of `feature`'s switch on `key`'s draft, drawn
/// showing the feature `on` with the Remote Builds answer `drawn` held. It
/// turns the feature the other way while the window may change the draft.
/// A switch that can change a setting the Remote Builds rule can hide
/// ([`super::feature_hideable`]) acts only with the answer it was drawn
/// with: a press that reaches it after the account changed does nothing,
/// even if it arrives before the switch is drawn again. Reading the same
/// account again doesn't stop drafting.
pub(super) fn press_feature_drawn(
    s: &mut App,
    which: impl Which,
    key: &DraftKey,
    feature: &features::GroupFeature,
    on: bool,
    drawn: Option<u64>,
) {
    if !s.windows.has(which) {
        return;
    }
    let pressed = super::drawn_account(s, &key.module_id);
    if (super::feature_hideable(&key.module_id, feature) && pressed != drawn)
        || !super::editable(s, which, key)
    {
        return;
    }
    let mut fold = s
        .panes
        .settings
        .feature_folds
        .get(&feature.id)
        .map_or_else(features::FeatureFold::default, |old| {
            features::FeatureFold { folded: old.folded }
        });
    if Driver::press_feature(&mut s.data, feature, &mut fold, key, !on) {
        s.panes
            .settings
            .feature_folds
            .insert(feature.id.clone(), fold);
        s.panes.settings.feature_turned_on = (!on).then(|| feature.id.clone());
        Driver::update_level_review(s, |review| review.draft_changed(key));
    }
}
