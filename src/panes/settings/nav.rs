//! The list of Settings pages down the left, with Settings' title over it,
//! and the vault key menu of a key setting's row.

use alfonso_core::panes::settings::{
    self as rules, NavPage, Page, editing, forms, rows, validation, words,
};
use alfonso_core::wire::settings::{DraftKey, DraftPart};
use rune::{Cursor, El, Icon, ScrollSpec, Tx, col, row};

use super::toolbar::styled;
use super::{END, go, line, nav_key, scroll};
use crate::icons;
use crate::menu::{Item, Opened};
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{
    CAPTION, CONTROL_LARGE, HEADING, LABEL, META, RADIUS_CARD, RADIUS_PANEL, S2, S6, S8, S10, S12,
    S16, SETTINGS_BAR_HEIGHT, SETTINGS_LIST_WIDTH, TEXT,
};
use crate::ui::{REGULAR, icon};

/// What stands where a module's glyph goes when its catalog entry names
/// no icon this app has: nothing, so its name lines up with the others
/// without a made-up mark.
pub(super) static NO_GLYPH: Icon = Icon {
    name: "",
    view: 24.,
    body: "",
};

/// The glyph of a page in the list and in the folded list: the icon a
/// module's catalog entry names, or the shared mark of one of Settings'
/// own pages. None for a module whose entry names no icon this app has.
pub(super) fn glyph(s: &App, page: &Page) -> Option<&'static Icon> {
    match page {
        Page::Module(id) | Page::Values(id, _) | Page::Check(id) => {
            // The daemon serves its own settings without registering as a module.
            if id == "daemon" {
                return Some(icons::module_icon(Some("server-cog")));
            }
            let name = rules::displayed_module(&s.data.settings, &s.data.module_names, id)?.icon?;
            // The lookup falls back to a generic mark for a name it doesn't
            // have; only the named icon itself is wanted here.
            Some(icons::module_icon(Some(&name))).filter(|glyph| glyph.name == name)
        }
        Page::Setup => Some(&icons::PACKAGE_CHECK),
        Page::ComputerPermissions => Some(icons::module_icon(Some("laptop-minimal-check"))),
        Page::Updates => Some(updates_glyph()),
        Page::Safety => Some(&icons::SHIELD),
        Page::Approval => Some(&icons::LOCK),
        Page::Spending => Some(&icons::WALLET),
        Page::Appearance => Some(icons::module_icon(Some("palette"))),
        Page::Licenses | Page::License { .. } => Some(&icons::FILE_TEXT),
    }
}

/// The mark of the Updates page, in the list and in the title bar: an
/// arrow up in a circle.
pub(crate) fn updates_glyph() -> &'static Icon {
    icons::module_icon(Some("arrow-up-circle"))
}

/// The list down the left: Settings' title, then Appearance & input and
/// Settings' other own pages, then the modules that have settings, and
/// last, apart from them, Licenses. The list scrolls on its own, under its
/// title. A search leaves it whole, with no page picked while the matches
/// show.
pub(super) fn list(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let shown = super::shown_page(s, s.id());
    let pages = super::nav_pages(s);
    let searching = super::query(s, s.id()).is_some();
    let shown_entry = shown.entry();
    let mut entries: Vec<El> = Vec::new();
    let mut last = None;
    for item in &pages {
        if let Some(title) = item.heading {
            entries.push(caps(title, p));
        }
        let selected = !searching && item.page == shown_entry;
        let entry = entry(s, s.id(), pane, item, selected);
        if item.page == Page::Licenses {
            // It isn't a module, so it stands apart from them, as a heading
            // would but with none, also after what follows the modules below.
            last = Some(col().w_full().min_w(0.).pt(S12).child(entry));
        } else {
            entries.push(entry);
        }
    }
    // Until the modules are read, or when they can't be, the list says so
    // under its heading.
    let problem = if Driver::listing_warming(&s.data) {
        Some(rules::MODULES_READING)
    } else if Driver::listing_in_file(&s.data).is_none() {
        rules::module_list(&s.data.settings)
            .err()
            .filter(|why| *why != rules::MODULES_READING || !Driver::manages_listing(&s.data))
    } else {
        None
    };
    if let Some(why) = problem {
        if !pages.iter().any(|item| item.heading.is_some()) {
            entries.push(caps(rules::MODULES_HEADING, p));
        }
        entries.push(
            line(why, 12., REGULAR, p.ink_3)
                .px(S10)
                .min_w(0.)
                .wrap_anywhere(),
        );
    }
    // While Legacy Magic Context has something not yet imported, or an
    // import runs, the way to the import sheet follows the modules.
    if super::import_listed(s) {
        entries.push(import_entry(s, pane));
    }
    entries.extend(last);
    let title = crate::views::Component::Settings.title();
    col()
        .w(SETTINGS_LIST_WIDTH)
        .min_h(0.)
        .h_full()
        .border_sides([0., 1., 0., 0.], p.rule)
        .border_layout()
        .child(
            row()
                .w_full()
                .h(SETTINGS_BAR_HEIGHT)
                .px(S16)
                .center_y()
                .border_sides([0., 0., 1., 0.], p.rule)
                .border_layout()
                .child(
                    styled(title, HEADING, p.ink)
                        .role("heading")
                        .label(title)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        )
        .child(
            col()
                .key(scroll(pane, "nav"))
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .px(S10)
                        .pt(S8)
                        .pb(END)
                        .gap(S2)
                        .children(entries),
                ),
        )
}

/// "Import from Legacy Magic Context…" after the modules: a press, or Return
/// or Space while it holds the keyboard, opens the import sheet.
fn import_entry(s: &App, pane: u64) -> El {
    let p = &s.palette;
    let words = alfonso_core::panes::import049::OPEN;
    let entry = crate::ui::pressable(
        row()
            .key(format!("settings-nav-{pane}-import049"))
            .role("button")
            .label(words)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .w_full()
            .min_w(0.)
            .gap(S10)
            .min_h(CONTROL_LARGE)
            .py(S6)
            .center_y()
            .px(S10)
            .radius(RADIUS_CARD)
            .hover_fill(p.sheet_2)
            .child(icon(&icons::DOWNLOAD, 16., p.ink_3).a11y_hidden())
            .child(
                styled(words, TEXT, p.ink_2)
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .wrap()
                    .a11y_hidden(),
            ),
        |s: &mut App, tx: &mut Tx| crate::dialog::import049::open(s, tx),
    );
    col().w_full().min_w(0.).pt(S12).child(entry)
}

/// A heading in the list, in small capitals.
fn caps(title: &str, p: &crate::palette::Palette) -> El {
    styled(title, CAPTION, p.ink_3).px(S10).pt(S12).pb(S8)
}

/// Whether the module window `window` shows holds unapproved changes with
/// a value that needs fixing, counting values in rows the Remote Builds
/// rule hides.
fn needs_fixing(s: &App, window: WindowId, module: &str) -> bool {
    let shows = super::visibility(s);
    super::key_for(s, window).is_some_and(|key| {
        let state = &s.data.settings;
        key.module_id == module
            && state.drafts.get(&key).is_some_and(|draft| {
                state
                    .schemas
                    .get(&key.module_id)
                    .and_then(|r| r.as_ref().ok())
                    .is_some_and(|schema| {
                        validation::fixes_visible(schema, draft, shows).count() > 0
                    })
            })
    })
}

/// Whether the drafts `belongs` picks hold values that need fixing, at any
/// level, with no change held yet that the page's count would show.
fn fixes_only(s: &App, belongs: impl Fn(&DraftKey) -> bool) -> bool {
    let state = &s.data.settings;
    let shows = super::visibility(s);
    state.drafts.iter().any(|(key, draft)| {
        belongs(key)
            && draft.held().is_empty()
            && state
                .schemas
                .get(&key.module_id)
                .and_then(|r| r.as_ref().ok())
                .is_some_and(|schema| validation::fixes_visible(schema, draft, shows).count() > 0)
    })
}

fn entry(s: &App, window: WindowId, pane: u64, item: &NavPage, selected: bool) -> El {
    let p = &s.palette;
    let page = item.page.clone();
    let module = page.module().map(str::to_owned);
    let invalid = module
        .as_deref()
        .is_some_and(|module| needs_fixing(s, window, module));
    // How many changes not approved yet the page holds, at every level.
    // Limits count beside the Spending link, not on the module page.
    let drafts = super::visibility(s).draft_count(&s.data.settings, &item.page);
    // A draft whose only values need fixing marks its page too.
    let unfixed = drafts == 0
        && match &module {
            Some(module) => fixes_only(s, |key| {
                key.module_id == *module && key.part == DraftPart::Module
            }),
            None => {
                item.page == Page::Spending
                    && fixes_only(s, |key| key.part == DraftPart::SpendLimits)
            }
        };
    // A change someone made in the module's settings file, which waits for
    // approval.
    let file_change = module
        .as_deref()
        .is_some_and(|module| s.data.settings_waiting.waiting.touches(module));
    let ink = if selected { p.ink } else { p.ink_3 };
    let mark = match (glyph(s, &item.page), &module) {
        (Some(glyph), Some(module)) => icon(glyph, 16., ink).key(format!(
            "settings-module-icon-{pane}-{module}-{}",
            glyph.name
        )),
        (Some(glyph), None) => icon(glyph, 16., ink),
        (None, _) => icon(&NO_GLYPH, 16., ink),
    };
    // Spending opens Budgets in Analytics, and says so at the entry's end.
    let link = item.page == Page::Spending;
    let spoken = if link {
        format!("{}, {}", item.label, alfonso_core::analytics::TITLE)
    } else {
        item.label.clone()
    };
    let entry = row()
        .key(nav_key(pane, &item.page))
        .role(if link { "link" } else { "tab" })
        .label(spoken)
        .focusable(link)
        .focus_selected(selected)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .gap(S10)
        .min_h(CONTROL_LARGE)
        .py(S6)
        .center_y()
        .px(S10)
        .radius(RADIUS_CARD)
        .fill(if selected {
            p.sheet_3
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(p.sheet_2)
        .child(mark.a11y_hidden())
        .child(
            styled(
                &item.label,
                if selected { LABEL } else { TEXT },
                if selected { p.ink } else { p.ink_2 },
            )
            .min_w(0.)
            .grow(1.)
            .shrink()
            .wrap(),
        )
        .children(link.then(|| {
            styled(
                format!("{} \u{2197}", alfonso_core::analytics::TITLE),
                META,
                p.ink_3,
            )
            .nowrap()
        }))
        .children((drafts > 0 && !invalid).then(|| {
            styled(drafts.to_string(), META, p.ink)
                .min_w(20.)
                .px(S6)
                .center()
                .radius(RADIUS_PANEL)
                .fill(p.raised)
                .role("status")
                .label(words::not_approved(drafts))
        }))
        .children((unfixed && !invalid).then(|| {
            rune::el()
                .size(7., 7.)
                .radius(3.5)
                .fill(p.picked_mark)
                .role("status")
                .label(words::not_approved(1).trim_start_matches("1 "))
        }))
        .children(
            (file_change && drafts == 0 && !unfixed && !invalid).then(|| {
                rune::el()
                    .size(7., 7.)
                    .radius(3.5)
                    .fill(p.ask_mark)
                    .role("status")
                    .label(alfonso_core::panes::settings::file_change::LIST_MARK)
            }),
        )
        .children(invalid.then(|| icon(&crate::icons::CIRCLE_ALERT, 13., p.danger)));
    let open = move |s: &mut App, tx: &mut Tx| go(s, pane, page.clone(), tx);
    if link {
        // Ctrl+Tab stays in Settings. The link leaves Settings, so it needs
        // its own Tab stop, like the import button below the pages.
        crate::ui::pressable(entry.keyboard_focus_only(), open)
    } else {
        entry.on_press(open)
    }
}

pub(super) struct KeyMenu {
    pane: u64,
    key: DraftKey,
    path: String,
    /// What a pick acts on, as the key's row was when the menu opened.
    target: editing::Target,
    choices: Vec<(String, Option<String>)>,
    /// The vault key the setting holds now, which the menu marks.
    picked: Option<String>,
}

/// The vault key a key setting holds now, as its row shows it.
fn picked_key(s: &App, key: &DraftKey, path: &str) -> Option<String> {
    let state = &s.data.settings;
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    let field = editing::known_field(schema, path)?;
    let line = rows::LevelRows::new(state, Driver::level_reads(&s.data), key, &[])?.line(
        field,
        path,
        rows::RowRole::Field(forms::Position::Row),
        "",
    );
    match line.preview {
        rows::Preview::Value(Some(value)) => value.get("vault_ref")?.as_str().map(str::to_owned),
        _ => None,
    }
}

pub(super) fn open_keys(s: &mut App, pane: u64, key: DraftKey, path: String, tx: &mut Tx) {
    let menu = KeyMenu {
        pane,
        picked: picked_key(s, &key, &path),
        target: super::fields::target(s, &key, &path),
        key,
        path,
        choices: key_choices(s),
    };
    show_keys(s, &menu, true, tx);
    s.panes.settings.key_menu = Some(menu);
}

fn key_choices(s: &App) -> Vec<(String, Option<String>)> {
    let held = &s.data.settings.credential_keys;
    if let Some(choices) = held.choices() {
        choices
            .rows
            .into_iter()
            .map(|row| (row.name.clone(), Some(row.id.clone())))
            .chain(choices.empty.map(|empty| (empty.into(), None)))
            .collect()
    } else {
        let failed = matches!(
            held.line(None),
            rules::setup::KeyLine::Key {
                warning: Some(_),
                ..
            }
        );
        vec![(
            if failed {
                words::VAULT_FAILED
            } else {
                words::KEY_LOADING
            }
            .into(),
            None,
        )]
    }
}

fn key_menu(menu: &KeyMenu) -> Opened {
    let items = menu
        .choices
        .iter()
        .map(|(label, id)| {
            let target = menu.target.clone();
            let id = id.clone();
            let disabled = id.is_none();
            let mut item = Item::action(label, move |s, tx| {
                if let Some(action) = id
                    .as_deref()
                    .and_then(|id| s.data.settings.credential_keys.choice(id))
                {
                    super::act_stage(s, tx.window_key(), &target, action);
                }
            });
            item.disabled = disabled;
            item
        })
        .collect();
    let checked = menu
        .choices
        .iter()
        .position(|(_, id)| id.is_some() && *id == menu.picked);
    Opened::new(
        super::fields::control_key(menu.pane, &menu.path),
        words::PICK_KEY,
        items,
    )
    .checked(checked)
}

fn show_keys(s: &mut App, menu: &KeyMenu, initial: bool, tx: &mut Tx) {
    let opened = key_menu(menu);
    // The menu opens on the key the setting holds, marked.
    let opened = if initial {
        opened.highlight_checked()
    } else {
        opened
    };
    opened.show(s, tx);
}

pub(super) fn scene_picker(s: &mut App, pane: u64, key: DraftKey, path: String) {
    let menu = KeyMenu {
        pane,
        picked: picked_key(s, &key, &path),
        target: super::fields::target(s, &key, &path),
        key,
        path,
        choices: key_choices(s),
    };
    *s.windows.get_mut(s.windows.first_id()).menu = Some(key_menu(&menu));
    s.panes.settings.key_menu = Some(menu);
}

pub(crate) fn refresh_menus(s: &mut App, tx: &mut Tx) {
    super::routing_page::speak(s, tx);
    super::pick_pending(s, tx);
    super::scope_picker::refresh(s, tx);
    let Some(menu) = s.panes.settings.key_menu.as_ref() else {
        return;
    };
    let anchor = super::fields::control_key(menu.pane, &menu.path);
    if !s
        .windows
        .get(tx.window_key())
        .menu
        .as_ref()
        .is_some_and(|opened| opened.anchored_to(&anchor))
    {
        s.panes.settings.key_menu = None;
        return;
    }
    let choices = key_choices(s);
    if menu.choices != choices {
        let menu = KeyMenu {
            pane: menu.pane,
            key: menu.key.clone(),
            path: menu.path.clone(),
            target: menu.target.clone(),
            choices,
            picked: menu.picked.clone(),
        };
        show_keys(s, &menu, false, tx);
        s.panes.settings.key_menu = Some(menu);
    }
}
