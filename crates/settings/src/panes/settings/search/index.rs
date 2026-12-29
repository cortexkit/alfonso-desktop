//! The destinations a search can find, built from Settings' own pages and
//! controls, every module's page and every setting its schema declares,
//! at every depth, with the map entries whose keys are public names.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use super::{Control, Coverage, Eligible, Entry, Found, Goal, Index, Reach};
use crate::input::{self, Keys, SendKey};
use crate::panes::settings::forms::{self, Form, Position, Scalar};
use crate::panes::settings::levels::{Reads, Status};
use crate::panes::settings::state::SettingsState;
use crate::panes::settings::{
    self as rules, Accent, AppIcon, Page, Theme, app_icon, approval, dependencies, editing, rows,
    safety, words,
};
use crate::wire::catalog::ModelEntry;
use crate::wire::health::ModuleNames;
use crate::wire::settings::{DraftKey, Field, Level, Schema, Show};

/// The model catalog as the window searching may use it.
pub enum Catalog<'a> {
    /// Read: provider and model names can be checked against it.
    Held(&'a [ModelEntry]),
    /// Being read for this window.
    Reading,
    /// It couldn't be read, or this window may not ask for it.
    Unavailable,
}

/// What the Appearance & input page's controls hold on this computer, for
/// the few words each match of one says about it.
pub struct AppValues<'a> {
    pub theme: Theme,
    pub accent: Accent,
    /// The app icon picked, or None where Settings doesn't offer the choice.
    pub icon: Option<AppIcon>,
    pub keys: Keys,
    /// The microphone picked, or None for the system's default.
    pub microphone: Option<&'a str>,
    /// Whether the sending keys are named as macOS names them.
    pub mac: bool,
    /// Which of the pages it doesn't always list the app lists now.
    pub own: rules::Listed,
}

/// Everything a window's search looks through.
pub struct Sources<'a> {
    pub state: &'a SettingsState,
    pub reads: &'a Reads,
    pub names: &'a ModuleNames,
    /// The window's scope, whose settings the search reads.
    pub level: &'a Level,
    pub catalog: Catalog<'a>,
    pub app: AppValues<'a>,
}

/// Every destination `sources` give, in the order of the list of pages:
/// Settings' own pages and controls, then each module's page followed by
/// its settings in page order.
pub fn index(sources: &Sources<'_>) -> Index {
    index_from(
        sources,
        rules::ordered_modules(sources.state, sources.names),
        |schema| Some(Cow::Borrowed(schema)),
    )
}

/// Build from the same projection as the form and navigation. Removed
/// destinations neither contribute search results nor ask for more reads.
pub fn index_visible(sources: &Sources<'_>, visibility: rules::Visibility) -> Index {
    index_from(
        sources,
        visibility.ordered_modules(sources.state, sources.names),
        |schema| visibility.schema(schema),
    )
}

fn index_from<'a>(
    sources: &Sources<'a>,
    modules: Vec<rules::ModuleEntry>,
    project: impl Fn(&'a Schema) -> Option<Cow<'a, Schema>>,
) -> Index {
    let mut index = Index {
        entries: Vec::new(),
        coverage: Coverage::default(),
        wanted: BTreeSet::new(),
        unread: BTreeMap::new(),
    };
    app_pages(&sources.app, &mut index.entries);
    match &sources.state.modules {
        None => index.coverage.reading = true,
        Some(Err(why)) => index.coverage.unavailable = Some(why.clone()),
        Some(Ok(_)) => {}
    }
    let names = Names::of(&sources.catalog);
    for module in modules {
        let id = &module.module_id;
        index.entries.push(Entry::new(
            Found {
                title: module.title.clone(),
                trail: vec![words::SEARCH_MODULE_TRAIL.into()],
                goal: Goal::Page(Page::Module(id.clone())),
                reach: Reach::Here,
                summary: None,
            },
            None,
            &[],
            None,
        ));
        if !module.gated {
            continue;
        }
        let schema = match sources.state.schemas.get(id) {
            None => {
                index.coverage.reading = true;
                continue;
            }
            Some(Err(_)) => {
                index.coverage.incomplete = true;
                continue;
            }
            Some(Ok(schema)) => schema,
        };
        let Some(schema) = project(schema) else {
            continue;
        };
        let key = DraftKey::new(id, sources.level.clone());
        let shown = sources.reads.shown(sources.state, &key);
        let failed = shown.is_none()
            && matches!(
                sources.reads.status(&key),
                Status::Failed | Status::WorkspaceMismatch
            );
        if shown.is_none() {
            index.unread.insert(id.clone(), failed);
        }
        let mut walk = Walk {
            module: id,
            schema: &schema,
            level: sources.level,
            shown,
            hidden: rows::LevelRows::new(sources.state, sources.reads, &key, &[])
                .map(|rows| rows.hidden()),
            routing: sources.names.routing() == Some(id.as_str()),
            guarded: rules::routing::Role::drawn(sources.names, id).guards_fallback(),
            names: &names,
            entries: &mut index.entries,
            keys_unread: false,
            names_needed: false,
        };
        walk.module(&module.title);
        let (keys_unread, names_needed) = (walk.keys_unread, walk.names_needed);
        if keys_unread {
            if failed {
                index.coverage.incomplete = true;
            } else {
                index.coverage.reading = true;
                index.wanted.insert(id.clone());
            }
        }
        if names_needed {
            match sources.catalog {
                Catalog::Held(_) => {}
                Catalog::Reading => index.coverage.reading = true,
                Catalog::Unavailable => index.coverage.names_unchecked = true,
            }
        }
    }
    index
}

/// Settings' own pages, and the controls of Appearance & input, each with
/// what it holds on this computer.
fn app_pages(app: &AppValues<'_>, entries: &mut Vec<Entry>) {
    let settings = || vec![words::SEARCH_PAGE_TRAIL.to_owned()];
    let appearance = || vec![rules::APPEARANCE_TITLE.to_owned()];
    let input_section = || vec![rules::APPEARANCE_TITLE.to_owned(), input::TITLE.to_owned()];
    let mut push = |title: &str, about: Option<&str>, trail, goal, summary: Option<&str>| {
        entries.push(Entry::new(
            Found {
                title: title.to_owned(),
                trail,
                goal,
                reach: Reach::Here,
                summary: summary.map(str::to_owned),
            },
            about,
            &[],
            None,
        ));
    };
    push(
        rules::APPEARANCE_TITLE,
        Some(rules::APPEARANCE_CAPTION),
        settings(),
        Goal::Page(Page::Appearance),
        None,
    );
    push(
        rules::THEME_LABEL,
        None,
        appearance(),
        Goal::Control(Control::Theme),
        Some(rules::theme_name(app.theme)),
    );
    push(
        rules::ACCENT_LABEL,
        Some(rules::ACCENT_DESCRIPTION),
        appearance(),
        Goal::Control(Control::Accent),
        Some(rules::accent_name(app.accent)),
    );
    if let Some(icon) = app.icon {
        push(
            app_icon::LABEL,
            Some(app_icon::DESCRIPTION),
            appearance(),
            Goal::Control(Control::AppIcon),
            Some(app_icon::name(icon)),
        );
    }
    for key in SendKey::ALL {
        push(
            key.label(app.mac),
            Some(key.about(app.mac)),
            input_section(),
            Goal::Control(Control::Key(key)),
            Some(app.keys.of(key).name()),
        );
    }
    push(
        input::MICROPHONE_LABEL,
        Some(input::MICROPHONE_ABOUT),
        input_section(),
        Goal::Control(Control::Microphone),
        Some(app.microphone.unwrap_or(input::SYSTEM_DEFAULT)),
    );
    push(
        safety::TITLE,
        None,
        settings(),
        Goal::Page(Page::Safety),
        None,
    );
    if app.own.approval {
        push(
            approval::TITLE,
            None,
            settings(),
            Goal::Page(Page::Approval),
            None,
        );
    }
    push(
        crate::panes::spending::TITLE,
        None,
        settings(),
        Goal::Page(Page::Spending),
        None,
    );
    push(
        rules::SETUP_TITLE,
        Some(rules::SETUP_CAPTION),
        settings(),
        Goal::Page(Page::Setup),
        None,
    );
    if app.own.computer_permissions {
        push(
            rules::computer_permissions::TITLE,
            Some(rules::computer_permissions::ABOUT),
            settings(),
            Goal::Page(Page::ComputerPermissions),
            None,
        );
    }
    if app.own.updates {
        push(
            rules::updates::TITLE,
            None,
            settings(),
            Goal::Page(Page::Updates),
            None,
        );
    }
    // The page only: the projects on it are not searched.
    push(
        rules::about::TITLE,
        Some(rules::about::SEARCH_WORDS),
        settings(),
        Goal::Page(Page::Licenses),
        None,
    );
}

/// The provider and model names the model catalog lists, by their exact
/// ids, for naming the keys of the maps that hold them.
struct Names<'a> {
    held: bool,
    /// Each provider id with every name the catalog's current models give
    /// it. A retired model gives none, so it only makes its provider known.
    providers: HashMap<&'a str, BTreeSet<&'a str>>,
    /// Each model id with its name, where the catalog gives one.
    models: HashMap<&'a str, Option<&'a str>>,
}

impl<'a> Names<'a> {
    fn of(catalog: &Catalog<'a>) -> Self {
        let mut names = Self {
            held: false,
            providers: HashMap::new(),
            models: HashMap::new(),
        };
        let Catalog::Held(entries) = catalog else {
            return names;
        };
        names.held = true;
        for entry in entries.iter() {
            names.models.insert(&entry.id, entry.name.as_deref());
            let Some((provider, _)) = entry.id.split_once('/') else {
                continue;
            };
            let given = names.providers.entry(provider).or_default();
            if !entry.retired {
                given.insert(&entry.provider);
            }
        }
        names
    }

    /// The title of the model `id` names exactly, if the catalog lists it.
    fn model(&self, id: &str) -> Option<String> {
        let name = self.models.get(id)?;
        Some(name.unwrap_or(id).to_owned())
    }

    /// The title of the provider `id` names exactly, if the catalog lists
    /// it: its name where every current model agrees on one, else its id.
    fn provider(&self, id: &str) -> Option<String> {
        let given = self.providers.get(id)?;
        Some(match given.iter().collect::<Vec<_>>().as_slice() {
            [name] => (**name).to_owned(),
            _ => id.to_owned(),
        })
    }
}

/// Whose keys a map's entries are searched by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyKind {
    /// The schema marks them as model references: each key is public.
    ModelRefs,
    /// The routing module's top-level providers: only a key the catalog
    /// lists as a provider.
    Providers,
    /// The routing module's top-level models: only a key the catalog lists
    /// as a model.
    Models,
}

enum Visibility {
    Shown,
    Hidden,
    /// Shown only while another setting has a value, which isn't read yet.
    Pending,
}

/// The walk through one module's settings.
struct Walk<'s, 'a> {
    module: &'a str,
    schema: &'a Schema,
    level: &'a Level,
    /// The settings at the window's scope as last read, without the
    /// person's unapproved changes: a summary never passes a draft off as
    /// saved.
    shown: Option<&'a Show>,
    /// The settings hidden now at the window's scope, as its page hides
    /// them; None until that scope's settings are read.
    hidden: Option<BTreeSet<String>>,
    /// Whether this module is the one verified to provide routing.
    routing: bool,
    /// Whether the module's global pay-per-token fallback is never offered
    /// here ([`rules::routing::Role::guards_fallback`]): search never leads
    /// to it.
    guarded: bool,
    names: &'s Names<'a>,
    entries: &'s mut Vec<Entry>,
    /// A public map's keys wait for the settings to be read.
    keys_unread: bool,
    /// A map's keys wait for the model catalog to name them.
    names_needed: bool,
}

impl Walk<'_, '_> {
    fn module(&mut self, title: &str) {
        for section in rules::form_sections(&self.schema.fields) {
            let mut trail = vec![title.to_owned()];
            let mut pending = false;
            if let Some(group) = section.group {
                match self.visibility(group) {
                    Visibility::Hidden => continue,
                    Visibility::Pending => pending = true,
                    Visibility::Shown => {}
                }
            }
            // A group's or a named section's title leads to its settings;
            // General's adds nothing to the module's own name.
            if !section.key.is_empty() {
                trail.push(section.title.clone());
            }
            for field in forms::page_rows(&section.fields) {
                self.field(field, &field.pointer, &trail, pending);
            }
        }
    }

    /// Whether the setting declared by `field` shows on its page now. Only
    /// a setting outside every map entry is checked: the members of a
    /// map's entries share one schema whose conditions name no one entry.
    fn visibility(&self, field: &Field) -> Visibility {
        match &self.hidden {
            Some(hidden) if hidden.iter().any(|gone| under(gone, &field.pointer)) => {
                Visibility::Hidden
            }
            Some(_) => Visibility::Shown,
            None if dependencies::shown_when(field).is_some() => Visibility::Pending,
            None => Visibility::Shown,
        }
    }

    /// The setting `field` declares at `path`, with the members and map
    /// entries under it.
    fn field(&mut self, field: &Field, path: &str, trail: &[String], pending: bool) {
        if editing::personal::marked(field)
            || dependencies::hidden(field)
            || (self.guarded && path == rules::routing::GLOBAL_FALLBACK)
        {
            return;
        }
        let mut pending = pending;
        if path == field.pointer {
            match self.visibility(field) {
                Visibility::Hidden => return,
                Visibility::Pending => pending = true,
                Visibility::Shown => {}
            }
        }
        let title = rules::label_of(field);
        let summary = if pending {
            None
        } else {
            summary(field, self.shown.and_then(|shown| shown.value_at(path)))
        };
        self.push(
            Found {
                title: title.clone(),
                trail: trail.to_vec(),
                goal: self.goal(path),
                reach: reach(self.schema, self.level, path),
                summary,
            },
            rows::description(field).as_deref(),
            &[],
            pending,
        );
        let mut inner = trail.to_vec();
        inner.push(title);
        match forms::form(field, Position::Row) {
            Form::Object | Form::Switches => self.members(field, path, &inner, pending),
            Form::Map(map) => {
                self.members(field, path, &inner, pending);
                if !pending {
                    self.entries(field, path, map, &inner);
                }
            }
            _ => {}
        }
    }

    fn members(&mut self, field: &Field, path: &str, trail: &[String], pending: bool) {
        for child in &field.children {
            self.field(child, &member_path(field, path, child), trail, pending);
        }
    }

    /// The entries of the map at `path` whose keys are public names, each
    /// followed by its own settings. No other map's keys are searched, and
    /// nothing under them is either.
    fn entries(&mut self, field: &Field, path: &str, map: forms::Map<'_>, trail: &[String]) {
        // Routing's own two maps come first: their keys read by the names
        // its page gives them.
        let kind = if self.routing && path == "/providers" {
            KeyKind::Providers
        } else if self.routing && path == "/models" {
            KeyKind::Models
        } else if map.model_keys {
            KeyKind::ModelRefs
        } else {
            return;
        };
        let named = kind != KeyKind::ModelRefs;
        let Some(shown) = self.shown else {
            self.keys_unread = true;
            self.names_needed |= named && !self.names.held;
            return;
        };
        let keys = rows::map_keys(field, shown.value_at(path));
        if named && !self.names.held {
            self.names_needed |= !keys.is_empty();
            return;
        }
        for key in keys {
            if key == rows::EVERY_OTHER {
                continue;
            }
            let title = match kind {
                KeyKind::ModelRefs => self.names.model(key).unwrap_or_else(|| key.to_owned()),
                KeyKind::Providers => match self.names.provider(key) {
                    Some(title) => title,
                    None => continue,
                },
                KeyKind::Models => match self.names.model(key) {
                    Some(title) => title,
                    None => continue,
                },
            };
            let entry = editing::join(path, key);
            self.push(
                Found {
                    title: title.clone(),
                    trail: trail.to_vec(),
                    goal: self.goal(&entry),
                    reach: reach(self.schema, self.level, &entry),
                    summary: None,
                },
                None,
                &[key],
                false,
            );
            if matches!(map.entry(), Form::Object | Form::Switches) {
                let mut inner = trail.to_vec();
                inner.push(title);
                self.members(map.value, &entry, &inner, false);
            }
        }
    }

    fn goal(&self, path: &str) -> Goal {
        Goal::Setting {
            module: self.module.to_owned(),
            path: path.to_owned(),
        }
    }

    fn push(&mut self, found: Found, description: Option<&str>, ids: &[&str], pending: bool) {
        let pending = pending.then(|| self.module.to_owned());
        self.entries
            .push(Entry::new(found, description, ids, pending));
    }
}

/// The pointer of `child`, a member of the setting `parent` declares, where
/// that setting stands at `path`: inside a map's entry the schema declares
/// members relative to the entry.
fn member_path(parent: &Field, path: &str, child: &Field) -> String {
    format!(
        "{path}{}",
        child
            .pointer
            .strip_prefix(&parent.pointer)
            .unwrap_or(&child.pointer)
    )
}

fn under(parent: &str, path: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

/// Whether the scope `level` can change the setting at `path`, and if not,
/// which kinds of scope can. A group whose every member only a project can
/// change has no row on any other level's page, whatever levels the group
/// itself allows ([`rows::outside_project`]): like those members, it
/// opens only once a project is picked.
fn reach(schema: &Schema, level: &Level, path: &str) -> Reach {
    if rows::outside_project(schema, level, path) {
        return Reach::Choose {
            why: words::ONLY_PROJECT,
            eligible: Eligible {
                everywhere: false,
                workspace: false,
                project: true,
            },
        };
    }
    let can = |level: &Level| editing::allowed_field(schema, level, path).is_some();
    if can(level) {
        return Reach::Here;
    }
    let eligible = Eligible {
        everywhere: can(&Level::User),
        workspace: can(&Level::Workspace(String::new())),
        project: can(&Level::Project(String::new())),
    };
    match (eligible.everywhere, eligible.workspace, eligible.project) {
        (false, false, false) => Reach::Nowhere(words::NOT_HERE_YET),
        (true, false, false) => Reach::Everywhere,
        _ => Reach::Choose {
            why: rows::change_at(schema, level, path).unwrap_or(words::NOT_HERE_YET),
            eligible,
        },
    }
}

/// A few words about a setting's value that show nothing the person
/// stored: a switch's state, the name of a choice its schema declares, a
/// number, or how many items or keys it holds. None for anything else
/// (text, paths, keys to secrets, raw JSON), and for a value not read.
fn summary(field: &Field, value: Option<&Value>) -> Option<String> {
    let value = value?;
    match forms::form(field, Position::Row) {
        Form::Scalar(Scalar::Switch) => value
            .as_bool()
            .map(|on| if on { "On" } else { "Off" }.to_owned()),
        Form::Scalar(Scalar::Menu) => field
            .choices
            .contains(value)
            .then(|| rows::choice_label(field, value)),
        Form::Scalar(Scalar::Number) => value.is_number().then(|| rows::number_text(value)),
        Form::List(_) => value.as_array().map(|items| {
            if items.is_empty() {
                words::EMPTY_MAP.to_owned()
            } else {
                words::counted(items.len(), words::ITEMS)
            }
        }),
        Form::Map(_) => value
            .is_object()
            .then(|| rows::count_summary(field, Some(value))),
        _ => None,
    }
}
