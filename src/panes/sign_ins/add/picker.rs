//! The dialog's list: the search, the catalog's entries it finds, the
//! picked entry's options, and the two other ways to add a key. The dialog
//! keeps one height whatever the search finds, so the search field and the
//! foot never move; the list of entries takes the room that is left and
//! scrolls.

use std::rc::Rc;

use alfonso_core::sign_ins::{Tile, add_tile, gateway, key_name, words};
use alfonso_core::wire::login::{AccountId, Provider, ProviderMode};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row,
    text, text_input,
};

use super::super::personal::{SLACK_IN_CATALOG, Setup};
use super::{
    CONTINUE, Pick, Picker, WIDTH, cancel_button, continue_press, entry, field_row, fill_name,
    may_continue, media_words, mode_words, picks, primary_button, problem, selected, takes_name,
};
use crate::dialog::{Foot, Frame, Ground, Head};
use crate::icons::{CHECK, CIRCLE_X, KEY_ROUND, PLUG, SEARCH as SEARCH_ICON};
use crate::state::{App, InWindow};
use crate::ui::scale::{
    BODY, CAPTION, CONTROL_REGULAR, GROUP_ABOVE, GROUP_BELOW, LABEL, RADIUS_CARD, RADIUS_CONTROL,
    S4, S8, S10, S12, S16, S24, TEXT, TITLE,
};
use crate::ui::{MEDIUM, SEMIBOLD, icon};

/// The search field at the top of the list.
pub(in crate::panes::sign_ins) const SEARCH: &str = "sign-ins-provider-search";
/// The voice-and-media switch, for an entry the vault asks it for.
pub(in crate::panes::sign_ins) const MEDIA: &str = "sign-ins-media";
const CLEAR: &str = "sign-ins-provider-clear";
const RESULTS: &str = "sign-ins-providers";
const OTHERS: &str = "sign-ins-add-others";
const ACCOUNT: &str = "sign-ins-account-id";
/// The Name field, for a key entry's key.
pub(in crate::panes::sign_ins) const NAME_FIELD: &str = "sign-ins-key-name";
const BROWSER: &str = "sign-ins-use-browser";
const DEVICE: &str = "sign-ins-use-code";
/// The line saying Slack's first sign-in is made from Catalog.
pub(in crate::panes::sign_ins) const SLACK_NOTE: &str = "sign-ins-slack-in-catalog";

/// How tall the dialog stands while it shows the list: room for six whole
/// rows of the catalog above the other ways to add, under the standard head
/// and over the standard foot.
const HEIGHT: f32 = 549.;
/// One row of the list.
const OPTION: f32 = 38.;
const SEARCH_HEIGHT: f32 = 36.;
/// A row's tile, and the marks in it.
const TILE: f32 = 24.;
const LOGO: f32 = 17.;
const GLYPH: f32 = 15.;
/// The room at a row's end for the mark of the one picked.
const MARK: f32 = 15.;

/// A row's name: the body's size, a little heavier than its words.
const NAME: TextStyle = TextStyle {
    weight: MEDIUM,
    ..BODY
};
/// A tile's initial.
const INITIAL: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..TEXT
};

pub(super) fn frame(s: &InWindow, picker: Option<&Picker>, window: [f32; 2]) -> Frame {
    let blank = Picker::default();
    let picker = picker.unwrap_or(&blank);
    let head = Head::new(s, words::ADD_TITLE);
    let mut foot = Foot::new([
        (&["↑", "↓"][..], words::CHOOSE),
        (&["Return"][..], words::CONTINUE),
    ]);
    foot.escape_action(words::CANCEL);
    foot.actions.push(cancel_button(s, words::CANCEL));
    foot.actions.push(primary_button(
        s,
        CONTINUE,
        words::CONTINUE,
        may_continue(s, picker),
        continue_press(picker),
    ));
    // The dialog keeps its height while the window has room for it, with
    // the room the host keeps above and below it.
    let height = HEIGHT.min(window[1] - 2. * S16).max(0.);
    let inner = (height - head.height(WIDTH) - foot.standard_height()).max(0.);
    Frame {
        width: WIDTH,
        label: words::ADD_TITLE.into(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head,
        body: body(s, picker).h(inner),
        foot,
    }
}

fn body(s: &App, picker: &Picker) -> El {
    let p = &s.palette;
    let picks = picks(s, &picker.query.text);
    let picked = picker.picked(&picks).cloned();
    let (entries, forms): (Vec<Pick>, Vec<Pick>) = picks
        .into_iter()
        .partition(|pick| matches!(pick, Pick::Provider(_)));
    let options = selected(s, picker).and_then(|entry| options(s, picker, entry));
    col()
        .key("sign-ins-add-list")
        .w_full()
        .min_w(0.)
        .padding(S16)
        .child(search(s, picker, picked.as_ref()))
        .children(picker.note.map(|message| {
            text(message)
                .font(TEXT)
                .color(p.ink_3)
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
                .pt(S10)
        }))
        .child(el().h(S10).a11y_hidden())
        .child(results(s, picker, &entries, picked.as_ref()))
        .children(options.map(|options| col().w_full().min_w(0.).pt(S12).child(options)))
        .children((!forms.is_empty()).then(|| {
            text(words::OTHER_WAYS.to_uppercase())
                .font(CAPTION)
                .color(p.ink_3)
                .role("heading")
                .label(words::OTHER_WAYS)
                .pt(GROUP_ABOVE)
                .pb(GROUP_BELOW)
        }))
        .children((!forms.is_empty()).then(|| {
            col()
                .key(OTHERS)
                .role("listbox")
                .label(words::OTHER_WAYS)
                .w_full()
                .min_w(0.)
                .padding(S4)
                .radius(RADIUS_CARD)
                .border(1., p.rule)
                .border_layout()
                .children(forms.iter().enumerate().filter_map(|(at, pick)| {
                    option(s, pick, picked.as_ref() == Some(pick), at, forms.len())
                }))
        }))
}

fn search(s: &App, picker: &Picker, picked: Option<&Pick>) -> El {
    let p = &s.palette;
    let mut field = text_input(&picker.query, BODY)
        .key(SEARCH)
        .label(words::ADD_SEARCH)
        .single_line()
        .placeholder(words::ADD_SEARCH, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .autofocus()
        .on_edit(|s: &mut App| {
            s.editor_or_spare(|s| s.panes.sign_ins.add.as_mut().map(|add| &mut add.query))
        })
        .on_input_change(typed)
        .on_input_key(field_key);
    if let Some(pick) = picked {
        field = field.active_descendant(option_key(pick));
    }
    row()
        .w_full()
        .min_w(0.)
        .h(SEARCH_HEIGHT)
        .px(S10)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_within_ring(2., 0., p.control_ring)
        .child(icon(&SEARCH_ICON, GLYPH, p.ink_3).a11y_hidden())
        .child(field)
        .children((!picker.query.text.is_empty()).then(|| {
            crate::ui::kit::icon_button(s, words::CLEAR_SEARCH, &CIRCLE_X, false, true, clear)
                .key(CLEAR)
        }))
}

/// The box of the catalog's entries the search finds, or the line saying
/// why it shows none.
fn results(s: &App, picker: &Picker, entries: &[Pick], picked: Option<&Pick>) -> El {
    let p = &s.palette;
    let vault = &s.panes.sign_ins.vault;
    let frame = col()
        .w_full()
        .min_w(0.)
        .min_h(OPTION + 2. * S4)
        .grow(1.)
        .shrink()
        .radius(RADIUS_CARD)
        .border(1., p.rule)
        .border_layout()
        .clip_rounded(RADIUS_CARD);
    if entries.is_empty() {
        // An empty list is never shown before the vault's catalog is read.
        let why = vault
            .providers_failure()
            .map(str::to_owned)
            .or_else(|| {
                vault
                    .providers()
                    .is_some()
                    .then(|| words::no_providers_match(&picker.query.text))
                    .flatten()
            })
            .or_else(|| {
                vault
                    .providers()
                    .is_none()
                    .then(|| "Reading the vault’s list…".to_owned())
            });
        return frame.center().px(S24).children(why.map(|why| {
            text(why.clone())
                .font(BODY)
                .color(p.ink_2)
                .min_w(0.)
                .wrap_anywhere()
                .role("status")
                .label(why)
        }));
    }
    let entries = Rc::new(entries.to_vec());
    let keys = Rc::clone(&entries);
    let picked = picked.cloned();
    let count = entries.len();
    frame.child(
        col()
            .key(RESULTS)
            .role("listbox")
            .label(words::PROVIDERS)
            .w_full()
            .min_w(0.)
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .padding(S4)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count,
                        OPTION,
                        move |_: &App, i| entry_key(&keys[i]).into(),
                        move |s: &App, i| {
                            // The draw around it took the search's order; a
                            // recycled slot draws only what the list still has.
                            let pick = &entries[i];
                            option(s, pick, picked.as_ref() == Some(pick), i, count)
                                .unwrap_or_else(el)
                        },
                    )
                    .virtual_overscan(0.5, 0.25),
            ),
    )
}

/// The slot a row is drawn in.
pub(in crate::panes::sign_ins) fn entry_key(pick: &Pick) -> String {
    match pick {
        Pick::Gateway => "sign-ins-add-gateway".into(),
        Pick::Plain => "sign-ins-add-plain".into(),
        Pick::Provider(id) => format!("sign-ins-provider-{id}"),
    }
}

/// The row itself, which a press picks.
pub(in crate::panes::sign_ins) fn option_key(pick: &Pick) -> String {
    format!("{}-pick", entry_key(pick))
}

/// One row: a catalog entry, looked up in the vault's list so a row the
/// list no longer has draws nothing, or one of the two forms. `at` is its
/// place among the `count` rows of its box.
fn option(s: &App, pick: &Pick, chosen: bool, at: usize, count: usize) -> Option<El> {
    let (name, mode) = match pick {
        Pick::Gateway => (gateway::CHOICE.to_owned(), gateway::CHOICE_MODE),
        Pick::Plain => (gateway::PLAIN_CHOICE.to_owned(), gateway::PLAIN_CHOICE_MODE),
        Pick::Provider(id) => {
            let entry = entry(s, id)?;
            (entry.display_name.clone(), mode_words(entry.mode))
        }
    };
    let p = &s.palette;
    let pressed_pick = pick.clone();
    Some(
        el().key(entry_key(pick))
            .w_full()
            .h(OPTION)
            .min_w(0.)
            .child(
                row()
                    .key(option_key(pick))
                    .role("option")
                    .label(format!("{name}, {mode}"))
                    .checked(chosen)
                    .position_in_set(at + 1, count)
                    .focusable(true)
                    .tab_index(-1)
                    .keyboard_focus_only()
                    .preserve_focus_on_press(true)
                    .w_full()
                    .min_w(0.)
                    .h(OPTION)
                    .px(S8)
                    .gap(S8)
                    .center_y()
                    .radius(RADIUS_CONTROL)
                    .fill(if chosen {
                        p.sheet_2
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(p.sheet_2)
                    .child(tile(s, pick))
                    .child(
                        text(name)
                            .font(NAME)
                            .color(p.ink)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .a11y_hidden(),
                    )
                    .child(text(mode).font(TEXT).color(p.ink_3).nowrap().a11y_hidden())
                    .child(
                        row()
                            .size(MARK, MARK)
                            .center()
                            .a11y_hidden()
                            .children(chosen.then(|| icon(&CHECK, MARK, p.ink_2))),
                    )
                    .on_press(move |s: &mut App, tx: &mut Tx| pressed(s, &pressed_pick, tx)),
            ),
    )
}

fn tile(s: &App, pick: &Pick) -> El {
    let p = &s.palette;
    let face = match pick {
        Pick::Gateway => Some(icon(&PLUG, GLYPH, p.ink_2)),
        Pick::Plain => Some(icon(&KEY_ROUND, GLYPH, p.ink_2)),
        Pick::Provider(id) => entry(s, id).and_then(|entry| match add_tile(entry) {
            Tile::Logo(logo) => {
                crate::provider_marks::mark(logo).map(|glyph| icon(glyph, LOGO, p.ink))
            }
            Tile::Initial(letter) => letter.map(|letter| {
                text(letter.to_uppercase().collect::<String>())
                    .font(INITIAL)
                    .color(p.ink_2)
            }),
            Tile::Gateway => Some(icon(&PLUG, GLYPH, p.ink_2)),
        }),
    };
    el().size(TILE, TILE)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet_3)
        .center()
        .a11y_hidden()
        .children(face)
}

/// What the picked entry asks before it starts: how to sign in, when it
/// offers a browser or a code; its account; whether its key also serves
/// voice and media, where the vault asks. For Slack, whose first sign-in
/// is made from Catalog, where to make it instead.
fn options(s: &App, picker: &Picker, entry: &Provider) -> Option<El> {
    let mut rows = Vec::new();
    if Setup::of(entry) == Some(Setup::Slack) {
        rows.push(
            text(SLACK_IN_CATALOG)
                .font(TEXT)
                .color(s.palette.ink_2)
                .w_full()
                .min_w(0.)
                .wrap_anywhere()
                .role("status")
                .key(SLACK_NOTE),
        );
    }
    if entry.mode == ProviderMode::Browser && entry.device_option {
        rows.push(method(s, picker, entry));
    }
    if entry.account_id == AccountId::Required {
        rows.push(account(s, picker, entry));
    }
    if takes_name(s, entry) {
        rows.push(name(s, picker, entry));
    }
    if entry.media_choice {
        rows.push(media(s, picker, entry));
    }
    (!rows.is_empty()).then(|| col().w_full().min_w(0.).gap(S12).children(rows))
}

/// The choice between finishing in the browser and typing a code.
fn method(s: &App, picker: &Picker, entry: &Provider) -> El {
    let p = &s.palette;
    let segment = |key: &'static str, mode: ProviderMode, device: bool| {
        let on = picker.device == device;
        let id = entry.id.clone();
        let words = mode_words(mode);
        crate::ui::pressable(
            crate::ui::switch_segment(
                row()
                    .key(key)
                    .role("radio")
                    .label(words)
                    .checked(on)
                    .focusable(true)
                    .child(
                        text(words)
                            .font(LABEL)
                            .color(if on { p.ink } else { p.ink_2 })
                            .nowrap(),
                    ),
                on,
                p,
            ),
            move |s: &mut App, _: &mut Tx| set_device(s, &id, device),
        )
    };
    row()
        .role("radiogroup")
        .label(words::SIGN_IN_WITH)
        .h(CONTROL_REGULAR)
        .gap(S10)
        .center_y()
        .child(
            text(words::SIGN_IN_WITH)
                .font(TITLE)
                .color(p.ink)
                .nowrap()
                .a11y_hidden(),
        )
        .child(
            crate::ui::switch(p)
                .child(segment(BROWSER, ProviderMode::Browser, false))
                .child(segment(DEVICE, ProviderMode::Device, true)),
        )
}

fn set_device(s: &mut App, id: &str, device: bool) {
    if let Some(picker) = s.panes.sign_ins.add.as_mut().filter(|picker| picker.is(id))
        && picker.device != device
    {
        picker.device = device;
    }
}

/// The account the entry's key belongs to, which it needs before it starts.
fn account(s: &App, picker: &Picker, entry: &Provider) -> El {
    let p = &s.palette;
    let id = entry.id.clone();
    let field = text_input(&picker.account, BODY)
        .key(ACCOUNT)
        .label(words::ACCOUNT_ID)
        .single_line()
        .placeholder(words::REQUIRED, p.ink_4)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                s.panes
                    .sign_ins
                    .add
                    .as_mut()
                    .filter(|picker| picker.is(&id))
                    .map(|picker| &mut picker.account)
            })
        })
        .on_input_key(|s: &mut App, event, tx| {
            if event.mods != Mods::default() || event.key != Key::Enter {
                return false;
            }
            if !tx.key_repeat() {
                super::start(s, tx);
            }
            true
        });
    field_row(s, words::ACCOUNT_ID, field, false)
}

/// The name the entry's key or account is kept under, with at most one
/// line under it: why the vault refused the name, what is wrong with the
/// name typed, or, while the vault already holds a key or an account for
/// the entry, why this one needs a name.
fn name(s: &App, picker: &Picker, entry: &Provider) -> El {
    let p = &s.palette;
    let id = entry.id.clone();
    let refused = picker.refused_now();
    let wrong = refused.or(key_name::name(&picker.name.text).err());
    let field = text_input(&picker.name, BODY)
        .key(NAME_FIELD)
        .label(key_name::NAME)
        .single_line()
        .placeholder(key_name::PLACEHOLDER, p.ink_4)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                s.panes
                    .sign_ins
                    .add
                    .as_mut()
                    .filter(|picker| picker.is(&id))
                    .map(|picker| &mut picker.name)
            })
        })
        .on_input_key(|s: &mut App, event, tx| {
            if event.mods != Mods::default() || event.key != Key::Enter {
                return false;
            }
            if !tx.key_repeat() {
                super::start(s, tx);
            }
            true
        });
    let vault = &s.panes.sign_ins.vault;
    // The line stands under the field, past the column of labels.
    let indent = super::LABEL_COLUMN + S12;
    let line = match wrong {
        Some(words) => Some(problem(s, words).pl(indent)),
        None => key_name::Kind::of(entry.mode)
            .filter(|_| vault.holds_key(&entry.id))
            .map(|kind| {
                let provider = vault
                    .catalog_name(&entry.provider)
                    .unwrap_or(&entry.display_name);
                text(key_name::caption(kind, provider))
                    .font(TEXT)
                    .color(p.ink_3)
                    .w_full()
                    .min_w(0.)
                    .wrap_anywhere()
                    .pl(indent)
            }),
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(field_row(s, key_name::NAME, field, wrong.is_some()))
        .children(line)
}

/// The voice-and-media switch, with what it means beside it.
fn media(s: &App, picker: &Picker, entry: &Provider) -> El {
    let id = entry.id.clone();
    row()
        .key(format!("{MEDIA}-choice"))
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(media_words(s))
        .child(
            crate::ui::kit::switch(
                s,
                words::MEDIA_SWITCH,
                picker.media,
                true,
                move |s: &mut App, _: &mut Tx| {
                    if let Some(picker) = s.panes.sign_ins.add.as_mut().filter(|p| p.is(&id)) {
                        picker.media = !picker.media;
                    }
                },
            )
            .key(MEDIA),
        )
}

/// A press on a row picks it, while the list still offers it: a press that
/// lands after a search or a read changed the list picks nothing in its
/// place. The keyboard stays in the search field.
fn pressed(s: &mut App, pick: &Pick, tx: &mut Tx) {
    let Some(picker) = s.panes.sign_ins.add.as_ref() else {
        return;
    };
    if !picks(s, &picker.query.text).contains(pick) {
        return;
    }
    choose(s, pick);
    crate::ui::focus(tx, SEARCH);
}

/// Picks `pick`, forgetting the options of the entry picked before.
fn choose(s: &mut App, pick: &Pick) {
    if let Some(picker) = s.panes.sign_ins.add.as_mut()
        && picker.entry.as_ref() != Some(pick)
    {
        picker.entry = Some(pick.clone());
        picker.reset_options();
        fill_name(s);
    }
}

/// A new search: picks the first catalog entry it finds, or nothing, never
/// one of the two forms, and forgets the options picked before it.
fn typed(s: &mut App, tx: &mut Tx) {
    let Some(query) = s
        .panes
        .sign_ins
        .add
        .as_ref()
        .map(|picker| picker.query.text.clone())
    else {
        return;
    };
    let first = first_match(s, &query).map(Pick::Provider);
    if let Some(picker) = s.panes.sign_ins.add.as_mut() {
        picker.entry = first.clone();
        picker.reset_options();
    }
    fill_name(s);
    if let Some(first) = first {
        tx.scroll_into_view_in(RESULTS, entry_key(&first));
    }
}

/// The first catalog entry a search for `query` finds; none while nothing
/// is typed.
fn first_match(s: &App, query: &str) -> Option<String> {
    if query.trim().is_empty() {
        return None;
    }
    s.panes
        .sign_ins
        .vault
        .add_entries(query)
        .next()
        .map(|entry| entry.id.clone())
}

/// Clear search: empties the field, and nothing is picked.
fn clear(s: &mut App, tx: &mut Tx) {
    if let Some(picker) = s.panes.sign_ins.add.as_mut() {
        picker.query = TextEdit::default();
        picker.entry = None;
        picker.reset_options();
    }
    crate::ui::focus(tx, SEARCH);
}

/// Keys the search field takes: Return continues with the row picked, and
/// Up and Down move through the rows, the catalog's then the two forms.
fn field_key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    match event.key {
        Key::Enter => {
            if !tx.key_repeat() {
                super::start(s, tx);
            }
            true
        }
        Key::Up | Key::Down => {
            step(s, event.key == Key::Down, tx);
            true
        }
        _ => false,
    }
}

/// Moves the pick one row down or up; with nothing picked, to the first.
fn step(s: &mut App, down: bool, tx: &mut Tx) {
    let Some(picker) = s.panes.sign_ins.add.as_ref() else {
        return;
    };
    let picks = picks(s, &picker.query.text);
    if picks.is_empty() {
        return;
    }
    let at = picker
        .picked(&picks)
        .and_then(|picked| picks.iter().position(|pick| pick == picked));
    let next = match at {
        None => 0,
        Some(at) if down => (at + 1).min(picks.len() - 1),
        Some(at) => at.saturating_sub(1),
    };
    let pick = picks[next].clone();
    choose(s, &pick);
    if matches!(pick, Pick::Provider(_)) {
        tx.scroll_into_view_in(RESULTS, entry_key(&pick));
    }
}
