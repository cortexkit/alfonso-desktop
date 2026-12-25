use serde_json::{Value, json};

use super::super::comparison;
use super::super::words::{self, COULD_NOT_CHECK, Labels, Side};
use super::*;
use crate::panes::settings::editing::join;
use crate::panes::settings::levels::{Half, Reads};
use crate::panes::spending::editors::Editors;
use crate::panes::spending::media::test_data;
use crate::panes::spending::named_maps;
use crate::panes::spending::{Named, Scope};
use crate::wire::settings::{Schema, Show, ShowPair};

const PROJECTS: &str = "/spend_limits/project";

fn schema(marked: bool) -> Schema {
    let mut schema = test_data::declared();
    if marked {
        let limits = &mut schema["properties"]["spend_limits"]["properties"];
        for name in ["project", "alfonso", "sign_in"] {
            limits[name]["x-ck-fleet"] = json!(true);
        }
    }
    test_data::schema_of(schema, if marked { "marked" } else { "plain" })
}

fn sources(show: &mut Show, at: &str, value: &Value, source: &str) {
    match value {
        Value::Object(object) if !object.is_empty() => {
            for (id, value) in object {
                sources(show, &join(at, id), value, source);
            }
        }
        _ => {
            show.sources.insert(at.into(), source.into());
        }
    }
}

/// This computer's settings `user` over the shared `shared`, as the
/// settings service answers both reads.
fn pair(generation: u64, user: &Value, shared: &Value) -> ShowPair {
    let mut pair = test_data::pair(generation, user);
    pair.above.through = Some("fleet".into());
    pair.above.effective = shared.clone();
    for category in Category::ALL {
        let path = category.path();
        if let Some(value) = shared.pointer(path) {
            sources(&mut pair.above, path, value, "fleet");
            if user.pointer(path).is_none() {
                let name = path.rsplit('/').next().unwrap();
                pair.shown.effective["spend_limits"][name] = value.clone();
                sources(&mut pair.shown, path, value, "fleet");
            }
        }
    }
    for (name, value) in user["spend_limits"].as_object().into_iter().flatten() {
        sources(
            &mut pair.shown,
            &format!("/spend_limits/{name}"),
            value,
            "user",
        );
    }
    pair
}

struct Case {
    state: SettingsState,
    reads: Reads,
}

fn case(user: &Value, shared: &Value, marked: bool) -> Case {
    let mut state = SettingsState::default();
    state
        .schemas
        .insert(settings::MODULE.into(), Ok(schema(marked)));
    let mut reads = Reads::default();
    let read = reads.begin(settings::key(), None, &[], 0).unwrap();
    let pair = pair(1, user, shared);
    let _ = reads.receive(&mut state, &read, Half::Shown, Some(pair.shown));
    let _ = reads.receive(&mut state, &read, Half::Above, Some(pair.above));
    Case { state, reads }
}

fn shared(website: u64) -> Value {
    json!({"spend_limits": {"project": {
        "billing": {"day_usd": 10, "month_usd": 20},
        "website": {"day_usd": website, "month_usd": 12},
        "design": {"day_usd": 7, "month_usd": 18}
    }}})
}

fn local() -> Value {
    json!({"spend_limits": {"project": {
        "billing": {"day_usd": 15, "month_usd": 20},
        "website": {"day_usd": 5, "month_usd": 12},
        "design": {"day_usd": 7, "month_usd": 18}
    }}})
}

fn studio() -> Vec<Named> {
    ["billing", "website", "design"]
        .into_iter()
        .map(|id| Named {
            id: id.into(),
            name: capitalised(id),
            about: Some("Studio".into()),
            provider: None,
        })
        .collect()
}

fn capitalised(id: &str) -> String {
    let mut chars = id.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn stage_billing(editors: &mut Editors<u64>, state: &mut SettingsState, day: &str) {
    let ticket = editors
        .open(1, &Scope::Project("billing".into()), state)
        .unwrap();
    assert_eq!(
        editors.type_row(1, ticket, state, [Some(day), None]),
        Ok(true)
    );
    editors.done(1, ticket).unwrap();
}

#[test]
fn a_current_read_says_whether_this_computer_keeps_its_own_list() {
    let following = case(&json!({}), &shared(6), true);
    let shown = standing(&following.state, &following.reads, Category::Project).unwrap();
    assert!(!shown.is_local());
    assert_eq!(shown.detail("billing"), None);
    assert!(!restorable(
        &following.state,
        &following.reads,
        Category::Project
    ));

    let own = case(&local(), &shared(6), true);
    let shown = standing(&own.state, &own.reads, Category::Project).unwrap();
    assert!(shown.is_local());
    assert_eq!(shown.detail("billing").as_deref(), Some("Shared: $10/day"));
    assert_eq!(shown.detail("website").as_deref(), Some("Shared: $6/day"));
    assert_eq!(shown.detail("design"), None);
    assert!(restorable(&own.state, &own.reads, Category::Project));

    let plain = case(&local(), &shared(6), false);
    assert!(standing(&plain.state, &plain.reads, Category::Project).is_none());
    // A read on its way is not a current one: the page says nothing.
    let mut waiting = case(&local(), &shared(6), true);
    waiting.reads.begin(settings::key(), None, &[], 0).unwrap();
    assert!(standing(&waiting.state, &waiting.reads, Category::Project).is_none());
    assert!(!restorable(
        &waiting.state,
        &waiting.reads,
        Category::Project
    ));
}

#[test]
fn a_switch_back_is_alone_in_its_draft_and_other_work_holds_it_off() {
    let mut own = case(&local(), &shared(6), true);
    assert_eq!(
        named_maps::stage_restore(&mut own.state, PROJECTS),
        Ok(true)
    );
    let draft = &own.state.drafts[&settings::key()];
    assert_eq!(lists(draft), [Category::Project]);
    assert_eq!(sole(draft), Some(Category::Project));
    assert!(sole_restore(draft, Category::Project));
    assert!(!sole_restore(draft, Category::SignIn));
    assert!(
        !restorable(&own.state, &own.reads, Category::Project),
        "the draft already holds the switch"
    );
    let whole = whole_restore(&own.state, &own.reads, Category::Project).unwrap();
    assert_eq!(whole.rows.len(), 3);
    assert_eq!(whole.unchanged_entries, 1);

    // An edit of the list this computer keeps is a local edit.
    let mut edited = case(&local(), &shared(6), true);
    let mut editors = Editors::<u64>::default();
    stage_billing(&mut editors, &mut edited.state, "16");
    let draft = &edited.state.drafts[&settings::key()];
    assert_eq!(sole(draft), Some(Category::Project));
    assert!(!sole_restore(draft, Category::Project));
    assert_eq!(
        draft.named_map_intent(Category::Project).unwrap().kind(),
        Kind::LocalEdit
    );
    assert!(!restorable(&edited.state, &edited.reads, Category::Project));

    // With an ordinary limit beside it, the list is not alone.
    let overall = editors.open(1, &Scope::Overall, &edited.state).unwrap();
    assert_eq!(
        editors.type_row(1, overall, &mut edited.state, [Some("40"), None]),
        Ok(true)
    );
    editors.done(1, overall).unwrap();
    let draft = &edited.state.drafts[&settings::key()];
    assert_eq!(lists(draft), [Category::Project]);
    assert_eq!(sole(draft), None);
}

#[test]
fn a_stale_review_names_the_kept_change_or_says_it_could_not_check() {
    let mut following = case(&json!({}), &shared(5), true);
    let mut editors = Editors::<u64>::default();
    stage_billing(&mut editors, &mut following.state, "15");
    let since = comparison(
        shared(5).pointer(PROJECTS),
        shared(6).pointer(PROJECTS),
        None,
        false,
    );
    let labels = Labels::new(
        Category::Project,
        &studio(),
        ["billing", "website", "design"],
    );
    let sides = [Side::new(Category::Project, None); 2];
    let intent = following.state.drafts[&settings::key()]
        .named_map_intent(Category::Project)
        .unwrap();
    let said = words::stale(Category::Project, &labels, Some(&since), intent, sides);
    assert_eq!(said.title, "Shared project budgets changed");
    assert_eq!(
        said.headline,
        "Website\u{2019}s daily limit changed from $5 to $6."
    );
    assert_eq!(
        said.about,
        "Nothing was saved. Your $15 daily limit for Billing is still in the draft. Review \
         again to see the updated budgets before making a local copy."
    );
    assert!(said.again);
    let unread = words::stale(Category::Project, &labels, None, intent, sides);
    assert_eq!(unread.headline, COULD_NOT_CHECK);
    assert_eq!(unread.about, said.about);

    // A local list saved under the kept copy invalidates it: the words
    // name the change and never say it is still in the draft.
    let saved = json!({"spend_limits": {"project": {"billing": {"day_usd": 11}}}});
    assert!(
        following
            .state
            .accept_shows(settings::key(), pair(2, &saved, &shared(5)))
    );
    let intent = following.state.drafts[&settings::key()]
        .named_map_intent(Category::Project)
        .unwrap();
    assert!(intent.is_stale());
    let said = words::stale(Category::Project, &labels, Some(&since), intent, sides);
    assert_eq!(
        said.about,
        "Nothing was saved. Your $15 daily limit for Billing can\u{2019}t be reviewed again \
         because this computer\u{2019}s project budgets changed."
    );
    assert!(!said.again);
}
