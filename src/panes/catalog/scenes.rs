//! Disconnected pictures of the Catalog place. The sample packages, the
//! directory and what is installed are synthetic, and go through the live
//! decoders; the window never substitutes them for a real read.

use std::future::{Future, ready};
use std::task::{Context, Poll, Waker};

use alfonso_core::chat_levels::Level;
use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::wire::cloud_catalog::{Reply, browse, directory::Directory};
use alfonso_core::wire::profile::{Reply as ProfileReply, Savviness};
use alfonso_core::wire::projects::kinds::{self, Answer};
use rune::TextEdit;
use serde_json::{Value, json};

use crate::source::catalog_reads::{Contexts, Reading, context_answer};
use crate::state::App;

pub(super) fn titles(s: &mut App) {
    story(
        s,
        Chip::Skills,
        Some(Pick::Package("@vendor/skill-title-third-party".into())),
    );
    let rows: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/catalog-browse-v1/browse-title.json"
    ))
    .unwrap();
    let page = browse::decode(rows["complete"]["body"].as_str().unwrap().as_bytes()).unwrap();
    s.data.cloud_catalog.packages = Some(page.packages);
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("catalog-titles", titles),
    ("catalog-titled-review", |s| {
        super::review_scenes::titled(s, "third-party-titled")
    }),
    ("keeper-waiting", |s| keeper(s, 1)),
    ("keeper-ready", |s| keeper(s, 4)),
    ("keeper-skipped", |s| keeper(s, 5)),
    ("keeper-unknown", |s| keeper(s, 0)),
    ("keeper-updating", |s| keeper(s, 3)),
    ("catalog-scope-persona", |s| {
        story(s, Chip::Personas, Some(package("persona-cto")))
    }),
    ("catalog-scope-flow", |s| {
        story(s, Chip::Flows, Some(package("flow-standup-digest")))
    }),
    ("catalog-all", |s| {
        story(s, Chip::All, Some(package("memory-swe")))
    }),
    ("catalog-skill", |s| {
        story(s, Chip::All, Some(package("skill-flows")))
    }),
    ("catalog-third", |s| {
        story(s, Chip::All, Some(package("skill-rust-review")))
    }),
    // An ability that runs on every system, and one from another publisher
    // that runs on macOS only, which the build servers that draw these
    // pictures don't run.
    ("catalog-abilities", |s| {
        story(
            s,
            Chip::Abilities,
            Some(Pick::Package("@cortexkit/ability-calendar".into())),
        )
    }),
    ("catalog-abilities-other", |s| {
        story(
            s,
            Chip::Abilities,
            Some(Pick::Package("@example-lab/ability-mail-read".into())),
        )
    }),
    ("catalog-installed", |s| {
        story(s, Chip::All, Some(package("board-tidy")))
    }),
    #[cfg(any(test, feature = "test-support"))]
    ("catalog-index-answered", |s| story(s, Chip::All, None)),
    ("catalog-memory", |s| {
        story(s, Chip::MemoryPacks, Some(package("memory-monorepo")))
    }),
    ("catalog-plugins", |s| {
        level(s, Savviness::Technical);
        story(s, Chip::Plugins, Some(package("plugin-notion")));
    }),
    ("catalog-directory", |s| {
        level(s, Savviness::Comfortable);
        story(s, Chip::McpServers, Some(Pick::Entry("sentry".into())));
        s.windows.scene_mut().panes.catalog.more = true;
    }),
    ("catalog-starting", |s| {
        level(s, Savviness::Starting);
        story(s, Chip::Plugins, None);
    }),
    ("catalog-offline", offline),
    ("catalog-offline-held", |s| {
        story(s, Chip::All, None);
        s.data.cloud_catalog.list = Reading::Failed;
    }),
    ("catalog-none", |s| {
        story(s, Chip::All, None);
        let own = &mut s.windows.scene_mut().panes.catalog;
        own.query = TextEdit::new("kubernetes");
        own.search_scene = true;
    }),
    ("catalog-reading", |s| {
        s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
        s.data.cloud_catalog.list = Reading::Out;
    }),
    ("catalog-not-yet", |s| {
        story(s, Chip::All, Some(package("skill-flows")));
        s.data.cloud_catalog.installed = Some(Answer::NotYet);
    }),
    ("catalog-empty-chip", |s| {
        story(s, Chip::Personas, None);
        s.data
            .cloud_catalog
            .packages
            .as_mut()
            .unwrap()
            .retain(|package| package.kind != browse::Kind::Persona);
    }),
    ("catalog-long", long),
    ("catalog-use-project", |s| {
        story(s, Chip::All, Some(package("memory-swe")));
        crate::panes::projects::fill_list(s);
        // Every project's context has answered, and none uses the pack.
        s.data.projects.kinds = Some(Answer::Read(project_kinds(false)));
        s.data.cloud_catalog.contexts = Contexts::scene(Vec::new());
        open_project_picker(s);
    }),
    // The projects already on memory-swe, set or by their kind's default,
    // are marked in the project picker and can't be picked.
    ("catalog-pack-in-use", |s| pack_in_use(s, false, false)),
    ("catalog-pack-all-in-use", |s| pack_in_use(s, true, false)),
    ("catalog-pack-in-use-long", |s| pack_in_use(s, false, true)),
];

/// Keep the same package in view as its local status changes. The example
/// flow takes its install state, not its name, from the readiness fixture.
fn keeper(s: &mut App, case: usize) {
    let name = "@cortexkit/flow-memory-keeper-list";
    story(s, Chip::Flows, Some(Pick::Package(name.into())));
    let data = json!({"schema":"ck-catalog-browse/v1", "packages":[{
        "name": name, "kind": "flow", "latest_version":"2.0.0", "first_party":true,
        "published_at":"2026-12-13T10:00:00Z", "summary":"Wakes a Fonso when its project's daily memory review is ready."
    }], "next_cursor":null});
    let page = browse::decode(&serde_json::to_vec(&data).unwrap()).unwrap();
    s.data
        .cloud_catalog
        .packages
        .as_mut()
        .unwrap()
        .extend(page.packages);
    let samples: Value = serde_json::from_str(include_str!(
        "../../../fixtures/catalog-installed-v1/readiness.json"
    ))
    .unwrap();
    super::lifecycle_scenes::installed(s, |rows| {
        for recorded in samples[case]["reply"]["result"]["packages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["kind"] == "flow")
        {
            let mut row = recorded.clone();
            row["name"] = name.into();
            if case != 3 {
                row["version"] = "2.0.0".into();
            }
            row["used_by"]["projects"] = json!([]);
            rows.push(row);
        }
    });
    super::lifecycle_scenes::used_by(s, name, &[], "prefrontal");
}

fn package(name: &str) -> Pick {
    let scope = if name.contains("monorepo") || name.contains("rust-review") {
        "sam-example"
    } else if name.contains("standup") {
        "robin-example"
    } else {
        "cortexkit"
    };
    Pick::Package(format!("@{scope}/{name}"))
}

/// Runs a read whose answers are all at hand.
fn now<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("the scene's answers are at hand"),
    }
}

fn story_data() -> Value {
    serde_json::from_slice(include_bytes!("story.json")).expect("the catalog's sample replies")
}

/// The sample list, directory and record of what is installed, as the
/// place holds them after its reads answered.
pub(crate) fn fill(s: &mut App) {
    let data = story_data();
    let page =
        browse::decode(&serde_json::to_vec(&data["browse"]).unwrap()).expect("the sample list");
    let installed = kinds::installed_reply(&serde_json::to_vec(&data["installed"]).unwrap())
        .expect("the sample record of what is installed");
    let snapshot = serde_json::to_vec(&data["directory"]).unwrap();
    let mut directory = Directory::default();
    now(directory.read(|_| {
        ready(Ok(Reply {
            status: 200,
            etag: None,
            body: snapshot.clone(),
        }))
    }))
    .expect("the sample directory");
    let held = &mut *s.data.cloud_catalog;
    held.packages = Some(page.packages);
    held.list = Reading::Idle;
    held.installed = Some(Answer::Read(installed));
    held.directory = directory;
    held.directory_read = true;
}

/// An envelope, the logo of the sample Gmail plugin.
const ENVELOPE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect x="3" y="7" width="26" height="18" rx="3" fill="#fff" stroke="#c33" stroke-width="2.5"/><path d="M4 9l12 9 12-9" fill="none" stroke="#c33" stroke-width="2.5"/></svg>"##;

/// The sample list's Gmail plugin `package` as the live list gives its
/// plugins: with a `title` and a logo of its own. It is called last in a
/// scene, since the logo waits for the window's first poll.
pub(super) fn gmail_listed(s: &mut App, package: &str, title: &str) {
    let png = crate::source::site_icons::icon_png(
        alfonso_core::site_icons::body::Format::Svg,
        ENVELOPE.as_bytes(),
    )
    .expect("the sample logo draws");
    let digest = crate::source::catalog_reads::scene_icon(s, png);
    let listed = s.data.cloud_catalog.packages.iter_mut().flatten();
    for listed in listed.filter(|listed| listed.name == package) {
        listed.title = Some(title.to_owned());
        listed.icon = Some(digest.clone());
    }
}

/// Gives the person's profile the technical level `savviness`.
pub(super) fn level(s: &mut App, savviness: Savviness) {
    s.data.profile.apply(Some(ProfileReply::Updated {
        token: "scene".into(),
        level: Level::Activity,
        savviness: Some(savviness),
    }));
}

pub(super) fn story(s: &mut App, chip: Chip, pick: Option<Pick>) {
    s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
    fill(s);
    let own = &mut s.windows.scene_mut().panes.catalog;
    own.chip = chip;
    own.pick = pick;
}

fn offline(s: &mut App) {
    s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
    s.data.cloud_catalog.list = Reading::Failed;
}

/// Long names and summaries in every place a name or a summary goes.
fn long(s: &mut App) {
    story(s, Chip::All, None);
    let held = &mut *s.data.cloud_catalog;
    for package in held.packages.iter_mut().flatten() {
        package.name = format!(
            "{}-with-a-name-long-enough-to-run-past-the-edge-of-its-row",
            package.name
        );
        package.summary = format!(
            "{} {}",
            package.summary,
            "It goes on to say a great deal more about itself than one row can hold, in words that have to wrap or give way."
        );
    }
    let first = held
        .packages
        .as_ref()
        .and_then(|list| list.first())
        .map(|package| package.name.clone());
    s.windows.scene_mut().panes.catalog.pick = first.map(Pick::Package);
}

/// The Package pane of the scene's window.
pub(super) fn side_pane(s: &App) -> u64 {
    s.windows
        .scene()
        .view
        .root
        .panes()
        .iter()
        .find(|(_, kind)| *kind == crate::views::Component::Package)
        .map(|(id, _)| *id)
        .expect("the Catalog place shows its side")
}

/// Opens the project picker under the side's button.
fn open_project_picker(s: &mut App) {
    let pane = side_pane(s);
    let Some(Pick::Package(name)) = s.windows.scene().panes.catalog.pick.clone() else {
        return;
    };
    let Some(package) = s
        .data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|package| package.name == name)
        .cloned()
    else {
        return;
    };
    if let Some(opened) = super::install::project_picker(s, pane, &package) {
        *s.windows.scene_mut().picker = crate::ui::picker::Window::scene(opened, "");
    }
}

const SWE: &str = "@cortexkit/memory-swe";
const SOFTWARE: &str = "@cortexkit/domain-software";
const RESEARCH: &str = "@cortexkit/domain-research";

/// memory-swe picked, with its project picker open once every project's
/// context has answered. With `all`, every project uses the pack, set or by
/// its kind's default; otherwise some do, and the others are on another
/// pack, on another kind's default, of no kind, or weren't read. `long`
/// gives the projects and the software kind long names.
fn pack_in_use(s: &mut App, all: bool, long: bool) {
    story(s, Chip::All, Some(package("memory-swe")));
    crate::panes::projects::fill_list(s);
    if long && let Some(list) = s.data.projects.registry.as_mut() {
        for project in list.projects.iter_mut().flatten() {
            project.name = format!(
                "{}-with-a-name-long-enough-to-run-past-its-row",
                project.name
            );
        }
    }
    s.data.projects.kinds = Some(Answer::Read(project_kinds(long)));
    let ids: Vec<String> = crate::panes::projects::projects(s)
        .unwrap_or_default()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let contexts: Vec<(String, _)> = if all {
        ids.iter()
            .enumerate()
            .map(|(at, id)| {
                let pack = (at % 3 == 0).then_some(SWE);
                (id.clone(), context(id, Some(SOFTWARE), pack))
            })
            .collect()
    } else {
        [
            ("desktop", Some(SOFTWARE), None),
            ("prefrontal", Some(SOFTWARE), Some("@acme/memory-house")),
            ("mc", Some(SOFTWARE), Some(SWE)),
            ("subc", Some(SOFTWARE), None),
            ("avatar", Some(RESEARCH), None),
            ("occi", None, Some(SWE)),
            ("web", None, None),
            ("docs", Some(SOFTWARE), None),
        ]
        .into_iter()
        .map(|(id, domain, pack)| (id.to_owned(), context(id, domain, pack)))
        .collect()
    };
    s.data.cloud_catalog.contexts = Contexts::scene(contexts);
    open_project_picker(s);
}

/// The kinds of project as Fonsos and Projects gives them: software
/// projects default to memory-swe and research projects to memory-research.
/// With `long` , the software kind's title is as long as the defaults list
/// allows.
pub(crate) fn project_kinds(long: bool) -> Vec<kinds::Kind> {
    let mut software = json!({"domain": SOFTWARE, "default_pack": {"name": SWE}, "sources": ["defaults", "installed"]});
    if long {
        software["title"] = "Software engineering across many teams".into();
    }
    let reply = json!({"result": {"kinds": [
        {"domain": RESEARCH, "default_pack": {"name": "@cortexkit/memory-research"}, "sources": ["defaults"]},
        software,
    ]}});
    kinds::kinds_reply(&serde_json::to_vec(&reply).expect("the sample kinds"))
        .expect("the sample kinds")
}

/// Project `id` 's context, as Fonsos and Projects answers it: of kind
/// `domain` , with `pack` set or none of its own.
fn context(
    id: &str,
    domain: Option<&str>,
    pack: Option<&str>,
) -> alfonso_core::panes::catalog::in_use::ProjectPack {
    let mut project_pack =
        json!({"project_id": id, "state": if pack.is_some() { "set" } else { "unset" }});
    if let Some(name) = pack {
        project_pack["pack"] = json!({"name": name, "version": "1.0.0"});
        project_pack["local"] = true.into();
    }
    let reply =
        json!({"result": {"project_id": id, "domain": domain, "project_pack": project_pack}});
    context_answer(
        id,
        Ok(serde_json::to_vec(&reply).expect("a sample context")),
    )
    .expect("a sample context")
}
