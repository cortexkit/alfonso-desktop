//! The person's own settings for the project a window's Settings page
//! shows: rows of that project's page, saved in the person's own settings
//! file (core's [`project_rows`]). Their controls stage through the page's
//! authority as it was when they were drawn ([`PagePress`]), never through
//! the project file's draft: a control drawn on one visit, for one project,
//! under one proof of that project and one claim of the page, changes
//! nothing once any of that has changed.

use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::editing::{self, DraftForms};
use alfonso_core::panes::settings::project_rows::{self, Project};
use alfonso_core::panes::settings::review::{PageDisplay, PagePress};
use alfonso_core::panes::settings::{self as rules, Page, words};
use alfonso_core::wire::settings::{DraftKey, DraftPart, EditAction, Level, Schema};

use crate::source::settings_reads::Driver;
use crate::state::{App, Which, WindowId};

/// The project whose own rows a module's page shows.
pub(in crate::panes::settings) struct Shown<'a> {
    pub project: Project<'a>,
    /// The draft of the person's own settings for that project and module.
    pub key: DraftKey,
    /// A draft of these settings lost its proof of the project for good
    /// (the project went, moved or was contradicted): until it is
    /// discarded, the rows show what is saved and can't be changed.
    pub stranded: bool,
}

/// The project whose own rows the page of `module` at `level` shows: the
/// project registry's last listing names it, and either its membership is
/// proven, was proven before what proves it was read again, or a stranded
/// draft holds its rows. A control drawn without a proof does nothing.
/// None at Everywhere and at a workspace, and for a project the listing
/// can't name.
pub(in crate::panes::settings) fn shown<'a>(
    s: &'a App,
    module: &str,
    level: &'a Level,
) -> Option<Shown<'a>> {
    let Level::Project(id) = level else {
        return None;
    };
    let (listing, _) = Driver::level_registry(&s.data);
    let listing = listing?;
    let project = Project::at(level, listing.project(id)?.name.trim())?;
    let key = DraftKey::personal_project(module, id);
    let stranded = s
        .data
        .settings
        .drafts
        .get(&key)
        .is_some_and(editing::Draft::personal_stranded);
    (stranded || Driver::personal_drawn(&s.data, module, id).is_some()).then_some(Shown {
        project,
        key,
        stranded,
    })
}

/// The project and module of the person's own settings `key` drafts.
fn personal_id(key: &DraftKey) -> Option<&str> {
    match &key.part {
        DraftPart::PersonalProject(id) => Some(id),
        _ => None,
    }
}

/// The workspace and name of the project whose personal settings `key`
/// drafts, for words and speech only, never as proof: the label its draft
/// was last proven under while a draft holds them, else the label the
/// registry's last proven listing gives. None where neither names it.
pub(in crate::panes::settings) fn scope_label(s: &App, key: &DraftKey) -> Option<String> {
    let id = personal_id(key)?;
    if let Some(label) = s
        .data
        .settings
        .drafts
        .get(key)
        .and_then(editing::Draft::personal_label)
    {
        return Some(label.to_owned());
    }
    Driver::personal_drawn(&s.data, &key.module_id, id).map(str::to_owned)
}

/// What the dot beside a personal row's control says, and what a screen
/// reader hears of where its value comes from, once the person's own file
/// saves a value at the row's exact place.
pub(in crate::panes::settings) fn saved_in(label: &str) -> String {
    format!("Saved in {}", words::personal_scope(label))
}

/// What a personal row's reset arrow does, said on its card: the member
/// leaves the person's own settings for the project, which then show its
/// default `value`.
pub(in crate::panes::settings) fn remove_from(label: &str, value: &str) -> String {
    format!(
        "Remove from {}. {}",
        words::personal_scope(label),
        words::use_default(value)
    )
}

/// Window `window`'s Settings place as a control drawn now belongs to it.
pub(in crate::panes::settings) fn display(s: &App, window: WindowId) -> PageDisplay {
    let own = super::super::views(s, window);
    PageDisplay {
        owner: Driver::owner(s, window),
        visit: own.visit,
        page: own.page.clone(),
        level: own.level.clone(),
    }
}

/// Whether `module`'s schema keeps settings for each project in a map the
/// person's own settings hold: its project pages then hold two drafts that
/// never both claim the page.
fn keyed_by_project(s: &App, module: &str) -> bool {
    s.data
        .settings
        .schemas
        .get(module)
        .and_then(|schema| schema.as_ref().ok())
        .is_some_and(|schema| editing::personal::overlaps_marked(schema, ""))
}

/// The authority a control of `key`'s draft drawn now in window `window`
/// acts under: for the person's own settings for a project, and for the
/// project file on a page that also shows them. None for any other draft,
/// whose controls act as they always have.
pub(in crate::panes::settings) fn press(
    s: &App,
    window: WindowId,
    key: &DraftKey,
) -> Option<PagePress> {
    let page_level = matches!(key.level, Level::Project(_)) && key.part == DraftPart::Module;
    if personal_id(key).is_none() && !(page_level && keyed_by_project(s, &key.module_id)) {
        return None;
    }
    Driver::level_review(&s.data).page_press(
        &s.data.settings,
        Driver::level_reads(&s.data),
        &display(s, window),
        key,
    )
}

/// Whether the control `press` binds may stage in window `window` now, as
/// it would at its press.
pub(in crate::panes::settings) fn holds(s: &App, window: WindowId, press: &PagePress) -> bool {
    Driver::level_review(&s.data).page_stage_holds(
        &s.data.settings,
        Driver::level_reads(&s.data),
        &display(s, window),
        press,
    )
}

/// Whether the settings `press` binds are drawn with controls in window
/// `window`. While they are read again, or the project is looked up again, the
/// controls stand as they did, and a press changes nothing: core checks the
/// authority afresh when it stages.
pub(in crate::panes::settings) fn stands(s: &App, window: WindowId, press: &PagePress) -> bool {
    let key = press.key();
    let owner = Driver::owner(s, window);
    Driver::level_review(&s.data).can_stage(&s.data.settings, key, owner)
        && personal_id(key)
            .is_none_or(|id| Driver::personal_drawn(&s.data, &key.module_id, id).is_some())
}

/// Whether Review… drawn under `press` may still open its review in window
/// `window`: the page's authority is the one it was drawn under.
pub(in crate::panes::settings) fn review_holds(
    s: &App,
    window: WindowId,
    press: &PagePress,
) -> bool {
    Driver::level_review(&s.data).page_press_holds(
        &s.data.settings,
        Driver::level_reads(&s.data),
        &display(s, window),
        press,
    )
}

/// What a control acts on, as it was drawn: the setting, and, on a
/// project's page that shows the person's own settings for it, the page's
/// authority then.
#[derive(Clone)]
pub(in crate::panes::settings) struct Bound {
    pub target: editing::Target,
    pub press: Option<PagePress>,
}

impl Bound {
    /// The control for the setting at `path` of `key`'s draft, as window
    /// `window` draws it now.
    pub(in crate::panes::settings) fn new(
        s: &App,
        window: WindowId,
        key: &DraftKey,
        path: &str,
    ) -> Self {
        Self {
            target: super::super::fields::target(s, key, path),
            press: press(s, window, key),
        }
    }

    /// The same control on one list item that holds `drawn` now.
    pub(in crate::panes::settings) fn item(mut self, drawn: Option<serde_json::Value>) -> Self {
        self.target = self.target.item(drawn);
        self
    }

    pub(in crate::panes::settings) fn path(&self) -> &str {
        &self.target.path
    }
}

/// Whether `path` is `parent` or lies inside it.
fn at_or_under(path: &str, parent: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

/// The draft of the person's own settings that the page of the setting at
/// `path` in `module`, at `level`, shows: the member's own page of the
/// proven project the window shows, not held by a stranded draft, while
/// the switch shows its row. None for any other page.
pub(in crate::panes::settings) fn member_key(
    s: &App,
    module: &str,
    level: &Level,
    path: &str,
) -> Option<DraftKey> {
    let Level::Project(id) = level else {
        return None;
    };
    let shown = shown(s, module, level).filter(|shown| !shown.stranded)?;
    let schema = s.data.settings.schemas.get(module)?.as_ref().ok()?;
    project_rows::shows(schema, id, path, super::super::depth(s)).then_some(shown.key)
}

/// The member of a project's entry `path` lies in, when the page of
/// `project` at `at` has a row for it: the member itself, or an item of a
/// list it holds.
fn member_of<'p>(schema: &Schema, project: &str, path: &'p str, at: Depth) -> Option<&'p str> {
    path.match_indices('/')
        .map(|(cut, _)| &path[..cut])
        .chain([path])
        .find(|member| project_rows::shows(schema, project, member, at))
}

/// Whether window `window` draws the personal row the control `target`
/// acts on: its page is the module's page, or the member's own page, at
/// the project the draft is for; the project's rows are proven and not
/// held by a stranded draft; the switch shows the row; and its section is
/// neither folded nor hidden by its conditions.
fn drawn_here(s: &App, window: WindowId, target: &editing::Target) -> bool {
    let Some(id) = personal_id(&target.key) else {
        return false;
    };
    let module = target.key.module_id.as_str();
    let own = super::super::views(s, window);
    if super::super::query(s, window).is_some() || own.level != Level::Project(id.to_owned()) {
        return false;
    }
    if shown(s, module, &own.level).is_none_or(|shown| shown.stranded) {
        return false;
    }
    let Some(Ok(schema)) = s.data.settings.schemas.get(module) else {
        return false;
    };
    let Some(member) = member_of(schema, id, &target.path, super::super::depth(s)) else {
        return false;
    };
    match &own.page {
        Page::Values(shown, path) => shown == module && path == member,
        Page::Module(shown) => shown == module && section_open(s, window, schema, member),
        _ => false,
    }
}

/// Whether the section of a module's page that holds the personal row at
/// `member` is drawn open in window `window`: not folded, and neither the
/// section nor the map that holds the row hidden by a condition.
fn section_open(s: &App, window: WindowId, schema: &Schema, member: &str) -> bool {
    let project_key = DraftKey::new(
        &schema.module_id,
        super::super::views(s, window).level.clone(),
    );
    let hidden = rules::rows::LevelRows::new(
        &s.data.settings,
        Driver::level_reads(&s.data),
        &project_key,
        &[],
    )
    .map(|rows| rows.hidden())
    .unwrap_or_default();
    rules::form_sections(&schema.fields).iter().any(|section| {
        let Some(map) = section
            .fields
            .iter()
            .find(|field| editing::personal::marked(field) && at_or_under(member, &field.pointer))
        else {
            return false;
        };
        !super::super::folded(s, window, &section.key)
            && !hidden.contains(&map.pointer)
            && section
                .group
                .is_none_or(|group| !hidden.contains(&group.pointer))
    })
}

/// Changes the draft of the control drawn as `bound`, for a press in
/// window `which`. A control with no page authority acts as every control
/// does ([`super::super::act`]). One of the person's own settings for a
/// project stages only through its page's authority, while that still
/// holds and the window still draws its row; one of the project file's on
/// such a page also needs its authority to hold, so a claim by the other
/// draft, a new visit or a changed listing since it was drawn stops it.
pub(in crate::panes::settings) fn act<R>(
    s: &mut App,
    which: impl Which,
    bound: &Bound,
    update: impl FnOnce(&mut DraftForms<'_>) -> R,
) -> Option<R> {
    let Some(press) = &bound.press else {
        return super::super::act(s, which, &bound.target, update);
    };
    if !s.windows.has(which) {
        return None;
    }
    let window = s.windows.id_of(which);
    let target = &bound.target;
    if personal_id(&target.key).is_none() {
        if !holds(s, window, press) {
            return None;
        }
        return super::super::act(s, window, target, update);
    }
    let round = Driver::level_review(&s.data).round(&target.key);
    if !target.holds(&s.data.settings, round) || !drawn_here(s, window, target) {
        return None;
    }
    let display = display(s, window);
    Driver::edit_page(s, window, &display, press, |forms| {
        target.same_item(forms).then(|| update(forms))
    })
    .flatten()
}

/// The press of a control drawn as `bound` that holds `action` at its
/// path, as [`act`] allows.
pub(in crate::panes::settings) fn act_stage(
    s: &mut App,
    which: impl Which,
    bound: &Bound,
    action: EditAction,
) -> bool {
    act(s, which, bound, |forms| forms.stage(bound.path(), action)) == Some(true)
}

/// Whether an Add sheet `opening`, opened from a personal control under
/// `press`, may still add in window `window`: the press names the same
/// draft and still holds, the window draws the control's row, and each
/// setting the Add changes lies inside that row's member.
pub(in crate::panes::settings) fn add_holds(
    s: &App,
    window: WindowId,
    opening: &editing::latch::Opening,
    press: &PagePress,
) -> bool {
    let target = opening.target();
    personal_id(&target.key).is_some()
        && press.key() == &target.key
        && opening.key() == &target.key
        && holds(s, window, press)
        && drawn_here(s, window, target)
        && opening
            .settings()
            .into_iter()
            .all(|path| at_or_under(path, &target.path))
}
