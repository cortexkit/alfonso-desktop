//! The title bar's approvals list. Opening a row never answers the card.

use std::rc::Rc;

use alfonso_core::panes::approvals_panel::{self as rules, Approval, Mark, Target};
use rune::{
    Color, Cursor, Cx, El, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text,
};

use crate::icons;
use crate::state::{App, Which};
use crate::title_panel::{self, Focus};
use crate::ui::scale::{RADIUS_CARD, S2, S8, S10};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, avatar, icon};

pub const TRIGGER: &str = "approvals";
const SURFACE: &str = "approvals-panel";
const LIST: &str = "approvals-list";
const WIDTH: f32 = 400.;
const LIST_LIMIT: usize = 50;
const PAD: f32 = 6.;
const HEAD: f32 = 28.;

pub struct Opened {
    panel: rules::Panel,
    focus: Focus,
}

pub(crate) fn ordered(s: &App) -> Vec<Approval<'_>> {
    rules::ordered(
        &s.model,
        s.data.device_approvals.pending_cards(),
        crate::source::settings_waiting::file_request(s),
        crate::panes::settings::invites_to_protect(s),
        &s.data.approval_keys.cells.waiting,
    )
}

pub fn toggle_button(s: &mut App, tx: &mut Tx) {
    toggle(s, tx.press_point().is_none(), tx);
}

pub fn toggle(s: &mut App, keyboard: bool, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).dialog.is_some() {
        return;
    }
    if s.windows.get(tx.window_key()).approvals_panel.is_some() {
        close(s, tx);
        return;
    }
    let approvals = ordered(s);
    if approvals.is_empty() {
        return;
    }
    let panel = rules::Panel::new(&approvals, keyboard);
    s.windows.get_mut(tx.window_key()).work_search.leave();
    let focus =
        crate::notices_panel::dismiss(s, tx.window_key()).unwrap_or_else(|| Focus::capture(tx));
    *s.windows.get_mut(tx.window_key()).approvals_panel = Some(Opened { panel, focus });
    tx.instant();
    crate::ui::focus(tx, SURFACE);
    tx.scroll_to_instant(LIST, 0., 0.);
}

pub(crate) fn dismiss(s: &mut App, which: impl Which) -> Option<Focus> {
    s.windows.get(which).approvals_panel.as_ref()?;
    s.windows
        .get_mut(which)
        .approvals_panel
        .take()
        .map(|held| held.focus)
}

fn close(s: &mut App, tx: &mut Tx) {
    if let Some(focus) = dismiss(s, tx.window_key())
        && s.windows.get(tx.window_key()).dialog.is_none()
    {
        focus.restore(tx);
    }
}

/// The window's normal poll handles expiry after the model's clock changes.
pub(crate) fn close_if_empty(s: &mut App, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).approvals_panel.is_some() && ordered(s).is_empty() {
        close(s, tx);
        return true;
    }
    false
}

fn open(s: &mut App, target: &Target, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).dialog.is_some()
        || s.windows.get(tx.window_key()).approvals_panel.is_none()
        || !ordered(s)
            .into_iter()
            .any(|approval| target.matches(approval))
    {
        return;
    }
    close(s, tx);
    match target {
        Target::Ask(id) if crate::source::settings_waiting::has_program_review(s, id) => {
            crate::panes::settings::file_change::open_in_settings(s, tx);
        }
        Target::Ask(id) => {
            crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), id);
        }
        Target::Computers(_) => s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx),
        Target::Settings(_) => crate::panes::settings::file_change::open_in_settings(s, tx),
        Target::ProtectSettings => {
            crate::panes::settings::approval_review::open_in_settings(s, tx);
        }
        Target::Presence(computer, id) => {
            use crate::dialog::one_holder::By;
            use crate::source::approval_key::presence_ui::review_gate::live;
            let held = (computer.clone(), id.clone());
            if !live::reopen(s, By::Press(tx), &held) {
                crate::dialog::presence::open(s, By::Press(tx), held);
            }
        }
    }
}

pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).dialog.is_some() || ev.mods != Mods::default() {
        return false;
    }
    let Some(held) = s.windows.get(tx.window_key()).approvals_panel.as_ref() else {
        return false;
    };
    match ev.key {
        Key::Escape => close(s, tx),
        Key::Enter => {
            if let Some(target) = held.panel.pick(&ordered(s)) {
                open(s, &target, tx);
            }
        }
        Key::Up | Key::Down => {
            let approvals = ordered(s);
            let mut panel = rules::Panel {
                reached: held.panel.reached.clone(),
            };
            let by = if ev.key == Key::Up { -1 } else { 1 };
            if panel.step(&approvals, by).is_some() {
                if let Some(target) = &panel.reached {
                    tx.instant();
                    tx.scroll_into_view_in(LIST, row_key(target));
                }
                s.windows
                    .get_mut(tx.window_key())
                    .approvals_panel
                    .as_mut()
                    .expect("open panel")
                    .panel = panel;
            }
        }
        Key::Tab => {}
        _ => return false,
    }
    true
}

fn row_key(target: &Target) -> String {
    match target {
        Target::Ask(id) => format!("approval-ask-{id}"),
        Target::Computers(id) => format!("approval-device-{id}"),
        Target::Settings(digest) => format!("approval-settings-{digest}"),
        Target::ProtectSettings => "approval-protect-settings".to_owned(),
        Target::Presence(computer, id) => format!("approval-presence-{computer}-{id}"),
    }
}

/// Lays the panel above the view and below any dialog, like Notices.
pub fn draw(s: &App, which: impl Which, cx: &Cx<App>, layer: &mut Vec<El>) {
    // Closures keep the window's id, which outlives the key it came from.
    let which = s.windows.id_of(which);
    let Some(held) = s.windows.get(which).approvals_panel.as_ref() else {
        return;
    };
    let Some([wide, high]) = title_panel::size(cx) else {
        return;
    };
    let approvals = ordered(s);
    if approvals.is_empty() {
        return;
    }
    let inset = crate::shell::VIEW_INSET + crate::shell::PANE_INSET;
    let width = WIDTH.min((wide - 2. * inset).max(0.));
    let right = cx
        .layout(TRIGGER)
        .map_or(wide - inset, |[x, _, w, _]| x + w);
    let left = (right - width).clamp(inset.min(wide), (wide - inset - width).max(inset.min(wide)));
    if s.windows.get(which).dialog.is_none() {
        title_panel::outside(cx, layer, TRIGGER, [wide, high], close);
    }
    let max_height = high * 0.7;
    let max_list = (max_height - HEAD - 2. * PAD - 2.).max(0.);
    let p = &s.palette;
    let list = col()
        .key(LIST)
        .role("list")
        .label(rules::TITLE)
        .w_full()
        .min_h(0.)
        .max_h(max_list)
        .shrink()
        .scroll(ScrollSpec::default());
    let total = approvals.len();
    let list = if total <= LIST_LIMIT {
        list.children(
            approvals
                .into_iter()
                .enumerate()
                .map(|(at, approval)| card(s, held, approval, at, total)),
        )
    } else {
        let targets: Rc<Vec<_>> = Rc::new(approvals.into_iter().map(Approval::target).collect());
        let keys = targets.clone();
        list.h(max_list).child(
            col()
                .w_full()
                .growth(rune::GrowthSpec::default())
                .virtual_rows(
                    targets.len(),
                    54.,
                    move |_: &App, at| row_key(&keys[at]).into(),
                    move |s: &App, at| {
                        let Some(held) = s.windows.get(which).approvals_panel.as_ref() else {
                            return el();
                        };
                        find(s, &targets[at])
                            .map_or_else(el, |approval| card(s, held, approval, at, total))
                    },
                )
                .virtual_overscan(0., 0.),
        )
    };
    layer.push(
        title_panel::surface(p, SURFACE, rules::TITLE, left, width, max_height)
            .padding(PAD)
            .on_key(key)
            .child(
                row()
                    .center_y()
                    .h(HEAD)
                    .px(S10)
                    .child(
                        text(rules::CAPTION)
                            .font(TextStyle::new(10.5, SEMIBOLD).lh(14.).tracking(0.63))
                            .color(p.ink_3),
                    )
                    .child(el().grow(1.))
                    .child(words(rules::ORDER, 12., 16., REGULAR, p.ink_3)),
            )
            .child(list),
    );
}

fn find<'a>(s: &'a App, target: &Target) -> Option<Approval<'a>> {
    match target {
        Target::Ask(id) => s
            .model
            .asks
            .iter()
            .find(|ask| ask.id == *id)
            .map(Approval::Card),
        Target::Computers(id) => s
            .data
            .device_approvals
            .pending_cards()
            .iter()
            .find(|card| card.id == *id)
            .map(Approval::Device),
        Target::Settings(digest) => crate::source::settings_waiting::file_request(s)
            .filter(|row| row.digest == *digest)
            .map(Approval::Settings),
        Target::ProtectSettings => {
            crate::panes::settings::invites_to_protect(s).then_some(Approval::ProtectSettings)
        }
        Target::Presence(computer, id) => s
            .data
            .approval_keys
            .cells
            .waiting
            .iter()
            .find(|row| row.computer == *computer && row.request_id == *id)
            .map(Approval::Presence),
    }
}

fn words(value: impl Into<String>, size: f32, line: f32, weight: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(line))
        .color(ink)
}

fn card(s: &App, held: &Opened, approval: Approval<'_>, at: usize, total: usize) -> El {
    let target = approval.target();
    let reached = held.panel.reached.as_ref() == Some(&target);
    // A paired computer's card is shown with that computer's name.
    let there = match approval {
        Approval::Card(ask) => s
            .data
            .approvals
            .computer_of(&ask.id)
            .map(|computer| s.data.approval_computer_name(computer)),
        Approval::Device(_)
        | Approval::Settings(_)
        | Approval::ProtectSettings
        | Approval::Presence(_) => None,
    };
    let spoken = rules::row(
        &s.model,
        &s.data.approvals,
        approval,
        s.zone(),
        there.as_deref(),
        &crate::panes::ask_dialog::headline_lines,
        &|id| crate::panes::ask_dialog::settings_card::approvable_here(s, None, id),
    );
    let deadline = match approval {
        Approval::Card(ask) => ask.expires,
        Approval::Device(card) => card.due_at,
        Approval::Presence(row) => Some(row.clock.our_time(row.expires_at_ms)),
        Approval::Settings(_) | Approval::ProtectSettings => None,
    };
    let mut label = if let Approval::Card(ask) = approval
        && let Some(details) = s
            .data
            .approvals
            .cards
            .get(&ask.id)
            .and_then(|card| card.sandbox_escape.as_ref())
    {
        let command = alfonso_core::panes::ask_dialog::approval::spoken_command(details);
        format!("{} wants to run {command}", spoken.who)
    } else {
        spoken.spoken_label()
    };
    if let Some(at) = deadline.and_then(|at| s.zone().at(at)) {
        label.push_str(&format!(", expires at {}", at.format("%H:%M")));
    }
    label.push_str(&format!(", {} of {total}", at + 1));
    // A card whose text Approvals holds in memory only shows that text's
    // label here, never the text: the card itself opens it.
    let preview = match approval {
        Approval::Card(ask) => {
            s.data
                .approvals
                .cards
                .get(&ask.id)
                .and_then(|card| match &card.transient_preview {
                    Some(Ok(marker)) if card.state == "pending" => Some(marker.label.clone()),
                    _ => None,
                })
        }
        Approval::Device(_)
        | Approval::Settings(_)
        | Approval::ProtectSettings
        | Approval::Presence(_) => None,
    };
    let label = match &preview {
        Some(preview) => format!("{label}, {preview}"),
        None => label,
    };
    let p = &s.palette;
    let disc = |shape| {
        row()
            .size(22., 22.)
            .center()
            .radius(11.)
            .fill(p.sheet_2)
            .child(icon(shape, 12., p.ink_2))
    };
    let mark = match spoken.mark {
        // A row about a Fonso always shows its avatar. That it is urgent
        // stands at the end of the line.
        Mark::Alfonso(agent) => avatar(s, agent, 22.),
        _ if spoken.high_priority => {
            row()
                .size(22., 22.)
                .center()
                .child(icon(&icons::SHIELD_CHECK, 16., p.ask_ink))
        }
        Mark::Flow => disc(&icons::WORKFLOW),
        Mark::Device => disc(crate::shell::place_icon(crate::views::COMPUTERS_PLACE)),
        Mark::Module => disc(&icons::BLOCKS),
        Mark::Settings => disc(&icons::SETTINGS),
        Mark::Presence => disc(crate::dialog::presence::fingerprint()),
    };
    let line = row()
        .center_y()
        .gap(S8)
        .min_w(0.)
        .shrink()
        .w_full()
        .child(
            words(spoken.byline(), 12., 16., REGULAR, p.ink_3)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(spoken.high_priority.then(|| {
            text(rules::HIGH)
                .font(crate::ui::scale::ACTION_LABEL)
                .color(p.ask_ink)
        }))
        .children(spoken.time.map(|time| {
            words(
                time.words,
                12.,
                16.,
                if time.soon { MEDIUM } else { REGULAR },
                if time.soon { p.danger } else { p.ink_3 },
            )
            .max_w(182.)
            .truncate()
        }));
    row()
        .key(row_key(&target))
        .role("button")
        .label(label)
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(9.)
        .py(7.)
        .radius(RADIUS_CARD)
        .border(1., if reached { p.rule } else { Color::TRANSPARENT })
        .border_layout()
        .fill(if reached {
            p.sheet_2
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(p.sheet_2)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, &target, tx))
        .child(col().pt(S2).child(mark))
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S2)
                .child(line)
                .child({
                    let question = words(spoken.question.into_owned(), 13., 18., MEDIUM, p.ink)
                        .min_w(0.)
                        .w_full()
                        // A word longer than the panel is wide breaks
                        // inside itself; cut at the edge it read as
                        // the whole question.
                        .wrap_anywhere()
                        .max_lines(2);
                    match preview {
                        Some(preview) => row()
                            .w_full()
                            .min_w(0.)
                            .items_start()
                            .gap(S8)
                            .child(question.grow(1.).shrink())
                            .child(
                                crate::ui::kit::tag(
                                    s,
                                    preview,
                                    crate::ui::kit::Tone::Waiting,
                                    None,
                                )
                                .key("approvals-row-preview")
                                .a11y_hidden(),
                            ),
                        None => question,
                    }
                })
                .children(spoken.about.map(|about| {
                    text(about)
                        .font(crate::ui::scale::TEXT)
                        .color(p.ink_2)
                        .min_w(0.)
                        .w_full()
                        .wrap_anywhere()
                        .max_lines(2)
                }))
                .children(spoken.link.map(|link| {
                    row()
                        .center_y()
                        .gap(S2)
                        .child(words(link, 12., 16., REGULAR, p.ink_3))
                        .child(icon(&icons::CHEVRON_RIGHT, 12., p.ink_4))
                })),
        )
}

pub(crate) mod scenes;
#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn approvals_accessible_rows_name_the_request_deadline_and_position() {
    use crate::screen_tests::{settle, window_of};
    use rune::accesskit::Role;
    let mut rt = window_of((1440., 1080.));
    rt.update(|s, _| scenes::chat(s, true));
    settle(&mut rt, 3);
    rt.update(|s, tx| toggle(s, true, tx));
    settle(&mut rt, 3);
    let tree = rt.accessibility_tree();
    let labels: Vec<_> = tree
        .nodes
        .iter()
        .filter_map(|(_, node)| {
            (node.role() == Role::Button)
                .then(|| node.label())
                .flatten()
        })
        .filter(|label| label.ends_with(" of 3"))
        .collect();
    assert_eq!(labels.len(), 3);
    for position in 1..=3 {
        assert!(
            labels
                .iter()
                .any(|label| label.ends_with(&format!(", {position} of 3")))
        );
    }
    let command = labels
        .iter()
        .find(|label| label.contains("Run one command outside the sandbox?"))
        .expect("command row");
    let agent = &rt.state.model.agents[0].name;
    assert!(command.contains(agent), "{command}");
    let expires = rt.state.zone().at(rt.state.model.now + 120_000).unwrap();
    assert!(
        command.contains(&format!(", expires at {}", expires.format("%H:%M"))),
        "{command}"
    );
}

#[cfg(test)]
#[test]
fn approvals_accessible_command_row_names_the_command_itself() {
    use crate::screen_tests::{settle, window_of};
    let scene = crate::panes::ask_dialog::sandbox_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "sandbox-approval-rest")
        .unwrap()
        .1;
    let mut rt = window_of((1440., 1080.));
    rt.update(|s, _| scene(s));
    settle(&mut rt, 3);
    rt.update(|s, tx| {
        s.close_dialog(tx.window_key());
        toggle(s, true, tx);
    });
    settle(&mut rt, 3);
    let tree = rt.accessibility_tree();
    let command = tree
        .nodes
        .iter()
        .find_map(|(_, node)| node.label().filter(|label| label.contains("wants to run")))
        .expect("command row");
    let command = command.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        command.starts_with("One of Lark's workers wants to run printf"),
        "{command}"
    );
    assert!(command.contains("'Garden inventory'"), "{command}");
    assert!(command.contains(", expires at "), "{command}");
    assert!(command.ends_with(", 1 of 1"), "{command}");
}
