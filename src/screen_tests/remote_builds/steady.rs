use super::*;

use alfonso_core::wire::health::ModuleNames;
use subc_client_rs::{CatalogList, ConnectionState};

fn catalog(include_motor: bool) -> ModuleNames {
    let row = |module_id, display_name, icon: Option<&str>| {
        json!({
            "module_id": module_id, "display_name": display_name, "ready": true,
            "icon": icon, "module_version": "0.1.0", "roles": [], "control_ops": []
        })
    };
    let mut modules = vec![
        row(AFT, "AFT", None),
        row(TWIN, TITLE, None),
        row(PREFRONTAL, "Prefrontal", None),
    ];
    if include_motor {
        modules.push(row(MOTOR, "Remote Builds on servers", Some("server-cog")));
    }
    let list: CatalogList = serde_json::from_value(
        json!({"op": "catalog.list", "generation": 3, "modules": modules, "subc_ops": []}),
    )
    .unwrap();
    ModuleNames::from_catalog(&list)
}

type Row = (String, Option<String>, [f32; 4]);

fn rows(rt: &Runtime<App>) -> Vec<Row> {
    let prefix = format!("settings-nav-{}-", pane(rt));
    let icon = format!("settings-module-icon-{}-", pane(rt));
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| {
            let key = element.key?;
            (key.starts_with(&prefix) || key.starts_with(&icon)).then_some((
                key,
                element.label,
                element.rect,
            ))
        })
        .collect()
}

#[track_caller]
fn still(rt: &mut Runtime<App>, before: &[Row], step: &str) {
    for frame in 1..=3 {
        rt.frame(0.);
        assert_eq!(rows(rt), before, "{step}, frame {frame}");
        assert_eq!(own_page(rt), Page::Updates);
    }
}

#[test]
fn every_frame_of_an_update_keeps_the_settings_list_in_place() {
    let mut rt = fleet(Page::Updates);
    rt.update(|s, _| {
        *s.data.updates = crate::panes::settings::UpdatesSource::desktop(
            crate::instance::Run::classify(false, false, false, false, false),
        );
        s.data.apply_module_names(catalog(true));
    });
    let watch = grant(&mut rt);
    let before = rows(&rt);
    assert!(in_list(&rt, MOTOR) && in_list(&rt, PREFRONTAL));
    assert!(
        before
            .iter()
            .any(|(_, title, _)| title.as_deref() == Some("Remote Builds on servers"))
    );
    let account = rt.state.data.remote_builds.account_revision();

    let mut now = START;
    for round in 0..12 {
        rt.update(|s, _| watch.end(&mut s.data));
        still(&mut rt, &before, "listing suspended");
        assert_eq!(proof(&rt), None);

        if round == 2 {
            rt.update(|s, _| s.data.apply_module_names(catalog(false)));
            still(&mut rt, &before, "Motor absent from the module catalog");
        }
        if round == 5 {
            rt.update(|s, _| {
                crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped)
            });
            still(&mut rt, &before, "daemon disconnected");
            rt.update(|s, _| {
                crate::source::connection::connection_changed(
                    &mut s.data,
                    ConnectionState::Restored { epoch: 2 },
                )
            });
            still(&mut rt, &before, "daemon reconnected");
        }
        rt.update(|s, _| {
            watch.relist(&mut s.data);
            s.data.apply_module_names(catalog(true));
        });
        still(&mut rt, &before, "new listing, status still unanswered");
        assert_eq!(proof(&rt), None);
        now += 1;
        clock(&rt).set(now);
        rt.update(|s, _| assert!(offline::answer(&mut s.data, &positive(ACCOUNT, now))));
        still(&mut rt, &before, "status answered");
        assert!(proof(&rt).is_some());
        assert_eq!(rt.state.data.remote_builds.account_revision(), account);
    }

    now += VALID;
    clock(&rt).set(now);
    still(&mut rt, &before, "expired status");
    assert_eq!(proof(&rt), None);
    rt.update(|s, _| assert!(offline::answer(&mut s.data, b"{}")));
    still(&mut rt, &before, "failed status read");
    assert_eq!(proof(&rt), None);

    deny(&mut rt, &watch);
    assert!(!in_list(&rt, MOTOR) && !in_list(&rt, PREFRONTAL));
}

fn start_with(rt: &mut Runtime<App>, warm: bool) -> Instant {
    use crate::state::saved_files::{SettingsList, SettingsListModule};

    let start = Instant::now();
    rt.update(|s, _| {
        let kept = warm.then(|| {
            SettingsList::new(
                [
                    (AFT, "AFT"),
                    (PREFRONTAL, "Prefrontal"),
                    (MOTOR, TITLE),
                    (TWIN, TITLE),
                ]
                .into_iter()
                .map(|(id, title)| SettingsListModule {
                    id: id.into(),
                    title: title.into(),
                    icon: None,
                })
                .collect(),
                alfonso_core::panes::settings::Listed {
                    updates: true,
                    computer_permissions: true,
                    approval: true,
                },
                true,
                Some("a".repeat(64)),
            )
        });
        s.data.settings.modules = None;
        s.data.settings.schemas.clear();
        s.settings_reads.now = Some(start);
        Driver::start_listing(&mut s.data, kept.as_ref());
    });
    start
}

#[test]
fn settings_start_with_saved_rows_from_the_first_picture() {
    for order in [
        [AFT, MOTOR, TWIN, PREFRONTAL],
        [TWIN, PREFRONTAL, AFT, MOTOR],
    ] {
        let mut rt = fleet(Page::Updates);
        let start = start_with(&mut rt, true);
        rt.frame(0.);
        let before = rows(&rt);
        assert!(in_list(&rt, MOTOR) && in_list(&rt, PREFRONTAL));
        for page in ["computer-permissions", "updates", "approval", "import049"] {
            let key = format!("settings-nav-{}-{page}", pane(&rt));
            assert!(before.iter().any(|(row, _, _)| *row == key), "{page}");
        }
        assert!(!shows(&rt, alfonso_core::panes::settings::MODULES_READING));
        rt.update(|s, _| {
            assert_eq!(Driver::remote_builds_proof_for_press(s), None);
            crate::source::settings_reads::take_modules(&mut s.data, roster());
        });
        still(&mut rt, &before, "settings roster arrived");
        for (index, module) in order.into_iter().enumerate() {
            rt.update(|s, _| {
                s.settings_reads.now = Some(start + Duration::from_millis(450 * index as u64));
                install(s, module, properties(module));
            });
            still(&mut rt, &before, module);
        }
        let _watch = observe(&mut rt);
        still(&mut rt, &before, "status pending");
        rt.update(|s, _| assert!(offline::answer(&mut s.data, &positive(ACCOUNT, START))));
        still(&mut rt, &before, "status answered");
        assert!(proof(&rt).is_some());
    }
}

#[test]
fn settings_start_without_saved_rows_admits_only_answered_schemas() {
    let mut rt = fleet(Page::Updates);
    let start = start_with(&mut rt, false);
    rt.frame(0.);
    assert!(shows(&rt, alfonso_core::panes::settings::MODULES_READING));
    rt.update(|s, _| crate::source::settings_reads::take_modules(&mut s.data, roster()));
    settle(&mut rt, 3);
    assert!(!in_list(&rt, TWIN));
    rt.update(|s, _| install(s, AFT, properties(AFT)));
    settle(&mut rt, 3);
    assert!(!in_list(&rt, AFT));
    rt.update(|s, _| s.settings_reads.now = Some(start + Duration::from_secs(1)));
    settle(&mut rt, 3);
    assert!(in_list(&rt, AFT));
    assert!(!in_list(&rt, TWIN));
    assert!(!shows(&rt, alfonso_core::panes::settings::MODULES_READING));

    rt.update(|s, _| install(s, TWIN, properties(TWIN)));
    wait_for(&mut rt, |rt| in_list(rt, TWIN));
    rt.update(|s, _| install(s, AFT, json!({})));
    wait_for(&mut rt, |rt| !in_list(rt, AFT));

    let new = "new-settings-module";
    let mut later = roster();
    let mut module = later.modules.first().unwrap().clone();
    module.module_id = new.into();
    module.display_name = Some("New Settings module".into());
    later.modules.push(module);
    rt.update(|s, _| crate::source::settings_reads::take_modules(&mut s.data, later));
    settle(&mut rt, 3);
    assert!(!in_list(&rt, new));
    rt.update(|s, _| install(s, new, properties(TWIN)));
    wait_for(&mut rt, |rt| in_list(rt, new));
}
