//! The media rule dialog: who may act, what Done, Remove… and Undo stage,
//! how a rule keeps its id, place and start, and that nothing but the
//! media list's own change is ever taken back.

use serde_json::{Value, json};

use super::editor::{AMOUNT_NEEDED, AmountField, Done, ModeChoice, stale};
use super::record::Record;
use super::test_data::{self, People, WITH_START};
use super::{COLLIDES, Covers, MediaKind, PATH, RuleTarget, UNFAMILIAR};
use crate::panes::settings::state::SettingsState;
use crate::panes::spending::editors::{Editors, FINISH_ELSEWHERE, OPEN_ELSEWHERE, Refusal, Ticket};
use crate::panes::spending::{Scope, settings};
use crate::wire::settings::EditAction;

const A: u64 = 1;
const B: u64 = 2;
/// The clock when Done is pressed, a provisional start for a new one-off
/// amount.
const NOW: i64 = 1_767_500_000_000;
const SAVED_START: i64 = 1_767_340_800_000;

/// Makes ids as the app's id maker does, one new one each time.
struct Ids(u64);

impl Ids {
    fn next(&mut self) -> String {
        self.0 += 1;
        format!("desktop-test-{}", self.0)
    }
}

struct Case {
    state: SettingsState,
    editors: Editors<u64>,
    people: People,
    ids: Ids,
}

impl Case {
    fn new(media: Option<Value>) -> Self {
        Self {
            state: test_data::state(test_data::with_media(media)),
            editors: Editors::default(),
            people: People::sample(),
            ids: Ids(0),
        }
    }

    fn published() -> Self {
        Self::new(Some(test_data::published_rules(WITH_START)))
    }

    fn open(&mut self, window: u64, rule: Option<&str>) -> Ticket {
        self.editors.open_media(window, rule, &self.state).unwrap()
    }

    fn choose(
        &mut self,
        window: u64,
        ticket: Ticket,
        target: Option<RuleTarget>,
        covers: Option<Covers>,
        mode: Option<ModeChoice>,
        amount: Option<&str>,
    ) {
        self.editors
            .pick_media(window, ticket, |choices| {
                if let Some(target) = target {
                    choices.target = Some(target);
                }
                if let Some(covers) = covers {
                    choices.covers = Some(covers);
                }
                if let Some(mode) = mode {
                    choices.mode = Some(mode);
                }
                if let Some(amount) = amount {
                    choices.amount = AmountField::Typed(amount.into());
                }
            })
            .unwrap();
    }

    fn done(&mut self, window: u64, ticket: Ticket) -> Result<Done, Refusal> {
        let roster = self.people.roster();
        let ids = &mut self.ids;
        self.editors
            .media_done(window, ticket, &mut self.state, &roster, NOW, &mut || {
                ids.next()
            })
    }

    /// Adds a rule in `window` and presses Done.
    fn add(
        &mut self,
        window: u64,
        target: RuleTarget,
        covers: Covers,
        mode: ModeChoice,
        amount: Option<&str>,
    ) -> Result<Done, Refusal> {
        let ticket = self.open(window, None);
        self.choose(
            window,
            ticket,
            Some(target),
            Some(covers),
            Some(mode),
            amount,
        );
        self.done(window, ticket)
    }

    /// The list the draft holds at the media setting: none when it holds
    /// no change there.
    fn held(&self) -> Option<Value> {
        let draft = self.state.drafts.get(&settings::key())?;
        draft
            .held()
            .iter()
            .find(|edit| edit.path == PATH)
            .map(|edit| match &edit.action {
                EditAction::Set(value) => value.clone(),
                EditAction::Remove => panic!("the list is never removed"),
            })
    }

    fn record(&self) -> Option<Record> {
        self.state
            .drafts
            .get(&settings::key())?
            .media_record()
            .cloned()
    }

    fn ids(&self) -> Vec<String> {
        self.held()
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["id"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Holds a new overall monthly limit through its editor, as Budgets'
    /// row does.
    fn ordinary(&mut self, window: u64, month: &str) {
        let ticket = self
            .editors
            .open(window, &Scope::Overall, &self.state)
            .unwrap();
        self.editors
            .type_row(window, ticket, &mut self.state, [None, Some(month)])
            .unwrap();
        self.editors.done(window, ticket).unwrap();
    }

    fn ordinary_held(&self) -> Option<Value> {
        let draft = self.state.drafts.get(&settings::key())?;
        draft
            .held()
            .iter()
            .find(|edit| edit.path == "/spend_limits/overall")
            .map(|edit| match &edit.action {
                EditAction::Set(value) => value.clone(),
                EditAction::Remove => Value::Null,
            })
    }
}

fn cmo() -> RuleTarget {
    RuleTarget::Alfonso("example-agent".into())
}

fn video() -> Covers {
    Covers::Only(MediaKind::Video)
}

#[test]
fn opening_picking_and_cancel_change_nothing_and_done_without_a_change_is_no_change() {
    let mut case = Case::published();
    let ticket = case.open(A, Some("agent-videos"));
    let dialog = case.editors.media().unwrap();
    assert_eq!(dialog.choices.target, Some(cmo()));
    assert_eq!(dialog.choices.mode, Some(ModeChoice::Once));
    assert_eq!(dialog.choices.amount, AmountField::Opened(Some(json!(2))));
    case.choose(A, ticket, None, None, None, Some("9"));
    assert!(case.state.drafts.is_empty(), "typing stages nothing");
    case.editors.cancel_media(A, ticket).unwrap();
    assert!(case.state.drafts.is_empty());
    assert_eq!(case.done(A, ticket), Err(Refusal::Stale));

    let ticket = case.open(A, Some("agent-videos"));
    assert_eq!(case.done(A, ticket), Ok(Done::NoChange));
    let ticket = case.open(A, Some("agent-videos"));
    case.choose(A, ticket, None, None, None, Some("2.00"));
    assert_eq!(
        case.done(A, ticket),
        Ok(Done::NoChange),
        "the saved amount typed back"
    );
    assert!(case.state.drafts.is_empty());
    assert!(case.editors.media().is_none());
}

#[test]
fn done_stages_one_list_and_records_the_rule_it_changed() {
    let mut case = Case::published();
    let ticket = case.open(A, Some("agent-videos"));
    case.choose(A, ticket, None, None, None, Some("30"));
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    let held = case.held().unwrap();
    let mut expected = test_data::published_rules(WITH_START);
    expected[0]["mode"]["limit"] = json!(30);
    assert_eq!(held, expected, "only the amount changes; the start stays");
    assert_eq!(held[0]["mode"]["since_ms"], json!(SAVED_START));
    let record = case.record().unwrap();
    assert_eq!(record.len(), 1);
    assert_eq!(record.changes()[0].id, "agent-videos");
    assert_eq!(case.editors.change_count(&case.state), 1);
}

#[test]
fn incomplete_choices_and_amounts_stage_nothing() {
    let mut case = Case::published();
    let ticket = case.open(A, None);
    case.choose(A, ticket, Some(cmo()), None, Some(ModeChoice::Day), None);
    assert!(matches!(case.done(A, ticket), Err(Refusal::Blocked(_))));
    case.choose(
        A,
        ticket,
        None,
        Some(Covers::Only(MediaKind::Image)),
        None,
        None,
    );
    assert_eq!(
        case.done(A, ticket),
        Err(Refusal::Blocked(AMOUNT_NEEDED.into()))
    );
    case.choose(A, ticket, None, None, None, Some("12,5"));
    assert_eq!(
        case.done(A, ticket),
        Err(Refusal::Blocked(AMOUNT_NEEDED.into()))
    );
    // A target this computer doesn't list can't get a new rule.
    case.choose(
        A,
        ticket,
        Some(RuleTarget::Alfonso("gone".into())),
        None,
        None,
        Some("5"),
    );
    assert!(matches!(case.done(A, ticket), Err(Refusal::Blocked(_))));
    assert!(case.state.drafts.is_empty());
    assert!(case.editors.media().is_some(), "the dialog stays open");
}

#[test]
fn a_new_rule_gets_a_new_id_that_no_rule_carries() {
    let mut case = Case::published();
    // The first id made is one a saved rule already carries.
    case.ids = Ids(0);
    let ticket = case.open(A, None);
    case.choose(
        A,
        ticket,
        Some(RuleTarget::Alfonso("other-agent".into())),
        Some(Covers::Only(MediaKind::Music)),
        Some(ModeChoice::Once),
        Some("5"),
    );
    let roster = case.people.roster();
    let mut made = vec![
        "music".to_owned(),
        String::new(),
        "desktop-fresh".to_owned(),
    ]
    .into_iter();
    let done = case
        .editors
        .media_done(A, ticket, &mut case.state, &roster, NOW, &mut || {
            made.next().unwrap_or_default()
        });
    assert_eq!(done, Ok(Done::Staged));
    let held = case.held().unwrap();
    let added = held.as_array().unwrap().last().unwrap();
    assert_eq!(added["id"], "desktop-fresh");
    assert_eq!(
        added["mode"],
        json!({"limit": 5, "period": "once", "since_ms": NOW})
    );
    assert_eq!(
        case.record()
            .unwrap()
            .fresh_starts(&super::Saved::of(&case.state.show_pairs[&settings::key()])),
        ["desktop-fresh"]
    );
}

#[test]
fn a_target_and_kind_another_rule_holds_is_refused_on_selection_and_on_done() {
    let mut case = Case::published();
    let ticket = case.open(A, None);
    case.choose(
        A,
        ticket,
        Some(RuleTarget::Overall),
        Some(Covers::Only(MediaKind::Music)),
        Some(ModeChoice::Ask),
        None,
    );
    assert!(case.editors.media_collides(&case.state));
    assert_eq!(case.done(A, ticket), Err(Refusal::Blocked(COLLIDES.into())));
    case.editors.cancel_media(A, ticket).unwrap();
    // A rule waiting to be saved holds its target and kind too.
    let images = Covers::Only(MediaKind::Image);
    assert_eq!(
        case.add(A, cmo(), images, ModeChoice::Day, Some("5")),
        Ok(Done::Staged)
    );
    let ticket = case.open(A, None);
    case.choose(
        A,
        ticket,
        Some(cmo()),
        Some(images),
        Some(ModeChoice::Ask),
        None,
    );
    assert!(case.editors.media_collides(&case.state));
    assert_eq!(case.done(A, ticket), Err(Refusal::Blocked(COLLIDES.into())));
}

#[test]
fn returning_to_a_saved_target_and_kind_brings_back_its_id_place_and_start() {
    let mut case = Case::published();
    case.ordinary(A, "90");
    // Remove the saved one-off amount, then add the same target and kind.
    let ticket = case.open(A, Some("agent-videos"));
    assert_eq!(
        case.editors.media_remove(A, ticket, &mut case.state),
        Ok(true)
    );
    assert_eq!(case.ids()[0], "project-media", "removed");
    assert_eq!(
        case.add(A, cmo(), video(), ModeChoice::Once, Some("25")),
        Ok(Done::Staged)
    );
    let held = case.held().unwrap();
    assert_eq!(
        held[0]["id"], "agent-videos",
        "the same id in the same place"
    );
    assert_eq!(
        held[0]["mode"],
        json!({"limit": 25, "period": "once", "since_ms": SAVED_START}),
        "the allowance keeps counting from its saved start"
    );
    assert_eq!(case.record().unwrap().len(), 1, "one rule changes, not two");
    // Moved to another kind and back, over several presses.
    let ticket = case.open(A, Some("agent-videos"));
    case.choose(
        A,
        ticket,
        None,
        Some(Covers::Only(MediaKind::Music)),
        None,
        None,
    );
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    let ids = case.ids();
    assert!(!ids.contains(&"agent-videos".to_owned()));
    let moved = ids.last().unwrap().clone();
    assert!(moved.starts_with("desktop-test-"));
    assert_eq!(case.record().unwrap().len(), 2, "a removal and an addition");
    let ticket = case.open(A, Some(&moved));
    case.choose(A, ticket, None, Some(video()), None, Some("2"));
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    assert_eq!(case.held(), None, "back as saved: the list has no change");
    assert_eq!(case.record(), None);
    assert_eq!(
        case.ordinary_held(),
        Some(json!({"month_usd": 90})),
        "the limit edit stays"
    );
    assert_eq!(case.editors.change_count(&case.state), 1);
}

#[test]
fn a_rule_not_saved_yet_is_taken_back_alone_and_added_again_anew() {
    let mut case = Case::published();
    case.ordinary(A, "90");
    let writer = RuleTarget::Alfonso("other-agent".into());
    let music = Covers::Only(MediaKind::Music);
    assert_eq!(
        case.add(A, writer.clone(), music, ModeChoice::Ask, None),
        Ok(Done::Staged)
    );
    let first = case.ids().last().unwrap().clone();
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, None, Some("4"));
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    // Remove… on the new rule takes back that addition and nothing else.
    let ticket = case.open(A, Some(&first));
    assert_eq!(
        case.editors.media_remove(A, ticket, &mut case.state),
        Ok(true)
    );
    let held = case.held().unwrap();
    assert_eq!(held.as_array().unwrap().len(), 6);
    assert_eq!(held[1]["mode"]["limit"], json!(4), "the other change stays");
    assert_eq!(case.record().unwrap().len(), 1);
    assert_eq!(
        case.add(A, writer, music, ModeChoice::Ask, None),
        Ok(Done::Staged)
    );
    let again = case.ids().last().unwrap().clone();
    assert_ne!(again, first, "a rule added again is a new rule");
    assert_eq!(case.ordinary_held(), Some(json!({"month_usd": 90})));
    assert_eq!(case.editors.change_count(&case.state), 3);
}

#[test]
fn undo_of_a_removal_restores_the_saved_rule_and_nothing_else() {
    let mut case = Case::published();
    let ticket = case.open(A, Some("speech"));
    assert_eq!(
        case.editors.media_remove(A, ticket, &mut case.state),
        Ok(true)
    );
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, Some(ModeChoice::Day), None);
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    let drawn = case.record();
    assert_eq!(
        case.editors.open_media(A, Some("speech"), &case.state),
        Err(Refusal::Stale),
        "a removed rule shows Undo, not Edit"
    );
    // An Undo drawn over another draft does nothing.
    assert_eq!(
        case.editors
            .undo_media_removal(&mut case.state, "speech", None),
        Err(Refusal::Stale)
    );
    assert_eq!(
        case.editors
            .undo_media_removal(&mut case.state, "speech", drawn.as_ref()),
        Ok(true)
    );
    let held = case.held().unwrap();
    assert_eq!(held[3], test_data::published_rules(WITH_START)[3]);
    assert_eq!(held[1]["mode"], json!({"limit": 3, "period": "day"}));
    assert_eq!(case.record().unwrap().len(), 1);
}

#[test]
fn removing_the_last_rule_writes_an_empty_list_and_undoing_every_change_restores_absence() {
    // The last saved rule removed: an empty list.
    let one = json!([test_data::published_rules(WITH_START)[5]]);
    let mut case = Case::new(Some(one));
    let ticket = case.open(A, Some("music"));
    assert_eq!(
        case.editors.media_remove(A, ticket, &mut case.state),
        Ok(true)
    );
    assert_eq!(case.held(), Some(json!([])));
    // No list saved, a rule added and then taken back, with and without
    // another edit beside it.
    for ordinary in [false, true] {
        for saved in [None, Some(json!([]))] {
            let mut case = Case::new(saved.clone());
            if ordinary {
                case.ordinary(A, "90");
            }
            assert_eq!(
                case.add(A, cmo(), video(), ModeChoice::Ask, None),
                Ok(Done::Staged)
            );
            assert_eq!(case.held().unwrap().as_array().unwrap().len(), 1);
            assert_eq!(case.editors.revert_media(A, &mut case.state), Ok(true));
            assert_eq!(case.held(), None, "{saved:?}: the list reads as saved");
            assert_eq!(case.record(), None);
            if ordinary {
                assert_eq!(case.ordinary_held(), Some(json!({"month_usd": 90})));
            } else {
                assert!(case.state.drafts.is_empty(), "nothing is left to review");
            }
        }
    }
}

#[test]
fn one_window_owns_the_dialog_and_its_unfinished_choices_hold_the_others() {
    let mut case = Case::published();
    let ticket = case.open(A, Some("project-media"));
    assert_eq!(
        case.editors.open_media(B, None, &case.state),
        Err(Refusal::Blocked(OPEN_ELSEWHERE.into()))
    );
    assert_eq!(case.editors.review_blocked(), None);
    case.choose(A, ticket, None, None, None, Some("4"));
    assert_eq!(case.editors.review_blocked(), Some(FINISH_ELSEWHERE.into()));
    assert_eq!(case.editors.discard_blocked(B), Some(FINISH_ELSEWHERE));
    assert_eq!(case.editors.discard_blocked(A), None);
    assert!(!case.editors.reserved(), "a review can't take the draft");
    // A press from the other window, or for an earlier opening, does nothing.
    assert_eq!(case.done(B, ticket), Err(Refusal::Stale));
    let other = case.open(A, Some("music"));
    assert_ne!(other, ticket, "another rule replaces the dialog");
    assert_eq!(case.done(A, ticket), Err(Refusal::Stale));
    // Closing the window closes its dialog without staging.
    case.editors.close_window(A, &mut case.state);
    assert!(case.editors.media().is_none());
    assert!(case.state.drafts.is_empty());
}

#[test]
fn a_dialog_another_change_moved_under_acts_on_nothing() {
    // Another window changed the media changes since this one opened.
    let mut case = Case::published();
    let ticket = case.open(A, Some("speech"));
    assert_eq!(
        case.editors.media_remove(A, ticket, &mut case.state),
        Ok(true)
    );
    let drawn = case.record();
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, None, Some("4"));
    case.editors
        .undo_media_removal(&mut case.state, "speech", drawn.as_ref())
        .unwrap();
    let before = case.state.drafts.clone();
    assert_eq!(case.done(A, ticket), Err(Refusal::Stale));
    assert_eq!(case.state.drafts, before, "nothing is staged");
    assert!(case.editors.media().is_none());

    // A newer read of the saved list.
    let mut case = Case::published();
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, None, Some("4"));
    let mut newer = test_data::published_rules(WITH_START);
    newer[2]["mode"]["limit"] = json!(8);
    test_data::resave(&mut case.state, 2, test_data::with_media(Some(newer)));
    assert_eq!(case.done(A, ticket), Err(Refusal::Stale));
    assert!(case.state.drafts.is_empty());

    // An edit to a limit beside the list leaves the dialog able to act.
    let mut case = Case::published();
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, None, Some("4"));
    case.ordinary(B, "90");
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    assert_eq!(case.ordinary_held(), Some(json!({"month_usd": 90})));
}

#[test]
fn a_review_taking_the_draft_closes_an_unchanged_dialog_and_its_presses() {
    let mut case = Case::published();
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, None, Some("4"));
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    // Back from the review reopens the editor with the staged values.
    let ticket = case.open(A, Some("project-media"));
    assert_eq!(
        case.editors.media().unwrap().choices.amount,
        AmountField::Opened(Some(json!(4)))
    );
    // Another window's review takes the draft: the dialog closes, and its
    // queued press does nothing.
    assert!(case.editors.reserved());
    assert!(case.editors.media().is_none());
    let before = case.state.drafts.clone();
    assert_eq!(case.done(A, ticket), Err(Refusal::Stale));
    assert_eq!(
        case.editors.media_remove(A, ticket, &mut case.state),
        Err(Refusal::Stale)
    );
    assert_eq!(case.state.drafts, before);
}

#[test]
fn a_saved_entry_this_app_cant_read_keeps_the_list_closed() {
    let mut rules = test_data::published_rules(WITH_START);
    rules
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "odd", "kind": "3d", "mode": "ask", "scope": {"overall": true}}));
    let mut case = Case::new(Some(rules));
    assert_eq!(
        case.editors.open_media(A, None, &case.state),
        Err(Refusal::Blocked(UNFAMILIAR.into()))
    );
    assert_eq!(
        case.editors.open_media(A, Some("music"), &case.state),
        Err(Refusal::Blocked(UNFAMILIAR.into()))
    );
    case.ordinary(A, "90");
    assert_eq!(
        case.ordinary_held(),
        Some(json!({"month_usd": 90})),
        "limits still change"
    );
}

#[test]
fn changes_the_saved_list_moved_under_wait_for_the_person() {
    let mut case = Case::published();
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, None, Some("4"));
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    assert!(!stale(&case.state));
    let mut newer = test_data::published_rules(WITH_START);
    newer[2]["mode"]["limit"] = json!(8);
    test_data::resave(&mut case.state, 2, test_data::with_media(Some(newer)));
    assert!(
        stale(&case.state),
        "the held list no longer fits the saved one"
    );
    assert!(case.record().is_some(), "the person's changes are kept");
}

#[test]
fn a_saved_amount_with_more_than_cents_is_kept_until_the_person_replaces_it() {
    let mut rules = test_data::published_rules(WITH_START);
    rules[1]["mode"]["limit"] = json!(1.234);
    let mut case = Case::new(Some(rules.clone()));
    // Reopened and Done without a change: nothing.
    let ticket = case.open(A, Some("project-media"));
    assert_eq!(
        case.editors.media().unwrap().choices.amount,
        AmountField::Opened(Some(json!(1.234)))
    );
    assert_eq!(case.done(A, ticket), Ok(Done::NoChange));
    // Another rule's update keeps the number exactly as saved.
    let ticket = case.open(A, Some("workspace-images"));
    case.choose(A, ticket, None, None, None, Some("7"));
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    let held = case.held().unwrap();
    assert_eq!(
        serde_json::to_string(&held[1]).unwrap(),
        serde_json::to_string(&rules[1]).unwrap()
    );
    // Switching the period alone keeps the amount as saved too.
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, Some(ModeChoice::Day), None);
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    assert_eq!(
        case.held().unwrap()[1]["mode"],
        json!({"limit": 1.234, "period": "day"})
    );
    // An amount typed in replaces it, in cents.
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, Some(ModeChoice::Month), Some("1.23"));
    assert_eq!(case.done(A, ticket), Ok(Done::Staged));
    assert_eq!(
        case.held().unwrap()[1]["mode"],
        json!({"limit": 1.23, "period": "month"})
    );
    assert_eq!(case.record().unwrap().len(), 2);
}

#[test]
fn a_dialog_whose_list_the_settings_stop_taking_acts_on_nothing() {
    let mut case = Case::published();
    let ticket = case.open(A, Some("project-media"));
    case.choose(A, ticket, None, None, None, Some("4"));
    let mut declared = test_data::declared();
    declared["properties"]["spend_limits"]["properties"]
        .as_object_mut()
        .unwrap()
        .shift_remove("media");
    crate::panes::settings::state::take_schema(
        &mut case.state,
        settings::MODULE.into(),
        Ok(test_data::schema_of(declared, "sha256:without-media")),
    );
    assert_eq!(case.done(A, ticket), Err(Refusal::Stale));
    assert!(case.state.drafts.is_empty());
    assert!(matches!(
        case.editors.open_media(A, None, &case.state),
        Err(Refusal::Blocked(_))
    ));
}
