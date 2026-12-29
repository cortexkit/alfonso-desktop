use serde_json::json;

use super::*;
use crate::panes::computers::{ThisComputer, card, this_computer};
use crate::wire::computers::{DeviceEvent, inventory, list_reply};

/// 24 December 2026, 14:50 UTC.
const NOW: i64 = 1_798_123_800_000;
const MINUTE: i64 = 60_000;
const DAY: i64 = 86_400_000;
const LAPTOP: &str = "Anna's laptop";
const PHONE: &str = "Ada's phone";

fn who(kind: Kind) -> Device {
    let name = match kind {
        Kind::Computer => LAPTOP,
        Kind::Phone => PHONE,
    };
    Device {
        fingerprint: "device".into(),
        name: name.into(),
        kind,
        fonsos: Vec::new(),
    }
}

fn at(kind: Kind, state: State) -> Removal {
    Removal {
        state,
        ..Removal::asked(who(kind), Way::GitHub)
    }
}

fn shown(kind: Kind, state: State) -> Page {
    page(&at(kind, state), false, Zone::Utc)
}

/// Every word of a page: its title, its lines and its buttons, the main one
/// in brackets.
fn words(page: &Page) -> (String, Vec<String>, Vec<String>) {
    let parts = page.parts.iter().map(|part| match part {
        Part::Line(words) | Part::Quiet(words) => words.clone(),
        Part::Compare(words) => format!("large: {}", words.expose()),
        Part::AnswerHere(words) => format!("{words} [{SHOW_REQUEST}]"),
        Part::Code(code) => format!("small: {code}"),
        Part::Keys => "keys".into(),
    });
    let buttons = page.buttons.iter().map(|button| {
        if button.strong {
            format!("[{}]", button.label)
        } else {
            button.label.into()
        }
    });
    (page.title.clone(), parts.collect(), buttons.collect())
}

fn assert_page(kind: Kind, state: State, title: &str, lines: &[&str], buttons: &[&str]) {
    let page = shown(kind, state.clone());
    let (said, parts, offered) = words(&page);
    assert_eq!(said, title, "{state:?}");
    assert_eq!(parts, lines, "{state:?}");
    assert_eq!(offered, buttons, "{state:?}");
    assert!(page.buttons.iter().filter(|button| button.strong).count() <= 1);
}

#[test]
fn every_step_says_and_offers_what_it_should() {
    for (kind, name) in [(Kind::Computer, LAPTOP), (Kind::Phone, PHONE)] {
        assert_page(
            kind,
            State::Asking,
            &format!("Remove {name}"),
            &["Asking the account service…"],
            &["Cancel"],
        );
        assert_page(
            kind,
            State::SignIn {
                phrase: Secret::new("K7QF-2MXD-R9TW"),
                until_ms: NOW + 15 * MINUTE,
            },
            "Sign in in your browser",
            &[
                "The page must show these words:",
                "large: K7QF-2MXD-R9TW",
                "If it shows others, close it and press Cancel.",
                "Nothing is removed before you verify it\u{2019}s you there. Good until 15:05.",
            ],
            &["Cancel", "Start over"],
        );
        let asks = format!(
            "Your account asks for approval on another of your devices. Say yes there, and \
             {name} is removed at once."
        );
        assert_page(
            kind,
            State::Approval {
                removes_at_ms: Some(NOW + 2 * DAY),
            },
            "Waiting for your yes",
            &[
                &asks,
                "Without an answer it’s removed by itself on 26 December, 14:50.",
            ],
            &["Close"],
        );
        // Held back by the account service, it has no time.
        assert_page(
            kind,
            State::Approval {
                removes_at_ms: None,
            },
            "Waiting for your yes",
            &[&asks],
            &["Close"],
        );
        assert_page(
            kind,
            State::Removing,
            &format!("Removing {name}…"),
            &[],
            &["Close"],
        );
        let removed = |both_gone, delivered| State::Removed {
            both_gone,
            delivered,
        };
        assert_page(
            kind,
            removed(true, true),
            &format!("{name} is removed"),
            &[
                "It can’t use your account or reach your other devices any more.",
                "keys",
            ],
            &["[Done]"],
        );
        assert_page(
            kind,
            removed(true, false),
            &format!("{name} is removed from your account"),
            &[
                "Devices that are switched off hear of it when they connect again.",
                "keys",
            ],
            &["[Done]"],
        );
        // Half removed says so, whoever has heard of it.
        for delivered in [true, false] {
            assert_page(
                kind,
                removed(false, delivered),
                &format!("{name} is only half removed"),
                &["It can’t reach your other devices any more, but it may still use your account."],
                &["Done", "[Try again]"],
            );
        }
        assert_page(
            kind,
            State::Unknown,
            "The account service didn’t answer",
            &[&format!(
                "Look at the list: if {name} still stands there, try again."
            )],
            &["Close", "[Try again]"],
        );
    }
}

#[test]
fn an_app_that_can_answer_the_request_offers_to_show_it() {
    let waits = at(
        Kind::Computer,
        State::Approval {
            removes_at_ms: None,
        },
    );
    let (_, parts, buttons) = words(&page(&waits, true, Zone::Utc));
    assert_eq!(
        parts.last().unwrap(),
        "You can answer it here, too. [Show the request]"
    );
    assert!(parts[0].contains("on your devices. Say yes on one of them,"));
    assert_eq!(buttons, ["Close"]);
}

#[test]
fn every_reason_says_why_nothing_was_removed() {
    let retry = Some(NOW - 30 * MINUTE);
    for (kind, name) in [(Kind::Computer, LAPTOP), (Kind::Phone, PHONE)] {
        let title = format!("{name} wasn’t removed");
        let unknown = "The account service gave a reason that this version doesn’t know.";
        for (reason, again, lines, button) in [
            (
                "expired",
                None,
                &["Nobody signed in in time."][..],
                "[Try again]",
            ),
            ("declined", None, &["You said no."], "[Try again]"),
            (
                "offline",
                None,
                &["The account service can’t be reached."],
                "[Try again]",
            ),
            (
                "too_many",
                retry,
                &["There were too many tries. You can try again at 14:20."],
                "Close",
            ),
            ("too_many", None, &["There were too many tries."], "Close"),
            (
                "this_computer",
                None,
                &[unknown, "small: this_computer"],
                "Close",
            ),
            ("made_up", None, &[unknown, "small: made_up"], "Close"),
        ] {
            let state = State::Refused(Reason::named(reason, again));
            assert!(!state.closes() && !state.on_way());
            assert_page(kind, state, &title, lines, &[button]);
        }
    }
    assert!(!State::Refused(Reason::Replaced).closes());
    let gone = || State::Refused(Reason::named("not_in_account", None));
    assert_page(
        Kind::Computer,
        gone(),
        "Anna's laptop is no longer in your account.",
        &[],
        &["[Done]"],
    );
    assert_page(
        Kind::Phone,
        gone(),
        "Ada's phone isn’t in your account",
        &["Unpair it to end its access to this computer."],
        &["[Done]"],
    );
    // It goes on where it was started again, so nothing says that it failed.
    assert_page(
        Kind::Computer,
        State::Refused(Reason::named("replaced", None)),
        "Remove Anna's laptop",
        &[
            "This removal was started again somewhere else, for example in a terminal. It goes on there.",
        ],
        &["Close"],
    );
    assert!(State::Refused(Reason::named("cancelled", None)).closes());
}

#[test]
fn the_question_names_what_ends_and_what_stays() {
    let held = Computers::default();
    let asked = question(&held, &who(Kind::Computer));
    assert_eq!(asked.title, "Remove Anna's laptop from your account?");
    assert_eq!(asked.lead, "For a computer you lost, sold or gave away.");
    let [(ends, loses), (stays, keeps)] = asked.blocks;
    assert_eq!(ends, "It can’t do this any more");
    assert_eq!(
        loses,
        [
            "Use your account: remote builds, GitHub events",
            "Reach your other computers and phones, or be reached by them",
        ]
    );
    assert_eq!(stays, "What stays on it");
    assert_eq!(
        keeps,
        [
            "Its files, and the keys and passwords that were synced to it. You see afterwards \
             which ones to change."
        ]
    );
    // A phone is no Fonso's home, whatever it is handed.
    let phone = question(
        &held,
        &Device {
            fonsos: vec!["Cedar".into()],
            ..who(Kind::Phone)
        },
    );
    assert_eq!(phone.title, "Remove Ada's phone from your account?");
    assert_eq!(phone.lead, "For a phone you lost, sold or gave away.");
    let [(_, loses), (_, keeps)] = phone.blocks;
    assert_eq!(loses, ["Use your account", "Reach your computers"]);
    assert_eq!(keeps.len(), 1);
    assert_eq!(
        ASK.map(|button| (button.label, button.strong)),
        [("Cancel", false), ("Continue in your browser", true)]
    );
}

#[test]
fn removing_the_main_computer_says_what_that_costs_the_others() {
    let asks = |hub: Option<&str>| {
        let mut held = Computers::default();
        held.apply_devices(DeviceEvent::Snapshot(crate::wire::computers::Inventory {
            hub: hub.map(str::to_owned),
            ..Default::default()
        }));
        question(&held, &who(Kind::Computer)).main
    };
    assert_eq!(asks(None), None);
    assert_eq!(asks(Some("another")), None);
    assert_eq!(
        asks(Some("device")).as_deref(),
        Some(
            "Anna's laptop is your main computer. Your other computers share no rooms, Fonso \
             moves or memories until you choose a new one."
        )
    );
}

#[test]
fn the_fonsos_are_named_up_to_three_and_counted_beyond() {
    let said = |names: &[&str]| {
        let device = Device {
            fonsos: names.iter().map(|name| name.to_string()).collect(),
            ..who(Kind::Computer)
        };
        let [_, (_, stays)] = question(&Computers::default(), &device).blocks;
        stays.get(1).cloned()
    };
    let they = |who: &str| {
        Some(format!(
            "{who}. They work on that computer and won’t show in this app any more."
        ))
    };
    assert_eq!(said(&[]), None);
    assert_eq!(
        said(&["Cedar"]).unwrap(),
        "Cedar, who works on that computer and won’t show in this app any more."
    );
    assert_eq!(said(&["Cedar", "Mae"]), they("Cedar and Mae"));
    assert_eq!(said(&["Cedar", "Mae", "Abel"]), they("Cedar, Mae and Abel"));
    assert_eq!(
        said(&["Cedar", "Mae", "Abel", "Clio", "Alma", "Celia"]),
        they("Cedar, Mae and 4 more")
    );
}

#[test]
fn a_press_names_the_device_and_the_way_to_sign_in() {
    for (way, named) in [
        (Way::GitHub, "github"),
        (Way::Google, "google"),
        (Way::Apple, "apple"),
        (Way::Passkey, "passkey"),
        (Way::Email, "email"),
    ] {
        let operation = start("device", way);
        assert_eq!(operation.kind, "callosum.account_removal_start");
        assert_eq!(operation.target, "device");
        assert_eq!(operation.choice, named);
    }
    let operation = cancel("removal-1");
    assert_eq!(operation.kind, "callosum.account_removal_cancel");
    assert_eq!(operation.target, "removal-1");
}

#[test]
fn the_way_used_last_stands_first_among_those_the_account_has() {
    let words = |account: Option<&[Way]>, last| {
        ways(account, last)
            .into_iter()
            .map(way_words)
            .collect::<Vec<_>>()
    };
    let all = ["GitHub", "Google", "Apple", "a passkey", "an emailed code"];
    assert_eq!(words(None, None), all);
    // An account with no way at all can't be: the read said nothing useful.
    assert_eq!(words(Some(&[]), None), all);
    assert_eq!(
        words(None, Some(Way::Apple)),
        ["Apple", "GitHub", "Google", "a passkey", "an emailed code"]
    );
    assert_eq!(
        words(Some(&[Way::Email]), Some(Way::GitHub)),
        ["an emailed code"]
    );
    assert_eq!(
        words(Some(&[Way::Passkey, Way::GitHub]), Some(Way::Passkey)),
        ["a passkey", "GitHub"]
    );
}

/// This computer, a paired laptop, an office that isn't paired, an old
/// computer the account has removed, a paired phone, one that was unpaired
/// and a desktop app.
/// The name of the device with this id: a name that only repeats the id
/// would count as none.
fn named(id: &str) -> String {
    format!("My {id}")
}

fn held() -> Computers {
    let device = |id: &str, class: &str, trust: &str| {
        json!({
            "fingerprint": id, "device_class": class, "name": named(id),
            "platform": "ios", "trust": trust, "tunnel": "established",
        })
    };
    let reply = json!({
        "self": { "fingerprint": "here", "account_name": "Studio" },
        "devices": [
            device("laptop", "computer", "verified"),
            device("phone", "phone", "verified"),
            device("unpaired-phone", "phone", "tombstoned"),
            device("app", "app", "verified"),
        ],
    });
    let mut held = Computers::default();
    held.apply_devices(DeviceEvent::Snapshot(
        inventory(&serde_json::to_vec(&reply).unwrap()).unwrap().0,
    ));
    let row = |id: &str, state: &str| json!({ "fingerprint": id, "name": named(id), "platform": "macos", "state": state });
    let list = json!({ "registry": "synced", "devices": [
        row("laptop", "paired"), row("office", "available"), row("old", "unavailable"),
    ]});
    held.apply_read(list_reply(&serde_json::to_vec(&list).unwrap()));
    held
}

#[test]
fn only_other_computers_and_paired_phones_can_be_removed() {
    let held = held();
    let ThisComputer { fingerprint, .. } = this_computer(&held).unwrap();
    for id in [
        LOCAL_ROW,
        &fingerprint,
        "old",
        "unpaired-phone",
        "app",
        "made-up",
    ] {
        assert_eq!(device(&held, id), None, "{id}");
    }
    for (id, kind) in [
        ("laptop", Kind::Computer),
        ("office", Kind::Computer),
        ("phone", Kind::Phone),
    ] {
        let found = device(&held, id).unwrap();
        assert_eq!((found.name, found.kind), (named(id), kind));
    }
}

/// A button's words, its key and whether it can be pressed.
type Pressable = (String, Option<&'static str>, bool);

/// The row of the computer `id` as drawn with a removal at `state`: its
/// summary and its buttons.
fn row(id: &str, state: Option<&State>) -> (String, Vec<Pressable>) {
    let held = held();
    let list = held.read.as_ref().unwrap().as_ref().unwrap();
    let computer = list.devices.iter().find(|d| d.fingerprint == id).unwrap();
    let device = details(held.inventory.as_ref(), id);
    let mut card = card(computer, device, true, "Studio", false, NOW, Zone::Utc);
    into_row(&mut card, &held, id, state);
    let buttons = card.detail.unwrap().buttons;
    (
        card.summary,
        buttons
            .into_iter()
            .map(|button| (button.label, button.cap, button.enabled))
            .collect(),
    )
}

#[test]
fn the_button_stands_last_on_every_row_but_this_computers_and_a_removed_ones() {
    let (summary, buttons) = row("laptop", None);
    assert_eq!(summary, "macOS · Connected");
    let button = |words: &str, key, enabled| (words.to_owned(), Some(key), enabled);
    assert_eq!(
        buttons,
        [
            button("Add a phone or app to My laptop", "a", true),
            ("Unpair My laptop".to_owned(), None, true),
            button("Remove from your account…", "t", true),
        ]
    );
    let (summary, buttons) = row("office", None);
    assert_eq!(summary, "macOS · Not paired");
    assert_eq!(buttons, [button("Remove from your account…", "t", true)]);
    let (summary, buttons) = row("old", None);
    assert_eq!(summary, "macOS · Removed from the account");
    assert!(buttons.is_empty());
}

#[test]
fn a_row_says_how_its_removal_stands_and_turns_its_other_buttons_off() {
    let sign_in = State::SignIn {
        phrase: Secret::new("K7QF"),
        until_ms: NOW,
    };
    let approval = State::Approval {
        removes_at_ms: None,
    };
    let held = held();
    for (state, words) in [
        // Nothing has begun yet, so the row says what it said before.
        (State::Asking, None),
        (sign_in, Some("Being removed, sign in in your browser")),
        (approval, Some("Being removed, waits for your yes")),
        (State::Removing, Some("Being removed")),
    ] {
        let (summary, buttons) = row("laptop", Some(&state));
        let said = words.unwrap_or("Connected");
        assert_eq!(summary, format!("macOS · {said}"));
        let off: Vec<_> = buttons.iter().map(|(_, _, enabled)| *enabled).collect();
        assert_eq!(off, [false, false, true]);
        assert_eq!(buttons[2].0, "Show the removal…");
        assert_eq!(
            phone_summary(&held, "phone", Some(&state)),
            words.map(|words| format!("Phone · iOS · {words}"))
        );
    }
    // Once it ended the row is as before, and a removal can be asked for.
    for state in [State::Unknown, State::Refused(Reason::Expired)] {
        assert_eq!(row("laptop", Some(&state)), row("laptop", None));
        assert_eq!(phone_summary(&held, "phone", Some(&state)), None);
    }
}

fn key(action: &str, provider: Option<&str>, done: bool) -> KeyRow {
    KeyRow {
        id: "key".into(),
        name: "A key".into(),
        provider: provider.map(|name| Provider {
            id: name.to_lowercase(),
            name: name.into(),
        }),
        action: KeyAction::named(action),
        done,
    }
}

#[test]
fn each_key_says_what_to_do_about_it() {
    let anywhere = "Change it where you got it from.";
    for (action, provider, said) in [
        ("change_key", Some("Anthropic"), "Change it at Anthropic"),
        ("change_key", None, anywhere),
        (
            "sign_in_again",
            Some("GitHub"),
            "Sign out at GitHub, then sign in again here",
        ),
        ("make_new_key", Some("GitHub"), "Make a new key"),
        ("make_new_key", None, "Make a new key"),
        ("made_up", Some("GitHub"), anywhere),
    ] {
        assert_eq!(key(action, provider, false).words(), said, "{action}");
    }
    assert_eq!(
        only_there(LAPTOP),
        "Keys that were kept only on Anna's laptop aren’t on this list."
    );
}

#[test]
fn a_long_list_of_keys_shows_three_and_counts_the_others() {
    assert_eq!(rows_shown(4, false), (4, None));
    assert_eq!(rows_shown(5, false), (3, Some("2 more…".into())));
    assert_eq!(rows_shown(9, false), (3, Some("6 more…".into())));
    assert_eq!(rows_shown(9, true), (9, None));
}

#[test]
fn sign_ins_leads_back_to_the_keys_for_thirty_days_until_all_are_done() {
    let line = |keys: Keys, now: i64| {
        let mut removal = at(
            Kind::Computer,
            State::Removed {
                both_gone: true,
                delivered: true,
            },
        );
        removal.removed_at_ms = Some(NOW);
        removal.keys = keys;
        assert_eq!(
            removal.has_keys_to_change(now),
            removal.keys_line(now).is_some()
        );
        removal.keys_line(now)
    };
    let rows = |open: usize| {
        let mut rows = vec![key("change_key", None, false); open];
        rows.push(key("change_key", None, true));
        Keys::Rows(rows)
    };
    assert_eq!(
        line(rows(6), NOW).unwrap(),
        "6 keys to change after Anna's laptop was removed"
    );
    assert_eq!(
        line(rows(1), NOW + 30 * DAY - 1).unwrap(),
        "1 key to change after Anna's laptop was removed"
    );
    assert_eq!(line(rows(1), NOW + 30 * DAY), None);
    assert_eq!(line(rows(0), NOW), None);
    // Without the vault's answer there is no number to say.
    assert_eq!(line(Keys::Reading, NOW), None);
    assert_eq!(line(Keys::Unanswered, NOW), None);
}
