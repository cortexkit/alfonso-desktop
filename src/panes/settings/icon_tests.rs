use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::decode_modules;
use subc_client_rs::CatalogList;

use super::*;

fn catalog() -> CatalogList {
    serde_json::from_slice(include_bytes!(
        "../../../fixtures/catalog-icon-v1/catalog-list.reply.json"
    ))
    .unwrap()
}

fn module_window() -> (Runtime<App>, u64) {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        s.data.settings.modules = Some(Ok(decode_modules(br#"{
            "stamped": true,
            "modules": [
                {"module_id": "sample-notes", "display_name": "Sample Notes", "gated": false, "status": "adopted"},
                {"module_id": "sample-plain", "display_name": "Sample Plain", "gated": false, "status": "adopted"},
                {"module_id": "unknown-icon", "gated": false, "status": "adopted"},
                {"module_id": "unlisted", "gated": false, "status": "adopted"}
            ]
        }"#).unwrap()));
    });
    show(&mut rt);
    let pane = pane_id(&rt.state);
    wait_for_settings(&mut rt, |rt| {
        rect_of(rt, &nav_key(pane, &Page::Module("sample-notes".into()))).is_some()
    });
    (rt, pane)
}

fn glyph(rt: &Runtime<App>, pane: u64, module: &str, name: &str) -> Option<[f32; 4]> {
    rect_of(rt, &format!("settings-module-icon-{pane}-{module}-{name}"))
}

/// Until the catalog arrives a module has no mark beside its name, never a
/// made-up one; the catalog's icon shows once it does.
#[test]
fn settings_draws_the_catalog_icon_when_the_catalog_arrives() {
    let (mut rt, pane) = module_window();
    assert!(glyph(&rt, pane, "sample-notes", "box").is_none());
    assert!(glyph(&rt, pane, "sample-notes", "file-text").is_none());

    rt.update(|s, _| {
        s.data
            .apply_module_names(ModuleNames::from_catalog(&catalog()))
    });
    rt.frame(0.);
    let row = nav_key(pane, &Page::Module("sample-notes".into()));

    assert_eq!(
        glyph(&rt, pane, "sample-notes", "file-text").map(|[_, _, w, h]| [w, h]),
        Some([16., 16.]),
        "Settings must draw the file-text glyph declared by Sample Notes"
    );
    assert!(glyph(&rt, pane, "sample-notes", "box").is_none());
    let tab = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&row))
        .unwrap();
    // No second name is made from the module's id.
    assert_eq!(tab.label.as_deref(), Some("Sample Notes"));
}

/// The name a module has inside CortexKit, which the catalog declares, is
/// never shown or spoken beside the name the person reads.
#[test]
fn settings_leaves_out_the_internal_name_the_catalog_declares() {
    let (mut rt, pane) = module_window();
    let row = nav_key(pane, &Page::Module("sample-notes".into()));
    let spoken = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&row))
            .and_then(|e| e.label)
    };
    // Until the catalog declares a name, none is made from the id.
    assert_eq!(spoken(&rt).as_deref(), Some("Sample Notes"));
    assert!(!has(&rt, "Sample notes"));

    let catalog = serde_json::from_value(json!({
        "op": "catalog.list", "generation": 1,
        "modules": [
            {"module_id": "sample-notes", "module_name": "NOTES", "roles": [], "control_ops": []}
        ]
    }))
    .unwrap();
    rt.update(|s, _| {
        s.data
            .apply_module_names(ModuleNames::from_catalog(&catalog));
    });
    settle(&mut rt, 3);
    assert_eq!(spoken(&rt).as_deref(), Some("Sample Notes"));
    assert!(!has(&rt, "NOTES"));
    page(&mut rt, "sample-notes");
    wait_for_settings(&mut rt, |rt| {
        has(rt, "Sample Notes") && rect_of(rt, &format!("settings-head-{pane}")).is_some()
    });
    assert!(
        !has(&rt, "NOTES"),
        "the module's page doesn't show it either"
    );
}

/// A module whose catalog entry names no icon, names one this app doesn't
/// have, or isn't in the catalog at all, has no mark: never the same box
/// for every one of them.
#[test]
fn settings_draws_no_made_up_mark_for_missing_unknown_and_unlisted_icons() {
    let (mut rt, pane) = module_window();
    let mut catalog = catalog();
    catalog.modules.push(
        serde_json::from_value(json!({
            "module_id": "unknown-icon", "icon": "not-a-lucide-icon", "roles": [], "control_ops": []
        }))
        .unwrap(),
    );
    rt.update(|s, _| {
        s.data
            .apply_module_names(ModuleNames::from_catalog(&catalog))
    });
    rt.frame(0.);
    for module in ["sample-plain", "unknown-icon", "unlisted"] {
        assert!(
            rect_of(&rt, &nav_key(pane, &Page::Module(module.into()))).is_some(),
            "{module} is listed"
        );
        assert!(
            rt.elements().iter().all(|e| !e.key.as_deref().is_some_and(
                |key| key.starts_with(&format!("settings-module-icon-{pane}-{module}-"))
            )),
            "no mark for {module}"
        );
    }
    assert!(glyph(&rt, pane, "sample-notes", "file-text").is_some());
}
