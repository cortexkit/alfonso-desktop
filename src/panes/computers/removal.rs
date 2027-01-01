//! Opens and controls the account-removal dialog. Its state can outlive any
//! one window; only a press in the window drawing it can change the account.

use alfonso_core::gate::Operation;
use alfonso_core::panes::computers::desktop::Way;
use alfonso_core::panes::computers::removal::flow::{
    Cancel, Confirm, Flow, Saved, Step,
    words::{self, Action},
};
use alfonso_core::panes::computers::removal::{self as rules, Device, Kind};
use alfonso_core::wire::device_removal::{self, Phase};
use rune::text::Span;
use rune::{El, Tx, col, row, text};

use super::{Control, control, unpair, visible_open};
use crate::dialog::one_holder::{By, Handed, Held};
use crate::dialog::{self, Dialog};
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::computer_removal as source;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Size;
use crate::ui::scale::{QUESTION, S4, S6};
use crate::ui::{key_cap, pressable};

mod checklist;
mod drawing;
pub(crate) use checklist::keys_lines;
pub(crate) use drawing::draw;
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { computers: mod tests; }

const CANCEL: &str = "account-removal-cancel";
const CLOSE: &str = "account-removal-close";
const START: &str = "account-removal-start";
const CONFIRM: &str = "account-removal-confirm";
const WAY: &str = "account-removal-way";

pub struct Opened {
    device: Device,
    way: Way,
    asks: bool,
    return_to: Option<String>,
    restart_when_cancelled: bool,
    save_failed: bool,
    pressed: Option<(String, Move)>,
    sample_messages: Vec<words::Notice>,
    checklist: Option<String>,
    unpair_phone: bool,
    leaves_backup: bool,
}

impl Opened {
    fn new(device: Device, way: Way, asks: bool, return_to: Option<String>) -> Self {
        Self {
            device,
            way,
            asks,
            return_to,
            restart_when_cancelled: false,
            save_failed: false,
            pressed: None,
            sample_messages: Vec::new(),
            checklist: None,
            unpair_phone: false,
            leaves_backup: false,
        }
    }

    pub(crate) fn device(&self) -> &str {
        &self.device.fingerprint
    }

    pub(crate) fn return_focus(&self, s: &App, window: WindowId) -> Option<String> {
        let key = self.return_to.as_ref()?;
        if key.starts_with("computers-") && eligible(s, self.device()).is_none() {
            return s
                .shown_panes(window)
                .into_iter()
                .find(|(_, component)| *component == crate::views::Component::Computers)
                .map(|(pane, _)| super::pane_key(pane));
        }
        Some(key.clone())
    }
}

pub(super) fn offered(s: &App) -> bool {
    s.data.device_removal.offered_on.is_some()
}

fn eligible(s: &App, id: &str) -> Option<Device> {
    if s.panes.computers.account.pairings_ended.contains(id) || !device_removal::canonical_id(id) {
        return None;
    }
    rules::device(&s.data.computers, id)
}

fn followed<'a>(s: &'a App, id: &str) -> Option<&'a Flow> {
    s.data.device_removal.flows.get(id)
}

fn show_followed(flow: &Flow) -> bool {
    !matches!(
        flow.step,
        Step::StartRefused { .. }
            | Step::State {
                phase: Phase::Cancelled,
                ..
            }
    )
}

fn has_row_control(s: &App, id: &str) -> bool {
    followed(s, id).is_some_and(show_followed) || offered(s) && eligible(s, id).is_some()
}

pub(super) fn on_way(s: &App, id: &str) -> bool {
    followed(s, id).is_some_and(Flow::unfinished)
}

pub(super) fn status(s: &App, id: &str) -> Option<&'static str> {
    followed(s, id).and_then(words::row_words)
}

pub(super) fn phone_summary(s: &App, id: &str) -> Option<String> {
    let device = super::rules::details(s.data.computers.inventory.as_ref(), id)?;
    Some(format!(
        "{} · {}",
        super::rules::platform(device.platform.as_deref().unwrap_or("phone")),
        status(s, id)?
    ))
}

pub(super) fn row_button(s: &InWindow, pane: u64, id: &str) -> El {
    let device = id.to_owned();
    let key = format!("computers-{pane}-remove-{id}");
    let focus = key.clone();
    let following = followed(s, id).is_some_and(show_followed);
    control(
        if following {
            rules::SHOW
        } else {
            rules::REMOVE
        },
        &Control::Plain,
        Size::Compact,
        &s.palette,
    )
    .key(key)
    .on_press(move |s: &mut App, tx: &mut Tx| open(s, &device, Some(focus.clone()), tx))
}

pub(super) fn row_button_alone(s: &InWindow, pane: u64, id: &str) -> Option<El> {
    has_row_control(s, id).then(|| {
        col()
            .min_w(0.)
            .shrink()
            .gap(S4)
            .children(
                (!followed(s, id).is_some_and(show_followed))
                    .then(|| drawing::paragraph(words::ROW_NOTE, s.palette.ink_3)),
            )
            .child(with_cap(
                row_button(s, pane, id),
                Some(rules::KEY),
                &s.palette,
            ))
    })
}

pub(super) fn with_cap(button: El, cap: Option<&'static str>, p: &Palette) -> El {
    match cap {
        None => button,
        Some(cap) => row()
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(S6)
            .child(button)
            .child(key_cap(cap, p)),
    }
}

pub(super) fn from_unpair(s: &InWindow, pane: u64, id: &str) -> Option<El> {
    if !offers_instead(s, id) {
        return None;
    }
    let p = &s.palette;
    let (words, way) = rules::FROM_UNPAIR;
    let device = id.to_owned();
    let link = pressable(
        text(way)
            .font(QUESTION)
            .color(p.link_ink)
            .spans(vec![Span::new(0, way.len()).underline(p.link_ink)])
            .key(from_unpair_key(pane))
            .role("button")
            .label(rules::FROM_UNPAIR_SPOKEN)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(rune::Cursor::Pointer)
            .min_w(0.)
            .shrink()
            .wrap(),
        move |s, tx| {
            unpair::put_away(s, pane, tx);
            open(
                s,
                &device,
                Some(format!("computers-{pane}-remove-{device}")),
                tx,
            );
        },
    );
    Some(
        row()
            .min_w(0.)
            .flex_wrap()
            .gap(S4)
            .child(drawing::paragraph(words, p.ink_2))
            .child(link),
    )
}

pub(super) fn offers_instead(s: &App, id: &str) -> bool {
    offered(s) && eligible(s, id).is_some() && !on_way(s, id)
}

pub(super) fn from_unpair_key(pane: u64) -> String {
    format!("computers-{pane}-unpair-remove-instead")
}

pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    let Some(id) = visible_open(s, tx.window_key(), pane).map(str::to_owned) else {
        return false;
    };
    if key == rules::KEY && has_row_control(s, &id) {
        open(s, &id, Some(format!("computers-{pane}-remove-{id}")), tx);
        return true;
    }
    let of_the_row = match followed(s, &id).map(|flow| flow.saved.kind) {
        Some(device_removal::Kind::Computer) => {
            matches!(key, "a" | "p" | "m" | "n" | "c" | "r" | "o")
        }
        Some(device_removal::Kind::Phone) => matches!(key, " " | "v" | "r"),
        None => false,
    };
    of_the_row && on_way(s, &id)
}

fn fonsos(s: &App, id: &str) -> Vec<String> {
    s.model
        .agents
        .iter()
        .filter(|agent| s.data.links.holder(agent.place.as_ref()).as_deref() == Some(id))
        .map(|agent| agent.name.clone())
        .collect()
}

fn open(s: &mut App, id: &str, return_to: Option<String>, tx: &mut Tx) {
    if tx.key_repeat() || crate::gate::strays(s, tx) || !has_row_control(s, id) {
        return;
    }
    review(s, id, return_to, tx);
}

/// A news card's read has identified a joined computer. Opening this review
/// does not authorize removal; the ordinary confirmation still has to do so.
pub(super) fn from_addition(s: &mut App, id: &str, tx: &mut Tx) -> bool {
    if !has_row_control(s, id) {
        return false;
    }
    review(s, id, None, tx);
    true
}

fn review(s: &mut App, id: &str, return_to: Option<String>, tx: &mut Tx) {
    let here = match s.hand_over(&Held::AccountRemoval(id.to_owned()), By::Press(tx)) {
        Handed::Here(here) => here,
        Handed::Moved(here, dialog) => {
            s.place_dialog(here, dialog);
            tx.instant();
            return;
        }
        Handed::There(_) => return,
    };
    let followed = followed(s, id).filter(|flow| show_followed(flow));
    let asks = followed.is_none();
    let device = match followed {
        Some(flow) => Device {
            fingerprint: id.into(),
            name: flow.saved.name.clone(),
            fonsos: Vec::new(),
            kind: match flow.saved.kind {
                device_removal::Kind::Computer => Kind::Computer,
                device_removal::Kind::Phone => Kind::Phone,
            },
        },
        None => {
            let Some(mut device) = eligible(s, id) else {
                return;
            };
            if device.kind == Kind::Computer {
                device.fonsos = fonsos(s, id);
            }
            device
        }
    };
    let leaves_backup = leaves_backup(s, &device);
    let mut opened = Opened::new(device, ways(s)[0], asks, return_to);
    opened.leaves_backup = leaves_backup;
    s.place_dialog(here, Dialog::AccountRemoval(Box::new(opened)));
    if asks {
        source::check_on_open(s, here, id);
        crate::ui::focus_when_shown(tx, CANCEL);
    }
    tx.instant();
}

fn leaves_backup(s: &App, device: &Device) -> bool {
    !s.data.backup.computers_failed
        && rules::leaves_backup(device, s.data.backup.computers.as_deref())
}

fn ways(s: &App) -> Vec<Way> {
    rules::ways(None, s.panes.computers.account.signed_in_by())
}

pub(crate) fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    match Shown::peek(&s.windows.get(window).dialog) {
        Some(Dialog::AccountRemoval(opened)) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(window).dialog {
        Some(Dialog::AccountRemoval(opened)) => Some(opened),
        _ => None,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Move {
    Start {
        epoch: u64,
        way: Way,
    },
    Retry {
        epoch: u64,
        id: String,
        method: device_removal::Method,
    },
    Confirm(Confirm),
    Cancel(Cancel),
    NewQuestion,
    NewBrowser(Cancel),
    Close,
}

fn begin_press(s: &mut App, key: &str, drawn: Move, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(Dialog::AccountRemoval(opened)) =
        Shown::quiet(&mut s.windows.get_mut(window).dialog).as_mut()
    {
        opened.pressed = Some((key.into(), drawn));
    }
}

fn movement(s: &App, opened: &Opened, action: Action) -> Option<Move> {
    let flow = followed(s, opened.device());
    let offer = s.data.device_removal.offered_on;
    match action {
        Action::Close | Action::Done => Some(Move::Close),
        Action::Cancel if opened.asks => Some(Move::Close),
        Action::Cancel | Action::Keep => flow?.cancel_drawn().map(Move::Cancel),
        Action::Confirm => flow?
            .confirm_drawn(offer.is_some(), s.model.now)
            .map(Move::Confirm),
        Action::RetryStart => Some(Move::Retry {
            epoch: offer?,
            id: flow?.saved.id.clone(),
            method: flow?.start_method()?,
        }),
        Action::StartAgain => Some(Move::NewQuestion),
        Action::RetryBrowser => flow?.cancel_drawn().map(Move::NewBrowser),
    }
}

fn press(s: &mut App, control: &'static str, action: Option<Action>, drawn: &Move, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(shown) = opened(s, window) else {
        return;
    };
    let current = if let Some(action) = action {
        movement(s, shown, action)
    } else {
        s.data
            .device_removal
            .offered_on
            .filter(|_| shown.asks)
            .map(|epoch| Move::Start {
                epoch,
                way: shown.way,
            })
    };
    if current.as_ref() != Some(drawn) {
        return;
    }
    // The pointer can go down before a newer review is drawn. A release must
    // not use a freshly installed handler for that new review.
    if tx.press_point().is_some()
        && !tx.assistive_press()
        && shown
            .pressed
            .as_ref()
            .is_none_or(|(key, began)| key != control || began != drawn)
        && matches!(
            drawn,
            Move::Confirm(_)
                | Move::Start { .. }
                | Move::Retry { .. }
                | Move::Cancel(_)
                | Move::NewBrowser(_)
        )
    {
        return;
    }
    let target = shown.device().to_owned();
    let device = shown.device.clone();
    match drawn {
        Move::Close => {
            dialog::close_pressed(s, tx);
        }
        Move::NewQuestion => {
            if !offered(s) || eligible(s, &target).is_none() {
                return;
            }
            source::forget(s, &target);
            source::check_on_open(s, window, &target);
            let leaves_backup = leaves_backup(s, &device);
            if let Some(shown) = opened_mut(s, window) {
                shown.asks = true;
                shown.leaves_backup = leaves_backup;
            }
            crate::ui::focus_when_shown(tx, CANCEL);
        }
        Move::Start { epoch, way } => {
            let kind = wire_kind(device.kind);
            if !eligible(s, &target).is_some_and(|still| still.kind == device.kind)
                || !source::can_start(s, window, *epoch)
            {
                return;
            }
            if !s.allows(
                control,
                &start_operation(&target, kind, *epoch, method(*way), None),
                tx,
            ) {
                return;
            }
            let initial = Saved {
                id: alfonso_fed::batch::request_id(),
                target_fingerprint: target.clone(),
                kind,
                name: device.name,
                check_id: source::check_id(s, &target),
                ended: false,
            };
            let sent = source::send_start(s, window, initial, method(*way), *epoch);
            if sent {
                source::associate(s, &target);
            }
            if let Some(shown) = opened_mut(s, window) {
                shown.asks = !sent;
                shown.save_failed = !sent;
            }
            if sent {
                crate::ui::focus_when_shown(tx, CANCEL);
            }
        }
        Move::Retry { epoch, id, method } => {
            if !source::can_start(s, window, *epoch) {
                return;
            }
            if s.allows(
                control,
                &start_operation(&target, wire_kind(device.kind), *epoch, *method, Some(id)),
                tx,
            ) {
                source::retry(s, &target, window, *epoch);
            }
        }
        Move::Confirm(yes) => {
            if !source::can_start(s, window, yes.epoch) {
                return;
            }
            if followed(s, &target)
                .and_then(|flow| flow.confirm_drawn(true, crate::state::now_ms()))
                .as_ref()
                != Some(yes)
            {
                return;
            }
            if s.allows(
                control,
                &Operation {
                    kind: "callosum.device_removal_other_confirm",
                    target: format!("{}:{}", yes.epoch, yes.id),
                    choice: yes.review.value.clone(),
                },
                tx,
            ) {
                source::send_confirm(s, &target, window, yes);
            }
        }
        Move::Cancel(cancel) | Move::NewBrowser(cancel) => {
            if s.allows(
                control,
                &Operation {
                    kind: "callosum.device_removal_other_cancel",
                    target: format!("{}:{}", cancel.epoch, cancel.id),
                    choice: String::new(),
                },
                tx,
            ) {
                source::send_cancel(s, &target, window, cancel);
                if matches!(drawn, Move::NewBrowser(_))
                    && let Some(shown) = opened_mut(s, window)
                {
                    shown.restart_when_cancelled = true;
                }
            }
        }
    }
    tx.instant();
}

fn lost_messages(s: &App, target: &str) -> Vec<words::Notice> {
    use alfonso_core::wire::outbox::SendState;
    s.data
        .outbox
        .sent
        .iter()
        .filter(|sent| {
            sent.computer.as_deref() == Some(target)
                && matches!(
                    sent.state,
                    SendState::Sending
                        | SendState::TryLater(_)
                        | SendState::Unknown(_)
                        | SendState::DeferredByMove
                )
        })
        .filter_map(|sent| {
            let name = &s
                .model
                .agents
                .iter()
                .find(|agent| agent.id == sent.agent)?
                .name;
            let line = sent.text.lines().next().unwrap_or("");
            let head: String = line.chars().take(105).collect();
            let shortened = sent.text.len() > head.len();
            Some(words::Notice {
                to: name.clone(),
                words: if shortened {
                    format!("{head}…")
                } else {
                    head
                },
            })
        })
        .collect()
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let visible = offered(s)
        && s.windows.ids().into_iter().any(|window| {
            s.shown_panes(window)
                .iter()
                .any(|(_, component)| *component == crate::views::Component::Computers)
        });
    crate::source::backup::account_removal_visible(s, visible);
    let mut changed = source::poll(s, tx);
    let window = s.windows.id_of(tx.window_key());
    if let Some(shown) = opened(s, window) {
        let target = shown.device().to_owned();
        let restart = shown.restart_when_cancelled;
        let asks = shown.asks;
        if let Some(flow) = followed(s, &target) {
            match flow.step {
                Step::StartRefused { .. } if !asks => {
                    if let Some(shown) = opened_mut(s, window) {
                        shown.asks = true;
                    }
                    crate::ui::focus_when_shown(tx, CANCEL);
                    changed = true;
                }
                Step::State {
                    phase: Phase::Cancelled,
                    ..
                } => {
                    source::forget(s, &target);
                    if restart && offered(s) {
                        if let Some(shown) = opened_mut(s, window) {
                            shown.asks = true;
                            shown.restart_when_cancelled = false;
                        }
                        crate::ui::focus_when_shown(tx, CANCEL);
                    } else {
                        dialog::close(s, tx);
                    }
                    changed = true;
                }
                _ if !flow.unfinished() && !asks => {
                    Shown::quiet(&mut s.data.device_removal)
                        .seen_ends
                        .insert(target);
                }
                _ => {}
            }
        }
    }
    let ids = s.windows.ids();
    let closed = |target: &str| {
        !ids.iter()
            .any(|&window| s.window_holds(&Held::AccountRemoval(target.into()), window))
    };
    let remove: Vec<_> = Shown::peek(&s.data.device_removal)
        .flows
        .iter()
        .filter(|(target, flow)| {
            closed(target)
                && (Shown::peek(&s.data.device_removal)
                    .seen_ends
                    .contains(*target)
                    || matches!(
                        flow.step,
                        Step::StartRefused { .. }
                            | Step::State {
                                phase: Phase::Cancelled,
                                ..
                            }
                    ))
        })
        .map(|(target, _)| target.clone())
        .collect();
    for target in remove {
        if !s.windows.get(window).gate.looks_only() {
            source::forget(s, &target);
        }
        changed = true;
    }
    changed
}

pub(super) fn missing_ends(s: &InWindow, pane: u64) -> Option<El> {
    let rows: Vec<_> = s
        .data
        .device_removal
        .flows
        .iter()
        .filter(|(target, flow)| {
            !flow.unfinished()
                && !s.data.device_removal.seen_ends.contains(*target)
                && eligible(s, target).is_none()
        })
        .filter_map(|(target, flow)| Some((target.clone(), words::page(flow, s.zone())?.title)))
        .collect();
    if rows.is_empty() {
        return None;
    }
    let window = s.id();
    let rows = std::rc::Rc::new(rows);
    let keys = rows.clone();
    Some(
        super::sheet(false, &s.palette)
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                crate::ui::scale::CONTROL_REGULAR + crate::ui::scale::S16,
                move |_: &App, at| keys[at].0.clone().into(),
                move |app: &App, at| {
                    show_end(&InWindow::new(app, window), pane, &rows[at].0, &rows[at].1)
                },
            ),
    )
}

fn show_end(s: &InWindow, pane: u64, target: &str, title: &str) -> El {
    let target = target.to_owned();
    let key = format!("computers-{pane}-removal-end-{target}");
    let name = format!("Show… {title}");
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S6)
        .padding(crate::ui::scale::S8)
        .child(drawing::paragraph(title, s.palette.ink_3).grow(1.).shrink())
        .child(
            control("Show…", &Control::Plain, Size::Compact, &s.palette)
                .label(name)
                .key(key)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    open(s, &target, Some(super::pane_key(pane)), tx)
                }),
        )
}

fn wire_kind(kind: Kind) -> device_removal::Kind {
    match kind {
        Kind::Phone => device_removal::Kind::Phone,
        Kind::Computer => device_removal::Kind::Computer,
    }
}

fn refused(
    s: &App,
    target: &str,
    reason: &alfonso_core::panes::computers::removal::flow::StartFailure,
) -> bool {
    followed(s, target).is_some_and(
        |flow| matches!(&flow.step, Step::StartRefused { failure, .. } if failure == reason),
    )
}

fn can_offer_unpair(s: &App, target: &str) -> bool {
    use alfonso_core::panes::computers::removal::flow::StartFailure;
    eligible(s, target).is_some_and(|device| device.kind == Kind::Phone)
        && refused(
            s,
            target,
            &StartFailure::Refused(device_removal::Reason::NotInAccount, false),
        )
}

fn unpair_question(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if crate::gate::strays(s, tx)
        || !opened(s, window).is_some_and(|o| o.asks && can_offer_unpair(s, o.device()))
    {
        return;
    }
    if let Some(o) = opened_mut(s, window) {
        o.unpair_phone = true;
    }
    crate::ui::focus_when_shown(tx, "device-removal-unpair-cancel");
    tx.instant();
}

pub(crate) fn back_from_unpair(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if !opened(s, window).is_some_and(|o| o.unpair_phone) {
        return false;
    }
    if let Some(o) = opened_mut(s, window) {
        o.unpair_phone = false;
    }
    crate::ui::focus_when_shown(tx, "device-removal-unpair");
    tx.instant();
    true
}

fn send_unpair_phone(s: &mut App, target: &str, epoch: Option<u64>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !opened(s, window).is_some_and(|o| o.unpair_phone && o.device() == target)
        || !can_offer_unpair(s, target)
        || s.data.computers.unpair_under_way()
        || epoch.is_none()
        || s.data.sign_ins_transport_epoch != epoch
    {
        return;
    }
    let operation = alfonso_core::panes::computers::unpair::device_operation(target);
    if s.allows("device-removal-unpair-confirm", &operation, tx) {
        crate::source::computer_actions::unpair_together(s, None, vec![target.into()]);
        dialog::close_now(s, tx);
    }
}

fn method(way: Way) -> device_removal::Method {
    use device_removal::Method;
    match way {
        Way::GitHub => Method::GitHub,
        Way::Google => Method::Google,
        Way::Apple => Method::Apple,
        Way::Passkey => Method::Passkey,
        Way::Email => Method::Email,
    }
}

fn start_operation(
    id: &str,
    kind: device_removal::Kind,
    epoch: u64,
    method: device_removal::Method,
    retry: Option<&str>,
) -> Operation {
    let kind = match kind {
        device_removal::Kind::Computer => "computer",
        device_removal::Kind::Phone => "phone",
    };
    let way = match method {
        device_removal::Method::GitHub => "github",
        device_removal::Method::Google => "google",
        device_removal::Method::Apple => "apple",
        device_removal::Method::Passkey => "passkey",
        device_removal::Method::Email => "email",
    };
    Operation {
        kind: "callosum.device_removal_other_start",
        target: id.to_owned(),
        choice: format!("{epoch}:{kind}:{way}:{}", retry.unwrap_or("new")),
    }
}
