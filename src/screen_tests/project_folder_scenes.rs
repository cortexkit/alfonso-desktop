//! The pictures of the Project form's new folder choices (`projects-folder-*`, one
//! for each state): each draws its state's words at three window sizes, sends
//! nothing, and at the smallest its foot comes into sight when the form is
//! scrolled.

use std::sync::Arc;

use super::*;
use crate::shown::Shown;

/// The three window sizes drawn here.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

const ADDRESS: &str = "https://example.org/studio/garden.git";

/// Each picture, with the words its state shows.
const STATES: &[(&str, &[&str])] = &[
    (
        "projects-folder-source",
        &[
            "New empty folder",
            "Public HTTPS address",
            "No folder",
            "Choose a folder",
            "No kind",
            "Choose a folder first.",
        ],
    ),
    (
        "projects-folder-empty",
        &["Creates an empty Git repository and approves the folder for Fonsos."],
    ),
    (
        "projects-folder-parent",
        &[
            "Choose a folder for Bakehouse on Studio",
            "No folder selected",
            "Choose a workspace folder first.",
        ],
    ),
    (
        "projects-folder-github",
        &[
            "studio-labs",
            "studio-labs/garden",
            "Clones the repository and approves the folder on Studio.",
        ],
    ),
    (
        "projects-folder-offline",
        &["GitHub repository access is off."],
    ),
    (
        "projects-folder-public",
        &[
            ADDRESS,
            "Clones the repository and approves the folder on Studio.",
        ],
    ),
    (
        "projects-folder-remote",
        &["Verify it\u{2019}s you here to clone the repository on Workshop."],
    ),
    (
        "projects-folder-progress",
        &[
            "Cloning garden",
            "Receiving objects",
            "600 of 1,000",
            "The project appears when the copy finishes.",
        ],
    ),
    ("projects-folder-done", &["Project added"]),
    (
        "projects-folder-cancelled",
        &["Clone cancelled", "No project was added."],
    ),
    (
        "projects-folder-exists",
        &["A folder named notes already exists."],
    ),
    (
        "projects-folder-duplicate",
        &[
            "This repository already belongs to a project on your computers.",
            "Open that project and add the folder there.",
        ],
    ),
    (
        "projects-folder-declined",
        &["Verifying it’s you didn’t complete, so nothing was changed."],
    ),
    (
        "projects-folder-cannot-ask",
        &[
            "This computer can’t ask you to verify it’s you, so nothing was changed.",
            "CortexKit can't ask whether it's you yet. Set it up with ck setup operator-prompt. It needs your administrator password once.",
        ],
    ),
    (
        "projects-folder-private",
        &["This address isn\u{2019}t public."],
    ),
    (
        "projects-folder-none",
        &[
            "Reading list",
            "No kind",
            "Pick a kind if one fits.",
            "You can\u{2019}t add a folder to this project later.",
        ],
    ),
    (
        "projects-folder-git-accounts",
        &["Organization", "Personal", "Needs permission"],
    ),
    (
        "projects-folder-git-access",
        &[
            "The GitHub App can\u{2019}t read files in oak-studio.",
            "Choose an account",
        ],
    ),
    (
        "projects-folder-git-first",
        &["studio-labs/garden", "Private", "More repositories\u{2026}"],
    ),
    ("projects-folder-git-last", &["studio-labs/tools"]),
    (
        "projects-folder-git-none",
        &["No GitHub accounts connected"],
    ),
    (
        "projects-folder-git-account",
        &["Sign in to CortexKit first"],
    ),
    (
        "projects-folder-git-wait",
        &[
            "GitHub asked us to wait.",
            "Check again in 1 minute to see more repositories.",
        ],
    ),
    (
        "projects-folder-git-trust",
        &["CortexKit doesn\u{2019}t recognize this copy of Alfonso."],
    ),
    (
        "projects-folder-github-connect",
        &["No GitHub account connected", "Connect GitHub"],
    ),
    ("projects-folder-github-waiting", &["Waiting for GitHub…"]),
    (
        "projects-folder-github-refused",
        &[
            "Couldn't connect",
            "Sign in to CortexKit first. GitHub's messages come to your account.",
        ],
    ),
    ("projects-folder-github-already", &["studio-labs/garden"]),
];

fn picture(name: &str) -> fn(&mut App) {
    crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no picture {name}"))
        .1
}

/// The picture `name` drawn in a window `size` big, with every folder call
/// recorded instead of leaving.
fn drawn(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = picture(name);
    rt.update(|s, _| {
        Shown::quiet(&mut s.data.project_folders).calls = Some(Arc::new(|_| None));
        show(s);
    });
    settle(&mut rt, 8);
    rt
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

#[test]
fn connect_github_new_project_keeps_the_legacy_empty_vault_until_its_state_is_known() {
    let mut rt = drawn("projects-folder-git-none", (1440., 900.));
    assert!(shows(&rt, "No GitHub accounts connected"));
    assert!(rect_of(&rt, "projects-button-github-check-again").is_some());
    assert!(rect_of(&rt, "projects-button-github-connect").is_none());

    rt.update(|s, _| {
        s.data.github_connection.state =
            alfonso_core::sign_ins::connect_github::State::NotConnected;
    });
    settle(&mut rt, 8);
    let title = top_of(&rt, "No GitHub account connected").unwrap();
    let button = rect_of(&rt, "projects-button-github-connect").unwrap();
    let note = top_of(
        &rt,
        "Issues, comments and pull requests pass through CortexKit's server.",
    )
    .unwrap();
    assert!(title < button[1] && button[1] < note);
    assert!(rect_of(&rt, "projects-button-github-check-again").is_none());

    let _ = crate::source::connect_github::take_presses();
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s))
    });
    click(&mut rt, button);
    assert_eq!(
        crate::source::connect_github::take_presses(),
        [alfonso_core::sign_ins::connect_github::Action::Connect]
    );
}

#[test]
fn connect_github_project_notice_is_between_folders_and_kind_and_goes_when_watched() {
    use alfonso_core::sign_ins::connect_github::State;
    use alfonso_core::wire::connections::coverage::Coverage;

    let mut rt = drawn("projects-github-choose", (1440., 900.));
    let line = "Your Fonsos don't hear about issues and pull requests here yet.";
    let server = "Issues, comments and pull requests pass through CortexKit's server.";
    let choose = "projects-button-github-choose-repositories";
    let connect = "projects-button-github-connect";
    let folders = top_of(&rt, "~/Work/Projects/slip-printer").unwrap();
    let notice = top_of(&rt, line).unwrap();
    let kind = top_of(&rt, "Kind").unwrap();
    assert!(folders < notice && notice < kind);
    assert!(rect_of(&rt, choose).is_some());
    assert!(!shows(&rt, server));
    rt.update(|s, _| s.data.github_connection.state = State::NotConnected);
    settle(&mut rt, 8);
    assert!(rect_of(&rt, connect).is_some());
    assert!(rect_of(&rt, choose).is_none());
    let notice = top_of(&rt, line).unwrap();
    let server_y = top_of(&rt, server).unwrap();
    let kind = top_of(&rt, "Kind").unwrap();
    assert!(notice < server_y && server_y < kind);
    rt.update(|s, _| {
        s.data
            .github_connection
            .coverage
            .insert("ada-example/bakery-orders".into(), Coverage::Covered.into());
    });
    settle(&mut rt, 8);
    assert!(!shows(&rt, line));
    assert!(!shows(&rt, server));
    assert!(rect_of(&rt, connect).is_none());
}

/// What the button writes stands below what the person has in the box, once
/// however often it is pressed, and the person sends it themselves.
#[test]
fn connect_github_what_to_ask_for_goes_into_the_heads_message_box_and_is_never_sent() {
    use alfonso_core::wire::connections::coverage::{Coverage, Reason};

    let line = "A Fonso reads new issues and pull requests once you ask it to, for example: “Watch our GitHub repository.”";
    let button = "projects-button-github-watch-in-chat";
    let mut rt = drawn("projects-github-watch", (1440., 900.));
    let head = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.name == "Clio")
        .expect("the project's head")
        .id
        .clone();
    let folders = top_of(&rt, "~/Work/Projects/slip-printer").unwrap();
    let kind = top_of(&rt, "Kind").unwrap();
    let said = top_of(&rt, line).unwrap();
    assert!(folders < said && said < kind);

    // It says so only where asking is all that is left to do.
    for coverage in [Coverage::Unknown, Coverage::NotCovered(Reason::NotChosen)] {
        rt.update(|s, _| {
            let held = &mut s.data.github_connection.coverage;
            held.insert("ada-example/bakery-orders".into(), coverage.clone().into());
        });
        settle(&mut rt, 8);
        assert!(!shows(&rt, line), "{coverage:?}");
        assert!(rect_of(&rt, button).is_none(), "{coverage:?}");
    }
    rt.update(|s, _| {
        let held = &mut s.data.github_connection.coverage;
        held.insert("ada-example/bakery-orders".into(), Coverage::Covered.into());
    });
    settle(&mut rt, 8);

    let draft = |rt: &Runtime<App>| {
        rt.state
            .composer(&head)
            .map(|chat| chat.draft.text.clone())
            .unwrap_or_default()
    };
    let _ = crate::gate::take_authorized();
    let press = |rt: &mut Runtime<App>| {
        let at = rect_of(rt, button).expect("the button");
        click(rt, at);
        settle(rt, 8);
    };
    press(&mut rt);
    assert_eq!(draft(&rt), "Watch our GitHub repository.");
    let field = labelled(&rt, "Message Clio").expect("the head's message box is in sight");

    // Words of the person's own stay above it.
    click(&mut rt, field);
    rt.update(|s, tx| {
        let window = tx.window_key();
        *s.chat_draft_field(window, &head, None) = rune::TextEdit::new("Good morning");
        s.keep_chat_draft(window, &head);
    });
    for _ in 0..2 {
        rt.update(|s, _| s.show_view_keyed("Projects & Workspaces"));
        settle(&mut rt, 8);
        press(&mut rt);
        assert_eq!(draft(&rt), "Good morning\nWatch our GitHub repository.");
    }
    // Whatever is sent passes the gate, and nothing asked it.
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn connect_github_a_new_project_says_when_a_project_has_its_repository_already() {
    let warns = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.text)
            .find(|text| text.starts_with("This repository is already in the project "))
    };
    let mut rt = drawn("projects-folder-github-already", (1440., 900.));
    let line = warns(&rt).expect("the warning under the repository");
    assert_eq!(
        line,
        "This repository is already in the project bakery-kitchen."
    );
    // Where the list isn't there yet, nothing is said.
    rt.update(|s, _| s.data.projects.registry = None);
    settle(&mut rt, 4);
    assert_eq!(warns(&rt), None);
    // Another repository chosen, and nothing to say.
    assert_eq!(warns(&drawn("projects-folder-github", (1440., 900.))), None);
}

/// Every text the Projects detail draws, for a failure's message.
fn texts(rt: &Runtime<App>) -> Vec<String> {
    let Some([x, y, w, h]) = rect_of(rt, "projects-detail") else {
        return Vec::new();
    };
    rt.elements()
        .into_iter()
        .filter(|element| {
            let [ex, ey, ..] = element.rect;
            !element.exiting && ex >= x && ey >= y && ex <= x + w && ey <= y + h
        })
        .filter_map(|element| element.text)
        .collect()
}

#[test]
fn each_project_folder_state_has_one_picture_registered() {
    let names: Vec<&str> = crate::scene_table::picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    for (name, _) in STATES {
        assert_eq!(
            names.iter().filter(|held| *held == name).count(),
            1,
            "{name}"
        );
    }
    assert_eq!(
        crate::panes::projects::FOLDER_SCENES.len(),
        STATES.len(),
        "one picture for each approved state"
    );
}

#[test]
fn each_project_folder_picture_draws_its_state_and_sends_nothing() {
    for &(name, words) in STATES {
        for size in SIZES {
            let rt = drawn(name, size);
            for said in words {
                assert!(
                    shows(&rt, said),
                    "{name} at {size:?} shows {said:?}; it draws {:?}",
                    texts(&rt)
                );
            }
            let held = Shown::peek(&rt.state.data.project_folders);
            assert!(
                held.sent.is_empty(),
                "{name} at {size:?} sent {:?}",
                held.sent
            );
            assert!(
                crate::gate::take_authorized()
                    .iter()
                    .all(|operation| !operation.kind.starts_with("project.")),
                "{name} at {size:?} authorized a change"
            );
        }
    }
}

/// The form's foot: its line, Cancel and its last button.
fn foot(rt: &Runtime<App>) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|element| {
            !element.exiting
                && element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("projects-review-"))
        })
        .map(|element| element.rect)
}

#[test]
fn at_the_smallest_size_each_pictures_foot_comes_into_sight_by_scrolling() {
    let (width, height) = SIZES[0];
    for &(name, _) in STATES {
        let mut rt = drawn(name, SIZES[0]);
        // An open menu takes the wheel; it closes as Escape closes it.
        if rt.state.windows.first().menu.is_some() {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            settle(&mut rt, 2);
        }
        let in_sight = |rt: &Runtime<App>| {
            foot(rt).is_some_and(|[x, y, w, h]| {
                x >= 0. && y >= 0. && x + w <= width + 0.5 && y + h <= height + 0.5
            })
        };
        for _ in 0..12 {
            if in_sight(&rt) {
                break;
            }
            let [x, y, w, h] = rect_of(&rt, "projects-detail")
                .or_else(|| foot(&rt))
                .unwrap_or_else(|| panic!("{name}: the form is drawn"));
            let at_y = (y + h / 2.).min(height - 40.);
            rt.wheel(x + w / 2., at_y, -200.);
            settle(&mut rt, 3);
        }
        assert!(
            in_sight(&rt),
            "{name}: the foot stays out of sight at {width}\u{d7}{height}: {:?}",
            foot(&rt)
        );
    }
}
