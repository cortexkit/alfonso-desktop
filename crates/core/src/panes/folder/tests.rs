use super::*;

fn entry(name: &str, kind: Kind) -> Entry {
    Entry {
        name: name.into(),
        size: (kind == Kind::File).then_some(8),
        kind,
        modified_ms: 0,
    }
}

fn listing(entries: Vec<Entry>) -> Listing {
    Listing {
        path: "/canonical/folder".into(),
        total: entries.len(),
        entries,
        truncated: false,
    }
}

#[test]
fn folder_view_never_climbs_above_the_linked_root() {
    let mut view = View::new("/agent/shared/folder");
    view.land(Ok(listing(vec![entry("work", Kind::Folder)])));
    assert_eq!(
        view.back(WIDTH),
        Back::Nowhere,
        "Left cannot leave the linked root"
    );
    assert!(!hints(&view, WIDTH).iter().any(|(_, words)| *words == "Up"));
    assert_eq!(view.open(0), Some(Open::Folder));
    assert_eq!(view.path(), "/agent/shared/folder/work");
    assert_eq!(view.back(WIDTH), Back::Parent);
    assert_eq!(view.path(), "/agent/shared/folder");
    assert_eq!(view.back(WIDTH), Back::Nowhere);
}

#[test]
fn folder_view_picks_only_an_exact_readme_file_case_insensitively() {
    let mut view = View::new("/agent/shared");
    view.land(Ok(listing(vec![
        entry("README.md", Kind::Folder),
        entry("README.md.bak", Kind::File),
    ])));
    assert_eq!(view.picked(), None);
    view.land(Ok(listing(vec![entry("Readme.MD", Kind::File)])));
    assert_eq!(view.picked(), Some("/agent/shared/Readme.MD"));
    assert_eq!(view.cursor(), Some(0));
}

#[test]
fn folder_view_remembers_the_row_name_when_a_parent_is_read_again() {
    let mut view = View::new("/agent/shared");
    view.land(Ok(listing(vec![
        entry("work", Kind::Folder),
        entry("README.md", Kind::File),
    ])));
    assert_eq!(view.open(0), Some(Open::Folder));
    assert_eq!(view.back(WIDTH), Back::Parent);
    assert!(view.waiting());
    view.land(Ok(listing(vec![
        entry("archive", Kind::Folder),
        entry("work", Kind::Folder),
        entry("README.md", Kind::File),
    ])));
    assert_eq!(
        view.cursor(),
        Some(1),
        "restore work, not its former index or README"
    );
}

#[test]
fn folder_view_narrow_left_returns_to_the_list_before_going_up() {
    let mut view = View::new("/agent/shared");
    view.land(Ok(listing(vec![entry("README.md", Kind::File)])));
    assert_eq!(
        view.columns(560.),
        Columns::List,
        "auto-picking README leaves the narrow list visible"
    );
    assert_eq!(view.columns(WIDTH), Columns::Both);
    assert_eq!(
        view.open(0),
        Some(Open::File("/agent/shared/README.md".into()))
    );
    assert_eq!(view.columns(560.), Columns::File);
    assert_eq!(
        view.back(560.),
        Back::List,
        "Left returns to the list, not the parent"
    );
    assert_eq!(view.columns(560.), Columns::List);
    assert_eq!(view.cursor(), Some(0));
}

#[test]
fn folder_view_truncated_counts_do_not_invent_a_breakdown() {
    let limited = Listing {
        truncated: true,
        total: 2341,
        ..listing(vec![entry("one.txt", Kind::File); 500])
    };
    assert_eq!(
        detail("/shots", Some(&limited)),
        "Folder · 2,341 entries · /shots"
    );
    assert_eq!(
        truncated(&limited).as_deref(),
        Some("Showing the first 500 of 2,341 entries.")
    );
    let whole = listing(vec![
        entry("dir", Kind::Folder),
        entry("one.txt", Kind::File),
    ]);
    assert_eq!(
        detail("/shots", Some(&whole)),
        "Folder · 1 folder, 1 file · /shots"
    );
    assert_eq!(truncated(&whole), None);
}
