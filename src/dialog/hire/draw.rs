//! The hire dialog's two faces: the form, with the personas over it, and the
//! steps while the hire is made.
//!
//! A form that changes a proposal may hold the proposal's own persona, from
//! the Catalog or written by the head, which the personas list first. Its
//! Made of row says what the persona picked would make the Alfonso of.

use alfonso_core::panes::details_dialog::Reading;
use alfonso_core::panes::details_dialog::harness::Label;
use alfonso_core::panes::harness_install::{Line, Opens};
use alfonso_core::panes::hire::{self as rules, Form, MadeOf, Making, Mark, PersonaAt, StartsIn};
use alfonso_core::panes::new_alfonso as steps_rules;
use alfonso_core::panes::persona_config as made_of_rules;
use alfonso_core::panes::private_personas;
use alfonso_core::wire::agent_details::{PersonaChoice, PersonaSource};
use alfonso_core::wire::harness_programs::Write;
use alfonso_core::wire::hire::{Persona, Placement};
use rune::{Color, Cursor, El, Key, Mods, TextStyle, Tx, col, el, row, text_input};

use super::{
    AVATAR, CANCEL, CLOSE, HARNESS, HIRE, MODEL, NAME, Opened, PERSONA, PROGRAM, PURPOSE, Page,
    RETRY, SEE, TAKE, another_avatar, back, editable_mut, hire, open_personas, persona_row_key,
    retry, see_made_of, take_persona,
};
use crate::creatures::PickerSize;
use crate::dialog::choose_model::{self, Of};
use crate::dialog::empty_models::{self, Why};
use crate::dialog::import049::art;
use crate::dialog::{
    BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint, Weight, foot_action, head_tile, words,
};
use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::panes::ask_dialog::proposal::paired_subtitle;
use crate::panes::commands::new_alfonso as steps;
use crate::state::{App, InWindow};
use crate::ui::scale::{
    CAPTION, CONTROL_FIELD, CONTROL_REGULAR, GROUP_ABOVE, GROUP_BELOW, RADIUS_CONTROL, S2, S4, S6,
    S8, S10, S12, S16, TEXT,
};
use crate::ui::{MEDIUM, REGULAR, icon, menu_field};

/// The Command key and Return on macOS, Ctrl and Enter elsewhere.
const HIRE_KEYS: &[&str] = if cfg!(target_os = "macos") {
    &["⌘", "Return"]
} else {
    &["Ctrl", "Enter"]
};

pub(super) fn frame(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let place = &opened.form.place;
    let (title, body, foot) = match &opened.page {
        Page::Form => (
            rules::title(&place.placement).to_owned(),
            form(s, opened),
            form_foot(s, opened),
        ),
        Page::Personas => (
            rules::PERSONA_TITLE.to_owned(),
            personas(s, opened),
            personas_foot(s),
        ),
        Page::Making(making) => (
            rules::making_title(&making.name),
            steps(s, opened, making),
            making_foot(s, opened, making),
        ),
    };
    let mut head = Head::new(s, title.clone());
    head.subtitle = Some(subtitle(opened));
    head.tile = Some(head_tile(&icons::USER_PLUS, p.info_wash, p.info));
    head.close_last = true;
    let mut foot = foot;
    // In New Alfonso's box the form takes the command list's frame: the
    // steps' crumbs for its head, the list's width, and Esc going back to
    // the projects.
    let (head, width, body) = match opened.steps() {
        Some(flow) => {
            if matches!(opened.page, Page::Form) {
                foot.escape_action(steps_rules::BACK);
            }
            (
                Head::field(steps::hire_head(s, flow, &title)),
                crate::panes::commands::WIDTH,
                steps::step(flow, body),
            )
        }
        None => (head, rules::WIDTH, body),
    };
    let (label, body) = if let Some(why) = opened.stale(s) {
        if matches!(opened.page, Page::Making(_)) {
            foot.actions.truncate(1);
        }
        (
            format!("{title}. {why}"),
            col()
                .w_full()
                .min_w(0.)
                .child(
                    words(why, NOTE_SIZE, REGULAR, p.danger)
                        .key("hire-stale")
                        .px(S16 + S4)
                        .py(S8),
                )
                .child(body),
        )
    } else {
        (title, body)
    };
    Frame {
        width,
        label,
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// The line under the title. A paired proposal's changed form names the
/// computer that filed the proposal first; a new hire's names its computer
/// in its own row. The personas over the form and
/// the steps of the hire keep the line they had.
fn subtitle(opened: &Opened) -> String {
    let rest = rules::subtitle(&opened.form.place);
    if opened.is_paired() && opened.changed.is_some() && matches!(opened.page, Page::Form) {
        paired_subtitle(opened.computer_name(), &rest)
    } else {
        rest
    }
}

fn button(
    s: &App,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(
        s,
        key,
        label,
        if enabled { weight } else { Weight::Preparing },
    )
    .bind(|el| {
        el.focusable(enabled)
            .disabled(!enabled)
            .tab_index(BODY_TAB)
            .keyboard_focus_only()
            .press_on_return()
            .cursor(if enabled {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .on_press(action)
    })
}

/// What a row of the form holds, and how high its first line or control is.
/// The row's caption stands level with the middle of that, however much
/// stands under it.
struct Held {
    first: f32,
    content: El,
}

/// How high a line of a value and of the quieter words under it is.
const VALUE_LINE: f32 = VALUE_SIZE * LINE_HEIGHT;
const NOTE_LINE: f32 = NOTE_SIZE * LINE_HEIGHT;
/// The room over a value's first line that puts it level with the button at
/// the row's end.
const BESIDE_BUTTON: f32 = (CONTROL_REGULAR - VALUE_LINE) / 2.;

/// One row of the form: its caption, then what it holds.
fn labelled(s: &App, key: &'static str, label: &str, held: Held) -> El {
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S16)
        .px(20.)
        .py(S10)
        .child(row().w(120.).h(held.first).center_y().child(words(
            label,
            VALUE_SIZE,
            REGULAR,
            s.palette.ink_3,
        )))
        .child(col().grow(1.).min_w(0.).shrink().child(held.content))
}

/// A value with a button at the end of its first line.
fn beside_button(value: El, button: Option<El>) -> Held {
    let Some(button) = button else {
        return Held {
            first: VALUE_LINE,
            content: value,
        };
    };
    Held {
        first: CONTROL_REGULAR,
        content: row()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .items_start()
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .min_h(CONTROL_REGULAR)
                    .pt(BESIDE_BUTTON)
                    .child(value),
            )
            .child(button),
    }
}

/// Quieter words alone in a row, such as those said while it is read.
fn note_alone(note: El) -> Held {
    Held {
        first: NOTE_LINE,
        content: note,
    }
}

fn field(s: &InWindow, edit: &rune::TextEdit, key: &'static str, label: &str) -> El {
    let p = &s.palette;
    text_input(edit, TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
        .key(key)
        .label(label)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .w_full()
        .min_w(0.)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.picked_rule_strong)
        .tab_index(BODY_TAB)
}

/// A control can still be in the event queue after a form has been replaced.
fn for_form(
    opened: &Opened,
    action: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> impl Fn(&mut App, &mut Tx) + Clone + 'static {
    let opening = opened.opening().to_owned();
    move |s, tx| {
        if super::opened(s, tx.window_key()).is_some_and(|held| {
            held.opening() == opening && held.stale(s).is_none() && !held.checking()
        }) {
            action(s, tx);
        }
    }
}

/// Selection and Copy still need the real editor on a read-only form. An
/// event queued by its editable predecessor must pass the live check instead.
fn field_owner<'a>(
    s: &'a mut App,
    window: impl crate::state::Which,
    opening: &str,
    read_only: bool,
) -> Option<&'a mut Opened> {
    if read_only {
        super::opened_mut(s, window).filter(|held| held.opening() == opening)
    } else {
        editable_mut(s, window, opening)
    }
}

/// The room over the first line of the box that says what the Fonso is in
/// charge of.
const PURPOSE_ABOVE: f32 = S8;

fn form(s: &InWindow, opened: &Opened) -> El {
    let window = s.id();
    let p = &s.palette;
    let form = &opened.form;
    let cto = matches!(form.place.placement, Placement::Cto { .. });
    let stale = opened.stale(s).is_some() || opened.checking();
    let edit = opened.opening().to_owned();
    let changed = edit.clone();
    let purpose = field(s, &opened.purpose, PURPOSE, rules::IN_CHARGE_OF)
        .read_only(stale)
        .placeholder(rules::PURPOSE_PLACEHOLDER, p.ink_3)
        .min_h(64.)
        .py(PURPOSE_ABOVE)
        .autofocus()
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                field_owner(s, window, &edit, stale).map(|opened| &mut opened.purpose)
            })
        })
        .on_input_change(move |s: &mut App, _| {
            if let Some(opened) = editable_mut(s, window, &changed) {
                opened.form.edited();
                opened.changed_material();
            }
        });
    let edit = opened.opening().to_owned();
    let changed = edit.clone();
    let name = field(s, &opened.name, NAME, rules::NAME)
        .read_only(stale)
        .single_line()
        .h(CONTROL_FIELD)
        .align_y(rune::Align::Center)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                field_owner(s, window, &edit, stale).map(|opened| &mut opened.name)
            })
        })
        .on_input_change(move |s: &mut App, _| {
            if let Some(opened) = editable_mut(s, window, &changed) {
                opened.form.edited();
                opened.changed_material();
            }
        });
    let persona = if let Some(own) = form.proposal_persona() {
        let (value, line) = proposal_words(s, opened, own);
        col()
            .min_w(0.)
            .child(words(value, 13., REGULAR, p.ink))
            .children(line.map(|line| words(line, 12., REGULAR, p.ink_3)))
            .children(form.picked_lists().iter().map(|(list, picked)| {
                let picked = if picked.is_empty() {
                    "\u{2014}".to_owned()
                } else {
                    picked.join(", ")
                };
                words(format!("{list}: {picked}"), 12., REGULAR, p.ink_3)
            }))
    } else {
        match (&form.personas, form.persona()) {
            (_, Some(choice)) => col()
                .min_w(0.)
                .child(words(form.persona_title(choice), 13., REGULAR, p.ink))
                .child(words(rules::persona_line(choice), 12., REGULAR, p.ink_3)),
            (Reading::Failed, None) => {
                col().child(words(rules::NO_PERSONAS, 12., REGULAR, p.danger))
            }
            (Reading::Read(_), None) => {
                col().child(words("Choose a persona.", TEXT.size, TEXT.weight, p.ink_3))
            }
            _ => col().child(words(rules::READING_PERSONAS, 12., REGULAR, p.ink_3)),
        }
    };
    let persona = beside_button(
        persona,
        Some(
            button(
                s,
                PERSONA,
                rules::CHANGE,
                Weight::Plain,
                !stale && (form.persona_at().is_some() || !form.persona_order().is_empty()),
                for_form(opened, open_personas),
            )
            .into_control(),
        ),
    );
    let note = form
        .refused()
        .map(|words| (words.to_owned(), true))
        .or_else(|| {
            form.blocked(&opened.purpose.text, &opened.name.text)
                .filter(|_| !opened.purpose.text.is_empty() || !opened.name.text.is_empty())
                .filter(|reason| {
                    *reason != rules::READING_PERSONAS
                        && *reason != private_personas::READING_VERSIONS
                        && !rules::start::row_says(reason)
                        // With none to pick, the row says why instead.
                        && (*reason != rules::PICK_MODEL || form.lists_models())
                })
                .map(|reason| (reason.to_owned(), false))
        });
    col()
        .w_full()
        .min_w(0.)
        .py(S8)
        .child(labelled(
            s,
            "hire-purpose-row",
            rules::IN_CHARGE_OF,
            Held {
                // Past the box's border and the room over its words.
                first: 2. * (1. + PURPOSE_ABOVE) + VALUE_LINE,
                content: purpose,
            },
        ))
        .child(labelled(
            s,
            "hire-name-row",
            rules::NAME,
            Held {
                first: CONTROL_FIELD,
                content: name,
            },
        ))
        .child(labelled(
            s,
            "hire-avatar-row",
            rules::AVATAR,
            avatar_row(s, opened),
        ))
        .children(super::elsewhere::row(s, opened).map(|shown| {
            labelled(
                s,
                "hire-computer-row",
                rules::computers::COMPUTER,
                computer(s, opened, shown),
            )
        }))
        .child(labelled(s, "hire-persona-row", rules::PERSONA, persona))
        .child(labelled(
            s,
            "hire-made-of-row",
            made_of_rules::MADE_OF,
            made_of(s, opened),
        ))
        .child(labelled(
            s,
            "hire-runs-row",
            rules::RUNS_ON,
            runs_on(s, opened),
        ))
        .child(if let Some(paired) = form.paired_folder_row() {
            let (key, label) = if cto {
                ("hire-works-row", rules::WORKS_IN)
            } else {
                ("hire-start-row", rules::STARTS_IN)
            };
            labelled(
                s,
                key,
                label,
                folder_row(
                    s,
                    opened,
                    paired.value.map(str::to_owned),
                    paired.note,
                    paired.warning,
                    paired.changeable,
                ),
            )
        } else {
            match form.starts_in() {
                Some(shown) => labelled(
                    s,
                    "hire-start-row",
                    rules::STARTS_IN,
                    starts_in(s, opened, shown),
                ),
                None => labelled(
                    s,
                    "hire-works-row",
                    rules::WORKS_IN,
                    beside_button(
                        col()
                            .min_w(0.)
                            .gap(S2)
                            .child(
                                words(rules::folder_words(&form.place), 13., REGULAR, p.ink)
                                    .wrap_anywhere(),
                            )
                            .child(words(rules::WORKS_IN_NOTE, 12., REGULAR, p.ink_3)),
                        None,
                    ),
                ),
            }
        })
        .children(
            (form.picks_reports_to() || (cto && opened.is_paired())).then(|| {
                labelled(
                    s,
                    "hire-reports-row",
                    rules::REPORTS_TO,
                    if opened.is_paired() {
                        beside_button(
                            words(alfonso_core::panes::heads::YOU, VALUE_SIZE, REGULAR, p.ink),
                            None,
                        )
                    } else {
                        reports_to(s, form)
                    },
                )
            }),
        )
        .children(note.filter(|_| !stale).map(|(note, refused)| {
            if refused
                && !opened.is_paired()
                && let Some(first) = form.refusal_before_setup()
                && crate::ui::setup_offer::can_offer(s)
            {
                let line = crate::ui::setup_offer::cannot_ask(s, first, &note);
                return col()
                    .w_full()
                    .px(S16 + S4)
                    .pt(S4)
                    .child(crate::ui::setup_offer::element(
                        s,
                        "hire-setup-operator-prompt",
                        &line,
                        |note| {
                            words(note.to_owned(), NOTE_SIZE, REGULAR, p.danger).key("hire-note")
                        },
                    ));
            }
            words(note, 12., REGULAR, if refused { p.danger } else { p.ink_3 })
                .key("hire-note")
                .px(20.)
                .pt(S4)
        }))
}

/// The size of a form row's value, such as a folder's path, and of the
/// quieter line under it, as the form's other rows draw them.
const VALUE_SIZE: f32 = 13.;
const NOTE_SIZE: f32 = 12.;

/// The Starts in row of a project's form: the folder the chat starts in,
/// its whole path wrapped, with Change… beside it where there is a choice
/// to make, and the line under it; or, once Change… has opened them, the
/// project's folders in its own order, the one chosen checked and the first
/// marked Default, which the arrows move through.
fn starts_in(s: &InWindow, opened: &Opened, shown: StartsIn<'_>) -> Held {
    let (note, warns) = match shown {
        StartsIn::NoneHere => super::elsewhere::nowhere(s, opened),
        _ => None,
    }
    .unwrap_or_else(|| shown.note());
    // Another computer may still say it has the folder: no dash before it
    // answers.
    let shown = if warns || shown != StartsIn::NoneHere {
        shown
    } else {
        StartsIn::Reading
    };
    folder_row(s, opened, shown.value(), note, warns, shown.changeable())
}

fn folder_row(
    s: &InWindow,
    opened: &Opened,
    value: Option<String>,
    note: String,
    warns: bool,
    changeable: bool,
) -> Held {
    let p = &s.palette;
    let form = &opened.form;
    let note = words(
        note,
        NOTE_SIZE,
        REGULAR,
        if warns { p.danger } else { p.ink_3 },
    );
    if let Some(on) = form.choosing_folder() {
        let choices = form
            .folder_choices()
            .into_iter()
            .enumerate()
            .map(|(at, choice)| folder_choice(s, opened, at, choice, at == on));
        let content = col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .child(
                col()
                    .key("hire-start-folders")
                    .role("radiogroup")
                    .label(rules::STARTS_IN)
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .children(choices),
            )
            .child(note);
        return Held {
            first: 2. * S6 + VALUE_LINE,
            content,
        };
    }
    if value.is_none() && !changeable {
        return note_alone(note);
    }
    let change = changeable.then(|| {
        button(
            s,
            super::START_CHANGE,
            rules::CHANGE,
            Weight::Plain,
            opened.stale(s).is_none() && !opened.checking() && super::elsewhere::current(s, opened),
            for_form(opened, super::open_folders),
        )
        .into_control()
        .label(format!("{}, {}", rules::STARTS_IN, rules::CHANGE))
    });
    let Held { first, content } = beside_button(
        words(value.unwrap_or_default(), VALUE_SIZE, REGULAR, p.ink).wrap_anywhere(),
        change,
    );
    Held {
        first,
        content: col().w_full().min_w(0.).gap(S6).child(content).child(note),
    }
}

/// One folder in the open list: a press or Return chooses it.
fn folder_choice(
    s: &App,
    opened: &Opened,
    at: usize,
    choice: rules::start::Choice<'_>,
    on: bool,
) -> El {
    let p = &s.palette;
    let spoken = if choice.default {
        format!("{}, {}", choice.path, rules::start::DEFAULT)
    } else {
        choice.path.to_owned()
    };
    row()
        .key(super::folder_key(at))
        .role("radio")
        .label(spoken)
        .checked(choice.picked)
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .tab_index(BODY_TAB)
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S10)
        .py(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(if on { p.sheet_3 } else { p.sheet })
        .hover(p.sheet_2)
        .cursor(Cursor::Pointer)
        .child(
            el().w(S16)
                .center()
                .a11y_hidden()
                .children(choice.picked.then(|| icon(&icons::CHECK, 13., p.ink))),
        )
        .child(
            words(choice.path, VALUE_SIZE, REGULAR, p.ink)
                .wrap_anywhere()
                .grow(1.)
                .shrink()
                .a11y_hidden(),
        )
        .children(
            choice
                .default
                .then(|| words(rules::start::DEFAULT, NOTE_SIZE, REGULAR, p.ink_3).a11y_hidden()),
        )
        .on_press(for_form(opened, move |s, tx| {
            super::choose_folder(s, at, tx)
        }))
}

/// The Reports to row of a workspace head's form: "You", or the workspace
/// head it goes under with its avatar, what that means under it, and
/// Change…, which opens the menu of choices.
fn reports_to(s: &InWindow, form: &Form) -> Held {
    let p = &s.palette;
    let head = form.place.head.as_ref();
    let who = match head {
        Some(head) => row()
            .min_w(0.)
            .gap(S8)
            .center_y()
            .children(
                s.agent(&head.id)
                    .map(|agent| crate::ui::avatar(s, agent, 20.).a11y_hidden()),
            )
            .child(
                words(&head.name, 13., REGULAR, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
        None => row().child(words(alfonso_core::panes::heads::YOU, 13., REGULAR, p.ink)),
    };
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(super::REPORTS_TO));
    let change = crate::menu::trigger(
        button(
            s,
            super::REPORTS_TO,
            rules::CHANGE,
            Weight::Plain,
            true,
            super::open_reports_to,
        )
        .into_control()
        .label(format!("{}, {}", rules::REPORTS_TO, rules::CHANGE)),
        menu_open,
    );
    let line = words(rules::reports_to_line(head), 12., REGULAR, p.ink_3);
    beside_button(col().min_w(0.).child(who).child(line), Some(change))
}

/// The words for the proposal's own persona, as its card says them without
/// what approving does: written by the head that proposed it, on a persona
/// Prefrontal lists, or published in the Catalog.
fn proposal_words(s: &App, opened: &Opened, own: &Persona) -> (String, Option<String>) {
    let base = match own {
        Persona::Composed(composed) => {
            composed
                .extends
                .as_deref()
                .and_then(|base| match &opened.form.personas {
                    Reading::Read(read) => read
                        .choices
                        .iter()
                        .find(|choice| choice.persona.id == base)
                        .map(|choice| choice.persona.title.clone()),
                    _ => None,
                })
        }
        _ => None,
    };
    let publisher = match own {
        Persona::Catalog(package) if !opened.is_paired() => s
            .data
            .cloud_catalog
            .packages
            .iter()
            .flatten()
            .find(|listed| listed.name == package.package)
            .map(alfonso_core::panes::catalog::publisher),
        _ => None,
    };
    let known = rules::proposal::Known {
        title: base.as_deref().map(|title| (title, None)),
        publisher: publisher.as_deref(),
    };
    let proposer = opened.proposer.as_deref().unwrap_or_default();
    rules::proposal::persona_words(own, known, proposer, false)
}

/// The Avatar row: the creature the new Alfonso is made with, at the size
/// the import sheet's project page draws one, with Another avatar and
/// Change… beside it, as that page offers them; or, while it is open, the
/// creature picker in their place.
fn avatar_row(s: &App, opened: &Opened) -> Held {
    if let Some(editor) = super::avatar::editor(s, opened) {
        return Held {
            first: CONTROL_FIELD,
            content: editor,
        };
    }
    let content = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(art::creature_button(
            opened.art.paint(opened.form.avatar(), PickerSize::Tile),
            alfonso_core::panes::details_dialog::CHANGE_AVATAR.into(),
            for_form(opened, super::avatar::open),
        ))
        .child(art::another_button(
            s,
            AVATAR.into(),
            alfonso_core::panes::import049::ANOTHER_AVATAR.into(),
            for_form(opened, another_avatar),
        ))
        .child(art::change_button(
            s,
            super::avatar::CHANGE.into(),
            alfonso_core::panes::details_dialog::CHANGE_AVATAR.into(),
            for_form(opened, super::avatar::open),
        ));
    Held {
        first: f32::from(PickerSize::Tile.points()),
        content,
    }
}

/// The Made of row: what the persona picked would make the Alfonso of, and
/// See… to read it whole; or why that doesn't show.
fn made_of(s: &App, opened: &Opened) -> Held {
    let p = &s.palette;
    match opened.form.made_of() {
        MadeOf::Read(read) => beside_button(
            words(made_of_rules::made_of(read), VALUE_SIZE, REGULAR, p.ink),
            Some(
                button(
                    s,
                    SEE,
                    rules::SEE,
                    Weight::Plain,
                    opened.stale(s).is_none() && !opened.checking(),
                    for_form(opened, see_made_of),
                )
                .into_control(),
            ),
        ),
        MadeOf::Reading => note_alone(words(made_of_rules::READING, 12., REGULAR, p.ink_3)),
        MadeOf::Words(why, failed) => note_alone(words(
            why,
            12.,
            REGULAR,
            if failed { p.danger } else { p.ink_3 },
        )),
    }
}

/// The Computer row: the computer that takes the hire, and under it what
/// that means and which others can't take it. With no other to choose the
/// name stands as plain words.
fn computer(s: &InWindow, opened: &Opened, shown: rules::computers::Row) -> Held {
    let p = &s.palette;
    let whole = |label: &str| crate::ui::computer_spoken(s, label);
    let spoken = shown.own_name.as_ref().map_or_else(
        || whole(&shown.name),
        |own| format!("{}, {}", shown.name, whole(own)),
    );
    let name = row()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .gap(S6)
        .child(crate::ui::computer_name(s, &shown.name, |part| {
            words(part, VALUE_SIZE, MEDIUM, p.ink)
        }))
        .children(shown.own_name.as_ref().map(|own| {
            crate::ui::computer_name(s, own, |part| words(part, VALUE_SIZE, REGULAR, p.ink_3))
        }));
    let first = if shown.picks {
        CONTROL_FIELD
    } else {
        VALUE_LINE
    };
    let value = if shown.picks {
        let open = std::rc::Rc::new(for_form(opened, super::elsewhere::open_menu));
        let by_key = open.clone();
        let menu_open = s
            .window()
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(super::elsewhere::COMPUTER));
        crate::menu::trigger(
            face(menu_field::face(p, true, name))
                .key(super::elsewhere::COMPUTER)
                .label(format!("{}, {spoken}", rules::computers::COMPUTER))
                .on_press(move |s: &mut App, tx: &mut Tx| open(s, tx))
                .on_key(move |s: &mut App, ev, tx| {
                    let opens = matches!(&ev.key, Key::Enter)
                        || matches!(&ev.key, Key::Text(text) if text == " ");
                    if !opens || ev.mods != Mods::default() {
                        return false;
                    }
                    if !tx.key_repeat() {
                        by_key(s, tx);
                    }
                    true
                }),
            menu_open,
        )
    } else {
        name.key("hire-computer-name")
    };
    let content = col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(value)
        .child(words(
            shown.note,
            NOTE_SIZE,
            REGULAR,
            if shown.warning { p.danger } else { p.ink_3 },
        ))
        .children(
            shown
                .left_out
                .map(|line| words(line, NOTE_SIZE, REGULAR, p.ink_3).key("hire-computer-others")),
        );
    Held { first, content }
}

/// Puts one of the form's menu fields in the dialog's order of Tab.
fn face(field: El) -> El {
    field.tab_index(BODY_TAB).keyboard_focus_only()
}

/// A dropdown of the Runs on row, opened into a menu of choices with the
/// current one checked and highlighted: the arrows move through the menu,
/// Return or Space picks, and Esc closes it.
fn dropdown(
    s: &InWindow,
    key: &'static str,
    label: &'static str,
    shown: &Label,
    open: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(key));
    crate::menu::trigger(choice(s, key, label, shown, None, open), menu_open)
}

/// A field of the Runs on row. A press, or Return or Space while it holds the
/// keyboard, opens its choices. A choice's detail is a line under it, such as
/// a model's provider and billing; the face grows to hold it, and a screen
/// reader hears it once, in the label.
fn choice(
    s: &InWindow,
    key: &'static str,
    label: &'static str,
    shown: &Label,
    note: Option<&str>,
    open: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let open = std::rc::Rc::new(open);
    let by_key = open.clone();
    let field =
        menu_field::choice_with_note(&s.palette, &shown.name, note, shown.detail.as_deref(), true);
    let mut spoken = shown.spoken();
    if let Some(note) = note {
        spoken = spoken.replacen(&shown.name, &format!("{}, {note}", shown.name), 1);
    }
    face(field)
        .key(key)
        .label(format!("{label}, {spoken}"))
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, tx))
        .on_key(move |s: &mut App, ev, tx| {
            let opens =
                matches!(&ev.key, Key::Enter) || matches!(&ev.key, Key::Text(text) if text == " ");
            if !opens || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                by_key(s, tx);
            }
            true
        })
}

/// The menu for the dropdown `key`, offering `rows` (each a place to pick and
/// its words) with `checked` marked and highlighted; picking one calls `pick`
/// with its place.
fn menu(
    opening: &str,
    key: &'static str,
    label: &'static str,
    rows: Vec<(usize, String)>,
    checked: Option<usize>,
    pick: impl Fn(&mut Form, usize) -> bool + Copy + 'static,
) -> crate::menu::Opened {
    let items = rows
        .into_iter()
        .map(|(at, row)| {
            let opening = opening.to_owned();
            crate::menu::Item::action(row, move |s: &mut App, tx: &mut Tx| {
                if super::opened(s, tx.window_key()).is_some_and(|held| {
                    matches!(held.page, Page::Form) && held.opening() == opening && !held.checking()
                }) && let Some(opened) = editable_mut(s, tx.window_key(), &opening)
                    && pick(&mut opened.form, at)
                {
                    opened.picked();
                    tx.instant();
                }
            })
        })
        .collect();
    crate::menu::Opened::new(key.into(), label, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
}

fn open_harnesses(s: &mut App, tx: &mut Tx) {
    if let Some(place) = super::opened(s, tx.window_key()).map(super::Opened::program_place) {
        crate::source::programs::look(s, &place);
    }
    let Some(opened) = super::opened(s, tx.window_key())
        .filter(|opened| opened.stale(s).is_none() && !opened.checking())
    else {
        return;
    };
    let form = &opened.form;
    let place = opened.program_place();
    let listed = crate::source::programs::list(s, &place);
    if listed != crate::source::programs::List::Older {
        let opening = opened.opening().to_owned();
        return crate::menu::programs::choices(
            HARNESS,
            place,
            listed,
            (!form.waiting_for_program()).then(|| form.harness()),
            false,
            move |s, tx, at, name| {
                if let Some(index) = rules::HARNESSES.iter().position(|&h| h == name)
                    && let Some(opened) = editable_mut(s, tx.window_key(), &opening)
                    && opened.program_place() == *at
                    && matches!(opened.page, Page::Form)
                    && !opened.checking()
                    && opened.form.pick_harness(index)
                {
                    opened.picked();
                    tx.instant();
                }
            },
        )
        .show(s, tx);
    }
    let rows = form.harness_rows().into_iter().enumerate().collect();
    let checked = Some(form.harness_at());
    menu(
        opened.opening(),
        HARNESS,
        rules::HARNESS_MENU,
        rows,
        checked,
        Form::pick_harness,
    )
    .show(s, tx);
}

/// The dialog the model is chosen in, over the form.
pub(super) fn open_models(s: &mut App, tx: &mut Tx) {
    let Some(opening) = super::opened(s, tx.window_key())
        .filter(|opened| opened.stale(s).is_none() && !opened.checking())
        .map(|opened| opened.opening().to_owned())
    else {
        return;
    };
    choose_model::open(s, Of::Hire(opening), MODEL.to_owned(), tx);
}

const HARNESS_WIDTH: f32 = 180.;
/// How high the program and its model stand with the line under them. The row
/// keeps this height while it reads the models and when there are none, so
/// that nothing under it moves.
const RUNS_ON_LEAST: f32 = menu_field::TWO_LINES + S8 + NOTE_LINE;

/// The harness and a model it runs, side by side as two fields, with what
/// the model list holds under them; or, with no model to pick, the harness
/// alone and why there is none.
fn runs_on(s: &InWindow, opened: &Opened) -> Held {
    let p = &s.palette;
    let form = &opened.form;
    let harness = Label {
        name: match crate::source::programs::list(s, &opened.program_place()) {
            crate::source::programs::List::Read(_) if form.waiting_for_program() => {
                "Choose a program…".into()
            }
            list => list.label(form.harness(), false),
        },
        detail: None,
    };
    let program = dropdown(
        s,
        HARNESS,
        rules::HARNESS_MENU,
        &harness,
        for_form(opened, open_harnesses),
    );
    let mut line = opened.program_line(s).map(|says| says.line);
    let held = if form.waiting_for_program() {
        // Where it will stand once the computer has said what it runs.
        col().w_full().min_w(0.).child(program.w(HARNESS_WIDTH))
    } else if let Some(why) = no_model(s, opened, &mut line) {
        empty_models::draw(s, program, why)
    } else {
        let model = if let Some((reading, _)) = form.models_notice() {
            // As the field will stand once the list is there.
            menu_field::choice(p, reading, None, false)
                .key("hire-model-reading")
                .label(format!("{}, {reading}", rules::MODEL_MENU))
        } else {
            // A paired computer can offer models without offering the one in
            // the proposal. Leave the field on without picking for the person.
            choose_model::opener(choice(
                s,
                MODEL,
                rules::MODEL_MENU,
                &form
                    .model_label(&s.data.model_names)
                    .unwrap_or_else(|| Label {
                        name: "Choose a model…".into(),
                        detail: None,
                    }),
                form.model_effort_note(),
                for_form(opened, open_models),
            ))
        };
        let fields = row()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .items_start()
            // The harness is narrower than the model beside it, whose names are longer.
            .child(program.w(HARNESS_WIDTH))
            .child(model.grow(1.));
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(fields)
            .children(form.lists_models().then(|| {
                words(
                    rules::only_models(form.harness()),
                    NOTE_SIZE,
                    REGULAR,
                    p.ink_3,
                )
                .key("hire-models-listed")
            }))
    };
    Held {
        first: CONTROL_FIELD,
        content: col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(held.min_h(RUNS_ON_LEAST))
            .children(line.map(|says| program_line(s, opened, says))),
    }
}

/// Why there is no model to pick; none while there is one, and while the list
/// is still read. Where that is for want of the program itself, takes the line
/// about it out of `program`: it is said once.
fn no_model(s: &InWindow, opened: &Opened, program: &mut Option<Line>) -> Option<Why> {
    if opened.program_before_models(s) {
        let says = program.take()?;
        return Some(Why {
            key: Some(PROGRAM_LINE.into()),
            button: install(s, opened, &says),
            words: says.words,
            ..Why::default()
        });
    }
    if let Some(notice) = opened.empty_models(s) {
        if !notice.withheld.is_empty() {
            let (words, groups) = (notice.words, notice.withheld);
            return Some(Why::withheld(s, words, "hire-keys-withheld", &groups));
        }
        let page = notice.open.filter(|_| opened.model_settings());
        return Some(Why {
            words: match page {
                Some(_) => notice.words,
                None => notice.in_full(),
            },
            button: page.map(|page| {
                empty_models::button(
                    s,
                    super::MODELS_OPEN,
                    page.label(),
                    for_form(opened, move |s, tx| super::open_model_settings(s, page, tx)),
                )
                .tab_index(BODY_TAB)
            }),
            ..Why::default()
        });
    }
    let (words, _) = opened.form.models_notice().filter(|(_, failed)| *failed)?;
    Some(Why {
        words: words.to_owned(),
        failed: true,
        ..Why::default()
    })
}

/// The key of the words that say the program isn't ready.
const PROGRAM_LINE: &str = "hire-program-line";

/// The line under the model that says its program isn't ready, with the
/// button that opens the question whether to install it.
fn program_line(s: &InWindow, opened: &Opened, says: Line) -> El {
    let install = install(s, opened, &says);
    row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(
            words(&says.words, TEXT.size, TEXT.weight, s.palette.ink_2)
                .key(PROGRAM_LINE)
                .role("status")
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
        .children(install)
}

/// The button that opens the question whether to install the program.
fn install(s: &InWindow, opened: &Opened, says: &Line) -> Option<El> {
    says.button
        .as_ref()
        // The settings would open behind this form, so nothing leads there.
        .filter(|(_, opens)| *opens == Opens::Install)
        .zip(opened.program_here())
        .map(|((label, _), harness)| {
            button(
                s,
                PROGRAM,
                label,
                Weight::Plain,
                true,
                move |s: &mut App, tx: &mut Tx| {
                    crate::dialog::harness_program::open(
                        s,
                        harness,
                        Write::Install,
                        false,
                        PROGRAM,
                        tx,
                    );
                },
            )
            .into_control()
        })
}

/// A pointer release goes to the handler at its current path. A changed
/// review retires the path but keeps the button's name for keyboard focus.
fn dispatch_button(
    s: &App,
    control: super::DispatchControl,
    key: &'static str,
    label: &str,
) -> FootAction {
    let parent = control.press_key();
    button(s, key, label, Weight::Primary, true, move |s, tx| {
        control.activate(s, tx)
    })
    .bind(|button| row().key(parent).child(button))
}

fn form_foot(s: &InWindow, opened: &Opened) -> Foot {
    if super::restart::required(s) {
        use super::restart;
        let mut foot = Foot::new([(&["Tab"][..], rules::NEXT_HINT)]);
        let (note, enabled) = restart::offer(s, opened);
        foot.note = Some(note.into());
        foot.note_wraps = true;
        let opening = opened.opening().to_owned();
        foot.actions = vec![button(
            s,
            restart::SAVE,
            "Save draft and reopen Alfonso",
            Weight::Primary,
            enabled,
            move |s, tx| restart::save(s, tx, &opening),
        )];
        return foot;
    }
    let hints: [Hint; 2] = [(&["Tab"], rules::NEXT_HINT), (HIRE_KEYS, rules::HIRE_HINT)];
    let mut foot = Foot::new(hints);
    foot.cancel = true;
    let label = rules::hire_button(&opened.name.text);
    opened.note_drawn_choices();
    let primary = if opened.dispatch.is_some() {
        if opened.checking() {
            foot.note = Some("Checking…".into());
        }
        let control = super::dispatch_control(s, opened, false);
        opened.note_presented(control.as_ref());
        match control {
            Some(control) => dispatch_button(s, control, HIRE, &label),
            None => button(s, HIRE, &label, Weight::Primary, false, |_, _| {}),
        }
    } else {
        // While a creature is being chosen, Hire waits for Use or Cancel.
        let ready = opened
            .form
            .blocked(&opened.purpose.text, &opened.name.text)
            .is_none()
            && opened.choosing.is_none()
            && opened.program_line(s).is_none()
            && opened.program_ready(s)
            && opened.stale(s).is_none();
        button(
            s,
            HIRE,
            &label,
            Weight::Primary,
            ready,
            for_form(opened, hire),
        )
    };
    if let Some(says) = opened.program_line(s) {
        foot.note = Some(says.foot);
        foot.note_wraps = true;
    }
    foot.actions = vec![
        button(
            s,
            CANCEL,
            rules::CANCEL,
            Weight::Plain,
            true,
            crate::dialog::close,
        ),
        primary,
    ];
    foot
}

fn personas(s: &InWindow, opened: &Opened) -> El {
    let private =
        |choice: &PersonaChoice| matches!(choice.persona.source, PersonaSource::Local { .. });
    let (own, rest): (Vec<_>, Vec<_>) = opened
        .form
        .persona_rows()
        .into_iter()
        .partition(|(_, choice, _)| private(choice));
    let row = |(at, choice, picked): (usize, &PersonaChoice, bool)| {
        persona_choice(
            s,
            opened,
            PersonaAt::Choice(at),
            opened.form.persona_title(choice).to_owned(),
            rules::persona_line(choice),
            picked,
        )
    };
    let waiting = opened.form.private_waiting();
    col()
        .key("hire-personas")
        .role("radiogroup")
        .label(rules::PERSONA_TITLE)
        .w_full()
        .min_w(0.)
        .padding(S12)
        .gap(S4)
        .children(opened.form.proposal_row().map(|(own, picked)| {
            let (title, line) = proposal_words(s, opened, own);
            persona_choice(
                s,
                opened,
                PersonaAt::Proposal,
                title,
                line.unwrap_or_default(),
                picked,
            )
        }))
        .children(opened.form.asked_row().map(|(asked, picked)| {
            persona_choice(
                s,
                opened,
                PersonaAt::Asked,
                asked.persona.title.clone(),
                rules::persona_line(asked),
                picked,
            )
        }))
        .children(rest.into_iter().map(row))
        // The private ones stand apart, under the words the page that gives
        // a Fonso another persona has over its list.
        .children((!own.is_empty() || !waiting.is_empty()).then(|| {
            words(
                private_heading(s, opened).to_uppercase(),
                CAPTION.size,
                CAPTION.weight,
                s.palette.ink_3,
            )
            .key("hire-personas-private")
            .role("heading")
            .px(S12)
            .pt(GROUP_ABOVE)
            // The list's own gap is part of the room under the heading.
            .pb(GROUP_BELOW - S4)
        }))
        .children(own.into_iter().map(row))
        .children(
            waiting
                .into_iter()
                .enumerate()
                .map(|(at, (title, why))| persona_waiting(s, at, title, why)),
        )
}

/// Where the private personas are: "On this computer", or on the paired one
/// the form is for.
fn private_heading(s: &App, opened: &Opened) -> String {
    let computer = opened
        .is_paired()
        .then(|| opened.computer_name().or_else(|| opened.listed_computer(s)))
        .map_or("this computer", |name| name.unwrap_or("that computer"));
    format!("On {computer}")
}

/// A private persona that can't be picked, with why in the place of its
/// description.
fn persona_waiting(s: &App, at: usize, title: &str, why: std::borrow::Cow<'static, str>) -> El {
    let p = &s.palette;
    col()
        .key(format!("hire-persona-waiting-{at}"))
        .role("radio")
        .label(format!("{title}, {why}"))
        .checked(false)
        .disabled(true)
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S8)
        .gap(S2)
        .radius(8.)
        .border(1., p.rule)
        .border_layout()
        .child(words(title, 13., MEDIUM, p.ink_3))
        .child(words(why.into_owned(), 12., REGULAR, p.ink_3))
}

/// One persona among those to pick from, drawn as Prefrontal's choices are.
fn persona_choice(
    s: &App,
    opened: &Opened,
    at: PersonaAt,
    title: String,
    line: String,
    picked: bool,
) -> El {
    let p = &s.palette;
    col()
        .key(persona_row_key(at))
        .role("radio")
        .label(title.clone())
        .checked(picked)
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S8)
        .gap(S2)
        .radius(8.)
        .border(1., if picked { p.picked_rule_strong } else { p.rule })
        .border_layout()
        .fill(if picked { p.picked_wash } else { p.sheet })
        .hover(p.sheet_2)
        .cursor(Cursor::Pointer)
        .child(words(title, 13., MEDIUM, p.ink))
        .child(words(line, 12., REGULAR, p.ink_3))
        .on_press(for_form(opened, move |s, tx| take_persona(s, at, tx)))
}

fn personas_foot(s: &InWindow) -> Foot {
    let hints: [Hint; 2] = [
        (&["↑", "↓"], rules::PERSONA),
        (&["Return"], rules::TAKE_HINT),
    ];
    let mut foot = Foot::new(hints);
    foot.escape_action(rules::BACK);
    foot.actions = vec![button(
        s,
        TAKE,
        rules::BACK,
        Weight::Plain,
        true,
        |s, tx| {
            back(s, tx);
        },
    )];
    foot
}

fn mark(s: &App, mark: Mark) -> El {
    let p = &s.palette;
    let (glyph, ink): (&'static rune::Icon, Color) = match mark {
        Mark::Done => (&icons::CHECK, p.ok),
        Mark::Failed => (&icons::CIRCLE_ALERT, p.danger),
        Mark::Open => (&icons::CIRCLE_DASHED, p.ink_4),
    };
    el().size(18., 18.)
        .center()
        .child(icon(glyph, 16., ink))
        .a11y_hidden()
}

fn steps(s: &InWindow, opened: &Opened, making: &Making) -> El {
    let p = &s.palette;
    // Why Try again did nothing, or can't be pressed, under the sentence
    // that says what is known of a hire on another computer.
    let why = (opened.changed.is_none() && opened.is_paired() && making.can_retry())
        .then(|| {
            super::elsewhere::row(s, opened)
                .filter(|row| row.warning)
                .map(|row| row.note)
                .or_else(|| opened.dispatch_note().filter(|_| !opened.checking()))
        })
        .flatten();
    let sending = making.state == rules::State::Sending;
    col()
        .key("hire-steps")
        .w_full()
        .min_w(0.)
        .px(20.)
        .py(S16)
        .gap(S10)
        .children(making.steps().into_iter().enumerate().map(|(at, step)| {
            let open = step.mark == Mark::Open;
            row()
                .key(format!("hire-step-{at}"))
                .role("listitem")
                .label(step.spoken())
                .w_full()
                .min_w(0.)
                .gap(S10)
                .child(mark(s, step.mark))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .child(words(
                            step.words,
                            13.,
                            REGULAR,
                            if open { p.ink_3 } else { p.ink },
                        ))
                        .children(step.note.map(|note| words(note, 12., REGULAR, p.danger)))
                        .children(
                            step.detail
                                .map(|detail| words(detail, NOTE_SIZE, REGULAR, p.ink_3)),
                        ),
                )
        }))
        .children(making.summary().map(|summary| {
            row()
                .key("hire-summary")
                .w_full()
                .min_w(0.)
                .gap(S8)
                .pt(S4)
                .center_y()
                .children(sending.then(|| icon(&icons::LOADER_CIRCLE, 14., p.ink_3).a11y_hidden()))
                .child(words(summary, 12., REGULAR, p.ink_3).grow(1.).shrink())
        }))
        .children(why.map(|why| words(why, NOTE_SIZE, REGULAR, p.danger).key("hire-retry-note")))
}

fn making_foot(s: &InWindow, opened: &Opened, making: &Making) -> Foot {
    let mut foot = Foot::new([]);
    if making.state == rules::State::Sending {
        foot.note = Some(rules::NOT_STOPPED.into());
    }
    let close = button(
        s,
        CLOSE,
        rules::CLOSE,
        if making.can_retry() || making.state == rules::State::Sending {
            Weight::Plain
        } else {
            Weight::Primary
        },
        true,
        |s, tx| {
            s.close_dialog(tx.window_key());
            tx.instant();
        },
    );
    foot.actions = vec![close];
    if opened.dispatch.is_some() {
        // A proposal's page says why in its foot; a new hire's in its body.
        if let Some(note) = opened
            .dispatch_note()
            .filter(|_| opened.changed.is_some() || opened.checking())
        {
            foot.note = Some(note);
        }
        let control = super::dispatch_control(s, opened, true);
        opened.note_presented(control.as_ref());
        if let Some(control) = control {
            foot.actions
                .push(dispatch_button(s, control, RETRY, rules::TRY_AGAIN));
        }
    } else if making.can_retry() {
        foot.actions.push(button(
            s,
            RETRY,
            rules::TRY_AGAIN,
            Weight::Primary,
            true,
            retry,
        ));
    }
    foot
}
