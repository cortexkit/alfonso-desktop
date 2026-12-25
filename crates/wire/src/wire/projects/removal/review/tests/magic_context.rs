use super::*;

fn ids(review: &Review) -> Vec<GroupId> {
    review.groups().iter().map(|g| g.id).collect()
}

fn records() -> Group {
    Group {
        id: GroupId::Records,
        label: "Nightly-task records and code index".into(),
        scope: Scope::Local,
        counts: Counts::Records {
            answer_candidates: 0,
            docs_proposals: 0,
            indexed_commits: 0,
            keeper_rows: 0,
            task_runs: 3,
        },
        shared_view: None,
        chats: Vec::new(),
    }
}

fn notes() -> Group {
    Group {
        id: GroupId::Notes,
        label: "2 project notes".into(),
        scope: Scope::Local,
        counts: Counts::Notes { notes: 2 },
        shared_view: None,
        chats: Vec::new(),
    }
}

fn chats() -> Group {
    Group {
        id: GroupId::Chats,
        label: "Summaries and search index of 2 chats".into(),
        scope: Scope::Local,
        counts: Counts::ChatSummaries {
            chats: 2,
            notes_in_chats: 3,
            summaries: 2,
        },
        shared_view: None,
        chats: vec![
            chat(None, "opencode", "legacy"),
            chat(Some("thalamus-harness"), "opencode2", "s"),
        ],
    }
}

fn local(id: GroupId, label: &str, counts: Counts) -> Group {
    Group {
        id,
        label: label.into(),
        scope: Scope::Local,
        counts,
        shared_view: None,
        chats: Vec::new(),
    }
}

#[test]
fn sharing_on_review_keeps_every_recorded_value() {
    let review = mc(&mc_reply("sharing-on")).unwrap();
    assert_eq!(review.owner(), Owner::MagicContext);
    assert_eq!(review.computer(), MC_COMPUTER);
    assert_eq!(review.review_id(), "3d4842e5b0c667c461eef0685bd4f839");
    assert_eq!(
        review.review_digest(),
        "ffb22b32f3953988bed4f31a368c8f4a09741f25c63ac2f8100e43a0932a8bd8"
    );
    assert_eq!(review.created_at_ms(), 1_800_000_000_000);
    assert_eq!(review.expires_at_ms(), 1_802_592_000_000);
    assert_eq!(
        review.facts(),
        &Facts::MagicContext {
            sharing: Sharing::On
        }
    );
    assert_eq!(
        review.groups(),
        [
            Group {
                id: GroupId::MemoriesShared,
                label: "1 shared project memory on this computer".into(),
                scope: Scope::Shared,
                counts: Counts::Memories {
                    memories: 1,
                    observations: 0,
                    not_synced: Some(0),
                },
                shared_view: Some(SharedView {
                    count: 1,
                    ids_digest: "73c888ba15d393fd8439e78336fbf00af5c7baf565d1a5f85d967bf3b3213139"
                        .into(),
                    synced_through: 42,
                }),
                chats: Vec::new(),
            },
            local(
                GroupId::MemoriesLocal,
                "7 project memories only on this computer",
                Counts::Memories {
                    memories: 7,
                    observations: 2,
                    not_synced: None,
                },
            ),
            Group {
                id: GroupId::AnswersShared,
                label: "0 shared stored answers on this computer".into(),
                scope: Scope::Shared,
                counts: Counts::Answers {
                    answers: 0,
                    not_synced: Some(0),
                },
                shared_view: Some(SharedView {
                    count: 0,
                    ids_digest: "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945"
                        .into(),
                    synced_through: 42,
                }),
                chats: Vec::new(),
            },
            local(
                GroupId::AnswersLocal,
                "1 stored answer only on this computer",
                Counts::Answers {
                    answers: 1,
                    not_synced: None,
                },
            ),
            chats(),
            notes(),
            records(),
        ]
    );
}

#[test]
fn sharing_off_review_keeps_unsynced_memories_apart_from_the_count() {
    let review = mc(&mc_reply("sharing-off")).unwrap();
    assert_eq!(review.review_id(), "61ada125c6ebbcd8921c46289b70ed55");
    assert_eq!(
        review.review_digest(),
        "d2942d512f62ae9f92f339f14707e28114e57c66d35880a4b5648ee78be1b8b9"
    );
    assert_eq!(
        review.facts(),
        &Facts::MagicContext {
            sharing: Sharing::Off
        }
    );
    assert_eq!(
        review.groups(),
        [
            local(
                GroupId::MemoriesLocal,
                "7 project memories only on this computer",
                Counts::Memories {
                    memories: 7,
                    observations: 2,
                    not_synced: Some(1),
                },
            ),
            local(
                GroupId::AnswersLocal,
                "1 stored answer only on this computer",
                Counts::Answers {
                    answers: 1,
                    not_synced: None,
                },
            ),
            chats(),
            notes(),
            records(),
        ]
    );
}

#[test]
fn empty_review_is_an_answered_empty_list() {
    let review = mc(&mc_reply("empty")).unwrap();
    assert_eq!(review.review_id(), "a15e5692930f4cb8976313d5bcbf7379");
    assert_eq!(
        review.facts(),
        &Facts::MagicContext {
            sharing: Sharing::Off
        }
    );
    assert!(review.groups().is_empty());
}

#[test]
fn refusals_are_not_reviews() {
    for name in ["malformed-project-id", "wrong-caller"] {
        let body = mc_text(name);
        assert_eq!(
            decode(Owner::MagicContext, body.as_bytes(), MC_COMPUTER),
            Err(Error::Unreadable),
            "{name}"
        );
    }
}

#[test]
fn sharing_is_on_or_off() {
    for sharing in ["", "On", "maybe"] {
        assert_eq!(
            mc_with("empty", |r| r["sharing"] = json!(sharing)),
            Err(Error::Invalid),
            "{sharing:?}"
        );
    }
    assert_eq!(
        mc_with("empty", |r| r["sharing"] = json!(true)),
        Err(Error::Unreadable)
    );
}

#[test]
fn sharing_on_always_lists_both_shared_groups() {
    for shared in ["memories_shared", "answers_shared"] {
        assert_eq!(
            mc_with("sharing-on", |r| groups(r).retain(|g| g["group"] != shared)),
            Err(Error::Invalid),
            "{shared}"
        );
    }
    let review = mc_with("sharing-on", |r| {
        groups(r).retain(|g| g["scope"] == "all_computers");
    })
    .unwrap();
    assert_eq!(
        ids(&review),
        [GroupId::MemoriesShared, GroupId::AnswersShared]
    );
}

#[test]
fn sharing_off_lists_no_shared_group() {
    let on = mc_reply("sharing-on");
    for shared in ["memories_shared", "answers_shared"] {
        let g = on["result"]["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["group"] == shared)
            .unwrap()
            .clone();
        assert_eq!(
            mc_with("sharing-off", |r| groups(r).insert(0, g)),
            Err(Error::Invalid),
            "{shared}"
        );
    }
}

#[test]
fn local_groups_may_be_absent_or_reordered() {
    let review = mc_with("sharing-off", |r| {
        groups(r).retain(|g| g["group"] == "notes")
    })
    .unwrap();
    assert_eq!(review.groups(), [notes()]);

    let review = mc_with("sharing-on", |r| groups(r).reverse()).unwrap();
    assert_eq!(
        ids(&review),
        [
            GroupId::Records,
            GroupId::Notes,
            GroupId::Chats,
            GroupId::AnswersLocal,
            GroupId::AnswersShared,
            GroupId::MemoriesLocal,
            GroupId::MemoriesShared,
        ]
    );
}

#[test]
fn a_group_is_listed_once_and_only_if_known() {
    assert_eq!(
        mc_with("sharing-off", |r| {
            let notes = group(r, "notes").clone();
            groups(r).push(notes);
        }),
        Err(Error::Invalid)
    );
    for id in ["photos", "", "Notes"] {
        assert_eq!(
            mc_with("sharing-off", |r| group(r, "notes")["group"] = json!(id)),
            Err(Error::Invalid),
            "{id:?}"
        );
    }
}

#[test]
fn a_group_keeps_its_own_scope() {
    for (id, scope) in [
        ("memories_shared", "this_computer"),
        ("answers_local", "all_computers"),
        ("notes", "all_computers"),
        ("notes", "everywhere"),
    ] {
        assert_eq!(
            mc_with("sharing-on", |r| group(r, id)["scope"] = json!(scope)),
            Err(Error::Invalid),
            "{id} {scope}"
        );
    }
}

#[test]
fn a_group_label_is_never_blank() {
    for label in ["", "   "] {
        assert_eq!(
            mc_with("sharing-on", |r| group(r, "records")["label"] =
                json!(label)),
            Err(Error::Invalid),
            "{label:?}"
        );
    }
}

#[test]
fn each_group_reports_exactly_its_own_counts() {
    let missing = [
        ("memories_shared", "memories"),
        ("memories_shared", "observations"),
        ("memories_local", "observations"),
        ("answers_shared", "answers"),
        ("chats", "notes_in_chats"),
        ("chats", "summaries"),
        ("notes", "notes"),
        ("records", "keeper_rows"),
    ];
    for (id, count) in missing {
        assert_eq!(
            mc_with("sharing-on", |r| {
                group(r, id)["counts"]
                    .as_object_mut()
                    .unwrap()
                    .remove(count);
            }),
            Err(Error::Invalid),
            "{id} without {count}"
        );
    }
    let foreign = [
        ("records", "notes"),
        ("notes", "chats"),
        ("memories_local", "answers"),
        ("answers_local", "observations"),
        ("chats", "memories"),
    ];
    for (id, count) in foreign {
        assert_eq!(
            mc_with("sharing-on", |r| group(r, id)["counts"][count] = json!(1)),
            Err(Error::Invalid),
            "{id} with {count}"
        );
    }
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "notes")["counts"]["photos"] =
            json!(1)),
        Err(Error::Unreadable)
    );
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "notes")["counts"]["notes"] =
            json!(-1)),
        Err(Error::Unreadable)
    );
}

#[test]
fn shared_groups_always_count_what_is_not_synced() {
    for shared in ["memories_shared", "answers_shared"] {
        assert_eq!(
            mc_with("sharing-on", |r| {
                group(r, shared)["counts"]
                    .as_object_mut()
                    .unwrap()
                    .remove("not_synced");
            }),
            Err(Error::Invalid),
            "{shared}"
        );
    }
    let review = mc_with("sharing-on", |r| {
        group(r, "answers_shared")["counts"]["not_synced"] = json!(4)
    })
    .unwrap();
    assert_eq!(
        review.groups()[2].counts,
        Counts::Answers {
            answers: 0,
            not_synced: Some(4),
        }
    );
}

#[test]
fn local_groups_count_unsynced_items_only_while_sharing_is_off() {
    for local in ["memories_local", "answers_local"] {
        assert_eq!(
            mc_with("sharing-on", |r| group(r, local)["counts"]["not_synced"] =
                json!(1)),
            Err(Error::Invalid),
            "{local} with sharing on"
        );
        assert_eq!(
            mc_with("sharing-off", |r| group(r, local)["counts"]["not_synced"] =
                json!(0)),
            Err(Error::Invalid),
            "{local} with zero"
        );
    }
    let review = mc_with("sharing-off", |r| {
        group(r, "answers_local")["counts"]["not_synced"] = json!(2)
    })
    .unwrap();
    assert_eq!(
        review.groups()[1].counts,
        Counts::Answers {
            answers: 1,
            not_synced: Some(2),
        }
    );
}

#[test]
fn only_shared_groups_carry_a_matching_shared_view() {
    for shared in ["memories_shared", "answers_shared"] {
        assert_eq!(
            mc_with("sharing-on", |r| {
                group(r, shared)
                    .as_object_mut()
                    .unwrap()
                    .remove("shared_view");
            }),
            Err(Error::Invalid),
            "{shared} without a view"
        );
    }
    let view = mc_reply("sharing-on")["result"]["groups"][0]["shared_view"].clone();
    for local in [
        "memories_local",
        "answers_local",
        "chats",
        "notes",
        "records",
    ] {
        assert_eq!(
            mc_with("sharing-on", |r| group(r, local)["shared_view"] =
                view.clone()),
            Err(Error::Invalid),
            "{local} with a view"
        );
    }
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "memories_shared")["shared_view"]
            ["count"] = json!(2)),
        Err(Error::Invalid)
    );
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "answers_shared")["shared_view"]
            ["count"] = json!(1)),
        Err(Error::Invalid)
    );
    let digest = "73c888ba15d393fd8439e78336fbf00af5c7baf565d1a5f85d967bf3b3213139";
    for bad in [digest.to_uppercase(), digest[2..].to_owned(), String::new()] {
        assert_eq!(
            mc_with("sharing-on", |r| group(r, "memories_shared")["shared_view"]
                ["ids_digest"] = json!(bad)),
            Err(Error::Invalid),
            "{bad}"
        );
    }
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "memories_shared")["shared_view"]
            ["synced_through"] = json!(-1)),
        Err(Error::Unreadable)
    );
    let review = mc_with("sharing-on", |r| {
        group(r, "memories_shared")["shared_view"]["synced_through"] = json!(0)
    })
    .unwrap();
    assert_eq!(
        review.groups()[0]
            .shared_view
            .as_ref()
            .unwrap()
            .synced_through,
        0
    );
}

#[test]
fn only_the_chats_group_lists_its_counted_chats() {
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "chats")["counts"]["chats"] =
            json!(3)),
        Err(Error::Invalid)
    );
    assert_eq!(
        mc_with("sharing-on", |r| {
            group(r, "chats").as_object_mut().unwrap().remove("chats");
        }),
        Err(Error::Invalid)
    );
    assert_eq!(
        mc_with("sharing-on", |r| group(r, "notes")["chats"] = json!([])),
        Err(Error::Invalid)
    );
    // A chats group with no chats has nothing to delete, so the service
    // leaves it out; one sent anyway is not a review to trust.
    assert_eq!(
        mc_with("sharing-on", |r| {
            let g = group(r, "chats");
            g["chats"] = json!([]);
            g["counts"]["chats"] = json!(0);
        }),
        Err(Error::Invalid)
    );
    // Summaries and notes may be zero while chats are listed.
    let review = mc_with("sharing-on", |r| {
        let g = group(r, "chats");
        g["counts"]["summaries"] = json!(0);
        g["counts"]["notes_in_chats"] = json!(0);
    })
    .unwrap();
    assert_eq!(
        review.groups()[4].counts,
        Counts::ChatSummaries {
            chats: 2,
            notes_in_chats: 0,
            summaries: 0,
        }
    );
}

/// A recorded reply, one of its groups, and a change made to that group.
type GroupChange = (&'static str, &'static str, fn(&mut Value));

#[test]
fn a_local_group_with_nothing_to_delete_is_left_out() {
    let empty: [GroupChange; 5] = [
        ("sharing-on", "notes", |g| g["counts"]["notes"] = json!(0)),
        ("sharing-on", "records", |g| {
            g["counts"]["task_runs"] = json!(0)
        }),
        ("sharing-on", "answers_local", |g| {
            g["counts"]["answers"] = json!(0)
        }),
        ("sharing-on", "memories_local", |g| {
            g["counts"]["memories"] = json!(0);
            g["counts"]["observations"] = json!(0);
        }),
        ("sharing-off", "memories_local", |g| {
            g["counts"]["memories"] = json!(0);
            g["counts"]["observations"] = json!(0);
            g["counts"].as_object_mut().unwrap().remove("not_synced");
        }),
    ];
    for (name, id, change) in empty {
        assert_eq!(
            mc_with(name, |r| change(group(r, id))),
            Err(Error::Invalid),
            "{name} {id}"
        );
    }

    // Any one item, or items still waiting to be sent, keeps a local group.
    let kept: [GroupChange; 5] = [
        ("sharing-on", "records", |g| {
            g["counts"]["task_runs"] = json!(0);
            g["counts"]["keeper_rows"] = json!(1);
        }),
        ("sharing-on", "memories_local", |g| {
            g["counts"]["memories"] = json!(0)
        }),
        ("sharing-on", "memories_local", |g| {
            g["counts"]["observations"] = json!(0)
        }),
        ("sharing-off", "memories_local", |g| {
            g["counts"]["memories"] = json!(0);
            g["counts"]["observations"] = json!(0);
        }),
        ("sharing-off", "answers_local", |g| {
            g["counts"]["answers"] = json!(0);
            g["counts"]["not_synced"] = json!(2);
        }),
    ];
    for (name, id, change) in kept {
        assert!(
            mc_with(name, |r| change(group(r, id))).is_ok(),
            "{name} {id}"
        );
    }
}

#[test]
fn shared_groups_with_nothing_to_delete_are_still_listed() {
    let review = mc_with("sharing-on", |r| {
        let g = group(r, "memories_shared");
        g["counts"]["memories"] = json!(0);
        g["shared_view"]["count"] = json!(0);
    })
    .unwrap();
    assert_eq!(
        review.groups()[0].counts,
        Counts::Memories {
            memories: 0,
            observations: 0,
            not_synced: Some(0),
        }
    );
    assert_eq!(
        review.groups()[2].counts,
        Counts::Answers {
            answers: 0,
            not_synced: Some(0),
        }
    );
}

#[test]
fn the_largest_counts_are_kept_without_adding_them_up() {
    let review = mc_with("sharing-on", |r| {
        for count in [
            "answer_candidates",
            "docs_proposals",
            "indexed_commits",
            "keeper_rows",
            "task_runs",
        ] {
            group(r, "records")["counts"][count] = json!(u64::MAX);
        }
        let memories = &mut group(r, "memories_local")["counts"];
        memories["memories"] = json!(u64::MAX);
        memories["observations"] = json!(u64::MAX);
    })
    .unwrap();
    assert_eq!(
        review.groups()[6].counts,
        Counts::Records {
            answer_candidates: u64::MAX,
            docs_proposals: u64::MAX,
            indexed_commits: u64::MAX,
            keeper_rows: u64::MAX,
            task_runs: u64::MAX,
        }
    );
}

#[test]
fn magic_context_chats_name_harness_and_session_and_maybe_runner() {
    for member in ["harness", "session_id"] {
        assert_eq!(
            mc_with("sharing-on", |r| {
                group(r, "chats")["chats"][1]
                    .as_object_mut()
                    .unwrap()
                    .remove(member);
            }),
            Err(Error::Unreadable),
            "{member} missing"
        );
    }
    for member in ["harness", "session_id", "runner"] {
        assert_eq!(
            mc_with("sharing-on", |r| group(r, "chats")["chats"][1][member] =
                json!(" ")),
            Err(Error::Invalid),
            "{member} blank"
        );
    }
}

#[test]
fn magic_context_refuses_a_chat_listed_twice_whatever_its_runner() {
    assert_eq!(
        mc_with("sharing-on", |r| {
            let g = group(r, "chats");
            g["chats"].as_array_mut().unwrap().push(json!({
                "harness": "opencode", "runner": "thalamus-harness", "session_id": "legacy"
            }));
            g["counts"]["chats"] = json!(3);
        }),
        Err(Error::Invalid)
    );
    let review = mc_with("sharing-on", |r| {
        let g = group(r, "chats");
        g["chats"].as_array_mut().unwrap().push(json!({
            "harness": "opencode2", "session_id": "legacy"
        }));
        g["counts"]["chats"] = json!(3);
    })
    .unwrap();
    assert_eq!(review.groups()[4].chats.len(), 3);
}
