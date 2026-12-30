//! The Secrets page in fleet mode, in a window whose Secrets calls are
//! recorded: every recorded `secret.list` case draws the page's fleet words,
//! a copy's Revoke sends the recorded request once, and a window that only
//! looks sends nothing.

use super::super::fleet_scenes::{NOW, case, computers};
use super::*;
use alfonso_core::sign_ins::secrets::fleet::{
    CATCHING_UP, MAY_DIFFER, ONLY_ELSEWHERE, REMOVING, UNPAIRED,
};

const REMOVALS: &str =
    include_str!("../../../../../fixtures/secret-fleet-readers-v1/removals.json");
const DEPLOY: &str = "secrets-1-disclose-deploy-key";
/// The grant of the automation in `fleet_own_grants`.
const FLOW_GRANT: &str = "04040404040404040404040404040404";

const COPY_REVOKE: &str = "secrets-revoke-fed-computer:2222bbbb2222bbbb2222bbbb2222bbbb-0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c-929e35301b9ae0c3ca029b41293db105873857a4dee28492f9460565d14bedc1";
/// The Revoke of `copy_unconfirmed`'s copy, which the copies scene shows too.
const UNCONFIRMED_REVOKE: &str = "secrets-revoke-fed-computer:2222bbbb2222bbbb2222bbbb2222bbbb-0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b-f47f86d520769728ac018205cef05f1f40a096dcd9c58aaf8165db79e1145e92";

/// Answers the one request on its way, which must be `method`, with `body`.
pub(super) fn answer(rt: &mut Runtime<App>, method: &str, body: &Value) -> Value {
    let (purpose, message) = REQUESTS.with_borrow_mut(|requests| {
        assert_eq!(
            requests.len(),
            1,
            "exactly one request must reach the route"
        );
        requests.pop().unwrap()
    });
    assert_eq!(message["method"], method);
    let body = serde_json::to_vec(body).unwrap();
    rt.update(move |s, tx| driver::receive(s, purpose, Ok(body), tx));
    message
}

/// The Secrets tab listing `reply`, with Travel paired and the samples'
/// clock.
fn listed(reply: &Value) -> Runtime<App> {
    let mut rt = window(HOME);
    rt.update(|s, _| {
        s.model.now = NOW;
        computers(s, "Travel");
    });
    answer(&mut rt, "secret.list", reply);
    wait(&mut rt, "the list is drawn", |rt| {
        has_words(rt, "API KEYS") || has_words(rt, ONLY_ELSEWHERE)
    });
    rt
}

fn opened(reply: &Value, control: &str) -> Runtime<App> {
    let mut rt = listed(reply);
    press(&mut rt, control);
    wait(&mut rt, "the secret opened", |rt| {
        has_words(rt, "Used on")
            || has_words(rt, MAY_DIFFER)
            || rt.state.panes.sign_ins.secrets.opened.is_some()
    });
    rt.frame(0.);
    rt
}

fn assert_words(rt: &Runtime<App>, case: &str, shown: &[&str], hidden: &[&str]) {
    for words in shown {
        assert!(has_words(rt, words), "{case}: “{words}” is not drawn");
    }
    for words in hidden {
        assert!(!has_words(rt, words), "{case}: “{words}” is drawn");
    }
}

#[test]
fn a_local_list_without_permissions_cannot_rule_out_another_computer() {
    let mut reply = case("copy_live");
    reply["result"]["secrets"][0]["fleet_grants"] = Value::Array(Vec::new());
    let mut rt = opened(&reply, DEPLOY);
    for paired in [false, true] {
        if paired {
            rt.update(|s, _| {
                s.data
                    .links
                    .stand_in(&[("travel-fingerprint", "travel-box")], [])
            });
            rt.frame(0.);
        }
        assert_words(
            &rt,
            "local snapshot",
            &[
                "Allowed on Travel",
                "No active Fonso permissions listed for this computer.",
            ],
            &[
                "No Fonso may use it yet.",
                "No Fonso on this computer may use it yet.",
            ],
        );
    }
    quiet("opening a key does not change any permission");
}

#[test]
fn every_recorded_fleet_case_draws_its_words() {
    let fleet_words = [
        CATCHING_UP,
        ONLY_ELSEWHERE,
        MAY_DIFFER,
        REMOVING,
        "Not active yet",
    ];
    let rt = opened(&case("forwarded"), DEPLOY);
    assert_words(
        &rt,
        "forwarded",
        &[
            "A Fonso may use it",
            "WHO MAY USE IT",
            "A Fonso",
            "Until you revoke it · Not used yet",
        ],
        &fleet_words,
    );
    assert!(rect_of(&rt, "secrets-revoke-01JFWD0000000000000000GRNT").is_some());

    let rt = opened(&case("fleet_own_grants"), DEPLOY);
    assert_words(
        &rt,
        "fleet_own_grants",
        &[
            "5 may use it",
            "For sudo as root",
            "A Fonso may use it",
            "WHO MAY USE IT",
            "A Fonso and its workers",
            "Once · Ends in 5 min · Not used yet",
            "For a day · Ends in 1 hour · Last used just now",
            "For an hour · Ends in 30 min · Not used yet",
            "The automation nightly-deploy may use it",
            "Version 3 · GET, POST only · Last used 2 min ago",
        ],
        &fleet_words,
    );
    for id in [
        "01010101010101010101010101010101",
        "01JFWD00000000000000001NCE",
        "01JFWD0000000000000000SESS",
        "02020202020202020202020202020202",
        "03030303030303030303030303030303",
        FLOW_GRANT,
    ] {
        assert!(
            rect_of(&rt, &format!("secrets-revoke-{id}")).is_some(),
            "Revoke on {id}"
        );
    }
    assert!(labelled(&rt, "Open automation nightly-deploy").is_some());

    let rt = opened(&case("copy_live"), DEPLOY);
    assert_words(
        &rt,
        "copy_live",
        &["Travel", "Allowed on Travel"],
        &[MAY_DIFFER, REMOVING],
    );
    let rt = opened(&case("copy_unconfirmed"), DEPLOY);
    assert_words(
        &rt,
        "copy_unconfirmed",
        &["Travel", "Not confirmed by Travel", MAY_DIFFER],
        &[],
    );
    let rt = opened(&case("copy_removed"), DEPLOY);
    assert_words(
        &rt,
        "copy_removed",
        &["Travel", "Removed on Travel", MAY_DIFFER],
        &[REMOVING],
    );
    assert!(
        rect_of(&rt, COPY_REVOKE).is_none(),
        "a copy being removed offers no Revoke"
    );
    let rt = opened(&case("copy_removal_pending"), DEPLOY);
    assert_words(
        &rt,
        "copy_removal_pending",
        &["Travel", REMOVING, MAY_DIFFER],
        &["Allowed on Travel"],
    );
    assert!(
        rect_of(&rt, COPY_REVOKE).is_none(),
        "a copy the vault marks removing offers no Revoke"
    );
    let rt = opened(&case("two_digests"), DEPLOY);
    assert_words(
        &rt,
        "two_digests",
        &["Not confirmed by Travel", "Not active yet on Travel"],
        &[MAY_DIFFER],
    );

    let reply = case("copy_secret_missing_here");
    let rt = opened(&reply, DEPLOY);
    assert_words(
        &rt,
        "copy_secret_missing_here",
        &[
            "Not confirmed by Travel",
            MAY_DIFFER,
            ONLY_ELSEWHERE,
            "studio-only-key",
        ],
        &[UNPAIRED],
    );
    let rt = opened(&reply, "secrets-1-disclose-studio-only-key");
    assert_words(
        &rt,
        "copy_secret_missing_here, opened elsewhere",
        &[
            UNPAIRED,
            "Not confirmed by a computer that isn’t paired here",
        ],
        &[MAY_DIFFER, "Not confirmed by Travel"],
    );
    assert!(
        rect_of(&rt, "secrets-delete").is_none(),
        "no Delete for a secret not held here"
    );
    assert!(
        rect_of(
            &rt,
            "secrets-revoke-fed-computer:3333cccc3333cccc3333cccc3333cccc-0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e-354b730a3b4e66b6c677887e1a79f74061fe94a851a6532cc2560989f789cf21"
        )
        .is_some()
    );

    let rt = opened(&case("catch_up_incomplete"), DEPLOY);
    assert_words(
        &rt,
        "catch_up_incomplete",
        &[CATCHING_UP],
        &[
            "WHO MAY USE IT",
            "No active Fonso permissions listed for this computer.",
            "No active Fonso permissions listed by the vault.",
            "No Fonso may use it yet.",
            NO_ACCESS_DETAIL,
            "No Fonso on this computer may use it yet.",
            NO_ACCESS_HERE_DETAIL,
        ],
    );
    quiet("reading and opening sends nothing");
}

const NO_ACCESS_DETAIL: &str = "No Fonso may use it yet. A Fonso asks first, and you approve here.";
const NO_ACCESS_HERE_DETAIL: &str =
    "No Fonso on this computer may use it yet. A Fonso asks first, and you approve here.";

/// A computer can have a copy of a key even before its app is paired here.
#[test]
fn the_local_summary_does_not_depend_on_the_apps_pairings() {
    let mut reply = case("fleet_own_grants");
    reply["result"]["secrets"][0]["fleet_grants"] = Value::Array(Vec::new());
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("other_computers");
    let here = "No active Fonso permissions listed for this computer.";
    let anywhere = [
        "No Fonso may use it yet.",
        NO_ACCESS_DETAIL,
        "No Fonso on this computer may use it yet.",
        NO_ACCESS_HERE_DETAIL,
    ];
    let mut rt = opened(&reply, DEPLOY);
    for paired in [false, true] {
        rt.update(move |s, _| {
            if paired {
                s.data
                    .links
                    .stand_in(&[("travel-fingerprint", "travel-box")], []);
            }
        });
        rt.frame(0.);
        assert_words(&rt, "a key without permissions", &[here], &anywhere);
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|e| !e.exiting && e.text.as_deref() == Some(here))
                .count(),
            1
        );
    }
    reply["result"]["secrets"][0]
        .as_object_mut()
        .unwrap()
        .remove("fleet_grants");
    let rt = opened(&reply, DEPLOY);
    assert_words(&rt, "a missing list is not an empty one", &[], &[here]);
}

/// The recorded Desktop revoke of a fleet grant, its grant id set to `id`.
fn recorded_revoke(id: &str) -> Vec<u8> {
    let removals: Value = serde_json::from_str(REMOVALS).unwrap();
    let step = removals
        .as_array()
        .unwrap()
        .iter()
        .find(|vault| vault["vault"] == "fleet-not-home")
        .and_then(|vault| {
            vault["calls"]
                .as_array()?
                .iter()
                .find(|call| call["call"] == "admin.secret_revoke_grant")
        })
        .map(|call| call["steps"][0].clone())
        .expect("the recorded Desktop revoke");
    let mut params = step["params"].clone();
    params["grant_id"] = Value::from(id);
    serde_json::to_vec(&serde_json::json!({"method": step["method"], "params": params})).unwrap()
}

/// An automation's access ends like a Fonso's, with its own words: the
/// automation stays installed, and nothing asks for the access again by itself.
#[test]
fn an_automations_revoke_names_it_and_says_what_stays() {
    let mut rt = opened(&case("fleet_own_grants"), DEPLOY);
    assert!(
        labelled(
            &rt,
            "Revoke deploy-key for the automation nightly-deploy: Version 3"
        )
        .is_some()
    );
    press(&mut rt, &format!("secrets-revoke-{FLOW_GRANT}"));
    quiet("opening the Revoke question sends nothing");
    wait(&mut rt, "Revoke asks a question", |rt| {
        has_words(rt, "Revoke access to deploy-key?")
    });
    assert!(has_words(
        &rt,
        "The automation nightly-deploy stays installed, but it may fail the next time it needs it. It gets access back only with a new approval."
    ));
    press(&mut rt, draw::CONFIRM);
    let reply = serde_json::json!({"result": {"outcome": "revoked"}});
    let message = answer(&mut rt, "operator.op", &reply);
    assert_eq!(
        String::from_utf8(serde_json::to_vec(&message).unwrap()).unwrap(),
        String::from_utf8(recorded_revoke(FLOW_GRANT)).unwrap()
    );
    wait(&mut rt, "the revoke reply appears", |rt| {
        has_words(rt, "Revoked for the automation nightly-deploy.")
    });
}

/// `copy_removal_pending`'s copy as it is listed before its removal starts:
/// still `live` and carrying no `removing` member.
fn before_removal() -> Value {
    let mut reply = case("copy_removal_pending");
    reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0]
        .as_object_mut()
        .unwrap()
        .remove("removing");
    reply
}

#[test]
fn a_copys_revoke_sends_the_recorded_request_once_and_shows_its_removal() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/secrets-page-fleet-v1/cases.json"
    ))
    .unwrap();
    let revoke = &cases["copy_removed_revoke"]["phone"];
    let id = revoke["request"]["params"]["grant_id"].as_str().unwrap();
    let mut rt = opened(&before_removal(), DEPLOY);
    press(&mut rt, COPY_REVOKE);
    quiet("opening the Revoke question sends nothing");
    wait(&mut rt, "Revoke asks a question", |rt| {
        has_words(rt, "Revoke access to deploy-key?")
    });
    assert!(has_words(
        &rt,
        "A Fonso will have to ask again once Travel has heard of it."
    ));
    press(&mut rt, draw::CONFIRM);
    let message = answer(&mut rt, "operator.op", &revoke["reply"]);
    assert_eq!(
        String::from_utf8(serde_json::to_vec(&message).unwrap()).unwrap(),
        String::from_utf8(recorded_revoke(id)).unwrap(),
        "the copy's revoke is the recorded Desktop request"
    );
    wait(&mut rt, "the revoke reply appears", |rt| {
        has_words(rt, "The revoke is on its way to Travel.")
    });
    // The vault now lists it as live with `removing: true`, and the page says
    // Removing… in place of the copy's state.
    answer(&mut rt, "secret.list", &case("copy_removal_pending"));
    wait(&mut rt, "the copy shows its removal", |rt| {
        has_words(rt, REMOVING)
    });
    assert!(!has_words(&rt, "Allowed on Travel"));
    after_commits(&mut rt);
    assert!(rect_of(&rt, COPY_REVOKE).is_none());
    quiet("Revoke is never resent");
}

fn collect_a11y<'a>(node: &'a Value, pred: &impl Fn(&Value) -> bool, out: &mut Vec<&'a Value>) {
    if pred(node) {
        out.push(node);
    }
    if let Some(children) = node["children"].as_array() {
        for child in children {
            collect_a11y(child, pred, out);
        }
    }
}

fn subtree_says(node: &Value, words: &str) -> bool {
    if node["name"].as_str() == Some(words) {
        return true;
    }
    node["children"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|child| subtree_says(child, words))
}

/// A copy the vault lists with `removing: true` (removed by somebody on any
/// device, not yet confirmed by that computer) draws "Removing…" quietly in
/// place of its state's words, keeps the rest of the row, offers no Revoke and
/// is read with the row by a screen reader.
#[test]
fn a_removing_copy_row_says_removing_quietly_and_a_screen_reader_hears_it() {
    let mut rt = opened(&case("copy_removal_pending"), DEPLOY);
    assert_words(
        &rt,
        "copy_removal_pending",
        &[
            "Travel",
            REMOVING,
            "A Fonso",
            "Until you revoke it",
            MAY_DIFFER,
        ],
        &["Allowed on Travel"],
    );
    assert!(rect_of(&rt, COPY_REVOKE).is_none(), "no second Revoke");

    let (removing_color, timing_color) = {
        let elements = rt.elements();
        let find = |words: &str| {
            elements
                .iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(words))
                .unwrap_or_else(|| panic!("“{words}” is drawn"))
        };
        let removing = find(REMOVING);
        let timing = find("Until you revoke it");
        assert_eq!(removing.role, timing.role, "drawn as an ordinary text note");
        (removing.text_color, timing.text_color)
    };
    assert_eq!(
        removing_color,
        Some(rt.state.palette.ink_3),
        "Removing… is drawn in the quiet ink"
    );
    assert_eq!(
        removing_color, timing_color,
        "Removing… is drawn in the quiet ink of the row's other notes"
    );

    rt.frame(0.);
    let tree = rt.accessibility_json();
    let mut described = Vec::new();
    collect_a11y(
        &tree,
        &|node: &Value| node["description"].as_str() == Some(REMOVING),
        &mut described,
    );
    assert_eq!(
        described.len(),
        1,
        "the row carries Removing…: {described:?}"
    );
    let row = described[0];
    assert!(
        row["key"]
            .as_str()
            .is_some_and(|key| key.starts_with("secrets-access-deploy-key-")),
        "the description sits on the permission row itself: {row}"
    );
    for words in ["A Fonso", "Until you revoke it", REMOVING] {
        assert!(
            subtree_says(row, words),
            "the screen reader hears “{words}” with the row: {row}"
        );
    }
    let mut live_regions = Vec::new();
    collect_a11y(
        row,
        &|node: &Value| matches!(node["role"].as_str(), Some("status" | "alert")),
        &mut live_regions,
    );
    assert!(
        live_regions.is_empty(),
        "nothing on the row is an interrupting status: {live_regions:?}"
    );

    // A copy that isn't being removed carries no such state description.
    let mut rt = opened(&case("copy_live"), DEPLOY);
    rt.frame(0.);
    let tree = rt.accessibility_json();
    let mut described = Vec::new();
    collect_a11y(
        &tree,
        &|node: &Value| node["description"].as_str() == Some(REMOVING),
        &mut described,
    );
    assert!(
        described.is_empty(),
        "live copy has no removing description"
    );
    quiet("reading rows that are removing sends nothing");
}

#[test]
fn a_lost_revoke_answer_waits_for_a_fresh_read() {
    let mut rt = opened(&before_removal(), DEPLOY);
    press(&mut rt, COPY_REVOKE);
    press(&mut rt, draw::CONFIRM);
    let purpose = REQUESTS.with_borrow_mut(|requests| {
        assert_eq!(requests.len(), 1);
        let (purpose, message) = requests.pop().unwrap();
        assert_eq!(message["params"]["op"], "admin.secret_revoke_grant");
        purpose
    });
    rt.update(move |s, tx| {
        driver::receive(
            s,
            purpose,
            Err(alfonso_core::wire::secrets::Failure::Unanswered),
            tx,
        )
    });
    // The list is read again; the revoke is not sent again.
    answer(&mut rt, "secret.list", &before_removal());
    wait(&mut rt, "the copy is listed again", |rt| {
        rect_of(rt, COPY_REVOKE).is_some()
    });
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    quiet("a lost answer sends nothing more on its own");
}

/// The scene `name` in a window, with the Secrets calls recorded.
fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    REQUESTS.with_borrow_mut(Vec::clear);
    let mut rt = crate::screen_tests::window_of(size);
    let show = scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .expect("the scene")
        .1;
    rt.update(|s, _| {
        show(s);
        s.panes.sign_ins.secrets.driver.run = Some(record);
    });
    rt
}

#[test]
fn a_window_that_only_looks_sends_no_revoke() {
    let mut rt = scene("secrets-fleet-copies", (1280., 800.));
    let own = "secrets-revoke-01010101010101010101010101010101";
    wait(&mut rt, "the copies are drawn", |rt| {
        rect_of(rt, own).is_some()
    });
    for control in [own, UNCONFIRMED_REVOKE] {
        press(&mut rt, control);
        for _ in 0..5 {
            rt.frame(1. / 60.);
        }
        if rect_of(&rt, draw::CONFIRM).is_some() {
            press(&mut rt, draw::CONFIRM);
        }
    }
    quiet("a window that only looks sends nothing");
}

#[test]
fn a_narrow_pane_puts_revoke_under_each_rows_words() {
    let mut rt = scene("secrets-fleet-copies-narrow", (980., 640.));
    wait(&mut rt, "the copy's Revoke is drawn", |rt| {
        rect_of(rt, UNCONFIRMED_REVOKE).is_some()
    });
    let text = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .map(|e| e.rect)
            .unwrap_or_else(|| panic!("“{words}” is drawn"))
    };
    let state = text(&rt, "Not confirmed by Travel");
    let revoke = rect_of(&rt, UNCONFIRMED_REVOKE).unwrap();
    assert!(
        revoke[1] >= state[1] + state[3] - 0.5,
        "Revoke {revoke:?} stands under the copy's words {state:?}"
    );
    press(&mut rt, DEPLOY);
    wait(&mut rt, "the closed key's destination is drawn", |rt| {
        has_words(rt, "Used on api.example.test/v1")
    });
    let name = text(&rt, "deploy-key");
    let used = text(&rt, "Used on api.example.test/v1");
    assert!(
        used[1] >= name[1] + name[3] - 0.5,
        "the row's words stack: {name:?} {used:?}"
    );
}

/// Many keys above `deploy-key` and below it, so its details end below the
/// window's lower edge when it is opened there.
fn long_list(reply: &Value) -> Value {
    let mut reply = reply.clone();
    let secrets = reply["result"]["secrets"].as_array_mut().unwrap();
    let mut deploy = secrets[0].clone();
    deploy["fleet_grants"] = serde_json::json!([deploy["fleet_grants"][0]]);
    let other = |name: String| {
        let mut other = deploy.clone();
        other["name"] = Value::from(name);
        other["fleet_grants"] = serde_json::json!([]);
        other
    };
    *secrets = (0..12)
        .map(|at| other(format!("a-key-{at:02}")))
        .chain([deploy.clone()])
        .chain((0..12).map(|at| other(format!("z-key-{at:02}"))))
        .collect();
    reply
}

/// Revoke pressed near the window's lower edge: its question opens further
/// down, and the page scrolls just until all of it is in sight. One that is
/// in sight anyway moves nothing.
#[test]
fn a_question_near_the_lower_edge_comes_into_sight_as_a_whole() {
    const PAGE: &str = "secrets-1";
    let mut rt = listed(&long_list(&case("fleet_own_grants")));
    let grant = rt.state.panes.sign_ins.secrets.book.entry("deploy-key");
    let grant = &grant.unwrap().fleet_grants.as_ref().unwrap()[0];
    let revoke = format!("secrets-revoke-{}", grant.grant_id);
    let show = |rt: &mut Runtime<App>, key: &str| {
        let key = key.to_owned();
        rt.update(move |_, tx| tx.scroll_into_view_in(PAGE, key));
        settle(rt, 3);
    };
    // The list opens its keys in the order of their names.
    show(&mut rt, "secrets-1-row-deploy-key");
    press(&mut rt, DEPLOY);
    settle(&mut rt, 3);
    show(&mut rt, &revoke);

    let page = rect_of(&rt, PAGE).unwrap();
    let bottom = page[1] + page[3];
    let button = rect_of(&rt, &revoke).unwrap();
    assert!(
        button[1] + button[3] > bottom - 40.,
        "the button stands at the lower edge: {button:?} in {page:?}"
    );
    press(&mut rt, &revoke);
    settle(&mut rt, 5);
    let question = rect_of(&rt, draw::QUESTION_KEY).unwrap();
    let left = bottom - (question[1] + question[3]);
    assert!(
        (left - crate::ui::sight::MARGIN).abs() < 1.,
        "the question ends {left} above the page's edge: {question:?} in {page:?}"
    );
    assert!(question[1] > page[1]);
    let focused = rt.elements().into_iter().find(|e| e.focused && !e.exiting);
    assert_eq!(focused.unwrap().key.as_deref(), Some(draw::CONFIRM));

    // Asked again where its question has room, nothing moves.
    press(&mut rt, "secrets-cancel-question");
    settle(&mut rt, 3);
    let before = rect_of(&rt, &revoke).unwrap();
    press(&mut rt, &revoke);
    settle(&mut rt, 5);
    assert_eq!(rect_of(&rt, &revoke).unwrap(), before);
    quiet("a question sends nothing");
}
