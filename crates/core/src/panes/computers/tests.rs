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
fn a_phone_or_app_with_no_name_is_named_by_its_kind_never_its_fingerprint() {
    let listed = |class: &str, name: Option<&str>| Device {
        fingerprint: format!("{class}-0123456789abcdef"),
        name: name.map(str::to_string),
        class: class.into(),
        ..device("established", None)
    };
    let devices = [
        listed("phone", None),
        listed("app", Some("  ")),
        listed("phone", Some("Ada's phone")),
    ];
    let rows = device_rows(&devices, &Names::default(), None, true)
        .unwrap()
        .rows;
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Unnamed phone", "Unnamed app", "Ada's phone"]);
    for row in &rows {
        assert!(
            !row.name.contains("0123456789abcdef") && !row.summary.contains("0123456789abcdef"),
            "a row shows its fingerprint: {} / {}",
            row.name,
            row.summary
        );
    }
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
        let (title, parts) = steps(state, own, false, None, false, false);
        let parts: Vec<String> = parts
            .into_iter()
            .map(|part| match part {
                Part::Line(line) => line.words,
                Part::Code(code) => code,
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
        own: None,
    };
    let waiting = [
        "Approve this app on your phone, or on a computer in your account, by typing this code there.",
        "6130 8098 6999",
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
            "This computer is in your account, so you can approve it below.",
            waiting[2],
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
    } = view(&held, desktop)
    else {
        panic!("the account area must not turn an unread list into an empty one");
    };
    assert!(matches!(
        view(&held, None::<()>),
        View::Notice(Notice::Reading)
    ));

    held.apply_read(Err("The computers can’t be reached.".into()));
    assert!(matches!(
        view(&held, desktop),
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
        view(&held, desktop),
        View::Column {
            message: Some(Notice::Empty),
            ..
        }
    ));
}

#[test]
fn computers_relay_is_short_in_the_row_and_full_inside() {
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
        "the relay belongs in the opened facts, not the row"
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
        "Linux · Connected · Its Fonsos show in this app"
    );
    let detail = opened.detail.unwrap();
    assert_eq!(detail.connection, "Through the relay");
    assert_eq!(
        detail.sharing_caption.as_deref(),
        Some("What Test VM may do on mac-garden")
    );
    assert_eq!(detail.permissions[0].1.label, "Add phones to mac-garden");
    assert_eq!(
        detail.permissions[1].1.label,
        "Add desktop apps to mac-garden"
    );
    assert_eq!(
        detail
            .buttons
            .iter()
            .map(|button| button.label.as_str())
            .collect::<Vec<_>>(),
        ["Add a phone or app to Test VM", "Unpair Test VM"]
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
                _ => panic!(
                    "{}: button {:?} has no gate operation or step",
                    candidate.name, button.label
                ),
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
fn computers_closed_row_has_no_number_action_for_the_gate() {
    use actions::{ActionKey, action_key};
    let state = crate::wire::remote_pairing::RemotePairing::default();
    for key in ["1", "2", "3", "4", "5", "6", "7", "8", "9"] {
        assert!(
            action_key(key, false, None, &state).is_none(),
            "closed computer row offered a switch action for {key}"
        );
        assert!(matches!(
            action_key(key, true, None, &state),
            Some(ActionKey::Switch(_))
        ));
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
fn device_version_words_follow_the_switch_and_skip_missing_versions() {
    assert!(versions_offered(false), "versions are on in tests");
    assert_eq!(
        version_words(&AppVersion {
            version: "1.1".into(),
            build: "553".into(),
            seen_ms: 10,
        }),
        "1.1 (553)"
    );
    assert_eq!(
        version_words(&AppVersion {
            version: "1.1".into(),
            build: "1.1".into(),
            seen_ms: 10,
        }),
        "1.1",
        "only the version when build equals version"
    );
    assert_eq!(
        version_words(&AppVersion {
            version: "1.1".into(),
            build: "1.10".into(),
            seen_ms: 10,
        }),
        "1.1 (1.10)",
        "only exact equality folds the build away"
    );
    assert_eq!(
        summary_with_version("Phone · iOS · Connected", Some("1.1 (553)")),
        "Phone · iOS · Connected · 1.1 (553)"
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
    let shown = device_rows(&devices, &names, None, true).unwrap();
    assert_eq!(
        shown.rows.len(),
        3,
        "a computer never makes a phone/app row"
    );
    assert_eq!(shown.rows[0].version.as_deref(), Some("1.1 (553)"));
    assert_eq!(shown.rows[1].version.as_deref(), Some("2.4"));
    assert_eq!(shown.rows[2].version, None);
    assert_eq!(shown.rows[0].summary, "Phone · iOS · Connected");

    let hidden = device_rows(&devices, &names, None, false).unwrap();
    assert!(hidden.rows.iter().all(|row| row.version.is_none()));
}

#[test]
fn a_paired_computers_card_ignores_app_version_even_when_it_is_sent() {
    let candidate = computer("Office Mac", "paired");
    let base = device("established", Some("direct"));
    let with = Device {
        app_version: Some(AppVersion {
            version: "9.9".into(),
            build: "999".into(),
            seen_ms: 10,
        }),
        ..base.clone()
    };
    for open in [false, true] {
        let plain = card(&candidate, Some(&base), open, "Here", false, 0, Zone::Local);
        let carried = card(&candidate, Some(&with), open, "Here", false, 0, Zone::Local);
        assert_eq!(carried.name, plain.name);
        assert_eq!(carried.summary, plain.summary);
        assert!(!carried.summary.contains("9.9") && !carried.summary.contains("999"));
        match (plain.detail, carried.detail) {
            (None, None) => {}
            (Some(plain), Some(carried)) => {
                assert_eq!(carried.connection, plain.connection);
                assert_eq!(carried.heard, plain.heard);
                assert_eq!(carried.pairing_id, plain.pairing_id);
                assert_eq!(carried.sharing_caption, plain.sharing_caption);
                assert_eq!(carried.switches.len(), plain.switches.len());
                assert_eq!(carried.buttons.len(), plain.buttons.len());
            }
            (a, b) => panic!(
                "detail presence changed with app_version: {} {}",
                a.is_some(),
                b.is_some()
            ),
        }
    }
}
