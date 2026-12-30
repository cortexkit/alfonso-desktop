//! The picked flow, drawn in the order and words supplied by core.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use alfonso_core::gate::Press;
use alfonso_core::model::Model;
use alfonso_core::panes::flows::{
    self as rules, Clocks, Fact, PersonaSwitch, RunRow, Section, Selection, Source, TitleSource,
    Uninstall,
};
use alfonso_core::wire::flows::{Flow, Flows, KeyNeeded, Tab};
use alfonso_core::wire::persona_flows::Override;
use rune::{Color, Cursor, El, Key, KeyEvent, Mods, Tx, WakeKey, col, row, text};

use super::flows::{self, caption, code, dot, line, step_key, viewport};
use super::sign_ins::{self, FlowKeyButtons};
use super::{Drawn, GUTTER, note, notice};
use crate::icons;
use crate::palette::Palette;
use crate::shown::{Shown, ShownBy};
use crate::source::Data;
use crate::source::place_writes::Pressed;
use crate::source::reach::WritePlace;
use crate::source::screen_reader::Target;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::Painted;
use crate::ui::scale::{
    CONTROL_REGULAR, FLOW_THERE, GROUP_BELOW, META, RADIUS_CONTROL, S2, S4, S6, S10, S12,
};
use crate::ui::{REGULAR, SEMIBOLD, kit};
use crate::views::Component;

mod toggle;

/// The pane, and the window, whose Uninstall button was pressed once and
/// waits, for a few seconds, for the second press. The press arms the
/// shared flow, so this is shared too, but only that pane of that window
/// takes the confirming press; each window keeps its own scroll
/// ([`Views`]).
#[derive(Default)]
pub struct State {
    confirmation: Option<Confirmation>,
}

/// Each pane's scroll position and last drawn controls in one window.
#[derive(Default)]
pub struct Views {
    scroll: RefCell<HashMap<u64, rune::Live<[f32; 2]>>>,
    controls: RefCell<HashMap<u64, Controls>>,
    /// The first moment, on the app's clock, at which a key the window's
    /// details ask for can no longer be added. Only the poll reads it
    /// ([`wake_for_keys`]).
    key_deadline: Option<i64>,
}

/// Shortcuts use the same copy as the drawn handler, not a replacement
/// that arrived before the next draw.
#[derive(Default)]
struct Controls {
    keys: FlowKeyButtons,
    toggle: Weak<Painted<toggle::ReviewedToggle>>,
    uninstall: Weak<Painted<Reviewed>>,
    switch: Weak<Painted<Switch>>,
    revision: u64,
    /// The flow of a paired computer whose buttons the person last saw. The
    /// buttons built for a press after that computer's link changed were
    /// never drawn and do nothing; this one tells the person why.
    seen: Option<Reviewed>,
}

impl Controls {
    /// Notes the flow whose buttons are drawn now, before they're replaced.
    fn note_seen(&mut self) {
        let toggle = self.toggle.upgrade().filter(|drawn| drawn.painted());
        let uninstall = self.uninstall.upgrade().filter(|drawn| drawn.painted());
        let seen = toggle
            .map(|drawn| drawn.action.reviewed().clone())
            .or_else(|| uninstall.map(|drawn| drawn.action.clone()));
        if let Some(seen) = seen {
            self.seen = seen.computer().is_some().then_some(seen);
        }
    }
}

struct Confirmation {
    window: WindowId,
    view: String,
    pane: u64,
    /// The paired computer the readied flow is on; none for this one.
    computer: Option<String>,
    /// When it lapses, on the clock of the window it was readied in.
    until: f64,
}

/// Whether an Uninstall was readied by a press in a pane other than pane
/// `pane` of the window `window`. That press's pane alone takes the
/// confirming press, so a readied Uninstall shown in another window is never
/// answered there.
fn readied_elsewhere(s: &App, window: WindowId, pane: u64) -> bool {
    s.panes
        .flow_details
        .confirmation
        .as_ref()
        .is_some_and(|readied| (readied.window, readied.pane) != (window, pane))
}

const END: f32 = 14.;

/// Words that a person or a Fonso wrote, whole and selectable.
fn passage(words: impl Into<String>, p: &Palette) -> El {
    line(words, 13.5, REGULAR, p.ink)
        .w_full()
        .min_w(0.)
        .wrap()
        .selectable(true)
}

pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let held = &s.data.flows;
    let selection = flows::selection(s, s.id());
    if !selection.alone && held.tab == Tab::Templates {
        return Some(flows::templates::details(s, pane));
    }
    // An armed Uninstall shows as armed until the poll lets it go when its
    // time is up (`expire`), so the draw reads no clock of its own. A key
    // still needed ends by the app's clock, at the very moment the poll has
    // the pane built again (`wake_for_keys`); the model's clock would show
    // it up to a minute longer.
    let clocks = Clocks {
        now: s.fleet_model().now,
        app: s.app_clock_ms(),
        instant: crate::state::opened(),
        zone: s.zone(),
    };
    let sources = flows::pick_sources(&s.data);
    let (model, modules) = (&s.model, &s.data.module_names);
    let shown = match rules::details_over(held, &sources, selection, model, modules, clocks) {
        Ok(shown) => shown,
        Err(reason) => return Some(notice(s, pane, Component::FlowDetails, reason.words())),
    };
    let p = &s.palette;
    let head = col()
        .w_full()
        .gap(S2)
        .child(if shown.small_title {
            code(shown.title, p)
        } else {
            line(shown.title, 15., SEMIBOLD, p.ink)
                .min_w(0.)
                .wrap_anywhere()
        })
        .children(shown.on.map(|on| {
            text(on.as_str())
                .font(FLOW_THERE)
                .color(p.ink_3)
                .key(format!("flow-{pane}-computer"))
                .min_w(0.)
                .truncate()
                .help(on)
        }))
        .children(shown.purpose.map(|purpose| {
            line(purpose, 12.5, REGULAR, p.ink_2)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
        }));
    let mut controls = s.window().panes.flow_details.controls.borrow_mut();
    let controls = controls.entry(pane).or_default();
    controls.note_seen();
    // The details just drawn name a flow, so its computer is among these.
    let picked = flows::picked(s, s.id());
    let source = picked.as_ref().map(|(source, _)| *source);
    let computer = source.and_then(|source| source.computer);
    let held = source.map_or(&**held, |source| source.held);
    let reviewed = || {
        Reviewed::of(
            &s.data,
            &s.model,
            &source.expect("a flow is drawn"),
            shown.flow,
        )
    };
    let sections = col()
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pb(END)
        .gap(14.)
        .child(head)
        .children(shown.sections.into_iter().map(|section| {
            match section {
                Section::Author {
                    field,
                    title,
                    attribution,
                    text,
                } => col()
                    .key(format!("flow-{pane}-{field}"))
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .child(caption(title, p).role("heading").label(title))
                    .child(line(attribution, 11.5, REGULAR, p.ink_3).wrap())
                    // These are the author's words, not markup supplied by the app.
                    .child(passage(text, p)),
                Section::Value { name, words } => col()
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .child(caption(&name, p).role("heading").label(name))
                    .child(passage(words, p)),
                Section::Facts(facts) => {
                    let mut keys = Vec::new();
                    let rows = facts.into_iter().map(|mut fact| match fact.key.take() {
                        Some(asked) => {
                            keys.push(asked.clone());
                            sign_ins::flow_key_row(s, pane, asked, &mut controls.keys)
                        }
                        None => fact_row(s, fact),
                    });
                    let facts = col()
                        .key(format!("flow-{pane}-facts"))
                        .w_full()
                        .min_w(0.)
                        .gap(S4)
                        .children(rows);
                    facts.children(sign_ins::flow_key_left_open(s, pane, &keys))
                }
                Section::OverReason(words) => text(words.to_owned())
                    .font(META)
                    .color(p.ink_3)
                    .wrap()
                    .min_w(0.)
                    .wrap_anywhere(),
                Section::Notice(reason) => note(reason.words(), p),
                Section::Text { id, title, text } => col()
                    .key(format!("{id}-{pane}"))
                    .gap(3.)
                    .child(caption(title, p))
                    .child(line(text, 12., REGULAR, p.ink_2).min_w(0.).wrap()),
                Section::Calls { title, modules } => col()
                    .key(format!("flow-grants-{pane}"))
                    .w_full()
                    .min_w(0.)
                    // The caption keeps clear of the first call, whose fill
                    // under the pointer would otherwise run up to its words.
                    .gap(GROUP_BELOW)
                    .child(caption(title, p))
                    .child(
                        col().w_full().min_w(0.).gap(3.).children(
                            modules
                                .into_iter()
                                .map(|module| calls(s, pane, computer, &shown.flow.id, module)),
                        ),
                    ),
                Section::Runs { title, rows, empty } => col()
                    .gap(S4)
                    .child(caption(title, p))
                    .children(empty.map(|empty| note(empty, p)))
                    .children(rows.into_iter().map(|item| run_row(item, p))),
                Section::Installs { title, rows } => {
                    col().gap(3.).child(caption(title, p)).children(
                        rows.into_iter()
                            .map(|words| line(words, 12., REGULAR, p.ink_2).min_w(0.).wrap()),
                    )
                }
                Section::Toggle(control) => toggle::draw(s, pane, controls, reviewed(), control),
                Section::Uninstall(control) => {
                    // Readied by a press in another pane or window, it waits
                    // for the confirming press there, and shows at rest here.
                    let control = if readied_elsewhere(s, s.id(), pane) {
                        control.at_rest()
                    } else {
                        control
                    };
                    let drawn = Painted::bind(
                        &mut controls.uninstall,
                        &mut controls.revision,
                        reviewed(),
                        control.label,
                    );
                    let enabled = control.enabled && held.toggling(&shown.flow.id).is_none();
                    uninstall(pane, drawn, control, enabled, p)
                }
                Section::Kept(words) => line(words, 11.5, REGULAR, p.ink_3)
                    .min_w(0.)
                    .wrap_anywhere(),
                Section::Behind(words) => text(words)
                    .font(FLOW_THERE)
                    .color(p.ink_2)
                    .key(format!("flow-{pane}-behind"))
                    .min_w(0.)
                    .wrap_anywhere(),
                Section::DoThere(words) => text(words)
                    .font(FLOW_THERE)
                    .color(p.ink_2)
                    .key(format!("flow-{pane}-do-there"))
                    .min_w(0.)
                    .wrap_anywhere(),
                Section::ActionFailed(reason) => {
                    let ink = p.write_failure(reason);
                    line(reason, 12., REGULAR, ink).min_w(0.).wrap_anywhere()
                }
                Section::PersonaSwitch(control) => {
                    let drawn = Painted::bind(
                        &mut controls.switch,
                        &mut controls.revision,
                        Switch::of(reviewed(), &control),
                        if control.busy { "busy" } else { "ready" },
                    );
                    persona(pane, drawn, control, p)
                }
            }
        }));
    Some(Drawn {
        recessed: false,
        column: None,
        body: scroll_body(s, pane, sections),
        count: None,
        bare: false,
        trailing: None,
    })
}

pub(super) fn scroll_body(s: &InWindow, pane: u64, body: El) -> El {
    let at = s
        .window()
        .panes
        .flow_details
        .scroll
        .borrow_mut()
        .entry(pane)
        .or_insert_with(|| rune::Live::new([0., 0.]))
        .clone();
    viewport(pane, detail_key(pane))
        .on_scroll_offset(move |position| {
            at.set([position.offset[1], position.max[1]]);
        })
        .child(body)
}

fn detail_key(pane: u64) -> String {
    format!("flow-details-{pane}")
}

/// One module the flow may call: its name and how many operations, which
/// the person opens to read the operations' own names.
fn calls(s: &App, pane: u64, computer: Option<&str>, flow: &str, module: rules::ModuleCalls) -> El {
    let p = &s.palette;
    let glyph = if module.open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let (id, toggled) = (flow.to_owned(), module.module.clone());
    let computer = computer.map(str::to_owned);
    let line_key = format!("flow-{pane}-calls-{}", module.module);
    col()
        .min_w(0.)
        .child(
            row().child(
                kit::disclosure(s, &module.summary, glyph, module.open, move |s, _| {
                    s.data.change_flows(computer.as_deref(), |held| {
                        rules::toggle_calls(held, &id, &toggled);
                    });
                })
                .key(line_key),
            ),
        )
        .children(module.open.then(|| {
            line(module.operations, 12., REGULAR, p.ink_2)
                .min_w(0.)
                .wrap_anywhere()
        }))
}

pub(in crate::panes) fn fact_row(s: &App, fact: Fact) -> El {
    let p = &s.palette;
    let agent = fact.agent.as_deref().and_then(|id| s.model.agent(id));
    row()
        .role("label")
        .label(fact.spoken)
        .items_start()
        .min_w(0.)
        .gap(S10)
        .child(line(fact.label, 11.5, REGULAR, p.ink_3).w(96.))
        .children(agent.map(|agent| {
            // Nearer to its name than the label's column is.
            crate::ui::avatar(s, agent, 16.).mr(S6 - S10).a11y_hidden()
        }))
        .child(
            line(fact.value, 12.5, REGULAR, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

fn run_row(run: RunRow<'_>, p: &Palette) -> El {
    col()
        .gap(1.)
        .min_w(0.)
        .child(
            row()
                .center_y()
                .gap(S6)
                .min_w(0.)
                .child(dot(run.tone, p.ink_3, 7., p))
                .child(line(run.text, 12., REGULAR, p.ink_2).min_w(0.).wrap()),
        )
        .children(run.error.map(|line_text| {
            line(line_text, 11.5, REGULAR, p.ink_3)
                .pl(13.)
                .min_w(0.)
                .truncate()
        }))
}

/// The flow a drawn Uninstall button acts on, as it was when the button was
/// drawn: the whole copy, what its title is made from, and the names the
/// details give the agents they mention ([`rules::named_agents`]), such
/// as the owner in Reaches. A press on a button drawn for a copy that has
/// changed since, such as a new version or title under the same id or a
/// renamed owner, does nothing; the button drawn after the change acts.
///
/// A flow of a paired computer is that computer's over one link: the same id
/// on another computer, and the same computer over another link, is another
/// button.
#[derive(Clone, PartialEq)]
struct Reviewed {
    place: WritePlace,
    /// What the details called that computer.
    computer_name: String,
    flow: Flow,
    /// Which copy of the flow this is ([`Flows::copy_number`]). One stored
    /// after an attempt to install took its place can read just the same,
    /// and a button held down through both would otherwise act on it.
    copy: u64,
    title: TitleSource,
    names: Vec<(String, Option<String>)>,
}

impl Reviewed {
    fn of(data: &Data, model: &Model, source: &Source<'_>, flow: &Flow) -> Self {
        let held = source.held;
        Self {
            place: data.listing_place(source.computer),
            computer_name: source.name.to_owned(),
            flow: flow.clone(),
            copy: held.copy_number(&flow.id),
            title: rules::title_source(held, flow),
            names: shown_names(held, model, flow),
        }
    }

    fn computer(&self) -> Option<&str> {
        self.place.computer()
    }

    /// Whether the computer is reached and called as it was when the button
    /// was drawn.
    fn reached(&self, data: &Data) -> bool {
        let Some(computer) = self.computer() else {
            return true;
        };
        self.place.number().is_some()
            && data.listing_place(Some(computer)) == self.place
            && data.flow_computer_name(computer) == self.computer_name
    }

    /// Whether `flow` is this copy, titled from the same source.
    fn same_copy(&self, source: &Source<'_>, flow: &Flow) -> bool {
        let held = source.held;
        source.computer == self.computer()
            && *flow == self.flow
            && held.copy_number(&flow.id) == self.copy
            && rules::title_source(held, flow) == self.title
    }

    /// Whether `flow` is this copy, and the details name the same agents
    /// as they did, by the same names. Its computer must be reached the same
    /// way, and have said over that link how the flow stands.
    fn is(&self, s: &App, source: &Source<'_>, flow: &Flow) -> bool {
        source.current()
            && self.reached(&s.data)
            && self.same_copy(source, flow)
            && shown_names(source.held, &s.model, flow) == self.names
    }

    /// The ink of a button's label: faint while a paired computer can't take
    /// the press, which can last, unlike this computer's own short waits.
    fn label_ink(&self, enabled: bool, p: &Palette) -> Color {
        if enabled || self.computer().is_none() {
            p.ink
        } else {
            p.ink_3
        }
    }

    /// The paired computer and the link the button was drawn for; none for a
    /// flow of this computer.
    fn pressed(&self) -> Option<Pressed> {
        Some(Pressed {
            computer: self.place.fingerprint()?.to_owned(),
            number: self.place.number()?,
            name: self.computer_name.clone(),
        })
    }

    /// How the gate counts clicks on one of this flow's buttons, apart from
    /// a flow of the same id on another computer.
    fn control(&self, button: &str) -> String {
        format!(
            "{button}{}",
            rules::flow_key(self.computer(), &self.flow.id)
        )
    }
}

/// Says beside the flow why a press on a button drawn as `drawn` sends
/// nothing: its computer isn't reached any more as it was then. False when
/// that isn't so, or the details show another flow by now.
fn says_unreached(s: &mut App, drawn: &Reviewed, which: impl Which) -> bool {
    let Some(computer) = drawn.computer() else {
        return false;
    };
    let shown = flows::picked(s, which);
    let Some((source, _)) = shown
        .filter(|(source, flow)| source.computer == Some(computer) && flow.id == drawn.flow.id)
    else {
        return false;
    };
    let now = s.data.listing_place(Some(computer));
    let words = if now.number().is_none() || (now == drawn.place && !source.current()) {
        rules::not_reached(&drawn.computer_name)
    } else if !drawn.reached(&s.data) {
        rules::link_changed(&drawn.computer_name)
    } else {
        return false;
    };
    let failed = Some((drawn.flow.id.clone(), words));
    let computer = computer.to_owned();
    s.data
        .change_flows(Some(&computer), |held| held.failed = failed);
    true
}

/// Says why a press in pane `pane` does nothing when the flow's computer is
/// reached over another link than the one the button on the screen was drawn
/// for.
fn says_replaced(s: &mut App, pane: u64, tx: &Tx) -> bool {
    let own = &s.windows.get(tx.window_key()).panes.flow_details;
    let seen = own
        .controls
        .borrow()
        .get(&pane)
        .and_then(|c| c.seen.clone());
    seen.is_some_and(|seen| says_unreached(s, &seen, tx.window_key()))
}

/// The agents the details of `flow` name, with the names the model gives
/// them, which the details show.
fn shown_names(held: &Flows, model: &Model, flow: &Flow) -> Vec<(String, Option<String>)> {
    rules::named_agents(held, flow)
        .into_iter()
        .map(|id| {
            let name = model.agent(&id).map(|agent| agent.name.clone());
            (id, name)
        })
        .collect()
}

/// The same agents with the names the fleet's own list gives them. A
/// change from the connection lands there before the model is built again
/// from it.
fn fleet_names(data: &Data, held: &Flows, flow: &Flow) -> Vec<(String, Option<String>)> {
    rules::named_agents(held, flow)
        .into_iter()
        .map(|id| {
            let name = data.fleet.name(&id).map(str::to_owned);
            (id, name)
        })
        .collect()
}

fn uninstall(
    pane: u64,
    reviewed: Rc<Painted<Reviewed>>,
    control: Uninstall,
    enabled: bool,
    p: &Palette,
) -> El {
    let (ink, border, fill) = if control.armed {
        (p.sheet, p.ink, Some(p.ink))
    } else {
        let ink = reviewed.action.label_ink(enabled, p);
        (ink, p.ink.alpha(0.25), None)
    };
    let revision = reviewed.revision;
    let button = row()
        .key(format!("flow-{pane}-uninstall"))
        .drawn_rect_into(&reviewed.rect)
        .role("button")
        .label(control.label)
        .focusable(false)
        .disabled(!enabled)
        .cursor(crate::ui::hand_if(enabled))
        .h(CONTROL_REGULAR)
        .px(S12)
        .radius(8.)
        .center_y()
        .border(1., border)
        .border_layout()
        .child(line(control.label, 12.5, SEMIBOLD, ink))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if reviewed.painted() {
                press(s, pane, &reviewed.action, tx);
            } else {
                says_replaced(s, pane, tx);
            }
        });
    let button = if let Some(fill) = fill {
        button.fill(fill)
    } else {
        button
    };
    col()
        .gap(S4)
        .child(row().key(format!("uninstall-{revision}")).child(button))
        .child(line(control.hint, 11.5, REGULAR, p.ink_3).min_w(0.).wrap())
}

/// The flow of this computer the window `which` shows the details of. Keys
/// and a persona's switch are offered for no other.
fn picked_here(s: &App, which: impl Which) -> Option<&Flow> {
    flows::picked(s, which)
        .filter(|(source, _)| source.computer.is_none())
        .map(|(_, flow)| flow)
}

/// The flow of this computer that pane `pane` of `window` shows the details
/// of, while it does.
pub(in crate::panes) fn flow_in(s: &App, window: WindowId, pane: u64) -> Option<&Flow> {
    s.shown_panes(window)
        .contains(&(pane, Component::FlowDetails))
        .then(|| picked_here(s, window))
        .flatten()
}

/// The keys the details in `window` ask for at `now`, the app's clock, in
/// the order drawn.
pub(in crate::panes) fn keys_shown(s: &App, window: WindowId, now: i64) -> Vec<KeyNeeded> {
    let shown = s
        .shown_panes(window)
        .iter()
        .any(|(_, kind)| *kind == Component::FlowDetails);
    let held = &s.data.flows;
    shown
        .then(|| picked_here(s, window))
        .flatten()
        .map(|flow| held.keys_needed(&held.scope, &flow.id, now))
        .unwrap_or_default()
}

fn persona(pane: u64, drawn: Rc<Painted<Switch>>, control: PersonaSwitch, p: &Palette) -> El {
    let revision = drawn.revision;
    let button = row()
        .key(format!("flow-{pane}-persona-switch"))
        .drawn_rect_into(&drawn.rect)
        .role("button")
        .label(&control.label)
        .focusable(!control.busy)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .px(S10)
        .py(5.)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .child(
            line(
                control.label,
                12.5,
                SEMIBOLD,
                if control.busy { p.ink_3 } else { p.ink },
            )
            .wrap_anywhere(),
        );
    let button = if control.busy {
        button
    } else {
        button.on_press(move |s: &mut App, tx: &mut Tx| {
            if drawn.painted() {
                press_persona(s, pane, &drawn.action, tx);
            }
        })
    };
    col().w_full().min_w(0.).gap(S6)
        .child(line(concat!("A persona’s automation can’t be uninstalled: ", alfonso_core::module_name!(PREFRONTAL), " puts it back. Turning it off keeps it off for this Fonso until you turn it on."), 11.5, REGULAR, p.ink_3).wrap())
        .child(row().key(format!("switch-{revision}")).child(button))
        .children(control.refused.then(|| line("This automation can’t be turned off here.", 12., REGULAR, p.danger).wrap()))
}

/// A persona flow's Turn off or Turn on as it was drawn: the flow its
/// details showed ([`Reviewed`]), the words on the switch, which name the
/// agent it is for, the exact change it sends, and whether an earlier change
/// was refused. A press on a switch drawn before any of these changed, such
/// as a new version or title under the same id, or the agent renamed, does
/// nothing; the switch drawn after the change acts.
#[derive(Clone, PartialEq)]
struct Switch {
    reviewed: Reviewed,
    label: String,
    request: Override,
    refused: bool,
}

impl Switch {
    fn of(reviewed: Reviewed, control: &PersonaSwitch) -> Self {
        Self {
            reviewed,
            label: control.label.clone(),
            request: control.request.clone(),
            refused: control.refused,
        }
    }

    /// Whether `control` is this switch, and not waiting for an earlier
    /// change to go through.
    fn shows(&self, control: &PersonaSwitch) -> bool {
        !control.busy
            && control.label == self.label
            && control.request == self.request
            && control.refused == self.refused
    }

    /// The flow must still name the same agents and offer the same switch.
    fn is(&self, s: &App, source: &Source<'_>, flow: &Flow) -> bool {
        source.computer.is_none()
            && self.reviewed.is(s, source, flow)
            && rules::persona_switch(source.held, flow, &s.model)
                .is_some_and(|control| self.shows(&control))
    }
}

/// The fleet's own names ([`fleet_names`]) for the agents the details of
/// `flow` name, and for `agent`, the one the switch names, if the details
/// don't.
fn switch_names(data: &Data, flow: &Flow, agent: &str) -> Vec<(String, Option<String>)> {
    let mut names = fleet_names(data, &data.flows, flow);
    if !names.iter().any(|(id, _)| id == agent) {
        names.push((agent.to_owned(), data.fleet.name(agent).map(str::to_owned)));
    }
    names
}

/// A press on the persona switch `drawn` in pane `pane`. The person's own
/// pointer or keyboard sends the change at once; any other press first asks
/// the computer check, and the change goes once that is confirmed, if the
/// pane still shows the switch as it was pressed
/// ([`crate::source::screen_reader::perform`]).
fn press_persona(s: &mut App, pane: u64, drawn: &Switch, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !flows::picked(s, window).is_some_and(|(source, flow)| drawn.is(s, &source, flow)) {
        return;
    }
    // The run of clicks is counted for this flow's switch alone, so clicks
    // on two flows' switches never make one double click.
    let press = if tx.key_repeat() {
        Press::Refused
    } else {
        s.press_kind(
            &format!("persona-flow-switch-{}", drawn.reviewed.flow.id),
            tx,
        )
    };
    let selection = flows::selection(s, window);
    let summary = format!(
        "Turn {} {}",
        rules::checked_flow(&s.data.flows, &drawn.reviewed.flow, selection.clock),
        if drawn.request.clear { "on" } else { "off" },
    );
    // What the details showed, for the arrivals: the same pick from the
    // same filter, the pane's place and the clock its names were read on,
    // and the fleet's names for the agents the details and the switch name.
    let (query, alone, clock) = (selection.query.to_owned(), selection.alone, selection.clock);
    let names = switch_names(&s.data, &drawn.reviewed.flow, &drawn.request.agent);
    let mut seen = (Shown::version(&s.data.flows), Shown::version(&s.data.fleet));
    let arrived = drawn.clone();
    let arrival = move |data: &Data, model: &Model| {
        let held = &data.flows;
        let versions = (Shown::version(held), Shown::version(&data.fleet));
        if versions == seen {
            return true;
        }
        seen = versions;
        let selection = Selection {
            query: &query,
            alone,
            clock,
        };
        flows::picked_in(data, model, selection).is_some_and(|(source, flow)| {
            arrived.reviewed.same_copy(&source, flow)
                && switch_names(data, flow, &arrived.request.agent) == names
                && rules::persona_switch(held, flow, model)
                    .is_some_and(|control| arrived.shows(&control))
        })
    };
    let current = {
        let reviewed = drawn.clone();
        move |s: &App, owner: WindowId| {
            let state = s.windows.get(owner);
            (state.dialog.is_none()
                && state.menu.is_none()
                && s.shown_panes(owner)
                    .contains(&(pane, Component::FlowDetails))
                && flows::picked(s, owner)
                    .is_some_and(|(source, flow)| reviewed.is(s, &source, flow)))
            .then(|| reviewed.request.operation())
        }
    };
    let request = drawn.request.clone();
    crate::source::screen_reader::perform(
        s,
        tx,
        "flow-persona-switch",
        summary,
        press,
        Target::new(current, arrival),
        move |s, _| crate::source::flow_reads::override_persona(s, request),
    );
}

pub(crate) fn hints(s: &App, which: impl Which) -> alfonso_core::pane_keys::Hints {
    use alfonso_core::pane_keys::*;
    let Some((source, flow)) = flows::picked(s, which) else {
        return FLOW_DETAILS;
    };
    let held = source.held;
    if let Some(control) = rules::persona_switch(held, flow, &s.model)
        .filter(|control| !control.busy && source.computer.is_none())
    {
        if control.request.clear {
            FLOW_TURN_ON
        } else {
            FLOW_TURN_OFF
        }
    } else if rules::uninstallable(flow) && source.current() && held.toggling(&flow.id).is_none() {
        FLOW_UNINSTALL
    } else {
        FLOW_DETAILS
    }
}

pub(crate) fn add_toggle_hints(
    s: &App,
    which: impl Which,
    keys: &mut Vec<(&'static str, &'static str)>,
) {
    let Some((source, flow)) = flows::picked(s, which).filter(|(source, _)| source.current())
    else {
        return;
    };
    if let Some(control) = rules::toggle_control(source.held, flow).filter(|c| c.enabled) {
        keys.insert(
            1.min(keys.len()),
            ("p", rules::toggle_label(control.action)),
        );
        if rules::uninstallable(flow) && !keys.iter().any(|(key, _)| *key == "x") {
            keys.push(("x", "Uninstall"));
        }
    }
}

/// Ends a readied Uninstall: with one redraw when its time is up, or at once
/// when the pane that readied it no longer shows that flow. While no
/// Uninstall is readied, nothing is scheduled. Only the poll of the window
/// it was readied in times it, on that window's clock; it ends with that
/// window too.
pub(crate) fn expire(s: &mut App, tx: &mut Tx) -> bool {
    let Some(confirmation) = &s.panes.flow_details.confirmation else {
        return false;
    };
    let window = confirmation.window;
    if s.windows.has(window) && s.windows.id(tx.window_key()) != Some(window) {
        return false;
    }
    let still_shown = s.windows.has(window)
        && s.view_of(window).id == confirmation.view
        && s.shown_panes(window)
            .contains(&(confirmation.pane, Component::FlowDetails))
        && flows::picked(s, window).is_some_and(|(source, flow)| {
            source.computer == confirmation.computer.as_deref()
                && source.current()
                && rules::armed(source.held, flow, crate::gate::now(s))
                && rules::uninstallable(flow)
        });
    if still_shown && tx.clock() < confirmation.until {
        tx.wake_at(confirmation.until);
        return false;
    }
    let readied = s.panes.flow_details.confirmation.take();
    let computer = readied.and_then(|readied| readied.computer);
    let mut ended = false;
    let armed = match computer.as_deref() {
        None => s.data.flows.armed.is_some(),
        Some(computer) => ShownBy::peek(&s.data.flows_there)
            .get(computer)
            .is_some_and(|there| there.flows.armed.is_some()),
    };
    if armed {
        s.data.change_flows(computer.as_deref(), |held| {
            ended = held.armed.take().is_some();
        });
    }
    ended
}

/// Names a window's one wake for the end of a key's time.
const KEY_WAKE: WakeKey = WakeKey::new(0x464c_4f57_4b45_5900);

/// For the poll of the window whose frame this is, once it took in what
/// arrived: sets one wake for the first moment a key the window's details
/// ask for can no longer be added. At that moment the details are built
/// again without that key, whatever else happens, and the wake moves on to
/// the next one. Nothing is set while the window's details ask for no key.
pub(crate) fn wake_for_keys(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let now = s.app_clock_ms();
    let next = key_deadline(s, window, now);
    let mut ended = false;
    Shown::apply(&mut s.windows.get_mut(window).panes.flow_details, |views| {
        let before = std::mem::replace(&mut views.key_deadline, next);
        match next {
            // Rune's clock counts seconds.
            Some(at) => tx.wake_at_key(KEY_WAKE, tx.clock() + (at - now) as f64 / 1000.),
            None if before.is_some() => tx.cancel_wake(KEY_WAKE),
            None => {}
        }
        ended = before.is_some_and(|at| at <= now);
        ended
    });
    ended
}

/// The first moment after `now` at which a key can no longer be added that
/// the window `window` asks for in its details.
fn key_deadline(s: &App, window: WindowId, now: i64) -> Option<i64> {
    let keys = keys_shown(s, window, now);
    keys.iter().map(|asked| asked.key.expires_at_ms).min()
}

fn press(s: &mut App, pane: u64, drawn: &Reviewed, tx: &mut Tx) {
    expire(s, tx);
    let Some((source, flow)) = flows::picked(s, tx.window_key())
        .filter(|(source, flow)| drawn.is(s, source, flow) && rules::uninstallable(flow))
    else {
        says_unreached(s, drawn, tx.window_key());
        return;
    };
    let held = source.held;
    if held.uninstalling.is_some() || held.toggling(&flow.id).is_some() {
        return;
    }
    let id = flow.id.clone();
    let computer = source.computer.map(str::to_owned);
    let now = crate::gate::now(s);
    let window = s.windows.id_of(tx.window_key());
    let selection = flows::selection(s, window);
    let named = rules::checked_flow(held, &drawn.flow, selection.clock);
    let summary = match &computer {
        None => format!("Uninstall {named}"),
        Some(_) => format!("Uninstall {named} {}", source.on()),
    };
    // What the details showed, for the arrivals: the same pick from the
    // same filter, the pane's place and the clock its names were read on,
    // and the fleet's names for the agents the details name.
    let (query, alone, clock) = (selection.query.to_owned(), selection.alone, selection.clock);
    let names = fleet_names(&s.data, held, &drawn.flow);
    // Readied in another pane or window, the press here readies it afresh
    // here rather than confirming what was shown there.
    let armed = rules::armed(held, flow, now) && !readied_elsewhere(s, window, pane);
    // The run of clicks is counted for this flow's button alone, so clicks
    // on two flows' buttons never make one double click.
    let press = if tx.key_repeat() {
        Press::Refused
    } else {
        s.press_kind(&drawn.control("uninstall"), tx)
    };
    if !armed {
        if s.windows
            .get(tx.window_key())
            .gate
            .check_press(press, now)
            .is_ok()
        {
            s.data.disarm_flows();
            s.data.change_flows(computer.as_deref(), |held| {
                held.armed = Some((id, now));
                held.failed = None;
            });
            let until = tx.clock() + rules::ARMED_FOR.as_secs_f64();
            s.panes.flow_details.confirmation = Some(Confirmation {
                window,
                view: s.view_of(tx.window_key()).id.clone(),
                pane,
                computer,
                until,
            });
            tx.wake_at(until);
        }
        return;
    }
    if s.windows.get(window).gate.check_press(press, now).is_err() {
        return;
    }
    let reviewed = drawn.clone();
    let scope = s.data.flows.scope.clone();
    s.data
        .change_flows(computer.as_deref(), |held| held.armed = None);
    s.panes.flow_details.confirmation = None;
    let versions = |data: &Data| {
        (
            Shown::version(&data.flows),
            ShownBy::version(&data.flows_there),
            Shown::version(&data.fleet),
        )
    };
    let mut seen = versions(&s.data);
    let arrived = reviewed.clone();
    let arrival = move |data: &Data, model: &Model| {
        if !arrived.reached(data) {
            return false;
        }
        let versions = versions(data);
        if versions == seen {
            return true;
        }
        seen = versions;
        let selection = Selection {
            query: &query,
            alone,
            clock,
        };
        flows::picked_in(data, model, selection).is_some_and(|(source, flow)| {
            let held = source.held;
            held.uninstalling.is_none()
                && held.toggling(&arrived.flow.id).is_none()
                && source.current()
                && arrived.same_copy(&source, flow)
                && fleet_names(data, held, flow) == names
        })
    };
    let current = {
        let reviewed = reviewed.clone();
        move |s: &App, owner: WindowId| {
            let state = s.windows.get(owner);
            (state.dialog.is_none()
                && state.menu.is_none()
                && s.shown_panes(owner)
                    .contains(&(pane, Component::FlowDetails))
                && flows::picked(s, owner).is_some_and(|(source, flow)| {
                    source.held.uninstalling.is_none()
                        && source.held.toggling(&reviewed.flow.id).is_none()
                        && reviewed.is(s, &source, flow)
                }))
            .then(|| {
                let operation = rules::uninstall_operation(&reviewed.flow.id);
                reviewed.place.operation(None, operation)
            })
        }
    };
    crate::source::screen_reader::perform(
        s,
        tx,
        "flow-uninstall",
        summary,
        press,
        Target::new(current, arrival),
        move |s, _| {
            let (pressed, target) = (reviewed.pressed(), reviewed.flow.id);
            // A press that readied this Uninstall again while the computer
            // check waited is spent by the write it confirmed.
            let held = match computer.as_deref() {
                None => Some(&*s.data.flows),
                Some(computer) => s.data.flows_there(computer).map(|there| &there.flows),
            };
            if held
                .and_then(|held| held.armed.as_ref())
                .is_some_and(|(id, _)| *id == target)
            {
                s.data
                    .change_flows(computer.as_deref(), |held| held.armed = None);
                s.panes.flow_details.confirmation = None;
            }
            match pressed {
                None => crate::source::place_writes::uninstall(s, target),
                Some(at) => {
                    crate::source::place_writes::uninstall_there(s, &at, target, scope);
                }
            }
        },
    );
}

/// Tab in details pane `pane`, backwards when `back`: moves through the
/// controls of the keys its flow needs. False when none is left that way,
/// so Tab goes on to the next pane.
pub(crate) fn tab_key(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    sign_ins::flow_key_tab(s, pane, back, tx)
}

pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    if ev.key == Key::Escape {
        return sign_ins::flow_key_escape(s, pane, tx);
    }
    let name = match &ev.key {
        Key::Text(text) => text,
        Key::Delete => "delete",
        Key::Backspace => "backspace",
        _ => "",
    };
    let own = &s.windows.get(tx.window_key()).panes.flow_details;
    if name == "p" {
        return toggle::key(s, pane, tx);
    }
    if rules::uninstall_key(name) {
        let shown = own
            .controls
            .borrow()
            .get(&pane)
            .and_then(|c| c.uninstall.upgrade());
        if let Some(shown) = shown.filter(|b| b.painted()) {
            press(s, pane, &shown.action, tx);
            return true;
        }
        return says_replaced(s, pane, tx);
    }
    if name == "t" {
        let shown = own
            .controls
            .borrow()
            .get(&pane)
            .and_then(|c| c.switch.upgrade());
        if let Some(shown) = shown.filter(|b| b.painted()) {
            press_persona(s, pane, &shown.action, tx);
            return true;
        }
        return false;
    }
    let Some(by) = step_key(&ev.key) else {
        return false;
    };
    if let Some(at) = own.scroll.borrow().get(&pane) {
        let [offset, max] = at.get();
        tx.scroll_to_y(detail_key(pane), rules::scroll_details(by, offset, max));
    }
    true
}
