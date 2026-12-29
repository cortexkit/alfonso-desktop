//! The AI Model Routing module's settings, drawn with the same controls and
//! reviewed by the same review as every other module's: which module is
//! the routing provider, the account fallback only a provider's own setting
//! may allow, the order of the Routing page, the names of its tasks, and
//! what an allow or block list comes to once the lists around it count.
//!
//! The provider is the one module the catalog shows running, verified and
//! alone in declaring `routing/v1` ([`ModuleNames::routing`]). A module's
//! label never says which module routes.

use serde_json::Value;

use super::depth::Depth;
use super::editing::{Draft, DraftForms, ListEdit, covers};
use super::{Section, label_of};
use crate::wire::health::ModuleNames;
use crate::wire::settings::{Edit, EditAction, Field, Schema};

pub mod accounts;
pub mod order_words;

/// The switch an older Routing schema has for pay-per-token fallback on
/// every provider at once. Only a provider's own switch,
/// `/providers/<id>/accounts/metered_fallback`, may allow it now.
pub const GLOBAL_FALLBACK: &str = "/accounts/metered_fallback";

/// What routing makes of one module, as the catalog read last says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Role {
    /// The module is the routing provider: its page is the Routing page.
    provider: bool,
    /// Some module is the routing provider now. While none is (before the
    /// first catalog read, while the catalog changes, or while none or two
    /// claim the role), every module keeps its global fallback read-only.
    resolved: bool,
    /// The module declares `routing/v1` in the catalog read last.
    declares: bool,
}

impl Role {
    pub fn of(names: &ModuleNames, module: &str) -> Self {
        Self::given(names.routing(), names, module)
    }

    /// The role `module` is drawn in, which stays while the modules are
    /// listed again. What a press may do goes by [`Self::of`].
    pub fn drawn(names: &ModuleNames, module: &str) -> Self {
        Self::given(names.routing_drawn(), names, module)
    }

    fn given(provider: Option<&str>, names: &ModuleNames, module: &str) -> Self {
        Self {
            provider: provider == Some(module),
            resolved: provider.is_some(),
            declares: names.declares_routing(module),
        }
    }

    /// Whether the module's page is the Routing page.
    pub fn page(self) -> bool {
        self.provider
    }

    /// Whether the module's settings are routing's: it is the provider, or
    /// it declares the role without holding it.
    pub fn routing(self) -> bool {
        self.provider || self.declares
    }

    /// Whether [`GLOBAL_FALLBACK`] stays read-only in this module: always
    /// in routing's settings, and in every module while no provider is
    /// known, since nothing then says which module routes.
    pub fn guards_fallback(self) -> bool {
        self.routing() || !self.resolved
    }
}

/// Why `action` on `path` can't be made in a module of `role`, whose own
/// layer at the level edited holds `layer`; None when it can. The global
/// fallback is never set. The provider alone may remove it, as a reviewed
/// change. A change to a parent object (`/accounts`, or the whole document)
/// may change the fallback's sibling settings, but not the fallback.
pub fn refusal(
    role: Role,
    layer: Option<&Value>,
    path: &str,
    action: &EditAction,
) -> Option<&'static str> {
    if !role.guards_fallback() {
        return None;
    }
    if covers(GLOBAL_FALLBACK, path) {
        return match action {
            EditAction::Remove if role.provider && path == GLOBAL_FALLBACK => None,
            _ => Some(FALLBACK_READ_ONLY),
        };
    }
    if !covers(path, GLOBAL_FALLBACK) {
        return None;
    }
    let stored = layer.and_then(|doc| doc.pointer(GLOBAL_FALLBACK));
    let after = match action {
        EditAction::Set(value) => value.pointer(&GLOBAL_FALLBACK[path.len()..]),
        EditAction::Remove => None,
    };
    (after != stored).then_some(FALLBACK_READ_ONLY)
}

/// Why `edits` can't go into a plan for a module of `role`: the first one
/// [`refusal`] refuses. A draft keeps an edit made before the provider
/// changed, but it is never planned while it is refused.
pub fn plan_refusal(role: Role, layer: Option<&Value>, edits: &[Edit]) -> Option<&'static str> {
    edits
        .iter()
        .find_map(|edit| refusal(role, layer, &edit.path, &edit.action))
}

/// Whether the person can't change the control for `path` at all in a
/// module of `role`: the global fallback, which no control may set. Its
/// provider removes it from the Routing page's note instead.
pub fn locked(role: Role, path: &str) -> bool {
    role.guards_fallback() && covers(GLOBAL_FALLBACK, path)
}

/// The global fallback the provider's own layer still stores, when it
/// isn't the declared default: the Routing page names it in a note,
/// read-only, with a reviewed Remove. With no declared default every
/// stored value counts, as nothing says what it would return to.
pub fn stored_fallback(schema: &Schema, layer: Option<&Value>) -> Option<Value> {
    let stored = layer?.pointer(GLOBAL_FALLBACK)?;
    let default = super::editing::known_field(schema, GLOBAL_FALLBACK)
        .and_then(|field| field.default.as_ref());
    (Some(stored) != default).then(|| stored.clone())
}

/// The read-only reason beside the global fallback.
pub const FALLBACK_READ_ONLY: &str = "Only each provider's own setting can allow pay-per-token fallback, so this can't be changed here.";

/// The note on the Routing page while the global fallback is still stored.
/// It names the stored value without saying it allows anything: the value
/// may be off, and a schema may no longer read it.
pub fn fallback_note(value: &str) -> String {
    format!(
        "Older pay-per-token setting for all providers: {value}. Choose this separately for each provider under Providers."
    )
}

/// What the note says once the person's draft removes the older setting.
pub const FALLBACK_REMOVED_IN_DRAFT: &str =
    "Your draft removes it. Review the draft to apply the change.";

/// Why a draft holding a change to the global fallback can't be reviewed
/// now: no control may set it, and only the routing provider, while it is
/// known, may remove it.
pub const FALLBACK_HELD: &str = "This draft changes pay-per-token fallback for all providers, which can't be reviewed now. Only the routing provider can remove that setting, while it is running. Discard the draft to change anything else.";

/// The note's button, and its spoken label.
pub const FALLBACK_REMOVE: &str = "Remove";
pub const FALLBACK_REMOVE_LABEL: &str = "Remove the older pay-per-token setting for all providers";

/// Account settings whose values are a closed set of choices. Where the
/// schema lists no choices for one, the Routing page shows it without a
/// control rather than as free text.
fn account_choice(path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    let tail = match segments.as_slice() {
        ["accounts", tail] | ["providers", _, "accounts", tail] => *tail,
        _ => return false,
    };
    matches!(tail, "strategy" | "ordered")
}

/// Whether `field` at `path` is one of routing's account choices for which
/// the module lists no choices: it is shown read-only, never as text.
pub fn unlisted_choices(role: Role, field: &Field, path: &str) -> bool {
    role.routing() && account_choice(path) && field.choices.is_empty()
}

/// Why an account choice without listed choices can't be changed here.
pub fn unlisted_choices_reason(module: &str) -> String {
    format!("{module} doesn't list the choices for this setting, so it can't be changed here.")
}

/// The pointer of the setting `field` follows while it isn't set, as its
/// module declares with `x-ck-inherits`. None when the schema declares
/// none: an unset setting is never given a value of its own.
pub fn inherits(field: &Field) -> Option<&str> {
    field
        .annotations
        .get("x-ck-inherits")?
        .as_str()
        .filter(|target| target.starts_with('/'))
}

/// The line under an unset setting that follows another: the setting it
/// follows and that setting's value, as the row would write it.
pub fn follows(title: &str, value: &str) -> String {
    format!("Not set here, so it follows {title}: {value}.")
}

/// The preferred account order every provider uses unless it sets its own.
pub const ORDER: &str = "/accounts/order";

/// Which preferred account order a pointer is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderPath {
    /// [`ORDER`], the order every provider follows.
    Global,
    /// `/providers/<id>/accounts/order`: one provider's own order, which
    /// follows [`ORDER`] while it isn't set. The id is the provider's exact
    /// key, unescaped from the pointer.
    Provider(String),
}

/// The pointer of `provider`'s own preferred account order.
pub fn provider_order(provider: &str) -> String {
    format!("/providers/{}/accounts/order", escape(provider))
}

/// Keep the provider escaped for sibling settings. Only a request for the
/// provider's account list needs its original id.
fn provider_segment(level: &str) -> Option<&str> {
    let id = level
        .strip_prefix("/providers/")?
        .strip_suffix("/accounts")?;
    (!id.contains('/') && !id.trim().is_empty()).then_some(id)
}

/// Which preferred account order `path` is; None for any other setting.
pub fn order_path(path: &str) -> Option<OrderPath> {
    if path == ORDER {
        return Some(OrderPath::Global);
    }
    let provider = provider_segment(path.strip_suffix("/order")?)?;
    Some(OrderPath::Provider(unescape(provider)))
}

/// How a preferred account order is drawn and changed in a module, by the
/// first of these that holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderRule {
    /// The module's page is the Routing page: accounts are added from the
    /// accounts Routing lists, never typed, and rows move and go.
    Picker,
    /// The module declares routing without being its provider now (two
    /// modules claim it, or the provider stopped): the order is shown and
    /// never changed.
    ReadOnly,
    /// Any other module, any other setting, and every module while no
    /// catalog has been read: the list is edited like any other list.
    Generic,
}

/// The rule for the setting at `path` in a module of `role`.
pub fn order_rule(role: Role, path: &str) -> OrderRule {
    if order_path(path).is_none() || !role.routing() {
        OrderRule::Generic
    } else if role.page() {
        OrderRule::Picker
    } else {
        OrderRule::ReadOnly
    }
}

/// What a preferred account order holds at the level shown, the person's
/// changes counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stored {
    /// Not set.
    Unset,
    /// The account ids exactly as stored, duplicates and blanks included.
    Ids(Vec<String>),
    /// Not a list of text, or a list with an item the person is still
    /// typing or that still waits for its first value. Such a list is
    /// never changed by the account order's controls.
    Unreadable,
}

impl Stored {
    /// What `value` holds; `unfinished` says whether an item of the list
    /// is still being typed or still waits (see [`Draft::list_unfinished`]).
    pub fn of(value: Option<&Value>, unfinished: bool) -> Self {
        let Some(value) = value else {
            return if unfinished {
                Self::Unreadable
            } else {
                Self::Unset
            };
        };
        let ids = value.as_array().and_then(|items| {
            items
                .iter()
                .map(|item| item.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        });
        match ids {
            Some(ids) if !unfinished => Self::Ids(ids),
            _ => Self::Unreadable,
        }
    }
}

/// A preferred account order as the page shows it: its own value, and for
/// a provider the order it follows while its own isn't set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderView {
    pub own: Stored,
    /// [`ORDER`] for a provider's order; None for [`ORDER`] itself.
    pub inherited: Option<Stored>,
}

impl OrderView {
    /// The order at `path`, with `value_of` giving each setting's value at
    /// the level shown with the person's changes in it, and `draft` the
    /// draft those changes are in. None for any other setting.
    pub fn of(
        path: &str,
        value_of: &dyn Fn(&str) -> Option<Value>,
        draft: Option<&Draft>,
    ) -> Option<Self> {
        let stored = |at: &str| {
            Stored::of(
                value_of(at).as_ref(),
                draft.is_some_and(|draft| draft.list_unfinished(at)),
            )
        };
        let inherited = match order_path(path)? {
            OrderPath::Global => None,
            OrderPath::Provider(_) => Some(stored(ORDER)),
        };
        Some(Self {
            own: stored(path),
            inherited,
        })
    }

    /// The list the rows show: the own value, or while a provider sets none
    /// the order it follows.
    pub fn shown(&self) -> &Stored {
        match (&self.own, &self.inherited) {
            (Stored::Unset, Some(inherited)) => inherited,
            (own, _) => own,
        }
    }

    /// Whether the rows shown can be changed at all: a list that can't be
    /// read, its own or the one a provider follows, is left as it is.
    pub fn readable(&self) -> bool {
        *self.shown() != Stored::Unreadable
    }

    /// The ids of the own list; empty while it isn't set. A provider's
    /// first account starts from this empty list, never from a copy of
    /// the order it follows.
    fn own_ids(&self) -> Option<&[String]> {
        match &self.own {
            Stored::Unset => Some(&[]),
            Stored::Ids(ids) => Some(ids),
            Stored::Unreadable => None,
        }
    }
}

/// The view of the order at `path` that `forms` previews now.
fn order_view(forms: &DraftForms<'_>, path: &str) -> Option<OrderView> {
    OrderView::of(path, &|at| forms.preview(at), Some(forms.draft()))
}

/// Makes `edit` to the preferred account order at `path` in a module of
/// `role`, as [`DraftForms::list_edit`] would; false when it is refused.
///
/// In any module the order isn't routing's in, it is any other list. In a
/// routing module that isn't the provider, or while the rows shown can't
/// be read, nothing changes. On the Routing page an account is only added
/// as the exact id picked from the accounts Routing lists: once, never
/// blank, and never an id the own list already holds. Rows move and go,
/// and the ids already stored, duplicates and blanks included, stay as
/// they are until the person moves or removes them. No blank item is ever
/// added to be typed into, as nothing here may be typed.
pub fn order_edit(forms: &mut DraftForms<'_>, role: Role, path: &str, edit: ListEdit<'_>) -> bool {
    match order_rule(role, path) {
        OrderRule::Generic => return forms.list_edit(path, edit),
        OrderRule::ReadOnly => return false,
        OrderRule::Picker => {}
    }
    let Some(view) = order_view(forms, path).filter(OrderView::readable) else {
        return false;
    };
    let Some(own) = view.own_ids() else {
        return false;
    };
    let allowed = match &edit {
        ListEdit::Append(Value::String(id)) => {
            !id.trim().is_empty() && !own.iter().any(|held| held == id)
        }
        // A move to where the row already stands would still mark the
        // draft changed, with nothing changed.
        ListEdit::Move { from, to } => from != to && *from < own.len() && *to < own.len(),
        ListEdit::Remove(at) => *at < own.len(),
        _ => false,
    };
    allowed && forms.list_edit(path, edit)
}

/// Takes out a provider's own preferred account order ("Use default
/// order"), so it follows [`ORDER`] again; false when it is refused. Only
/// on the Routing page, and only while the provider has an own order that
/// can be read. The draft then holds a Remove of the saved order, or no
/// edit at all over an order that was never saved; inside a change that
/// sets the whole provider, only the order is taken out of it.
pub fn order_reset(forms: &mut DraftForms<'_>, role: Role, path: &str) -> bool {
    if order_rule(role, path) != OrderRule::Picker
        || !matches!(order_path(path), Some(OrderPath::Provider(_)))
        || !order_view(forms, path).is_some_and(|view| matches!(view.own, Stored::Ids(_)))
    {
        return false;
    }
    forms.stage(path, EditAction::Remove)
}

/// The Routing page's titles for its parts, by pointer.
pub fn title(path: &str) -> Option<&'static str> {
    Some(match path {
        "/consumers" => "Tasks",
        "/providers" => "Providers",
        "/models" => "Models",
        "/runners" => "Runners",
        "/concurrency" => "Limits",
        _ => return None,
    })
}

/// The heading over the Routing page's tasks, providers, models and
/// runners, and the rest of its loose settings after them.
pub const RULES_HEADING: &str = "Rules by task, provider or model";

/// The Routing page's order of the rows a page of loose settings starts
/// with, before the rest in the module's own order.
const FIRST_ROWS: [&str; 4] = ["/consumers", "/providers", "/models", "/runners"];

/// The account defaults' first rows: how an account is chosen, then the
/// order that breaks its ties, which only makes sense after it.
const FIRST_ACCOUNT_ROWS: [&str; 2] = ["/accounts/strategy", ORDER];

/// Lays out the Routing page's sections: the account defaults first, led by
/// account selection and the preferred order, then the tasks, providers,
/// models and runners, then the limits, then every other section in the
/// module's own order, Expert ones included. No
/// setting is dropped, and each section keeps its key, so the depth
/// switch, folds and presses find it as on any module's page.
pub fn arrange(sections: &mut [Section<'_>]) {
    let rank = |section: &Section<'_>| match section.key.as_str() {
        "/accounts" => 0,
        "" => 1,
        "/concurrency" => 2,
        _ => 3,
    };
    sections.sort_by_key(rank);
    for section in sections.iter_mut() {
        if section.key.is_empty() {
            section.title = RULES_HEADING.into();
            lead_with(&mut section.fields, &FIRST_ROWS);
        } else if section.key == "/accounts" {
            lead_with(&mut section.fields, &FIRST_ACCOUNT_ROWS);
        } else if let Some(title) = title(&section.key) {
            section.title = title.into();
        }
    }
}

/// Puts the rows named in `first` at the top of `fields`, in that order,
/// and keeps the rest in the order they came in.
fn lead_with<F: std::borrow::Borrow<Field>>(fields: &mut [F], first: &[&str]) {
    fields.sort_by_key(|field| {
        first
            .iter()
            .position(|pointer| *pointer == field.borrow().pointer)
            .unwrap_or(first.len())
    });
}

/// The title of the row for `field` on the Routing page.
pub fn row_title(field: &Field) -> String {
    title(&field.pointer).map_or_else(|| label_of(field), str::to_owned)
}

/// Whether the Routing page at `at` offers its links to the rules the
/// Simple page leaves out, and to Spending.
pub fn links(at: Depth) -> bool {
    at == Depth::Simple
}

/// The Simple page's section of links.
pub const LINKS_HEADING: &str = "Model choices";
pub const RULES_LINK: &str = "Rules for specific tasks, providers and models";
pub const RULES_LINK_ABOUT: &str = "See account order, paid fallback and model access.";
pub const RULES_LINK_ACTION: &str = "Show Advanced";
pub const SPENDING_LINK: &str = "Spending";
pub const SPENDING_LINK_ABOUT: &str = "Set limits for paid requests or check recent charges.";
pub const SPENDING_LINK_ACTION: &str = "Open Spending";

/// The name of a task routing serves, for the few whose names are known.
/// Every other task keeps its exact dotted name.
pub fn task_name(id: &str) -> Option<&'static str> {
    match id {
        "prefrontal.mason" => Some("Delegated work"),
        "prefrontal.sidekick" => Some("Research"),
        _ => None,
    }
}

/// A task as a line names it: its known name with its exact id, or the id.
pub fn task_label(id: &str) -> String {
    task_name(id).map_or_else(|| id.to_owned(), |name| format!("{name} ({id})"))
}

/// Which list a rule is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    /// `only_for`: the tasks that may use a provider or a model.
    AllowedTasks,
    /// `not_for`: the tasks that may not.
    BlockedTasks,
    /// A provider's `models`: the models it may serve.
    AllowedModels,
}

/// What a list holds at its own place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Local {
    /// Not set here.
    Unset,
    /// Set here to an empty list.
    Empty,
    Names(Vec<String>),
}

/// What a list comes to once the list it would follow counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// No task is limited, or every model the provider offers is allowed.
    Every,
    /// No task or model. For a block list: none is blocked.
    Nothing,
    Only(Vec<String>),
    /// The list it follows couldn't be read.
    Unknown,
}

/// A provider's or a model's allow or block list: what it holds at its
/// own place, what it comes to, and what it would come to taken out.
///
/// Routing resolves `only_for` and `not_for` each on its own, by
/// replacement: the provider's list first, then each model key that is a
/// whole-segment prefix of the route key, shortest first. A place with no
/// list of its own, or whose list a reviewed Remove takes out, follows the
/// nearest shorter model key that sets the same list, else its provider.
/// An explicit empty list allows no task (`only_for`) or clears every
/// inherited exclusion (`not_for`); a nonempty one replaces the inherited
/// list. Keys match exactly: no case folding, trimming or aliases.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRule {
    pub kind: ListKind,
    /// The provider's exact id: the provider itself, or the model's.
    pub provider: String,
    /// Whether the list is a model's, under its provider's.
    pub at_model: bool,
    pub local: Local,
    pub effect: Reach,
    /// The rule a model's list follows while it has none of its own: the
    /// nearest shorter model key that sets the same list, else the
    /// provider, by its exact key. None for a provider's own list.
    pub inherited_from: Option<String>,
    /// What the list comes to once this place's own list is taken out;
    /// None while nothing is set here.
    pub without: Option<Reach>,
}

/// The rule of the list at `path`, with `value_of` giving each setting's
/// value at the level shown, the person's changes counted. None for any
/// other setting, and for a list whose value isn't a list of names.
pub fn list_rule(path: &str, value_of: &dyn Fn(&str) -> Option<Value>) -> Option<ListRule> {
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    let (provider, route, name) = match segments.as_slice() {
        ["providers", provider, name] => (unescape(provider), None, *name),
        ["models", model, name] => {
            let model = unescape(model);
            (model.split_once('/')?.0.to_owned(), Some(model), *name)
        }
        _ => return None,
    };
    let at_model = route.is_some();
    let kind = match (name, at_model) {
        ("only_for", _) => ListKind::AllowedTasks,
        ("not_for", _) => ListKind::BlockedTasks,
        ("models", false) => ListKind::AllowedModels,
        _ => return None,
    };
    let local = local(value_of(path).as_ref())?;
    let (inherited_from, above) = match &route {
        Some(route) => {
            let (from, list) = inherited(&provider, route, name, value_of);
            (Some(from), own_reach(kind, list.as_ref()))
        }
        None => (None, own_reach(kind, Some(&Local::Unset))),
    };
    let effect = match &local {
        Local::Unset => above.clone(),
        _ => own_reach(kind, Some(&local)),
    };
    Some(ListRule {
        kind,
        provider,
        at_model,
        inherited_from,
        without: (local != Local::Unset).then_some(above),
        local,
        effect,
    })
}

/// The list the route key `route` follows for `name` while it has none of
/// its own, and whose it is: the nearest model key that is a shorter
/// whole-segment prefix of `route` and sets `name`, else the provider's.
/// The list is None when it isn't a list of names, so the result is
/// unknown, and Unset when nothing sets it.
fn inherited(
    provider: &str,
    route: &str,
    name: &str,
    value_of: &dyn Fn(&str) -> Option<Value>,
) -> (String, Option<Local>) {
    let shorter = route
        .match_indices('/')
        .map(|(cut, _)| &route[..cut])
        .collect::<Vec<_>>();
    for key in shorter.into_iter().rev() {
        if let Some(value) = value_of(&format!("/models/{}/{name}", escape(key))) {
            return (key.to_owned(), local(Some(&value)));
        }
    }
    let broader = value_of(&format!("/providers/{}/{name}", escape(provider)));
    (provider.to_owned(), local(broader.as_ref()))
}

fn local(value: Option<&Value>) -> Option<Local> {
    let Some(value) = value else {
        return Some(Local::Unset);
    };
    let names = value
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    Some(if names.is_empty() {
        Local::Empty
    } else {
        Local::Names(names)
    })
}

/// What a list comes to on its own: absent, an allow list limits no task
/// and allows every model the provider offers, and a block list blocks
/// none; empty, an allow list allows none, even one asked for by name, and
/// a block list blocks none.
fn own_reach(kind: ListKind, local: Option<&Local>) -> Reach {
    let Some(local) = local else {
        return Reach::Unknown;
    };
    match (kind, local) {
        (ListKind::BlockedTasks, Local::Unset | Local::Empty) => Reach::Nothing,
        (_, Local::Unset) => Reach::Every,
        (_, Local::Empty) => Reach::Nothing,
        (_, Local::Names(names)) => Reach::Only(names.clone()),
    }
}

impl ListRule {
    /// What the list holds at its own place, in the person's words: for a
    /// model with none, the rule it follows instead.
    pub fn local_words(&self) -> String {
        match &self.local {
            Local::Unset if self.at_model => format!(
                "Not set for this model, so the {} rule applies.",
                self.source()
            ),
            Local::Unset => "Not set.".into(),
            Local::Empty => "Set to an empty list.".into(),
            Local::Names(names) => format!("Set to {}.", self.count(names.len())),
        }
    }

    /// What the list does, in the person's words. A list of tasks says only
    /// what it allows or blocks itself: the other list can still exclude a
    /// task this one allows.
    pub fn effect_words(&self) -> String {
        if self.kind == ListKind::AllowedModels {
            return format!("In effect: {}", self.model_words(&self.effect));
        }
        match self.task_words(&self.effect) {
            Some(does) => format!("This list {does}."),
            None => format!(
                "This list's effect is unknown: the {} rule couldn't be read.",
                self.source()
            ),
        }
    }

    /// What taking this place's list out would leave, while one is set:
    /// for a model, the rule it follows then and what that rule does.
    pub fn without_words(&self) -> Option<String> {
        let without = self.without.as_ref()?;
        if self.kind == ListKind::AllowedModels {
            return Some(format!("Without this list: {}", self.model_words(without)));
        }
        let does = self.task_words(without);
        Some(match (&self.inherited_from, does) {
            (Some(from), Some(does)) => {
                format!("Without this list, the {from} rule applies: it {does}.")
            }
            (Some(from), None) => {
                format!("Without this list, the {from} rule applies, but it couldn't be read.")
            }
            (None, Some(does)) => format!("Without this list, it {does}."),
            // A provider's list taken out leaves no list, which is never
            // unread.
            (None, None) => "Without this list, it limits no tasks.".into(),
        })
    }

    /// The rule a model's list follows, else the provider.
    fn source(&self) -> &str {
        self.inherited_from.as_deref().unwrap_or(&self.provider)
    }

    fn count(&self, n: usize) -> String {
        let noun = match (self.kind, n) {
            (ListKind::AllowedModels, 1) => "model",
            (ListKind::AllowedModels, _) => "models",
            (_, 1) => "task",
            _ => "tasks",
        };
        format!("{n} {noun}")
    }

    fn names(&self, names: &[String]) -> String {
        if names.len() > 3 {
            return self.count(names.len());
        }
        let label = |name: &String| match self.kind {
            ListKind::AllowedModels => name.clone(),
            _ => task_label(name),
        };
        names.iter().map(label).collect::<Vec<_>>().join(", ")
    }

    /// What a list of tasks that comes to `reach` does; None when that
    /// isn't known.
    fn task_words(&self, reach: &Reach) -> Option<String> {
        Some(match (self.kind, reach) {
            (_, Reach::Unknown) => return None,
            (ListKind::BlockedTasks, Reach::Every | Reach::Nothing) => "blocks no tasks".into(),
            (ListKind::BlockedTasks, Reach::Only(names)) => format!("blocks {}", self.names(names)),
            (_, Reach::Every) => "limits no tasks".into(),
            (_, Reach::Nothing) => "allows no task, even one that asks for it by name".into(),
            (_, Reach::Only(names)) => format!("allows only {}", self.names(names)),
        })
    }

    fn model_words(&self, reach: &Reach) -> String {
        match reach {
            Reach::Unknown => "unknown.".into(),
            Reach::Every => "every model the provider offers.".into(),
            Reach::Nothing => "no model.".into(),
            Reach::Only(names) => format!("only {}.", self.names(names)),
        }
    }
}

fn unescape(segment: &str) -> String {
    segment.replace("~1", "/").replace("~0", "~")
}

fn escape(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod order_tests;
