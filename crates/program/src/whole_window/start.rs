//! The page for a person with no Fonso yet leads to the pages of areas.

use alfonso_desktop::gate::take_authorized;
use alfonso_desktop::state::FIRST;
use alfonso_desktop::test_support::{click, rect_of, settle};

use super::{show, window_of};

#[test]
fn the_link_to_backup_opens_its_page_and_sends_nothing() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| show(s, "start-connected"));
    settle(&mut rt, 4);
    take_authorized();
    let link = rect_of(&rt, "start-backup").expect("the link to Backup & Restore");
    click(&mut rt, link);
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.view_of(FIRST).template_name(),
        alfonso_core::panes::backup::TITLE
    );
    assert!(take_authorized().is_empty(), "nothing is sent");
}
