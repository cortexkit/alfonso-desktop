//! Pictures of the configuration page's Abilities tab, one per state: at rest
//! with Calendar on and what it reads; Calendar ticked with its list open and a
//! calendar picked, so Save names this computer's check; ticked while its
//! choices are read; the check declined; Calendar needing access on this
//! computer first; nothing to choose from; an on Calendar's list opened to
//! change what it reads; long words in every place a title or a label goes; and
//! abilities that can't run on this computer, one for each reason, with a
//! retained grant still checked, that grant turned off before Save, and a
//! reason this app doesn't know; and Mail drafts turned off while an email is
//! still with Apple Mail, in the service's words, in the app's own, and in the
//! longest words shown. Every list and choice is Browser and Computer Use's
//! pinned `ability-access-v8` sample, the unknown reason and Mail drafts
//! written over its rows; the page beneath is the plugins' pictures' own.
//! Nothing is read or sent.

use std::collections::BTreeMap;

use alfonso_core::panes::persona_config::Tab;
use alfonso_core::panes::persona_config::abilities::{
    Abilities, ChoicesRead, Place, Read, Unconfirmed,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::ability_access::{self, Ability, Choices, Refusal, Switched};
use serde_json::{Value, json};

use super::scenes::{opened, plugins};
use crate::shown::Shown;
use crate::source::agent_dialogs::persona_config::AccessAt;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("persona-config-abilities-rest", rest),
    ("persona-config-abilities-picking", picking),
    ("persona-config-abilities-reading", reading),
    ("persona-config-abilities-declined", declined),
    ("persona-config-abilities-setup", setup),
    ("abilities-mail-access", |s| mail(s, Refusal::SetupNeeded)),
    ("abilities-mail-folders", |s| {
        mail(s, Refusal::SetupNeeded);
        s.data.permission_setup.show_version((27, 3));
    }),
    ("abilities-mail-account", |s| {
        mail(
            s,
            Refusal::SourceMissing {
                reader: None,
                remedy: None,
            },
        )
    }),
    ("persona-config-abilities-nothing", nothing),
    ("persona-config-abilities-change", change),
    ("persona-config-abilities-long", long),
    ("persona-config-abilities-unavailable", unavailable),
    ("persona-config-abilities-unavailable-off", unavailable_off),
    (
        "persona-config-abilities-unavailable-host",
        unavailable_host,
    ),
    ("persona-config-abilities-unconfirmed", unconfirmed),
    (
        "persona-config-abilities-unconfirmed-list",
        unconfirmed_list,
    ),
    (
        "persona-config-abilities-unconfirmed-long",
        unconfirmed_long,
    ),
];

pub(crate) const CALENDAR: &str = "@cortexkit/ability-calendar";
/// The pinned list's ability whose version its publisher withdrew, which
/// keeps its saved grant.
pub(crate) const REVOKED: &str = "@acme/ability-sample-revoked";
const WORK_1: &str = "s77c223629b2459a5a2808aca";
const WORK_2: &str = "sb043ebca3238b859f51038f4";

/// A pinned management reply, as Browser and Computer Use sends it.
pub(crate) fn reply(name: &str) -> &'static str {
    match name {
        "list.granted" => {
            include_str!("../../../fixtures/ability-access-v8/management/list.granted.reply.json")
        }
        "list.none" => {
            include_str!("../../../fixtures/ability-access-v8/management/list.none.reply.json")
        }
        "list.unavailable" => include_str!(
            "../../../fixtures/ability-access-v8/management/list.unavailable.reply.json"
        ),
        "list.unavailable-host" => include_str!(
            "../../../fixtures/ability-access-v8/management/list.unavailable-host.reply.json"
        ),
        "choices.granted" => include_str!(
            "../../../fixtures/ability-access-v8/management/choices.granted.reply.json"
        ),
        "choices.ungranted" => include_str!(
            "../../../fixtures/ability-access-v8/management/choices.ungranted.reply.json"
        ),
        "grant" => include_str!("../../../fixtures/ability-access-v8/management/grant.reply.json"),
        "revoke" => {
            include_str!("../../../fixtures/ability-access-v8/management/revoke.reply.json")
        }
        "declined" => include_str!(
            "../../../fixtures/ability-access-v8/management/operator_confirmation_declined.reply.json"
        ),
        "setup_needed" => include_str!(
            "../../../fixtures/ability-access-v8/management/ability_store_unavailable.setup_needed.reply.json"
        ),
        "nothing" => include_str!(
            "../../../fixtures/ability-access-v8/management/ability_nothing_to_pick.reply.json"
        ),
        other => panic!("no ability sample {other}"),
    }
}

/// The pinned answer to a revoke while an email is still with Apple Mail,
/// as Browser and Computer Use sends it.
pub(crate) fn unconfirmed_reply() -> Value {
    let all: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/apple-mail-withdrawals-1222b-pretag/withdrawals-unconfirmed.json"
    ))
    .expect("the pinned answers are JSON");
    all.into_iter()
        .find(|exchange| exchange["request"]["method"] == "ability_access.revoke")
        .expect("the revoke's answer")["response"]
        .take()
}

fn list(name: &str) -> Vec<Ability> {
    ability_access::listed(reply(name).as_bytes()).expect("the pinned list decodes")
}

fn choices(name: &str) -> Choices {
    ability_access::chosen(reply(name).as_bytes()).expect("the pinned choices decode")
}

/// Holds the pinned list with Calendar on, and what it reads, for `agent`.
pub(super) fn hold(s: &mut App, agent: &str) {
    let held = BTreeMap::from([(
        CALENDAR.to_owned(),
        ChoicesRead::Read(choices("choices.granted")),
    )]);
    Shown::apply(&mut s.data.configurations, |configurations| {
        configurations.set_abilities(agent, Ok(list("list.granted")), held);
        true
    });
}

/// The page with the pinned plugins, the pinned list `name` of the
/// Alfonso's abilities, and `held` as what each may reach, on mac-garden.
fn page(s: &mut App, name: &str, held: BTreeMap<String, ChoicesRead>) -> Vec<Ability> {
    let list = list(name);
    page_with(s, list.clone(), held);
    list
}

pub(super) fn page_with(s: &mut App, list: Vec<Ability>, held: BTreeMap<String, ChoicesRead>) {
    plugins(s, "granted");
    Shown::apply(&mut s.data.this_computer, |name| {
        *name = Some("mac-garden".into());
        true
    });
    let agent = opened(s).agent.clone().expect("the page is a Fonso's");
    Shown::apply(&mut s.data.configurations, |configurations| {
        configurations.set_abilities(&agent, Ok(list), held);
        true
    });
    super::scenes::show(s, Tab::Abilities);
}

fn draft(s: &mut App) -> &mut Abilities {
    &mut opened(s).abilities
}

/// Calendar on, reading one calendar; Contacts and Reminders off, with
/// only their publisher until their choices are read.
fn rest(s: &mut App) {
    page(
        s,
        "list.granted",
        BTreeMap::from([(
            CALENDAR.to_owned(),
            ChoicesRead::Read(choices("choices.granted")),
        )]),
    );
}

/// Calendar ticked, with its list open and one calendar picked: Save names
/// this computer's check.
fn ticked(s: &mut App) -> (Vec<Ability>, Choices) {
    let read = choices("choices.ungranted");
    let list = page(
        s,
        "list.none",
        BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(read.clone()))]),
    );
    let draft = draft(s);
    draft.toggle(&list, CALENDAR);
    draft.pick(&list, CALENDAR, &read, "calendar", WORK_1);
    (list, read)
}

fn picking(s: &mut App) {
    ticked(s);
}

/// Calendar ticked while its choices are read.
fn reading(s: &mut App) {
    let list = page(
        s,
        "list.none",
        BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Reading)]),
    );
    draft(s).toggle(&list, CALENDAR);
}

/// `list` with the choices `held`, as a picture's draft finds its changes.
pub(super) fn over<'a>(list: &'a [Ability], held: &'a BTreeMap<String, ChoicesRead>) -> Read<'a> {
    static ALL_CONFIRMED: Unconfirmed = Unconfirmed::new();
    Read {
        list: Some(list),
        grant_items: ability_access::GrantItems::Absent,
        separate_folders: false,
        failed: None,
        place: Place::Here,
        choices: held,
        unconfirmed: &ALL_CONFIRMED,
        computer: None,
        name: "",
        fonsos: &(),
    }
}

/// Saved, and the grant came back with `answer`: the row keeps the tick
/// and says why it stays off.
fn saved(s: &mut App, answer: &str) {
    let (list, read) = ticked(s);
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(read))]);
    let changes = opened(s).abilities.changes(&over(&list, &held));
    let draft = draft(s);
    draft.start(&changes);
    for change in &changes {
        let result = ability_access::switched(Op::AbilityAccessGrant, reply(answer).as_bytes());
        draft.finish_after(change, result, 0);
    }
}

fn declined(s: &mut App) {
    saved(s, "declined");
}

fn nothing(s: &mut App) {
    saved(s, "nothing");
}

/// Ticking Calendar read its choices, and mac-garden hasn't let it read
/// calendars yet: its switch is off again, and its row says why.
fn setup(s: &mut App) {
    let refused =
        ability_access::chosen(reply("setup_needed").as_bytes()).expect_err("the sample refuses");
    debug_assert_eq!(refused, Refusal::SetupNeeded);
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Refused(refused))]);
    let list = page(s, "list.none", held.clone());
    let draft = draft(s);
    draft.toggle(&list, CALENDAR);
    draft.turn_back(&list, &held);
}

fn mail(s: &mut App, refused: Refusal) {
    use crate::panes::settings::computer_permissions::scenes::{reading, usual};
    let mut list = list("list.none");
    let id = ability_access::Reader::Mail.ability();
    list[0].ability = id.to_owned();
    list[0].title = "Mail".into();
    let held = BTreeMap::from([(id.to_owned(), ChoicesRead::Refused(refused))]);
    page_with(s, list.clone(), held.clone());
    draft(s).toggle(&list, id);
    draft(s).turn_back(&list, &held);
    open_row(s, &list, id);
    s.data
        .permission_setup
        .hold(Ok(reading(&usual("granted"))), 27);
}

/// The row of `ability` open, with its lists.
pub(super) fn open_row(s: &mut App, list: &[Ability], ability: &str) {
    let window = s.windows.first_id();
    super::one_list::open_for_picture(s, window, (super::one_list::Kind::Own, ability.to_owned()));
    draft(s).show_lists(list, ability);
}

/// Calendar on, its list opened from what it reads, and a second calendar
/// picked: Save names this computer's check.
fn change(s: &mut App) {
    let read = choices("choices.granted");
    let list = page(
        s,
        "list.granted",
        BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(read.clone()))]),
    );
    open_row(s, &list, CALENDAR);
    draft(s).pick(&list, CALENDAR, &read, "calendar", WORK_2);
}

/// Long words where a title, a list's label or an option's label goes, with
/// the list open under a ticked ability.
fn long(s: &mut App) {
    let unbroken = |word: &str| word.repeat(5);
    let mut list: Value = serde_json::from_str(reply("list.none")).unwrap();
    list["result"]["abilities"][0]["title"] = json!(unbroken("CalendarsAndEventsEverywhere"));
    list["result"]["abilities"][1]["ability"] = json!(format!(
        "@{}/ability-contacts",
        unbroken("apublisherwhosenameruns")
    ));
    let list = ability_access::listed(list.to_string().as_bytes()).expect("the long list");
    let mut read: Value = serde_json::from_str(reply("choices.ungranted")).unwrap();
    let section = &mut read["result"]["sections"][0];
    section["label"] = json!(unbroken("CalendarsItMayReadOnThisComputer"));
    section["options"][0]["label"] = json!(unbroken("AWorkCalendarWithALongName"));
    let read = ability_access::chosen(read.to_string().as_bytes()).expect("the long choices");
    page_with(
        s,
        list.clone(),
        BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(read.clone()))]),
    );
    let draft = draft(s);
    draft.toggle(&list, CALENDAR);
    draft.pick(&list, CALENDAR, &read, "calendar", WORK_1);
}

/// The pinned list of abilities that can't run on this computer, one for
/// each reason, beside three that can: the one whose version was withdrawn
/// keeps its saved grant, which stays checked.
fn unavailable(s: &mut App) {
    page(s, "list.unavailable", BTreeMap::new());
}

/// The withdrawn version's saved grant turned off, waiting for Save, which
/// sends that turn-off alone.
fn unavailable_off(s: &mut App) {
    let list = page(s, "list.unavailable", BTreeMap::new());
    draft(s).toggle(&list, REVOKED);
}

/// The pinned list recorded where Browser and Computer Use's build can't
/// run installed abilities, with a second installed row carrying a reason
/// newer than this app.
fn unavailable_host(s: &mut App) {
    let mut list: Value = serde_json::from_str(reply("list.unavailable-host")).unwrap();
    let rows = list["result"]["abilities"]
        .as_array_mut()
        .expect("the pinned list's rows");
    let mut newer = rows[0].clone();
    newer["ability"] = json!("@acme/ability-sample-newer");
    newer["unavailable"] = json!("a_reason_newer_than_this_app");
    rows.insert(1, newer);
    let list = ability_access::listed(list.to_string().as_bytes()).expect("the newer list");
    page_with(s, list, BTreeMap::new());
}

const MAIL_DRAFTS: &str = "@cortexkit/ability-mail-drafts";

/// Calendar on, and Mail drafts off in place of Contacts, with its removal
/// still open, and `answer` as what its revoke was answered with, if that
/// arrived.
fn mail_drafts(s: &mut App, answer: Option<Value>) {
    let mut list: Value = serde_json::from_str(reply("list.granted")).unwrap();
    let row = &mut list["result"]["abilities"][1];
    row["ability"] = json!(MAIL_DRAFTS);
    row["title"] = json!("Mail drafts");
    row["acts"] = json!(true);
    row["withdrawal"] = json!("unconfirmed");
    let list = ability_access::listed(list.to_string().as_bytes()).expect("the list decodes");
    let read = ChoicesRead::Read(choices("choices.granted"));
    page_with(s, list, BTreeMap::from([(CALENDAR.to_owned(), read)]));
    let Some(answer) = answer else { return };
    let body = answer.to_string().into_bytes();
    let answer = ability_access::switch_body(Op::AbilityAccessRevoke, &body);
    let Ok(Switched::Unconfirmed(words)) = answer else {
        panic!("the revoke is confirmed: {answer:?}");
    };
    let agent = opened(s).agent.clone().expect("the page is a Fonso's");
    Shown::apply(&mut s.data.configurations, |held| {
        held.off_unconfirmed(&agent, &AccessAt::Here, MAIL_DRAFTS, words);
        true
    });
}

fn unconfirmed(s: &mut App) {
    mail_drafts(s, Some(unconfirmed_reply()));
}

/// The list alone says it, as after a lost answer, and gives no words for it.
fn unconfirmed_list(s: &mut App) {
    mail_drafts(s, None);
}

/// The most the service's words may take, with nowhere to break.
fn unconfirmed_long(s: &mut App) {
    let mut answer = unconfirmed_reply();
    answer["message"] = json!("MayStillFinishAnEmail".repeat(9));
    mail_drafts(s, Some(answer));
}
