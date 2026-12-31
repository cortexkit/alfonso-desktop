use super::{AGENT, Fonso, Place, Reply};

// Move just the answer whose turn it is, not the scene's layout or selections.
macro_rules! reply {
    ($name:literal, $prefetch:literal, $names:literal; * $($field:ident).+) => {
        Reply {
            name: $name,
            prefetch: $prefetch,
            names: $names,
            apply: |s, donor| std::mem::swap(&mut *s.$($field).+, &mut *donor.$($field).+),
        }
    };
    ($name:literal, $prefetch:literal, $names:literal; $($($field:ident).+),+ $(,)?) => {
        Reply {
            name: $name,
            prefetch: $prefetch,
            names: $names,
            apply: |s, donor| {
                $(std::mem::swap(&mut s.$($field).+, &mut donor.$($field).+);)+
            },
        }
    };
}

macro_rules! place {
    ($place:ident, $name:literal, $view:literal, $scene:literal; $($reply:expr),+ $(,)?) => {
        pub const $place: Place = Place {name: $name, view: $view, scene: $scene, replies: &[$($reply),+], analytics: None, settings: None, fonso: None};
    };
}

place!(ROOMS, "Rooms", "Rooms", "rooms-live";
    Reply {
        name: "room.list",
        prefetch: false,
        names: true,
        apply: |s, donor| {
            let id = donor.windows.scene().panes.room_list.held().expect("recorded room");
            s.windows.get_mut(super::FIRST).panes.room_list.pick(id.to_owned());
            std::mem::swap(&mut *s.data.rooms, &mut *donor.data.rooms);
        },
    },
    Reply {
        name: "room history and members",
        prefetch: false,
        names: false,
        apply: |s, donor| {
            let id = donor.windows.scene().panes.room_list.held().expect("recorded room").to_owned();
            let read = std::mem::take(donor.data.sample_room_feed(&id).0);
            *s.data.sample_room_feed(&id).0 = read;
            *s.data.room_rows_version += 1;
        },
    },
);

place!(ARTIFACTS, "Artifacts", "Artifacts", "reader-review";
    reply!("artifact and review lists", true, true; * data.artifacts),
    reply!("review detail and files", false, false; * data.reviews),
);

place!(AUTOMATIONS, "Automations", "Flows", "flows-live";
    reply!("flow overview", true, true; data.flows.lists),
);

place!(CATALOG, "Catalog", "Catalog", "catalog-index-answered";
    reply!("Catalog browse index", true, true; data.cloud_catalog.packages, data.cloud_catalog.list),
    reply!("installed packages", true, false; data.cloud_catalog.installed),
);

place!(COMPUTERS, "Computers", "Computers", "computers-live";
    reply!("account computers", false, true; data.computers.read),
    reply!("device inventory", false, false; data.computers.inventory),
    Reply {
        name: "device approvals",
        prefetch: false,
        names: false,
        apply: |s, _| s.data.device_approvals.landed(Ok((Vec::new().into(), Vec::new()))),
    },
    Reply {
        name: "this app's account",
        prefetch: false,
        names: false,
        apply: |s, _| super::computers_account(s, true),
    },
);

place!(PERMISSIONS, "Permissions", "Permissions", "pane-permissions-live";
    reply!("permission inventory", true, false; * data.permissions),
);

place!(BACKUP, "Backup & Restore", "Backup & Restore", "backup-rest";
    reply!("backup overview", true, false; data.backup.overview),
    reply!("backup usage", true, false; data.backup.usage),
    reply!("backup computers", true, true; data.backup.computers),
    reply!("backup history", true, false; data.backup.history),
    reply!("restore points", true, false; data.backup.points, data.backup.points_whole),
);

place!(SIGN_INS, "Sign-ins & keys", "Sign-ins & keys", "01-rest";
    reply!("vault inventory and providers", true, true; panes.sign_ins.vault),
);

place!(PROJECTS, "Projects & Workspaces", "Projects & Workspaces", "projects-project";
    reply!("project and workspace registry", true, true; data.projects.registry),
);

place!(MEMORIES, "Memories", "Memories", "magic-context-you";
    reply!("global memory stats", true, false; data.magic_context.you),
    reply!("project registry", true, true; data.projects.registry),
    reply!("memory rows", false, false; data.magic_context.pages),
    reply!("observations", false, false; data.magic_context.observations),
);

place!(USAGE, "Usage", "Usage", "usage-live";
    reply!("quota report", false, false; * data.quotas),
);

place!(ANALYTICS, "Analytics", "Analytics", "analytics-live";
    Reply {
        name: "spending reports",
        prefetch: false,
        names: false,
        apply: |s, donor| {
            let now = crate::panes::analytics::at(s);
            let held = &mut *s.data.analytics;
            for key in held.wanted().into_iter().filter(|key| !key.previous) {
                let answer = donor.data.analytics.reports.get(&key).expect("recorded spending report");
                let ask = held.reports.begin(&key, now, "UTC").expect("first spending read");
                held.reports.apply(&ask, Ok(answer.as_ref().expect("successful spending reply").clone()));
            }
        },
    },
    Reply {
        name: "earlier spending reports",
        prefetch: false,
        names: false,
        apply: |s, _| {
            let now = crate::panes::analytics::at(s);
            let held = &mut *s.data.analytics;
            for key in held.wanted().into_iter().filter(|key| key.previous) {
                let ask = held.reports.begin(&key, now, "UTC").expect("first comparison read");
                held.reports.apply(&ask, Err(alfonso_core::wire::analytics::Failure::Transport(
                    "There is no recorded comparison for this span.".into(),
                )));
            }
        },
    },
);

macro_rules! analytics {
    ($place:ident, $tab:ident, $scene:literal; $($reply:expr),+ $(,)?) => {
        pub const $place: Place = Place {
            name: concat!("Analytics / ", stringify!($tab)),
            view: "Analytics",
            scene: $scene,
            replies: &[$($reply),+],
            analytics: Some(alfonso_core::analytics::Tab::$tab),
            settings: None,
            fonso: None,
        };
    };
}

analytics!(EXPLORE, Explore, "analytics-live";
    reply!("spending reports", false, false; data.analytics.reports),
);
analytics!(RUNS, Runs, "pane-analytics-runs";
    reply!("run history", false, false; *data.runs_tab),
);
analytics!(PLANS, Plans, "analytics-live";
    reply!("quota history", false, false; data.analytics.quota),
    reply!("plan multiples", false, false; data.analytics.plans),
);
analytics!(SCORES, Scores, "analytics-scores-together";
    reply!("work score report", false, false; data.analytics.scores),
);
analytics!(BUDGETS, Budgets, "analytics-budgets";
    reply!("spending limits", false, false; *data.spending),
);

place!(SETTINGS, "Settings", "Settings", "settings-fields";
    reply!("settings modules", false, true; data.settings.modules),
    reply!("settings schemas", false, false; data.settings.schemas),
);

macro_rules! settings {
    ($place:ident, $name:literal, $entry:literal, $scene:literal; $($reply:expr),+ $(,)?) => {
        pub const $place: Place = Place {
            name: concat!("Settings / ", $name),
            view: "Settings",
            scene: $scene,
            replies: &[$($reply),+],
            analytics: None,
            settings: Some($entry),
            fonso: None,
        };
    };
}

settings!(APPEARANCE, "Appearance & input", "appearance", "settings-appearance";
    reply!("settings modules", false, true; data.settings.modules),
);
settings!(SETUP, "Setup", "setup", "settings-setup-unfinished";
    Reply {
        name: "unfinished setup",
        prefetch: false,
        names: false,
        apply: |s, donor| {
            s.unfinished.replay_answered = Some(true);
            std::mem::swap(&mut *s.data.unfinished, &mut *donor.data.unfinished);
        },
    },
);
settings!(SAFETY, "Safety level", "safety", "settings-safety-custom";
    reply!("safety level", false, false; *data.settings_safety),
);
settings!(LICENSES, "Licenses", "licenses", "settings-licenses";
    Reply {
        name: "open-source licenses",
        prefetch: false,
        names: false,
        apply: |s, donor| crate::panes::settings::replay_licenses(s, Some(donor)),
    },
);
settings!(AFT, "AI File Tools", "module-aft", "settings-fields";
    reply!("settings modules", false, true; data.settings.modules),
    reply!("file tools schema", false, false; data.settings.schemas),
    reply!("file tools values", false, false; data.settings.show_pairs),
);
settings!(MAGIC, "Magic Context", "module-magic-context", "settings-ungated";
    reply!("settings modules", true, true; data.settings.modules),
);

place!(FLEET, "Fleet", "Fleet", "pane-fleet-live";
    reply!("fleet identities", false, true; * data.fleet),
    reply!("fleet residences", false, false; * data.residences),
    reply!("pending asks", false, false; * data.asks),
    reply!("fleet usage", false, false; * data.steps),
);

place!(CHATS, "Chats", "Transcripts", "pane-fleet-live";
    reply!("fleet identities", false, true; * data.fleet),
    reply!("fleet residences", false, false; * data.residences),
);

const fn fonso(name: &'static str, part: Fonso, replies: &'static [Reply]) -> Place {
    Place {
        name,
        view: "Focus",
        scene: "pane-fleet-live",
        replies,
        analytics: None,
        settings: None,
        fonso: Some(part),
    }
}

pub const BOARD: Place = fonso(
    "Boards",
    Fonso::Board,
    &[Reply {
        name: "board.state",
        prefetch: false,
        names: false,
        apply: |s, _| {
            use alfonso_core::wire::board;
            let body: serde_json::Value = serde_json::from_slice(include_bytes!(
                "../../../fixtures/board-versions-v2/state-rotten-wait.json"
            ))
            .unwrap();
            let reply = serde_json::json!({"result": body});
            s.data.apply_board(
                AGENT.into(),
                Ok(board::board(reply.to_string().as_bytes()).unwrap()),
            );
        },
    }],
);

pub const CHAT: Place = fonso(
    "Chat pane",
    Fonso::Chat,
    &[Reply {
        name: "Chat Views newest page",
        prefetch: false,
        names: false,
        apply: |s, _| {
            let page = crate::chat::scenes::reply(include_bytes!(
                "../../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
            ));
            let key = alfonso_core::live_context::home_session(AGENT, &s.data.residences)
                .expect("the recorded fleet names this Fonso's chat");
            crate::chat::scenes::hold_page(s, &key, &page);
            s.data.tell_chat(&key, &None);
        },
    }],
);

pub const DETAILS: Place = fonso(
    "Details / About",
    Fonso::Details,
    &[Reply {
        name: "Fonso details",
        prefetch: false,
        names: false,
        apply: |s, _| {
            use alfonso_core::wire::details;
            let body: serde_json::Value = serde_json::from_slice(include_bytes!(
                "../../../fixtures/agent-details-v1/closed-asks-first.json"
            ))
            .unwrap();
            let reply = details::details(body["reply"].to_string().as_bytes()).unwrap();
            s.data.apply_agent_details(AGENT.into(), Ok(reply));
        },
    }],
);
