use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::elsewhere::{Change, Control};
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::details_dialog::{
    self as rules, Browser, ChoiceRow, Cleanup, Memory, Page, Reading, RetireResult, Retirement,
};
use alfonso_core::wire::agent_details::Apply;
use rune::{
    Color, Cursor, El, GrowthSpec, Key, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text_input,
};

use super::{
    MADE_OF, NAME, Opened, PERSONA, RENAME, RETIRE, SAVE, SEARCH, archive, avatar as picker, back,
    change_persona, folders, harness, hold, open_made_of, open_name, open_persona, open_retire,
    opened_mut, rename,
};
use crate::dialog::{
    BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint, Weight, foot_action, words,
};
use crate::panes::LINE_HEIGHT;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{
    CONTROL_LARGE, GROUP_BELOW, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12, S16,
};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, avatar};

pub(super) fn subtitle(s: &App, agent: &Agent) -> String {
    let seat = if super::workspace_head(s, &agent.id) {
        rules::Seat::Cto
    } else if super::supervisor(s, &agent.id).is_some() {
        rules::Seat::Hire {
            project: agent.project.clone(),
        }
    } else {
        rules::Seat::Alfonso
    };
    rules::seat_subtitle(
        &seat,
        agent.workspace.as_ref().map(|space| space.name.as_str()),
        rules::home_computer(agent, s.data.display_this_name()),
        Some(agent.harness.as_str()),
    )
}

pub(super) fn frame(s: &InWindow, opened: &Opened) -> Frame {
    let agent = if opened.retirement_sent() {
        &opened.original
    } else {
        s.agent(opened.agent()).unwrap_or(&opened.original)
    };
    if let Some(form) = &opened.archive {
        return archive::frame(s, opened, form, agent);
    }
    if let Page::Browse(picker) = &opened.page {
        return super::browse::frame(s, opened, picker, agent);
    }
    let (width, title, body, foot) = match &opened.page {
        Page::Rows
        | Page::Rename(_)
        | Page::Avatar(_)
        | Page::Harness(_)
        | Page::Computer(_)
        | Page::Purpose(_) => {
            let mut hints: Vec<Hint> = Vec::new();
            let mut escape = None;
            if let Page::Rename(rename) = &opened.page {
                if rename.enabled(&opened.edit.text) {
                    hints.push((&["Return"], rules::CONFIRM_HINT));
                }
                escape = Some(rules::CANCEL);
            } else if matches!(opened.page, Page::Purpose(_)) {
                hints.push((&["Return"], alfonso_core::panes::hire::SAVE));
                escape = Some(rules::CANCEL);
            } else if matches!(opened.page, Page::Avatar(_)) {
                hints.push((&["←", "→"], rules::TYPE));
                hints.push((&["R"], rules::RANDOMIZE));
                hints.push((&["Return"], "Use"));
                escape = Some(rules::CANCEL);
            } else if matches!(opened.page, Page::Harness(_)) {
                hints.push((&["←", "→"], rules::harness::HARNESS_HINT));
                hints.push((&["↑", "↓"], rules::harness::MODEL_HINT));
                escape = Some(rules::CANCEL);
            } else if matches!(opened.page, Page::Computer(_)) {
                hints.push((&["←", "→"], rules::computer::HINT));
                escape = Some(rules::CANCEL);
            } else {
                hints.push((&["↑", "↓"], rules::MOVE_HINT));
                hints.push((&["Return"], rules::REST_HINT));
            }
            let mut foot = Foot::new(hints);
            if let Some(escape) = escape {
                foot.escape_action(escape);
            }
            (
                rules::WIDTH,
                agent.name.clone(),
                rows(s, opened, agent),
                foot,
            )
        }
        Page::Persona(browser) => {
            let hints: [Hint; 2] = [
                (&["↑", "↓"], rules::PERSONA),
                (&["Return"], rules::BROWSE_HINT),
            ];
            let mut foot = Foot::new(hints);
            foot.escape_action(rules::BACK_HINT);
            (
                rules::BROWSER_WIDTH,
                rules::browser_title(&agent.name),
                personas(s, opened, browser, &agent.name),
                foot,
            )
        }
        Page::Retire(retire) => {
            let (body, foot) = retirement(s, s.id(), opened, retire, &agent.name);
            (rules::WIDTH, rules::question(&agent.name), body, foot)
        }
        Page::Browse(_) => unreachable!("the folder picker draws its own frame above"),
    };
    let mut head = Head::new(s, title.clone());
    head.close_last = true;
    head.close_on_return = true;
    head.subtitle = Some(if opened.retirement_sent() {
        opened.subtitle.clone()
    } else {
        subtitle(s, agent)
    });
    head.tile = Some(avatar(s, agent, 32.).a11y_hidden());
    Frame {
        width,
        label: title,
        ground: Ground::Flat(s.palette.sheet),
        // The folder picker closed with Add folder… unable to take the
        // keyboard: it waits on the dialog itself, never on another
        // control that could change the project, until the list read again
        // lets Add folder… take it.
        focus_surface: matches!(opened.page, Page::Retire(_)) || opened.refocus_add,
        // The browser has separate viewports for the choices and their text.
        scroll: !matches!(opened.page, Page::Persona(_)),
        head,
        body,
        foot,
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

fn row_line(s: &App) -> El {
    el().h(1.).mx(20.).fill(s.palette.rule)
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

pub(super) fn base_row(
    s: &App,
    key: &'static str,
    label: &str,
    value: El,
    action: Option<El>,
) -> El {
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S16)
        .px(20.)
        .py(S12)
        .child(caption(s, label))
        .child(value.grow(1.).min_w(0.).shrink())
        .children(action)
}

fn rows(s: &InWindow, opened: &Opened, agent: &Agent) -> El {
    let p = &s.palette;
    let choosing = matches!(
        opened.page,
        Page::Avatar(_) | Page::Harness(_) | Page::Computer(_)
    );
    let tab = if choosing { BODY_TAB + 1 } else { BODY_TAB };
    let name = match &opened.page {
        Page::Rename(change) => name_editor(s, opened, change),
        _ => base_row(
            s,
            "details-name-row",
            rules::NAME,
            line(&agent.name, 13., p.ink),
            Some({
                let control = button(s, RENAME, rules::RENAME, Weight::Plain, true, open_name)
                    .control
                    .tab_index(tab);
                if choosing {
                    control
                } else {
                    control.autofocus()
                }
            }),
        ),
    };
    let avatar_row = match &opened.page {
        Page::Avatar(choice) => picker::editor(s, opened, choice),
        _ => base_row(
            s,
            "details-avatar-row",
            rules::AVATAR,
            picker::portrait(s, opened, agent),
            Some(
                button(
                    s,
                    picker::CHANGE,
                    rules::CHANGE_AVATAR,
                    Weight::Plain,
                    picker::can_change(s, opened),
                    picker::open,
                )
                .control,
            ),
        ),
    };
    let persona = s
        .data
        .details
        .by_agent
        .get(opened.agent())
        .and_then(|details| details.persona.as_ref());
    let persona = col()
        .min_w(0.)
        .child(match rules::persona_title(persona) {
            Some(name) => line(name, 13., p.ink),
            None => wrap(rules::PERSONA_NOT_REPORTED, 12., p.ink_3),
        })
        .children(rules::persona_subtitle(persona).map(|source| line(source, 12., p.ink_3)))
        .children(
            opened
                .after_refresh
                .then(|| wrap(rules::NEXT_REFRESH, 12., p.ink_3)),
        );
    let memory = match rules::memory(
        opened.original.project_id.is_some(),
        (!opened.original.project.is_empty()).then_some(opened.original.project.as_str()),
        &opened.pack,
        chat_pack(s, opened.agent()),
    ) {
        Memory::Notice(notice) => wrap(notice, 12., p.ink_3),
        Memory::Pack { words, project } => col()
            .min_w(0.)
            .child(line(words.title, 13., p.ink))
            // Magic Context's words for the pack it picks are a sentence or
            // two, so the line wraps.
            .children(words.detail.map(|detail| wrap(detail, 12., p.ink_3)))
            .children(words.note.map(|note| line(note, 12., p.ink_3)))
            .children(
                opened
                    .original
                    .project_id
                    .as_deref()
                    .and_then(|id| crate::panes::projects::held_domain_words(s, id))
                    .map(|domain| line(format!("Domain: {domain}"), 12., p.ink_3)),
            )
            .children(project.map(|project| line(project, 12., p.ink_3))),
    };
    col()
        .w_full()
        .min_w(0.)
        .children(
            s.data
                .chat_start(opened.agent())
                .and_then(alfonso_core::panes::chat_start::text)
                .map(|words| {
                    wrap(words, super::elsewhere::NOTICE_SIZE, p.ink_2)
                        .key("details-chat-start")
                        .mx(20.)
                        .my(S6)
                }),
        )
        .children(super::elsewhere::note(s, opened, &agent.name))
        .child(
            col()
                .py(S6)
                .child(name)
                .child(row_line(s))
                .child(avatar_row)
                .child(row_line(s))
                .child(purpose_row(s, opened, tab))
                .children(
                    super::questions::row_of(s, opened, tab)
                        .map(|questions| [row_line(s), questions])
                        .into_iter()
                        .flatten(),
                )
                .children(
                    reports_row(s, opened, tab)
                        .map(|reports| [row_line(s), reports])
                        .into_iter()
                        .flatten(),
                )
                .children(
                    super::place::section(s, opened, tab)
                        .map(|place| [row_line(s), place])
                        .into_iter()
                        .flatten(),
                )
                .child(row_line(s))
                .child(
                    base_row(
                        s,
                        "details-persona-row",
                        rules::PERSONA,
                        persona,
                        super::elsewhere::action(
                            s,
                            opened,
                            Change::Persona,
                            "details-persona-there",
                            |enabled| {
                                let drawn = super::drawn(s, s.id(), "");
                                button(
                                    s,
                                    PERSONA,
                                    rules::CHANGE_PERSONA,
                                    Weight::Plain,
                                    enabled && opened.persona_write.is_none(),
                                    move |s, tx| open_persona(s, drawn.as_ref(), tx),
                                )
                                .control
                                .tab_index(tab)
                            },
                        ),
                    )
                    .min_h(58.),
                )
                .child(row_line(s))
                .child(made_of_row(s, opened, tab))
                .children(
                    harness::shows(s, opened, agent)
                        .then(|| [row_line(s), harness::section(s, opened, agent, tab)])
                        .into_iter()
                        .flatten(),
                )
                .child(row_line(s))
                .child(super::computer::section(s, opened, agent, tab))
                .child(row_line(s))
                .child(match super::elsewhere::folders(s, opened) {
                    Some((words, control)) => base_row(
                        s,
                        "details-folders-row",
                        rules::folders::LABEL,
                        wrap(words, super::elsewhere::NOTICE_SIZE, p.ink_3),
                        super::elsewhere::in_place(s, "details-folders-there", control),
                    ),
                    None if folders::shown_there(s, opened) => {
                        folders::section_there(s, opened, tab)
                    }
                    None => folders::section(s, opened, tab),
                })
                .children(
                    super::own_bot::row_of(s, opened, &agent.name, tab)
                        .map(|github| [row_line(s), github])
                        .into_iter()
                        .flatten(),
                )
                .child(row_line(s))
                .child(base_row(
                    s,
                    "details-memory-row",
                    rules::MEMORY,
                    memory,
                    None,
                )),
        )
        .child(archive::row(
            s,
            &agent.name,
            &archive::row_offer(s, opened.agent()),
            archive::row_control(s, opened),
            tab,
        ))
        .child(
            row()
                .key("details-retire-row")
                .w_full()
                .min_w(0.)
                .px(20.)
                .py(S12)
                .gap(S16)
                .center_y()
                .fill(p.sheet_2)
                .border_sides([1., 0., 0., 0.], p.rule)
                .border_layout()
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .child(line(rules::retire_title(&agent.name), 13., p.ink))
                        .child(wrap(rules::RETIRE_SUMMARY, 12., p.ink_3)),
                )
                .children(match super::retire::row_control(s, opened) {
                    Control::Button { enabled } => Some(
                        button(
                            s,
                            RETIRE,
                            rules::RETIRE,
                            Weight::PlainDanger,
                            enabled,
                            open_retire,
                        )
                        .control
                        .tab_index(tab),
                    ),
                    Control::There(words) => {
                        Some(super::elsewhere::there(s, "details-retire-there", words))
                    }
                    Control::Nothing => None,
                }),
        )
}

/// What the Alfonso is made of, counted from Prefrontal's configuration
/// read, with Change…, which opens the page that lists it and changes it.
fn made_of_row(s: &InWindow, opened: &Opened, tab: i32) -> El {
    use alfonso_core::panes::persona_config as made;
    let p = &s.palette;
    let held = s.data.configurations.of(opened.agent());
    let value = match held.and_then(|held| held.read.as_ref()) {
        Some(read) => line(
            made::made_of(read, opened.original.project_id.is_some()),
            13.,
            p.ink,
        ),
        None => match held.and_then(|held| held.failed.clone()) {
            Some(reason) => wrap(reason, 12., p.ink_3),
            None => line(made::READING, 12., p.ink_3),
        },
    };
    base_row(
        s,
        "details-made-of-row",
        made::MADE_OF,
        value,
        super::elsewhere::action(
            s,
            opened,
            Change::MadeOf,
            "details-made-of-there",
            |enabled| {
                button(
                    s,
                    MADE_OF,
                    made::CHANGE,
                    Weight::Plain,
                    enabled,
                    open_made_of,
                )
                .control
                .tab_index(tab)
            },
        ),
    )
    .min_h(58.)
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

/// What the Alfonso is in charge of, with Change…; the field in its place
/// while it changes.
fn purpose_row(s: &InWindow, opened: &Opened, tab: i32) -> El {
    use alfonso_core::panes::hire as hire_rules;
    let p = &s.palette;
    if let Page::Purpose(change) = &opened.page {
        return purpose_editor(s, opened, change);
    }
    let details = s.data.details.by_agent.get(opened.agent());
    // Before Prefrontal's details answer, the purpose isn't known: a dash,
    // never "none".
    let value = match details {
        None => line("—", 13., p.ink_3),
        Some(details) => match details.purpose.as_deref() {
            Some(purpose) => wrap(purpose, 13., p.ink),
            None => line(hire_rules::NO_PURPOSE, 13., p.ink_3),
        },
    };
    base_row(
        s,
        "details-purpose-row",
        hire_rules::PURPOSE,
        value,
        super::elsewhere::action(
            s,
            opened,
            Change::Purpose,
            "details-purpose-there",
            |enabled| {
                let drawn = super::drawn(s, s.id(), "");
                button(
                    s,
                    super::PURPOSE_CHANGE,
                    hire_rules::CHANGE,
                    Weight::Plain,
                    enabled && details.is_some(),
                    move |s, tx| super::open_purpose(s, drawn.as_ref(), tx),
                )
                .control
                .tab_index(tab)
            },
        ),
    )
    .min_h(58.)
}

/// The project head a hire reports to, with Open, which shows the head's
/// page. Only an Alfonso hired into a project under its head has one; a
/// head's place among the workspace heads is the Place row's.
fn reports_row(s: &InWindow, opened: &Opened, tab: i32) -> Option<El> {
    use alfonso_core::panes::hire as hire_rules;
    let p = &s.palette;
    let head = super::supervisor(s, opened.agent())?;
    let held = s.agent(head);
    let name = held.map(|agent| agent.name.clone()).or_else(|| {
        s.data
            .fleet
            .agents
            .get(head)
            .map(|identity| identity.display_name.clone())
    })?;
    let project = held
        .map(|agent| agent.project.as_str())
        .filter(|project| !project.is_empty());
    let value = row()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .children(held.map(|agent| avatar(s, agent, 22.).a11y_hidden()))
        .child(
            col()
                .min_w(0.)
                .shrink()
                .child(line(name, 13., p.ink))
                .children(project.map(|project| line(hire_rules::head_of(project), 12., p.ink_3))),
        );
    Some(base_row(
        s,
        "details-reports-row",
        hire_rules::REPORTS_TO,
        value,
        held.map(|_| {
            button(
                s,
                super::REPORTS_OPEN,
                hire_rules::OPEN,
                Weight::Plain,
                true,
                super::open_supervisor,
            )
            .control
            .tab_index(tab)
        }),
    ))
}

fn purpose_editor(s: &InWindow, opened: &Opened, change: &rules::Purpose) -> El {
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
    row()
        .key("details-purpose-row")
        .w_full()
        .min_w(0.)
        .px(20.)
        .py(S12)
        .gap(S16)
        .child(caption(s, hire_rules::PURPOSE).pt(5.))
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(S6)
                .child(field)
                .child(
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
    .placeholder(placeholder, p.ink_4)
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

fn name_editor(s: &InWindow, opened: &Opened, change: &rules::Rename) -> El {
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
    row()
        .key("details-name-row")
        .w_full()
        .min_w(0.)
        .px(20.)
        .py(S12)
        .gap(S16)
        .child(caption(s, rules::NAME).pt(5.))
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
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
                    crate::ui::refusal_text(
                        &note,
                        !s.windows.get(window).gate.looks_only(),
                        |words| wrap(words, 12., if error { p.danger } else { p.ink_3 }),
                    )
                    .key("details-name-notice"),
                ),
        )
}

pub(super) fn apply_key(apply: Apply) -> &'static str {
    match apply {
        Apply::Now => "details-change-now",
        Apply::NextRefresh => "details-change-next-refresh",
    }
}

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
        if browser.rows().count() > 10 {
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

fn personas(s: &InWindow, opened: &Opened, browser: &Browser, name: &str) -> El {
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

/// The id of the persona the browser has picked, which its changes send.
fn picked_id(browser: &Browser) -> String {
    browser
        .picked()
        .map(|choice| choice.persona.id.clone())
        .unwrap_or_default()
}

fn shown_persona(s: &App, which: impl Which, index: usize) -> Option<ChoiceRow<'_>> {
    let Page::Persona(browser) = &super::opened(s, which)?.page else {
        return None;
    };
    browser.rows().nth(index)
}

fn persona_rows(s: &InWindow, browser: &Browser, count: usize) -> El {
    let window = s.id();
    let list = col().min_w(0.).w_full();
    if count <= 10 {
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
    col()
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
        .cursor(Cursor::Pointer)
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
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S8)
                .child(line(&one.choice.persona.title, 13., p.ink).grow(1.))
                .children(
                    one.choice
                        .current
                        .then(|| line(rules::IN_USE, 11., p.ink_3)),
                ),
        )
        .child(line(&one.choice.description, 12., p.ink_3))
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
        .children(count.map(|n| line(n.to_string(), 11., s.palette.ink_4)))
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
        return base;
    };
    let actions = browser.actions();
    let note = if choice.current {
        Some(rules::uses_persona(name))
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
                words(&choice.persona.title, 15., SEMIBOLD, p.ink)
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
    .children(actions.then(|| {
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
                                let drawn = drawn.clone();
                                move |s, tx| change_persona(s, apply, drawn.as_ref(), tx)
                            },
                        )
                        .control,
                    )
            }))
    }))
}

fn retirement(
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
    let lines = if paired {
        rules::open_lines_there(&retire.work, asks, chat)
    } else {
        rules::open_lines(&retire.work, asks, chat)
    };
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
