//! The Abilities tab in a window: Browser and Computer Use's pinned
//! list read as the page opens; ticking an ability reads what it may reach
//! and opens its list; a pick makes Save name this computer's check; and
//! Save sends one grant, with the choices' digest and the picks unchanged,
//! under the one operation its press authorized, never again on its own.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::panes::computer_check;
use alfonso_core::panes::persona_config::abilities as ability_rules;
use alfonso_core::panes::persona_config::plugins::SAVE_KIND;
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::details::tests::{Calls, default_reply, element, sent, text};
use crate::screen_tests::settle;

mod address;
mod batch;
mod changes;
mod readers;
mod search;
mod together;
mod unavailable;
mod unconfirmed;
mod versions;

const CALENDAR: &str = "@cortexkit/ability-calendar";
const WORK_1: &str = "s77c223629b2459a5a2808aca";
const WORK_2: &str = "sb043ebca3238b859f51038f4";
/// What Calendar's row says it reads, by the grant the pinned choices hold.
const READS_WORK: &str = "Only the calendar \u{201c}Work\u{201d}";
const DIGEST: &str = "sha256:c908b2c2651bcb32947090fee432bee84a4eb56845818b7fe41d2c3e5a65b52c";

#[test]
fn mail_and_messages_ask_for_the_verified_reader_then_check_once_on_return() {
    use crate::source::permission_setup::{Answer, Call, tests as mac};
    use alfonso_core::wire::ability_access::Reader;
    for (reader, folders) in [
        (Reader::Mail, false),
        (Reader::Messages, false),
        (Reader::Mail, true),
        (Reader::Messages, true),
    ] {
        let (mut rt, _, calls, listing, choosing) = stand_in("list.none", "setup_needed", "grant");
        let ability = reader.ability();
        let mut list: Value = serde_json::from_str(&listing.borrow()).unwrap();
        let first = &mut list["result"]["abilities"][0];
        first["ability"] = json!(ability);
        first["title"] = json!(reader.name());
        first["namespace"] = json!(reader.name().to_ascii_lowercase());
        *listing.borrow_mut() = list.to_string();
        *choosing.borrow_mut() = ability_scenes::reply("setup_needed").replace(
            "calendar.read",
            &format!("{}.read", reader.name().to_ascii_lowercase()),
        );
        mac::on_mac(&mut rt);
        if folders {
            rt.update(|s, _| s.data.permission_setup.show_version((27, 3)));
        }
        open_page(&mut rt);
        let before = mac::calls(&mut rt);
        assert!(
            before.iter().all(|c| matches!(c, Call::Watch(_))),
            "{ability} before check: {before:?}"
        );
        space(&mut rt, ability_key(ability, "check"));
        // On newer systems the reader gets one folder, on a page of its own.
        let folder = format!("access the {} folder", reader.name());
        let page = if folders {
            "Files & Folders"
        } else {
            "Full Disk Access"
        };
        wait_for(&mut rt, "the permission notice", |rt| {
            unavailable::row(rt, ability)
                .refused
                .as_deref()
                .is_some_and(|s| s.contains(page) && s.contains(&folder) == folders)
        });
        wait_for(&mut rt, "the permission check for the reader", |rt| {
            rt.state
                .data
                .permission_setup_reads
                .calls
                .as_ref()
                .is_some_and(|calls| !calls.is_empty())
        });
        let (check, n) = mac::only(&mut rt);
        assert_eq!(check, Call::Check(n));
        assert_eq!(
            unavailable::row(&rt, ability).check,
            alfonso_core::panes::persona_config::Check::Off
        );
        mac::answer(&mut rt, Answer::Read(n, Ok(mac::checked())));
        let guide = ability_key(ability, "full-disk-access");
        // The guide is available even with the row folded. Only the open
        // row has a publisher line to compare with the description above it.
        if !one_list::is_open(opened(&rt.state, crate::state::FIRST).unwrap(), ability) {
            key_on(&mut rt, ability_key(ability, "more"), Key::Enter);
        }
        let opened_key = ability_key(ability, "opened");
        wait_for(&mut rt, "the open reader row", |rt| {
            element(rt, |e| e.key.as_deref() == Some(&opened_key)).is_some()
        });
        let row = unavailable::row(&rt, ability);
        let visible = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text)
            .collect::<Vec<_>>();
        assert!(
            visible.contains(&row.publisher_version),
            "{ability}: {visible:?}"
        );
        assert!(!visible.contains(&row.line()));
        assert!(visible.contains(&row.may), "the access must still be shown");
        wait_for(&mut rt, "the reader setup button", |rt| {
            unavailable::shows(rt, &guide)
        });
        let focus = guide.clone();
        rt.update(move |_, tx| crate::ui::focus(tx, focus));
        wait_for(&mut rt, "keyboard focus on the reader setup button", |rt| {
            element(rt, |e| e.key.as_deref() == Some(&guide) && e.focused).is_some()
        });
        crate::screen_tests::physical_return(&mut rt);
        let (resolve, n) = mac::only(&mut rt);
        let Call::Resolve(_, row) = resolve else {
            panic!("the button must resolve a file")
        };
        assert_eq!(row.program.as_str(), "ck-cerebellum-fda");
        assert_eq!(row.permission.as_str(), "full-disk-access");
        if folders {
            use subc_client_rs::PermissionSetupFeature;
            let expected = if reader == Reader::Mail {
                PermissionSetupFeature::Mail
            } else {
                PermissionSetupFeature::Messages
            };
            assert_eq!(row.feature, expected);
        }
        mac::answer(
            &mut rt,
            Answer::File(n, Err(alfonso_core::wire::permission_setup::NoFile::Failed)),
        );
        // No file to drag: the list opens all the same, and the row says so.
        let list = if folders {
            "Privacy_FilesAndFolders"
        } else {
            "Privacy_AllFiles"
        };
        let opened_alone = crate::permission_card::take_opened_alone();
        assert!(
            matches!(opened_alone[..], [address] if address.ends_with(list)),
            "{ability}: {opened_alone:?}"
        );
        wait_for(&mut rt, "the sentence about the missing app", |rt| {
            element(rt, |e| {
                e.text.as_deref()
                    == Some(alfonso_core::panes::settings::computer_permissions::NOT_OFFERED)
            })
            .is_some()
        });
        assert_eq!(sent(&calls, Op::AbilityAccessChoices).len(), 1);
        rt.update(|s, _| *s.windows.first_mut().window_active = false);
        settle(&mut rt, 2);
        let missing = choosing.borrow().replace("setup_needed", "source_missing");
        *choosing.borrow_mut() = missing;
        rt.update(|s, _| *s.windows.first_mut().window_active = true);
        wait_for(&mut rt, "a second choices read", |_| {
            sent(&calls, Op::AbilityAccessChoices).len() == 2
        });
        wait_for(
            &mut rt,
            "the latest reader refusal with the switch still off",
            |rt| {
                let row = unavailable::row(rt, ability);
                row.check == alfonso_core::panes::persona_config::Check::Off
                    && row.refused.as_deref().is_some_and(|s| {
                        s.starts_with(if reader == Reader::Mail {
                            "Open Apple Mail"
                        } else {
                            "Open Messages"
                        })
                    })
            },
        );
        assert!(element(&rt, |e| e.key.as_deref() == Some(&guide)).is_none());
        assert_eq!(sent(&calls, Op::AbilityAccessChoices).len(), 2);
        assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    }
}

/// The card beside System Settings stays for as long as the reader asks for
/// what the card explains, and goes with the first answer that no longer does:
/// macOS itself never says whether a folder is allowed.
#[cfg(unix)]
#[test]
fn the_card_goes_once_the_reader_no_longer_asks_for_system_settings() {
    use crate::permission_card::open_for;
    use crate::source::permission_setup::{Answer, tests as mac};
    use alfonso_core::wire::ability_access::Reader;
    let (mut rt, _, calls, listing, choosing) = stand_in("list.none", "setup_needed", "grant");
    let ability = Reader::Mail.ability();
    let mut list: Value = serde_json::from_str(&listing.borrow()).unwrap();
    let first = &mut list["result"]["abilities"][0];
    first["ability"] = json!(ability);
    first["title"] = json!("Mail");
    first["namespace"] = json!("mail");
    *listing.borrow_mut() = list.to_string();
    *choosing.borrow_mut() =
        ability_scenes::reply("setup_needed").replace("calendar.read", "mail.read");
    mac::on_mac(&mut rt);
    rt.update(|s, _| crate::permission_card::tests::stand_in(s));
    open_page(&mut rt);
    mac::calls(&mut rt);
    space(&mut rt, ability_key(ability, "check"));
    wait_for(&mut rt, "the permission check for the reader", |rt| {
        let calls = rt.state.data.permission_setup_reads.calls.as_ref();
        calls.is_some_and(|calls| !calls.is_empty())
    });
    let (_, n) = mac::only(&mut rt);
    mac::answer(&mut rt, Answer::Read(n, Ok(mac::checked())));
    let guide = ability_key(ability, "full-disk-access");
    wait_for(&mut rt, "the reader setup button", |rt| {
        unavailable::shows(rt, &guide)
    });
    let focus = guide.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, focus));
    wait_for(&mut rt, "keyboard focus on the button", |rt| {
        element(rt, |e| e.key.as_deref() == Some(&guide) && e.focused).is_some()
    });
    crate::screen_tests::physical_return(&mut rt);
    let (_, n) = mac::only(&mut rt);
    let (path, file) = mac::file("reader-card");
    mac::answer(&mut rt, Answer::File(n, Ok(file)));
    assert!(open_for(&rt.state).is_some());

    let back = |rt: &mut Runtime<App>, reads| {
        rt.update(|s, _| *s.windows.first_mut().window_active = false);
        settle(rt, 2);
        rt.update(|s, _| *s.windows.first_mut().window_active = true);
        wait_for(rt, "another read of the choices", |_| {
            sent(&calls, Op::AbilityAccessChoices).len() == reads
        });
        settle(rt, 10);
    };
    back(&mut rt, 2);
    assert!(
        open_for(&rt.state).is_some(),
        "it still asks for the folder"
    );
    let missing = choosing.borrow().replace("setup_needed", "source_missing");
    *choosing.borrow_mut() = missing;
    back(&mut rt, 3);
    wait_for(&mut rt, "the card to go", |rt| {
        open_for(&rt.state).is_none()
    });
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

fn mail_reader_controls() -> (Runtime<App>, Calls, [String; 3]) {
    use crate::panes::settings::computer_permissions::scenes::{reading, usual};
    use crate::source::permission_setup::{Answer, Call, tests as mac};
    use crate::test_support::rect_of;
    use alfonso_core::wire::ability_access::Reader;
    let (mut rt, _, calls, listing, choosing) = stand_in("list.none", "setup_needed", "grant");
    let ability = Reader::Mail.ability();
    let mut list: Value = serde_json::from_str(&listing.borrow()).unwrap();
    let first = &mut list["result"]["abilities"][0];
    first["ability"] = json!(ability);
    first["title"] = json!("Mail");
    first["namespace"] = json!("mail");
    *listing.borrow_mut() = list.to_string();
    *choosing.borrow_mut() =
        ability_scenes::reply("setup_needed").replace("calendar.read", "mail.read");
    mac::on_mac(&mut rt);
    open_page(&mut rt);
    space(&mut rt, ability_key(ability, "check"));
    wait_for(&mut rt, "the permission check for the reader", |rt| {
        rt.state
            .data
            .permission_setup_reads
            .calls
            .as_ref()
            .is_some_and(|calls| calls.iter().any(|call| matches!(call, Call::Check(_))))
    });
    let checks: Vec<u64> = mac::calls(&mut rt)
        .into_iter()
        .filter_map(|call| match call {
            Call::Check(n) => Some(n),
            _ => None,
        })
        .collect();
    let [n] = checks[..] else {
        panic!("one check, not {checks:?}")
    };
    // Before macOS's own answer both buttons have their places already.
    let early = [
        ability_key(ability, "full-disk-access"),
        ability_key(ability, "read-again"),
        ability_key("@cortexkit/ability-contacts", "row"),
    ];
    let early_places = |rt: &Runtime<App>| {
        early
            .each_ref()
            .map(|key| rect_of(rt, key).map(|rect| [rect[0], rect[1]]))
    };
    wait_for(&mut rt, "both buttons before the answer", |rt| {
        early_places(rt).iter().all(Option::is_some)
    });
    settle(&mut rt, 10);
    let waiting = early_places(&rt);
    mac::answer(&mut rt, Answer::Read(n, Ok(reading(&usual("granted")))));
    let settings = ability_key(ability, "full-disk-access");
    let again = ability_key(ability, "read-again");
    wait_for(&mut rt, "both buttons", |rt| {
        unavailable::shows(rt, &settings) && unavailable::shows(rt, &again)
    });
    settle(&mut rt, 10);
    assert_eq!(early_places(&rt), waiting, "the answer moves nothing");
    (rt, calls, early)
}

/// A pointer press on Check again keeps keyboard focus without moving the
/// nearby controls, even when the reader still refuses after the check.
#[test]
fn waiting_controls_keep_the_mail_reader_retry_in_place() {
    let (mut rt, calls, [settings, again, next]) = mail_reader_controls();
    let reads = sent(&calls, Op::AbilityAccessChoices).len();
    rt.update(|s, _| s.data.agent_dialogs.held_choices = Some(Vec::new()));
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        &again,
        |_| sent(&calls, Op::AbilityAccessChoices).len() == reads + 1,
        |rt| {
            rt.update(|s, _| {
                for apply in s.data.agent_dialogs.held_choices.take().unwrap() {
                    apply(&mut s.data);
                }
            })
        },
        |rt| element(rt, |e| e.key.as_deref() == Some(&again) && !e.disabled).is_some(),
    );
    let keys = [settings.as_str(), again.as_str(), next.as_str()];
    assert!(
        seen.while_waiting_at(&keys).is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
    assert!(seen.after_reply().is_empty(), "{:?}", seen.after_reply());
    assert_eq!(sent(&calls, Op::AbilityAccessChoices).len(), reads + 1);
}

/// The person allowed Mail in System Settings, and the reader still can't read
/// it. The row goes on asking for System Settings, so its button stays, too; and
/// "Check again" keeps its place while it checks. Had it gone, the next row
/// would come under the pointer, and a second click would press that one.
#[test]
fn a_reader_that_still_refuses_keeps_its_buttons_in_their_place() {
    use crate::source::permission_setup::{Answer, Call, tests as mac};
    use crate::test_support::rect_of;
    let (mut rt, calls, [settings, again, next]) = mail_reader_controls();
    let places = |rt: &Runtime<App>| {
        [&settings, &again, &next].map(|key| rect_of(rt, key).map(|rect| [rect[0], rect[1]]))
    };
    let before = places(&rt);
    let reads = sent(&calls, Op::AbilityAccessChoices).len();
    let pressed = again.clone();
    rt.update(move |s, tx| {
        s.data.agent_dialogs.held_choices = Some(Vec::new());
        crate::ui::focus(tx, pressed)
    });
    settle(&mut rt, 2);
    crate::screen_tests::physical_return(&mut rt);
    let mut checking = false;
    for frame in 0..20 {
        settle(&mut rt, 1);
        checking |= element(&rt, |e| {
            e.key.as_deref() == Some(&again) && e.disabled && e.focused
        })
        .is_some();
        assert_eq!(places(&rt), before, "frame {frame} of the check");
    }
    assert!(
        checking,
        "the button says that it checks, and keeps the keyboard"
    );
    rt.update(|s, _| {
        for apply in s.data.agent_dialogs.held_choices.take().unwrap() {
            apply(&mut s.data);
        }
    });
    for frame in 0..5 {
        settle(&mut rt, 1);
        assert_eq!(places(&rt), before, "frame {frame} after the answer");
    }
    assert_eq!(sent(&calls, Op::AbilityAccessChoices).len(), reads + 1);
    assert!(element(&rt, |e| e.key.as_deref() == Some(&again) && !e.disabled).is_some());

    // The app itself is gone or changed: nothing can be offered for the list.
    // The pressed button stays where it was, and the row says why.
    let pressed = settings.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, pressed));
    settle(&mut rt, 2);
    mac::calls(&mut rt);
    crate::screen_tests::physical_return(&mut rt);
    let (resolve, n) = mac::only(&mut rt);
    assert!(matches!(resolve, Call::Resolve(..)), "{resolve:?}");
    let gone = alfonso_core::wire::permission_setup::NoFile::Unverified;
    mac::answer(&mut rt, Answer::File(n, Err(gone)));
    wait_for(&mut rt, "why no app can be offered", |rt| {
        let why = alfonso_core::panes::settings::computer_permissions::UNVERIFIED;
        element(rt, |e| e.text.as_deref() == Some(why)).is_some()
    });
    assert_eq!(places(&rt)[..2], before[..2], "the buttons stay in place");
    assert!(element(&rt, |e| e.key.as_deref() == Some(&settings) && e.disabled).is_some());
}

/// The details of the sample Alfonso, open, with Browser and Computer Use
/// answering its list with the pinned `list`, each choices read with
/// `choices` and each grant or revoke with `switch`, all by name of their
/// pinned replies.
fn window(
    list: &'static str,
    choices: &'static str,
    switch: &'static str,
) -> (Runtime<App>, String, Calls) {
    let (rt, id, calls, _) = window_listing(list, choices, switch);
    (rt, id, calls)
}

/// What the stand-in for Browser and Computer Use answers the list with,
/// which a test changes before the list is read again.
type Listing = Rc<RefCell<String>>;

/// As [`window`], with the list's answer held where the test can change
/// it.
fn window_listing(
    list: &'static str,
    choices: &'static str,
    switch: &'static str,
) -> (Runtime<App>, String, Calls, Listing) {
    let (rt, id, calls, listing, _) = stand_in(list, choices, switch);
    (rt, id, calls, listing)
}

/// As [`window_listing`], with the choices' answer held where the test can
/// change it too.
fn stand_in(
    list: &'static str,
    choices: &'static str,
    switch: &'static str,
) -> (Runtime<App>, String, Calls, Listing, Listing) {
    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let seen = calls.clone();
    let listing = Listing::new(RefCell::new(ability_scenes::reply(list).to_owned()));
    let choosing = Listing::new(RefCell::new(ability_scenes::reply(choices).to_owned()));
    let (lists, chooses) = (listing.clone(), choosing.clone());
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::AbilityAccessList => lists.borrow().clone(),
                Op::AbilityAccessChoices => chooses.borrow().clone(),
                Op::AbilityAccessGrant | Op::AbilityAccessRevoke => {
                    ability_scenes::reply(switch).to_owned()
                }
                Op::PluginAccessList => {
                    seen.borrow_mut().push((op, params));
                    return Ok(scenes::plugins_reply("granted").to_string().into_bytes());
                }
                _ => return default_reply(&seen, op, params),
            };
            seen.borrow_mut().push((op, params));
            Ok(reply.trim_end().as_bytes().to_vec())
        }));
    });
    // The details read the abilities as they open, which is only once the
    // test has set what they are answered.
    (rt, id, calls, listing, choosing)
}

/// Draws frames until `done` holds, failing after a second's worth.
fn wait_for(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if done(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("waited in vain for {what}");
}

fn page_open(rt: &Runtime<App>) -> bool {
    super::page_open(rt)
}

/// Opens the details, shows their Abilities page and waits for its rows.
fn open_page(rt: &mut Runtime<App>) {
    open_page_showing(rt, "Reminders");
}

/// The same for a list with the ability titled `title`.
fn open_page_showing(rt: &mut Runtime<App>, title: &str) {
    super::open_details(rt);
    crate::dialog::details::tests::turn_to(
        rt,
        alfonso_core::panes::details_dialog::window::Part::Tools,
    );
    wait_for(rt, "the page's tabs", page_open);
    crate::dialog::details::tests::press(rt, &tab_key(Tab::Abilities));
    wait_for(rt, "the page's abilities", |rt| text(rt, title));
}

fn note(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some("persona-config-note")).and_then(|e| e.text)
}

/// Gives the keyboard to the control `key` and presses `with` on it.
fn key_on(rt: &mut Runtime<App>, key: String, with: Key) {
    rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(rt, 3);
    rt.key(KeyEvent::from(with));
    settle(rt, 3);
}

fn space(rt: &mut Runtime<App>, key: String) {
    key_on(rt, key, Key::Text(" ".into()));
}

/// Opens the row of an ability that is on by the line under its name, once
/// that says what to choose or what is chosen, as the person does.
fn open_row(rt: &mut Runtime<App>, ability: &str) {
    wait_for(rt, "the way to its choices", |rt| {
        let row = unavailable::row(rt, ability);
        row.asks.is_some() || row.chosen.is_some()
    });
    let page = opened(&rt.state, crate::state::FIRST).expect("the page is open");
    if !one_list::is_open(page, ability) {
        key_on(rt, ability_key(ability, "reads"), Key::Enter);
    }
}

fn pick_key(option: &str) -> String {
    ability_key(CALENDAR, &format!("pick-calendar-{option}"))
}

fn save_with_check() -> String {
    computer_check::verify_to("Save")
}

/// Ticking Calendar reads its choices and opens its list, with nothing
/// picked; Save waits, naming the list, until a calendar is picked. Then
/// one press on Save, under the check's words, authorizes exactly one grant
/// that sends the digest and the pick as the choices gave them, once.
#[test]
fn turning_calendar_on_picks_a_calendar_and_save_grants_it_once() {
    let (mut rt, id, calls) = window("list.none", "choices.ungranted", "grant");
    open_page(&mut rt);
    assert_eq!(
        sent(&calls, Op::AbilityAccessList),
        [json!({"agent_id": id})]
    );
    assert!(text(&rt, "0 of 3 on"));
    assert!(
        sent(&calls, Op::AbilityAccessChoices).is_empty(),
        "opening the page reads no off ability's choices"
    );
    let check = element(&rt, |e| {
        e.key.as_deref() == Some(ability_key(CALENDAR, "check").as_str())
    })
    .expect("Calendar's check");
    assert_eq!(check.role, "switch");
    assert_eq!(check.label.as_deref(), Some("Calendar"));

    space(&mut rt, ability_key(CALENDAR, "check"));
    open_row(&mut rt, CALENDAR);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read") && text(rt, "Choose up to 2")
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [json!({"ability": CALENDAR, "agent_id": id})]
    );
    assert_eq!(
        note(&rt).as_deref(),
        Some("Choose at least one calendar first.")
    );
    let _ = crate::gate::take_authorized();
    crate::dialog::details::tests::press(&mut rt, SAVE);
    settle(&mut rt, 3);
    assert!(
        sent(&calls, Op::AbilityAccessGrant).is_empty(),
        "Save waits"
    );
    assert!(crate::gate::take_authorized().is_empty());

    space(&mut rt, pick_key(WORK_1));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(text(&rt, &save_with_check()));
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", super::page_done);
    let grant = json!({
        "ability": CALENDAR,
        "agent_id": id,
        "picks": {"calendar": [WORK_1]},
        "reach_digest": DIGEST,
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessGrant),
        std::slice::from_ref(&grant)
    );
    assert!(sent(&calls, Op::AbilityAccessRevoke).is_empty());
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(
        (authorized[0].kind, authorized[0].target.as_str()),
        (SAVE_KIND, id.as_str())
    );
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!([{"method": "ability_access.grant", "params": grant}])
    );
}

/// A declined check leaves Calendar off and says so on its row, which
/// keeps the person's tick; the app asks no second time on its own, and
/// reads the list again.
#[test]
fn a_declined_check_stays_on_the_row_and_is_never_asked_again() {
    let (mut rt, _, calls) = window("list.none", "choices.ungranted", "declined");
    open_page(&mut rt);
    space(&mut rt, ability_key(CALENDAR, "check"));
    open_row(&mut rt, CALENDAR);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read")
    });
    space(&mut rt, pick_key(WORK_1));
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the row's refusal", |rt| {
        text(
            rt,
            &format!("Calendar stays off. {}.", computer_check::DID_NOT_COMPLETE),
        )
    });
    settle(&mut rt, 30);
    assert!(page_open(&rt), "a refusal leaves the page open");
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
    assert!(text(&rt, &save_with_check()), "Save can try again");
    wait_for(&mut rt, "the list read again", |_| {
        sent(&calls, Op::AbilityAccessList).len() == 2
    });
}

#[test]
fn about_defers_choice_reads_until_the_abilities_tab_is_in_sight() {
    use alfonso_core::panes::details_dialog::window::Part;

    let (mut rt, id, calls) = window("list.granted", "choices.granted", "revoke");
    super::open_details(&mut rt);
    wait_for(
        &mut rt,
        "the list of abilities to land while About shows",
        |rt| {
            rt.state
                .data
                .configurations
                .of(&id)
                .is_some_and(|held| held.abilities.is_some())
        },
    );
    assert!(sent(&calls, Op::AbilityAccessChoices).is_empty());

    crate::dialog::details::tests::turn_to(&mut rt, Part::Tools);
    wait_for(&mut rt, "the page's tabs", page_open);
    assert!(sent(&calls, Op::AbilityAccessChoices).is_empty());
    crate::dialog::details::tests::press(&mut rt, &tab_key(Tab::Abilities));
    wait_for(&mut rt, "what Calendar reads", |rt| text(rt, READS_WORK));
    let expected = [json!({"ability": CALENDAR, "agent_id": id, "ask": false})];
    assert_eq!(sent(&calls, Op::AbilityAccessChoices), expected);

    crate::dialog::details::tests::turn_to(&mut rt, Part::About);
    let listed = sent(&calls, Op::AbilityAccessList).len();
    rt.update(move |s, _| source::read_page_again(&mut s.data, &id));
    wait_for(&mut rt, "the refreshed list on About", |_| {
        sent(&calls, Op::AbilityAccessList).len() > listed
    });
    assert_eq!(sent(&calls, Op::AbilityAccessChoices), expected);
}

// These are the specified reply shapes until tagged recordings of
// choices with ask:false are available.
fn quiet_choices_reply(rt: &mut Runtime<App>, calls: &Calls, reply: serde_json::Value) {
    let calls = calls.clone();
    rt.update(move |s, _| {
        let mut serve = s.data.agent_dialogs.calls.take().unwrap();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op == Op::AbilityAccessChoices && params["ask"] == false {
                calls.borrow_mut().push((op, params));
                return Ok(reply.to_string().into_bytes());
            }
            serve(op, params)
        }));
    });
}

#[test]
fn a_quiet_setup_needed_reply_leaves_the_closed_row_without_a_summary_or_refusal() {
    let (mut rt, id, calls) = window("list.granted", "choices.granted", "revoke");
    quiet_choices_reply(
        &mut rt,
        &calls,
        json!({"result": {
            "outcome": "ability_store_unavailable", "detail": {"reason": "setup_needed"}
        }}),
    );
    open_page(&mut rt);
    wait_for(&mut rt, "the answer that needed access", |rt| {
        let held = rt.state.data.configurations.of(&id);
        matches!(
            held.and_then(|held| held.choices.get(CALENDAR)),
            Some(ChoicesRead::SetupNotAsked)
        )
    });
    assert!(!text(&rt, READS_WORK));
    let reads = ability_key(CALENDAR, "reads");
    assert!(element(&rt, |e| e.key.as_deref() == Some(reads.as_str())).is_none());
    assert!(
        element(&rt, |e| e
            .text
            .as_deref()
            .is_some_and(|text| text.contains("needs access")))
        .is_none()
    );
    settle(&mut rt, 5);
    let quiet = json!({"agent_id": id, "ability": CALENDAR, "ask": false});
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        std::slice::from_ref(&quiet)
    );
    key_on(&mut rt, ability_key(CALENDAR, "more"), Key::Enter);
    wait_for(&mut rt, "the choices read on the press", |rt| {
        text(rt, READS_WORK)
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [quiet, json!({"agent_id": id, "ability": CALENDAR})]
    );
}

#[test]
fn an_old_service_rejects_ask_once_and_the_retry_keeps_the_summary() {
    let (mut rt, id, calls) = window("list.granted", "choices.granted", "revoke");
    rt.update(|s, _| {
        s.data.sign_ins_transport_epoch = Some(3);
        s.data.ability_choices_process = Some((
            3,
            subc_client_rs::RouteTargetPin {
                incarnation: "sample".into(),
                spawn: 1,
            },
        ));
    });
    quiet_choices_reply(
        &mut rt,
        &calls,
        json!({
            "outcome": "invalid_request", "detail": {"field": "/ask", "reason": "unknown_field"}
        }),
    );
    open_page(&mut rt);
    wait_for(&mut rt, "the summary after the compatibility retry", |rt| {
        text(rt, READS_WORK)
    });
    let quiet = json!({"agent_id": id, "ability": CALENDAR, "ask": false});
    let old = json!({"agent_id": id, "ability": CALENDAR});
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [quiet.clone(), old.clone()]
    );
    rt.update(move |s, _| source::read_page_again(&mut s.data, &id));
    wait_for(&mut rt, "another read on the same process", |_| {
        sent(&calls, Op::AbilityAccessChoices).len() == 3
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [quiet, old.clone(), old]
    );
}

/// An ability that is on has its choices read as the Abilities tab opens, and says
/// what it reads; that line opens its list, pre-ticked, and a changed pick
/// is a grant under the check's words. Unticking it is a revoke, with no
/// check.
#[test]
fn an_on_abilitys_reads_line_opens_its_list_and_unticking_revokes_it() {
    let (mut rt, id, calls) = window("list.granted", "choices.granted", "revoke");
    open_page(&mut rt);
    wait_for(&mut rt, "what Calendar reads", |rt| text(rt, READS_WORK));
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [json!({"ability": CALENDAR, "agent_id": id, "ask": false})],
        "only the ability that is on"
    );
    assert!(text(&rt, "1 of 3 on"));
    let reads = element(&rt, |e| {
        e.key.as_deref() == Some(ability_key(CALENDAR, "reads").as_str())
    })
    .expect("the reads line");
    assert_eq!(reads.role, "button");
    assert_eq!(
        reads.label.as_deref(),
        Some(ability_rules::change_label("Calendar").as_str())
    );
    key_on(&mut rt, ability_key(CALENDAR, "reads"), Key::Enter);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read")
    });
    space(&mut rt, pick_key(WORK_2));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(text(&rt, &save_with_check()));
    // Pressing it again folds the row and keeps what was picked in it.
    key_on(&mut rt, ability_key(CALENDAR, "reads"), Key::Enter);
    assert!(!text(&rt, "Calendars it may read"), "folded");
    assert_eq!(note(&rt).as_deref(), Some("1 change"));

    space(&mut rt, ability_key(CALENDAR, "check"));
    assert_eq!(note(&rt).as_deref(), Some("1 change"));
    assert!(!text(&rt, &save_with_check()), "a revoke needs no check");
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", super::page_done);
    assert_eq!(
        sent(&calls, Op::AbilityAccessRevoke),
        [json!({"ability": CALENDAR, "agent_id": id})]
    );
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
}
