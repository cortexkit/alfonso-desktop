//! Draws an approval's own sheet without changing where its actions go.

pub(super) mod access;
mod confirmation;
#[cfg(test)]
pub(crate) mod flow_key_study;
pub(super) mod folder;
pub(super) mod permission;
#[cfg(test)]
pub(crate) mod permission_scenes;
pub(in crate::panes) mod picks;
pub(super) mod recovery_transfer;
pub(super) mod rows;
pub(super) use confirmation::{allows_vault, must_retry};
pub(in crate::panes) mod preview;
pub(super) mod sandbox;
mod secret;
pub(in crate::panes) mod sections;
pub(in crate::panes) mod signs;
mod spend;
pub(in crate::panes) mod spoken;
#[cfg(test)]
tests_in! { ask_dialog: mod spend_card_tests; }

use alfonso_core::panes::approval_key::{CardFace, CardStage};
use alfonso_core::panes::ask_dialog::{
    self as rules,
    approval::{self, grants, sheet},
};
use rune::{Color, Cursor, El, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, row, text};

use alfonso_core::panes::computers::LOCAL_ROW;

use super::sight::{self, Scrolled};
use super::{
    Dialog, Opened, SERIF, SURFACE, parts, replaced, selection_menu, send, settings_card, shown,
};
use crate::dialog::{Chrome, Ground};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::scale::{RADIUS_CONTROL, S4, S6, S8, S10, S12, S16};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, avatar, icon, label};
use alfonso_core::wire::consent::{ACCESS_ADDED, ALLOWED_HERE, Card};

pub(super) const SECRET_FIELD: &str = "approval-secret";
pub(super) const VAULT_RETRY: &str = "vault-retry";
pub(super) const CARD: &str = "approval-card-scroll";
const FOOT: &str = "approval-foot";
/// The ordinary card's scrolling middle.
const SECTIONS: &str = "approval-sections";
const HEAD: &str = "approval-head";
const WIDTH: f32 = 560.;
const HEADER_HEIGHT: f32 = 44.;
pub(in crate::panes) const INSET: f32 = 14.;
const RADIUS: f32 = 10.;
const BODY_LINE: f32 = 19.;
pub(in crate::panes) const BODY: TextStyle = TextStyle::new(13., REGULAR).lh(BODY_LINE);
/// The test id of an element that stands at a card's text edge, which a
/// review's layout test measures to see that its cards' words line up.
pub(in crate::panes) const CONTENT_TEST: &str = "review-content";
pub(in crate::panes) const SMALL: TextStyle = TextStyle::new(12., REGULAR).lh(17.);
pub(super) const DETAILS_TAB: i32 = 1024;
const SWITCH_TAB: i32 = 2048;

/// The headline's type: the big line at the top of an approval.
fn headline_style() -> TextStyle {
    TextStyle::new(22., SEMIBOLD)
        .lh(HEADLINE_LINE)
        .family(SERIF)
}
const HEADLINE_LINE: f32 = 28.;

/// How many lines `text` takes as an approval's headline, laid out as the
/// dialog lays its headline out at the sheet's own width. A width the
/// person chose isn't used, so the headline doesn't change while they
/// resize, and a card's row in the Approvals list shows the same headline.
pub(crate) fn headline_lines(text: &str) -> usize {
    let wide = WIDTH - 2. * INSET - 2. * S4;
    let (_, high) = rune::text::measure_with(
        text,
        &[],
        headline_style(),
        Some(wide),
        rune::text::RichLayoutOptions::new().wrap_anywhere(),
    );
    (high / HEADLINE_LINE).round() as usize
}

/// The name of the paired computer whose list holds approval card `id`, as
/// its cards are shown with it; none for this computer's cards.
pub(in crate::panes) fn computer_name(s: &App, id: &str) -> Option<String> {
    s.data
        .approvals
        .computer_of(id)
        .map(|computer| s.data.approval_computer_name(computer))
}

/// [`computer_name`] of the card `opened` shows, also while the page waits
/// quietly after the card was withdrawn.
fn shown_computer(s: &App, opened: &Opened) -> Option<String> {
    computer_name(s, &opened.id).or_else(|| {
        let computer = opened
            .card_computer()
            .filter(|_| opened.change.waits() || opened.awaiting_receipt(s))?;
        Some(s.data.approval_computer_name(computer))
    })
}

/// Whether Allow stays off card `id`, which the person can then allow only
/// on their phone or on the paired computer that lists it: the card says
/// it needs the person's check, or that computer refused this app's Allow
/// and the card hasn't changed since (`approval::withholds_allow`).
pub(in crate::panes) fn allow_withheld(s: &App, id: &str) -> bool {
    let approvals = &s.data.approvals;
    approvals.cards.get(id).is_some_and(|card| {
        approval::withholds_allow(
            card,
            approvals.computer_of(id).is_some(),
            &s.panes.ask_dialog.held_back,
        )
    })
}

/// The words standing in the open approval's heading, computed by the
/// sheet's own rules from the card the dialog holds. None when the dialog
/// holds no card.
pub(in crate::panes) fn heading_prompt(s: &App, opened: &Opened) -> Option<String> {
    let q = shown(s, opened).0;
    let held = opened.approval_card.borrow();
    let card = held.as_ref();
    let header = q.vault.as_ref().and_then(|vault| vault.header.as_deref());
    let card_picks = card.and_then(|card| card.picks.as_ref()?.as_ref().ok());
    let lead = card
        .filter(|_| header.is_none() && card_picks.is_none())
        .map(|card| approval::headline(card, headline_lines));
    let prompt = header.unwrap_or(match (card, lead) {
        (_, Some(lead)) => lead.headline,
        (Some(card), None) => card.title.as_str(),
        (None, None) => q.q.as_str(),
    });
    Some(prompt.to_owned())
}

/// The line a card whose Allow stays off shows, naming where it can be
/// allowed; none while Allow is offered.
pub(in crate::panes) fn approve_elsewhere(s: &App, id: &str) -> Option<String> {
    allow_withheld(s, id).then(|| {
        approval::approve_elsewhere(
            computer_name(s, id)
                .as_deref()
                .unwrap_or(approval::ANOTHER_COMPUTER),
        )
    })
}

/// The line a paired computer's fleet card shows while this desktop's
/// readiness there alone keeps its Allow off ([`send::paired_fleet_readiness`]):
/// that computer doesn't let this one add approval keys, in Connected
/// Devices' own words naming this computer as the Computers list does, or
/// the card was filed before this desktop's key counted there, which the
/// flag marks: that card can never be allowed here. None for any other card
/// or state.
fn fleet_readiness_line(
    s: &App,
    which: crate::state::WindowId,
    opened: &Opened,
) -> Option<(String, bool)> {
    use alfonso_core::fleet_secret_card::paired::ready::State;
    use alfonso_core::panes::approval_key as words;
    let filed = || {
        let computer = s.data.approvals.computer_of(&opened.id)?;
        Some(s.data.approval_computer_name(computer))
    };
    match send::paired_fleet_readiness(s, which, opened, s.model.now).ok()? {
        State::Lost => Some((
            words::not_allowed(&filed()?, &crate::dialog::presence::local_name(s)),
            false,
        )),
        State::Early => Some((words::filed_before_ready(&filed()?), true)),
        _ => None,
    }
}

/// Where a paired computer's card that needs the person there stands with
/// this computer's approvals for that computer; none for any other card.
pub(in crate::panes) fn paired_stage(
    s: &App,
    which: crate::state::WindowId,
    id: &str,
) -> Option<(String, alfonso_core::panes::approval_key::CardStage)> {
    use crate::source::approval_key::presence_ui::Phase;
    use alfonso_core::panes::approval_key::CardStage;
    let computer = s.data.approvals.computer_of(id)?;
    // A fleet card stands with that computer only by its own readiness
    // there ([`Target::fleet`]), never by whether it needs the person.
    if s.data.approvals.cards.get(id)?.fleet.is_some() {
        return None;
    }
    // Both command grants and a change of settings always ask the answering
    // computer to confirm, even when the filer omitted requirePresence.
    let confirms = s.data.approvals.cards.get(id)?.sandbox_escape.is_some()
        || settings_card::asks_for_settings(s, id);
    if !confirms && (!allow_withheld(s, id) || !s.data.approval_keys.known(computer)) {
        return None;
    }
    if let Some(observer) =
        crate::source::approval_key::owner::card_observer(s, which, computer, id)
    {
        return Some((computer.to_owned(), CardStage::Observer(observer)));
    }
    let keys = &s.data.approval_keys;
    let view = keys.view(computer);
    let name = s.data.approval_computer_name(computer);
    let here = crate::dialog::presence::local_name(s);
    // Only the card whose press opened a check waits for it.
    let pressed_here = keys.requests.values().any(|held| {
        held.computer == computer
            && held.card.as_deref() == Some(id)
            && held.phase == Phase::Checking { direct: true }
    });
    let mut stage = CardStage::of(&view.facts(&name, &here, keys.system), pressed_here);
    if confirms {
        use alfonso_core::panes::details_dialog::remote_actions::Approval;
        let link = s
            .data
            .computer_bindings
            .get(computer)
            .map(|link| link.number);
        if !keys.setup_link(computer, link)
            || (stage == CardStage::Ready
                && keys.details_readiness(computer, link) != Approval::Ready)
        {
            stage = CardStage::Checking;
        }
    }
    Some((computer.to_owned(), stage))
}

/// What a setup or confirmation button acts on. A replacement pairing
/// can show the same words without being the pairing the person saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) computer: String,
    pub(super) stage: CardStage,
    face: CardFace,
    link: Option<u64>,
    pairing: Option<String>,
    /// For a paired computer's fleet card, the watch delivery that served
    /// it and the count of changes to what this desktop knows of its
    /// readiness there. A step drawn before either moved never acts after,
    /// even when the same card and the same answer come back. None for any
    /// other card.
    drawn_from: Option<(u64, u64)>,
    /// For a card on this computer's own list, the step of its own set-up a
    /// press starts, as it stood when drawn.
    pub(super) local: Option<LocalStep>,
}

/// A step of this computer's own set-up, with the attempt whose typed
/// confirmation it answers when it is a Confirm.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct LocalStep(
    pub(super) alfonso_core::approval_registration::PreparedLocal,
    pub(super) Option<alfonso_core::approval_registration::Ticket>,
);

impl std::fmt::Debug for LocalStep {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("LocalStep")
    }
}

/// Whether `one` and `other` are the same step, so that a press readied or
/// held on one still stands on the other. A fleet card's is the same
/// whatever its words call the paired computer: a name read while the card
/// is open is no other step. What Connected Devices asks to confirm is part
/// of the step, so a Confirm never crosses to other words.
pub(super) fn same_step(one: Option<&Target>, other: Option<&Target>) -> bool {
    use alfonso_core::panes::approval_key::Line;
    let (Some(one), Some(other)) = (one, other) else {
        return one.is_none() && other.is_none();
    };
    if one.drawn_from.is_none() {
        return one == other;
    }
    let confirms = |target: &Target| {
        let notice = target.face.notice.clone();
        notice.filter(|(_, line)| *line == Line::Summary)
    };
    one.computer == other.computer
        && one.stage == other.stage
        && one.link == other.link
        && one.pairing == other.pairing
        && one.drawn_from == other.drawn_from
        && confirms(one) == confirms(other)
}

impl Target {
    pub(super) fn current(s: &App, which: crate::state::WindowId, opened: &Opened) -> Option<Self> {
        if s.data
            .approvals
            .cards
            .get(&opened.id)
            .is_some_and(|card| card.fleet.is_some())
        {
            return Self::fleet(s, which, opened);
        }
        if let Some(stage) = settings_card::stage(s, Some(which), &opened.id) {
            if let Some(computer) = s.data.approvals.computer_of(&opened.id) {
                let keys = &s.data.approval_keys;
                let name = s.data.approval_computer_name(computer);
                let here = crate::dialog::presence::local_name(s);
                let face = alfonso_core::panes::approval_key::card(
                    &keys.view(computer).facts(&name, &here, keys.system),
                    stage,
                    true,
                );
                return Some(Self::new(s, computer.to_owned(), stage, face));
            }
            let step = matches!(stage, CardStage::NotSetUp | CardStage::Typed)
                .then(|| crate::source::approval_key::owner::local_step(s))
                .flatten();
            let face = settings_card::face(s, stage);
            return Some(Self {
                local: step.map(|(step, attempt)| LocalStep(step, attempt)),
                ..Self::new(s, LOCAL_ROW.into(), stage, face)
            });
        }
        // What set-up there says is part of the stage above. A settings card
        // without one is answered nowhere but on the phone.
        if settings_card::asks_for_settings(s, &opened.id) {
            return None;
        }
        let (computer, stage) = paired_stage(s, which, &opened.id)?;
        let keys = &s.data.approval_keys;
        let view = keys.view(&computer);
        let name = s.data.approval_computer_name(&computer);
        let here = crate::dialog::presence::local_name(s);
        let face = alfonso_core::panes::approval_key::card(
            &view.facts(&name, &here, keys.system),
            stage,
            true,
        );
        Some(Self::new(s, computer, stage, face))
    }

    /// A paired computer's fleet card's Set up approvals step: only on a
    /// card whose signed Allow waits on nothing but readiness, while a
    /// status read sent after the card was shown, over the link that
    /// served it, says that computer holds no approval key for this
    /// desktop's pairing there. The step stands in Allow's place and runs
    /// the setup every paired card shares; it answers nothing. Once setup
    /// there is done, nothing stands there until a fresh read says what the
    /// card may do.
    fn fleet(s: &App, which: crate::state::WindowId, opened: &Opened) -> Option<Self> {
        use alfonso_core::panes::approval_key::CardStage;
        let state = send::paired_fleet_readiness(s, which, opened, s.model.now).ok()?;
        let keys = &s.data.approval_keys;
        // Without a key store here set-up there can never go through.
        if state != alfonso_core::fleet_secret_card::paired::ready::State::SetUp
            && !keys.no_key_store()
        {
            return None;
        }
        let computer = s.data.approvals.computer_of(&opened.id)?.to_owned();
        let view = keys.view(&computer);
        let name = s.data.approval_computer_name(&computer);
        let here = crate::dialog::presence::local_name(s);
        let facts = view.facts(&name, &here, keys.system);
        let stage = match crate::source::approval_key::owner::card_observer(
            s, which, &computer, &opened.id,
        ) {
            Some(observer) => CardStage::Observer(observer),
            None => match CardStage::of(&facts, false) {
                stage @ (CardStage::NotSetUp
                | CardStage::SettingUp
                | CardStage::Typed
                | CardStage::Phone) => stage,
                _ => CardStage::Checking,
            },
        };
        let face = alfonso_core::panes::approval_key::card(&facts, stage, false);
        let served = s.data.approvals.fleet_paired_served(&opened.id)?;
        Some(Self {
            drawn_from: Some((served.observation(), keys.fleet_inputs())),
            ..Self::new(s, computer, stage, face)
        })
    }

    fn new(s: &App, computer: String, stage: CardStage, face: CardFace) -> Self {
        Self {
            link: s
                .data
                .computer_bindings
                .get(&computer)
                .map(|link| link.number),
            pairing: s
                .data
                .approval_keys
                .pairing_id(&computer)
                .map(str::to_owned),
            computer,
            stage,
            face,
            drawn_from: None,
            local: None,
        }
    }
}

/// Whether the card keeps its dangerous answers under the others, in a part
/// that folds. A grant, a request for the vault and one to leave the
/// sandbox draw their own answers, in the order of their numbers.
fn folds_choices(s: &App, opened: &Opened) -> bool {
    approval::has_danger(&opened.taken)
        && !send::grant_held(s, opened)
        && opened.approval_card.borrow().as_ref().is_none_or(|card| {
            card.kind != alfonso_core::vault_access_view::KIND
                && card.kind != alfonso_core::recovery_transfer_card::KIND
                && card.sandbox_escape.is_none()
        })
}

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    mut window: [f32; 2],
    width_for: impl FnOnce(f32) -> f32,
    exact_room: Option<f32>,
) -> crate::dialog::Drawing {
    let which = s.id();
    let settings = &s.data.approval_keys.settings;
    if s.data.approvals.computer_of(&opened.id).is_none() && settings.current_list() {
        let revision = settings.features().revision;
        if opened.approval_features_drawn.replace(revision) != revision {
            opened
                .approval_revision
                .set(opened.approval_revision.get() + 1);
        }
    }
    let (q, _, note, gone) = shown(s, opened);
    let withdrawn =
        opened.vault_retry_wait.busy() && !s.data.approvals.cards.contains_key(&opened.id);
    let gone = gone || withdrawn;
    let note = note.or_else(|| withdrawn.then(|| super::left_words(s, opened).into()));
    // A permission review keeps the exact card it opened on: a replacement
    // closes the dialog instead (`permission::replaced`), so only an
    // ordinary card follows its changes here.
    if !permission::replaced(s, opened)
        && let Some(now) = s.data.approvals.cards.get(&opened.id)
    {
        let mut held = opened.approval_card.borrow_mut();
        if held.as_ref() != Some(now) {
            opened.folders.follow(now);
            opened
                .approval_revision
                .set(opened.approval_revision.get() + 1);
            *held = Some(now.clone());
        }
    }
    let held = opened.approval_card.borrow();
    sight::follow(s, opened, held.as_ref());
    if let Some(card) = held.as_ref().filter(|card| card.is_grant()) {
        return permission::draw(s, opened, window, card);
    }
    if let Some(card) = held
        .as_ref()
        .filter(|card| card.kind == alfonso_core::recovery_transfer_card::KIND)
    {
        return recovery_transfer::draw(s, opened, window, card, gone);
    }
    let access = held
        .as_ref()
        .filter(|card| card.kind == alfonso_core::vault_access_view::KIND);
    // A card withdrawn a moment ago stays as it was drawn, with its answers
    // off, while the page waits for one that replaces it.
    let still = opened.change.waits();
    let target = match access {
        _ if still => opened.paired_target.borrow().clone(),
        Some(card) => access::target(s, which, card),
        None => Target::current(s, which, opened),
    };
    if !same_step(opened.paired_target.borrow().as_ref(), target.as_ref()) {
        opened
            .approval_revision
            .set(opened.approval_revision.get() + 1);
    }
    if *opened.paired_target.borrow() != target {
        *opened.paired_target.borrow_mut() = target;
    }
    if let Some(card) = access {
        return access::draw(s, opened, window, card, gone);
    }
    if let Some(card) = held.as_ref().filter(|card| card.sandbox_escape.is_some()) {
        return sandbox::draw(s, opened, window, card, gone);
    }
    if let Some(room) = exact_room {
        // Let the card's middle scroll rather than moving the words above
        // an opening disclosure. The ordinary sheet subtracts its margin
        // from the height before allocating the space inside it.
        window[1] = window[1].min(room + 2. * SheetSize::STANDARD_MARGIN);
    }
    // Keep the filing computer even if a withdrawn card is still on screen.
    let local_sign_in =
        opened.card_computer().is_none() && s.data.approvals.computer_of(&opened.id).is_none();
    let quote = held
        .as_ref()
        .and_then(|card| spend::media_quote(s, card, local_sign_in));
    let agent = held
        .as_ref()
        .and_then(|card| spend::media_agent(s, card))
        .or_else(|| s.model.agent(&q.agent));
    let exchange = &opened.exchange;
    let vault_status = gone.then(|| send::vault_status::line(s, opened)).flatten();
    let vault_line = vault_status.as_ref().and_then(|line| line.as_deref());
    // Where the card can be allowed, while Allow stays off here: guidance,
    // drawn as such also when it came back as the reply to a press.
    let elsewhere = approve_elsewhere(s, &opened.id);
    let notice = if vault_status.is_some() {
        vault_line.map(sheet::Notice::Guidance)
    } else if opened
        .approval_recheck
        .as_ref()
        .is_some_and(|check| check.stale)
    {
        // The card is being read again after the vault found it changed;
        // the vault's words stay up meanwhile.
        Some(sheet::Notice::Other(
            alfonso_core::wire::vault_answer::STALE,
        ))
    } else if opened.approval_recheck.is_some() {
        Some(sheet::Notice::Uncertain)
    } else {
        exchange
            .over
            .as_deref()
            .or(note.as_deref())
            .or(exchange.failure.as_deref())
            .map(|words| {
                // What the person's own sign-in or answer brought about is no
                // failure.
                if elsewhere.as_deref() == Some(words)
                    || [ACCESS_ADDED, ALLOWED_HERE].contains(&words)
                {
                    sheet::Notice::Guidance(words)
                } else {
                    sheet::Notice::Other(words)
                }
            })
    };
    let said = notice.is_some();
    let stop = (!gone)
        .then(|| opened.vault_stop(&s.panes.ask_dialog))
        .flatten();
    let computer = shown_computer(s, opened);
    let readiness_line = fleet_readiness_line(s, which, opened);
    let kept = still.then(|| opened.change.foot.borrow().clone());
    let mut sheet = rows::sheet_for(
        s,
        which,
        opened,
        &q,
        held.as_ref(),
        gone,
        notice,
        computer.as_deref(),
    );
    let quote_warnings = if let Some(quote) = &quote {
        let warnings = sheet.question.warnings;
        sheet.question = sheet::Question {
            prompt: &quote.headline,
            title: None,
            body: None,
            target: None,
            module: None,
            explanation: None,
            extra: None,
            quiet: None,
            warnings: &[],
        };
        // The quote already presents the filed facts, but not the source
        // or anything else the requester attached to the review.
        sheet.details = sheet
            .details
            .filter(|details| {
                details.preview.is_some() || details.dry_run.is_some() || details.source.is_some()
            })
            .map(|mut details| {
                details.in_sight.clear();
                details.facts.clear();
                details.target = None;
                details.module = None;
                details
            });
        warnings
    } else {
        &[]
    };
    let p = &s.palette;
    let top = agent.map_or(p.paper, |agent| p.ask_dialog_wash(agent));
    // A fleet card is never shown waiting on a legacy grant's check kept
    // under its id and round.
    if !opened.drawn_fleet() && confirmation::waiting(s, opened) {
        let recording = spoken::Scope::begin(s, opened, sheet.question.prompt, &sheet.asker);
        let body = col()
            .w_full()
            .min_w(0.)
            .px(INSET)
            .pb(INSET)
            .child(question(s, &sheet.question));
        let description = recording.finish(
            s,
            opened,
            sheet.deadline.as_ref(),
            sheet.foot.no_answer.as_deref(),
        );
        return surface(
            s,
            opened,
            window,
            (
                [
                    heading(
                        s,
                        &sheet.asker,
                        sheet.deadline.as_ref(),
                        agent,
                        &icons::WORKFLOW,
                        false,
                    ),
                    body,
                    confirmation::waiting_foot(s),
                ],
                description,
            ),
            WIDTH,
            sheet.question.prompt,
            top,
        );
    }
    let confirmation_note = (!gone)
        .then(|| confirmation::note(s, opened, None))
        .flatten();
    // Picking one of a card's signed records leaves this computer's vault out
    // of it, and what it says about approving here.
    let by_record = held.as_ref().is_some_and(Card::offers_records)
        && opened.picked_record(s).is_some()
        && !gone;
    // The standing line for a card this computer can't allow gives way to
    // what the card says about the person's last press.
    let home_line = (!gone && !said && !by_record)
        .then(|| confirmation::home_line(s, opened))
        .flatten();
    let line = confirmation_note.as_deref().or(home_line.as_deref());
    if let Some(line) = line {
        // Only what became of a press reads as a fault. Where the card can
        // be allowed instead is advice.
        sheet.foot.notice = Some(if confirmation_note.is_some() {
            sheet::Notice::Other(line)
        } else {
            sheet::Notice::Guidance(line)
        });
    }
    let can_act = !gone && send::can_act(s, which);
    rows::settle(s, which, opened, &q, can_act, &mut sheet.foot);
    rows::keep_fleet_drawn(s, which, opened, held.as_ref(), &sheet.foot);
    settings_card::keep_drawn(s, opened, &sheet.foot);
    super::lasting::keep_drawn(s, opened, &sheet.foot);
    let target = opened.paired_target.borrow();
    let paired_face = target.as_ref().map(|there| &there.face);
    // A card only the person's phone or its computer can allow says where;
    // a paired card says where this computer stands with that computer.
    // Advice never covers what the card says about the person's last press,
    // and the words a Confirm confirms always show.
    let quiet = said || line.is_some() || gone;
    match &paired_face {
        Some(face) => {
            use alfonso_core::panes::approval_key::Line;
            match &face.notice {
                Some((words, Line::Summary | Line::Observer)) => {
                    sheet.foot.notice = Some(sheet::Notice::Guidance(words));
                }
                Some((words, Line::Refusal)) if !gone => {
                    sheet.foot.notice = Some(sheet::Notice::Other(words));
                }
                Some((words, Line::Guidance)) if !quiet => {
                    sheet.foot.notice = Some(sheet::Notice::Guidance(words));
                }
                _ => {}
            }
        }
        None => {
            if let Some(line) = &elsewhere
                && !said
                && !gone
            {
                sheet.foot.notice = Some(sheet::Notice::Guidance(line));
            }
        }
    }
    // Without an Allow on the card, why it is missing says more than that the
    // last press sent nothing.
    let unsent = line.is_none() && {
        use alfonso_core::panes::approval_key::{CANT_CONFIRM_NOW, DECLINED_APPROVAL, UNSENT};
        exchange.over.is_none()
            && note.is_none()
            && exchange
                .failure
                .as_deref()
                .is_some_and(|words| [CANT_CONFIRM_NOW, DECLINED_APPROVAL, UNSENT].contains(&words))
    };
    if let Some((line, early)) = &readiness_line
        && (!quiet || unsent && !gone)
    {
        sheet.foot.notice = Some(if *early {
            sheet::Notice::Elsewhere(line)
        } else {
            sheet::Notice::Guidance(line)
        });
    }
    match &kept {
        _ if vault_status.is_some() => {
            // Once the card has left its list, no choice or default is still due.
            sheet.foot = sheet::Foot {
                notice: vault_line.map(sheet::Notice::Guidance),
                ..Default::default()
            };
        }
        Some(kept) => {
            let sending = exchange
                .sending
                .then_some(opened.approval_sending)
                .flatten()
                .map(|(index, _)| index);
            let now = sheet.foot.notice.take().filter(|_| said);
            sheet.foot = kept.off(&q, sending);
            if now.is_some() {
                sheet.foot.notice = now;
            }
        }
        None => {
            let foot = sheet::KeptFoot::of(&sheet.foot);
            if *opened.change.foot.borrow() != foot {
                *opened.change.foot.borrow_mut() = foot;
            }
        }
    }
    let connect_hint = crate::panes::sign_ins::connect_hint_offered(
        s,
        which,
        &crate::panes::sign_ins::connect_window_needs(s, which),
    );
    let stop = stop.filter(|stop| {
        !matches!(
            stop,
            alfonso_core::wire::vault_answer::Stopped::ConfirmationRefused(_)
        )
    });
    let section_width = width_for(sheet_width(s, WIDTH, window[0])) - 2. * INSET;
    let recording = spoken::Scope::begin(s, opened, sheet.question.prompt, &sheet.asker);
    if quote.is_none()
        && let Some(path) = only_request(s, &sheet)
    {
        let kind = computer.as_deref().filter(|_| path.is_some()).map_or_else(
            || VAULT_ACCESS.to_owned(),
            |computer| format!("{VAULT_ACCESS} on {computer}"),
        );
        let head = header(s, &kind, sheet.deadline.as_ref(), None, &icons::KEY_ROUND);
        let prompt = sheet.question.prompt;
        recording.heading(&kind);
        let body = col()
            .key("approval-sections")
            .w_full()
            .min_w(0.)
            .px(INSET)
            .pt(S8)
            .pb(INSET)
            .gap(INSET)
            .children(path)
            .child(
                words(s, prompt, headline_style(), p.ink)
                    .align(rune::Align::Center)
                    .w_full()
                    .key("approval-prompt")
                    .role("heading")
                    .label(prompt.to_string()),
            )
            .children(
                sheet
                    .question
                    .warnings
                    .iter()
                    .enumerate()
                    .map(|(i, line)| warning(s, i, line)),
            )
            .children(
                sheet
                    .sections
                    .into_iter()
                    .enumerate()
                    .map(|(index, section)| {
                        sections::draw(s, opened, index, section, section_width)
                    }),
            )
            .children(sheet.question.explanation.map(|line| secret::kept(s, line)))
            .children(sheet.details.map(|details| sections::details(s, details)));
        let description = recording.finish(
            s,
            opened,
            sheet.deadline.as_ref(),
            sheet.foot.no_answer.as_deref(),
        );
        let foot = if by_record && !sheet.foot.durations.is_empty() {
            held.as_ref().map_or_else(col, |card| {
                permission::record_foot(s, opened, card, &q, sheet.foot, window[1])
            })
        } else {
            sections::foot(s, opened, sheet.foot, stop, connect_hint, None)
        };
        return surface(
            s,
            opened,
            window,
            ([head, body, foot], description),
            WIDTH,
            prompt,
            agent.map_or(p.info_wash, |agent| p.ask_dialog_wash(agent)),
        );
    }
    let head = header(
        s,
        &sheet.asker,
        sheet.deadline.as_ref(),
        agent,
        &icons::WORKFLOW,
    );
    // A look-only picture's stand-ins go on the sheet as it stands now.
    #[cfg(test)]
    let mut connect_hint = connect_hint;
    #[cfg(test)]
    let pictured = flow_key_study::apply(
        s,
        opened,
        &q,
        computer.as_deref(),
        &mut sheet,
        sections::CONNECT_TAB,
        &mut connect_hint,
    );
    // A Spending Tracker card first says whose spend it is.
    let spend = quote
        .is_none()
        .then(|| spend::lines(s, held.as_ref(), local_sign_in, opened.reserve_sign_in))
        .flatten();
    let question = question_with(
        s,
        &sheet.question,
        held.as_ref()
            .and_then(|card| card.target_id.as_deref())
            .and_then(|package| crate::panes::catalog::mark::package(s, package, 16.))
            .or_else(|| crate::panes::sign_ins::more_access_logo(s, opened)),
    );
    let left_out = held
        .as_ref()
        .filter(|_| !gone)
        .and_then(|card| sheet.left_out(card))
        .map(|left| {
            spoken::raw_values(left.heading, &left.values);
            col()
                .w_full()
                .min_w(0.)
                .px(S4)
                .gap(S6)
                .child(spoken::without(|| {
                    words(s, left.heading, SMALL, p.ink_3).key("approval-left-out-note")
                }))
                .children(left.values.into_iter().enumerate().map(|(i, value)| {
                    spoken::without(|| words(s, &value, crate::ui::scale::CODE_SMALL, p.ink))
                        .key(format!("approval-left-out-{i}"))
                }))
        });
    let steps = held
        .as_ref()
        .filter(|card| card.kind == approval::SETTINGS_STEP_KIND)
        .map(|card| settings_steps(s, card));
    let quoted = quote.as_ref().map(|quote| sections::media_facts(s, quote));
    let crossings = quote
        .as_ref()
        .and_then(|quote| quote.crossings.as_ref())
        .map(|crossings| sections::media_crossings(s, crossings));
    let warnings: Vec<_> = quote_warnings
        .iter()
        .enumerate()
        .map(|(i, line)| warning(s, i, line))
        .collect();
    let parts: Vec<El> = sheet
        .sections
        .into_iter()
        .enumerate()
        .map(|(index, section)| sections::draw(s, opened, index, section, section_width))
        .collect();
    #[cfg(test)]
    let parts = flow_key_study::placed(parts, pictured);
    let body = col()
        .key(SECTIONS)
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pt(S4)
        .pb(INSET)
        .gap(INSET)
        .children(spend)
        .child(question)
        .children(left_out)
        .children(quoted)
        .children(crossings)
        .children(warnings)
        .children(steps)
        .children(parts)
        .children(sheet.details.map(|details| sections::details(s, details)))
        // A text Approvals holds for the card in memory only comes after
        // the facts and takes the room they leave.
        .children(
            s.data
                .approvals
                .cards
                .get(&opened.id)
                .filter(|_| !gone)
                .and_then(|card| preview::section(s, opened, card, preview_room(window[1]))),
        );
    let returned = (!gone)
        .then(|| {
            let can_approve = target.as_ref().is_some_and(|target| {
                matches!(target.stage, CardStage::Ready | CardStage::First(None))
            });
            settings_card::returned_line(s, &opened.id, can_approve)
        })
        .flatten();
    if let Some(line) = &returned {
        spoken::line(line);
    }
    let description = recording.finish(
        s,
        opened,
        sheet.deadline.as_ref(),
        sheet.foot.no_answer.as_deref(),
    );
    // An automation that this computer signs for has the answers and the
    // status line of a permission, under the card's own words.
    let signed = held
        .as_ref()
        .filter(|card| (!gone || still || opened.awaiting_receipt(s)) && card.signable().is_some());
    // A picture's stand-ins bring answers of their own.
    #[cfg(test)]
    let signed = signed.filter(|_| opened.flow_key_study.is_none());
    let foot = match signed {
        Some(card) => {
            let notice = sheet.foot.notice.as_ref().map(sheet::Notice::words);
            permission::automation_foot(s, opened, card, notice, window[1])
        }
        None => sections::foot(
            s,
            opened,
            sheet.foot,
            stop,
            connect_hint,
            returned.as_deref(),
        ),
    };
    surface(
        s,
        opened,
        window,
        ([head, body, foot], description),
        WIDTH,
        sheet.question.prompt,
        top,
    )
}

/// The kind of a card that asks for one secret, over its picture.
const VAULT_ACCESS: &str = "Vault access";

/// The picture of a card's one request for a secret, which then leads the
/// card. A flow's card and one of several requests keep their own layout.
fn only_request(s: &App, sheet: &sheet::Sheet<'_>) -> Option<Option<El>> {
    let [
        sheet::Section::Request {
            caption: None,
            index,
            item,
            ..
        },
    ] = sheet.sections.as_slice()
    else {
        return None;
    };
    if item.program_input.is_some() {
        // The title already names the Fonso, program and password.
        Some(None)
    } else {
        secret::path(s, *index, item).map(Some)
    }
}

fn surface(
    s: &InWindow,
    opened: &Opened,
    window: [f32; 2],
    parts: ([El; 3], String),
    width: f32,
    title: &str,
    top: Color,
) -> crate::dialog::Drawing {
    let end = rune::memo::layout_size(SURFACE).map_or(rules::WASH_BEFORE_DRAWN, |[_, height]| {
        rules::approval_wash_end(HEADER_HEIGHT, height)
    });
    fitted_surface(
        s,
        opened,
        window,
        parts,
        SheetSize::standard(width, HEADER_HEIGHT),
        title,
        Ground::Wash {
            top,
            bottom: s.palette.paper,
            end,
        },
    )
}

struct SheetSize {
    width: f32,
    header_height: f32,
    margin: f32,
    edge: f32,
}

impl SheetSize {
    const STANDARD_MARGIN: f32 = 2. * S16;

    fn standard(width: f32, header_height: f32) -> Self {
        Self {
            width,
            header_height,
            margin: Self::STANDARD_MARGIN,
            edge: 0.,
        }
    }
}

/// Keep the same resize, scroll and pinned answers for the ordinary sheet
/// and for permission reviews with headings that grow to fit their words.
fn fitted_surface(
    s: &InWindow,
    opened: &Opened,
    [wide, high]: [f32; 2],
    ([head, body, foot], description): ([El; 3], String),
    size: SheetSize,
    title: &str,
    ground: Ground,
) -> crate::dialog::Drawing {
    let (viewport_height, pinned) = viewport(high, &size);
    let SheetSize {
        width,
        margin,
        edge,
        ..
    } = size;
    let available = (high - 2. * margin).max(0.);
    let scroll = col()
        .key(CARD)
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .max_h(viewport_height)
        .scroll(ScrollSpec::default());
    let scroll = opened
        .sight
        .watch(s, scroll, Scrolled::Card)
        .children(opened.change.line().map(|line| {
            let p = &s.palette;
            crate::panes::settings::approval_review::marked(replaced::LINE, line, p.ask_ink, p.ink)
                .px(INSET + S4)
                .pb(S10)
        }))
        .child(body);
    // Keep the measured footer's key stable. Replacing its parent ends
    // pointer presses that began on an earlier version of this card.
    let foot = col()
        .key(format!(
            "approval-actions-{}",
            opened.approval_revision.get()
        ))
        .w_full()
        .min_w(0.)
        .child(foot);
    // While more of the card follows, a line over the lower edge of what
    // scrolls says so. It lies over the card and takes no room from it.
    let under = match ground {
        Ground::Flat(ground) => ground,
        Ground::Wash { bottom, .. } => bottom,
    };
    let foot_height = rune::memo::layout_size(FOOT).map_or(0., |[_, height]| height);
    let below = if pinned {
        edge + foot_height
    } else {
        opened.sight.then(foot_height);
        edge
    };
    let content = if pinned {
        col().child(head).child(scroll).child(foot)
    } else {
        col().child(head).child(scroll.child(foot))
    }
    .children(opened.sight.edge(s, Scrolled::Card, under, below))
    .key(opened.change.content_key())
    .padding(edge)
    .w_full()
    .min_h(0.)
    .max_h(available);
    // `width` is the sheet's own width, which a width the person chose may
    // widen. The width keys step from what this window drew.
    let width = sheet_width(s, width, wide);
    s.window().boxes.ask_width.set(width);
    // The answer's announcement and status text are separate from the
    // request. Changing its description would make Orca read the card again.
    crate::dialog::Drawing::described(
        crate::dialog::Surface {
            width,
            label: title.into(),
            ground,
            chrome: Chrome {
                padding: 0.,
                scroll: false,
                focus_surface: opened.secret.is_none(),
            },
            body: selection_menu(content),
        },
        description,
    )
}

fn sheet_width(s: &App, width: f32, wide: f32) -> f32 {
    s.panes
        .ask_dialog
        .layout
        .approval_width_in(width, wide)
        .min((wide - 48.).max(0.))
}

/// The height the card's scrolling middle may take in a window `high`
/// tall, for a sheet of `size` (its heading, its margin to the window and
/// its own padding), and whether the answers are pinned under it rather
/// than scrolling with it.
fn viewport(high: f32, size: &SheetSize) -> (f32, bool) {
    let available = (high - 2. * size.margin).max(0.);
    let inside = (available - 2. * size.edge).max(0.);
    // Measure the footer itself, not the space left for it in the viewport.
    // It retains its natural height in either place, including wrapped rows.
    let foot_height = rune::memo::layout_size(FOOT).map_or(0., |[_, height]| height);
    let pinned = foot_height <= inside / 2.;
    let height = (inside - size.header_height - if pinned { foot_height } else { 0. }).max(0.);
    (height, pinned)
}

/// The height a temporary preview's box may take on the ordinary card in
/// a window `high` tall: what the card's middle has left once everything
/// else in it is laid out, so the facts come first and the text scrolls in
/// its box rather than the card.
fn preview_room(high: f32) -> f32 {
    let (viewport, _) = viewport(high, &SheetSize::standard(WIDTH, HEADER_HEIGHT));
    let height = |key: &str| rune::memo::layout_size(key).map(|[_, height]| height);
    match (height(SECTIONS), height(preview::BOX)) {
        (Some(body), Some(own)) => viewport - (body - own),
        _ => viewport,
    }
}

fn header(
    s: &App,
    asker: &str,
    deadline: Option<&(String, bool)>,
    agent: Option<&alfonso_core::model::Agent>,
    glyph: &'static rune::Icon,
) -> El {
    heading(s, asker, deadline, agent, glyph, true)
}

fn heading(
    s: &App,
    asker: &str,
    deadline: Option<&(String, bool)>,
    agent: Option<&alfonso_core::model::Agent>,
    glyph: &'static rune::Icon,
    closable: bool,
) -> El {
    let p = &s.palette;
    row()
        .key(HEAD)
        .h(HEADER_HEIGHT)
        .w_full()
        .min_w(0.)
        .px(INSET)
        .gap(S8)
        .center_y()
        .child(agent.map_or_else(
            || {
                row()
                    .size(20., 20.)
                    .center()
                    .radius(10.)
                    .fill(p.sheet_3)
                    .child(icon(glyph, 11., p.ink_2))
            },
            |agent| avatar(s, agent, 20.),
        ))
        .child(
            text(asker.to_owned())
                .font(TextStyle::new(13., SEMIBOLD).lh(18.))
                .color(p.ink)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .truncate()
                .role("heading")
                .label(asker.to_owned()),
        )
        .children(deadline.map(|deadline| time_left(p, deadline)))
        .children(closable.then(|| close_button(p)))
}

/// How long the approval has left, in the danger colour once it is soon.
fn time_left(p: &Palette, deadline: &(String, bool)) -> El {
    deadline_label(p, deadline, p.ink_3)
}

fn deadline_label(p: &Palette, (words, soon): &(String, bool), ordinary: Color) -> El {
    label(
        words.clone(),
        12.,
        if *soon { MEDIUM } else { REGULAR },
        if *soon { p.danger } else { ordinary },
    )
    .key("approval-deadline")
}

/// The cross at the head's end that closes the dialog, leaving the approval
/// waiting.
fn close_button(p: &Palette) -> El {
    row()
        .key(crate::dialog::CLOSE_BUTTON)
        .size(24., 24.)
        .center()
        .radius(RADIUS_CONTROL)
        .role("button")
        .label_static(rules::CLOSE)
        .focusable(true)
        .tab_index(4096)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .hover(p.sheet_3)
        .child(icon(&icons::X, 14., p.ink_3))
        .on_press(|s: &mut App, tx: &mut rune::Tx| {
            if crate::ui::means_to_close(s, tx) {
                crate::dialog::close(s, tx);
            }
        })
}

pub(in crate::panes) fn question(s: &App, q: &sheet::Question<'_>) -> El {
    question_with(s, q, None)
}

/// [`question`], with the `logo` of the service it is about beside the
/// service's name, where the app has it.
fn question_with(s: &App, q: &sheet::Question<'_>, logo: Option<El>) -> El {
    let p = &s.palette;
    col()
        .key("approval-question")
        .w_full()
        .min_w(0.)
        .px(S4)
        .pb(S4)
        .gap(S6)
        .children(
            q.title
                .map(|title| words(s, title, SMALL, p.ink).key("approval-title")),
        )
        .child(
            words(s, q.prompt, headline_style(), p.ink)
                .key("approval-prompt")
                .role("heading")
                .label(q.prompt.to_string()),
        )
        .children(
            q.body
                .map(|body| words(s, body, BODY, p.ink_2).key("approval-body")),
        )
        .children(about(
            s,
            q.target
                .as_ref()
                .map(|(label, kind)| (label.as_ref(), *kind)),
            q.module.as_deref(),
            logo,
        ))
        .children(q.extra.map(|line| words(s, line, SMALL, p.ink_2)))
        .children(q.quiet.map(|line| words(s, line, SMALL, p.ink_3)))
        .children(q.explanation.map(|line| words(s, line, BODY, p.ink_2)))
        .children(
            q.warnings
                .iter()
                .enumerate()
                .map(|(i, line)| warning(s, i, line)),
        )
}

pub(in crate::panes) fn warning(s: &App, i: usize, line: &str) -> El {
    spoken::warning(line);
    let p = &s.palette;
    row()
        .key(format!("approval-warning-{i}"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .items_start()
        .px(INSET)
        .py(S10)
        .radius(RADIUS)
        .fill(p.warn.alpha(0.14))
        .border(1., p.warn.alpha(0.45))
        .border_layout()
        .role("label")
        .label(approval::warning_label(line))
        .child(icon(&icons::TRIANGLE_ALERT, 14., p.warn))
        .child(spoken::without(|| words(s, line, SMALL, p.ink)))
}

fn about(
    s: &App,
    target: Option<(&str, Option<&str>)>,
    module: Option<&str>,
    logo: Option<El>,
) -> Option<El> {
    let p = &s.palette;
    (target.is_some() || module.is_some()).then(|| {
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S6)
            .flex_wrap()
            .children(target.map(|(target, kind)| {
                row()
                    .min_w(0.)
                    .shrink()
                    .center_y()
                    .gap(S6)
                    .child(logo.unwrap_or_else(|| {
                        icon(
                            match kind {
                                Some("app") => &icons::APP_WINDOW,
                                Some("website" | "web" | "origin") => &icons::GLOBE,
                                _ => &icons::WORKFLOW,
                            },
                            14.,
                            p.ink_3,
                        )
                    }))
                    .child(words(s, target, TextStyle::new(12., MEDIUM).lh(16.), p.ink))
            }))
            .children(
                (target.is_some() && module.is_some())
                    .then(|| label("·", 12., REGULAR, p.faint_words())),
            )
            .children(module.map(|module| words(s, module, SMALL, p.ink_2)))
    })
}

pub(in crate::panes) fn words(s: &App, value: &str, style: TextStyle, ink: Color) -> El {
    spoken::line(value);
    text(value.to_owned())
        .font(style)
        .color(ink)
        .wrap_anywhere()
        .min_w(0.)
        .shrink()
        .selectable(true)
        .selection_color(s.kit.selection())
}

/// Words inside an answer row. The whole row is one button, so its words
/// take no text selection: the pointer stays a hand anywhere over it, and a
/// press on its words answers like a press anywhere else on the row.
fn answer_words(s: &App, value: &str, style: TextStyle, ink: Color) -> El {
    words(s, &breaks_at_address(value), style, ink).selectable(false)
}

/// The most letters an email address takes in one piece in an answer. A
/// longer one fills the row, and without a place to break it would break in
/// the middle of a word.
const ADDRESS_WHOLE: usize = 32;

/// `value` with places to break in each long address in it: before the "@",
/// and before each dot of the part in front of it. The marks are only for
/// drawing: they take no room and show nothing.
fn breaks_at_address(value: &str) -> String {
    value
        .split_inclusive(' ')
        .map(|word| match word.rfind('@') {
            Some(at) if word.trim_end().chars().count() > ADDRESS_WHOLE => {
                let name = word[..at].replace('.', "\u{200b}.");
                format!("{name}\u{200b}{}", &word[at..])
            }
            _ => word.to_owned(),
        })
        .collect()
}

pub(in crate::panes) fn caption(s: &App, value: &str) -> El {
    // The captions stand on the dialog's paper, where the page's own note
    // ink reads at 4.5:1 and the quieter ink_3 doesn't in the light theme.
    spoken::line(value);
    spoken::without(|| {
        words(
            s,
            &value.to_uppercase(),
            TextStyle::new(10.5, SEMIBOLD).lh(14.),
            s.palette.page_note,
        )
    })
    .px(S4)
    .role("heading")
    .label(value.to_owned())
}

fn card(body: El, p: &Palette) -> El {
    panel(p).px(INSET).py(S12).child(body)
}

pub(in crate::panes) fn panel(p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .radius(RADIUS)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
}

/// An answer's number key, quieter than the answer's words.
fn number(key: impl Into<String>, p: &Palette) -> El {
    crate::ui::key_cap_in(key, p.ink_3, p)
}

/// The control on a card with nothing to answer that opens the settings
/// page its steps name.
pub(in crate::panes) const OPEN_SETTINGS: &str = "approval-open-settings";

/// The step a card with nothing to answer asks the person to take, in its
/// module's words, and, on a Mac and for this computer's own card, a button
/// that opens the page it names. Anywhere else the steps stand alone: the
/// page is on the computer that asked.
fn settings_steps(s: &InWindow, card: &Card) -> El {
    let p = &s.palette;
    let here = s.data.approvals.computer_of(&card.id).is_none();
    col()
        .key("approval-steps")
        .w_full()
        .min_w(0.)
        .px(S4)
        .gap(S8)
        .children(approval::settings_steps(card).map(|steps| words(s, steps, BODY, p.ink)))
        .children((cfg!(target_os = "macos") && here).then(|| open_settings_button(s)))
}

/// The command that opens the page a card's steps name: a compact plain
/// button in the Ask dialog's flat style. A click moves the keyboard onto
/// it, as it always has; the shared button otherwise takes the keyboard
/// only from Tab.
pub(super) fn open_settings_button(s: &App) -> El {
    crate::ui::action::button(
        &s.palette,
        approval::OPEN_SYSTEM_SETTINGS,
        crate::ui::action::Weight::Plain,
        crate::ui::action::Size::Compact,
        true,
    )
    .focus_on_press()
    .on_press(open_system_settings)
    .key(OPEN_SETTINGS)
    .tab_index(DETAILS_TAB - 1)
    .self_start()
}

/// Opens the Files and Folders page of macOS's Privacy & Security settings,
/// which a folder permission card's steps name.
fn open_system_settings(s: &mut App, tx: &mut Tx) {
    // A window a script drives opens nothing on the computer.
    let looks_only = s.windows.get(tx.window_key()).gate.looks_only();
    #[cfg(target_os = "macos")]
    if !looks_only {
        crate::voice::mac::open_privacy_page("Privacy_FilesAndFolders");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = looks_only;
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened))
        if !opened.drawn_fleet() && confirmation::waiting(s, opened))
    {
        return true;
    }
    if ev.mods != Mods::default() {
        return false;
    }
    let field = tx.focused() == Some(SECRET_FIELD);
    if !field
        && matches!(ev.key, Key::Left | Key::Right)
        && folder::step(s, ev.key == Key::Left, tx)
    {
        return true;
    }
    if ev.key == Key::Enter && tx.focused() == Some(SURFACE) && folder::return_key(s, tx) {
        return true;
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog else {
        return false;
    };
    if ev.key == Key::Escape && opened.armed.take().is_some() {
        return true;
    }
    if field {
        return false;
    }
    match &ev.key {
        Key::Text(digit) if rules::option_by_key(digit).is_some() => {
            let index = rules::option_by_key(digit).unwrap_or_default();
            // The numbers follow the rows, the first of which opens a sign-in
            // on a card that asks for more access.
            let index = if crate::panes::sign_ins::more_access_first_in(s, tx.window_key()) {
                match index.checked_sub(1) {
                    Some(index) => index,
                    None => {
                        crate::panes::sign_ins::more_access_key(s, tx);
                        return true;
                    }
                }
            } else {
                index
            };
            let index = match &*s.windows.get(tx.window_key()).dialog {
                Some(Dialog::Ask(opened)) if folds_choices(s, opened) => {
                    approval::at_place(&opened.taken, index)
                }
                _ => index,
            };
            // The number of an answer that waits for the rest of the card
            // scrolls the card on.
            if sight::key(s, index, tx) {
                return true;
            }
            if folder::number_key(s, index, tx) {
                return true;
            }
            let press = send::key_press(s, &send::option_key(index), tx);
            // Returned here, as the code below takes away the line that says
            // the request changed. A number pressed too soon on a new card
            // does nothing, so it must leave that line; one that counts takes
            // it away in `option_pressed`.
            send::option_pressed(s, index, press, tx);
            return true;
        }
        Key::Text(letter)
            if letter == approval::DANGER_KEY && approval::has_danger(&opened.taken) =>
        {
            send::toggle_danger(s, tx)
        }
        Key::Text(letter) if letter == grants::DURATION_KEY && opened.taken.vault.is_some() => {
            send::pick_duration(s, tx.window_key(), None);
        }
        Key::Up | Key::Down if opened.taken.vault.is_some() && tx.focused() == Some(SURFACE) => {
            opened
                .vault
                .move_cursor(opened.taken.vault.as_ref(), ev.key == Key::Down);
        }
        Key::Text(space)
            if space == " " && opened.taken.vault.is_some() && tx.focused() == Some(SURFACE) =>
        {
            send::vault_switch(s, tx.window_key(), None);
        }
        Key::Home if tx.focused() == Some(SURFACE) => {
            tx.scroll_to_y(CARD, 0.);
            return true;
        }
        _ => return false,
    }
    replaced::pressed(s, tx.window_key());
    true
}

pub(crate) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened))
        if !opened.drawn_fleet() && confirmation::waiting(s, opened))
    {
        return true;
    }
    // The width keys work wherever the keyboard is in the sheet, the field
    // for a secret included, as they do in an ordinary ask's fields.
    if super::sizing::key(s, tx.window_key(), ev) {
        return true;
    }
    if ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
        return opened.armed.take().is_some();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::breaks_at_address;

    /// Only an address too long for one piece gets places to break, the
    /// words stay the same but for those marks, and "example.com" stays
    /// whole.
    #[test]
    fn a_long_address_in_an_answer_may_break_at_its_dots_and_before_its_at_sign() {
        let short = "Always allow emails to zoe@example.com";
        assert_eq!(breaks_at_address(short), short);
        let long = "Always allow emails to zoe.at.the.willow.street.studio@example.com";
        let drawn = breaks_at_address(long);
        assert_eq!(drawn.replace('\u{200b}', ""), long);
        assert!(
            drawn.ends_with(".street\u{200b}.studio\u{200b}@example.com"),
            "{drawn}"
        );
    }
}
