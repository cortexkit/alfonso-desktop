//! Exercise the public entry point with the library built outside `cfg(test)`.
//! An empty fleet after a successful read means there are no Fonsos.
//! Before that read finishes, another computer might still have one.

use alfonso_core::model::Source;
use alfonso_core::panes::start::{Others, Page, page};
use alfonso_core::wire::Link;
use alfonso_core::wire::fleet::{Fleet, IdentityUpdate};

#[test]
fn a_new_install_shows_the_welcome_page_only_after_the_fleet_answers() {
    let show = |fleet: &Fleet, others| {
        page(
            Source::Live,
            &Link::Connected {
                modules: 25,
                ready: 25,
            },
            fleet,
            others,
            |_| None,
            None,
        )
    };
    let mut fleet = Fleet::default();
    assert_eq!(show(&fleet, Others::Answer), None);
    fleet.apply(IdentityUpdate::Listed(Vec::new()));
    assert_eq!(show(&fleet, Others::Unread), None);
    assert_eq!(show(&fleet, Others::Silent), None);
    assert_eq!(show(&fleet, Others::Answer), Some(Page::Welcome));
    fleet.apply(IdentityUpdate::Failed("No connection".into()));
    assert_eq!(show(&fleet, Others::Answer), None);
}
