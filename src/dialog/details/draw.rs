use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::details_dialog::{
    self as rules, Browser, ChoiceRow, Cleanup, Memory, Page, Reading, RetireResult, Retirement,
};
use alfonso_core::wire::agent_details::Apply;
use rune::{
    Color, Cursor, El, GrowthSpec, Key, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text_input,
};

use super::{
    NAME, Opened, SAVE, SEARCH, archive, avatar as picker, back, change_persona, hold, opened_mut,
    rename,
};
use crate::dialog::{BODY_TAB, Foot, FootAction, Weight, foot_action, words};
use crate::panes::LINE_HEIGHT;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{
    CONTROL_LARGE, GROUP_BELOW, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, S16,
};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD};

/// Where the Alfonso sits: at the head of its workspace, hired into a
/// project, or neither.
pub(super) fn seat(s: &App, agent: &Agent) -> rules::Seat {
    if super::workspace_head(s, &agent.id) {
        rules::Seat::Cto
    } else if super::supervisor(s, &agent.id).is_some() {
        rules::Seat::Hire {
            project: agent.project.clone(),
        }
    } else {
        rules::Seat::Alfonso
    }
}

pub(super) fn line(value: impl Into<String>, size: f32, ink: Color) -> El {
    words(value, size, REGULAR, ink)
        .min_w(0.)
        .shrink()
        .truncate()
}

pub(super) fn wrap(value: impl Into<String>, size: f32, ink: Color) -> El {
    words(value, size, REGULAR, ink).min_w(0.).wrap_anywhere()
}

pub(super) fn caption(s: &App, label: &str) -> El {
    line(label, 12., s.palette.ink_3).w(88.)
}

pub(super) fn button(
    s: &App,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    let drawn = foot_action(
        s,
        key,
        label,
        if enabled { weight } else { Weight::Preparing },
    );
    // A button turned off has no border. It keeps the border's room, so
    // that nothing beside it moves.
    let bordered = matches!(weight, Weight::Plain | Weight::PlainDanger);
    let drawn = if enabled || !bordered {
        drawn
    } else {
        let width = drawn.width + 2.;
        FootAction::fixed(drawn.into_control().w(width), width)
    };
    drawn.bind(|el| {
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

/// A row while something in it is changed: its picture, `lead`, then its
/// fields.
fn open_row(key: &'static str, lead: El, body: El) -> El {
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(13.)
        .gap(14.)
        .child(lead)
        .child(body.grow(1.).shrink().min_w(0.))
}

/// The Memory row's words for the Alfonso whose details are `opened`, and
/// the memory pack's name and version when the project names one.
pub(super) fn memory_words(s: &App, opened: &Opened) -> (Memory, Option<String>) {
    let memory = rules::memory(
        opened.original.project_id.is_some(),
        (!opened.original.project.is_empty()).then_some(opened.original.project.as_str()),
        &opened.pack,
        chat_pack(s, opened.agent()),
    );
    let package = match &opened.pack {
        Reading::Read(read) => read
            .pack
            .as_ref()
            .map(|pack| format!("{} {}", pack.name, pack.version)),
        _ => None,
    };
    (memory, package)
}

/// What Magic Context has said of the memory pack the Alfonso's own chat
/// uses, from that chat's meta row, read as the Context pane reads it.
fn chat_pack<'a>(s: &'a App, agent: &str) -> rules::ChatPack<'a> {
    let Some(home) = s.data.chat_of(agent) else {
        // Until Prefrontal's fleet has answered, the chat isn't known yet;
        // once it has, an Alfonso with no chat has no Magic Context to ask.
        return if crate::shown::ShownBy::of(&s.data.residences, agent).read {
            rules::ChatPack::Unsaid
        } else {
            rules::ChatPack::Reading
        };
    };
    match s.data.runners.context_ref(home) {
        Some(session) => rules::ChatPack::of(s.data.meta(&session)),
        // Magic Context names the chat by its runner, which is still read.
        None => rules::ChatPack::Reading,
    }
}

pub(super) fn purpose_editor(
    s: &InWindow,
    opened: &Opened,
    change: &rules::Purpose,
    lead: El,
) -> El {
    use alfonso_core::panes::hire as hire_rules;
    let window = s.id();
    let p = &s.palette;
    let hire = super::supervisor(s, opened.agent()).is_some();
    // Save and Return send the words drawn here, to where the dialog drawn
    // here shows the Alfonso from.
    let drawn = super::drawn(s, window, &opened.edit.text);
    let typed = drawn.clone();
    let field = text_input(
        &opened.edit,
        TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT),
    )
    .key(super::PURPOSE_FIELD)
    .label(hire_rules::PURPOSE)
    .color(p.ink)
    .caret(p.ink, p.text_selection)
    .min_w(0.)
    .w_full()
    .min_h(56.)
    .px(S10)
    .py(S6)
    .radius(RADIUS_CONTROL)
    .border(1., p.control_rule)
    .border_layout()
    .focus_visible_within_ring(2., 0., p.picked_rule_strong)
    .tab_index(BODY_TAB)
    .on_edit(move |s: &mut App| {
        s.editor_or_spare(|s| opened_mut(s, window).map(|opened| &mut opened.edit))
    })
    .on_input_key(move |s: &mut App, ev, tx| {
        if ev.key != Key::Enter || ev.mods != Mods::default() {
            return false;
        }
        if !tx.key_repeat() {
            super::save_purpose(s, typed.as_ref(), tx);
        }
        true
    });
    let ready = change
        .request(opened.agent(), &opened.edit.text, hire)
        .is_ok();
    let note = change.note(opened.agent(), &opened.edit.text, hire);
    open_row(
        "details-purpose-row",
        lead,
        col().gap(S6).child(field).child(
            row()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .children(note.map(|(note, refused)| {
                    wrap(note, 12., if refused { p.danger } else { p.ink_3 })
                        .key("details-purpose-notice")
                        .grow(1.)
                }))
                .child(el().grow(1.))
                .child(
                    button(
                        s,
                        "details-cancel-purpose",
                        rules::CANCEL,
                        Weight::Plain,
                        true,
                        |s, tx| {
                            back(s, tx);
                        },
                    )
                    .control,
                )
                .child(
                    button(
                        s,
                        super::PURPOSE_SAVE,
                        change.button(&opened.edit.text),
                        Weight::Primary,
                        ready,
                        move |s, tx| super::save_purpose(s, drawn.as_ref(), tx),
                    )
                    .control,
                ),
        ),
    )
}

fn field(s: &InWindow, opened: &Opened, key: &'static str, label: &str, placeholder: &str) -> El {
    let window = s.id();
    let p = &s.palette;
    text_input(
        &opened.edit,
        TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT),
    )
    .key(key)
    .label(label)
    .single_line()
    .placeholder(placeholder, p.ink_3)
    .color(p.ink)
    .caret(p.ink, p.text_selection)
    .min_w(0.)
    .shrink()
    .grow(1.)
    .h(CONTROL_LARGE)
    .align_y(rune::Align::Center)
    .px(S10)
    .radius(RADIUS_CONTROL)
    .border(1., p.control_rule)
    .border_layout()
    .focus_visible_within_ring(2., 0., p.picked_rule_strong)
    .tab_index(BODY_TAB)
    .on_edit(move |s: &mut App| {
        s.editor_or_spare(|s| opened_mut(s, window).map(|opened| &mut opened.edit))
    })
}

/// The name's field in its row's place, with the avatar's own Change…, since
/// the two share the row.
pub(super) fn name_editor(s: &InWindow, opened: &Opened, change: &rules::Rename, lead: El) -> El {
    let window = s.id();
    let p = &s.palette;
    let field = field(s, opened, NAME, rules::NAME, "")
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key != Key::Enter || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                rename(s, tx);
            }
            true
        })
        .on_input_change(move |s: &mut App, _| {
            if let Some(opened) = opened_mut(s, window)
                && let Page::Rename(rename) = &mut opened.page
            {
                rename.edited(&opened.edit.text);
            }
        });
    let (note, error) = change.note_with_prompt(&opened.edit.text, s.data.operator_prompt());
    let offer_line = if change.cannot_ask() {
        let first = alfonso_core::wire::projects::presence_words(
            alfonso_core::wire::projects::PRESENCE_UNAVAILABLE,
        )
        .unwrap_or("");
        crate::ui::setup_offer::cannot_ask(s, first, &note)
    } else {
        crate::ui::setup_offer::OfferedLine::unchanged(note.as_ref())
    };
    let avatar = button(
        s,
        picker::CHANGE,
        rules::window::CHANGE_AVATAR,
        Weight::Plain,
        picker::can_change(s, opened) && !change.sending(),
        picker::open,
    )
    .control;
    open_row(
        "details-name-row",
        lead,
        col()
            .gap(S6)
            .child(
                row()
                    .min_w(0.)
                    .shrink()
                    .gap(S8)
                    .center_y()
                    .child(field)
                    .child(
                        button(
                            s,
                            "details-cancel-name",
                            rules::CANCEL,
                            Weight::Plain,
                            true,
                            |s, tx| {
                                back(s, tx);
                            },
                        )
                        .control,
                    )
                    .child(
                        button(
                            s,
                            SAVE,
                            change.button(&opened.edit.text),
                            Weight::Primary,
                            change.enabled(&opened.edit.text),
                            rename,
                        )
                        .control,
                    ),
            )
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S12)
                    .center_y()
                    .child(
                        crate::ui::setup_offer::element(
                            s,
                            "details-rename-setup-operator-prompt",
                            &offer_line,
                            |words| {
                                crate::ui::refusal_text(
                                    words,
                                    !s.windows.get(window).gate.looks_only(),
                                    |words| {
                                        wrap(words, 12., if error { p.danger } else { p.ink_3 })
                                    },
                                )
                                .key("details-name-notice")
                            },
                        )
                        .min_w(0.)
                        .grow(1.)
                        .shrink(),
                    )
                    .child(avatar),
            ),
    )
}

pub(super) fn apply_key(apply: Apply) -> &'static str {
    match apply {
        Apply::Now => "details-change-now",
        Apply::NextRefresh => "details-change-next-refresh",
    }
}

pub(super) const PERSONA_RETRY: &str = "details-persona-try-again";
pub(super) const PERSONA_CHECK: &str = "details-persona-check-again";

const PERSONA_LIST: &str = "details-persona-list";
const PERSONA_ROW_H: f32 = 48.;

fn persona_row_key(at: usize) -> String {
    format!("details-persona-choice-{at}")
}

fn step_persona(s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let by = match ev.key {
        Key::Up => -1,
        Key::Down => 1,
        _ => return false,
    };
    if let Some(opened) = opened_mut(s, tx.window_key())
        && let Page::Persona(browser) = &mut opened.page
        && let Some(at) = browser.step(by)
    {
        if fixed_rows(browser) {
            let index = browser
                .rows()
                .position(|choice| choice.at == at)
                .unwrap_or_default();
            tx.scroll_to_instant(
                PERSONA_LIST,
                0.,
                (index as f32 * PERSONA_ROW_H - 80.).max(0.),
            );
        } else {
            tx.scroll_into_view_in(PERSONA_LIST, persona_row_key(at));
        }
        tx.instant();
    }
    true
}

pub(super) fn personas(s: &InWindow, opened: &Opened, browser: &Browser, name: &str) -> El {
    let p = &s.palette;
    let source = s.data.shown_source(opened.agent());
    let computer = rules::persona_computer(opened.edit_for.as_ref().unwrap_or(&source));
    let heading = format!("On {computer}");
    let search = field(s, opened, SEARCH, rules::SEARCH, rules::SEARCH)
        .on_input_key(step_persona)
        .on_input_change(move |s: &mut App, tx| {
            if let Some(opened) = opened_mut(s, tx.window_key())
                && let Page::Persona(browser) = &mut opened.page
            {
                browser.find(&opened.edit.text);
                tx.scroll_to_instant(PERSONA_LIST, 0., 0.);
            }
        });
    let count = browser.rows().count();
    let local = col()
        .key("details-persona-local-group")
        .min_w(0.)
        .gap(S2)
        .px(S6)
        .child(section(
            s,
            &heading,
            matches!(browser.choices, Reading::Read(_)).then_some(count),
        ))
        .child(persona_rows(s, browser, count))
        .children(match browser.choices {
            Reading::Queued | Reading::InFlight => {
                Some(wrap(format!("Reading the personas on {computer}…"), 12., p.ink_3).px(S10))
            }
            Reading::Failed => Some(wrap(rules::FAILED_CHOICES, 12., p.ink_3).px(S10)),
            Reading::Read(_) if count == 0 => Some(wrap(rules::NO_MATCHES, 12., p.ink_3).px(S10)),
            _ => None,
        });
    let list = col()
        .key(PERSONA_LIST)
        .role("radiogroup")
        .label(heading)
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .shrink()
        .gap(S6)
        .scroll(ScrollSpec::default())
        .child(local)
        .child(
            col()
                .key("details-persona-catalog-group")
                .min_w(0.)
                .px(S6)
                .child(section(s, rules::FROM_CATALOG, None))
                .child(wrap(rules::NO_CATALOG, 12., p.ink_3).px(S10)),
        );
    row()
        .key("details-persona-browser")
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .h(300.)
        .child(
            col()
                .key("details-persona-sidebar")
                .w(296.)
                .min_w(200.)
                .shrink()
                .py(S12)
                .gap(S6)
                .border_sides([0., 1., 0., 0.], p.rule)
                .border_layout()
                .child(row().min_w(0.).px(S12).child(search))
                .child(list),
        )
        .child(persona_detail(
            s,
            browser,
            name,
            computer,
            super::drawn(s, s.id(), &picked_id(browser)),
        ))
}

/// What the changes name the persona picked in the browser by: its id, or a
/// private persona's exact version.
pub(super) fn picked_id(browser: &Browser) -> String {
    browser
        .picked()
        .map(|choice| choice.slot().unwrap_or_else(|| choice.persona.id.clone()))
        .unwrap_or_default()
}

fn shown_persona(s: &App, which: impl Which, index: usize) -> Option<ChoiceRow<'_>> {
    let Page::Persona(browser) = &super::opened(s, which)?.page else {
        return None;
    };
    browser.rows().nth(index)
}

/// Whether the list is long enough to build only the rows near sight, which
/// makes them all one height. A row that says why it can't be picked takes as
/// many lines as that needs, so a list with one is built whole.
fn fixed_rows(browser: &Browser) -> bool {
    browser.rows().count() > 10 && browser.rows().all(|one| one.why.is_none())
}

fn persona_rows(s: &InWindow, browser: &Browser, count: usize) -> El {
    let window = s.id();
    let list = col().min_w(0.).w_full();
    if !fixed_rows(browser) {
        return list
            .gap(S2)
            .children(browser.rows().map(|one| persona_item(s, one)));
    }
    list.growth(GrowthSpec::default())
        .virtual_rows(
            count,
            PERSONA_ROW_H,
            move |s: &App, index| {
                shown_persona(s, window, index)
                    .map_or_else(|| persona_row_key(index), |one| persona_row_key(one.at))
                    .into()
            },
            move |s: &App, index| {
                shown_persona(s, window, index)
                    .map_or_else(el, |one| persona_item(s, one).h(PERSONA_ROW_H))
            },
        )
        .virtual_rows_version(crate::shown::Shown::version(&s.windows.get(window).dialog))
}

fn persona_item(s: &App, one: ChoiceRow<'_>) -> El {
    let p = &s.palette;
    let at = one.at;
    let can_pick = one.why.is_none();
    let item = col()
        .key(persona_row_key(at))
        .role("radio")
        .label(one.spoken())
        .checked(one.picked)
        .min_w(0.)
        .shrink()
        .px(S10)
        .py(S6)
        .radius(6.)
        .fill(if one.picked { p.sheet_2 } else { p.sheet })
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S8)
                .child(line(one.title, 13., if can_pick { p.ink } else { p.ink_3 }).grow(1.))
                .children(
                    one.choice
                        .current
                        .then(|| line(rules::SELECTED, 11., p.ink_3)),
                ),
        )
        .child(match one.why {
            // The reason is what the person needs, so it is never cut off.
            Some(why) => wrap(why, 12., p.ink_3),
            None => line(&one.choice.description, 12., p.ink_3),
        });
    if !can_pick {
        return item.disabled(true);
    }
    item.cursor(Cursor::Pointer)
        .focusable(true)
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .press_on_return()
        .on_key(step_persona)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if let Some(opened) = opened_mut(s, tx.window_key())
                && let Page::Persona(browser) = &mut opened.page
                && browser.pick(at)
            {
                tx.instant();
            }
        })
}

fn section(s: &App, title: &str, count: Option<usize>) -> El {
    row()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .px(S10)
        .pt(S8)
        // Clear of the first persona under it, whose picked fill would
        // otherwise run up to the heading's words.
        .pb(GROUP_BELOW)
        .child(
            words(title.to_uppercase(), 11., MEDIUM, s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
        .children(count.map(|n| line(n.to_string(), 11., s.palette.ink_3)))
}

fn persona_detail(
    s: &App,
    browser: &Browser,
    name: &str,
    computer: &str,
    drawn: Option<super::Drawn>,
) -> El {
    let p = &s.palette;
    let base = col()
        .key("details-persona-detail")
        .h_full()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .px(20.)
        .py(S16)
        .gap(S12);
    let Some(choice) = browser.picked() else {
        return base.children(
            browser
                .lost(computer)
                .map(|why| wrap(why, 13., p.ink_2).key("details-persona-lost")),
        );
    };
    let shown = picked_id(browser);
    let actions = browser.actions();
    let saved = browser.saved();
    let note = if saved.is_some() {
        None
    } else if choice.current {
        Some(rules::selected_persona(name))
    } else {
        actions.then(|| rules::prompt_cost(name))
    };
    let facts = rules::persona_facts(&choice.persona);
    base.child(
        col()
            .grow(1.)
            .min_h(0.)
            .min_w(0.)
            .shrink()
            .gap(S6)
            .clip_rounded(0.)
            .scroll(ScrollSpec::default())
            .child(
                words(browser.title(choice), 15., SEMIBOLD, p.ink)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .child(wrap(&choice.description, 13., p.ink_2))
            .child(
                col()
                    .key("details-persona-facts")
                    .min_w(0.)
                    .gap(S4)
                    .children(facts.into_iter().map(|(label, value)| {
                        row()
                            .min_w(0.)
                            .gap(S12)
                            .child(line(label, 12., p.ink_3).w(80.))
                            .child(line(value, 12., p.ink).grow(1.))
                    })),
            ),
    )
    .children(note.map(|note| wrap(note, 12., p.ink_2)))
    .children(saved.map(|(apply, outcome)| {
        use rules::SavedPersona::*;
        let note = match outcome {
            Checking => rules::CHECKING_SAVED_PERSONA.into(),
            Saved => format!("The new persona is saved, but {name} doesn’t have it yet."),
            Unread => rules::FAILED_SAVED_PERSONA.into(),
        };
        col()
            .min_w(0.)
            .gap(S8)
            .child(wrap(note, 12., p.ink_2).key("details-persona-saved-notice"))
            .children((outcome != Checking).then(|| {
                row().min_w(0.).justify_end().child(
                    match outcome {
                        Saved => {
                            button(s, PERSONA_RETRY, rules::TRY_AGAIN, Weight::Primary, true, {
                                let (drawn, shown) = (drawn.clone(), shown.clone());
                                move |s, tx| {
                                    change_persona(s, apply, &shown, drawn.as_ref(), true, tx)
                                }
                            })
                        }
                        _ => button(
                            s,
                            PERSONA_CHECK,
                            rules::CHECK_AGAIN,
                            Weight::Plain,
                            true,
                            super::check_saved_persona_again,
                        ),
                    }
                    .control,
                )
            }))
    }))
    .children((actions && saved.is_none()).then(|| {
        row()
            .w_full()
            .min_w(0.)
            .shrink()
            .gap(S8)
            .justify_end()
            .flex_wrap()
            .children([Apply::NextRefresh, Apply::Now].into_iter().map(|apply| {
                col()
                    .min_w(0.)
                    .shrink()
                    .gap(S4)
                    .children(
                        browser
                            .note(apply, computer)
                            .map(|note| wrap(&note, 12., p.danger).key("details-persona-notice")),
                    )
                    .child(
                        button(
                            s,
                            apply_key(apply),
                            browser.button(apply),
                            if apply == Apply::Now {
                                Weight::Primary
                            } else {
                                Weight::Plain
                            },
                            !browser.sending(),
                            {
                                let (drawn, shown) = (drawn.clone(), shown.clone());
                                move |s, tx| {
                                    change_persona(s, apply, &shown, drawn.as_ref(), false, tx)
                                }
                            },
                        )
                        .control,
                    )
            }))
    }))
}

pub(super) fn retirement(
    s: &App,
    which: impl Which,
    opened: &Opened,
    retire: &Retirement,
    name: &str,
) -> (El, Foot) {
    // Closures keep the window's id, which outlives the key it came from.
    let which = s.windows.id_of(which);
    let p = &s.palette;
    let mut body = col()
        .key("details-retirement")
        .w_full()
        .min_w(0.)
        .px(20.)
        .py(S16)
        .gap(14.);
    let mut foot = Foot::new([]);
    // The paired computer the page names, for an Alfonso it holds or was
    // retired from; none for one on this computer.
    let holder = super::retire::holder_name(s, opened, retire);
    if let RetireResult::Retired(cleanup) = retire.result() {
        body = body.child(wrap(rules::retired(name), 13., p.ink));
        // A retirement sent for a paired holder reads its cleanup there; a
        // line's Check again is drawn, enabled or not, with its words.
        let (line, again): (_, fn(&mut App, &mut Tx)) = match retire.origin() {
            Some(origin) => (
                super::retire::cleanup_line(s, opened, origin, cleanup),
                super::retire::cleanup_again,
            ),
            None => (
                match cleanup {
                    Cleanup::Due(_) | Cleanup::Check(Reading::Read(0)) => None,
                    Cleanup::Check(Reading::Failed) => {
                        Some((rules::WORK_FAILED.into(), Some(true)))
                    }
                    Cleanup::Check(Reading::Read(total)) => {
                        Some((rules::cancelling(*total), Some(true)))
                    }
                    Cleanup::Check(_) => Some((rules::CHECKING.into(), None)),
                },
                |s, tx| {
                    if let Some(opened) = opened_mut(s, tx.window_key())
                        && let Page::Retire(retire) = &mut opened.page
                        && retire.check_again()
                    {
                        tx.instant();
                    }
                },
            ),
        };
        if let Some((line, enabled)) = line {
            body = body.child(
                row()
                    .min_w(0.)
                    .center_y()
                    .gap(S12)
                    .child(wrap(line, 12., p.ink_2).grow(1.))
                    .children(enabled.map(|enabled| {
                        button(
                            s,
                            "details-check-again",
                            rules::CHECK_AGAIN,
                            Weight::Plain,
                            enabled,
                            again,
                        )
                        .control
                    })),
            );
        }
        return (body, foot);
    }
    body = body
        .child(wrap(rules::permanent(name), 13., p.ink))
        .children(
            holder
                .as_deref()
                .map(|holder| wrap(rules::confirm_here(name, holder), 12., p.ink_2)),
        )
        .children(
            rules::heads_first(name, &reporting_to(s, opened.agent(), false))
                .map(|line| wrap(line, 12., p.page_warning)),
        )
        .children(
            rules::left_without(name, &reporting_to(s, opened.agent(), true))
                .map(|line| wrap(line, 12., p.ink_2)),
        )
        .child(open_items(s, opened, retire, name))
        .child(
            col()
                .gap(S4)
                .child(wrap(rules::CHAT_CLOSED, 12., p.ink_2))
                .child(wrap(
                    holder
                        .as_deref()
                        .map_or_else(|| rules::WHAT_STAYS.into(), rules::stays_on),
                    12.,
                    p.ink_2,
                )),
        )
        .children(
            retire
                .note()
                .map(|line| wrap(line, 12., p.danger).key("details-retire-notice")),
        );
    if !retire.sent() {
        body = body.children(
            super::retire::instead_shows(s, opened, retire)
                .then(|| archive::instead(s, name, super::retire::press_instead)),
        );
        foot.escape_action(rules::BACK_HINT);
        foot.actions.push(button(
            s,
            "details-cancel-retire",
            rules::CANCEL,
            Weight::Plain,
            true,
            |s, tx| {
                back(s, tx);
            },
        ));
    }
    let ready = super::retire::ready(s, opened, retire);
    if ready || matches!(retire.result(), RetireResult::Sending) {
        let progress = s.windows.get(which).holds.progress(hold::HOLD);
        let label = if opened.assistive_ready {
            rules::ASSISTIVE_READY.into()
        } else if progress.is_some() {
            "Keep holding…".into()
        } else {
            retire.button(name)
        };
        let action = foot_action(
            s,
            hold::HOLD,
            &label,
            if ready {
                Weight::Danger
            } else {
                Weight::Preparing
            },
        );
        let button = action.bind(|el| {
            let el = el
                .focusable(ready)
                .disabled(!ready)
                .keyboard_focus_only()
                .tab_index(BODY_TAB);
            if ready {
                hold::bind(el.cursor(Cursor::Pointer))
            } else {
                el
            }
        });
        foot.actions.push(button);
    }
    (body, foot)
}

/// The names of the Fonsos that report to `agent`: those hired under it, or
/// the heads.
fn reporting_to<'a>(s: &'a App, agent: &str, hired: bool) -> Vec<&'a str> {
    let reports = s.model.agents.iter();
    let reports = reports
        .filter(|one| one.supervisor() == Some(agent) && one.project_supervisor.is_some() == hired);
    let mut names: Vec<&str> = reports.map(|one| one.name.as_str()).collect();
    names.sort_unstable();
    names
}

fn open_items(s: &App, opened: &Opened, retire: &Retirement, name: &str) -> El {
    let p = &s.palette;
    let id = opened.agent();
    // An Alfonso another computer holds has its asks counted only from that
    // computer's own list, never from this computer's.
    let asks = match s.data.shown_source(id) {
        ShownSource::Local => {
            let known = s.data.asks.pending.read && s.data.asks.pending.failed.is_none();
            known.then(|| s.agent_model(id).asks().open.len())
        }
        ShownSource::Paired(_) => super::retire::asks_there(s, opened),
        ShownSource::Unavailable(_) => None,
    };
    let chat = s.data.chat_of(id).is_some();
    // A paired holder's preview says while it is being read, and a failed
    // one can be read again from here.
    let paired = super::retire::paired(s, opened);
    let mut lines = if paired {
        rules::open_lines_there(&retire.work, asks, chat)
    } else {
        rules::open_lines(&retire.work, asks, chat)
    };
    lines.extend(rules::automation_lines(
        crate::dialog::persona_config::retiring_flows(s, id),
        alfonso_core::panes::flows::NameClock {
            now: s.fleet_model().now,
            zone: s.zone(),
        },
    ));
    let read_again = paired && retire.work == Reading::Failed;
    if lines.is_empty() {
        return wrap(rules::nothing_open(name), 12., p.ink_3);
    }
    col()
        .key("details-open-items")
        .w_full()
        .min_w(0.)
        .px(14.)
        .py(S10)
        .gap(S4)
        .radius(RADIUS_CARD)
        .fill(p.ask_wash)
        .border(1., p.ask_rule)
        .border_layout()
        .child(
            words(rules::still_open(name), 12., MEDIUM, p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(lines.into_iter().map(|line| {
            match line.outcome {
                Some(outcome) => row()
                    .min_w(0.)
                    .shrink()
                    .gap(S8)
                    .pl(S12)
                    .center_y()
                    .child(wrap(line.words, 12., p.ink).grow(1.))
                    .child(words(outcome, 12., REGULAR, p.ink_2)),
                None if read_again && line.words == rules::WORK_FAILED => row()
                    .min_w(0.)
                    .shrink()
                    .gap(S12)
                    .center_y()
                    .child(wrap(line.words, 12., p.ink_3).grow(1.))
                    .child(
                        button(
                            s,
                            "details-retire-preview-again",
                            rules::CHECK_AGAIN,
                            Weight::Plain,
                            super::retire::preview_again_enabled(s, opened),
                            super::retire::preview_again,
                        )
                        .control,
                    ),
                None => wrap(line.words, 12., p.ink_3),
            }
        }))
}
