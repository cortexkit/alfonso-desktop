//! How the dialog for one connection draws: its first view (what Alfonsos
//! may do, the rules, what was done in the person's name), Add a rule, and
//! one call of the history.

use alfonso_core::panes::connection_rules::all_computers::{
    Block, EVERYWHERE, TRY_AGAIN, here_only,
};
use alfonso_core::panes::connection_rules::{
    self as rules, ActionRow, AddLine, EntryRow, Lead, Mark, RowWrite, RuleRow, View, Who,
};
use alfonso_core::spoken;
use alfonso_core::wire::connection_rules::{Listed, RuleEffect};
use rune::{
    Color, Cursor, El, IntoPressHandler, LiveRegion, TextStyle, Tx, col, el, row, text_input,
};
use rune_kit::{SegmentedControl, Switch};

use super::{
    ADD, ADD_RULE, DOMAIN, EFFECT, Opened, SHOW_OLDER, TO, WHAT, WHO, action_key, alfonsos,
    entry_key, for_all, opened_mut, rule_button_key, rule_key, setting_key,
};
use crate::dialog::{BODY_TAB, Foot, Frame, Ground, Head, Weight, foot_action, head_tile};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size};
use crate::ui::scale::{
    BODY, CAPTION, CONTROL_CHIP, CONTROL_REGULAR, GROUP_BELOW, LABEL, RADIUS_CARD, RADIUS_CONTROL,
    S2, S4, S6, S8, S10, S12, S16, TEXT, TITLE, pill,
};
use crate::ui::{avatar, icon, picker};

/// The first view's width, and the other two's.
const WIDE: f32 = 620.;
const NARROW: f32 = 480.;
/// The body's inside edge, and the room above each section heading. The
/// spacing steps in `ui::scale` go from 16 to 24 with no 20; the other
/// content dialogs (Doctor, a tool call) keep this same inset, and this one
/// matches them.
const INSET: f32 = 20.;
/// A row's leading mark or creature.
const LEAD: f32 = 26.;
/// The avatar on the button that picks a Fonso.
const FACE: f32 = 18.;
/// The dot that stands in a history row's mark when its outcome is unknown.
const DOT: f32 = 6.;

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let mut foot = Foot::new([]);
    let (title, subtitle, body, width) = match &opened.state.view {
        View::Overview => (
            opened.name.clone(),
            rules::SUBTITLE.to_owned(),
            overview(s, opened),
            WIDE,
        ),
        View::Add(form) => {
            foot.cancel = true;
            let ready = form.who.is_some()
                && form.available(opened.state.listed.as_ref())
                && !form.sending();
            let weight = if ready {
                Weight::Primary
            } else {
                Weight::Preparing
            };
            let words = if for_all::goes_again(s, opened) {
                TRY_AGAIN.to_owned()
            } else {
                form.button()
            };
            let mut button = foot_action(s, ADD, &words, weight).bind(move |button| {
                button
                    .cursor(crate::ui::hand_if(ready))
                    .focusable(true)
                    .tab_index(BODY_TAB)
                    .press_on_return()
                    .disabled(!ready)
                    .on_press(super::press_add)
            });
            let (block, drawn) = for_all::block(s, opened).unzip();
            let drawn = drawn.flatten();
            if block.is_some() {
                // A press that began on what stood here before must not end
                // on this.
                let revision = opened.all.revision() * 2 + u64::from(drawn.is_some());
                button = button.for_review(opened.serial, revision, None, None, ready);
            }
            for_all::note_drawn(opened, drawn);
            foot.actions.push(button);
            (
                rules::ADD_TITLE.to_owned(),
                opened.name.clone(),
                add_view(s, opened, form, block),
                NARROW,
            )
        }
        View::Entry(id) => {
            foot.escape_action("Back");
            let entry = opened.state.entry(*id);
            (
                entry.map(rules::entry_title).unwrap_or_default(),
                opened.name.clone(),
                entry_view(s, opened, *id),
                NARROW,
            )
        }
    };
    let mut head = Head::new(s, &title);
    head.subtitle = Some(subtitle);
    head.tile = Some(head_tile(&icons::GLOBE, p.sheet_3, p.ink_2));
    Frame {
        width,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

fn line(words: impl Into<String>, style: TextStyle, ink: Color) -> El {
    rune::text(words.into()).font(style).color(ink)
}

fn caption(words: impl Into<String>, ink: Color) -> El {
    line(words, TEXT, ink).min_w(0.).wrap_anywhere()
}

fn section(words: &str, p: &Palette) -> El {
    line(words.to_uppercase(), CAPTION, p.ink_3)
        .role("heading")
        .pt(INSET)
        .pb(GROUP_BELOW)
}

/// The rows of a white card: rounded at the card's ends, a hairline
/// between.
fn card(rows: Vec<El>, p: &Palette) -> El {
    let n = rows.len();
    col()
        .w_full()
        .min_w(0.)
        .role("list")
        .children(rows.into_iter().enumerate().map(|(i, body)| {
            let (first, last) = (i == 0, i + 1 == n);
            let top = if first { RADIUS_CARD } else { 0. };
            let bottom = if last { RADIUS_CARD } else { 0. };
            col()
                .w_full()
                .min_w(0.)
                .fill(p.raised)
                .border_sides(
                    [
                        if first { 1. } else { 0. },
                        1.,
                        if last { 1. } else { 0. },
                        1.,
                    ],
                    p.rule,
                )
                .border_layout()
                .corners([top, top, bottom, bottom])
                .child(body)
                .children((!last).then(|| {
                    row()
                        .w_full()
                        .pl(S12)
                        .child(el().w_full().h(1.).fill(p.rule))
                }))
        }))
}

/// A grey box in place of a card: nothing to list, or why not.
fn quiet(p: &Palette, words: &str) -> El {
    // A column gives its words its own width, so they wrap.
    col()
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .child(caption(words, p.ink_3))
}

fn tag(words: &str, ink: Color, p: &Palette) -> El {
    row()
        .h(CONTROL_CHIP)
        .px(S8)
        .center_y()
        .radius(pill(CONTROL_CHIP))
        .fill(p.raised)
        .border(1., ink)
        .border_layout()
        .child(line(words, LABEL, ink).nowrap())
}

/// A command beside a heading, a caption or a rule: compact, as commands
/// beside rows are. A pointer press also gives it the keyboard, so Tab goes
/// on from it as from the dialog's other controls; a disabled one takes no
/// press.
fn small_button<M>(s: &App, words: &str, enabled: bool, press: impl IntoPressHandler<M>) -> El {
    let button =
        action::button(&s.palette, words, Weight::Plain, Size::Compact, enabled).focus_on_press();
    if enabled {
        button.on_press(press)
    } else {
        button
    }
}

/// A menu button's face: the choice in force and a chevron.
fn dropdown_face(p: &Palette, lead: Option<El>, words: &str, width: f32, placeholder: bool) -> El {
    row()
        .w(width)
        .h(CONTROL_REGULAR)
        .px(S10)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .children(lead.map(El::a11y_hidden))
        .child(
            line(words, BODY, if placeholder { p.ink_3 } else { p.ink })
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 13., p.ink_3).a11y_hidden())
}

/// A menu button keyed `key`, spoken as `label`, whose press opens its menu.
fn dropdown(
    s: &InWindow,
    key: String,
    label: String,
    face: El,
    enabled: bool,
    open: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    crate::menu::trigger(
        face.key(key)
            .role("button")
            .label(label)
            .focusable(enabled)
            .disabled(!enabled)
            .tab_index(BODY_TAB)
            .cursor(crate::ui::hand_if(enabled))
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if enabled {
                    open(s, tx);
                }
            }),
        menu_open,
    )
}

/// The fleet's name of an Alfonso, by its id.
fn namer(s: &App) -> impl Fn(&str) -> Option<String> {
    let fleet = alfonsos(s);
    move |id: &str| {
        fleet
            .iter()
            .find(|(agent, _)| agent == id)
            .map(|(_, name)| name.clone())
    }
}

fn lead(s: &App, lead: &Lead) -> El {
    let p = &s.palette;
    let agent = match lead {
        Lead::Alfonso(id) => crate::shown::ShownBy::of(&s.model, &None)
            .agents
            .iter()
            .find(|agent| agent.id == *id),
        Lead::Group => None,
    };
    match agent {
        Some(agent) => avatar(s, agent, LEAD).a11y_hidden(),
        None => el()
            .size(LEAD, LEAD)
            .radius(LEAD / 2.)
            .fill(p.sheet_3)
            .center()
            .a11y_hidden()
            .child(icon(&icons::USERS, 14., p.ink_2)),
    }
}

// ---- The first view

fn overview(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let state = &opened.state;
    let name = namer(s);
    let listed = state.listed.as_ref();
    let mut body = col()
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pb(INSET)
        .child(section(rules::MAY_DO, p));
    // Nothing is listed before the read has answered.
    if let Some(listed) = listed {
        body = body
            .child(card(
                rules::action_rows(listed)
                    .iter()
                    .map(|row| action_row(s, opened, row))
                    .collect(),
                p,
            ))
            .child(col().pt(S8).child(caption(rules::settings_note(), p.ink_3)));
    } else if state.listed_failed {
        body = body.child(quiet(p, rules::UNREAD));
    }
    body =
        body.child(
            row()
                .w_full()
                .items_end()
                .child(el().grow(1.).child(section(rules::RULES, p)))
                .child(el().pb(S6).child(
                    small_button(s, rules::ADD_A_RULE, true, super::open_form).key(ADD_RULE),
                )),
        );
    if let Some(listed) = listed {
        body = body.children(rules_card(s, opened, listed, &name));
    } else if state.listed_failed {
        body = body.child(quiet(p, rules::UNREAD));
    }
    body = body.child(section(rules::DONE, p));
    let entries = state.entries();
    if !entries.is_empty() {
        let (now, zone) = (s.fleet_model().now, s.zone());
        body = body
            .child(card(
                entries
                    .iter()
                    .map(|entry| entry_row(s, &rules::entry_row(entry, &name, now, zone)))
                    .collect(),
                p,
            ))
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .pt(S10)
                    .center_y()
                    .gap(S10)
                    .children(state.has_older().then(|| {
                        small_button(
                            s,
                            rules::SHOW_OLDER,
                            !state.reading_older(),
                            super::show_older,
                        )
                        .key(SHOW_OLDER)
                    }))
                    .child(caption(rules::KEPT, p.ink_3).shrink()),
            );
    } else if state.history_failed {
        body = body.child(quiet(p, rules::UNREAD));
    } else if state.history.is_some() {
        body = body.child(quiet(p, rules::NOTHING_YET));
    }
    body
}

fn rules_card(
    s: &InWindow,
    opened: &Opened,
    listed: &Listed,
    name: &dyn Fn(&str) -> Option<String>,
) -> Vec<El> {
    let p = &s.palette;
    if listed.rules.is_empty() {
        return vec![quiet(p, rules::NO_RULES)];
    }
    let mut parts = vec![card(
        listed
            .rules
            .iter()
            .map(|rule| rule_row(s, opened, &rules::rule_row(rule, name)))
            .collect(),
        p,
    )];
    parts.extend(
        listed
            .rules_omitted
            .and_then(rules::omitted)
            .map(|words| col().pt(S8).child(caption(words, p.ink_3))),
    );
    parts.push(col().pt(S8).child(caption(rules::RULES_NOTE, p.ink_3)));
    parts
}

fn action_row(s: &InWindow, opened: &Opened, shown: &ActionRow) -> El {
    let p = &s.palette;
    let write = opened.state.settings.get(&shown.action);
    let sending = matches!(write, Some(RowWrite::Sending(_)));
    let setting = shown.shown.map_or("\u{2014}", rules::effect_words);
    let description = if shown.available {
        setting
    } else {
        rules::UNAVAILABLE_SETTING
    };
    let action = shown.action.clone();
    let control = dropdown(
        s,
        setting_key(&shown.action),
        format!("{}, {description}", shown.title),
        dropdown_face(
            p,
            None,
            if shown.available {
                setting
            } else {
                rules::CHOOSE
            },
            132.,
            false,
        ),
        !sending,
        move |s, tx| super::open_setting_menu(s, &action, tx),
    );
    let refused = match write {
        Some(RowWrite::Refused(words)) => Some(words.as_str()),
        _ => None,
    };
    row()
        .key(action_key(&shown.action))
        .role("listitem")
        .label(format!("{}, {description}", shown.title))
        .focusable(true)
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S12)
        .py(S8)
        .items_start()
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .pt(S4)
                .child(
                    line(shown.title.clone(), TITLE, p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .children(shown.from.map(|from| caption(from, p.ink_3)))
                .children(refused.map(|words| caption(words, p.danger).role("alert"))),
        )
        .child(control)
}

fn rule_row(s: &InWindow, opened: &Opened, shown: &RuleRow) -> El {
    let p = &s.palette;
    let write = opened.state.revokes.get(&shown.id);
    let sending = matches!(write, Some(RowWrite::Sending(_)));
    let refused = match write {
        Some(RowWrite::Refused(words)) => Some(words.as_str()),
        _ => None,
    };
    let rule = shown.id.clone();
    let ink = if shown.allows { p.ok } else { p.danger };
    row()
        .key(rule_key(&shown.id))
        .role("listitem")
        .label(format!("{}, {}, {}", shown.title, shown.under, shown.tag()))
        .focusable(true)
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S12)
        .py(S8)
        .center_y()
        .child(lead(s, &shown.lead))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    line(shown.title.clone(), TITLE, p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(caption(shown.under.clone(), p.ink_3))
                .children(shown.elsewhere.map(|words| caption(words, p.ink_3)))
                .children(refused.map(|words| caption(words, p.danger).role("alert"))),
        )
        .child(tag(shown.tag(), ink, p))
        .children(shown.button().map(|words| {
            small_button(s, words, !sending, move |s: &mut App, tx: &mut Tx| {
                super::press_revoke(s, &rule, tx)
            })
            .key(rule_button_key(&shown.id))
            .label(spoken::on(
                words,
                &format!("{}, {}", shown.title, shown.under),
                sentences::Language::English,
            ))
        }))
}

fn entry_row(s: &InWindow, shown: &EntryRow) -> El {
    let p = &s.palette;
    let mark = match shown.mark {
        Mark::Allowed => icon(&icons::CHECK, 14., p.ok),
        Mark::Held => icon(&icons::CLOCK, 14., p.ask_ink),
        Mark::Refused => icon(&icons::X, 14., p.danger),
        Mark::Unknown => el().size(DOT, DOT).radius(pill(DOT)).fill(p.ink_3),
    };
    let id = shown.id;
    row()
        .key(entry_key(shown.id))
        .role("button")
        .label(format!("{}, {}", shown.title, shown.under))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .hover(p.sheet_2)
        .on_press(move |s: &mut App, tx: &mut Tx| super::open_entry(s, id, tx))
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S12)
        .py(S8)
        .center_y()
        .child(el().w(LEAD).center().a11y_hidden().child(mark))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    line(shown.title.clone(), BODY, p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(caption(shown.under.clone(), p.ink_3)),
        )
        .child(icon(&icons::CHEVRON_RIGHT, 13., p.ink_4).a11y_hidden())
}

// ---- Add a rule

fn labelled(p: &Palette, label: &str, control: El) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .items_start()
        .child(
            el().w(64.)
                .pt(S6)
                .a11y_hidden()
                .child(line(label, LABEL, p.ink_2)),
        )
        .child(control)
}

/// Where the rule counts, above the buttons. Its room is there before there
/// is anything to say, so that an answer moves nothing: two lines for what
/// would be signed, which one long name can take, and one for where it counts.
fn computers_block(s: &InWindow, block: Block) -> El {
    const LINE: f32 = 16.;
    let p = &s.palette;
    let (lines, counts) = match block {
        Block::Empty => (Vec::new(), None),
        Block::Everywhere(lines) => (lines, Some(EVERYWHERE.to_owned())),
        Block::HereOnly(from) => (Vec::new(), Some(here_only(from, s.model.now, s.zone()))),
    };
    col()
        .key("connection-add-computers")
        .w_full()
        .min_w(0.)
        .min_h(3. * LINE + S4)
        .gap(S4)
        .role("status")
        .live_region(LiveRegion::Polite)
        .children(lines.into_iter().map(|words| caption(words, p.ink)))
        .children(counts.map(|words| caption(words, p.ink_3)))
}

fn add_view(s: &InWindow, opened: &Opened, form: &rules::AddForm, computers: Option<Block>) -> El {
    let p = &s.palette;
    let window = s.id();
    let name = namer(s);
    let listed = opened.state.listed.as_ref();
    let typed = opened.to.text.as_str();
    let who = match &form.who {
        None => None,
        Some(Who::Any) => Some(rules::ANY_ALFONSO.to_owned()),
        Some(Who::Alfonso(id)) => Some(name(id).unwrap_or_else(|| "A Fonso".into())),
    };
    let what = rules::what_choices(listed)
        .into_iter()
        .find(|(action, _)| *action == form.what)
        .map_or_else(|| rules::UNAVAILABLE.to_owned(), |(_, title)| title);
    let effect = SegmentedControl::new(
        &[rules::ALLOW, rules::DONT_ALLOW],
        Some(usize::from(form.effect == RuleEffect::Deny)),
    )
    .label(format!("{} or {}", rules::ALLOW, rules::DONT_ALLOW))
    .on_pick(super::pick_effect)
    .build(&s.kit)
    .key(EFFECT);
    let who_shown = who.clone().unwrap_or_else(|| rules::CHOOSE.to_owned());
    let face = match &form.who {
        None => None,
        Some(Who::Any) => Some(icon(&icons::USERS, 14., p.ink_3)),
        Some(Who::Alfonso(id)) => s.agent(id).map(|agent| avatar(s, agent, FACE)),
    };
    let who_control = picker::trigger(
        dropdown(
            s,
            WHO.into(),
            format!("{}, {who_shown}", rules::WHO),
            dropdown_face(p, face, &who_shown, 260., who.is_none()),
            true,
            super::open_who,
        ),
        picker::open_from(s, window, WHO),
    );
    let what_control = dropdown(
        s,
        WHAT.into(),
        format!("{}, {what}", rules::WHAT),
        dropdown_face(p, None, &what, 260., false),
        true,
        super::open_what_menu,
    );
    let field_line = match &form.line {
        Some(AddLine::Field(words)) => Some(words.as_str()),
        _ => None,
    };
    let to = form.kind(listed).map(|kind| {
        let placeholder = rules::placeholder(kind);
        let field = text_input(&opened.to, BODY)
            .key(TO)
            .label(placeholder.to_owned())
            .single_line()
            .placeholder(placeholder.to_owned(), p.ink_3)
            .color(p.ink)
            .caret(p.ink, p.text_selection)
            .grow(1.)
            .min_w(0.)
            .no_focus_ring()
            .tab_index(BODY_TAB)
            .on_input_key(super::field_key)
            .on_edit(move |s: &mut App| {
                s.editor_or_spare(|s| {
                    let opened = opened_mut(s, window)?;
                    if let Some(form) = opened.state.form_mut() {
                        form.edited();
                    }
                    Some(&mut opened.to)
                })
            });
        let frame = row()
            .w(260.)
            .min_w(0.)
            .shrink()
            .h(CONTROL_REGULAR)
            .px(S10)
            .center_y()
            .radius(RADIUS_CONTROL)
            .fill(p.raised)
            .border(
                1.,
                if field_line.is_some() {
                    p.danger
                } else {
                    p.control_rule
                },
            )
            .border_layout()
            .focus_within_ring(2., 0., p.control_ring)
            .child(field);
        let control = col()
            .gap(S6)
            .min_w(0.)
            .grow(1.)
            .shrink()
            .child(frame)
            .child(
                row()
                    .gap(S8)
                    .center_y()
                    .child(
                        Switch::new(form.domain)
                            .label(rules::ANYONE_AT_DOMAIN)
                            .hide_label()
                            .on_toggle_tx(super::toggle_domain)
                            .build(&s.kit)
                            .tab_index(BODY_TAB)
                            .key(DOMAIN),
                    )
                    // The switch's spoken label, drawn after it.
                    .child(line(rules::ANYONE_AT_DOMAIN, TEXT, p.ink_2).a11y_hidden()),
            )
            .children(field_line.map(|words| caption(words, p.danger).role("alert")))
            .children(
                (field_line.is_none() && typed.trim().is_empty())
                    .then(|| caption(rules::LEFT_EMPTY, p.ink_3)),
            );
        labelled(p, rules::TO, control)
    });
    let sentence = match form.sentence(listed, &name, typed) {
        Some(words) => line(words, TITLE, p.ink),
        None if !form.available(listed) => line(rules::CHOOSE_ANOTHER, BODY, p.ink_3),
        None => line(rules::CHOOSE_WHO, BODY, p.ink_3),
    };
    let under = match &form.line {
        Some(AddLine::Quiet(words)) => Some(caption(words.clone(), p.ink_3).role("status")),
        Some(AddLine::Danger(words)) => Some(caption(words.clone(), p.danger).role("alert")),
        Some(AddLine::Field(_)) => None,
        None => {
            (form.who.is_some() && form.available(listed)).then(|| caption(form.note(), p.ink_3))
        }
    };
    col()
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pt(S16)
        .pb(INSET)
        .gap(S12)
        .child(effect)
        .child(labelled(p, rules::WHO, who_control))
        .child(labelled(p, rules::WHAT, what_control))
        .children(to)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S6)
                .pt(S4)
                .child(line(rules::RULE.to_uppercase(), CAPTION, p.ink_3).role("heading"))
                .child(
                    // A column gives the sentence its own width, so it wraps.
                    col()
                        .w_full()
                        .min_w(0.)
                        .px(S12)
                        .py(S10)
                        .radius(RADIUS_CARD)
                        .fill(p.sheet_2)
                        .role("status")
                        .child(sentence.min_w(0.).wrap_anywhere()),
                )
                .children(under),
        )
        .children(computers.map(|block| computers_block(s, block)))
}

// ---- One call

fn entry_view(s: &InWindow, opened: &Opened, id: i64) -> El {
    let p = &s.palette;
    let name = namer(s);
    let facts = opened
        .state
        .entry(id)
        .map(|entry| rules::entry_facts(entry, &name, s.zone()))
        .unwrap_or_default();
    col()
        .w_full()
        .min_w(0.)
        .px(INSET)
        .py(S16)
        .gap(S8)
        .children(facts.into_iter().map(|fact| {
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .items_start()
                .role("label")
                .child(line(fact.label, TEXT, p.ink_3).w(72.))
                .child(
                    line(fact.value, BODY, p.ink)
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .wrap_anywhere(),
                )
        }))
}
