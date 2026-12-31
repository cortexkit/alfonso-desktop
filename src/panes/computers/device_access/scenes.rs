//! Disconnected example states, using the same access editor as the live
//! pane.

use alfonso_core::{
    panes::computers::device_access::{Control, Editor, Press, Row, Tree},
    wire::{
        computers::{AppVersion, Device},
        device_access::{
            Access, Aggregate, Class, Failure, Group, Kind, Module, Preview, Reason, Saved, Source,
            Target, Use, UseRef, UseState,
        },
    },
};

use crate::{
    panes::computers::{Storyboard, storyboard},
    source::device_access,
    state::App,
};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-devices-rest", |s| {
        stage(s, Story::Rest);
    }),
    ("computers-devices-opened", |s| {
        stage(s, Story::Opened);
    }),
    ("computers-devices-module", |s| {
        stage(s, Story::Module);
    }),
    ("computers-devices-off", |s| {
        stage(s, Story::Off);
    }),
    ("computers-devices-armed", |s| {
        stage(s, Story::Armed);
    }),
    ("computers-devices-viewonly", |s| {
        stage(s, Story::ViewOnly);
    }),
    ("computers-devices-custom", |s| {
        stage(s, Story::Custom);
    }),
    ("computers-devices-refused", |s| {
        stage(s, Story::Refused);
    }),
    ("computers-devices-asks", |s| {
        asked_stage(s, false);
    }),
    ("computers-devices-cannot-ask", |s| {
        asked_stage(s, true);
    }),
    ("computers-devices-nothing", |s| {
        stage(s, Story::Nothing);
    }),
    ("computers-devices-long", |s| {
        stage(s, Story::Long);
    }),
    ("computers-device-versions", |s| {
        versions_stage(s, false);
    }),
    ("computers-device-versions-opened", |s| {
        versions_stage(s, true);
    }),
];

pub(in crate::panes::computers) const PHONE: &str = "11111111111111111111111111111111";
pub(super) const APP: &str = "22222222222222222222222222222222";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Story {
    Rest,
    Opened,
    /// The vault reason is illustrative; Callosum doesn't send that reason.
    Module,
    /// The vault reason is illustrative; Callosum doesn't send that reason.
    Off,
    /// The vault reason is illustrative; Callosum doesn't send that reason.
    Armed,
    ViewOnly,
    Custom,
    /// The vault reason and the unpair failure are illustrations, not Callosum replies.
    Refused,
    Nothing,
    Long,
}

impl Story {
    pub(super) fn example_reasons(self, rows: &mut [Row]) {
        if matches!(self, Self::Module | Self::Off | Self::Armed | Self::Refused) {
            for row in rows
                .iter_mut()
                .filter(|row| row.target == command("run_command"))
            {
                row.description =
                    Some("Not available to a phone without the vault’s approval key.".into());
            }
        }
    }

    pub(super) fn example_failure(self) -> Option<&'static str> {
        (self == Self::Refused)
            .then_some("Couldn’t save: Ada’s iPhone is no longer paired with mac-garden.")
    }
}

fn device(id: &str, name: &str, platform: &str, class: &str) -> Device {
    Device {
        fingerprint: id.into(),
        name: Some(name.into()),
        platform: Some(platform.into()),
        class: class.into(),
        trust: None,
        tunnel: "established".into(),
        carrier: Some("direct".into()),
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

pub(in crate::panes::computers) fn stage(s: &mut App, story: Story) -> u64 {
    storyboard(s, Storyboard::Rest);
    let long = story == Story::Long;
    let name = if long {
        "Ada’s extraordinarily long iPhone name from the northern communications headquarters"
    } else {
        "Ada’s iPhone"
    };
    let inventory = s
        .data
        .computers
        .inventory
        .as_mut()
        .expect("an example inventory");
    if long {
        inventory.name = Some(
            "mac-garden with a very long inventory name and another equally long qualifier".into(),
        );
        inventory.devices[0].name =
            Some("Test VM with an extraordinarily long name from the automation lab".into());
        if let Some(Ok(list)) = &mut s.data.computers.read {
            list.devices[0].name =
                "Test VM with an extraordinarily long name from the automation lab".into();
        }
    }
    let inventory = s
        .data
        .computers
        .inventory
        .as_mut()
        .expect("an example inventory");
    inventory.devices.extend([
        device(PHONE, name, "ios", "phone"),
        device(APP, "Alfonso on ada-mbp", "macos", "app"),
    ]);
    let pane = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Computers)
        .unwrap()
        .0;
    if story != Story::Rest {
        let id = if story == Story::Nothing { APP } else { PHONE };
        crate::panes::computers::put_away(s, crate::state::SCENE, pane, Some(id.into()));
        s.windows.scene_mut().panes.computers.pick(pane, id.into());
    }
    s.panes.computers.access_story = Some(story);
    device_access::edit(&mut s.data, APP, |editor| {
        editor.report(Access {
            fingerprint: APP.into(),
            name: "Alfonso on ada-mbp".into(),
            class: Class::App,
            profile: "app".into(),
            customized: false,
            revision: 1,
            modules: vec![],
        })
    });
    let body = Access {
        fingerprint: PHONE.into(),
        name: name.into(),
        class: Class::Phone,
        profile: "mobile".into(),
        customized: false,
        revision: 1,
        modules: modules(story),
    };
    device_access::edit(&mut s.data, PHONE, |editor| {
        editor.report(body);
        match story {
            Story::Off | Story::Armed | Story::Custom | Story::Refused => {
                editor.toggle(command("send"));
                finish_preview(editor, vec![link("send_now")]);
            }
            Story::ViewOnly => {
                editor.toggle(Target::ViewOnly("agents".into()));
                finish_preview(editor, vec![]);
            }
            _ => {}
        }
        if matches!(story, Story::Armed | Story::Custom | Story::Refused) {
            editor.arm(pane, Control::Save, || "scene-only".into());
        }
        if matches!(story, Story::Custom | Story::Refused) {
            let Press::Send(write, _) = editor.press(pane, Control::Save) else {
                panic!("a picture of a completed save needs a staged request")
            };
            let mut shown = editor.shown().expect("the staged switches");
            shown.revision += 1;
            shown.customized = true;
            editor.began(write.clone());
            editor.finished(
                &write,
                if story == Story::Refused {
                    Err(Failure::Rejected)
                } else {
                    Ok(Saved {
                        access: shown,
                        refused: vec![],
                    })
                },
            );
        }
    });
    let mut tree = Tree::default();
    let body = s
        .data
        .device_access
        .get(PHONE)
        .and_then(Editor::shown)
        .unwrap();
    let rows = tree.rows(&body, "mac-garden");
    match story {
        Story::Module | Story::Off | Story::Armed | Story::Refused | Story::Long => {
            tree.disclose(&rows[1], true);
            let rows = tree.rows(&body, "mac-garden");
            let group = rows
                .iter()
                .find(|row| row.title == "Send and stop")
                .unwrap();
            if matches!(story, Story::Off | Story::Armed | Story::Refused) {
                tree.disclose(group, true);
                tree.pick(command("send"));
            } else {
                tree.pick(group.target.clone());
            }
        }
        Story::ViewOnly => {
            tree.disclose(&rows[0], true);
            tree.pick(Target::ViewOnly("agents".into()));
        }
        _ => {}
    }
    let own = &mut s.windows.scene_mut().panes.computers;
    own.panes.entry(pane).or_default().access = tree;
    *s.windows.scene_mut().focused_pane = matches!(
        story,
        Story::Opened | Story::Module | Story::Off | Story::Armed | Story::ViewOnly | Story::Long
    )
    .then_some(pane);
    pane
}

/// Phones, an app and a computer on the Computers page for reviewing device
/// versions: a phone and a computer naming version and build, an app whose
/// build equals its version, and one phone that named none. `opened` opens
/// the first phone's row to show the Version line in its details.
fn versions_stage(s: &mut App, opened: bool) {
    storyboard(s, Storyboard::Rest);
    const VERSIONED_PHONE: &str = "aa11aa11aa11aa11aa11aa11aa11aa11";
    const VERSIONED_APP: &str = "bb22bb22bb22bb22bb22bb22bb22bb22";
    const PLAIN_PHONE: &str = "cc33cc33cc33cc33cc33cc33cc33cc33";
    let seen_ms = 1_795_876_800_000;
    let listed = |fingerprint: &str, name: &str, platform: &str, class: &str, app_version| Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: Some(platform.into()),
        class: class.into(),
        tunnel: "established".into(),
        carrier: Some("direct".into()),
        app_version,
        ..Device::default()
    };
    let phone_version = AppVersion {
        version: "1.1".into(),
        build: "553".into(),
        seen_ms,
    };
    {
        let inventory = s
            .data
            .computers
            .inventory
            .as_mut()
            .expect("an example inventory");
        inventory.devices[0].app_version = Some(AppVersion {
            version: "0.2.0".into(),
            build: "214".into(),
            seen_ms,
        });
        inventory.devices.extend([
            listed(
                VERSIONED_PHONE,
                "Ada’s iPhone",
                "ios",
                "phone",
                Some(phone_version.clone()),
            ),
            listed(
                VERSIONED_APP,
                "Alfonso on ada-mbp",
                "macos",
                "app",
                Some(AppVersion {
                    version: "0.2.0".into(),
                    build: "0.2.0".into(),
                    seen_ms,
                }),
            ),
            listed(PLAIN_PHONE, "Ada’s Pixel", "android", "phone", None),
        ]);
    }
    if opened {
        let pane = s
            .shown_panes(s.windows.first_id())
            .into_iter()
            .find(|(_, component)| *component == crate::views::Component::Computers)
            .expect("a Computers pane")
            .0;
        device_access::edit(&mut s.data, VERSIONED_PHONE, |editor| {
            editor.report(Access {
                fingerprint: VERSIONED_PHONE.into(),
                name: "Ada’s iPhone".into(),
                class: Class::Phone,
                profile: "mobile".into(),
                customized: false,
                revision: 1,
                modules: modules(Story::Rest),
            })
        });
        crate::panes::computers::put_away(
            s,
            crate::state::SCENE,
            pane,
            Some(VERSIONED_PHONE.into()),
        );
        s.windows
            .scene_mut()
            .panes
            .computers
            .pick(pane, VERSIONED_PHONE.into());
    }
}

fn finish_preview(editor: &mut Editor, also_off: Vec<UseRef>) {
    let ticket = editor
        .preview_request()
        .expect("an example change to preview");
    editor.previewed(
        &ticket,
        Ok(Preview {
            also_on: vec![],
            also_off,
            refused: vec![],
            asks: false,
        }),
    );
}

/// The computer asks before it saves what [`Story::Off`] holds. With
/// `cannot`, the save went out and this computer couldn't ask, because that
/// isn't set up here.
pub(super) fn asked_stage(s: &mut App, cannot: bool) -> u64 {
    let pane = stage(s, Story::Off);
    device_access::edit(&mut s.data, PHONE, |editor| {
        let ticket = editor.preview_request().expect("the held change");
        editor.previewed(
            &ticket,
            Ok(Preview {
                also_on: vec![],
                also_off: vec![link("send_now")],
                refused: vec![],
                asks: true,
            }),
        );
        if cannot {
            editor.arm(pane, Control::Save, || "scene-only".into());
            let Press::Send(write, _) = editor.press(pane, Control::Save) else {
                panic!("a picture of a refused save needs a staged request")
            };
            editor.began(write.clone());
            editor.finished(
                &write,
                Err(Failure::NotConfirmed {
                    words: CANNOT_ASK.into(),
                    setup_required: true,
                }),
            );
        }
    });
    if cannot {
        crate::dialog::setup::scenes::service_setup_required(s);
    }
    pane
}

const CANNOT_ASK: &str =
    "This computer can’t ask whether it’s you. Run ck setup operator-prompt. No change was made.";

fn link(name: &str) -> UseRef {
    UseRef {
        module: "chat".into(),
        surface: Some("tool".into()),
        name: name.into(),
    }
}

fn command(name: &str) -> Target {
    Target::Use {
        module: "chat".into(),
        surface: "tool".into(),
        name: name.into(),
    }
}

fn operation(name: &str, title: &str, description: Option<&str>, kind: Kind) -> Use {
    Use {
        name: name.into(),
        surface: "tool".into(),
        title: Some(title.into()),
        description: description.map(str::to_owned),
        kind: Some(kind),
        source: Source::Profile,
        state: UseState::On,
        reason: None,
        requires: vec![],
    }
}

fn example_count(on_read: usize, total: usize) -> Vec<Use> {
    (0..total)
        .map(|i| {
            operation(
                &format!("example_{i}"),
                &format!("Example use {}", i + 1),
                None,
                if i < on_read {
                    Kind::Read
                } else {
                    Kind::Change
                },
            )
        })
        .collect()
}

fn group(id: &str, title: &str, mut operations: Vec<Use>) -> Group {
    // Sample placeholders are distinct targets even when their groups are closed.
    for item in &mut operations {
        if item.name.starts_with("example_") {
            item.name = format!("{id}_{}", item.name);
        }
    }
    Group {
        id: id.into(),
        title: title.into(),
        description: None,
        state: Aggregate::On,
        operations,
    }
}

fn module(id: &str, title: &str, groups: Vec<Group>, operations: Vec<Use>) -> Module {
    Module {
        module: id.into(),
        display_name: title.into(),
        state: Aggregate::On,
        view_only: false,
        groups,
        operations,
    }
}

fn modules(story: Story) -> Vec<Module> {
    let read = Kind::Read;
    let change = Kind::Change;
    let viewonly = story == Story::ViewOnly;
    let agent_groups = [
        ("asks", "Asks", 3, 6),
        ("rooms", "Rooms", 6, 17),
        ("reviews", "Reviews", 4, 8),
        ("notices", "Notices", 3, 7),
        ("boards", "Boards and work", 9, 9),
        ("artifacts", "Artifacts and pages", 8, 8),
        ("sleep", "Sleep and Do not disturb", 0, 2),
        ("model", "Model", 0, 1),
        ("files", "Files sent with answers", 0, 4),
    ]
    .into_iter()
    .map(|(id, title, reads, total)| group(id, title, example_count(reads, total)))
    .collect();
    let mut send = vec![
        operation(
            "send",
            "Send a message",
            Some("Send a message to a Fonso’s chat."),
            change,
        ),
        operation(
            "send_now",
            "Send now",
            Some("Send a waiting message without waiting for the reply to end."),
            change,
        ),
        operation(
            "stop",
            "Stop a reply",
            Some("Stop the reply a Fonso is writing."),
            change,
        ),
        operation(
            "stop_all",
            "Stop everything",
            Some("Stop every reply and tool a Fonso is running."),
            change,
        ),
        operation(
            "queue",
            "Queue a message",
            Some("Keep a message until the reply ends."),
            change,
        ),
        operation("live", "Read a reply as it is written", None, read),
    ];
    send[1].requires.push(link("send"));
    let reads = group("chats", "Read chats", example_count(13, 13));
    let sending = group("send", "Send and stop", send);
    let files = group("files", "Send files", example_count(0, 6));
    let mut command = operation("run_command", "Run a chat command", None, change);
    command.state = UseState::Unavailable;
    command.reason = Some(Reason::RequiresUnavailable);
    let mut uses = vec![
        operation(
            "list_commands",
            "List chat commands",
            Some("See the commands a chat offers."),
            read,
        ),
        operation(
            "preview_command",
            "Preview a chat command",
            Some("See what a command would do before it runs."),
            read,
        ),
        command,
    ];
    let mut chat_title = "Chat Views";
    if story == Story::Long {
        chat_title = "Chat Views for many workspaces with extraordinarily long names and several other qualifiers";
        uses[0].title = Some("List commands from a chat with an extraordinarily long name across several different workspaces".into());
        uses[1].description = Some("See what a command would do before it runs, even if it is an exceptionally long command across workspaces with unusually long directory names.".into());
        uses.extend(example_count(1000, 1000));
    }
    let mut modules = vec![
        module(
            "agents",
            "Agent Coordination",
            agent_groups,
            if viewonly {
                vec![]
            } else {
                example_count(5, 5)
            },
        ),
        module("chat", chat_title, vec![reads, sending, files], uses),
    ];
    modules.extend(
        [
            ("media", "Voice and Media", 10),
            ("projects", "Fonsos and Projects", 9),
            ("approval", "Approvals", 6),
            ("context", "Context and Memory Manager", 4),
            ("limits", "Usage Limits", 3),
            ("automations", "Automations", 3),
            ("spend", "Spending Tracker", 3),
            ("tools", "Agent Foundational Toolkit", 3),
            ("routing", "AI Model Routing", 1),
        ]
        .into_iter()
        .map(|(id, title, total)| module(id, title, vec![], example_count(total, total))),
    );
    modules
}
