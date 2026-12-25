//! A row's tile showing its website's own icon, read from the app's cache.

use alfonso_core::site_icons::body::Format;
use alfonso_core::site_icons::record::{Outcome, Record};

use super::*;
use crate::source::site_icons::icon_png;
use crate::source::site_icons::tests::{Folder, StandIn, Websites, knows, saved as held};

const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="4" fill="#e63"/></svg>"##;

fn site_icon(rt: &Runtime<App>, name: &str) -> bool {
    let end = format!("-site-icon-{name}");
    rt.elements().iter().any(|element| {
        !element.exiting
            && element
                .key
                .as_deref()
                .is_some_and(|key| key.ends_with(&end))
    })
}

/// Both sample rows name `x.test`: the API key as its host, the site login
/// as its origin. With that website's icon saved, each draws it in place of
/// the key or the globe; with none saved, neither does.
#[test]
fn a_secrets_row_draws_its_websites_saved_icon() {
    for saved in [false, true] {
        let folder = Folder::new(&format!("secrets-row-{saved}"));
        if saved {
            let png = icon_png(Format::Svg, SVG).unwrap();
            let record = Record {
                fetched_at_ms: 1_700_000_000_000,
                outcome: Outcome::Found,
            };
            folder.save("x.test", record, Some(&png));
        }
        let mut rt = place((1250., 960.));
        // A window that only reads the cache, on a runtime of the test's
        // own; the stand-in websites are never asked.
        let stand_in = StandIn::new(&folder, Websites::default().tools(), false);
        let watch = stand_in.watch();
        rt.update(move |s, _| Shown::quiet(&mut s.data.site_icons).stand_in = Some(stand_in));
        open_secrets(&mut rt, HOME);
        reply(&mut rt, "secret.list", LIST);
        wait(&mut rt, "the rows appear", |rt| {
            has_words(rt, "desktop-key") && has_words(rt, "desktop-login")
        });
        // Both rows name x.test; a poll after their draw starts its one
        // turn, which reads the cache on another thread.
        wait(&mut rt, "the rows ask for x.test", |rt| {
            knows(&rt.state, "x.test")
        });
        watch.until_ended("x.test", 1);
        // The next frame's poll takes what the turn handed back.
        rt.frame(1. / 60.);
        assert_eq!(held(&rt.state, "x.test"), saved);
        if saved {
            wait(&mut rt, "both rows draw the saved icon", |rt| {
                site_icon(rt, "desktop-key") && site_icon(rt, "desktop-login")
            });
        } else {
            rt.frame(1. / 60.);
            assert!(!site_icon(&rt, "desktop-key") && !site_icon(&rt, "desktop-login"));
        }
    }
}
