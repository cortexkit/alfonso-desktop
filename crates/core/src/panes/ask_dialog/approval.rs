//! What an approval shows and what a person's decision can do.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::gate::{Operation, Press};
use crate::model::{Ask, AskOption, Secret};
use crate::vault_view::VaultKind;
use crate::wire::asks::Refused;
use crate::wire::card_picks::{CardPicks, Selections};
use crate::wire::consent::{
    AnswerDelivery, AnswerRequest, AnswerRequests, Answered, Approvals, Card, Change, Compared,
    PRESENCE_REQUIRED, UNSUPPORTED_INPUT,
};

use super::answer::{self, Armed};

pub mod flow_keys;
pub mod folder_choice;
pub mod grants;
pub mod media;
pub mod more_access;
pub mod picks;
pub mod preview;
pub mod recovery_transfer;
pub mod replaced;
pub mod sandbox;
pub mod sheet;
pub mod sight;

/// The lines at the top of an approval and the context under its own caption.
pub struct Heading {
    /// The question at the top of the dialog.
    pub question: String,
    /// The short label above the question, when it says something distinct.
    pub label: Option<String>,
    /// What typing the requested text lets happen, when the card says so.
    pub context: Option<String>,
}

/// What the card asks. A computer words a card about its own settings for its
/// own screen, and "this computer" is another one where a paired computer shows
/// it. The line above the question names the computer already.
pub fn prompt(card: &Card) -> &str {
    if card.kind == "config_plan" && card.prompt == "Review this computer's settings changes." {
        "Review these settings changes."
    } else {
        &card.prompt
    }
}

/// The prompt tells one card apart from another with the same title. A card
/// asking for typed text instead uses its title to name the text and its
/// prompt to say what typing it lets happen. A vault statement can supply
/// the question itself, saying who wants what instead of a generic prompt.
pub fn heading(card: &Card, vault_header: Option<String>) -> Heading {
    let (question, label, context) = if let Some((title, _)) = card.grant_text() {
        (title.to_owned(), None, None)
    } else if let Some(header) = vault_header {
        (header, None, None)
    } else if !card.inputs.is_empty() || card.prompt.trim().is_empty() {
        (card.title.clone(), None, Some(card.prompt.clone()))
    } else {
        let short = Some(card.title.clone()).filter(|title| *title != card.prompt);
        (prompt(card).to_owned(), short, None)
    };
    Heading {
        question,
        label,
        context: context.filter(|p| !p.trim().is_empty()),
    }
}

/// The caption over the requester's facts about an approval.
pub const ALLOWS_CAPTION: &str = "What it allows";
/// The caption over changes from an earlier version of a flow or package.
pub const CHANGES_CAPTION: &str = "What changed";
/// The caption over what a new flow or package can do.
pub const CAPABILITIES_CAPTION: &str = "What it can do";

/// What the card says about anything not listed in its changes.
pub fn otherwise_same(version: &str) -> String {
    format!("Everything else is the same as {version}.")
}

/// The spoken label for a warning in the requester's own words.
pub fn warning_label(warning: &str) -> String {
    format!("Warning: {warning}")
}

/// How a piece of a comparison line reads next to a new value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ComparisonTone {
    /// The name of the field.
    Label,
    /// The current value.
    Plain,
    /// An addition or removal mark, or a previous value.
    Quiet,
    /// The earlier value that the current one replaces.
    Replaced,
}

/// A comparison line for the person and for their screen reader.
pub struct ComparisonLine {
    /// The line's text in drawing order, with each part's mark.
    pub parts: Vec<(String, ComparisonTone)>,
    /// The line spoken aloud, since a strike-through is not spoken.
    pub spoken: String,
}

/// Words and marks in one row of what changed since the approved version.
pub fn comparison_line(row: &Compared) -> ComparisonLine {
    use ComparisonTone::{Label, Plain, Quiet, Replaced};
    let label = &row.label;
    let mut parts = vec![(format!("{label}:"), Label)];
    let mut push = |words: &str, tone| parts.push((words.to_string(), tone));
    push(" ", Plain);
    let spoken = match &row.change {
        Change::Changed {
            before: Some(before),
            after,
        } => {
            push(before, Replaced);
            push(" ", Plain);
            push(after, Plain);
            format!("{label}: was {before}, now {after}")
        }
        Change::Changed {
            before: None,
            after,
        } => {
            push(after, Plain);
            format!("{label}: {after}")
        }
        Change::Added(after) => {
            push("+ ", Quiet);
            push(after, Plain);
            format!("{label}: added {after}")
        }
        Change::Removed(before) => {
            push("\u{2212} ", Quiet);
            push(before, Quiet);
            format!("{label}: removed {before}")
        }
        Change::Other { before, after } => {
            let words: Vec<&str> = [before, after]
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect();
            if let Some(before) = before.as_deref().filter(|_| after.is_some()) {
                push(before, Quiet);
                push(" ", Plain);
            }
            push(
                after.as_deref().or(before.as_deref()).unwrap_or_default(),
                Plain,
            );
            format!("{label}: {}", words.join(", "))
        }
    };
    ComparisonLine { parts, spoken }
}

/// The requester's facts in the order they appear on the card.
pub fn facts(ask: &Ask) -> &[(String, String)] {
    &ask.facts
}

/// The label on a switch for one request when the card asks for several.
pub const INCLUDE_REQUEST: &str = "Include this request";

/// Whether the card shows individual switches rather than one whole request.
pub fn vault_has_switches(kind: VaultKind, requests: usize) -> bool {
    kind == VaultKind::SecretUse && requests > 1
}

/// The options in the order shown: the regular ones first, then the folded
/// ones. The indices stay those of the card; [`place_of`] gives the numbers.
pub fn choices(
    ask: &Ask,
    danger: bool,
    hide_decline: bool,
) -> impl Iterator<Item = (usize, &AskOption)> {
    ask.options
        .iter()
        .enumerate()
        .filter(move |(_, option)| !hides(option, hide_decline) && option.danger == danger)
}

/// The indices of every option from the card's top to its bottom, also of
/// those hidden or folded now: an answer keeps its number while others come
/// and go, so a number never means another answer from one press to the next.
fn top_to_bottom(ask: &Ask) -> impl Iterator<Item = usize> + '_ {
    let shown = |danger| choices(ask, danger, false).map(|(index, _)| index);
    shown(false).chain(shown(true))
}

/// Where the option at `index` stands on the card, counted from 0. Its number
/// key is this place, so the numbers run from top to bottom wherever the card
/// lists a folded option.
pub fn place_of(ask: &Ask, index: usize) -> usize {
    top_to_bottom(ask)
        .position(|at| at == index)
        .unwrap_or(index)
}

/// The index of the option at `place`, the other way round.
pub fn at_place(ask: &Ask, place: usize) -> usize {
    top_to_bottom(ask).nth(place).unwrap_or(place)
}

/// A settings approval signs the changes, not the labels beside them. Keep
/// the known action without letting arbitrary text replace Approve.
pub fn names_settings_action(card: &Card) -> bool {
    card.plan.is_some()
        && card
            .options
            .iter()
            .any(|choice| card.allows(choice) && choice.label == "Use the new settings")
}

/// Whether a decline is hidden while the vault may already hold a grant.
pub fn hides(option: &AskOption, hide_decline: bool) -> bool {
    !option.grant && hide_decline
}

/// The name of the row which shows or folds the choices that allow more.
pub const DANGER_LABEL: &str = "Danger zone";
/// The key that shows or folds the danger zone.
pub const DANGER_KEY: &str = "z";
/// The line below the unfolded options, in the phone's words.
pub const DANGER_FOOTER: &str = "These allow much more than this request asks for.";

/// The spoken label of the Danger zone, including what a press will do.
pub fn danger_label(open: bool) -> &'static str {
    if open {
        "Danger zone, open. Press to fold it."
    } else {
        "Danger zone, folded. Press to show its options."
    }
}

/// Whether there are dangerous choices for the fold key to reach.
pub fn has_danger(ask: &Ask) -> bool {
    ask.options.iter().any(|option| option.danger)
}

/// The new fold state and what is still readied. A folded option loses its
/// first press; opening the fold never restores it.
pub fn toggle_danger(ask: &Ask, open: bool, armed: Option<Armed>) -> (bool, Option<Armed>) {
    let open = !open;
    if !open
        && let Some(Armed::Option(index)) = armed
        && ask.options.get(index).is_some_and(|o| o.danger)
    {
        return (open, None);
    }
    (open, armed)
}

/// Where a choice's answer goes. Declining does not use the secret or vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The card's answer, without a secret or a vault grant.
    Ordinary,
    /// The card's answer with the requested text sealed to its recipient.
    TypedSecret,
    /// The vault's grant and then the card's answer.
    Vault,
}

/// The route for the choice on the card the person is reading.
pub fn route(ask: &Ask, option: &AskOption) -> Route {
    match (option.grant, ask.vault.is_some(), ask.secret.is_some()) {
        (true, true, _) => Route::Vault,
        (true, false, true) => Route::TypedSecret,
        _ => Route::Ordinary,
    }
}

/// The choice whose label the person pressed. Approval replies name its id,
/// not the label; an ordinary ask's options have no id.
pub fn choice_by_label<'a>(ask: &'a Ask, label: &str) -> Option<&'a AskOption> {
    ask.options.iter().find(|option| option.label == label)
}

/// Whether a new sealed answer is needed. An already sealed answer for this
/// round and choice is sent again as it stands, not sealed a second time.
pub fn needs_sealing(card: &Card, choice: &str, kept: &AnswerRequests) -> bool {
    card.options
        .iter()
        .any(|o| o.id == choice && o.effect == "grant")
        && kept.get(card, choice).is_none()
}

/// Which ways this dialog can grant an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grants {
    /// The dialog can take typed text and use the vault.
    All,
    /// The dialog can answer directly but cannot grant with a secret or vault.
    OrdinaryOnly,
    /// No grant is offered: the paired computer that lists the card refused
    /// one from this app ([`HeldBack`]). Declining still works.
    Withheld,
}

/// What a press on a choice does before any answer goes through the gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Nothing: it is hidden, unavailable or not a press that counts.
    Nothing,
    /// The choice starts waiting for its second press.
    Ready,
    /// The choice was already readied; the answer can reach the input gate.
    Answer,
    /// The person cannot grant a card whose requested text is not understood.
    Unsupported,
}

/// What the choice list currently shows and has readied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choices {
    /// Whether the dialog's controls can act now.
    pub can_act: bool,
    /// Whether the dangerous choices are unfolded.
    pub danger_open: bool,
    /// Whether a vault grant that may have landed hides declines.
    pub hide_decline: bool,
    /// The choice waiting for its second press, if still within its time.
    pub armed: Option<Armed>,
    /// The kinds of grant the dialog can carry out.
    pub grants: Grants,
}

/// What a press on the choice at `index` does with the list as shown.
pub fn pick(ask: &Ask, index: usize, press: Press, shown: Choices) -> Pick {
    pick_confirmed(ask, index, press, shown, false, false)
}

/// A vault grant with its own computer check and a one-time grant on a
/// complete, displayed preview need no first press to ready them. Neither
/// exception applies to a different route or replaces a device check.
pub fn pick_confirmed(
    ask: &Ask,
    index: usize,
    press: Press,
    shown: Choices,
    confirms: bool,
    preview_once: bool,
) -> Pick {
    let Some(option) = ask.options.get(index) else {
        return Pick::Nothing;
    };
    if !answer::counts(press, shown.can_act) {
        return Pick::Nothing;
    }
    if hides(option, shown.hide_decline) || (option.danger && !shown.danger_open) {
        return Pick::Nothing;
    }
    if shown.grants == Grants::OrdinaryOnly && route(ask, option) != Route::Ordinary {
        return Pick::Nothing;
    }
    if shown.grants == Grants::Withheld && option.grant {
        return Pick::Nothing;
    }
    if option.grant && ask.secret == Some(Secret::Unsupported) {
        return Pick::Unsupported;
    }
    if (confirms && route(ask, option) == Route::Vault)
        || (preview_once && option.grant && route(ask, option) == Route::Ordinary)
    {
        return Pick::Answer;
    }
    if answer::readies(shown.armed, Armed::Option(index)) {
        Pick::Ready
    } else {
        Pick::Answer
    }
}

/// The operation a card's answer names to the gate: the id and the choice
/// as shown, just as when answering an ask.
pub fn operation(id: &str, choice: &str) -> Operation {
    answer::answering(id, choice)
}

/// The operation an answer to a command card names to the input gate: the
/// choice as shown and, when the answer carries the box for the project's
/// other worktrees, whether it is ticked, so the press authorizes exactly
/// the answer it sends.
pub fn command_operation(
    id: &str,
    choice: crate::wire::consent::sandbox_escape::Choice,
    include_worktrees: Option<bool>,
) -> Operation {
    match include_worktrees {
        Some(include) => answer::answering(
            id,
            &format!(
                "{} {}",
                choice.label(),
                serde_json::json!({ "includeWorktrees": include })
            ),
        ),
        None => operation(id, choice.label()),
    }
}

/// The operation an Allow on a card with picks names to the input gate: the
/// choice as shown, then the card's picks digest and the ids picked in
/// every list, so the press authorizes exactly the picks it sends.
pub fn picked_operation(
    id: &str,
    choice: &str,
    picks: &CardPicks,
    picked: &Selections,
) -> Operation {
    let sent = serde_json::json!({
        "picksDigest": picks.digest,
        "selections": crate::wire::card_picks::selections(&picks.sections, picked),
    });
    answer::answering(id, &format!("{choice} {sent}"))
}

pub use crate::wire::consent::NO_CHOICE;
/// What remains of a card that went away before the choice was sent.
pub const GONE: &str = "This approval is gone.";

/// What the dialog says when the card requests text it cannot take.
pub const UNSUPPORTED: &str = UNSUPPORTED_INPUT;

/// The answer to send without new input: reuse the first bytes for this
/// round and choice, including an answer that was already sealed.
pub fn request(
    card: &Card,
    choice: &str,
    kept: &AnswerRequests,
) -> Result<Arc<AnswerRequest>, String> {
    match kept.get(card, choice) {
        Some(request) => Ok(request),
        None => AnswerRequest::new(card, choice, Vec::new()).map(Arc::new),
    }
}

/// The answer to a card with picks: the one kept for this round, choice
/// and these picks, or a new one carrying them. A decline carries none.
pub fn picked_request(
    card: &Card,
    choice: &str,
    picked: &Selections,
    kept: &AnswerRequests,
) -> Result<Arc<AnswerRequest>, String> {
    match kept.picked(card, choice, picked) {
        Some(request) => Ok(request),
        None => AnswerRequest::picked(card, choice, picked).map(Arc::new),
    }
}

/// What a reply to a card's answer does to the waiting list and dialog.
pub struct Outcome {
    /// A reply settled the sent round; remove that round from the list and
    /// forget its kept requests, without removing a newer round.
    pub settled: bool,
    /// What the dialog sees: a taken answer closes it, an ended card leaves
    /// the explanation, and a lost reply leaves the error and the choices.
    pub dialog: Result<(), Refused>,
}

/// Interprets a Cingulate reply. Without one, keep the sent bytes and show
/// the error; nothing is sent until the person answers again.
pub fn outcome(result: Result<Answered, String>) -> Outcome {
    Outcome {
        settled: result.is_ok(),
        dialog: match result {
            Ok(Answered::Taken) => Ok(()),
            Ok(Answered::Closed(reason)) => Err(Refused {
                closed: true,
                answered: true,
                ..Refused::new(reason)
            }),
            Err(reason) => Err(Refused {
                answered: true,
                ..Refused::new(reason)
            }),
        },
    }
}

/// Removes a settled ordinary round and its kept answers, leaving a newer
/// round or a replacement permission review alone.
pub fn settle(approvals: &mut Approvals, kept: &mut AnswerRequests, id: &str, round: u64) {
    if approvals
        .cards
        .get(id)
        .is_some_and(|card| card.round == round && !card.is_grant())
    {
        approvals.forget(id);
    }
    kept.remove(id, round);
}

/* ------------------------------- who asks, the headline, where to answer */

/// The words for who asks when nothing names them: no Alfonso the app
/// knows and no module.
pub const NO_ASKER: &str = "Approval needed";

/// Who asks for an approval, in the words the dialog's head, the Approvals
/// list row and the notification all use, so the three read the same.
/// Prefer the name the app knows. Only a card with an agent id can
/// supply a missing name from its subject. A card a
/// worker files reads "One of Maple's workers". A card no Alfonso asks
/// names its module by the plain name the person knows it by
/// ("Automations"). The paired computer whose list holds the card
/// (`computer`, by the name the app shows for it) stands behind the name
/// where the card waits on that computer alone: "Maple on Test VM",
/// "Automations on Test VM". None when nothing names
/// who asks; a caller then says [`NO_ASKER`], never a stand-in such as "No
/// Alfonso" or a module's internal id.
pub fn who_asks(
    card: Option<&Card>,
    alfonso: Option<&str>,
    computer: Option<&str>,
) -> Option<String> {
    if let Some((_, service)) = card.and_then(Card::grant_text) {
        return service.map(str::to_owned);
    }
    // The Fonso in view did not ask for a settings change on this computer.
    if let Some(card) =
        card.filter(|c| c.kind == crate::settings_card_approval::KIND && c.agent.is_none())
    {
        return Some(match named_computer(card, computer) {
            Some(computer) => format!("Settings on {computer}"),
            None if card.requester.trim().is_empty() => return None,
            None => card.requester.clone(),
        });
    }
    // The vault's own fleet request names no Fonso: its module asks, and no
    // head or name the card's subject hints at stands in for one. Its
    // Computer row names the computer.
    if let Some(card) = card.filter(|card| crate::fleet_secret_card::names_no_fonso(card)) {
        return Some(card.requester.clone()).filter(|requester| !requester.trim().is_empty());
    }
    let alfonso = alfonso
        .filter(|name| !name.trim().is_empty())
        .or_else(|| card.filter(|c| c.agent.is_some())?.subject.as_deref())
        .filter(|name| !name.trim().is_empty());
    if let Some(name) = alfonso {
        let who = if card.is_some_and(|c| c.via_worker) {
            format!("One of {name}’s workers")
        } else {
            name.to_owned()
        };
        // What it asks for happens on that computer, such as a command's run.
        let there = computer.filter(|_| card.is_some_and(|card| !card.every_computer));
        return Some(match there {
            Some(computer) => format!("{who} on {computer}"),
            None => who,
        });
    }
    let card = card.filter(|c| !c.requester.trim().is_empty())?;
    Some(match named_computer(card, computer) {
        Some(computer) => format!("{} on {computer}", card.requester),
        None => card.requester.clone(),
    })
}

/// The most lines a prompt may take, at the headline's size and the
/// dialog's width, and still be an approval's headline.
pub const HEADLINE_LINES: usize = 2;

/// A compact name for the command, using the same readable tokens the card
/// draws (including named control characters rather than invisible ones).
pub fn spoken_command(details: &crate::wire::consent::sandbox_escape::SandboxEscape) -> String {
    let command = details
        .command
        .iter()
        .map(|line| {
            line.0
                .iter()
                .map(|token| token.text.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut characters = command.chars();
    let mut excerpt: String = characters.by_ref().take(600).collect();
    if characters.next().is_some() {
        excerpt.push_str(" and more, read it in the card");
    }
    excerpt
}

/// The big line at the top of an approval, and the paragraph under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Headline<'a> {
    pub headline: &'a str,
    /// The prompt, in body text under the headline, when the card's title
    /// took the headline.
    pub body: Option<&'a str>,
}

/// A prompt that contains a line break or exceeds [`HEADLINE_LINES`]
/// goes under the title, but only when the card has a distinct title. So
/// does one that only explains what the title asks: "Allow access to
/// Editor?" over "Covers reading and acting inside this app." Where both
/// ask, the prompt alone is the headline, or the card would ask twice.
/// Otherwise the prompt stays in the headline, however long it is.
pub fn headline<'a>(card: &'a Card, lines: impl FnOnce(&str) -> usize) -> Headline<'a> {
    if let Some((title, _)) = card.grant_text() {
        return Headline {
            headline: title,
            body: None,
        };
    }
    let prompt = prompt(card).trim();
    let title = card.title.trim();
    if prompt.is_empty() {
        return Headline {
            headline: title,
            body: None,
        };
    }
    let long = || prompt.contains(['\n', '\r']) || lines(prompt) > HEADLINE_LINES;
    let explains = title.ends_with('?') && !prompt.ends_with('?');
    // On a budget card the title distinguishes a single step from a run.
    // That scope must remain visible even if the question fits on two lines.
    let budget = card
        .spend_scope
        .as_ref()
        .is_some_and(|scope| matches!(scope.kind, crate::wire::consent::Spending::Limit(_)));
    if !title.is_empty() && title != prompt && (budget || explains || long()) {
        Headline {
            headline: title,
            body: Some(prompt),
        }
    } else {
        Headline {
            headline: prompt,
            body: None,
        }
    }
}

/// Whether `headline` already names `target`, so that the line under it
/// needn't. Only the whole name counts: "example.com" isn't named by
/// "shop.example.com" or "example.com.evil.test".
pub fn names_target(headline: &str, target: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | ':' | '@');
    !target.is_empty()
        && headline.match_indices(target).any(|(at, _)| {
            let before = headline[..at].chars().next_back();
            let mut after = headline[at + target.len()..].chars();
            let ends = match after.next() {
                // A full stop ends a sentence, or goes on with a longer name.
                Some('.') => !after.next().is_some_and(char::is_alphanumeric),
                Some(c) => !part(c),
                None => true,
            };
            ends && !before.is_some_and(|c| part(c) || c == '.')
        })
}

pub use crate::wire::consent::ON_YOUR_PHONE;
/// What such a card's row in the Approvals list says in place of the time
/// left.
pub const ON_YOUR_PHONE_ROW: &str = "On your phone";

/// Whether only the person's phone can allow `card` for now, and if so
/// whether it can still be declined from here (`Some(true)`). A settings
/// plan is approved with a signature, which this app makes only where
/// `settings_here` says it can: on this computer's own list, for a plan it
/// shows in full ([`crate::settings_card_approval`]). Allowing a vault
/// recovery passkey card means the phone making the recovery file first, so
/// an Allow from here would record consent with no file behind it; its
/// Decline is the ordinary choice-only answer Cingulate takes from this app.
/// Making the file here one day would first have to compare the computer that
/// the card's statement names with the one whose connection brought the card:
/// the passkey's value is made from that name, so a card in another
/// computer's name would get the value that opens that computer's file. A
/// permission of a kind this app doesn't answer can't be declined from here
/// either ([`Card::grant_on_phone_only`]).
pub fn phone_only(card: &Card, settings_here: bool) -> Option<bool> {
    match card.kind.as_str() {
        crate::settings_card_approval::KIND if settings_here => None,
        "config_plan" | crate::wire::consent::RECOVERY_PASSKEY_KIND => Some(true),
        _ if card.grant_on_phone_only() => Some(false),
        _ => None,
    }
}

/// The kind of card that asks the person to change a system setting
/// themselves, such as a folder permission, and takes no answer.
pub const SETTINGS_STEP_KIND: &str = "macos_permission";
/// The button on such a card that opens the settings page its steps name.
pub const OPEN_SYSTEM_SETTINGS: &str = "Open System Settings\u{2026}";

/// The steps a card with nothing to answer asks the person to take, in its
/// module's words, such as "Open System Settings, Privacy & Security, Files
/// and Folders"; none on every other card.
pub fn settings_steps(card: &Card) -> Option<&str> {
    (card.kind == SETTINGS_STEP_KIND)
        .then_some(card.steps.as_deref())
        .flatten()
        .map(str::trim)
        .filter(|steps| !steps.is_empty())
}

/* ------------------------------------------------ another computer's cards */

/// The words for a paired computer whose name the app hasn't read yet.
pub const ANOTHER_COMPUTER: &str = "another computer";

/// The computer named with a card: `computer`, the paired computer whose
/// list holds the card, by the name the app shows for it. None for this
/// computer's cards (`computer` none), for a card an agent asks, where the
/// name stands behind the agent's ([`who_asks`]), and for a card whose Allow changes every
/// computer rather than the one that lists it.
pub fn named_computer<'a>(card: &Card, computer: Option<&'a str>) -> Option<&'a str> {
    computer.filter(|_| card.agent.is_none() && !card.every_computer)
}

/// The line a paired computer's card keeps once that computer refused to
/// let this app allow it: the person can allow it on their phone, or on the
/// computer itself.
pub fn approve_elsewhere(computer: &str) -> String {
    format!("Approve this on your phone or on {computer}.")
}

/// Whether a paired computer turned an answer down because allowing its
/// card needs proof this app can't give over the pairing: the person's own
/// check (`elicitation_presence_required`), on a card that didn't say it
/// needs one, or, for an older command card, a phone's release build
/// (`peer_build_not_production`). Nothing was recorded and the card still
/// waits; it can still be declined from here.
pub fn needs_proof_there(delivery: &AnswerDelivery) -> bool {
    match delivery {
        AnswerDelivery::CommandNotHere => true,
        AnswerDelivery::NotTaken(reason) => reason == PRESENCE_REQUIRED,
        _ => false,
    }
}

/// Whether Allow (or Run once) stays off `card`, which only the person's
/// phone or the computer itself can then allow, and the card says so. That
/// is a paired computer's card (`paired`) that says it needs the person's
/// check, from the start, since that computer can't take the check from
/// this app, or one whose computer already refused this app's Allow
/// (`held`) and that hasn't changed since. This computer's own cards are
/// never held back: Allow here runs this computer's own check.
pub fn withholds_allow(card: &Card, paired: bool, held: &HeldBack) -> bool {
    paired && !card.is_grant() && (card.require_presence == Some(true) || held.holds(card))
}

/// The paired computers' cards whose Allow from this app was refused for
/// want of that proof ([`needs_proof_there`]), each as it stood then. Allow
/// isn't offered on such a card again until the card changes: sent again,
/// it would only be refused again.
#[derive(Default)]
pub struct HeldBack {
    cards: BTreeMap<String, Card>,
}

impl HeldBack {
    /// Holds Allow back on `card` as it stands now.
    pub fn hold(&mut self, card: Card) {
        if !card.is_grant() {
            self.cards.insert(card.id.clone(), card);
        }
    }

    /// Whether Allow is held back on `card`: it is still the card as it
    /// stood when its computer refused.
    pub fn holds(&self, card: &Card) -> bool {
        self.cards.get(&card.id) == Some(card)
    }

    /// Whether anything is held back, so a caller can skip the work below.
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    /// Forgets each card that changed since, or no longer waits in `cards`.
    /// Returns whether any was forgotten.
    pub fn retain_pending(&mut self, cards: &BTreeMap<String, Card>) -> bool {
        let before = self.cards.len();
        self.cards
            .retain(|id, held| cards.get(id).is_some_and(|now| now == held));
        self.cards.len() != before
    }
}

pub mod permission;
#[cfg(test)]
mod tests;
