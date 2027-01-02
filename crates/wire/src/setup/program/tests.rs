use super::*;
use crate::stack;

#[test]
fn the_app_is_looked_for_where_setup_installs_it() {
    let home = Some("/home/sam/");
    assert_eq!(
        app_places(System::MacOs, Some("/data"), Some("/Users/sam")),
        [
            "/Applications/Alfonso.app",
            "/Users/sam/Applications/Alfonso.app"
        ]
    );
    assert_eq!(
        app_places(System::Windows, Some(r"C:\Users\Sam\AppData\Local\"), None),
        [r"C:\Users\Sam\AppData\Local\Programs\Alfonso\Alfonso.exe"]
    );
    assert_eq!(
        app_places(System::Linux, None, home),
        ["/home/sam/.local/share/cortexkit/apps/alfonso-desktop/alfonso-desktop"]
    );
    assert_eq!(
        app_places(System::Linux, Some("/data/"), home),
        ["/data/cortexkit/apps/alfonso-desktop/alfonso-desktop"]
    );
    assert_eq!(
        app_places(System::MacOs, Some(""), None),
        ["/Applications/Alfonso.app"]
    );
    for system in [System::Windows, System::Linux] {
        assert!(app_places(system, Some(""), None).is_empty(), "{system:?}");
    }
}

#[test]
fn setup_is_offered_only_where_cortexkit_isnt_set_up() {
    // What the files can say: an installed `ck` or none, and its service's
    // file there, missing, or in no place that can be named.
    for service in [Some(true), Some(false), None] {
        assert_eq!(hint(stack::hint(false, service), false), Here::NotSetUp);
    }
    assert_eq!(hint(stack::hint(true, Some(false)), false), Here::NotSetUp);
    assert_eq!(hint(stack::hint(true, Some(true)), false), Here::Unknown);
}

#[test]
fn a_setup_program_in_the_regular_apps_folder_offers_nothing() {
    for installed in [Here::NotInstalled, Here::NotSetUp, Here::Unknown] {
        assert_eq!(hint(installed, true), Here::NotInstalled);
    }
    let root = std::env::temp_dir().join(format!("alfonso-stands-in-{}", std::process::id()));
    let app = root.join("Alfonso");
    let beside = root.join("Alfonso Setup");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&beside).unwrap();
    let real = |folder: &Path| folder.canonicalize().unwrap().join("alfonso-setup");
    assert!(stands_in(&real(&app), &app));
    // A folder whose name only starts the same is another folder.
    assert!(!stands_in(&real(&beside), &app));
    assert!(!stands_in(&real(&app), &root.join("missing")));
    // A link to the app's folder doesn't hide it.
    #[cfg(unix)]
    {
        let link = root.join("link");
        std::os::unix::fs::symlink(&app, &link).unwrap();
        assert!(stands_in(&real(&app), &link));
    }
    let _ = std::fs::remove_dir_all(&root);
}
