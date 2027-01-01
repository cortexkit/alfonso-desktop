//! Ordered, window-independent content for an opened approval.

use std::borrow::Cow;

use crate::fleet_secret_card;
use crate::model::{Ask, AskOption, Secret, left_phrase};
use crate::panes::computer_check;
use crate::panes::lasting::Under;
use crate::vault_view::{ItemView, VaultKind, VaultView, duration_label};
use crate::wire::consent::served_time::Clock;
use crate::wire::consent::{AuthorText, Card, Comparison, DryRun, Preview, Source};
use crate::wire::settings::ChangedField;
use crate::wire::vault_answer::{NO_SHARED_DURATION, Stopped};
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::{SecretUse, VaultCard};

use super::flow_keys::{self, CheckedFlowKeys};
use super::{CAPABILITIES_CAPTION, CHANGES_CAPTION, ComparisonLine, UNSUPPORTED, grants, picks};

pub const YOUR_ANSWER: &str = "Your answer";
pub const HOW_LONG: &str = "How long";
pub const DETAILS: &str = "Details";
pub const DRY_RUN: &str = "Dry run";
pub const NOT_ANSWERED: &str = "The request wasn’t answered. Try again.";
pub const SENDING: &str = "Sending your answer…";
/// Why a secret-use card asks for nothing the Fonso will see: for keys, for
/// saved logins, and where a card has both or a use this app doesn't know.
const KEY_UNSEEN: &str =
    "The Fonso never sees the secret. The computer adds it to the Fonso’s requests.";
const LOGIN_UNSEEN: &str =
    "The Fonso never sees the password. The computer types it into the sign-in form.";
/// The same for a saved login whose yes also covers pressing the website's
/// sign-in button.
const SIGN_IN_UNSEEN: &str = "The Fonso never sees the password. The computer types it into the \
                              sign-in form and presses the sign-in button.";
const SECRETS_UNSEEN: &str = "The Fonso never sees these secrets.";
pub const EXPLANATION_PREVIEW_LINES: usize = 4;

#[derive(Default)]
pub struct Folds {
    /// None uses the card's default: open on a card with nothing to answer.
    pub details: Option<bool>,
    pub dry_run: bool,
    pub source: bool,
    pub explanation: bool,
    /// Whether all of an ordinary card's dry run shows, rather than its
    /// first lines.
    pub dry_run_all: bool,
    /// The changes of a settings plan, by their place in it, that show what
    /// the module's settings file holds beside the words for it.
    pub exact_settings: std::collections::BTreeSet<usize>,
}

pub struct State<'a, 'controls> {
    /// The time on the computer whose list holds the card: every end the
    /// card and its requests name is on that clock.
    pub now: i64,
    /// That clock, for the one time given in this computer's: the end of
    /// the ask ([`Ask::expires`]).
    pub clock: Clock,
    pub folds: &'controls Folds,
    pub vault: &'controls grants::VaultChoices,
    pub vault_stop: Option<&'controls Stopped>,
    pub hide_decline: bool,
    pub armed: Option<usize>,
    pub sending: Option<usize>,
    pub can_act: bool,
    pub danger_open: bool,
    pub secret_field: bool,
    pub notice: Option<Notice<'a>>,
    /// The paired computer whose list holds the card, by the name the app
    /// shows for it; none for this computer's cards.
    pub computer: Option<&'a str>,
    /// Whether the window may offer to connect what the card needs on this
    /// computer: only an opening made for this computer's own card, whose
    /// card is still listed here, does.
    pub connect_here: bool,
    /// Whether this computer can approve the settings plan shown, or could
    /// once it is set up for that.
    pub settings_here: bool,
    /// What the person picked on a card with picks.
    pub picks: Option<&'controls picks::Chosen>,
    /// An automation install's key uses, once the window checked them
    /// against the route that holds the card. Used only while it is bound
    /// to the very card shown.
    pub flow_keys: Option<&'a CheckedFlowKeys>,
    /// Measure at the headline size and the sheet's fixed reference width.
    /// Resizing the dialog must not switch which text is the headline.
    pub headline_lines: &'controls dyn Fn(&str) -> usize,
}

pub enum Notice<'a> {
    NotAnswered,
    Uncertain,
    /// A validation message, a vault step, or an explanation of a closed card.
    Other(&'a str),
    /// Where the card can be allowed instead, when it can't be allowed
    /// here: guidance, not a failure.
    Guidance(&'a str),
    /// The same as the card's main message, where nothing but a Decline
    /// stands beside it.
    Elsewhere(&'a str),
}

impl<'a> Notice<'a> {
    pub fn words(&self) -> &'a str {
        match self {
            Self::NotAnswered => NOT_ANSWERED,
            Self::Uncertain => SENDING,
            Self::Other(words) | Self::Guidance(words) | Self::Elsewhere(words) => words,
        }
    }
}

pub struct Sheet<'a> {
    pub asker: String,
    pub deadline: Option<(String, bool)>,
    pub question: Question<'a>,
    pub sections: Vec<Section<'a>>,
    pub details: Option<Details<'a>>,
    pub foot: Foot<'a>,
}

pub struct Question<'a> {
    pub title: Option<&'a str>,
    pub prompt: &'a str,
    /// The card's prompt in body text under the headline, when it is too
    /// long to be the headline and the card's title took its place.
    pub body: Option<&'a str>,
    pub target: Option<(Cow<'a, str>, Option<&'a str>)>,
    pub module: Option<String>,
    pub explanation: Option<&'static str>,
    pub extra: Option<&'a str>,
    /// A quiet line right under `extra`, before any warning.
    pub quiet: Option<&'a str>,
    pub warnings: &'a [String],
}

pub enum Section<'a> {
    Comparison {
        caption: &'static str,
        rows: Vec<ComparisonLine>,
        note: Option<&'a str>,
        otherwise: String,
    },
    Capabilities(&'static str, &'a [(String, String)]),
    Text {
        caption: &'a str,
        text: &'a str,
        fold: Option<TextFold>,
    },
    /// What the card will send, whole, under its producer's label.
    Preview {
        caption: &'a str,
        text: &'a str,
    },
    Unreadable(&'a str),
    Request {
        caption: Option<String>,
        index: usize,
        item: &'a ItemView,
        expired: bool,
        switch: Option<bool>,
    },
    /// What an automation install asks to use its keys for: every use, in
    /// the card's order, under one caption, each drawn as a request is.
    KeyAccess {
        caption: &'static str,
        uses: Vec<KeyUse<'a>>,
    },
    /// The services the install needs connected, each a row with what it
    /// needs and a button to connect it.
    Connect(Vec<crate::connect::Need>),
    /// What a trial run of an ordinary card's action found, under its
    /// caption before the answers, as the phone shows it, folded after its
    /// first lines like the author's explanation. A flow or package card
    /// folds its dry run inside Details instead.
    DryRun {
        caption: &'static str,
        content: &'a DryRun,
        fold: TextFold,
    },
    /// The lists the card asks the person to choose from before allowing.
    Picks(picks::Shown<'a>),
    /// Each setting a settings plan changes, with its value before and
    /// after, drawn as the app draws a settings file change, and above them
    /// what else the plan asks for.
    Settings(
        &'a [ChangedField],
        /// What the card says of each of them in words.
        &'a [crate::settings_card_approval::Said],
        Option<&'a crate::settings_card_approval::Plan>,
    ),
}

pub struct TextFold {
    pub limit: Option<usize>,
    pub label: &'static str,
}

/// One use in [`Section::KeyAccess`], at its place among the card's
/// entries, judged by its own deadline.
pub struct KeyUse<'a> {
    pub index: usize,
    pub item: &'a ItemView,
    pub expired: bool,
}

pub struct Details<'a> {
    pub open: bool,
    /// What the answer turns on: every fact of the card but those in `facts`,
    /// the command it is about first. They stand in sight above the fold.
    pub in_sight: Vec<&'a (String, String)>,
    /// The facts that only name the card's version or a moment, under the
    /// fold.
    pub facts: Vec<&'a (String, String)>,
    pub target: Option<(&'a str, Option<&'a str>)>,
    pub module: Option<String>,
    /// What the card will send, shown whole: a card laid out in sections
    /// keeps it here, as the phone does, rather than above its answers.
    pub preview: Option<&'a Preview>,
    pub dry_run: Option<Disclosure<'a, DryRun>>,
    pub source: Option<Disclosure<'a, Source>>,
}

impl Details<'_> {
    fn names_target(&self, target: &str) -> bool {
        self.in_sight
            .iter()
            .chain(self.facts.iter().filter(|_| self.open))
            .any(|fact| fact_value(fact) == target)
    }
}

pub struct Disclosure<'a, T> {
    pub open: bool,
    pub label: String,
    pub content: &'a T,
}

#[derive(Default)]
pub struct Foot<'a> {
    pub field: Option<&'a str>,
    pub durations: Vec<DurationChip>,
    /// Whether the box for the workers is ticked, while the durations show
    /// and the one picked has it.
    pub workers: Option<bool>,
    pub no_duration: bool,
    pub notice: Option<Notice<'a>>,
    pub retry: Option<&'static str>,
    pub ordinary: Vec<Choice<'a>>,
    pub answer_note: Option<&'static str>,
    pub no_answer: Option<Cow<'a, str>>,
    pub danger: Option<Danger<'a>>,
}

pub struct DurationChip {
    pub duration: Duration,
    pub label: &'static str,
    pub picked: bool,
}

pub struct Choice<'a> {
    pub index: usize,
    pub option: &'a AskOption,
    pub effect: Effect,
    pub state: ChoiceState,
    /// Starts with the owner's label. A paired card can offer setup or
    /// approval in its place once the window knows which is available.
    pub label: Cow<'a, str>,
    /// Marks choices that run this computer's check. For a paired card
    /// the window sets this together with the button's final action.
    pub check: Option<&'static str>,
    /// Why the choice waits, in place of its detail: an Allow on a card whose
    /// lists still need a pick.
    pub wait: Option<String>,
    /// The choice waits until the end of the card was in sight. The window
    /// sets it, which knows how far the card is scrolled.
    pub unread: bool,
    /// What stands under the label of an answer that gives a lasting
    /// permission on several computers, in place of its detail: what gets
    /// signed, or why it can't be. The window sets it.
    pub lasting: Option<Under>,
}

pub enum Effect {
    Grant,
    Decline,
    Other,
}

pub enum ChoiceState {
    Ready,
    Readied,
    Sending,
    Quiet,
}

pub struct Danger<'a> {
    pub open: bool,
    pub choices: Vec<Choice<'a>>,
}

/// The card received from the watch supplies its fields; the ask supplies names and
/// vault statements already read into the shared model. A retained ask can
/// still be shown if it outlives the pending card in the watch.
pub fn show<'a>(
    card: Option<&'a Card>,
    ask: &'a Ask,
    name: Option<&str>,
    s: State<'a, '_>,
) -> Sheet<'a> {
    let structured =
        card.is_some_and(|card| matches!(card.kind.as_str(), "flow_install" | "package"));
    let vault = ask.vault.as_ref();
    let mut problem = vault.and_then(|vault| vault.problem.as_deref());
    if card.is_some_and(Card::unreadable_spend) {
        problem = Some("This app couldn’t read the spending request. You can still decline.");
    }
    if problem.is_none() && ask.secret == Some(Secret::Unsupported) {
        problem = Some(UNSUPPORTED);
    }
    // Lists this app can't use leave the card to decline.
    if problem.is_none() && card.is_some_and(|c| matches!(c.picks, Some(Err(_)))) {
        problem = Some(UNSUPPORTED);
    }
    let unknown_kind_or_effect = card.is_some_and(|card| !card.known_kind_and_effects());
    if unknown_kind_or_effect {
        problem = Some(crate::wire::vault_cards::UNREADABLE);
    }
    // Key uses checked against the route that holds this very card, while
    // every ordinary secret among them still has its request's words.
    let checked = s
        .flow_keys
        .filter(|keys| card.is_some_and(|card| keys.binds(card)))
        .and_then(|keys| Some((keys, key_uses(keys, vault, s.now)?)));
    // An install whose permissions hold on all computers isn't one the vault's
    // own reading of the card approves: this computer signs it. The checked
    // uses then show in place of that reading's notice. A problem of the spend, the
    // picks or the secret, or a vault reading other than the card's own,
    // keeps its notice.
    let fleet_only = checked.as_ref().is_some_and(|(keys, _)| {
        keys.review().is_signed()
            && !card.is_some_and(Card::unreadable_spend)
            && ask.secret != Some(Secret::Unsupported)
            && !card.is_some_and(|c| matches!(c.picks, Some(Err(_))))
            && matches!(
                (card.and_then(|c| c.vault.as_ref()), problem),
                (Some(Err(why)), Some(problem)) if why == problem
            )
    });
    let shown_problem = problem.filter(|_| !fleet_only);
    let (listed, key_uses) = match checked.filter(|_| shown_problem.is_none()) {
        Some((keys, uses)) => (Some(keys), Some(uses)),
        None => (None, None),
    };
    let card_picks = card.and_then(|c| c.picks.as_ref()?.as_ref().ok());
    // A fleet card shows only its validated actions: its one Decline, and
    // Allow only where a checked route offers it. Without a usable Decline
    // it takes no answer here, and says only that.
    let route = if s.computer.is_some() {
        fleet_secret_card::Route::Paired
    } else {
        fleet_secret_card::Route::Local
    };
    let fleet = card.filter(|c| c.fleet.is_some());
    let fleet_allows = fleet.is_some_and(|c| fleet_secret_card::offers_allow(c, route));
    let fleet_declines = fleet.is_some_and(|c| fleet_secret_card::declines_with(c, "decline"));
    let no_action = fleet.is_some() && !fleet_declines;
    let fresh = picks::Chosen::default();
    // What the person picked, while it was picked on the lists the card has
    // now; the dialog takes newer lists on its next poll.
    let chosen = s
        .picks
        .filter(|chosen| card_picks.is_some_and(|now| chosen.digest() == Some(now.digest.as_str())))
        .unwrap_or(&fresh);
    let waits = card_picks.and_then(|now| {
        let mut seen = chosen.clone();
        seen.take(Some(now));
        seen.waits()
    });
    // Paired cards get their badge when the app knows whether the row
    // offers approval or still offers set-up.
    let runs_check = |index: usize| {
        s.computer.is_none()
            && card.is_some_and(|c| c.options.get(index).is_some_and(|o| c.runs_check(o)))
    };
    // A card only the phone can answer offers no answer that would fail
    // here: at most its Decline, where a decline from here is allowed.
    let phone = card.and_then(|card| super::phone_only(card, s.settings_here));
    let all_expired = vault.is_some_and(|vault| grants::VaultChoices::all_expired(vault, s.now));
    let kept = matches!(
        s.vault_stop,
        Some(Stopped::Unconfirmed | Stopped::Unanswered(_))
    );
    let caption = card.filter(|_| structured || matches!(ask.secret, Some(Secret::Field { .. })));
    let header = vault.and_then(|v| v.header.as_deref());
    // A card with lists asks its title; its prompt says what it is
    // beneath, as on the phone. A vault statement's own header says who
    // wants what instead.
    let lead = card
        .filter(|_| header.is_none() && card_picks.is_none())
        .map(|c| super::headline(c, s.headline_lines));
    let prompt = header.unwrap_or(match (card, lead) {
        (_, Some(lead)) => lead.headline,
        (Some(c), None) => c.title.as_str(),
        (None, None) => ask.q.as_str(),
    });
    let body = lead.and_then(|lead| lead.body);
    let picks_prompt = card
        .filter(|c| card_picks.is_some() && !c.prompt.trim().is_empty() && c.prompt != c.title)
        .map(super::prompt);
    let module = card
        .filter(|c| {
            c.agent.is_some() && !c.requester.is_empty() && !fleet_secret_card::names_no_fonso(c)
        })
        .map(|c| format!("From {}", c.requester));
    let target = card.and_then(|c| {
        let label = c.target.as_deref()?;
        let repeated = c.kind == crate::settings_card_approval::KIND
            && c.agent.is_none()
            && c.target_kind.as_deref() == Some(crate::settings_card_approval::KIND)
            && label == c.requester;
        (!repeated).then_some((label, c.target_kind.as_deref()))
    });
    let mut sections = Vec::new();
    // A flow's statements that name a provider to connect, rather than a
    // stored secret, show as the Connect section's rows, not as requests. A
    // card whose every statement is one reads as a flow with no vault
    // request does: no request blocks, no paragraph about
    // secrets, and its Details. Only an opening of this computer's own
    // card connects what it needs: a paired computer's card needs its keys
    // there, so its statements stay among its requests.
    let needs = card
        .filter(|_| s.connect_here && s.computer.is_none())
        .map(crate::connect::card_needs)
        .unwrap_or_default();
    let connect_ids = if needs.is_empty() {
        Vec::new()
    } else {
        connect_request_ids(card)
    };
    // Checked key uses show once, in their own section, never again as
    // requests.
    let use_ids: Vec<&str> = key_uses
        .iter()
        .flatten()
        .map(|one| one.item)
        .map(|item| item.request_id.as_str())
        .collect();
    let all_connect = vault.is_some_and(|v| {
        v.kind == VaultKind::Flow
            && !v.items.is_empty()
            && v.items
                .iter()
                .all(|item| connect_ids.contains(&item.request_id.as_str()))
    });
    let mut needs = Some(needs).filter(|needs| !needs.is_empty());
    if let Some(problem) = shown_problem {
        // Its "can still be declined" would be wrong on a card that takes
        // no answer here.
        if !no_action {
            sections.push(Section::Unreadable(problem));
        }
    } else {
        // An install's key uses come first, with what it still needs
        // connected right under them.
        if let Some(uses) = key_uses {
            sections.push(Section::KeyAccess {
                caption: flow_keys::KEY_ACCESS,
                uses,
            });
            sections.extend(needs.take().map(Section::Connect));
        }
        if structured && let Some(compared) = &ask.laid_out.comparison {
            sections.push(comparison(compared));
        }
        // A settings plan shows what it asks for, and each setting it changes
        // from its value now to the new one, before anything else it says.
        sections.extend(
            card.and_then(|c| Some((c.settings.as_deref()?, &*c.setting_words, c.plan.as_deref())))
                .filter(|(fields, _, plan)| {
                    !fields.is_empty() || plan.is_some_and(|plan| !plan.parts().is_empty())
                })
                .map(|(fields, said, plan)| Section::Settings(fields, said, plan)),
        );
        // Flow cards with a vault request or key uses place capabilities
        // before their author's prose. Other flows place an unstructured
        // change first.
        let flow_vault =
            listed.is_some() || (vault.is_some_and(|v| v.kind == VaultKind::Flow) && !all_connect);
        let changes = card.and_then(|c| c.changes.as_ref());
        if structured && !flow_vault && ask.laid_out.comparison.is_none() {
            sections.extend(changes.map(|words| author(words, false, false)));
        }
        if structured && !ask.laid_out.capabilities.is_empty() {
            sections.push(Section::Capabilities(
                CAPABILITIES_CAPTION,
                &ask.laid_out.capabilities,
            ));
        }
        if let Some(now) = card_picks {
            sections.push(Section::Picks(picks::show(now, chosen)));
        }
        sections.extend(needs.take().map(Section::Connect));
        if (!structured || flow_vault) && ask.laid_out.comparison.is_none() {
            sections.extend(changes.map(|words| author(words, false, false)));
        }
        // Every card's own explanation folds after its first lines, as a
        // flow's always has.
        sections.extend(
            card.and_then(|c| c.explanation.as_ref())
                .map(|words| author(words, true, s.folds.explanation)),
        );
        // A card laid out in sections shows its preview whole in Details,
        // and folds its dry run there; an ordinary card shows both here,
        // in the phone's order: what it will send whole, as that is what an
        // answer allows, and its dry run folded after its first lines.
        if !structured {
            sections.extend(
                card.and_then(|c| c.preview.as_ref())
                    .map(|sent| Section::Preview {
                        caption: &sent.label,
                        text: &sent.text,
                    }),
            );
            sections.extend(
                card.and_then(|c| c.dry_run.as_ref())
                    .map(|content| Section::DryRun {
                        caption: DRY_RUN,
                        content,
                        fold: fold(s.folds.dry_run_all),
                    }),
            );
        }
        if let Some(vault) = vault {
            let requests: Vec<_> = vault
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    let id = item.request_id.as_str();
                    !connect_ids.contains(&id) && !use_ids.contains(&id)
                })
                .collect();
            let count = requests.len();
            for (at, (index, item)) in requests.into_iter().enumerate() {
                let expired = item.expires_at <= s.now;
                let switch = grants::VaultChoices::has_switches(Some(vault))
                    .then(|| !expired && s.vault.included.contains(&item.request_id));
                sections.push(Section::Request {
                    caption: (count > 1).then(|| format!("Request {} of {count}", at + 1)),
                    index,
                    item,
                    expired,
                    switch,
                });
            }
        }
    }
    let details = if shown_problem.is_none() {
        details(
            card.filter(|_| structured).and_then(|c| c.dry_run.as_ref()),
            card.filter(|_| structured).and_then(|c| c.preview.as_ref()),
            card.and_then(|c| c.source.as_ref()),
            ask,
            s.folds,
            target.filter(|_| structured),
            module.clone().filter(|_| structured),
        )
    } else {
        None
    };

    let fleet_hides_durations = fleet.is_some() && !fleet_allows;
    let program_input =
        vault.is_some_and(|vault| vault.items.iter().any(|item| item.program_input.is_some()));
    let media_quote = card.and_then(super::media::scope).is_some();
    let media_decline = |label: &str| media_quote && label == "Don't allow";
    let durations = if !program_input
        && vault.is_some_and(grants::VaultChoices::shows_durations)
        && !all_expired
        && !fleet_hides_durations
        && phone.is_none()
    {
        let picked = s.vault.picked_at(vault, s.now);
        s.vault
            .shared_at(vault, s.now)
            .into_iter()
            .map(|duration| DurationChip {
                duration,
                label: duration_label(duration),
                picked: picked == Some(duration),
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let no_duration = !program_input
        && vault.is_some_and(grants::VaultChoices::shows_durations)
        && !all_expired
        && !fleet_hides_durations
        && phone.is_none()
        && durations.is_empty();
    let choices = |danger| {
        super::choices(ask, danger, s.hide_decline)
            .filter(|(_, option)| !option.grant || (problem.is_none() && (!all_expired || kept)))
            .map(|(index, option)| Choice {
                index,
                option,
                effect: match card
                    .and_then(|c| c.options.get(index))
                    .map(|o| o.effect.as_str())
                {
                    Some("grant") => Effect::Grant,
                    Some("decline") => Effect::Decline,
                    Some(_) if option.grant => Effect::Grant,
                    Some(_) => Effect::Other,
                    None if option.grant => Effect::Grant,
                    None => Effect::Decline,
                },
                state: if s.sending == Some(index) {
                    ChoiceState::Sending
                } else if !s.can_act
                    || (option.grant && waits.is_some())
                    || option
                        .id
                        .as_deref()
                        .is_some_and(|id| card.is_some_and(|card| card.ambiguous_folder_option(id)))
                {
                    ChoiceState::Quiet
                } else if s.armed == Some(index) {
                    ChoiceState::Readied
                } else {
                    ChoiceState::Ready
                },
                label: Cow::Borrowed(if program_input && option.grant {
                    "Allow once"
                } else if program_input && option.id.as_deref() == Some("decline") {
                    PROGRAM_DECLINE
                } else if media_decline(&option.label) {
                    super::media::DECLINE
                } else {
                    option.label.as_str()
                }),
                check: runs_check(index).then(computer_check::badge),
                wait: waits.clone().filter(|_| option.grant),
                unread: false,
                lasting: None,
            })
            .filter(|choice| !unknown_kind_or_effect || matches!(choice.effect, Effect::Decline))
            .filter(|choice| {
                phone.is_none_or(|decline| decline && matches!(choice.effect, Effect::Decline))
            })
            .filter(|choice| {
                fleet.is_none_or(|card| {
                    card.options.get(choice.index).is_some_and(|option| {
                        match fleet_secret_card::Action::of(&option.id, &option.effect) {
                            Some(fleet_secret_card::Action::Allow) => fleet_allows,
                            Some(fleet_secret_card::Action::Decline) => fleet_declines,
                            None => false,
                        }
                    })
                })
            })
            .collect::<Vec<_>>()
    };
    let dangerous = choices(true);
    let notice = if no_action {
        Some(Notice::Other(super::NO_CHOICE))
    } else {
        s.notice
            .or_else(|| phone.map(|_| Notice::Guidance(super::ON_YOUR_PHONE)))
            .or_else(|| all_expired.then_some(Notice::Other(UNSUPPORTED)))
            .or_else(|| no_duration.then_some(Notice::Other(NO_SHARED_DURATION)))
    };
    let until = if vault.is_some_and(|v| v.kind == VaultKind::SecretUse) {
        vault.and_then(|v| {
            v.items
                .iter()
                .filter(|item| item.expires_at > s.now)
                .map(|item| item.expires_at)
                .min()
                .or(v.deadline_ms)
        })
    } else {
        ask.expires
            .map(|at| s.clock.their_time(at))
            .or_else(|| vault.and_then(|v| v.deadline_ms))
    };
    Sheet {
        asker: asker(card, name, s.computer),
        deadline: until.map(|until| {
            (
                left_phrase(until, s.now),
                until.saturating_sub(s.now) < 300_000,
            )
        }),
        question: Question {
            title: caption
                .map(|c| c.title.as_str())
                .filter(|title| *title != prompt && body.is_none()),
            prompt,
            body,
            target: target.filter(|_| !structured).and_then(|(label, kind)| {
                // Apple Mail sends on the computer that supplied this card,
                // which need not be the one running the requesting Fonso.
                let label = match s
                    .computer
                    .filter(|_| card.is_some_and(|c| c.apple_mail_send))
                {
                    Some(computer) => format!("{label} on {computer}").into(),
                    None => Cow::from(label),
                };
                // A visible row already gives the exact target. A bare HTTPS
                // name in the question also suffices, but it must name the
                // whole address, including any port or path.
                let named = super::names_target(prompt, &label)
                    || label.strip_prefix("https://").is_some_and(|address| {
                        super::names_target(prompt, address.strip_suffix('/').unwrap_or(address))
                    })
                    || details
                        .as_ref()
                        .is_some_and(|details| details.names_target(&label));
                // A service's line also holds its logo, by which a person knows
                // it before reading, so it stays.
                (!named || kind == Some("service")).then_some((label, kind))
            }),
            module: module.filter(|_| !structured),
            explanation: if listed.is_some() {
                Some(flow_keys::COVERS_ALL)
            } else {
                problem
                    .is_none()
                    .then(|| card.and_then(vault_explanation))
                    .flatten()
                    .filter(|_| !all_connect)
            },
            extra: listed.map(CheckedFlowKeys::version).or_else(|| {
                vault
                    .and_then(|v| v.flow_version.as_deref())
                    .filter(|_| !all_connect)
                    .or(picks_prompt)
            }),
            quiet: None,
            warnings: &ask.laid_out.warnings,
        },
        sections,
        details,
        foot: Foot {
            field: match &ask.secret {
                Some(Secret::Field { label, .. }) if s.secret_field => Some(label),
                _ => None,
            },
            workers: (!durations.is_empty())
                .then(|| s.vault.workers_at(vault, s.now))
                .flatten(),
            durations,
            no_duration,
            notice,
            retry: s
                .vault_stop
                .and_then(|stop| grants::retry_choice(stop, ask))
                .map(|(label, _)| label),
            ordinary: choices(false),
            answer_note: card.and_then(|card| card.plan.as_ref()?.answer_note),
            // Omit the silence rule when the person must answer by phone,
            // and on a card that takes no answer here, which says only that.
            no_answer: card
                .filter(|_| phone.is_none() && !no_action)
                .and_then(|card| card.no_answer.as_deref())
                .map(Cow::Borrowed)
                .or_else(|| {
                    ask.default
                        .as_deref()
                        .filter(|_| problem.is_none() && phone.is_none() && !no_action)
                        .filter(|_| {
                            !card.is_some_and(crate::settings_card_approval::waits_for_an_answer)
                        })
                        .map(|label| {
                            // Its button has words of its own, and this line
                            // names that button.
                            let label = if media_decline(label) {
                                super::media::DECLINE
                            } else if program_input && is_decline(ask, label) {
                                PROGRAM_DECLINE
                            } else {
                                label
                            };
                            Cow::Owned(format!("If you don’t answer: {label}"))
                        })
                }),
            danger: (!dangerous.is_empty()).then(|| Danger {
                open: s.danger_open,
                choices: if s.danger_open { dangerous } else { Vec::new() },
            }),
        },
    }
}

/// The answer that lets no program have the password.
const PROGRAM_DECLINE: &str = "Don’t allow";

/// Whether the choice with this label is the card's Decline.
fn is_decline(ask: &Ask, label: &str) -> bool {
    ask.options
        .iter()
        .any(|option| option.id.as_deref() == Some("decline") && option.label == label)
}

/// When the card names no one, the heading is just [`super::NO_ASKER`].
fn asker(card: Option<&Card>, name: Option<&str>, computer: Option<&str>) -> String {
    super::who_asks(card, name, computer).map_or_else(
        || super::NO_ASKER.into(),
        |who| {
            if card
                .is_some_and(|c| c.kind == crate::settings_card_approval::KIND && c.agent.is_none())
            {
                who
            } else {
                super::super::asker_line(&who, false)
            }
        },
    )
}

/// The request ids of a flow card's statements that name a provider to
/// connect.
fn connect_request_ids(card: Option<&Card>) -> Vec<&str> {
    match card.and_then(|card| card.vault.as_ref()) {
        Some(Ok(VaultCard::FlowSecrets { items, .. })) => items
            .iter()
            .filter(|item| item.decoded.connect.is_some())
            .map(|item| item.request_id.as_str())
            .collect(),
        _ => Vec::new(),
    }
}

/// Each checked use at its place among the card's entries. A saved key or
/// connection is worded by the check; an ordinary secret keeps the words the
/// vault's reader gave the same request at the same place. None when such a
/// request has no words, so nothing is listed in part.
fn key_uses<'a>(
    keys: &'a CheckedFlowKeys,
    vault: Option<&'a VaultView>,
    now: i64,
) -> Option<Vec<KeyUse<'a>>> {
    keys.review()
        .uses
        .iter()
        .enumerate()
        .map(|(index, one)| {
            let item = match one.item() {
                Some(item) => item,
                None => vault?
                    .items
                    .get(index)
                    .filter(|item| item.request_id == one.request_id)?,
            };
            Some(KeyUse {
                index,
                item,
                expired: one.is_expired_at(now),
            })
        })
        .collect()
}

/// How the secrets of these `uses` reach what they are for without the Fonso.
/// Nothing where a program on a computer takes one, whose card says what it
/// does with it.
fn unseen<'a>(uses: impl IntoIterator<Item = &'a SecretUse>) -> Option<&'static str> {
    let (mut keys, mut logins) = (true, true);
    for one in uses {
        match one {
            SecretUse::Local(_) => return None,
            SecretUse::ApiKey { .. } => logins = false,
            SecretUse::Login { .. } => keys = false,
            SecretUse::Other(_) => (keys, logins) = (false, false),
        }
    }
    Some(match (keys, logins) {
        (true, _) => KEY_UNSEEN,
        (_, true) => LOGIN_UNSEEN,
        _ => SECRETS_UNSEEN,
    })
}

fn vault_explanation(card: &Card) -> Option<&'static str> {
    match card.vault.as_ref()?.as_ref().ok()? {
        VaultCard::SecretUse { items } => unseen(items.iter().map(|item| &item.decoded.use_)),
        VaultCard::FleetSecretUse(fleet)
            if fleet.item.decoded.agent_id.is_some() && fleet.item.decoded.sign_in =>
        {
            Some(SIGN_IN_UNSEEN)
        }
        VaultCard::FleetSecretUse(fleet) if fleet.item.decoded.agent_id.is_some() => {
            unseen([&fleet.item.decoded.use_])
        }
        VaultCard::FlowSecrets { .. } => Some(
            "Allowing installs this version of the automation and lets it use every secret listed, until it’s uninstalled or its version changes. To refuse a secret, decline the install.",
        ),
        _ => None,
    }
}

fn comparison(compared: &Comparison) -> Section<'_> {
    Section::Comparison {
        caption: CHANGES_CAPTION,
        rows: compared.rows.iter().map(super::comparison_line).collect(),
        note: compared.note.as_deref(),
        otherwise: super::otherwise_same(&compared.against),
    }
}

fn author(words: &AuthorText, clamp: bool, open: bool) -> Section<'_> {
    Section::Text {
        caption: &words.label,
        text: &words.text,
        fold: clamp.then(|| fold(open)),
    }
}

/// How a block folded after its first lines folds: to
/// [`EXPLANATION_PREVIEW_LINES`] lines until the person asks for all of it.
fn fold(open: bool) -> TextFold {
    TextFold {
        limit: (!open).then_some(EXPLANATION_PREVIEW_LINES),
        label: if open { "Show less" } else { "Show all" },
    }
}

/// The label of the fact that is the command a card is about.
pub const COMMAND: &str = "Command";

/// A command shows control characters as codes; other facts show their text
/// as given. Use the same value to draw the row and to detect a repeated name.
pub fn fact_value((name, value): &(String, String)) -> Cow<'_, str> {
    if name == COMMAND {
        value
            .lines()
            .map(crate::visible_text::confirmation)
            .collect::<Vec<_>>()
            .join("\n")
            .into()
    } else {
        Cow::Borrowed(value)
    }
}

/// Whether a fact says nothing an answer turns on, only which version of
/// something the card is about, or when something was. What its value is
/// decides, as a module may put anything under any label.
fn only_names((label, value): &(String, String)) -> bool {
    let value = value.trim();
    let hash = value.len() >= 32 && value.bytes().all(|b| b.is_ascii_hexdigit());
    let version = label == "Version" && value.chars().all(|c| c.is_ascii_digit() || c == '.');
    let day = value.get(..10).is_some_and(|day| {
        day.bytes().enumerate().all(|(at, b)| match at {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
    });
    let moment = day
        && value
            .trim_end_matches("UTC")
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | '.' | '+' | ' ' | 'T' | 'Z'));
    hash || version || moment
}

/// Every card keeps its source folded in Details. Only a flow or package card
/// passes its dry run and preview here; an ordinary card shows both open
/// among the sections.
fn details<'a>(
    dry_run: Option<&'a DryRun>,
    preview: Option<&'a Preview>,
    source: Option<&'a Source>,
    ask: &'a Ask,
    folds: &Folds,
    target: Option<(&'a str, Option<&'a str>)>,
    module: Option<String>,
) -> Option<Details<'a>> {
    // A Fonso may leave its reason or what it expects empty: a heading with
    // nothing under it says nothing.
    let unsaid = |(label, value): &(String, String)| {
        label.starts_with("The Fonso ") && value.trim().is_empty()
    };
    let (facts, mut in_sight): (Vec<_>, Vec<_>) = super::facts(ask)
        .iter()
        .filter(|fact| !unsaid(fact))
        .partition(|fact| only_names(fact));
    // Stable, so the others keep the order the card gives them.
    in_sight.sort_by_key(|(label, _)| label != COMMAND);
    if facts.is_empty()
        && in_sight.is_empty()
        && preview.is_none()
        && dry_run.is_none()
        && source.is_none()
        && target.is_none()
        && module.is_none()
    {
        return None;
    }
    Some(Details {
        open: folds.details.unwrap_or(ask.options.is_empty()),
        in_sight,
        facts,
        target,
        module,
        preview,
        dry_run: dry_run.map(|content| Disclosure {
            open: folds.dry_run,
            label: DRY_RUN.into(),
            content,
        }),
        source: source.map(|content| Disclosure {
            open: folds.source,
            label: source_label(content.language.as_deref()),
            content,
        }),
    })
}

pub(crate) fn source_label(language: Option<&str>) -> String {
    match language {
        Some("typescript") => "Source (TypeScript)".into(),
        Some("javascript") => "Source (JavaScript)".into(),
        Some("python") => "Source (Python)".into(),
        Some("rust") => "Source (Rust)".into(),
        Some("swift") => "Source (Swift)".into(),
        Some("sh" | "shell" | "bash") => "Source (Shell)".into(),
        Some(language) => format!("Source ({language})"),
        None => "Source".into(),
    }
}

mod kept;
pub use kept::KeptFoot;
mod left_out;
pub use left_out::LeftOut;

#[cfg(test)]
mod calm_cards_tests;
#[cfg(test)]
mod fleet_reader_tests;
#[cfg(test)]
mod fleet_tests;
#[cfg(test)]
mod flow_keys_tests;
#[cfg(test)]
mod tests;
