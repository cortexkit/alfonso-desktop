//! The Routing page's own parts, over the same rows, controls and review as
//! every module's page: the note on an older pay-per-token setting for all
//! providers, the Simple page's links, task names, what a provider's or a
//! model's list comes to, and the guard that keeps the global fallback out
//! of every draft and plan. Which module routes, and what each rule says,
//! is core's ([`rules`]).

use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::routing::{
    self as rules, OrderRule, OrderView, Role,
    order_words::{self, Direction, Selection},
};
use alfonso_core::panes::settings::state::SettingsState;
use alfonso_core::panes::settings::{self as settings_rules, editing, rows};
use alfonso_core::wire::settings::{DraftKey, DraftPart, Edit, EditAction, Field, Level, Schema};
use rune::{El, Tx, col, row};
use serde_json::Value;

use super::{Edge, fields, frame, go, key_for, pick_depth, views};
use crate::source::settings_reads::Driver;
use crate::state::{App, Which};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{LABEL, S2, S8, S12, S16, SETTINGS_ROW_MIN, TEXT};

/// What routing makes of `module` now, which a press goes by.
pub(super) fn role(s: &App, module: &str) -> Role {
    Role::of(&s.data.module_names, module)
}

/// What `module` is drawn as. The page stands as it was while the modules
/// are listed again, which happens each time one of them starts or stops.
fn drawn_role(s: &App, module: &str) -> Role {
    Role::drawn(&s.data.module_names, module)
}

/// Whether `key`'s module page is drawn as the Routing page.
pub(super) fn page(s: &App, key: &DraftKey) -> bool {
    key.part == DraftPart::Module && drawn_role(s, &key.module_id).page()
}

/// `key`'s own layer at its level, as the level was read last.
fn layer<'a>(s: &'a App, key: &DraftKey) -> Option<&'a Value> {
    Driver::level_reads(&s.data)
        .shown(&s.data.settings, key)
        .and_then(|shown| key.level.document(shown))
}

/// Whether the person may change the control for `path` in `key`'s draft
/// as far as routing goes: not the global fallback, and not an account
/// choice whose choices the module doesn't list.
pub(super) fn changeable(s: &App, key: &DraftKey, schema: &Schema, path: &str) -> bool {
    why_fixed(s, key, schema, path).is_none()
}

/// Why the control for `path` can't be changed here for routing's sake.
pub(super) fn why_fixed(s: &App, key: &DraftKey, schema: &Schema, path: &str) -> Option<String> {
    if key.part != DraftPart::Module {
        return None;
    }
    let role = drawn_role(s, &key.module_id);
    if rules::locked(role, path) {
        return Some(rules::FALLBACK_READ_ONLY.into());
    }
    let field = editing::known_field(schema, path)?;
    rules::unlisted_choices(role, field, path)
        .then(|| rules::unlisted_choices_reason(&module_title(s, &key.module_id)))
}

fn module_title(s: &App, module: &str) -> String {
    settings_rules::module_row(&s.data.settings, module).map_or_else(
        || module.to_owned(),
        |row| settings_rules::module_title(row, &s.data.module_names),
    )
}

/// Whether a change to `key`'s draft, which held `before` and holds what
/// `state` has now, touched an edit routing refuses: it brought one in, or
/// it dropped one the draft held. A press may do neither. An edit the
/// draft held before stays, kept out of review instead ([`plan_hold`]), so
/// it never stops an independent edit beside it; only Discard drops it.
pub(super) fn changes_refused(
    state: &SettingsState,
    key: &DraftKey,
    role: Role,
    before: &[Edit],
) -> bool {
    if key.part != DraftPart::Module {
        return false;
    }
    let layer = state
        .show_pairs
        .get(key)
        .and_then(|pair| key.level.document(&pair.shown));
    let after = state.drafts.get(key).map_or(&[][..], |draft| draft.held());
    let refused = |edit: &Edit| rules::refusal(role, layer, &edit.path, &edit.action).is_some();
    let added = after
        .iter()
        .any(|edit| !before.contains(edit) && refused(edit));
    let dropped = before
        .iter()
        .any(|edit| !after.contains(edit) && refused(edit));
    added || dropped
}

/// Why `key`'s draft can't be reviewed now for routing's sake: it holds a
/// change to the global fallback that routing refuses at the moment.
pub(super) fn plan_hold(s: &App, key: &DraftKey) -> Option<&'static str> {
    if key.part != DraftPart::Module {
        return None;
    }
    let draft = s.data.settings.drafts.get(key)?;
    rules::plan_refusal(role(s, &key.module_id), layer(s, key), draft.held())
        .map(|_| rules::FALLBACK_HELD)
}

/// The title of `field`'s row on `key`'s page.
pub(super) fn row_title(s: &App, key: &DraftKey, field: &Field) -> String {
    if page(s, key) {
        rules::row_title(field)
    } else {
        settings_rules::label_of(field)
    }
}

/// The title of the page of the setting at `path` in `module`.
pub(super) fn page_title(s: &App, module: &str, path: &str, field: &Field) -> String {
    match rules::title(path) {
        Some(title) if drawn_role(s, module).page() => title.to_owned(),
        _ => settings_rules::label_of(field),
    }
}

/// The older global fallback the Routing page names, as its row would write
/// the value: only at Everywhere, where the provider's own layer holds it.
pub(super) fn stored_fallback(s: &App, key: &DraftKey, schema: &Schema) -> Option<String> {
    if !page(s, key) || key.level != Level::User {
        return None;
    }
    let value = rules::stored_fallback(schema, layer(s, key))?;
    Some(match editing::known_field(schema, rules::GLOBAL_FALLBACK) {
        Some(field) => rows::spoken_value(field, Some(&value)),
        None => rows::readable(&value),
    })
}

/// The Routing page's note on the older fallback still stored, with the
/// reviewed Remove that takes it out. Once the draft removes it, the note
/// says so in place of the button.
pub(super) fn fallback_note(s: &App, pane: u64, key: &DraftKey, value: &str) -> El {
    let p = &s.palette;
    let draft = s.data.settings.drafts.get(key);
    let removing = draft.and_then(|draft| draft.change_at(rules::GLOBAL_FALLBACK))
        == Some(&EditAction::Remove);
    let removable = s
        .data
        .settings
        .schemas
        .get(&key.module_id)
        .is_some_and(|schema| {
            schema.as_ref().is_ok_and(|schema| {
                editing::allowed_field(schema, &key.level, rules::GLOBAL_FALLBACK).is_some()
            })
        });
    let words = rules::fallback_note(value);
    let action = if removing {
        Some(
            super::toolbar::styled(rules::FALLBACK_REMOVED_IN_DRAFT, TEXT, p.ink_2)
                .min_w(0.)
                .wrap(),
        )
    } else {
        removable.then(|| {
            let target = fields::target(s, key, rules::GLOBAL_FALLBACK);
            row().min_w(0.).child(fields::activate(
                fields::command(
                    p,
                    rules::FALLBACK_REMOVE,
                    Weight::Plain,
                    Size::Compact,
                    true,
                )
                .label(rules::FALLBACK_REMOVE_LABEL),
                fallback_key(pane),
                move |s: &mut App, tx| remove_fallback(s, tx.window_key(), &target),
            ))
        })
    };
    col()
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S12)
        .gap(S8)
        .no_scroll_anchor()
        .radius(super::pages::CARD_RADIUS)
        .fill(p.sheet_2)
        .role("note")
        .label(&words)
        .child(
            super::toolbar::styled(&words, TEXT, p.ink_2)
                .min_w(0.)
                .wrap(),
        )
        .children(action)
}

/// The key of the note's Remove.
pub(super) fn fallback_key(pane: u64) -> String {
    format!("settings-routing-fallback-{pane}")
}

/// The note's Remove: it stages the removal in the provider's draft at
/// Everywhere, reviewed like any change. Only while the window still shows
/// the note it was pressed on, over the same schema and draft.
fn remove_fallback(s: &mut App, which: impl Which, target: &editing::Target) {
    let round = Driver::level_review(&s.data).round(&target.key);
    let still = s.windows.has(which)
        && target.holds(&s.data.settings, round)
        && key_for(s, which).as_ref() == Some(&target.key)
        && matches!(&views(s, which).page, settings_rules::Page::Module(id) if *id == target.key.module_id)
        && s.data
            .settings
            .schemas
            .get(&target.key.module_id)
            .and_then(|schema| schema.as_ref().ok())
            .is_some_and(|schema| stored_fallback(s, &target.key, schema).is_some());
    if still {
        super::change(s, which, &target.key, |forms| {
            let staged = forms.stage(rules::GLOBAL_FALLBACK, EditAction::Remove);
            (staged, staged)
        });
    }
}

/// One of the Simple Routing page's links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Link {
    /// To the rules for tasks, providers and models the Simple page leaves
    /// out: it moves the switch to Advanced.
    Rules,
    /// To Spending.
    Spending,
}

impl Link {
    pub(super) const ALL: [Self; 2] = [Self::Rules, Self::Spending];

    /// The link's name among the page's lines.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Rules => "rules",
            Self::Spending => "spending",
        }
    }

    fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Rules => (
                rules::RULES_LINK,
                rules::RULES_LINK_ABOUT,
                rules::RULES_LINK_ACTION,
            ),
            Self::Spending => (
                rules::SPENDING_LINK,
                rules::SPENDING_LINK_ABOUT,
                rules::SPENDING_LINK_ACTION,
            ),
        }
    }
}

/// The key of a link's button.
pub(super) fn link_key(pane: u64, link: Link) -> String {
    format!("settings-routing-{}-{pane}", link.name())
}

/// A link's row on the Simple page's card of links.
pub(super) fn link_row(s: &App, pane: u64, link: Link, edge: Edge) -> El {
    let p = &s.palette;
    let (title, about, action) = link.words();
    let button = fields::activate(
        fields::command(p, action, Weight::Plain, Size::Compact, true)
            .label(format!("{action}: {title}")),
        link_key(pane, link),
        move |s: &mut App, tx: &mut Tx| match link {
            Link::Rules => pick_depth(s, pane, Depth::Advanced, tx),
            Link::Spending => go(s, pane, settings_rules::Page::Spending, tx),
        },
    );
    // A setting's row's room: less in a folded pane.
    let (across, down) = super::row_room(pane);
    frame(
        row()
            .w_full()
            .min_w(0.)
            .min_h(SETTINGS_ROW_MIN)
            .px(across)
            .py(down)
            .gap(S16)
            .center_y()
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .gap(S2)
                    .child(super::toolbar::styled(title, LABEL, p.ink).min_w(0.).wrap())
                    .child(
                        super::toolbar::styled(about, TEXT, p.ink_3)
                            .min_w(0.)
                            .wrap(),
                    ),
            )
            .child(button),
        edge,
        p,
    )
}

/// The lines under a routing list's row: what it holds at its own place,
/// what it does with the list it would follow counted, and what taking it
/// out would leave. None for any other setting.
pub(super) fn list_lines(s: &App, key: &DraftKey, path: &str) -> Vec<String> {
    if key.part != DraftPart::Module || !drawn_role(s, &key.module_id).routing() {
        return Vec::new();
    }
    let Some(level) =
        rows::LevelRows::new(&s.data.settings, Driver::level_reads(&s.data), key, &[])
    else {
        return Vec::new();
    };
    let Some(rule) = rules::list_rule(path, &|at| level.value(at)) else {
        return Vec::new();
    };
    let mut lines = vec![rule.local_words(), rule.effect_words()];
    lines.extend(rule.without_words());
    lines
}

/// The line under an unset setting that follows another, as its schema
/// declares with `x-ck-inherits`: the setting it follows and that
/// setting's value. None while it is set, or while that value isn't read.
pub(super) fn follows_line(
    s: &App,
    key: &DraftKey,
    schema: &Schema,
    field: &Field,
    path: &str,
    tag: Option<&rows::Tag>,
) -> Option<String> {
    if tag != Some(&rows::Tag::NotSet) {
        return None;
    }
    // A routing account order's own caption already says that it uses the
    // default order and what that order holds, without listing its ids.
    if order_rule(s, key, path) != OrderRule::Generic {
        return None;
    }
    let target = rules::inherits(field)?;
    let followed = editing::known_field(schema, target)?;
    let level = rows::LevelRows::new(&s.data.settings, Driver::level_reads(&s.data), key, &[])?;
    let value = level.value(target)?;
    Some(rules::follows(
        &settings_rules::label_of(followed),
        &rows::spoken_value(followed, Some(&value)),
    ))
}

/// How the preferred account order at `path` is drawn and changed in
/// `key`'s draft: with Routing's accounts on the Routing page, read-only
/// in a module that declares routing without providing it, and as any
/// other list everywhere else, including every other setting.
pub(super) fn order_rule(s: &App, key: &DraftKey, path: &str) -> OrderRule {
    if key.part != DraftPart::Module {
        return OrderRule::Generic;
    }
    rules::order_rule(drawn_role(s, &key.module_id), path)
}

/// The preferred account order at `path` as `key`'s page shows it, the
/// person's unapproved changes counted; None for any other setting.
pub(super) fn order_view(s: &App, key: &DraftKey, path: &str) -> Option<OrderView> {
    let level = rows::LevelRows::new(&s.data.settings, Driver::level_reads(&s.data), key, &[])?;
    OrderView::of(path, &|at| level.value(at), s.data.settings.drafts.get(key))
}

/// What the entry row of the order at `path` says in place of a count of
/// its items, while the order is routing's; None where it is any list.
pub(super) fn order_caption(s: &App, key: &DraftKey, path: &str) -> Option<String> {
    if order_rule(s, key, path) == OrderRule::Generic {
        return None;
    }
    order_view(s, key, path).map(|view| order_words::caption(&view))
}

/// What the order at `path` does under the account selection that applies
/// at its level, said on the Routing page in place of the schema's
/// sentence about account ids; None anywhere else.
pub(super) fn order_about(
    s: &App,
    key: &DraftKey,
    schema: &Schema,
    path: &str,
) -> Option<&'static str> {
    if order_rule(s, key, path) != OrderRule::Picker {
        return None;
    }
    let level = rows::LevelRows::new(&s.data.settings, Driver::level_reads(&s.data), key, &[])?;
    // Advanced can open directly, without a read of the Plans tab. An
    // unread page is not an older reply that omitted the capability.
    let keeps_account = s
        .data
        .routing_page
        .draft()
        .page()
        .filter(|_| key.module_id == super::routing_page::module())
        .map(|page| page.ordered_keeps_account);
    order_words::order_about(
        drawn_role(s, &key.module_id),
        schema,
        path,
        keeps_account,
        &|at| level.value(at),
    )
}

/// The direction routing reads the saved account list for `provider`, not
/// the draft. None if the settings haven't arrived or the direction is unknown.
pub(super) fn saved_direction(s: &App, key: &DraftKey, provider: &str) -> Option<Direction> {
    let state = &s.data.settings;
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    let shown = Driver::level_reads(&s.data).shown(state, key)?;
    Selection::at(schema, &rules::provider_order(provider), &|at| {
        shown.value_at(at).cloned()
    })?
    .direction
}

/// The note under the direction setting at `path` on the Routing page
/// while the selection that applies there pays direction no heed.
pub(super) fn direction_note(
    s: &App,
    key: &DraftKey,
    schema: &Schema,
    path: &str,
) -> Option<&'static str> {
    // Only a direction setting can carry the note; core decides which.
    if key.part != DraftPart::Module || !path.ends_with("/ordered") || !page(s, key) {
        return None;
    }
    let level = rows::LevelRows::new(&s.data.settings, Driver::level_reads(&s.data), key, &[])?;
    order_words::direction_note(drawn_role(s, &key.module_id), schema, path, &|at| {
        level.value(at)
    })
}

/// The name a task's entry shows on the Routing page's tasks, where its
/// name is known; its exact id stays beside it.
pub(super) fn task_title(s: &App, key: &DraftKey, path: &str, name: &str) -> Option<&'static str> {
    let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
    (parent == "/consumers" && page(s, key))
        .then(|| rules::task_name(name))
        .flatten()
}
