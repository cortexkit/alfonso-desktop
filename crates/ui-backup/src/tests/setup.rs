use super::*;
use alfonso_core::panes::backup::setup::{AT_LIMIT, Limit};
use rune::ElementInfo;

const WIDE: (f32, f32) = (1280., 800.);
const LOW: (f32, f32) = (980., 640.);
const TURN_ON: &str = "button:setup-turn-on";
const OTHER: &str = "button:setup-other";
const USE_KEY: &str = "button:setup-use-key";
const USE_BACKUPS: &str = "button:setup-use-backups";
const PAIR: &str = "button:setup-pair";
const UNKNOWN: &str = "button:setup-unknown-computer";
const ASK_AGAIN: &str = "button:setup-ask-again";
const COPY: &str = "button:setup-copy-command";
const OWN_BACKUP: &str = "button:setup-own-backup";
const FELL_OUT: &str = "Not backing up · last backup 3 days ago";
const ALLOWED: &[&str] = &[
    TURN_ON,
    OTHER,
    USE_KEY,
    USE_BACKUPS,
    PAIR,
    UNKNOWN,
    ASK_AGAIN,
    COPY,
    OWN_BACKUP,
    "button:setup-cancel",
    "button:setup-create-key",
    "button:setup-retry",
    "button:setup-sign-in",
    "setup-storage-choice",
];

fn show(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| scenes::setup::show(s, name));
    until(&mut rt, |rt| boxed(rt, "head").is_some());
    settle(&mut rt, 3);
    rt
}

#[test]
fn backup_setup_scenes_draw_the_right_controls_and_page() {
    for (name, status, controls) in [
        (
            "off",
            "Backup is off",
            &["setup-storage-choice", TURN_ON][..],
        ),
        (
            "off-declined",
            "Backup is off",
            &["setup-storage-choice", TURN_ON][..],
        ),
        (
            "needs-key",
            "Backup is off",
            &["button:setup-create-key"][..],
        ),
        ("waiting", "Turning on backup", &["button:setup-cancel"][..]),
        ("setting-up", "Turning on backup", &[]),
        ("needs-approval", "Backup is off", &[PAIR, UNKNOWN][..]),
        ("unknown-computer", "Backup is off", &[PAIR, UNKNOWN][..]),
        ("failed", "Backup is off", &["button:setup-retry"][..]),
        ("other-off", "Backup is off", &[OTHER][..]),
        (
            "other-dialog",
            "Backup is off",
            &[OTHER, "setup-storage-choice", TURN_ON][..],
        ),
        (
            "first-run",
            "Backup is on. The first backup is running.",
            &[],
        ),
        ("join-ready", "Backup is off", &[USE_BACKUPS][..]),
        ("join-declined", "Backup is off", &[USE_BACKUPS][..]),
        ("join-away", "Backup is off", &[]),
        ("join-away-two", "Backup is off", &[]),
        ("join-away-three", "Backup is off", &[]),
        ("join-unavailable", "Backup is off", &[]),
        ("join-unavailable-and-away", "Backup is off", &[]),
        ("join-looking", "Backup is off", &[]),
        ("join-pair", "Backup is off", &[PAIR, UNKNOWN][..]),
        ("join-pair-unnamed", "Backup is off", &[PAIR, UNKNOWN][..]),
        (
            "join-waiting",
            "Turning on backup",
            &["button:setup-cancel"][..],
        ),
        (
            "join-interrupted",
            "Turning on backup",
            &["button:setup-cancel"][..],
        ),
        (
            "join-ready-dialog",
            "Backup is off",
            &[OTHER, USE_BACKUPS][..],
        ),
        ("back-removed", FELL_OUT, &[USE_BACKUPS][..]),
        ("back-keys", FELL_OUT, &[USE_BACKUPS][..]),
        ("back-waiting", FELL_OUT, &[USE_BACKUPS][..]),
        ("back-alone", FELL_OUT, &[]),
        ("back-disagree", FELL_OUT, &[USE_BACKUPS][..]),
        ("back-disagree-old", FELL_OUT, &[USE_BACKUPS][..]),
        ("back-disagree-only", FELL_OUT, &[ASK_AGAIN, COPY][..]),
        ("back-replacing", "Turning on backup", &[]),
        ("copied", "Paused", &[OWN_BACKUP][..]),
        ("copied-waiting", "Paused", &["button:setup-cancel"][..]),
        ("copied-declined", "Paused", &[OWN_BACKUP][..]),
        ("copied-nobody-can-confirm", "Paused", &[OWN_BACKUP][..]),
        ("copied-dialog", "Backups are paused", &[][..]),
        ("copied-long-dialog", "Backups are paused", &[][..]),
    ] {
        let rt = show(name, WIDE);
        assert!(shows(&rt, status), "missing {status:?} in {name}");
        for id in ALLOWED {
            assert_eq!(
                boxed(&rt, id).is_some(),
                controls.contains(id),
                "{name}: {id}"
            );
        }
        let full_page = matches!(
            name,
            "other-off"
                | "other-dialog"
                | "first-run"
                | "join-ready-dialog"
                | "copied-dialog"
                | "copied-long-dialog"
        );
        for id in ["points", "computers", "button:pause", "storage", "recovery"] {
            assert_eq!(boxed(&rt, id).is_some(), full_page, "{name}: {id}");
        }
        assert_eq!(boxed(&rt, "backup-setup").is_some(), !full_page, "{name}");
        assert_eq!(
            boxed(&rt, "setup-dialog-body").is_some(),
            matches!(
                name,
                "other-dialog" | "join-ready-dialog" | "copied-dialog" | "copied-long-dialog"
            ),
            "{name}"
        );
        assert_eq!(
            boxed(&rt, "setup-unknown-computer-note").is_some(),
            name == "unknown-computer",
            "{name}"
        );
        if name == "waiting" {
            assert_shows(
                &rt,
                &[
                    "Verify it’s you",
                    "Verify it\u{2019}s you on Studio, or in Alfonso on your phone.",
                    "Open until 14:32.",
                ],
            );
        }
        if name == "first-run" {
            assert_shows(
                &rt,
                &["No restore points yet.", "No backup yet · 0 restore points"],
            );
            assert!(!shows(&rt, "Last backup today at 08:00 · 2 restore points"));
        }
        if name == "off-declined" {
            assert_shows(&rt, &["You declined, so nothing changed."]);
        }
        if name.starts_with("copied") && name != "copied-dialog" && name != "copied-long-dialog" {
            assert!(!shows(
                &rt,
                "Your Fonsos, chats, memories, settings and saved keys, all encrypted."
            ));
            assert_eq!(
                boxed(&rt, "setup-verify-badge").is_some(),
                name != "copied-waiting",
                "{name}: check badge beside the own-backup button only"
            );
        }
        if name == "copied" {
            assert_shows(
                &rt,
                &[
                    "This computer looks like a copy of another one",
                    "The other one already uses this backup, so backups are paused here. Go on, and this computer gets a backup of its own. The other one keeps what it has.",
                    "Give this computer its own backup",
                ],
            );
        }
        if name == "copied-waiting" {
            assert_shows(
                &rt,
                &["Verify it’s you", "Answer the question on this computer."],
            );
            assert!(!shows(&rt, "Give this computer its own backup"));
        }
        if name == "copied-declined" {
            assert_shows(&rt, &["You said no. You can try again in a moment."]);
            let button = rt
                .elements()
                .into_iter()
                .find(|e| e.test_id.as_deref() == Some(OWN_BACKUP))
                .unwrap();
            assert!(button.disabled, "the button rests off after a no");
        }
        if name == "copied-nobody-can-confirm" {
            assert_shows(
                &rt,
                &["This computer can’t ask you to verify it’s you, so nothing was changed."],
            );
            let button = rt
                .elements()
                .into_iter()
                .find(|e| e.test_id.as_deref() == Some(OWN_BACKUP))
                .unwrap();
            assert!(!button.disabled);
        }
        if name == "copied-dialog" || name == "copied-long-dialog" {
            assert!(boxed(&rt, OWN_BACKUP).is_none());
            assert!(boxed(&rt, "button:setup-cancel").is_none());
            assert!(shows(&rt, "Open Alfonso on studio to go on.") || name == "copied-long-dialog");
        }
        let words: &[&str] = match name {
            "off" => &["At the limit, new backups stop and nothing is deleted."],
            "needs-key" => &[
                "Create your recovery key first. With a later version of CortexKit, it can bring your backups back even if you lose every computer.",
            ],
            "join-ready" => &[
                "Use them here too, and this computer is backed up with them. Every computer in your backup can read everything in it.",
                "The storage limit stays as it is and counts for all computers in your backup.",
                "Use these backups",
            ],
            "join-declined" => &["You declined, so nothing changed."],
            "join-away" => &[
                "Turn on Studio to use them here. This page goes on by itself when it’s back.",
                "Last seen today at 09:12.",
                "Is Studio gone for good? Alfonso can’t open its backups with your recovery key yet.",
            ],
            "join-away-two" => &[
                "Turn on Studio or Mini to use them here.",
                "Studio was last seen today at 09:12.",
            ],
            "join-away-three" => &[
                "Turn on one of your other computers to use them here.",
                "Studio was last seen today at 09:12.",
            ],
            "join-unavailable" => &[
                "Mini is on, but it can’t share its backups yet. Update CortexKit on Mini, then this page goes on by itself.",
            ],
            "join-unavailable-and-away" => &[
                "Turn on Studio to use them here. This page goes on by itself when it’s back.",
                "Mini is on, but it can’t share its backups yet. Update CortexKit on Mini, then this page goes on by itself.",
                "Last seen today at 09:12.",
            ],
            "join-looking" => &[
                "Your account already has backups from Studio, since 3 December.",
                "Looking for your other computers…",
            ],
            "join-pair" => &[
                "Pair this computer with one of your computers that backs up first. Both screens show a six-digit code; check that they match. Then you can use the backups here.",
                "Pair with another computer…",
                "Are all computers of this backup gone for good? Alfonso can’t open the backups with your recovery key yet.",
            ],
            "join-pair-unnamed" => &[
                "Your account already has backups from another computer, since 3 December.",
                "Pair this computer with one of your computers that backs up first. Both screens show a six-digit code; check that they match. Then you can use the backups here.",
                "Pair with another computer…",
                "Are all computers of this backup gone for good? Alfonso can’t open the backups with your recovery key yet.",
            ],
            "join-waiting" => &[
                "Verify it’s you",
                "Verify it\u{2019}s you on Studio, or in Alfonso on your phone.",
                "You can answer until tomorrow at 14:32.",
            ],
            "join-interrupted" => &[
                "Waiting for Studio…",
                "Turn it on again, and this goes on by itself.",
                "Cancel",
            ],
            "join-ready-dialog" => &[
                "Back up Laptop",
                "Use them on Laptop too, and Laptop is backed up with them. Every computer in your backup can read everything in it.",
            ],
            "back-removed" => &[
                "This computer was removed from your backups.",
                "Home Desk hands over the backup keys.",
            ],
            "back-keys" => &[
                "This computer lost its backup keys.",
                "Home Desk hands over the backup keys.",
            ],
            "back-waiting" => &[
                "This computer was removed from your backups.",
                "A backup from Mon 21 Sep 2026 at 14:13 that wasn’t uploaded yet is replaced by a new one.",
            ],
            "back-alone" => &[
                "This computer lost its backup keys. No other computer has them. Your recovery key can bring your backups back with a later version of CortexKit.",
            ],
            "back-disagree" | "back-disagree-old" => &[
                "These two computers know different histories of your account, so nothing was changed. Try another computer.",
                "Work Desk hands over the backup keys.",
            ],
            "back-disagree-only" => &[
                "These two computers know different histories of your account, so nothing was changed. Run ck doctor --issue to report it.",
                "ck doctor --issue",
                "Home Desk hands over the backup keys.",
            ],
            "back-replacing" => &[
                "Waiting for the Credential Vault…",
                "It’s locked or still starting. This goes on by itself once it answers.",
            ],
            _ => &[],
        };
        assert_shows(&rt, words);
        if matches!(name, "back-disagree" | "back-disagree-old") {
            let button = rt
                .elements()
                .into_iter()
                .find(|e| e.test_id.as_deref() == Some(USE_BACKUPS))
                .unwrap();
            assert_eq!(button.disabled, name == "back-disagree-old", "{name}");
        }
    }
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key: key.clone(),
        mods: Mods::default(),
    });
    rt.frame(0.);
    rt.key_up(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

#[test]
fn backup_the_first_card_offers_only_storage_choices_within_the_account_maximum() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        scenes::setup::show(s, "off");
        s.data.backup.usage =
            Some(serde_json::from_value(json!({"maxQuotaBytes": 25_000_000_000_u64})).unwrap());
    });
    until(&mut rt, |rt| boxed(rt, "setup-storage-choice").is_some());
    assert_shows(&rt, &["10 GB", "25 GB"]);
    assert!(!shows(&rt, "50 GB"));
    let turn_on = rt
        .elements()
        .into_iter()
        .find(|e| e.test_id.as_deref() == Some(TURN_ON) && !e.exiting)
        .unwrap();
    assert!(turn_on.disabled);
}

fn tab_to(rt: &mut Runtime<App>, control: &str) {
    for _ in 0..80 {
        if rt.elements().iter().any(|e| {
            e.focused
                && !e.exiting
                && (e.test_id.as_deref() == Some(control) || e.path.contains(control))
        }) {
            return;
        }
        key(rt, Key::Tab);
    }
    panic!("Tab never reached {control}");
}

#[test]
fn backup_setup_keyboard_selects_a_limit_and_reaches_turn_on() {
    let mut rt = show("off", WIDE);
    tab_to(&mut rt, "backup-setup-storage");
    for limit in [Limit::TwentyFive, Limit::Ten] {
        key(&mut rt, Key::Left);
        assert_eq!(own(&rt.state, FIRST).setup_choice.limit, limit);
    }
    assert_shows(&rt, &[AT_LIMIT]);
    tab_to(&mut rt, TURN_ON);
    key(&mut rt, Key::Enter);
    assert_boxes(&rt, &[TURN_ON]);
}

#[test]
fn backup_setup_return_opens_the_peer_dialog_and_reaches_its_footer() {
    let mut rt = show("other-off", WIDE);
    tab_to(&mut rt, OTHER);
    key(&mut rt, Key::Enter);
    assert!(
        shows_the_setup_dialog(&rt),
        "Return did not open the peer’s backup setup dialog"
    );
    until(&mut rt, |rt| boxed(rt, "setup-dialog-body").is_some());
    assert_shows(&rt, &["Back up Test VM"]);
    tab_to(&mut rt, "backup-setup-storage");
    tab_to(&mut rt, TURN_ON);
    key(&mut rt, Key::Enter);
    assert_boxes(&rt, &["setup-dialog-body", TURN_ON]);
}

#[test]
fn backup_setup_return_and_space_toggle_the_unknown_computer_warning() {
    let mut rt = show("needs-approval", LOW);
    tab_to(&mut rt, UNKNOWN);
    key(&mut rt, Key::Enter);
    assert_boxes(&rt, &["setup-unknown-computer-note"]);
    key(&mut rt, Key::Text(" ".into()));
    assert!(
        !own(&rt.state, rt.state.windows.first_id())
            .setup_choice
            .unknown_computer,
        "Space did not fold the warning"
    );
    until(&mut rt, |rt| {
        boxed(rt, "setup-unknown-computer-note").is_none()
    });
}

/// A scene has no engram behind it: its buttons are drawn and can be
/// reached and pressed, and nothing changes.
#[test]
fn backup_setup_commands_in_a_scene_are_reached_by_keys_and_send_nothing() {
    for (name, id) in [
        ("off", TURN_ON),
        ("waiting", "button:setup-cancel"),
        ("failed", "button:setup-retry"),
        ("join-ready", USE_BACKUPS),
        ("join-waiting", "button:setup-cancel"),
        ("join-interrupted", "button:setup-cancel"),
        ("join-ready-dialog", USE_BACKUPS),
        ("back-disagree-only", COPY),
        ("back-disagree-only", ASK_AGAIN),
    ] {
        let mut rt = show(name, WIDE);
        take_attempted();
        let before = rt.state.data.backup.setup.clone();
        let peers = rt.state.data.backup.peers.clone();
        tab_to(&mut rt, id);
        key(&mut rt, Key::Enter);
        assert_boxes(&rt, &[id]);
        assert!(take_attempted().is_empty(), "{name}");
        assert_eq!(rt.state.data.backup.setup, before, "{name}");
        assert_eq!(rt.state.data.backup.peers, peers, "{name}");
        assert_eq!(
            rt.state.windows.first().dialog.is_some(),
            name == "join-ready-dialog"
        );
    }
}

fn inside([x, y, w, h]: [f32; 4], [left, top, width, height]: [f32; 4]) -> bool {
    x >= left - 0.5 && y >= top - 0.5 && x + w <= left + width + 0.5 && y + h <= top + height + 0.5
}

#[test]
fn backup_setup_stays_whole_at_980_by_640() {
    for (name, root_id, action) in [
        ("off", "backup-setup", TURN_ON),
        ("needs-approval", "backup-setup", UNKNOWN),
        ("other-dialog", "setup-dialog-body", TURN_ON),
        ("join-ready", "backup-setup", USE_BACKUPS),
        ("join-pair-unnamed", "backup-setup", PAIR),
        ("join-pair", "backup-setup", UNKNOWN),
        ("join-ready-dialog", "setup-dialog-body", USE_BACKUPS),
        ("copied", "backup-setup", OWN_BACKUP),
        ("copied-waiting", "backup-setup", "button:setup-cancel"),
        ("copied-declined", "backup-setup", OWN_BACKUP),
        ("copied-nobody-can-confirm", "backup-setup", OWN_BACKUP),
    ] {
        let rt = show(name, LOW);
        let elements = rt.elements();
        let root = elements
            .iter()
            .find(|e| e.test_id.as_deref() == Some(root_id))
            .unwrap();
        let viewport = if matches!(name, "other-dialog" | "join-ready-dialog") {
            elements
                .iter()
                .find(|e| e.key.as_deref() == Some(alfonso_desktop::dialog::SURFACE))
                .unwrap()
                .rect
        } else {
            boxed(&rt, "setup-scroll").unwrap()
        };
        let prefix = format!("{}/", root.path);
        assert!(
            inside(root.rect, viewport),
            "{name}: card outside {viewport:?}"
        );
        assert!(root.rect[2] <= 560.);
        let mut text_count = 0;
        for el in elements
            .iter()
            .filter(|e| !e.exiting && e.path.starts_with(&prefix) && e.text.is_some())
        {
            let [w, h] = el.text_size.expect("visible text is laid out");
            let [x, y, ..] = el.rect;
            let words = [x + el.inset[0], y + el.inset[1], w, h];
            assert!(
                inside(words, root.rect),
                "{name}: {:?} at {words:?} is outside {:?}",
                el.text,
                root.rect
            );
            text_count += 1;
        }
        let min_text = if name.starts_with("copied") { 4 } else { 6 };
        assert!(
            text_count >= min_text,
            "{name}: not enough of the card was visited"
        );
        assert!(
            inside(boxed(&rt, action).unwrap(), viewport),
            "{name}: action outside the viewport"
        );
        if name.starts_with("join-") {
            for id in [USE_BACKUPS, PAIR, USE_KEY, UNKNOWN] {
                if let Some(rect) = boxed(&rt, id) {
                    assert!(
                        inside(rect, viewport),
                        "{name}: {id} at {rect:?} is outside {viewport:?}"
                    );
                }
            }
        }
        if name == "other-dialog" {
            let foot = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(alfonso_desktop::dialog::FOOT))
                .unwrap();
            assert!(
                inside(boxed(&rt, action).unwrap(), foot.rect),
                "dialog action is not in its foot"
            );
        }
    }
}

#[test]
fn backup_setup_absent_preserves_the_restore_page_element_tree() {
    let mut rt = scene("rest");
    let tree = |rt: &Runtime<App>| {
        let elements = rt.elements();
        let prefix = elements
            .iter()
            .find(|e| e.test_id.as_deref() == Some("head"))
            .and_then(|e| e.path.rsplit_once('/'))
            .unwrap()
            .0
            .to_owned()
            + "/";
        elements
            .into_iter()
            .filter(|e| !e.exiting && e.path.starts_with(&prefix))
            .map(legacy_element)
            .collect::<Vec<_>>()
    };
    let before = tree(&rt);
    assert!(before.len() > 25);
    rt.update(|s, _| {
        s.data
            .backup
            .setup
            .notice(Some(alfonso_core::wire::backup::setup::Setup {
                state: alfonso_core::wire::backup::setup::State::SettingUp,
                ..Default::default()
            }));
    });
    until(&mut rt, |rt| boxed(rt, "backup-setup").is_some());
    rt.update(|s, _| {
        s.data.backup.setup.notice(None);
    });
    until(&mut rt, |rt| boxed(rt, "points").is_some());
    settle(&mut rt, 3);
    assert_eq!(tree(&rt), before);
}

/// What the page does with `overview_copied` when nothing is known of the setup,
/// as with a Backup and Restore that can't tell it: no setup card, and
/// `state: "failing"` keeps its usual head and engram's own `sentence` in the
/// notice, so nothing looks healthy or silent about why.
#[test]
fn backup_copied_without_a_known_setup_keeps_the_failing_page_and_sentence() {
    let all: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/engram-backup-join-v1/copied.json"
    ))
    .unwrap();
    let overview: alfonso_core::wire::backup::Overview = alfonso_core::wire::backup::answer(
        Ok(serde_json::to_vec(&all["overview_copied"]["reply"]).unwrap()),
        "overview_copied",
    )
    .unwrap();
    let sentence = overview.sentence.clone().unwrap();
    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| {
        // What `source::backup::apply` stores then: `Standing` is told no
        // setup, and the overview stays whole.
        s.data.backup.setup = alfonso_core::panes::backup::attempt::Standing::default();
        s.data.backup.overview = Some(overview);
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    });
    until(&mut rt, |rt| boxed(rt, "notice").is_some());
    settle(&mut rt, 3);
    assert_eq!(boxed(&rt, "backup-setup"), None);
    assert!(boxed(&rt, "notice").is_some());
    assert_shows(&rt, &[sentence.as_str(), "Not backing up · no backup yet"]);
    assert_eq!(boxed(&rt, "button:pause"), None);
    assert_eq!(boxed(&rt, "button:resume"), None);
}

/// Whoever deleted their account finds the offer of a new computer, and above
/// it that their backups are gone. An ordinary offer has nothing above it.
#[test]
fn a_deleted_account_is_named_above_the_offer_to_start_again() {
    let mut rt = show("account-gone", WIDE);
    let gone = "The backup account of this computer was deleted, and its cloud backups with it. Turn on backup to start again.";
    assert_shows(&rt, &[gone, "Backup is off"]);
    let [_, top, _, height] = boxed(&rt, "notice").unwrap();
    let card = boxed(&rt, "backup-setup").unwrap();
    assert!(top + height <= card[1], "the notice covers the card");
    assert!(boxed(&rt, "button:setup-turn-on").is_some());
    settle(&mut rt, 1);

    // The same for a computer that is in another account now.
    let changed = "This computer is in another account now.";
    rt.update(|s, _| {
        let mut overview = s.data.backup.overview.clone().unwrap();
        overview.code = Some("account_changed".into());
        overview.sentence = Some(changed.into());
        s.data.backup.overview = Some(overview);
    });
    settle(&mut rt, 2);
    assert_shows(&rt, &[changed, "Backup is off"]);
    assert!(boxed(&rt, "button:setup-turn-on").is_some());

    assert_eq!(boxed(&show("off", WIDE), "notice"), None);
}

/// On a paired computer's `copied` dialog, the words and the "Open Alfonso…"
/// line fit whole inside the dialog, and no button asks from this app.
#[test]
fn backup_copied_paired_dialog_fits_at_both_sizes() {
    for size in [(1440., 900.), (1100., 760.)] {
        let mut rt = window_of(size);
        rt.update(|s, _| scenes::setup::show(s, "copied-dialog"));
        until(&mut rt, |rt| boxed(rt, "setup-dialog-body").is_some());
        settle(&mut rt, 3);
        assert_shows(
            &rt,
            &[
                "studio looks like a copy of another one",
                "Open Alfonso on studio to go on.",
            ],
        );
        assert_eq!(boxed(&rt, OWN_BACKUP), None);
        assert_eq!(boxed(&rt, "button:setup-cancel"), None);
        let elements = rt.elements();
        let body = boxed(&rt, "setup-dialog-body").unwrap();
        let surface = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(alfonso_desktop::dialog::SURFACE))
            .unwrap()
            .rect;
        assert!(inside(body, surface));
        let body_path = elements
            .iter()
            .find(|e| e.test_id.as_deref() == Some("setup-dialog-body"))
            .unwrap()
            .path
            .clone();
        let prefix = format!("{body_path}/");
        for el in elements
            .iter()
            .filter(|e| !e.exiting && e.path.starts_with(&prefix) && e.text.is_some())
        {
            let [w, h] = el.text_size.unwrap();
            let [x, y, ..] = el.rect;
            assert!(
                inside([x + el.inset[0], y + el.inset[1], w, h], surface),
                "{:?} outside dialog {surface:?}",
                el.text
            );
        }
    }
}

fn legacy_element(e: ElementInfo) -> impl std::fmt::Debug + PartialEq {
    (
        e.path,
        e.key,
        e.test_id,
        e.text,
        e.label,
        e.rect,
        e.fill,
        e.focusable,
    )
}

/// What becomes of backups that still wait stands right above the button that
/// brings the computer back, and nothing does where none wait.
#[test]
fn backup_setup_says_above_the_button_what_becomes_of_waiting_backups() {
    const LINE: &str = "setup-waiting-backups";
    let above = |rt: &Runtime<App>, button: &str| {
        let [_, top, _, height] = boxed(rt, LINE).expect("the line");
        let gap = boxed(rt, button).unwrap()[1] - top - height;
        assert!((0. ..=16.).contains(&gap), "{button}: {gap}");
    };
    above(&show("back-waiting", LOW), USE_BACKUPS);
    for name in ["back-keys", "back-removed", "copied"] {
        assert_eq!(boxed(&show(name, LOW), LINE), None, "{name}");
    }
    let mut rt = show("copied", LOW);
    rt.update(|s, _| {
        let mut setup = s.data.backup.setup.setup().unwrap().clone();
        setup.waiting_backups = Some(alfonso_core::wire::backup::WaitingBackups {
            count: 1,
            newest_at_ms: None,
        });
        s.data.backup.setup.notice(Some(setup));
    });
    settle(&mut rt, 3);
    let words = "A backup that wasn’t uploaded yet is replaced by a new one.";
    assert!(super::shows(&rt, words));
    above(&rt, OWN_BACKUP);
}
