//! A window's saved Settings page: restored from `window.json` on start,
//! opened once the service says the page is there (or on Appearance & input
//! when it isn't), and never brought back over a person's press in the
//! meantime.

use std::path::{Path, PathBuf};

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::approval::{
    self as approval_rules, Read as ApprovalRead, Served,
};
use alfonso_core::panes::settings::licenses::Licenses;
use alfonso_core::panes::settings::navigation::Tab;
use alfonso_core::panes::settings::updates::{Section, Updates};
use alfonso_core::placement::{WindowRecord, WindowRecords};
use alfonso_core::wire::permission_setup::Gone;
use alfonso_core::wire::settings::approval::decode_approval;
use rune::Env;

use super::*;
use crate::placement::{Save, WindowFile};
use crate::shown::Shown;
use crate::state::{FIRST, Options};

const SECOND_KEY: &str = "window-2";

struct TestFolder(PathBuf);

impl TestFolder {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "alfonso-saved-settings-page-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn records(&self) -> Vec<WindowRecord> {
        WindowRecords::read(Some(&self.0), |line| panic!("{line}")).windows
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A saved record on `page` of the app, with `settings_page` written as its
/// file string (None writes a record with no Settings page key at all).
fn record_on(app_page: &str, settings_page: Option<&str>) -> WindowRecord {
    match settings_page {
        Some(name) => serde_json::from_value(json!({
            "page": app_page,
            "settings_page": name,
            "focus": "record-focus",
            "rail_open": true
        }))
        .unwrap(),
        None => serde_json::from_value(json!({
            "page": app_page,
            "focus": "record-focus",
            "rail_open": true
        }))
        .unwrap(),
    }
}

/// The real start over `records` with a window file that writes to `folder`,
/// before the first frame so a test can set up its stand-ins first.
fn start_from(folder: &Path, records: Vec<WindowRecord>) -> Runtime<App> {
    let _ = crate::state::OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    let file = WindowFile::chosen(Some(folder), records);
    let app = crate::placement::start(crate::app(), file, &[], false);
    let mut rt = app.headless_runtime((1440., 900.), Env::new(false, 1.));
    rt.set_wheel_glide(false);
    rt
}

/// Stand-ins for reads and a link, so no call leaves the test and replies
/// come back through the drivers' own paths.
fn stand_in_reads(s: &mut App) {
    linked(s);
    s.settings_reads.calls = Some(Vec::new());
    s.settings_reads.now = Some(Instant::now());
    s.settings_approval.calls = Some(Vec::new());
}

fn install_reader_module(s: &mut App) {
    s.data.settings.modules = Some(Ok(sample::roster()));
    sample::install(s, sample::with_defaults(sample::reader().0));
}

fn install_updates_source(s: &mut App) {
    let _ = crate::panes::settings::scenes::updates::install(
        s,
        Updates {
            checked_at: None,
            own: Default::default(),
            computer: Section::Checking,
            catalog: Section::Checking,
        },
    );
}

fn page_in(rt: &Runtime<App>, which: impl crate::state::Which) -> Page {
    views(&rt.state, which).page.clone()
}

fn restoring(rt: &Runtime<App>, which: impl crate::state::Which) -> bool {
    views(&rt.state, which).restoring_page
}

fn heading_drawn(rt: &Runtime<App>, title: &str) -> bool {
    rt.elements().into_iter().any(|e| {
        !e.exiting
            && e.role == "heading"
            && (e.text.as_deref() == Some(title) || e.label.as_deref() == Some(title))
    })
}

fn words_drawn(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().into_iter().any(|e| {
        !e.exiting && (e.text.as_deref() == Some(words) || e.label.as_deref() == Some(words))
    })
}

fn appearance_drawn(rt: &Runtime<App>) -> bool {
    heading_drawn(rt, rules::APPEARANCE_TITLE)
}

fn save_and_flush(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        s.save_window_place(Save::Minute);
        s.window_place.finish_writes();
    });
}

/// A saved module page that only exists once Subconscious lists its modules:
/// while none is listed yet, the window shows the module page's own loading
/// words, never Appearance & input and never "module gone", and once the list
/// arrives it is already on that page with nothing to go Back to.
#[test]
fn a_saved_module_page_opens_once_known_with_no_appearance_stop() {
    let folder = TestFolder::new("module-later");
    let kept = Page::Module(sample::READER.into());
    let mut rt = start_from(
        &folder.0,
        vec![record_on("Settings", Some("module:sample-reader"))],
    );
    rt.update(|s, _| stand_in_reads(s));
    for _ in 0..5 {
        rt.frame(1. / 60.);
        assert!(
            !appearance_drawn(&rt),
            "Appearance & input was drawn while loading"
        );
    }
    assert_eq!(page_in(&rt, FIRST), kept);
    assert_eq!(shown_page(&rt.state, FIRST), &kept);
    assert!(restoring(&rt, FIRST));
    assert!(
        words_drawn(&rt, rules::MODULE_READING),
        "module loading words"
    );
    assert!(
        !words_drawn(&rt, rules::MODULE_GONE),
        "a module not read yet is not 'gone'"
    );
    assert!(!rt.state.windows.first().pages.history.can_go_back());

    rt.update(|s, _| install_reader_module(s));
    let title = rules::module_title(
        rules::module_row(&rt.state.data.settings, sample::READER).unwrap(),
        &rt.state.data.module_names,
    );
    for _ in 0..6 {
        rt.frame(1. / 60.);
        assert!(
            !appearance_drawn(&rt),
            "no detour through Appearance & input"
        );
        assert_eq!(page_in(&rt, FIRST), kept);
    }
    assert!(!restoring(&rt, FIRST));
    assert_eq!(shown_page(&rt.state, FIRST), &kept);
    assert!(
        heading_drawn(&rt, &title),
        "the kept module's page is drawn"
    );

    save_and_flush(&mut rt);
    let records = folder.records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].page, "Settings");
    assert_eq!(records[0].settings_page, Some(kept));
}

/// Updates is listed once the app has an updates source: saved on Updates,
/// the window stays on Updates' own view until the source arrives, then is
/// on Updates with nothing to go Back to, and a reopen reads that page back.
#[test]
fn a_saved_updates_page_waits_for_its_source_without_an_appearance_stop() {
    let folder = TestFolder::new("updates-later");
    let mut rt = start_from(&folder.0, vec![record_on("Settings", Some("updates"))]);
    rt.update(|s, _| stand_in_reads(s));
    assert!(Shown::peek(&rt.state.data.updates).is_none());
    for _ in 0..5 {
        rt.frame(1. / 60.);
        assert!(!appearance_drawn(&rt));
        assert_eq!(page_in(&rt, FIRST), Page::Updates);
    }
    assert!(restoring(&rt, FIRST));
    assert!(heading_drawn(&rt, rules::updates::TITLE));
    assert!(!rt.state.windows.first().pages.history.can_go_back());

    rt.update(|s, _| install_updates_source(s));
    settle(&mut rt, 4);
    assert_eq!(page_in(&rt, FIRST), Page::Updates);
    assert_eq!(shown_page(&rt.state, FIRST), &Page::Updates);
    assert!(!restoring(&rt, FIRST));
    assert!(!rt.state.windows.first().pages.history.can_go_back());
    assert!(heading_drawn(&rt, rules::updates::TITLE));

    save_and_flush(&mut rt);
    let saved = folder.records();
    assert_eq!(saved[0].settings_page, Some(Page::Updates));

    // Reopen from what was just saved: Updates is known from the start of
    // the second run, so the window is there from its first frame.
    drop(rt);
    let mut again = start_from(&folder.0, saved);
    again.update(|s, _| {
        install_updates_source(s);
        stand_in_reads(s);
    });
    again.frame(0.);
    settle(&mut again, 3);
    assert_eq!(page_in(&again, FIRST), Page::Updates);
    assert_eq!(shown_page(&again.state, FIRST), &Page::Updates);
    assert!(!restoring(&again, FIRST));
}

/// The press handler itself drops a pending restore before any poll could
/// run, so no later answer ever overwrites the page the person chose.
#[test]
fn a_press_drops_the_pending_restore_inside_the_press_handler() {
    let folder = TestFolder::new("press-sync");
    let mut rt = start_from(
        &folder.0,
        vec![record_on("Settings", Some("module:sample-reader"))],
    );
    rt.update(|s, _| stand_in_reads(s));
    settle(&mut rt, 2);
    assert!(restoring(&rt, FIRST));

    rt.update(|s, tx| {
        let pane = settings_pane(s, tx.window_key()).expect("Settings pane");
        go(s, pane, Page::Safety, tx);
        let window = s.windows.id_of(tx.window_key());
        assert!(
            !views(s, window).restoring_page,
            "the press handler drops the pending restore at once"
        );
        assert_eq!(views(s, window).page, Page::Safety);
    });

    rt.update(|s, _| install_reader_module(s));
    settle(&mut rt, 6);
    assert_eq!(page_in(&rt, FIRST), Page::Safety);
    assert_eq!(shown_page(&rt.state, FIRST), &Page::Safety);
}

/// A press on another page before the service answers wins at once and the
/// saved page never comes back over it, not when the answers arrive and not
/// when they are saved.
#[test]
fn a_press_before_the_saved_page_is_known_wins_and_it_never_returns() {
    let folder = TestFolder::new("press-wins");
    let mut rt = start_from(
        &folder.0,
        vec![record_on("Settings", Some("module:sample-reader"))],
    );
    rt.update(|s, _| stand_in_reads(s));
    settle(&mut rt, 3);
    assert!(restoring(&rt, FIRST));

    // A real press on the Safety row in the list down the left.
    let pane = pane_id(&rt.state);
    let safety_row = nav_key(pane, &Page::Safety);
    let rect = rect_of(&rt, &safety_row).expect("Safety is listed at once");
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert_eq!(page_in(&rt, FIRST), Page::Safety);
    assert!(!restoring(&rt, FIRST));

    rt.update(|s, _| {
        install_reader_module(s);
        install_updates_source(s);
    });
    settle(&mut rt, 8);
    assert_eq!(page_in(&rt, FIRST), Page::Safety);
    assert_eq!(shown_page(&rt.state, FIRST), &Page::Safety);
    assert!(heading_drawn(&rt, rules::safety::TITLE));
    assert!(!heading_drawn(
        &rt,
        &rules::module_title(
            rules::module_row(&rt.state.data.settings, sample::READER).unwrap(),
            &rt.state.data.module_names,
        )
    ));

    save_and_flush(&mut rt);
    assert_eq!(
        folder.records()[0].settings_page,
        Some(Page::Safety),
        "the record now holds the page the person chose"
    );
}

/// A saved module that Subconscious no longer lists is gone once the module
/// list answers: the window ends on Appearance & input, drawn as such, with
/// no Back step to the page that isn't there, and saves that page.
#[test]
fn a_saved_page_whose_module_is_gone_ends_on_appearance() {
    let folder = TestFolder::new("module-gone");
    let mut rt = start_from(
        &folder.0,
        vec![record_on("Settings", Some("module:no-longer-listed"))],
    );
    rt.update(|s, _| stand_in_reads(s));
    settle(&mut rt, 3);
    assert_eq!(page_in(&rt, FIRST), Page::Module("no-longer-listed".into()));
    assert!(words_drawn(&rt, rules::MODULE_READING));
    assert!(!words_drawn(&rt, rules::MODULE_GONE));
    assert!(!appearance_drawn(&rt));

    rt.update(|s, _| {
        s.data.settings.modules = Some(Ok(sample::roster()));
    });
    settle(&mut rt, 4);
    assert_eq!(page_in(&rt, FIRST), Page::Appearance);
    assert_eq!(shown_page(&rt.state, FIRST), &Page::Appearance);
    assert!(!restoring(&rt, FIRST));
    assert!(appearance_drawn(&rt), "Appearance & input is drawn now");
    assert!(
        !rt.state.windows.first().pages.history.can_go_back(),
        "Back cannot return to the module that is gone"
    );

    save_and_flush(&mut rt);
    assert_eq!(folder.records()[0].settings_page, Some(Page::Appearance));
}

/// Two windows saved on Settings on two different pages each open on their
/// own page, settle independently and save their own page back.
#[test]
fn two_windows_keep_their_own_saved_settings_pages() {
    let folder = TestFolder::new("two-windows");
    let mut rt = start_from(
        &folder.0,
        vec![
            record_on("Settings", Some("updates")),
            record_on("Settings", Some("module:sample-reader")),
        ],
    );
    assert_eq!(rt.shared_window_keys(), [SECOND_KEY]);
    rt.update(|s, _| stand_in_reads(s));
    settle(&mut rt, 3);
    assert_eq!(page_in(&rt, FIRST), Page::Updates);
    assert_eq!(
        page_in(&rt, Some(SECOND_KEY)),
        Page::Module(sample::READER.into())
    );

    rt.update(|s, _| {
        install_updates_source(s);
        install_reader_module(s);
    });
    settle(&mut rt, 5);
    assert_eq!(page_in(&rt, FIRST), Page::Updates);
    assert_eq!(
        page_in(&rt, Some(SECOND_KEY)),
        Page::Module(sample::READER.into())
    );
    assert!(!restoring(&rt, FIRST));
    assert!(!restoring(&rt, Some(SECOND_KEY)));

    save_and_flush(&mut rt);
    let saved = folder.records();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].page, "Settings");
    assert_eq!(saved[0].settings_page, Some(Page::Updates));
    assert_eq!(
        saved[1].settings_page,
        Some(Page::Module(sample::READER.into()))
    );
}

/// AI Model Routing's own page keeps its tab with its saved page, opens on
/// that tab once its module is listed, and does not keep the open task.
#[test]
fn routing_own_page_keeps_its_tab() {
    let folder = TestFolder::new("routing-tab");
    let routing = alfonso_core::wire::Op::RoutingSettingsPage.module();
    let mut record = record_on("Settings", Some(&format!("module:{routing}")));
    record.settings_tab = Some(Tab::Plans);
    let mut rt = start_from(&folder.0, vec![record]);
    rt.update(|s, _| {
        stand_in_reads(s);
        let mut modules = sample::roster();
        let mut row = modules.modules[0].clone();
        row.module_id = routing.to_owned();
        row.gated = true;
        modules.modules.push(row);
        s.data.settings.modules = Some(Ok(modules));
    });
    settle(&mut rt, 4);
    assert_eq!(page_in(&rt, FIRST), Page::Module(routing.into()));
    assert_eq!(views(&rt.state, FIRST).routing_tab(), Tab::Plans);
    assert_eq!(
        crate::panes::settings::views(&rt.state, FIRST).routing.task,
        None,
        "no open task is restored with the tab"
    );
    assert!(!restoring(&rt, FIRST));

    // Moving to another tab in this window is what a later save keeps.
    rt.update(|s, tx| {
        let pane = settings_pane(s, tx.window_key()).unwrap();
        crate::panes::settings::routing_page::go_to(
            s,
            s.windows.id_of(tx.window_key()),
            pane,
            alfonso_core::panes::settings::navigation::RoutingPlace::on(Tab::Simulation),
            tx,
        );
    });
    settle(&mut rt, 3);
    assert_eq!(views(&rt.state, FIRST).routing_tab(), Tab::Simulation);
    save_and_flush(&mut rt);
    assert_eq!(folder.records()[0].settings_tab, Some(Tab::Simulation));
}

/// Only macOS keeps Computer permissions, so on another system a window saved
/// on it opens on Appearance & input at once rather than waiting on Checking.
#[test]
fn computer_permissions_saved_on_a_system_without_it_opens_on_appearance() {
    let folder = TestFolder::new("permissions-not-macos");
    let mut rt = start_from(
        &folder.0,
        vec![record_on("Settings", Some("computer-permissions"))],
    );
    rt.update(|s, _| {
        stand_in_reads(s);
        s.data.permission_setup_reads.test_macos = Some(false);
    });
    rt.frame(0.);
    assert_eq!(page_in(&rt, FIRST), Page::Appearance);
    assert_eq!(shown_page(&rt.state, FIRST), &Page::Appearance);
    assert!(appearance_drawn(&rt));
    assert!(!restoring(&rt, FIRST));
}

/// On a Mac, Computer permissions is held unconfirmed until the permission
/// read answers: kept when something needs a permission, Appearance & input
/// when nothing does.
#[test]
fn computer_permissions_saved_opens_once_listed_or_falls_back_when_not() {
    let kept_folder = TestFolder::new("permissions-listed");
    let mut rt = start_from(
        &kept_folder.0,
        vec![record_on("Settings", Some("computer-permissions"))],
    );
    rt.update(|s, _| {
        stand_in_reads(s);
        let reads = &mut s.data.permission_setup_reads;
        reads.test_macos = Some(true);
        reads.test_epoch = Some(1);
    });
    settle(&mut rt, 4);
    assert_eq!(page_in(&rt, FIRST), Page::ComputerPermissions);
    assert!(restoring(&rt, FIRST));
    assert!(
        !appearance_drawn(&rt),
        "no Appearance while permissions load"
    );

    rt.update(|s, _| {
        s.data
            .permission_setup
            .hold(Ok(crate::source::permission_setup::tests::listed()), 27);
    });
    settle(&mut rt, 3);
    assert_eq!(page_in(&rt, FIRST), Page::ComputerPermissions);
    assert!(!restoring(&rt, FIRST));
    assert_eq!(shown_page(&rt.state, FIRST), &Page::ComputerPermissions);
    save_and_flush(&mut rt);
    assert_eq!(
        kept_folder.records()[0].settings_page,
        Some(Page::ComputerPermissions)
    );
    drop(rt);

    let gone_folder = TestFolder::new("permissions-none-needed");
    let mut gone = start_from(
        &gone_folder.0,
        vec![record_on("Settings", Some("computer-permissions"))],
    );
    gone.update(|s, _| {
        stand_in_reads(s);
        let reads = &mut s.data.permission_setup_reads;
        reads.test_macos = Some(true);
        reads.test_epoch = Some(1);
    });
    settle(&mut gone, 3);
    assert!(restoring(&gone, FIRST));
    gone.update(|s, _| s.data.permission_setup.hold(Err(Gone::Empty), 27));
    settle(&mut gone, 3);
    assert_eq!(page_in(&gone, FIRST), Page::Appearance);
    assert!(appearance_drawn(&gone));
    assert!(!restoring(&gone, FIRST));
}

fn approval_status() -> alfonso_core::wire::settings::approval::ApprovalStatus {
    let value: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-stamp-v1/status-unstamped.json"
    ))
    .unwrap();
    decode_approval(&serde_json::to_vec(&value["reply"]).unwrap()).unwrap()
}

/// The last read serial the Settings protection driver has asked for.
fn approval_read_serial(rt: &Runtime<App>) -> u64 {
    rt.state
        .settings_approval
        .calls
        .as_ref()
        .unwrap()
        .iter()
        .rev()
        .find_map(|call| match call {
            alfonso_core::panes::settings::approval::Request::Read { serial } => Some(*serial),
            _ => None,
        })
        .expect("Settings protection has been asked to read")
}

/// Settings protection, saved on its page: stays on its page until the
/// service answers whether protection is served, then stays there if served
/// and goes to Appearance & input if not.
#[test]
fn approval_saved_opens_once_served_and_falls_back_when_not_served() {
    let folder = TestFolder::new("approval-served");
    let mut rt = start_from(&folder.0, vec![record_on("Settings", Some("approval"))]);
    rt.update(|s, _| stand_in_reads(s));
    settle(&mut rt, 4);
    assert_eq!(page_in(&rt, FIRST), Page::Approval);
    assert!(restoring(&rt, FIRST));
    assert!(!appearance_drawn(&rt));
    let serial = approval_read_serial(&rt);

    rt.update(|s, _| {
        crate::source::settings_approval::take_read(
            &mut s.data,
            serial,
            ApprovalRead {
                served: Served::Yes,
                status: Ok(approval_status()),
                prompt: None,
                can_turn_on: true,
            },
        );
    });
    settle(&mut rt, 4);
    assert_eq!(page_in(&rt, FIRST), Page::Approval);
    assert_eq!(shown_page(&rt.state, FIRST), &Page::Approval);
    assert!(!restoring(&rt, FIRST));
    assert!(words_drawn(&rt, approval_rules::OFF_ABOUT));
    save_and_flush(&mut rt);
    assert_eq!(folder.records()[0].settings_page, Some(Page::Approval));
    drop(rt);

    let not_served = TestFolder::new("approval-not-served");
    let mut rt = start_from(&not_served.0, vec![record_on("Settings", Some("approval"))]);
    rt.update(|s, _| stand_in_reads(s));
    settle(&mut rt, 4);
    assert_eq!(page_in(&rt, FIRST), Page::Approval);
    assert!(restoring(&rt, FIRST));
    let serial = approval_read_serial(&rt);
    rt.update(|s, _| {
        crate::source::settings_approval::take_read(
            &mut s.data,
            serial,
            ApprovalRead {
                served: Served::No,
                status: Err("not served".into()),
                prompt: None,
                can_turn_on: false,
            },
        );
    });
    settle(&mut rt, 4);
    assert_eq!(page_in(&rt, FIRST), Page::Appearance);
    assert_eq!(shown_page(&rt.state, FIRST), &Page::Appearance);
    assert!(appearance_drawn(&rt));
    assert!(!restoring(&rt, FIRST));
}

#[test]
fn about_opens_from_the_saved_licenses_name() {
    let folder = TestFolder::new("about");
    let mut rt = start_from(&folder.0, vec![record_on("Settings", Some("licenses"))]);
    rt.update(|s, _| {
        stand_in_reads(s);
        s.panes.settings.licenses = crate::panes::settings::licenses_page::Held::sample(Some(
            Licenses::parse(crate::panes::settings::scenes::licenses::SMALL).unwrap(),
        ));
    });
    super::edits::wait_for(&mut rt, |rt| heading_drawn(rt, "About"));
    assert_eq!(page_in(&rt, FIRST), Page::Licenses);
    assert_eq!(
        rules::saved_page::page_name(&page_in(&rt, FIRST)),
        "licenses"
    );
}

/// A project's Licenses page opens again when the licenses file holds that
/// project, and opens Appearance & input when it doesn't.
#[test]
fn a_license_project_page_restores_when_listed_and_falls_back_when_gone() {
    let licenses = Licenses::parse(crate::panes::settings::scenes::licenses::SMALL).unwrap();
    let project = licenses
        .projects()
        .first()
        .expect("the sample has projects");
    let kept_page = project.page();

    let folder = TestFolder::new("license-kept");
    let mut rt = start_from(
        &folder.0,
        vec![WindowRecord {
            page: "Settings".into(),
            settings_page: Some(kept_page.clone()),
            ..WindowRecord::default()
        }],
    );
    rt.update(move |s, _| {
        stand_in_reads(s);
        s.panes.settings.licenses =
            crate::panes::settings::licenses_page::Held::sample(Some(licenses));
    });
    settle(&mut rt, 3);
    assert_eq!(page_in(&rt, FIRST), kept_page);
    assert!(!restoring(&rt, FIRST));
    if let Page::License { name, .. } = &kept_page {
        assert!(heading_drawn(&rt, name), "the project's page is drawn");
    }
    drop(rt);

    let gone = Page::License {
        name: "no-such-project".into(),
        version: "0.0.1".into(),
    };
    let gone_folder = TestFolder::new("license-gone");
    let mut gone_rt = start_from(
        &gone_folder.0,
        vec![WindowRecord {
            page: "Settings".into(),
            settings_page: Some(gone),
            ..WindowRecord::default()
        }],
    );
    gone_rt.update(|s, _| {
        stand_in_reads(s);
        s.panes.settings.licenses = crate::panes::settings::licenses_page::Held::sample(Some(
            Licenses::parse(crate::panes::settings::scenes::licenses::SMALL).unwrap(),
        ));
    });
    settle(&mut gone_rt, 3);
    assert_eq!(page_in(&gone_rt, FIRST), Page::Appearance);
    assert!(appearance_drawn(&gone_rt));
    assert!(!restoring(&gone_rt, FIRST));
}

/// A restored Settings window remembers only its page: a search, a picked
/// row and routing's open task are never written to its record.
#[test]
fn nothing_but_the_settings_page_and_routing_tab_is_saved() {
    let folder = TestFolder::new("only-page");
    let mut rt = start_from(&folder.0, vec![record_on("Settings", Some("updates"))]);
    rt.update(|s, _| {
        stand_in_reads(s);
        install_updates_source(s);
    });
    settle(&mut rt, 3);
    rt.update(|s, tx| {
        let own = views_mut(s, tx.window_key());
        own.search = "account".into();
        own.anchor = Some(alfonso_core::panes::settings::navigation::Anchor {
            module: "aft".into(),
            path: "/remote_exec".into(),
        });
    });
    settle(&mut rt, 2);
    save_and_flush(&mut rt);
    let text = serde_json::to_string(&folder.records()[0]).unwrap();
    assert!(!text.contains("account"), "{text}");
    assert!(!text.contains("remote_exec"), "{text}");
    assert_eq!(folder.records()[0].settings_page, Some(Page::Updates));
    assert_eq!(folder.records()[0].settings_tab, None);
}
