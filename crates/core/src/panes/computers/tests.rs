use super::*;

fn computer(name: &str, state: &str) -> Candidate {
    Candidate {
        fingerprint: name.into(),
        name: name.into(),
        platform: "linux".into(),
        state: state.into(),
        online: None,
        last_seen_ms: None,
    }
}

#[test]
fn paired_computers_come_first_and_removed_ones_last() {
    let devices = [
        computer("a", "available"),
        computer("b", "paired"),
        computer("c", "unavailable"),
        computer("d", "pending_review"),
    ];
    let [paired, others, removed] = sections(&devices);
    let names = |list: Vec<Candidate>| list.into_iter().map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(names(paired), ["b"]);
    // A state this app does not know stays on the account.
    assert_eq!(names(others), ["a", "d"]);
    assert_eq!(names(removed), ["c"]);
}

fn device(tunnel: &str, carrier: Option<&str>) -> Device {
    Device {
        fingerprint: "f".into(),
        name: None,
        platform: None,
        class: "computer".into(),
        trust: None,
        tunnel: tunnel.into(),
        carrier: carrier.map(str::to_string),
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    }
}

#[test]
fn files_are_read_ahead_only_over_a_direct_connection_that_is_up() {
    assert!(may_read_ahead(Some(&device("established", Some("direct")))));
    assert!(may_read_ahead(Some(&device("established", None))));
    assert!(may_read_ahead(None), "nothing was heard of the connection");
    for (tunnel, carrier) in [
        ("established", Some("relay")),
        ("dormant", None),
        ("dialing", None),
        ("awaiting_dial", None),
        ("closed:gone", None),
    ] {
        assert!(!may_read_ahead(Some(&device(tunnel, carrier))), "{tunnel}");
    }
}

#[test]
fn devices_without_names_use_their_kind_and_only_a_short_identifier() {
    let listed = |class: &str, id: &str, name: Option<&str>| Device {
        fingerprint: id.to_owned(),
        name: name.map(str::to_string),
        class: class.into(),
        ..device("established", None)
    };
    let id = "e29442e61ad354e5cb0831e2e8359e8f";
    let id_like_name = "abcd0123ba3345c6e8edb42fdb853c11";
    let devices = [
        listed("phone", id, Some(id)),
        listed("app", "0123456789abcdef", Some("  ")),
        listed("phone", "1010101030303030", Some(id_like_name)),
        listed("phone", "2020202040404040", None),
    ];
    let rows = device_rows(&devices, &Names::default(), None).unwrap().rows;
    let names: Vec<_> = rows
        .iter()
        .map(|row| (row.name.as_str(), row.short_id.as_deref()))
        .collect();
    assert_eq!(
        names,
        [
            ("A phone", Some("e29442e6")),
            ("A device", Some("01234567")),
            (id_like_name, None),
            ("A phone", Some("20202020"))
        ]
    );
    assert_eq!(rows[0].spoken_name, "A phone e29442e6");
    assert_eq!(rows[2].spoken_name, id_like_name);
    assert_eq!(
        super::device_name(None, "76543210abcdef", "computer").spoken(),
        "A computer 76543210"
    );

    let mut chooser = crate::wire::remote_pairing::RemotePairing::default();
    chooser.candidates = Some(vec![crate::wire::remote_pairing::Candidate {
        name: id.into(),
        fingerprint: id.into(),
        short_fingerprint: "e29442e6".into(),
        class: crate::wire::remote_pairing::Class::Phone,
        platform: "ios".into(),
    }]);
    let (_, remote::Choices::List(choices)) = remote::chooser("Studio", 0, &chooser) else {
        panic!("the phone can be picked");
    };
    assert_eq!(choices[0].name, "A phone");
    assert_eq!(choices[0].summary, "e29442e6 · iOS");
    assert_eq!(choices[0].label, "Add A phone e29442e6 to Studio");
}

#[test]
fn a_tunnel_reads_as_callosums_health_classes_it() {
    let read = |tunnel, carrier| connection(&device(tunnel, carrier));
    assert_eq!(
        read("established", Some("relay")),
        ("Connected through the relay".into(), Link::Up)
    );
    // A session parked while idle comes back on demand.
    assert_eq!(read("dormant", None).1, Link::Up);
    assert_eq!(read("awaiting_dial", None).1, Link::Coming);
    assert_eq!(
        read("closed:not_running", None),
        ("Not connected".into(), Link::Down)
    );
    assert_eq!(
        read("closed:tls_failed", None).0,
        "Not connected: tls failed"
    );
    assert_eq!(read("warming", None).1, Link::Unknown);
}

/// Another page says of a computer that isn't connected what its row here says.
/// Where Callosum says nothing, or a state this app doesn't know, it isn't
/// called "not connected".
#[test]
fn a_computer_that_isnt_connected_reads_the_same_elsewhere_and_unknown_says_nothing() {
    const NOW: i64 = 1_800_000_000_000;
    let says = |device: Option<&Device>| not_connected(device, NOW, Zone::Local);
    for up in ["established", "dormant"] {
        assert_eq!(says(Some(&device(up, None))), None, "{up}");
    }
    for (tunnel, words) in [
        ("closed:not_running", "Not connected"),
        ("closed:tls_failed", "Not connected: tls failed"),
        ("awaiting_dial", "Waiting for it to connect"),
        ("dialing", "Connecting…"),
    ] {
        let mut device = device(tunnel, None);
        device.last_seen = None;
        assert_eq!(says(Some(&device)), Some((words.into(), None)));
        assert_eq!(connection(&device).0, words);
        device.last_seen = Some(NOW - 3 * 3_600_000);
        assert_eq!(
            says(Some(&device)),
            Some((words.into(), Some("Last heard from 3 h ago".into())))
        );
    }
    assert_eq!(says(None), None);
    assert_eq!(says(Some(&device("warming", None))), None);
}

#[test]
fn a_press_turns_a_switch_on_when_off_or_needing_review_and_off_when_on() {
    let share = |enabled: bool, needs_review: bool| Share {
        module: "claustrum".into(),
        share: "vault".into(),
        label: "Use this computer's vault".into(),
        enabled,
        needs_review,
    };
    assert!(turns_on(&share(false, false)));
    assert!(
        turns_on(&share(true, true)),
        "a switch that needs review is approved by turning it on"
    );
    assert!(!turns_on(&share(true, false)));
}

#[test]
fn a_fingerprint_reads_in_groups_of_four() {
    assert_eq!(grouped("02d449a31fbb267c"), "02d4 49a3 1fbb 267c");
}

#[test]
fn an_approval_code_keeps_its_own_groups_and_is_otherwise_read_in_threes() {
    assert_eq!(desktop::grouped("6130-8098-6999"), "6130 8098 6999");
    assert_eq!(desktop::grouped(" 6130 8098-6999\n"), "6130 8098 6999");
    assert_eq!(desktop::grouped("418207963551"), "418 207 963 551");
    assert_eq!(desktop::grouped("604 118"), "604 118");
}

#[test]
fn the_join_card_points_below_only_while_this_computer_lists_the_request() {
    use crate::panes::device_approvals::OwnStanding;
    use desktop::{Joining, Part, steps};
    let shown = |state: &Joining, own| {
        let (title, parts) = steps(
            state,
            own,
            false,
            None,
            false,
            false,
            (0, crate::clock::Zone::Utc),
        );
        let parts: Vec<String> = parts
            .into_iter()
            .map(|part| match part {
                Part::Line(line) => line.words,
                Part::Code(code) => code,
                Part::Command(command) => command.into(),
                Part::Buttons(buttons) => buttons
                    .iter()
                    .map(|button| button.label.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
                Part::Field(_) => "a field".into(),
            })
            .collect();
        (title, parts)
    };
    let approving = Joining::Approving {
        code: Some("6130-8098-6999".into()),
        activate_after_ms: None,
        terminal_here: false,
        own: None,
    };
    let waiting = [
        "Approve this app on your phone, or on a computer in your account, by typing this code there.",
        "6130 8098 6999",
        "If you cancel, this device can ask again only after 24 hours.",
        "Cancel the request",
    ];
    assert_eq!(
        shown(&approving, OwnStanding::Absent),
        (
            Some("Waiting for approval"),
            waiting.map(String::from).to_vec()
        )
    );
    let (title, parts) = shown(&approving, OwnStanding::Listed);
    assert_eq!(title, Some("Waiting for approval"));
    assert_eq!(
        parts,
        [
            waiting[0],
            waiting[1],
            waiting[2],
            "This computer is in your account, so you can approve it below.",
            waiting[3],
        ],
        "the code stays for the phone and other computers"
    );
    assert_eq!(
        shown(&approving, OwnStanding::Approved),
        shown(&Joining::Installing, OwnStanding::Absent),
        "approved here, it says what it will once the account library catches up"
    );
    assert_eq!(
        shown(&Joining::Installing, OwnStanding::Absent),
        (
            Some("Approved"),
            vec!["Finishing joining your account\u{2026}".to_string()]
        )
    );
}

#[test]
fn the_account_area_does_not_imply_that_the_computers_were_read() {
    let mut held = Computers::default();
    let desktop = Some(());
    let View::Column {
        message: Some(Notice::Reading),
        list: None,
        desktop: Some(_),
        ..
    } = view(&held, desktop, &[])
    else {
        panic!("the account area must not turn an unread list into an empty one");
    };
    assert!(matches!(
        view(&held, None::<()>, &[]),
        View::Notice(Notice::Reading)
    ));

    held.apply_read(Err("The computers can’t be reached.".into()));
    assert!(matches!(
        view(&held, desktop, &[]),
        View::Column {
            message: Some(Notice::Failed("The computers can’t be reached.")),
            ..
        }
    ));
    held.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: Vec::new(),
        },
        Vec::new(),
    )));
    held.apply_read(Err("The computers can’t be reached.".into()));
    assert!(matches!(
        view(&held, desktop, &[]),
        View::Column {
            message: Some(Notice::Empty),
            ..
        }
    ));
}

#[test]
fn computers_relay_is_short_when_closed_and_full_in_the_open_heading() {
    let candidate = computer("Test VM", "paired");
    let relay = device("established", Some("relay"));
    let closed = card(
        &candidate,
        Some(&relay),
        false,
        "mac-garden",
        false,
        0,
        Zone::Local,
    );
    assert_eq!(
        closed.summary, "Linux · Connected",
        "a closed row keeps its compact summary"
    );
    assert!(closed.detail.is_none());
    let opened = card(
        &candidate,
        Some(&relay),
        true,
        "mac-garden",
        true,
        0,
        Zone::Local,
    );
    assert_eq!(
        opened.summary,
        "Linux · Connected through the relay · Its Fonsos show in this app"
    );
    let detail = opened.detail.unwrap();
    assert_eq!(detail.connection, "Through the relay");
    assert_eq!(
        detail.sharing_caption.as_deref(),
        Some("What Test VM may do here")
    );
    assert_eq!(detail.permissions[0].1.label, "Add phones");
    assert_eq!(detail.permissions[1].1.label, "Add desktop apps");
    assert_eq!(
        detail
            .buttons
            .iter()
            .map(|button| button.label.as_str())
            .collect::<Vec<_>>(),
        ["Add a phone or app to Test VM", "Unpair…"]
    );
    let direct = device("established", None);
    assert_eq!(
        card(
            &candidate,
            Some(&direct),
            true,
            "mac-garden",
            false,
            0,
            Zone::Local
        )
        .detail
        .unwrap()
        .connection,
        "Direct"
    );
}

/// Callosum keeps listing a computer that was removed from the account and
/// joined it again, with its trust set aside. Its row says what to do, never
/// only "Not paired". One it doesn't list, or still counts as removed, doesn't.
#[test]
fn a_row_says_that_a_computer_which_is_back_needs_to_be_paired_again() {
    let row = |state, trust: Option<&str>, online| {
        let computer = Candidate {
            online,
            ..computer("Test VM", state)
        };
        let device = trust.map(|trust| Device {
            trust: Some(trust.into()),
            ..device("closed:fed_suspended", None)
        });
        card(
            &computer,
            device.as_ref(),
            false,
            "mac-garden",
            false,
            0,
            Zone::Local,
        )
        .summary
    };
    assert_eq!(
        row("available", Some("suspended"), Some(true)),
        "Linux \u{b7} Needs to be paired again"
    );
    assert_eq!(
        row("available", Some("suspended"), Some(false)),
        "Linux \u{b7} Needs to be paired again \u{b7} Offline"
    );
    assert_eq!(row("available", None, None), "Linux \u{b7} Not paired");
    assert_eq!(
        row("available", Some("tombstoned"), None),
        "Linux \u{b7} Not paired"
    );
    assert_eq!(
        row("unavailable", Some("suspended"), None),
        "Linux \u{b7} Removed from the account"
    );
}

#[test]
fn callosum_recordings_the_returned_computer_explains_why_to_pair_again() {
    let vectors: serde_json::Value =
        serde_json::from_str(fixture!("devices-computer-returned-v1/cases.json")).unwrap();
    let reply = serde_json::to_vec(&vectors["cases"][0]["reply"]).unwrap();
    let (inventory, skipped) = crate::wire::computers::inventory(&reply).unwrap();
    assert!(skipped.is_empty());
    let [device] = inventory.devices.as_slice() else {
        panic!("one remote computer")
    };
    // The roster supplies the name and trust; the separate list of computers
    // on the account says whether pairing is available.
    let computer = Candidate {
        fingerprint: device.fingerprint.clone(),
        platform: "macos".into(),
        ..computer("Studio computer", "available")
    };
    let row = card(
        &computer,
        Some(device),
        false,
        "mac-garden",
        false,
        0,
        Zone::Local,
    );
    assert_eq!(row.summary, "macOS · Needs to be paired again");
    let strip = pairing::strip(
        &computer,
        pairing::Names {
            name: "Studio computer",
            here: "mac-garden",
            here_id: inventory.fingerprint.as_deref(),
            listed: &[],
            again: needs_pairing_again(&computer, Some(device)),
        },
        &Default::default(),
        None,
        None,
        None,
        0,
    );
    assert!(strip.iter().any(|part| matches!(part, pairing::Part::Line(line)
        if line == "One of the two was removed from your account and has joined it again. That ended the pairing.")));
}

#[test]
fn computers_row_status_keeps_each_other_connection_state() {
    for (state, tunnel, expected) in [
        ("paired", "dormant", "Connected, idle"),
        ("paired", "dialing", "Connecting…"),
        ("paired", "awaiting_dial", "Waiting for it to connect"),
        ("paired", "closed:not_running", "Not connected"),
        ("paired", "closed:unpaired", "Unpaired"),
        ("paired", "closed:fed_suspended", "Suspended"),
        ("paired", "closed:tls_failed", "Not connected: tls failed"),
        ("paired", "warming_up", "warming up"),
        ("available", "", "Not paired"),
        ("unavailable", "", "Removed from the account"),
    ] {
        let row = card(
            &computer("Test VM", state),
            Some(&device(tunnel, None)),
            true,
            "mac-garden",
            false,
            0,
            Zone::Local,
        );
        assert_eq!(row.summary, format!("Linux · {expected}"));
        let detail = row.detail.unwrap();
        assert_eq!(detail.connection, expected);
    }
    let row = card(
        &computer("Test VM", "paired"),
        None,
        false,
        "mac-garden",
        false,
        0,
        Zone::Local,
    );
    assert_eq!(row.summary, "Linux · Paired");
    let mut held = Computers::default();
    held.inventory = Some(Inventory {
        fingerprint: Some("01234567".into()),
        name: Some("mac-garden".into()),
        devices: vec![],
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
    let local = this_computer(&held).unwrap();
    assert_eq!(local.summary, "This computer");
    assert_eq!(local.pairing_id, "0123 4567");
}

#[test]
fn an_unpaired_row_says_offline_only_when_online_is_false_and_keeps_a_hollow_dot() {
    const NOW: i64 = 1_800_000_000_000;
    const DAY_MS: i64 = 86_400_000;
    let summary = |online: Option<bool>, last_seen_ms: Option<i64>| {
        let mut candidate = computer("Build box", "available");
        candidate.online = online;
        candidate.last_seen_ms = last_seen_ms;
        let row = card(
            &candidate,
            None,
            false,
            "mac-garden",
            false,
            NOW,
            Zone::Local,
        );
        assert!(
            matches!(row.mark, Mark::Unpaired),
            "an unpaired row's dot stays hollow"
        );
        assert!(row.detail.is_none(), "a closed row has no detail");
        row.summary
    };
    assert_eq!(summary(None, None), "Linux · Not paired");
    assert_eq!(summary(None, Some(NOW - 3 * DAY_MS)), "Linux · Not paired");
    assert_eq!(summary(Some(true), None), "Linux · Not paired");
    assert_eq!(
        summary(Some(true), Some(NOW - DAY_MS)),
        "Linux · Not paired"
    );
    assert_eq!(summary(Some(false), None), "Linux · Not paired · Offline");
    assert_eq!(
        summary(Some(false), Some(NOW - 3 * DAY_MS)),
        "Linux · Not paired · Offline, last seen 3 days ago"
    );
    // A timestamp ahead of this computer's clock never reads as a future time.
    assert_eq!(
        summary(Some(false), Some(NOW + 10 * 60_000)),
        "Linux · Not paired · Offline, last seen just now"
    );
}

#[test]
fn online_never_overrules_a_paired_computers_link_or_the_lists_order() {
    const NOW: i64 = 1_800_000_000_000;
    let mut candidate = computer("Test VM", "paired");
    candidate.online = Some(false);
    candidate.last_seen_ms = Some(NOW - 3 * 86_400_000);
    let up = device("established", None);
    let row = card(
        &candidate,
        Some(&up),
        true,
        "mac-garden",
        false,
        NOW,
        Zone::Local,
    );
    assert_eq!(row.summary, "Linux · Connected");
    assert!(matches!(row.mark, Mark::Paired(Link::Up)));
    let detail = row.detail.unwrap();
    assert_eq!(detail.connection, "Direct");
    assert_eq!(detail.heard, None);

    candidate.online = Some(true);
    let down = device("closed:not_running", None);
    let row = card(
        &candidate,
        Some(&down),
        true,
        "mac-garden",
        false,
        NOW,
        Zone::Local,
    );
    assert_eq!(row.summary, "Linux · Not connected");
    assert!(matches!(row.mark, Mark::Paired(Link::Down)));
    assert_eq!(row.detail.unwrap().connection, "Not connected");

    let mut removed = computer("Old laptop", "unavailable");
    removed.online = Some(false);
    removed.last_seen_ms = Some(NOW - 86_400_000);
    let removed_row = card(&removed, None, false, "mac-garden", false, NOW, Zone::Local);
    assert_eq!(removed_row.summary, "Linux · Removed from the account");
    assert!(matches!(removed_row.mark, Mark::Removed));

    // Nothing is sorted by `online`, so rows never jump when it changes.
    let mut offline = computer("First box", "available");
    offline.online = Some(false);
    let mut online = computer("Second box", "available");
    online.online = Some(true);
    let unknown = computer("Third box", "available");
    let mut paired = computer("Office", "paired");
    paired.online = Some(false);
    let mut devices = vec![offline, online, unknown, removed, paired];
    let mut held = Computers::default();
    held.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: devices.clone(),
        },
        vec![],
    )));
    let names = |held: &Computers, show_removed| {
        shown(held, show_removed)
            .into_iter()
            .map(|c| c.name)
            .collect::<Vec<_>>()
    };
    let expected = ["Office", "First box", "Second box", "Third box"];
    assert_eq!(names(&held, false), expected);
    assert_eq!(
        names(&held, true),
        [
            "Office",
            "First box",
            "Second box",
            "Third box",
            "Old laptop"
        ]
    );
    for (i, value) in [Some(true), Some(false), Some(false), None, Some(true)]
        .into_iter()
        .enumerate()
    {
        devices[i].online = value;
    }
    held.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices,
        },
        vec![],
    )));
    assert_eq!(names(&held, false), expected);
    assert_eq!(
        names(&held, true),
        [
            "Office",
            "First box",
            "Second box",
            "Third box",
            "Old laptop"
        ]
    );
}

#[test]
fn every_open_computer_row_button_names_an_operation_or_opens_a_step() {
    use crate::gate::Press;
    use crate::wire::remote_pairing::RemotePairing;
    use actions::UnpairPress;

    let mut held = Computers::default();
    held.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: vec![
                computer("Office Mac", "paired"),
                computer("Build box", "available"),
                computer("Old laptop", "unavailable"),
            ],
        },
        vec![],
    )));
    let mut office = device("established", None);
    office.fingerprint = "Office Mac".into();
    office.shares = Some(vec![Share {
        module: "vault".into(),
        share: "read".into(),
        label: "Use the vault".into(),
        enabled: false,
        needs_review: false,
    }]);
    let remote = RemotePairing::default();

    for candidate in shown(&held, true) {
        let id = candidate.fingerprint.as_str();
        let device = (id == office.fingerprint).then_some(&office);
        let detail = card(&candidate, device, true, "This Mac", false, 0, Zone::Local)
            .detail
            .unwrap();
        for button in &detail.buttons {
            match button.action {
                super::RowAction::Add => {
                    let chooser = super::remote::Adding::choose(id);
                    assert!(chooser.picking());
                    assert_eq!(chooser.target, id);
                }
                super::RowAction::Unpair => {
                    let UnpairPress::Send(operation) =
                        actions::unpair_press(id, Some(id), Press::Direct)
                    else {
                        panic!("the armed Unpair button did not name an operation");
                    };
                    assert_eq!(
                        (operation.kind, operation.target.as_str()),
                        ("callosum.unpair", id)
                    );
                }
            }
        }
        assert_eq!(
            detail.buttons.len(),
            if candidate.state == "paired" { 2 } else { 0 }
        );
        for (share, _) in detail.switches {
            let operation = actions::share_operation(id, &share, turns_on(&share));
            assert_eq!(operation.kind, "callosum.sharing_set");
            assert_eq!(operation.target, format!("{id}/vault/read"));
        }
        for (class, _) in detail.permissions {
            let operation = actions::permission_change(&remote, id, device, class)
                .unwrap()
                .operation;
            assert_eq!(operation.kind, "callosum.remote_pairing_permission_set");
            assert!(operation.target.starts_with(&format!("{id}/")));
        }
    }

    // When offered, pairing the app (not this computer) names an account operation.
    let pair = desktop::PAIR.action.operation("Build box").unwrap();
    assert_eq!(
        (pair.kind, pair.target.as_str()),
        ("account.pair", "Build box")
    );
}

#[test]
fn the_switch_for_apps_says_when_the_computers_own_alfonso_counts_here() {
    let with = |classes: &[&str], counts: bool| {
        let mut device = device("established", None);
        device.remote_pairing = Some(crate::wire::computers::RemotePairing {
            confirm_classes: classes.iter().map(|class| (*class).into()).collect(),
            confirmed_devices: Vec::new(),
            one_app: false,
        });
        device.own_app_counts = counts;
        permission_switches(Some(&device), false, "studio")
            .into_iter()
            .map(|(_, switch)| switch.note)
            .collect::<Vec<_>>()
    };
    assert_eq!(with(&["phone", "app"], true), [None, Some(OWN_APP_COUNTS)]);
    assert_eq!(with(&["phone", "app"], false), [None, None]);
    // Turned off: what it says of the key may still be on its way out.
    assert_eq!(with(&["phone"], true), [None, None]);
}

#[test]
fn no_number_changes_what_a_computer_may_do() {
    use actions::{ActionKey, action_key};
    let state = crate::wire::remote_pairing::RemotePairing::default();
    for key in ["1", "2", "3", "4", "5", "6", "7", "8", "9"] {
        for open in [false, true] {
            assert!(
                action_key(key, open, None, &state).is_none(),
                "{key} acts with the row open: {open}"
            );
        }
    }
    assert!(action_key("u", true, None, &state).is_none());
    for key in ["u", "a", "enter", "escape", "r", "m", "n", "c"] {
        assert!(
            action_key(key, false, None, &state).is_none(),
            "closed computer row offered an action for {key}"
        );
    }
    assert!(matches!(
        action_key("v", false, None, &state),
        Some(ActionKey::Vault)
    ));
}

#[test]
fn device_rows_show_named_versions_and_skip_missing_versions() {
    assert_eq!(
        version_words(&AppVersion {
            version: "1.1".into(),
            build: "553".into(),
            seen_ms: 10,
        }),
        "Alfonso 1.1 (553)"
    );
    assert_eq!(
        version_words(&AppVersion {
            version: "1.1".into(),
            build: "1.1".into(),
            seen_ms: 10,
        }),
        "Alfonso 1.1",
        "only the version when build equals version"
    );
    assert_eq!(
        version_words(&AppVersion {
            version: "1.1".into(),
            build: "1.10".into(),
            seen_ms: 10,
        }),
        "Alfonso 1.1 (1.10)",
        "only exact equality folds the build away"
    );
    assert_eq!(
        summary_with_version("Phone · iOS · Connected", Some("Alfonso 1.1 (553)")),
        "Phone · iOS · Connected · Alfonso 1.1 (553)"
    );
    assert_eq!(
        summary_with_version("Phone · iOS · Connected", None),
        "Phone · iOS · Connected"
    );

    let with_version = |class: &str, fingerprint: &str, version: &str, build: &str| Device {
        fingerprint: fingerprint.into(),
        name: Some(format!("{class} name")),
        platform: Some("ios".into()),
        class: class.into(),
        tunnel: "established".into(),
        app_version: Some(AppVersion {
            version: version.into(),
            build: build.into(),
            seen_ms: 10,
        }),
        ..device("established", Some("direct"))
    };
    let devices = [
        with_version("phone", "p1", "1.1", "553"),
        with_version("app", "a1", "2.4", "2.4"),
        Device {
            fingerprint: "p2".into(),
            name: Some("Phone without version".into()),
            platform: Some("android".into()),
            class: "phone".into(),
            tunnel: "established".into(),
            ..device("established", Some("direct"))
        },
        with_version("computer", "c1", "9.9", "999"),
    ];
    let names = Names::default();
    let shown = device_rows(&devices, &names, None).unwrap();
    assert_eq!(
        shown.rows.len(),
        3,
        "a computer never makes a phone/app row"
    );
    assert_eq!(shown.rows[0].version.as_deref(), Some("Alfonso 1.1 (553)"));
    assert_eq!(shown.rows[1].version.as_deref(), Some("Alfonso 2.4"));
    assert_eq!(shown.rows[2].version, None);
    assert_eq!(shown.rows[0].summary, "Phone · iOS · Connected");
}

/// A computer says its version as a phone does: at the end of its row, on a
/// line of its own once the row is open, and nowhere while it named none.
#[test]
fn a_paired_computers_card_says_the_version_the_computer_named() {
    let candidate = computer("Office Mac", "paired");
    let silent = device("established", Some("direct"));
    let named = Device {
        app_version: Some(AppVersion {
            version: "1.1".into(),
            build: "553".into(),
            seen_ms: 10,
        }),
        ..silent.clone()
    };
    for open in [false, true] {
        let plain = card(&candidate, Some(&named), open, "Here", true, 0, Zone::Local);
        assert!(!plain.summary.contains("553"));
        for (device, words) in [(&named, Some("Alfonso 1.1 (553)")), (&silent, None)] {
            let mut said = card(&candidate, Some(device), open, "Here", true, 0, Zone::Local);
            with_version(&mut said, Some(device));
            let end = words.map_or_else(String::new, |words| format!(" · {words}"));
            assert_eq!(said.summary, format!("{}{end}", plain.summary));
            let line = said.detail.and_then(|detail| detail.version);
            assert_eq!(line.as_deref(), words.filter(|_| open));
        }
    }
}
