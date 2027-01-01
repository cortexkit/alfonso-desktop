use super::*;
use crate::wire::permissions;

mod catalog_state;
mod changes;
mod flow_entry;
mod save_unconfirmed;

#[test]
fn permission_card_groups_linked_scopes_even_when_only_a_warning_matches() {
    use super::display::{self, Query};
    use serde_json::json;
    let subject = "clio-alfonso in ada-example/bakery-orders";
    let row = |id, scope| {
        json!({
            "id": id, "module": "vault", "subject_label": subject, "scope_label": scope,
            "scope": "action_rule", "holder": {"kind":"agent", "agent_id":"clio"},
        })
    };
    let main = row("bot", "Read, change and send test runs");
    let mut extra = row("labels", "Set labels on other people’s issues");
    extra["ends_with_row"] = json!("bot");
    extra["group"] = json!("danger");
    let mut distinct = row("deploy", "Start releases");
    distinct["subject_label"] = json!("Deploy the bakery site");
    distinct["ends_with_row"] = json!("bot");
    let mut held = Permissions::default();
    held.apply_read(permissions::inventory(&json!({"version":"1", "modules":[
        {"module":"vault", "status":"ok", "grants":[main, extra, distinct]}
    ]})));
    let list = list_of(&held, None);
    let rows = &list.given[0].rows;
    let card = display::groups(rows).next().unwrap();
    assert_eq!(card.len(), 3);
    assert_eq!(card[0].presentation(None).title, Some(subject));
    let extra = card[1].presentation(Some(&card[0]));
    assert_eq!(extra.title, None);
    assert_eq!(
        extra.action_name("Revoke…"),
        "Revoke: Set labels on other people’s issues"
    );
    assert_eq!(
        card[2].presentation(Some(&card[0])).title,
        Some("Deploy the bakery site")
    );
    for words in [
        "clio-alfonso",
        "PEOPLE’S ISSUES",
        "Start releases",
        "Dangerous",
    ] {
        assert!(Query::new(words).finds_card(card), "{words}");
    }
    let query = Query::new("PEOPLE’S ISSUES");
    assert_eq!(
        &extra.scope[query.marks(&extra.scope).next().unwrap()],
        "people’s issues"
    );
    assert!(!Query::new("no such action").finds_card(card));
    assert_eq!(
        display::group_name(subject, 2),
        format!("{subject}, 1 permission and 2 more")
    );
    assert_eq!(display::caption("Revoke…", 2), "Revoke all…");
    for plain in ["Revoke…", "Revoke", "Remove"] {
        assert_eq!(display::caption(plain, 0), plain);
    }
    assert_eq!(
        display::groups(&rows[1..])
            .map(<[_]>::len)
            .collect::<Vec<_>>(),
        [1, 1]
    );
}

#[test]
fn permission_card_dates_use_calendar_days_and_copy_exact_time() {
    use super::display::Date;
    let stamp = |iso: &str| {
        chrono::DateTime::parse_from_rfc3339(iso)
            .unwrap()
            .timestamp_millis()
    };
    let now = stamp("2027-01-02T12:00:00Z");
    for (since, label) in [
        ("2027-01-02T10:00:00Z", "since today"),
        ("2027-01-01T10:00:00Z", "since yesterday"),
        ("2026-12-25T10:00:00Z", "since 25 December"),
        ("2026-11-25T10:00:00Z", "since 25 November 2026"),
    ] {
        assert_eq!(
            Date::of(stamp(since), None, now, Zone::Utc).unwrap().label,
            label
        );
    }
    let expiry = Date::of(0, Some(stamp("2027-01-02T17:30:45Z")), now, Zone::Utc).unwrap();
    assert_eq!(expiry.label, "until 17:30");
    assert_eq!(expiry.exact, "Expires 2 January 2027 at 17:30:45 +00:00");
    assert_eq!(
        Date::of(0, Some(stamp("2027-01-03T17:30:45Z")), now, Zone::Utc)
            .unwrap()
            .label,
        "until 3 January"
    );
    assert!(Date::of(0, None, now, Zone::Utc).is_none());
}

/// A pane outside any group: every permission on this computer, with no
/// module named by the catalog.
fn everyone(names: &ModuleNames) -> Shown<'_> {
    Shown {
        alfonso: None,
        names,
        computers: None,
        called: nobody(),
        connections: Connections::default(),
        computer: None,
        zone: Zone::Utc,
    }
}

#[test]
fn plexus_0123_permission_words_keep_the_english_heading_and_scope() {
    let recorded: serde_json::Value = serde_json::from_str(fixture!(
        "plexus-0.1.23-pretag/permission-words-v1/list.json"
    ))
    .unwrap();
    let mut held = Permissions::default();
    // Approvals includes the service's rows in the inventory it sends to Desktop.
    let reply = serde_json::json!({"result": {
        "modules": [{"module": "plexus", "status": "ok", "grants": recorded["result"]["grants"]}],
        "version": "sample"
    }});
    let result = permissions::list_outcome(Ok(reply.to_string().into_bytes()));
    assert!(result.is_ok(), "{result:?}");
    assert!(held.apply_read(result));
    let list = list_of(&held, None);
    let mut rows = list.given.iter().flat_map(|group| &group.rows);
    assert!(rows.any(|row| row.subject == "Files: Write note"
        && row.scope == "Cedar may use “Write note” in Files without asking"));
}

/// The app knows no computer by name.
fn nobody() -> &'static computer_labels::Machines<'static> {
    static NOBODY: std::sync::LazyLock<computer_labels::Machines<'static>> =
        std::sync::LazyLock::new(Default::default);
    &NOBODY
}

#[test]
fn a_scope_starts_with_a_capital_unless_it_starts_with_a_name() {
    assert_eq!(
        scope_line("the site duckduckgo.com in the agent browser"),
        "The site duckduckgo.com in the agent browser"
    );
    assert_eq!(
        scope_line("clio-example[bot] can open new issues"),
        "clio-example[bot] can open new issues"
    );
    assert_eq!(scope_line(""), "");
}

#[test]
fn permissions_group_by_holder_with_the_dangerous_first() {
    let model = Model::sample(0);
    let inventory = provider_inventory();
    let groups = ordered(&inventory, None);
    let names: Vec<String> = groups
        .iter()
        .map(|(holder, _)| holder_name(holder, &model))
        .collect();
    assert_eq!(
        names,
        [
            "A Fonso",
            "A worker of a Fonso",
            "The automation flow_web_index, version 3",
            "The automation flow_web_index, version 4",
            "Held by a schedule",
        ]
    );
    let first: Vec<&str> = groups[0].1.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(
        first,
        ["grt_02", "grt_04", "grt_01", "grt_03"],
        "dangerous first, then as listed"
    );
    // The worker's grant waits in its folded section.
    assert_eq!(flat(&inventory, None, false).count(), 7);
    let flow = groups[2].1[0];
    assert_eq!(lasts(flow, 0), "While this automation version is installed");
    assert_eq!(lasts(groups[0].1[0], 0), "Until revoked");
}

#[test]
fn details_count_includes_folded_workers_but_not_other_holders() {
    let mut held = Permissions::default();
    assert_eq!(count_for(&held, "not-listed"), None);
    let inventory = provider_inventory();
    let agent = holder_agent(&ordered(&inventory, None)[0].0)
        .unwrap()
        .to_owned();
    held.inventory = Some(inventory);
    assert_eq!(count_for(&held, &agent), Some(5));
    assert_eq!(count_for(&held, "not-listed"), Some(0));
}

/// A paired computer's program holds one group whatever it is named: a
/// grant made before it had a name and one made after it was given one
/// group together, named as the newest grant names it, while another
/// program of that computer stays apart.
#[test]
fn a_renamed_program_on_a_paired_computer_keeps_one_group() {
    let model = Model::sample(0);
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-federated-v1/federated-holders.json"
    ))
    .unwrap();
    let mut reply = sample["reply"].clone();
    let grants = reply["modules"][0]["grants"].as_array_mut().unwrap();
    let before = grants.len();
    let mut named = grants[0].clone();
    named["id"] = "grt_named_later".into();
    named["granted_at_ms"] = (named["granted_at_ms"].as_i64().unwrap() + 1).into();
    named["holder"]["claim"]["agent_name"] = "Writer".into();
    named["holder"]["label"] = "Juniper \u{b7} Writer (Sage)".into();
    grants.push(named);
    let inventory = permissions::tests::inventory_of_reply(&reply);
    let groups = ordered(&inventory, None);
    assert_eq!(groups.len(), before, "the named grant joins its program");
    let first: Vec<&str> = groups[0].1.iter().map(|g| g.id.as_str()).collect();
    assert!(first.contains(&"grt_named_later"));
    assert_eq!(
        holder_name(&groups[0].0, &model),
        "Juniper \u{b7} Writer (Sage)"
    );
}

/// A standing denial reads "Not allowed" and never "granted", keeps its
/// revoke, and stays in its program's group; a row whose effect this app
/// doesn't know is kept and never reads as access either.
/// A grant that ends with its worker says so, beside any expiry it has,
/// and one without either still lasts until revoked.
#[test]
fn a_grant_that_ends_with_its_worker_says_so() {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-ends-with-holder-v1/provider-list-ends-with-holder.json"
    ))
    .unwrap();
    let now = sample["now_ms"].as_i64().unwrap();
    let reply = serde_json::json!({
        "modules": [{
            "module": "cerebellum",
            "status": "ok",
            "grants": sample["reply"]["grants"],
        }],
        "version": "v",
    });
    let grants = permissions::tests::inventory_of_reply(&reply).grants;
    let said: Vec<String> = grants.iter().map(|g| lasts(g, now)).collect();
    assert_eq!(
        said,
        [
            "29m left, or when this worker ends",
            "Until this worker ends",
            "Until revoked",
        ]
    );

    // The same grants held by a Fonso, as for one program run in its chat:
    // the Fonso doesn't end, so the words name nothing that does.
    let said: Vec<String> = grants
        .iter()
        .map(|grant| {
            let mut grant = grant.clone();
            grant.holder = permissions::Holder::Agent {
                id: "agent_ada".into(),
                workers: false,
            };
            lasts(&grant, now)
        })
        .collect();
    assert_eq!(
        said,
        [
            "29m left, or earlier by itself",
            "Ends by itself",
            "Until revoked",
        ]
    );
}

/// Permissions held by agents' workers sit after the others, folded:
/// the arrows skip them until `e` opens their section, and then reach
/// them after the rest.
#[test]
fn workers_permissions_sit_folded_after_the_others() {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-ends-with-holder-v1/provider-list-ends-with-holder.json"
    ))
    .unwrap();
    let reply = serde_json::json!({
        "modules": [{
            "module": "cerebellum",
            "status": "ok",
            "grants": sample["reply"]["grants"],
        }],
        "version": "v",
    });
    let inventory = permissions::tests::inventory_of_reply(&reply);
    let mut workers = Workers::default();
    let ids = |workers: Workers| {
        flat(&inventory, None, workers.open)
            .map(|g| g.id.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(workers), ["grt_lifetime_03"], "workers' folded away");
    workers.toggle();
    assert_eq!(
        ids(workers),
        ["grt_lifetime_03", "grt_lifetime_01", "grt_lifetime_02"],
        "then after the rest"
    );
}

#[test]
fn a_standing_denial_reads_not_allowed() {
    // A provider's listing, which Cingulate relays unchanged in its
    // list: a grant to everything on a paired computer and a denial
    // to one program on it.
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-federated-deny-v1/provider-list-federated-deny.json"
    ))
    .unwrap();
    let mut rows = sample["reply"]["grants"].as_array().unwrap().clone();
    // No sample has an effect this app doesn't know.
    let mut unknown = rows[1].clone();
    unknown["id"] = "grt_unknown".into();
    unknown["effect"] = "ask_twice".into();
    rows.push(unknown);
    let reply = serde_json::json!({
        "modules": [{ "module": "plexus", "status": "ok", "grants": rows }],
        "version": "v",
    });
    let inventory = permissions::tests::inventory_of_reply(&reply);
    let shown: Vec<_> = flat(&inventory, None, false).cloned().collect();
    assert_eq!(shown.len(), 3, "every row is kept");
    let row = |id: &str| shown.iter().find(|g| g.id == id).unwrap().clone();
    let (granted, denied, unknown) = (
        row("invented-federated-all"),
        row("grt_09"),
        row("grt_unknown"),
    );
    let names = ModuleNames::default();
    assert_eq!(refusal(&granted.effect), None);
    assert!(detail(&granted, &names, 0, None).contains("granted"));
    // The module that keeps it goes by its plain name, never its id.
    assert!(detail(&granted, &names, 0, None).ends_with("kept by Service Connections"));
    assert_eq!(refusal(&denied.effect), Some("Not allowed"));
    assert!(!detail(&denied, &names, 0, None).contains("granted"));
    assert_eq!(scope_line(&denied.scope), "Never read your mail");
    assert_eq!(refusal(&unknown.effect), Some("Unknown answer"));
    assert!(!detail(&unknown, &names, 0, None).contains("granted"));
}

#[test]
fn gmail_rules_name_only_connections_on_the_sender_and_keep_distinct_revokes() {
    use crate::wire::connections::decode_overview;
    use serde_json::json;
    let recording: serde_json::Value = serde_json::from_str(fixture!(
        "permissions-email-scope-v1/served-list-new-reader.json"
    ))
    .unwrap();
    let mut held = Permissions::default();
    held.inventory = Some(permissions::tests::inventory_of_reply(&recording["reply"]));
    let sender = "0123456789abcdef0123456789abcdef";
    let unknown = "Connection: Unknown connection\nConnection ID: connection-1";
    let first = json!({"connection_id":"connection-1", "name":"Google Mail"});
    let distinct = json!({"connection_id":"connection-2", "name":"Support"});
    for (computer, rows, expected, other) in [
        (
            sender,
            json!([first, distinct]),
            "Connection: Google Mail",
            "Connection: Support",
        ),
        (
            sender,
            json!([first,{"connection_id":"connection-2","name":" google MAIL "}]),
            "Connection: Google Mail\nConnection ID: connection-1",
            "Connection: google MAIL\nConnection ID: connection-2",
        ),
        (
            sender,
            json!([first, first, distinct]),
            unknown,
            "Connection: Support",
        ),
        (
            sender,
            json!([{"connection_id":"connection-1"},distinct]),
            unknown,
            "Connection: Support",
        ),
        (
            sender,
            json!([first,distinct,{"connection_id":true}]),
            unknown,
            "Connection: Unknown connection\nConnection ID: connection-2",
        ),
        (
            "other-computer",
            json!([first, distinct]),
            unknown,
            "Connection: Unknown connection\nConnection ID: connection-2",
        ),
    ] {
        let body =
            json!({"result":{"digest":"example", "connections":rows, "bots":[],"search":[]}});
        let overview = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
        let names = ModuleNames::default();
        let shown = Shown {
            connections: Connections::from_overview(computer, &overview),
            ..everyone(&names)
        };
        let View::List(list) = view(&held, &Model::sample(0), shown, Workers::default(), None, 0)
        else {
            panic!()
        };
        let matched = list.given[0]
            .rows
            .iter()
            .filter(|row| row.scope.ends_with("To: Example.Reader@example.test"))
            .collect::<Vec<_>>();
        assert_eq!(matched.len(), 2);
        assert_ne!(matched[0].scope, matched[1].scope);
        for (id, label) in [
            ("gmail-exact", expected),
            ("gmail-exact-other-connection", other),
        ] {
            let row = matched
                .iter()
                .find(|r| r.revoke.as_ref().unwrap().grant.id == id)
                .unwrap();
            assert!(
                row.scope.contains(&format!("\n{label}\nFrom:")),
                "{}",
                row.scope
            );
            assert_eq!(
                permissions::revoke_params(&row.revoke.as_ref().unwrap().grant),
                json!({"id":id,"module":"plexus"})
            );
        }
    }
}

/// Service Connections' recorded list with permissions for one tool and for one
/// address that count on two computers. The one for email has no scope of a
/// sign-in here, so the row says it in Service Connections' words. While this
/// computer catches up with the others, each says that it doesn't count yet;
/// the "no" beside them does. The recording names the computers by their ids
/// alone; Approvals, which the app asks, says of each how it stands there.
#[test]
fn a_permission_for_a_tool_or_an_address_on_several_computers_says_what_it_allows() {
    let served = |mut grant: serde_json::Value| {
        if let Some(ids) = grant["fleet"]["computers"].as_array() {
            let states = ids
                .iter()
                .map(|id| serde_json::json!({"machine_id": id, "name": null, "state": "applied"}));
            grant["fleet"]["computers"] = states.collect();
        }
        grant
    };
    let rows = |source: &str| {
        let recorded: serde_json::Value = serde_json::from_str(source).unwrap();
        let grants = recorded["reply"]["result"]["grants"].as_array().unwrap();
        let grants: Vec<_> = grants.iter().cloned().map(served).collect();
        let reply = serde_json::json!({
            "modules": [{"module": "plexus", "status": "ok", "grants": grants}],
            "version": "v",
        });
        let mut held = Permissions::default();
        held.inventory = Some(permissions::tests::inventory_of_reply(&reply));
        assert!(
            held.inventory.as_ref().unwrap().grants.iter().all(|grant| {
                let shared = grant.shared.as_ref();
                shared.is_some_and(|shared| shared.flaw.is_none())
            }),
            "each is read whole"
        );
        let list = list_of(&held, None);
        let of = list.given.into_iter().flat_map(|holder| holder.rows);
        of.map(|row| (row.scope, row.problem)).collect::<Vec<_>>()
    };
    let words = [
        "Cedar may use \u{201c}Mail\u{201d} for Save note",
        "Cedar may send email from me@example.com to anna@example.com",
    ];
    let here = rows(fixture!("shared-always-allow-v1.1/permissions-list.json"));
    assert_eq!(here.len(), 2);
    let behind = rows(fixture!(
        "shared-always-allow-v1.1/permissions-list-catching-up.json"
    ));
    for said in words {
        let one = here.iter().find(|(scope, _)| scope == said);
        assert_eq!(one.expect(said).1, None);
        let one = behind.iter().find(|(scope, _)| scope == said);
        let problem = one.expect(said).1.as_deref().expect("why it doesn't count");
        assert!(problem.starts_with("Doesn't count yet: "), "{problem}");
    }
}

#[test]
fn email_rules_distinguish_the_account_senders_and_every_recipient_scope() {
    let rows = |source: &str| {
        let recording: serde_json::Value = serde_json::from_str(source).unwrap();
        let mut held = Permissions::default();
        held.inventory = Some(permissions::tests::inventory_of_reply(&recording["reply"]));
        let list = list_of(&held, None);
        assert_eq!(list.given.len(), 1);
        list.given
            .into_iter()
            .next()
            .unwrap()
            .rows
            .into_iter()
            .map(|row| {
                let grant = row
                    .revoke
                    .expect("a rule can be revoked individually")
                    .grant;
                (grant.id, row.scope)
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let actual = rows(fixture!(
        "permissions-email-scope-v1/served-list-new-reader.json"
    ));
    assert_eq!(actual.len(), 5);
    assert!(actual.contains_key("gmail-exact-other-connection"));
    assert_eq!(
        actual["gmail-exact"],
        "Gmail · Example.Sender@example.test · Unknown computer · 01234567\nConnection: Unknown connection\nConnection ID: connection-1\nFrom: Alias@example.test, Example.Sender@example.test\nTo: Example.Reader@example.test"
    );
    assert_eq!(
        actual["gmail-domain"],
        "Gmail · Example.Sender@example.test · Unknown computer · 01234567\nConnection: Unknown connection\nConnection ID: connection-1\nFrom: Alias@example.test, Example.Sender@example.test\nTo: Anyone at example.test"
    );
    assert_eq!(
        actual["apple-mail-personal"],
        "Apple Mail · Personal@example.test · Unknown computer · 01234567\nFrom: Personal@example.test\nTo: Anyone"
    );
    assert_eq!(
        actual["apple-mail-work"],
        "Apple Mail · Work@example.test · Unknown computer · 01234567\nFrom: Work@example.test\nTo: Anyone"
    );
    let old = rows(fixture!(
        "permissions-email-scope-v1/served-list-old-reader.json"
    ));
    assert_eq!(old.len(), 5);
    assert!(
        old.values()
            .all(|scope| scope == "Email permission details are unavailable.")
    );
    let after = rows(fixture!(
        "permissions-email-scope-v1/served-list-after-revoke.json"
    ));
    assert_eq!(after.len(), 4);
    assert!(!after.contains_key("apple-mail-personal"));
    assert_eq!(after["apple-mail-work"], actual["apple-mail-work"]);
}

#[test]
fn plexus_rules_use_the_existing_permissions_list_words() {
    const NOW: i64 = 1_765_324_800_000;
    let mut model = Model::sample(NOW);
    model.agents[0].id = "agent-a".into();
    model.agents[0].name = "ALF".into();
    let mut held = Permissions::default();
    held.apply_read(Ok((
        permissions::InventoryRead::Full(permissions::tests::plexus_rule_inventory()),
        vec![],
    )));
    let View::List(list) = view(
        &held,
        &model,
        everyone(&ModuleNames::default()),
        Workers::default(),
        None,
        NOW,
    ) else {
        panic!("the permissions list must show the five rules");
    };
    let rows: Vec<_> = list
        .given
        .iter()
        .flat_map(|group| {
            group.rows.iter().map(|row| {
                (
                    row.subject.as_str(),
                    group.name.as_str(),
                    row.scope.as_str(),
                    row.refusal,
                    row.detail.contains(" · granted "),
                )
            })
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "Test Mail (work): Send mail",
                "ALF",
                "ALF may send mail to abc@example.com, from your answer on 10 Dec",
                None,
                true,
            ),
            (
                "Test Mail (work): Send mail",
                "ALF",
                "ALF may send mail to anyone at example.com",
                None,
                true,
            ),
            (
                "Test Mail (work): Draft",
                "ALF",
                "ALF may use “Test Mail” for draft",
                None,
                true,
            ),
            (
                "Test Mail (work): Send mail",
                "any Fonso",
                "No Fonso may send mail to x@example.com",
                Some("Not allowed"),
                false,
            ),
            (
                "Test Mail (work): Send mail",
                "any Fonso",
                "Any Fonso may send mail to anyone at example.com",
                None,
                true,
            ),
        ]
    );
}

#[test]
fn plexus_rules_name_an_any_holder_without_a_usable_label() {
    let reply = serde_json::json!({
        "modules": [{"module": "plexus", "status": "ok", "grants": [
            {"id": "missing", "module": "plexus", "holder": {"kind": "any"}},
            {"id": "empty", "module": "plexus", "holder": {"kind": "any", "label": ""}},
        ]}],
        "version": "v",
    });
    let inventory = permissions::tests::inventory_of_reply(&reply);
    let model = Model::sample(0);
    assert_eq!(inventory.grants.len(), 2);
    let holders: Vec<_> = inventory
        .grants
        .iter()
        .map(|row| holder_name(&row.holder, &model))
        .collect();
    assert_eq!(holders, ["any Fonso", "any Fonso"]);
}

/// A holder of a kind this app doesn't know shows by the name the
/// permissions module gave it, and by its kind when it has none.
#[test]
fn an_unknown_holder_shows_by_its_name() {
    let model = Model::sample(0);
    let named = Holder::Other {
        kind: "schedule".into(),
        label: Some("Nightly digest".into()),
    };
    assert_eq!(holder_name(&named, &model), "Nightly digest");
    let unnamed = Holder::Other {
        kind: "schedule".into(),
        label: None,
    };
    assert_eq!(holder_name(&unnamed, &model), "Held by a schedule");
}

/// Each program on a paired computer holds its own group, named by the
/// permissions module, never as the person's.
#[test]
fn a_paired_computers_programs_show_as_their_own_holders() {
    let model = Model::sample(0);
    let list: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-federated-v1/federated-holders.json"
    ))
    .unwrap();
    let inventory = permissions::tests::inventory_of_reply(&list["reply"]);
    let names: Vec<String> = ordered(&inventory, None)
        .iter()
        .map(|(holder, _)| holder_name(holder, &model))
        .collect();
    assert_eq!(
        names,
        [
            "Juniper \u{b7} Sage",
            "Juniper \u{b7} worker for Sage",
            "Juniper \u{b7} worker",
            "Juniper \u{b7} flow Morning-digest v3",
            "Juniper \u{b7} any program",
            "Juniper \u{b7} everything on it",
        ]
    );
}

/// A module or enrolled holder shows by its name, or by its id when it
/// has none.
#[test]
fn module_and_enrolled_holders_show_by_name() {
    let model = Model::sample(0);
    let list: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-holder-labels-v1/list-all-holder-labels.json"
    ))
    .unwrap();
    let inventory = permissions::tests::inventory_of_reply(&list["reply"]);
    let names: Vec<String> = ordered(&inventory, None)
        .iter()
        .map(|(holder, _)| holder_name(holder, &model))
        .collect();
    assert_eq!(names, ["Web Indexer", "Kitchen tablet", "unnamed"]);
}

#[test]
fn permissions_keep_the_last_inventory_after_a_failed_refresh() {
    let model = Model::sample(0);
    let names = ModuleNames::default();
    let mut held = Permissions::default();
    let view = |held: &Permissions| {
        super::view(held, &model, everyone(&names), Workers::default(), None, 0)
    };
    assert!(matches!(view(&held), View::Reading));
    held.apply_read(Err("Approvals didn’t answer in time.".into()));
    assert!(
        matches!(view(&held), View::Failed(reason) if reason == "Approvals didn’t answer in time.")
    );
    held.apply_read(Ok((
        permissions::InventoryRead::Full(Inventory::default()),
        vec![],
    )));
    assert!(
        matches!(view(&held), View::List(list) if list.count == "0" && list.stale.is_none() && list.empty == Some(crate::panes::empty::Empty::new(
            "No standing permissions",
            "Fonsos ask each time they need one.",
            "No standing permissions. Fonsos ask each time they need one.",
        )))
    );

    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-federated-v1/federated-holders.json"
    ))
    .unwrap();
    held.apply_read(permissions::inventory(&sample["reply"]));
    held.apply_read(Err("Approvals didn’t answer in time.".into()));
    assert!(
        matches!(view(&held), View::List(list) if list.count == "6" && list.given.len() == 6 && list.empty.is_none() && list.stale.is_some())
    );
}

/// The sample puts two providers' grants in one array. Approvals relays
/// them under separate module names, so Revoke can only reach the owner.
fn provider_inventory() -> Inventory {
    let list: serde_json::Value =
        serde_json::from_str(fixture!("permissions-v1/provider-list.json")).unwrap();
    let grants = list["reply"]["grants"].as_array().unwrap();
    let (browser, vault) = grants.split_at(5);
    let reply = serde_json::json!({
        "modules": [
            { "module": "cerebellum", "status": "ok", "grants": browser },
            { "module": "claustrum", "status": "ok", "grants": vault },
        ],
        "version": "v",
    });
    let inventory = permissions::tests::inventory_of_reply(&reply);
    assert_eq!(inventory.grants.len(), 8);
    inventory
}

/// In an Alfonso's group the pane lists what that Alfonso holds and what
/// its workers hold, and nothing another holder has: not the flows', not
/// a schedule's, not another Alfonso's. Its count and keys follow the
/// shorter list.
#[test]
fn a_group_lists_only_its_alfonsos_permissions_and_its_workers() {
    let model = Model::sample(0);
    let names = ModuleNames::default();
    let mut held = Permissions::default();
    held.inventory = Some(provider_inventory());
    let in_group = |alfonso, workers| {
        let shown = Shown {
            alfonso: Some(alfonso),
            names: &names,
            computers: None,
            called: &Default::default(),
            connections: Connections::default(),
            computer: None,
            zone: Zone::Utc,
        };
        match view(&held, &model, shown, workers, None, 0) {
            View::List(list) => list,
            _ => panic!("the inventory is held"),
        }
    };
    let list = in_group("agent-alf", Workers { open: true });
    let holders: Vec<&str> = list.given.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(holders, ["A Fonso"]);
    assert_eq!(list.given[0].agent.as_deref(), Some("agent-alf"));
    let workers = list.workers.expect("its worker's permission");
    let holders: Vec<&str> = workers.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(holders, ["A worker of a Fonso"]);
    assert_eq!(workers.groups[0].agent.as_deref(), Some("agent-alf"));
    assert_eq!(list.count, "5");
    let alf = Some("agent-alf");
    let ids: Vec<_> = flat(held.inventory.as_ref().unwrap(), alf, true)
        .map(|grant| grant.id.as_str())
        .collect();
    assert_eq!(ids.len(), 5);
    assert_eq!(
        step(&held, alf, Workers { open: true }, None, isize::MAX),
        Some(4)
    );
    assert_eq!(
        picked(&held, alf, Workers { open: true }, Some(4)).map(|grant| grant.holder),
        Some(Holder::Worker("agent-alf".into()))
    );
    // Outside any group, every holder's.
    let everything = match view(&held, &model, everyone(&names), Workers::default(), None, 0) {
        View::List(list) => list,
        _ => panic!("the inventory is held"),
    };
    assert_eq!(everything.given.len(), 4);
    assert!(
        everything
            .given
            .iter()
            .any(|group| { group.name.starts_with("The automation ") && group.agent.is_none() })
    );
    assert_eq!(
        everything.count,
        held.inventory.as_ref().unwrap().grants.len().to_string()
    );
    // An Alfonso that holds none has an empty list, as any empty list says.
    let none = in_group("agent-other", Workers::default());
    assert!(none.given.is_empty() && none.workers.is_none());
    assert_eq!(none.count, "0");
    assert!(none.empty.is_some());
}

/// A module whose permissions can't be listed is named by its plain name,
/// never by its id: the catalog's name where it gives one, else words made
/// from the id, as Settings names a module the catalog doesn't.
#[test]
fn a_module_that_cant_list_its_permissions_is_named_plainly() {
    let model = Model::sample(0);
    let catalog: serde_json::Value = serde_json::from_str(
        r#"{"op":"catalog.list","generation":1,"modules":[{"module_id":"model-runner","display_name":"Model Runner","roles":[],"control_ops":[]}]}"#,
    )
    .unwrap();
    let names = ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap());
    let mut held = Permissions::default();
    held.inventory = Some(Inventory {
        grants: Vec::new(),
        missing: vec![
            permissions::Missing {
                module: "model-runner".into(),
                status: "unsupported".into(),
            },
            permissions::Missing {
                module: "plexus-relay".into(),
                status: "unreachable".into(),
            },
        ],
        version: "v".into(),
        ..Inventory::default()
    });
    let View::List(list) = view(&held, &model, everyone(&names), Workers::default(), None, 0)
    else {
        panic!("the inventory is held")
    };
    assert_eq!(
        list.missing,
        [
            "Model Runner can\u{2019}t list its permissions, so they aren\u{2019}t shown.",
            "Plexus relay couldn\u{2019}t be read, so its permissions aren\u{2019}t shown.",
        ]
    );
}

/// The list as cingulate serves it with a saved revoke waiting on its one
/// row, `computer-1`, held by `agent-alf` in Browser and Computer Use.
fn waiting() -> Permissions {
    let list: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-v1/served-list-all-revoke-pending.json"
    ))
    .unwrap();
    let mut held = Permissions::default();
    held.apply_read(permissions::inventory(&list["reply"]));
    held
}

pub(super) fn list_of(held: &Permissions, alfonso: Option<&str>) -> List {
    let names = ModuleNames::default();
    let shown = Shown {
        alfonso,
        names: &names,
        computers: None,
        called: &Default::default(),
        connections: Connections::default(),
        computer: None,
        zone: Zone::Utc,
    };
    match view(held, &Model::sample(0), shown, Workers::default(), None, 0) {
        View::List(list) => *list,
        _ => panic!("the inventory is held"),
    }
}

/// A row with a saved revoke waiting says "Revoke pending" where its
/// Revoke button was, and offers no second revoke, by pointer or key.
#[test]
fn a_row_with_a_saved_revoke_says_so_and_offers_no_revoke() {
    let held = waiting();
    let list = list_of(&held, None);
    let row = &list.given[0].rows[0];
    assert_eq!(row.status.as_deref(), Some("Revoke pending"));
    assert!(row.revoke.is_none(), "no Revoke button");
    let grant = picked(&held, None, Workers::default(), Some(0)).unwrap();
    assert!(!revocable(&held, &grant), "no Revoke key");
    assert!(
        list.saved.is_empty(),
        "the row says it; no revoke was answered here"
    );

    // The same row without the mark offers its revoke again.
    let mut open = held;
    open.inventory.as_mut().unwrap().grants[0].revoke_pending = false;
    let list = list_of(&open, None);
    assert!(list.given[0].rows[0].revoke.is_some());
    let grant = picked(&open, None, Workers::default(), Some(0)).unwrap();
    assert!(revocable(&open, &grant));
}

#[test]
fn a_denial_whose_saved_removal_was_not_applied_can_be_reviewed_again() {
    let mut held = waiting();
    let mut waiting = held.inventory.clone().unwrap();
    waiting.grants[0].effect = Effect::Deny;
    let mut returned = waiting.clone();
    returned.grants[0].revoke_pending = false;
    returned.version = "after".to_owned();
    let grant = returned.grants[0].clone();
    let mut before = returned.clone();
    before.version = "before".to_owned();
    held.apply_read(Ok((permissions::InventoryRead::Full(before), vec![])));
    assert!(revocable(&held, &grant));
    held.revoked(&grant, Revoke::Sending, None);
    held.revoked(&grant, Revoke::Pending(None), None);
    held.apply_read(Ok((
        permissions::InventoryRead::Full(waiting.clone()),
        vec![],
    )));
    assert!(!revocable(&held, &waiting.grants[0]));
    assert_eq!(held.saved.len(), 1);
    held.apply_read(Ok((permissions::InventoryRead::Full(returned), vec![])));
    assert!(held.saved.is_empty());
    assert!(
        revocable(&held, &grant),
        "the same denial still says {:?}",
        revoke_status(&held, &grant)
    );
    assert!(list_of(&held, None).given[0].rows[0].revoke.is_some());
}

#[test]
fn a_revoke_is_only_for_the_module_that_issued_the_id() {
    let mut held = waiting();
    let list = held.inventory.as_mut().unwrap();
    list.grants[0].revoke_pending = false;
    let first = list.grants[0].clone();
    let mut second = first.clone();
    second.module = "plexus".into();
    list.grants.push(second.clone());
    held.revoked(&first, Revoke::Sending, None);
    assert!(!revocable(&held, &first));
    assert!(revocable(&held, &second));
    assert_eq!(revoke_status(&held, &second), None);
    held.revoked(&second, Revoke::Revoked, None);
    assert_eq!(revoke_status(&held, &first), Some(Revoke::Sending.words()));
    assert_eq!(revoke_status(&held, &second), Some(Revoke::Revoked.words()));
}

#[test]
fn a_missing_module_does_not_finish_a_request_that_is_still_out() {
    let mut held = waiting();
    let mut returned = held.inventory.clone().unwrap();
    returned.grants[0].revoke_pending = false;
    let grant = returned.grants[0].clone();
    held.apply_read(Ok((
        permissions::InventoryRead::Full(returned.clone()),
        vec![],
    )));
    assert!(revocable(&held, &grant));
    held.revoked(&grant, Revoke::Sending, None);
    let missing = Inventory {
        missing: vec![permissions::Missing {
            module: grant.module.clone(),
            status: "unreachable".into(),
        }],
        ..Inventory::default()
    };
    held.apply_read(Ok((permissions::InventoryRead::Full(missing), vec![])));
    held.apply_read(Ok((permissions::InventoryRead::Full(returned), vec![])));
    assert!(!revocable(&held, &grant));
    assert_eq!(revoke_status(&held, &grant), Some(Revoke::Sending.words()));
    held.revoked(&grant, Revoke::Refused("Not confirmed".into()), None);
    assert!(revocable(&held, &grant));
}

#[test]
fn a_revoke_press_requires_the_reviewed_row_and_a_retryable_outcome() {
    let mut held = waiting();
    held.inventory.as_mut().unwrap().grants[0].revoke_pending = false;
    let grant = held.inventory.as_ref().unwrap().grants[0].clone();
    assert!(revocable(&held, &grant));
    for (outcome, retry) in [
        (Revoke::Sending, false),
        (Revoke::Revoked, false),
        (Revoke::Stopping, false),
        (Revoke::AlreadyGone, false),
        (Revoke::Unknown, true),
        (Revoke::Refused("Declined".into()), true),
    ] {
        held.revoked(&grant, outcome.clone(), None);
        assert_eq!(revocable(&held, &grant), retry, "{outcome:?}");
    }
    held.inventory.as_mut().unwrap().grants[0]
        .scope
        .push_str(" changed");
    assert!(!revocable(&held, &grant));
    let current = &held.inventory.as_ref().unwrap().grants[0];
    assert!(revocable(&held, current));
    held.inventory = None;
    assert!(!revocable(&held, &grant));
}

/// A revoke answered `pending` puts a notice over the list that names the
/// module that applies it by its plain name, and the computer the grant is
/// on when the app knows of others; the row itself says so too, and takes
/// no second revoke even before a read marks it. A page about another
/// Alfonso shows no notice for this one's grant.
#[test]
fn a_saved_revoke_shows_a_notice_naming_its_module() {
    let mut held = waiting();
    let grant = held.inventory.as_ref().unwrap().grants[0].clone();
    held.inventory.as_mut().unwrap().grants[0].revoke_pending = false;
    held.revoked(&grant, Revoke::Pending(None), None);
    let list = list_of(&held, None);
    assert_eq!(
        list.saved,
        ["Revoke pending. Browser and Computer Use applies it as soon as it can."]
    );
    assert_eq!(
        list.given[0].rows[0].status.as_deref(),
        Some("Revoke pending")
    );
    assert!(!revocable(&held, &grant));
    assert_eq!(list_of(&held, Some("agent-alf")).saved.len(), 1);
    assert!(list_of(&held, Some("agent-other")).saved.is_empty());

    let mut paired = waiting();
    paired.revoked(&grant, Revoke::Pending(None), Some("Studio".into()));
    let mut other = grant.clone();
    other.id = "computer-2".into();
    paired.revoked(&other, Revoke::Pending(None), Some("Studio".into()));
    assert_eq!(
        list_of(&paired, None).saved,
        ["Revoke pending on Studio. Browser and Computer Use applies it as soon as it can."],
        "two saved revokes that read alike show one notice"
    );
}

/// What the service said a removal waits for is the whole notice, as it is:
/// it names no module or computer beside it, whatever this app knows. The
/// row's own words stay the same.
#[test]
fn a_saved_revokes_own_words_are_the_whole_notice() {
    let words = "The rule is removed. Apple Mail may still finish an email or draft that was \
                 already handed to it.";
    let mut held = waiting();
    let grant = held.inventory.as_ref().unwrap().grants[0].clone();
    let outcome = Revoke::Pending(Some(words.into()));
    held.revoked(&grant, outcome, Some("Studio".into()));
    let list = list_of(&held, None);
    assert_eq!(list.saved, [words]);
    assert_eq!(
        list.given[0].rows[0].status.as_deref(),
        Some("Revoke pending")
    );
    assert!(list_of(&held, Some("agent-other")).saved.is_empty());
}

/// A project folder's grants group under "Everyone in \u{2026}": the name the
/// permissions module gives the folder, or the folder's own last name when
/// it gives none, even with a trailing slash. A project is no Alfonso's, so
/// its grants show outside any group and never in an Alfonso's own.
#[test]
fn a_projects_grants_group_under_everyone_in_its_name() {
    let model = Model::sample(0);
    let list: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-v1/served-list-all-project-holder.json"
    ))
    .unwrap();
    let inventory = permissions::tests::inventory_of_reply(&list["reply"]);
    let names: Vec<String> = ordered(&inventory, None)
        .iter()
        .map(|(holder, _)| holder_name(holder, &model))
        .collect();
    assert_eq!(names, ["Everyone in Example App"]);
    assert_eq!(flat(&inventory, None, false).count(), 1);
    assert!(
        flat(&inventory, Some("agent-alf"), true).next().is_none(),
        "no Fonso's group lists the project grant"
    );

    let unlabeled = serde_json::json!({
        "modules": [{ "module": "aft", "status": "ok", "grants": [
            {"id": "plain", "module": "aft",
             "holder": {"kind": "project", "project_root": "/Users/example/Work/app"}},
            {"id": "slashed", "module": "aft",
             "holder": {"kind": "project", "project_root": "/Users/example/Work/app/"}},
            {"id": "blank", "module": "aft",
             "holder": {"kind": "project", "project_root": "/Users/example/Work/app", "label": ""}},
            {"id": "windows", "module": "aft",
             "holder": {"kind": "project", "project_root": "C:\\Users\\example\\Work\\app\\"}},
        ]}],
        "version": "v",
    });
    let rows = permissions::tests::inventory_of_reply(&unlabeled).grants;
    let names: Vec<String> = rows
        .iter()
        .map(|row| holder_name(&row.holder, &model))
        .collect();
    assert_eq!(
        names,
        [
            "Everyone in app",
            "Everyone in app",
            "Everyone in app",
            "Everyone in app",
        ],
        "the folder's last name stands in without a usable label"
    );
}

#[test]
fn email_replies_rows_name_the_inbox_and_keep_the_account_separate() {
    let served: serde_json::Value = serde_json::from_str(fixture!(
        "permissions-email-scope-v1.2/served-list-replies-reader.json"
    ))
    .unwrap();
    let mut held = Permissions::default();
    held.apply_read(permissions::inventory(&served["reply"]));
    let list = list_of(&held, None);
    assert_eq!(list.count, "2");
    let rows = &list.given[0].rows;
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row.subject, "Reply to emails sent to billing@example.test");
        assert!(!row.scope.contains("Anyone"));
        let id = row.revoke.as_ref().unwrap().grant.id.as_str();
        let account = if id == "mail-replies" {
            "mailbox@example.test"
        } else {
            "Example.Sender@example.test"
        };
        assert!(row.scope.contains(account), "{id}: {}", row.scope);
    }
    let mut reply = served["reply"].clone();
    reply["modules"][0]["grants"][0]["email_scope"]["from"][0] =
        serde_json::json!("mailbox@example.test");
    held.apply_read(permissions::inventory(&reply));
    let list = list_of(&held, None);
    let same = list.given[0]
        .rows
        .iter()
        .find(|row| row.subject == "Reply to emails sent to mailbox@example.test")
        .unwrap();
    assert!(
        !same.scope.contains("mailbox@example.test"),
        "the account is already named in the title"
    );
}

/// The recorded shared row, `provider-row` in `plexus`, beside `rows`.
fn shared_list(rows: Vec<serde_json::Value>) -> Permissions {
    let recorded: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-fleet-v1.7/served-list-applied.json"
    ))
    .unwrap();
    let mut reply = recorded["reply"].clone();
    let grants = reply["modules"][0]["grants"].as_array_mut().unwrap();
    grants.extend(rows);
    let mut held = Permissions::default();
    held.apply_read(permissions::inventory(&reply));
    held
}

/// An ordinary grant of `plexus`'s with no `fleet` or `revoke`.
fn plain_row(id: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "module": "plexus",
        "holder": {"kind": "agent", "agent_id": "agent-alf"},
        "subject_label": "Notes",
        "scope_label": "read your notes",
    })
}

/// Every `permissions.revoke` the pane could send: from each drawn Revoke
/// button, and from the Revoke shortcut at every row the cursor reaches.
/// The app sends one only through these, and only when [`revocable`].
fn sendable(held: &Permissions) -> Vec<Operation> {
    let list = list_of(held, None);
    let mut sent: Vec<Operation> = list
        .given
        .iter()
        .flat_map(|group| &group.rows)
        .filter_map(|row| row.revoke.as_ref())
        .filter(|control| revocable(held, &control.grant))
        .map(|control| revoke_operation(&control.grant))
        .collect();
    let workers = Workers { open: true };
    let mut cursor = 0;
    while let Some(grant) = picked(held, None, workers, Some(cursor)) {
        if revocable(held, &grant) {
            sent.push(revoke_operation(&grant));
        }
        cursor += 1;
    }
    sent
}

/// A shared row is never removed by the single-target revoke: no button,
/// no shortcut, so no `permissions.revoke` is sent for it. An ordinary row
/// beside it keeps both.
#[test]
fn a_shared_row_offers_no_single_target_revoke() {
    let held = shared_list(vec![plain_row("neighbour")]);
    let list = list_of(&held, None);
    let rows = &list.given[0].rows;
    assert_eq!(rows.len(), 2);
    assert!(rows[0].revoke.is_none() && rows[0].status.is_none());
    let shared = picked(&held, None, Workers::default(), Some(0)).unwrap();
    assert!(shared.shared.is_some());
    assert!(!revocable(&held, &shared), "no Revoke key");
    assert!(rows[1].revoke.is_some());
    let targets: Vec<String> = sendable(&held).into_iter().map(|op| op.target).collect();
    assert_eq!(
        targets,
        ["plexus/neighbour", "plexus/neighbour"],
        "only the ordinary row, by button and by key"
    );

    let alone = shared_list(Vec::new());
    assert!(sendable(&alone).is_empty(), "no permissions.revoke is sent");
}

/// A row that shares its module and id with a shared row offers no revoke,
/// even through a button drawn before the read that showed the shared row,
/// while an unrelated row stays usable.
#[test]
fn an_aliased_row_offers_no_revoke_even_from_an_earlier_drawing() {
    let mut held = Permissions::default();
    let reply = serde_json::json!({
        "modules": [{"module": "plexus", "status": "ok",
                     "grants": [plain_row("provider-row"), plain_row("neighbour")]}],
        "version": "v1",
    });
    held.apply_read(permissions::inventory(&reply));
    let drawn = list_of(&held, None).given[0].rows[0]
        .revoke
        .as_ref()
        .map(|control| control.grant.clone())
        .expect("an ordinary row's button");
    assert!(revocable(&held, &drawn));

    let held = shared_list(vec![plain_row("provider-row"), plain_row("neighbour")]);
    assert!(
        !revocable(&held, &drawn),
        "the earlier button sends nothing"
    );
    let list = list_of(&held, None);
    let rows = &list.given[0].rows;
    assert!(rows[0].revoke.is_none() && rows[1].revoke.is_none());
    assert!(rows[2].revoke.is_some(), "the unrelated row");
    let targets: Vec<String> = sendable(&held).into_iter().map(|op| op.target).collect();
    assert_eq!(targets, ["plexus/neighbour", "plexus/neighbour"]);
}

/// A shared row that can't be read completely, and one with the legacy
/// marker, offer no revoke either; the marked one says a removal waits.
#[test]
fn flagged_and_marked_shared_rows_offer_no_revoke() {
    let recorded: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-fleet-v1.7/served-list-applied.json"
    ))
    .unwrap();
    let mut damaged = recorded["reply"]["modules"][0]["grants"][0].clone();
    damaged["id"] = "damaged-row".into();
    damaged["fleet"] = serde_json::Value::Null;
    let mut marked = recorded["reply"]["modules"][0]["grants"][0].clone();
    marked["id"] = "marked-row".into();
    marked["revoke_pending"] = serde_json::json!({"requested_at_ms": 1_060_000});
    let held = shared_list(vec![damaged, marked]);
    let list = list_of(&held, None);
    let rows = &list.given[0].rows;
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.revoke.is_none()));
    assert_eq!(rows[1].status, None);
    assert_eq!(rows[2].status.as_deref(), Some("Revoke pending"));
    assert!(sendable(&held).is_empty());
}

/// The whole list, with the app's record of shared removals.
fn list_with(held: &Permissions, removals: &Removals) -> List {
    let names = ModuleNames::default();
    match view_of(
        held,
        removals,
        &Model::sample(0),
        everyone(&names),
        Workers::default(),
        None,
        0,
    ) {
        View::List(list) => *list,
        _ => panic!("the inventory is held"),
    }
}

#[test]
fn a_removal_shows_the_grant_date_without_an_active_lifetime() {
    for (recording, current) in [
        ("applied", true),
        ("kept-local-removal", true),
        ("removal-applied", false),
        ("kept-removal-in-progress", false),
    ] {
        let held = recorded::held(&recorded::reply(recording));
        let list = list_with(&held, &Removals::default());
        let row = &list.given[0].rows[0];
        assert!(matches!(row.shared, Some(SharedRow::Card(_))));
        assert_eq!(
            row.detail.contains("Until revoked"),
            current,
            "{recording}: {}",
            row.detail
        );
        assert!(
            row.detail.to_lowercase().contains("granted "),
            "{recording}: {}",
            row.detail
        );
        assert!(row.detail.contains("kept by "));
    }
}

/// A shared card reads its computers; an ordinary row beside it has none.
#[test]
fn a_shared_row_carries_its_card_and_an_ordinary_row_none() {
    let held = shared_list(vec![plain_row("neighbour")]);
    let list = list_of(&held, None);
    let rows = &list.given[0].rows;
    match &rows[0].shared {
        Some(SharedRow::Card(card)) => {
            assert_eq!(card.summary, "1 of 2 computers confirmed");
            assert_eq!(card.computers.len(), 2);
            assert_eq!(
                card.scopes,
                Some(Scopes {
                    this_computer: true,
                    all_computers: false,
                })
            );
        }
        other => panic!("no card: {other:?}"),
    }
    assert!(rows[1].shared.is_none());
    assert!(list.given[0].notices.is_empty());
}

/// A removal whose row left the list stays as a notice under its holder.
/// It is no card: no count includes it, and while it shows the list
/// doesn't say there are no permissions.
#[test]
fn a_notice_is_not_counted_and_hides_the_empty_sentence() {
    let in_progress = serde_json::from_str::<serde_json::Value>(include_str!(
        "../../../../../fixtures/permissions-fleet-v1.7/served-list-kept-removal-in-progress.json"
    ))
    .unwrap();
    let expired = serde_json::from_str::<serde_json::Value>(include_str!(
        "../../../../../fixtures/permissions-fleet-v1.7/served-list-removal-retention-expired.json"
    ))
    .unwrap();
    let mut held = Permissions::default();
    let mut removals = Removals::default();
    held.begin_read();
    held.apply_read(permissions::inventory(&in_progress["reply"]));
    removals.read(held.inventory.as_ref().unwrap(), held.read_sequence());
    let named = list_with(&held, &removals).given[0].name.clone();

    held.begin_read();
    held.apply_read(permissions::inventory(&expired["reply"]));
    removals.read(held.inventory.as_ref().unwrap(), held.read_sequence());
    let list = list_with(&held, &removals);
    assert_eq!(list.count, "0");
    assert!(list.empty.is_none());
    assert_eq!(list.given.len(), 1);
    assert_eq!(list.given[0].name, named, "the holder it was given to");
    assert!(list.given[0].rows.is_empty());
    let notice = &list.given[0].notices[0];
    assert_eq!(
        (
            notice.subject.as_str(),
            notice.scope.as_str(),
            notice.sentence
        ),
        (
            "Hire helpers",
            "Hire helpers without asking again",
            "Removal hasn\u{2019}t been confirmed. This permission may still be in effect."
        )
    );
    assert_eq!(step(&held, None, Workers::default(), None, 1), None);

    // With nothing held, the same empty list says so.
    assert!(list_with(&held, &Removals::default()).empty.is_some());
}

/// A module that can't be read lists no rows, keeps its sentence, and its
/// unresolved removals show only as notices.
#[test]
fn a_module_that_cant_be_read_lists_no_rows_and_keeps_its_notices() {
    let in_progress = serde_json::from_str::<serde_json::Value>(include_str!(
        "../../../../../fixtures/permissions-fleet-v1.7/served-list-kept-removal-in-progress.json"
    ))
    .unwrap();
    let mut held = Permissions::default();
    let mut removals = Removals::default();
    held.begin_read();
    held.apply_read(permissions::inventory(&in_progress["reply"]));
    removals.read(held.inventory.as_ref().unwrap(), held.read_sequence());
    held.begin_read();
    held.apply_read(permissions::inventory(&serde_json::json!({
        "modules": [{"module": "plexus", "status": "unreachable"}],
        "version": "v2",
    })));
    removals.read(held.inventory.as_ref().unwrap(), held.read_sequence());
    let list = list_with(&held, &removals);
    assert_eq!(list.missing.len(), 1);
    assert!(
        list.missing[0]
            .ends_with("couldn\u{2019}t be read, so its permissions aren\u{2019}t shown."),
        "{}",
        list.missing[0]
    );
    assert!(list.given.iter().all(|group| group.rows.is_empty()));
    assert_eq!(list.given[0].notices.len(), 1);
    assert_eq!(list.count, "0");
    assert!(list.empty.is_none());
}

/// The review names the holder as the list's heading names its group.
#[test]
fn the_review_names_the_holder_as_the_list_heads_its_group() {
    let held = shared_list(vec![plain_row("neighbour")]);
    let grant = picked(&held, None, Workers::default(), Some(0)).unwrap();
    let removals = Removals::default();
    let review = review_of(
        &held,
        &removals,
        &Model::sample(0),
        &Default::default(),
        &grant,
        RemovalScope::AllComputers,
        true,
    )
    .unwrap();
    let heading = &list_of(&held, None).given[0].name;
    assert_eq!(review.body[0], format!("For: {heading}"));
    assert_eq!(
        review.operation().map(|operation| operation.kind),
        Some("permissions.revoke")
    );
    // The ordinary row beside it has no shared review.
    let ordinary = picked(&held, None, Workers::default(), Some(1)).unwrap();
    assert_eq!(
        review_of(
            &held,
            &removals,
            &Model::sample(0),
            &Default::default(),
            &ordinary,
            RemovalScope::AllComputers,
            true,
        ),
        None
    );
}

/// An Alfonso's saved key for itself and its workers and the same key for
/// itself alone are two permissions under two headings, the first right
/// before the second, at the place of whichever the list gives first, in
/// either served order, outside any group and in that Alfonso's group. A
/// removal's heading and its review name each the same way. The app has no
/// name for this one, and never shows its id in place of a name.
#[test]
fn a_permission_for_an_alfonso_and_its_workers_has_a_heading_of_its_own() {
    const AGENT: &str = "agent_example_a";
    const WITH_WORKERS: &str = "fleet:agent+workers:agent_example_a|secret:search-key|*";
    const ALONE: &str = "fleet:agent:agent_example_a|secret:search-key|*";
    let model = Model::sample(0);
    let served: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/permissions-secret-fleet-served-v1.1/list-all.json"
    ))
    .unwrap();
    let rows = served["reply"]["modules"][0]["grants"].as_array().unwrap();
    // The recording lists two local rows the Alfonso holds alone, then its
    // key for itself and its workers, its key alone, and a flow's.
    let shared = rows[2..].to_vec();
    let mut alone_first = shared.clone();
    alone_first.swap(0, 1);
    let (both, one) = ("A Fonso and its workers", "A Fonso");
    let flow = "The automation flow_web_index, version 3";
    for (order, rows) in [
        ("as served", rows.clone()),
        ("its key for its workers too first", shared),
        ("its key alone first", alone_first),
    ] {
        let mut reply = served["reply"].clone();
        reply["modules"][0]["grants"] = rows.into();
        let held = recorded::held(&reply);
        let inventory = held.inventory.as_ref().unwrap();
        for alfonso in [None, Some(AGENT)] {
            let names: Vec<String> = ordered(inventory, alfonso)
                .iter()
                .map(|(holder, _)| holder_name(holder, &model))
                .collect();
            let expected: &[&str] = match alfonso {
                None => &[both, one, flow],
                Some(_) => &[both, one],
            };
            assert_eq!(names, expected, "{order}, in {alfonso:?}");
            let headings: Vec<String> = list_of(&held, alfonso)
                .given
                .into_iter()
                .map(|group| group.name)
                .collect();
            assert_eq!(headings, expected, "{order}, in {alfonso:?}");
        }
        let grant = |id: &str| {
            inventory
                .grants
                .iter()
                .find(|grant| grant.id == id)
                .unwrap()
                .clone()
        };
        for (id, heading) in [(WITH_WORKERS, both), (ALONE, one)] {
            let grant = grant(id);
            assert_eq!(group_name(&held, &model, &grant), heading, "{order}");
            let review = review_of(
                &held,
                &Removals::default(),
                &model,
                &Default::default(),
                &grant,
                RemovalScope::ThisComputer,
                false,
            )
            .unwrap();
            assert_eq!(review.body[0], format!("For: {heading}"), "{order}");
        }
    }
}
