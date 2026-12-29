use alfonso_core::sign_ins::gateway::{self, Field, KEY_WAYS, KeyForm};
use alfonso_core::sign_ins::words::HIDDEN_VALUE;
use alfonso_core::wire::login::GatewayChoices;
use rune::{El, Key, Mods, ScrollSpec, TextEdit, col, el, row, text, text_input};

use super::{
    ADD_HEADER, ADDRESS, Form, GatewayForm, KEY, KEY_HEADER, KEY_SENT, KIND, LABEL, MODELS, Menu,
    NAME, PlainForm, SERVICE, editable, field_key, gateway_form, gateway_mut, header_key,
    plain_form,
};
use crate::panes::sign_ins::{
    add::{FIELD_HEIGHT, LABEL_COLUMN, field_frame, labelled},
    list::command,
};
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{BODY, RADIUS_CONTROL, S4, S8, S10, S12, S16, TEXT};

/// One choice of a form's open list.
const OPTION: f32 = 30.;
/// The most choices an open list shows before it scrolls.
const OPTIONS_SHOWN: usize = 8;

/// The open form's fields and the lines under them, as the dialog's body.
pub(in crate::panes::sign_ins) fn draw(s: &App, form: &Form) -> El {
    let shown = match form {
        Form::Gateway(_) => KeyForm::Gateway,
        Form::Plain(_) => KeyForm::Plain,
        Form::Fields(form) => return super::fields::draw(s, form),
    };
    let scene = scene_problem(s, shown);
    // Only the form's own write says anything under it.
    let ours = s.panes.sign_ins.vault.creation_of(form.owner());
    let problem = scene
        .as_ref()
        .map(|(_, words)| words.as_str())
        .or_else(|| ours.and_then(|creation| creation.problem()));
    let marked = scene
        .as_ref()
        .map(|(field, _)| *field)
        .or_else(|| ours.and_then(|creation| creation.field()));
    let body = col()
        .key("sign-ins-create-form")
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12);
    let body = match form {
        Form::Gateway(form) => gateway_fields(s, form, marked, body),
        Form::Plain(form) => plain_fields(s, form, marked, body),
        Form::Fields(_) => body,
    };
    body.children(problem.map(|message| {
        text(message)
            .font(BODY)
            .color(s.palette.danger)
            .w_full()
            .min_w(0.)
            .wrap_anywhere()
            .role("status")
    }))
}

/// A line under a form's fields.
fn note(s: &App, words: &str) -> El {
    text(words)
        .font(TEXT)
        .color(s.palette.ink_2)
        .w_full()
        .min_w(0.)
        .wrap_anywhere()
}

/// The room of `line`, which isn't shown: nothing sees it or reads it out.
fn room(line: El) -> El {
    line.opacity(0.).inert().a11y_hidden()
}

/// The hint under the Models choice, once Model Catalog has said that no
/// model of the chosen vendor can be used through a gateway.
pub(in crate::panes::sign_ins) const NO_MODELS: &str = "sign-ins-gateway-no-models";

/// Where that hint stands, under the control it is about, as high with the
/// hint as without it.
fn no_models(s: &App, choices: &GatewayChoices, vendor: Option<&str>) -> El {
    let hint = vendor.map(|name| {
        note(s, &gateway::no_models_hint(name))
            .key(NO_MODELS)
            .role("status")
            .pin(Some(0.), Some(0.), Some(0.), None)
    });
    row().w_full().min_w(0.).pl(LABEL_COLUMN + S12).child(
        col()
            .grow(1.)
            .min_w(0.)
            .child(room(note(s, &gateway::no_models_room(choices))))
            .children(hint),
    )
}

/// A sample scene shows a refusal without a vault to refuse.
fn scene_problem(s: &App, shown: KeyForm) -> Option<(Field, String)> {
    (shown == KeyForm::Gateway
        && s.panes.sign_ins.preview
            == Some(crate::panes::sign_ins::scenes::Preview::GatewayRefused))
    .then(|| {
        let refusal = alfonso_core::wire::login::create::Refusal::Setting(
            alfonso_core::wire::login::create::Rule::BaseUrlPath,
        );
        (
            Field::Address,
            gateway::refusal_words(&refusal, KeyForm::Gateway).into_owned(),
        )
    })
}

fn gateway_fields(s: &App, form: &GatewayForm, marked: Option<Field>, mut panel: El) -> El {
    let Some(choices) = s.panes.sign_ins.vault.gateway_choices() else {
        return panel;
    };
    let names = gateway::kind_names(choices);
    let kind = form.kind.min(names.len() - 1);
    let other = gateway::kind_at(choices, kind) == gateway::Kind::Other;
    let chosen = choices.vendors.get(form.vendor);
    let vendor = chosen.map_or("", |vendor| vendor.name.as_str());
    let unusable =
        chosen.is_some_and(|vendor| s.panes.sign_ins.vault.no_gateway_models(&vendor.id));
    panel = panel.child(menu(
        s,
        Menu::Kind,
        gateway::GATEWAY,
        &names,
        kind,
        form.menu,
        marked == Some(Field::Gateway),
    ));
    if other {
        panel = panel
            .child(text_field(
                s,
                &form.key_header,
                KEY_HEADER,
                gateway::KEY_HEADER,
                "Header name, such as x-api-key",
                marked == Some(Field::KeyHeader),
                |s| gateway_form(s).map(|form| &mut form.key_header),
            ))
            .child(menu(
                s,
                Menu::KeySent,
                gateway::KEY_SENT_AS,
                &KEY_WAYS.map(|(_, words)| words),
                form.key_sent,
                form.menu,
                marked == Some(Field::KeySent),
            ));
    }
    let vendors: Vec<&str> = choices
        .vendors
        .iter()
        .map(|vendor| vendor.name.as_str())
        .collect();
    panel = panel
        .child(text_field(
            s,
            &form.address,
            ADDRESS,
            gateway::ADDRESS,
            "https://llm.example.com/v1",
            marked == Some(Field::Address),
            |s| gateway_form(s).map(|form| &mut form.address),
        ))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(menu(
                    s,
                    Menu::Models,
                    gateway::MODELS,
                    &vendors,
                    form.vendor,
                    form.menu,
                    marked == Some(Field::Models),
                ))
                .child(no_models(s, choices, unusable.then_some(vendor))),
        )
        .child(text_field(
            s,
            &form.name,
            NAME,
            gateway::NAME,
            "Name, such as acme",
            marked == Some(Field::Name),
            |s| gateway_form(s).map(|form| &mut form.name),
        ))
        .child(key_field(
            s,
            &form.key,
            marked == Some(Field::ApiKey),
            |s| gateway_form(s).map(|form| &mut form.key),
        ));
    for (at, header) in form.headers.iter().enumerate() {
        panel = panel.child(text_field(
            s,
            header,
            &header_key(at),
            gateway::HEADER,
            gateway::HEADER_PLACEHOLDER,
            matches!(marked, Some(Field::Headers)) || marked == Some(Field::Header(at)),
            move |s| gateway_form(s)?.headers.get_mut(at),
        ));
    }
    if form.headers.len() < gateway::MAX_HEADERS {
        panel = panel.child(
            row().min_w(0.).pl(LABEL_COLUMN + S12).child(
                command(
                    s,
                    gateway::ADD_HEADER,
                    Weight::Plain,
                    Size::Compact,
                    editable(s),
                    |s: &mut App, tx: &mut rune::Tx| {
                        if !editable(s) {
                            return;
                        }
                        let form = gateway_mut(s);
                        if form.headers.len() < gateway::MAX_HEADERS {
                            form.headers.push(TextEdit::default());
                            let at = form.headers.len() - 1;
                            crate::ui::focus_when_shown(tx, header_key(at));
                        }
                    },
                )
                .key(ADD_HEADER),
            ),
        );
    }
    let by_hand = note(s, &gateway::models_note(&form.name.text, vendor));
    panel
        .child(note(s, gateway::ADDRESS_RULE))
        // It says that the vendor's models can be picked, so it can't stand
        // beside the hint that there are none.
        .child(if unusable { room(by_hand) } else { by_hand })
}

fn plain_fields(s: &App, form: &PlainForm, marked: Option<Field>, panel: El) -> El {
    panel
        .child(text_field(
            s,
            &form.service,
            SERVICE,
            gateway::SERVICE,
            "Service, such as acme-search",
            marked == Some(Field::Service),
            |s| plain_form(s).map(|form| &mut form.service),
        ))
        .child(text_field(
            s,
            &form.label,
            LABEL,
            gateway::LABEL,
            gateway::LABEL_PLACEHOLDER,
            marked == Some(Field::Label),
            |s| plain_form(s).map(|form| &mut form.label),
        ))
        .child(key_field(
            s,
            &form.key,
            marked == Some(Field::ApiKey),
            |s| plain_form(s).map(|form| &mut form.key),
        ))
        .child(note(s, gateway::PLAIN_NOTE))
}

/// A field's frame, keyed for the field it holds.
fn frame(s: &App, key: &str, field: El, marked: bool) -> El {
    field_frame(s, field, marked).key(frame_key(key))
}

fn input(s: &App, edit: &TextEdit, key: &str, label: &str, placeholder: &str, marked: bool) -> El {
    let p = &s.palette;
    // Addresses, names and keys read best in a fixed-width face, where an l
    // and a 1 differ.
    let mut field = text_input(edit, BODY.mono())
        .key(key.to_owned())
        .label(label.to_owned())
        .single_line()
        .placeholder(placeholder.to_owned(), p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring();
    if marked {
        field = field.invalid(true);
    }
    field
}

fn text_field(
    s: &App,
    edit: &TextEdit,
    key: &str,
    label: &str,
    placeholder: &str,
    marked: bool,
    access: impl Fn(&mut App) -> Option<&mut TextEdit> + 'static,
) -> El {
    let mut field = input(s, edit, key, label, placeholder, marked).on_input_key(field_key);
    if editable(s) {
        field = field.on_edit(move |s: &mut App| s.editor_or_spare(&access));
    }
    labelled(s, label, frame(s, key, field, marked))
}

/// The key of the frame around the field keyed `field`.
pub(in crate::panes::sign_ins) fn frame_key(field: &str) -> String {
    format!("{field}-frame")
}

fn key_field(
    s: &App,
    edit: &TextEdit,
    marked: bool,
    access: impl Fn(&mut App) -> Option<&mut TextEdit> + 'static,
) -> El {
    let sample;
    let edit = if s
        .panes
        .sign_ins
        .preview
        .is_some_and(|scene| scene.types_key())
        && edit.text.is_empty()
    {
        // A sample scene shows a typed key as dots, without a key.
        sample = TextEdit::new("example-key-for-the-picture-1234").secure();
        &sample
    } else {
        edit
    };
    let mut field = input(
        s,
        edit,
        KEY,
        gateway::API_KEY,
        "Paste or type the key",
        marked,
    )
    .secure()
    .a11y_value(HIDDEN_VALUE)
    .on_input_key(field_key);
    if editable(s) {
        field = field.on_edit(move |s: &mut App| s.editor_or_spare(&access));
    }
    labelled(s, gateway::API_KEY, frame(s, KEY, field, marked))
}

pub(super) fn menu_key(menu: Menu) -> &'static str {
    match menu {
        Menu::Kind => KIND,
        Menu::KeySent => KEY_SENT,
        Menu::Models => MODELS,
    }
}

pub(super) fn option_key(menu: Menu, at: usize) -> String {
    format!("{}-{at}", menu_key(menu))
}

/// The choice a list stands on.
pub(super) fn chosen(s: &App, menu: Menu) -> usize {
    let Some(Form::Gateway(form)) = &s.panes.sign_ins.create else {
        return 0;
    };
    match menu {
        Menu::Kind => form.kind,
        Menu::KeySent => form.key_sent,
        Menu::Models => form.vendor,
    }
}

fn count(s: &App, menu: Menu) -> usize {
    let choices: Option<&GatewayChoices> = s.panes.sign_ins.vault.gateway_choices();
    match menu {
        Menu::Kind => choices.map_or(0, |choices| choices.kinds.len() + 1),
        Menu::KeySent => KEY_WAYS.len(),
        Menu::Models => choices.map_or(0, |choices| choices.vendors.len()),
    }
}

fn choose(s: &mut App, menu: Menu, at: usize) {
    if !editable(s) || at >= count(s, menu) {
        return;
    }
    let form = gateway_mut(s);
    let held = match menu {
        Menu::Kind => &mut form.kind,
        Menu::KeySent => &mut form.key_sent,
        Menu::Models => &mut form.vendor,
    };
    if *held != at {
        *held = at;
    }
}

/// Moves a choice one place, as Up and Down do on a closed list's button.
pub(super) fn step(s: &mut App, menu: Menu, down: bool) {
    let at = chosen(s, menu);
    let last = count(s, menu).saturating_sub(1);
    let next = if down {
        (at + 1).min(last)
    } else {
        at.saturating_sub(1)
    };
    choose(s, menu, next);
}

fn toggle(s: &mut App, menu: Menu, tx: &mut rune::Tx) {
    if !editable(s) {
        return;
    }
    let form = gateway_mut(s);
    form.menu = if form.menu == Some(menu) {
        None
    } else {
        Some(menu)
    };
    let open = form.menu == Some(menu);
    let at = chosen(s, menu);
    crate::ui::focus_when_shown(
        tx,
        if open {
            option_key(menu, at)
        } else {
            menu_key(menu).to_owned()
        },
    );
}

/// A choice shown as a button with the current value; pressing it opens the
/// list under it. Up and Down change the choice in place, as a menu button
/// does on each platform.
fn menu(
    s: &App,
    which: Menu,
    label: &str,
    names: &[&str],
    at: usize,
    open: Option<Menu>,
    marked: bool,
) -> El {
    let p = &s.palette;
    let value = names.get(at).copied().unwrap_or("");
    let expanded = open == Some(which);
    let key = menu_key(which);
    let button = row()
        .key(key)
        .role("button")
        .label(format!("{label}: {value}"))
        .expanded(expanded)
        .focusable(editable(s))
        .grow(1.)
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .gap(S8)
        .center_y()
        .justify_between()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., if marked { p.danger } else { p.control_rule })
        .border_layout()
        .child(
            text(value)
                .font(BODY)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(crate::ui::icon(&crate::icons::CHEVRON_DOWN, 14., p.ink_3).a11y_hidden())
        .on_press(move |s: &mut App, tx: &mut rune::Tx| toggle(s, which, tx))
        .on_key(move |s: &mut App, event, tx| {
            if event.mods != Mods::default() {
                return false;
            }
            match &event.key {
                Key::Up | Key::Down => step(s, which, event.key == Key::Down),
                Key::Enter => {
                    if !tx.key_repeat() {
                        toggle(s, which, tx);
                    }
                }
                Key::Text(space) if space == " " => {
                    if !tx.key_repeat() {
                        toggle(s, which, tx);
                    }
                }
                _ => return false,
            }
            true
        });
    let choice = labelled(s, label, button);
    if !expanded {
        return choice;
    }
    let options = col()
        .role("listbox")
        .label(label.to_owned())
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .children(names.iter().enumerate().map(|(i, name)| {
            row()
                .key(option_key(which, i))
                .role("option")
                .label(name.to_string())
                .checked(i == at)
                .focusable(true)
                .w_full()
                .min_w(0.)
                .h(OPTION)
                .px(S10)
                .center_y()
                .fill(if i == at { p.sheet_2 } else { p.sheet })
                .hover_fill(p.sheet_2)
                .child(
                    text(*name)
                        .font(BODY)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                    choose(s, which, i);
                    gateway_mut(s).menu = None;
                    crate::ui::focus(tx, menu_key(which));
                })
                .on_key(move |s: &mut App, event, tx| {
                    if event.mods != Mods::default() {
                        return false;
                    }
                    if matches!(event.key, Key::Up | Key::Down) {
                        step(s, which, event.key == Key::Down);
                        crate::ui::focus(tx, option_key(which, chosen(s, which)));
                        tx.scroll_into_view(option_key(which, chosen(s, which)));
                        return true;
                    }
                    let pick = matches!(&event.key, Key::Enter)
                        || matches!(&event.key, Key::Text(space) if space == " ");
                    if !pick {
                        return false;
                    }
                    if !tx.key_repeat() {
                        choose(s, which, i);
                        gateway_mut(s).menu = None;
                        crate::ui::focus(tx, menu_key(which));
                    }
                    true
                })
        }));
    let shown = names.len().min(OPTIONS_SHOWN) as f32 * OPTION;
    let options = if names.len() > OPTIONS_SHOWN {
        col()
            .w_full()
            .min_w(0.)
            .h(shown + 2.)
            .scroll(ScrollSpec::default())
            .child(options)
    } else {
        options
    };
    // The open list hangs under its button, in the column the fields line
    // up on.
    col().w_full().min_w(0.).gap(S4).child(choice).child(
        row()
            .w_full()
            .min_w(0.)
            .child(el().w(LABEL_COLUMN + S12).a11y_hidden())
            .child(options.grow(1.).min_w(0.)),
    )
}
