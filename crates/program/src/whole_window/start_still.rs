//! Compare what a person can see on successive frames as opening reads arrive.

use std::collections::{BTreeMap, BTreeSet};

use alfonso_desktop::state::{App, FIRST};
use alfonso_desktop::test_support::{
    rect_of,
    startup::{self, Place, Reply},
};
use rune::Runtime;

mod keyboard;
mod picture;
mod pictures;
mod reveal;
use picture::{Finding, Picture};

#[derive(Clone, Copy, Debug)]
enum Order {
    AsAsked,
    Reversed,
    NamesLast,
    Missing,
    Prompt,
    Quick,
    Late,
}

impl Order {
    const ALL: [Self; 4] = [
        Self::AsAsked,
        Self::Reversed,
        Self::NamesLast,
        Self::Missing,
    ];

    fn schedule(self, mut replies: Vec<&Reply>) -> Vec<(u32, &Reply)> {
        match self {
            Self::AsAsked | Self::Prompt | Self::Quick | Self::Late => {}
            Self::Reversed => replies.reverse(),
            Self::NamesLast => replies.sort_by_key(|r| r.names),
            Self::Missing => {
                if let Some(last) = replies.iter().rposition(|r| !r.prefetch) {
                    replies.remove(last);
                } else {
                    replies.pop();
                }
            }
        }
        let last = replies.len().saturating_sub(1);
        replies
            .into_iter()
            .enumerate()
            .map(|(i, reply)| {
                let at = match self {
                    Self::Quick => 20 + i as u32 * 20,
                    Self::Prompt => 35 + i as u32 * 65,
                    Self::Late if i == last => 1065,
                    _ if i == last => 925,
                    _ => 35 + i as u32 * 65,
                };
                (at, reply)
            })
            .collect()
    }
}

type Findings = BTreeMap<Finding, Witness>;

#[derive(Debug)]
struct Witness {
    warm: bool,
    order: Order,
    ms: u32,
    reply: &'static str,
    changed: usize,
}

fn observe(rt: &Runtime<App>, before: &mut Picture, at: Witness, found: &mut Findings) -> bool {
    let after = picture::take(rt);
    let delta = picture::compare(before, &after);
    let changed = delta.changed;
    for finding in delta.findings {
        found
            .entry(finding)
            .or_insert_with(|| Witness { changed, ..at });
    }
    *before = after;
    changed != 0
}

fn looks_like_a_result(words: &str) -> bool {
    let words = words.to_lowercase().replace('\'', "’");
    [
        "no ",
        "nothing ",
        "up to date",
        "couldn’t ",
        "can’t read ",
        "not available",
        "unavailable",
        "failed to ",
    ]
    .iter()
    .any(|start| words.starts_with(start))
}

fn click_place(rt: &mut Runtime<App>, place: &Place) {
    let tab = format!("view-{}", place.view);
    let at = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && (e.key.as_deref() == Some(&format!("place-{}", place.name))
                    || e.key.as_deref() == Some(&format!("place-{}", place.view)))
                && e.visible[2] > 0.
                && e.visible[3] > 0.
        })
        .map(|e| e.rect)
        .or_else(|| {
            (place.view == "Settings")
                .then(|| rect_of(rt, "open-settings"))
                .flatten()
        })
        .or_else(|| rect_of(rt, &tab))
        .unwrap_or_else(|| panic!("{} is not on the rail or in the tabs", place.name));
    click(rt, at);
}

fn click(rt: &mut Runtime<App>, at: [f32; 4]) {
    // Keep the frame after release for the observer. The pointer can be over
    // the rail while it is pressed, but not over the page under observation.
    let [x, y, w, h] = at;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

fn replay(
    place: &Place,
    warm: bool,
    order: Order,
    verify_reuse: bool,
    found: &mut Findings,
    mut capture: impl FnMut(&mut Runtime<App>, u32),
) {
    let mut donor = startup::recorded(place.scene);
    let mut rt = startup::window();
    if verify_reuse {
        rt.verify_memos(rune::memo::MemoVerifyMode::STRICT);
    }
    rt.update(|s, _| {
        startup::prepare(s, place, &donor, warm);
        if verify_reuse && warm && place.fonso.is_none() {
            s.show_view_keyed("Focus");
        }
        if verify_reuse && place.view == "Settings" {
            startup::settings_link(s);
            if place.settings == Some("setup") {
                startup::setup_reading(s);
            }
        }
    });
    let mut replies = Vec::new();
    for reply in place.replies {
        if warm && reply.prefetch {
            startup::arrive(&mut rt, |s| (reply.apply)(s, &mut donor));
        } else {
            replies.push(reply);
        }
    }
    if warm {
        rt.frame(0.);
        rt.frame(2.1);
        click_place(&mut rt, place);
        if let Some(tab) = place.analytics {
            let at = rt
                .elements()
                .into_iter()
                .find(|e| e.role == "tab" && e.label.as_deref() == Some(tab.label()) && !e.exiting)
                .unwrap_or_else(|| panic!("{} is not in the tab strip", tab.label()))
                .rect;
            click(&mut rt, at);
        }
        if let Some(entry) = place.settings {
            let key = format!("settings-nav-1-{entry}");
            let at = rect_of(&rt, &key).unwrap_or_else(|| panic!("{key} is not in Settings"));
            click(&mut rt, at);
        }
        if matches!(place.fonso, Some(startup::Fonso::Details)) {
            let at = rect_of(&rt, "alfonso-details-head-2").expect("the Fonso's details button");
            click(&mut rt, at);
        }
    } else {
        rt.update(|s, tx| {
            s.show_view_keyed(place.view);
            if let Some(tab) = place.analytics {
                s.data.analytics.tab = tab;
            }
            if let Some(entry) = place.settings {
                startup::open_settings(s, entry, tx);
            }
            if matches!(place.fonso, Some(startup::Fonso::Details)) {
                startup::open_details(s, tx);
            }
        });
        rt.frame(0.);
    }
    let shown = rt.state.view_of(FIRST);
    assert_eq!(
        shown.id,
        alfonso_desktop::views::place_key(place.view),
        "{} opened",
        place.name
    );
    if let Some(tab) = place.analytics {
        assert_eq!(rt.state.data.analytics.tab, tab, "{} opened", place.name);
    }
    if let Some(entry) = place.settings {
        assert!(
            startup::shows_settings(&rt.state, entry),
            "{} opened",
            place.name
        );
    }
    if matches!(place.fonso, Some(startup::Fonso::Details)) {
        assert!(startup::shows_details(&rt.state), "{} opened", place.name);
    }
    let mut before = picture::take(&rt);
    assert!(!before.is_empty(), "{} drew no page", place.name);
    capture(&mut rt, 0);
    if !warm || !place.replies.iter().any(|r| r.prefetch) {
        for item in before
            .iter()
            .filter(|item| looks_like_a_result(&item.words))
        {
            found
                .entry(Finding {
                    kind: 'c',
                    what: picture::describe(item),
                })
                .or_insert(Witness {
                    warm,
                    order,
                    ms: 0,
                    reply: "before the opening replies",
                    changed: 1,
                });
        }
    }

    let mut moments = 0;
    let mut last_change = 0;
    let mut since = 0;
    let mut cause = "opening";
    let schedule = order.schedule(replies);
    let mut schedule = schedule.into_iter().peekable();
    // Sample every frame the test asks Rune to draw, including those between
    // replies and beyond the last release. Use its clock, not wall-clock sleep.
    for ms in (20..=1200).step_by(20).chain([1220]) {
        if schedule.peek().is_some_and(|(at, _)| *at <= ms) {
            let (at, reply) = schedule.next().unwrap();
            rt.frame(f64::from(at - since) / 1000.);
            capture(&mut rt, at);
            if observe(
                &rt,
                &mut before,
                Witness {
                    warm,
                    order,
                    ms: at,
                    reply: cause,
                    changed: 0,
                },
                found,
            ) {
                moments += 1;
                last_change = at;
            }
            since = at;
            cause = reply.name;
            startup::arrive(&mut rt, |s| (reply.apply)(s, &mut donor));
            rt.frame(0.);
            if observe(
                &rt,
                &mut before,
                Witness {
                    warm,
                    order,
                    ms: at,
                    reply: cause,
                    changed: 0,
                },
                found,
            ) {
                moments += 1;
                last_change = at;
            }
            capture(&mut rt, at);
        }
        rt.frame(f64::from(ms - since) / 1000.);
        capture(&mut rt, ms);
        since = ms;
        if observe(
            &rt,
            &mut before,
            Witness {
                warm,
                order,
                ms,
                reply: cause,
                changed: 0,
            },
            found,
        ) {
            moments += 1;
            last_change = ms;
        }
    }
    assert!(
        schedule.next().is_none(),
        "{} didn't take all scheduled replies",
        place.name
    );
    assert!(
        last_change <= 1100,
        "{} did not reach a steady picture",
        place.name
    );
    if moments > 1 {
        found
            .entry(Finding {
                kind: 'd',
                what: format!("{moments} separate changes"),
            })
            .or_insert(Witness {
                warm,
                order,
                ms: last_change,
                reply: cause,
                changed: moments,
            });
    }
}

fn test_place(place: &Place) {
    super::set_areas();
    let mut found = Findings::new();
    for warm in [false, true] {
        for order in Order::ALL {
            replay(place, warm, order, false, &mut found, |_, _| {});
        }
    }
    let prefix = format!("{}\t", place.name);
    let expected: BTreeSet<_> = include_str!("start_still/exceptions.tsv")
        .lines()
        .filter_map(|line| line.strip_prefix(&prefix))
        .map(|line| line.split_once("\t# ").map_or(line, |(finding, _)| finding))
        .map(str::to_owned)
        .collect();
    let actual: BTreeSet<_> = found
        .keys()
        .map(|f| format!("{}\t{}", f.kind, f.what))
        .collect();
    for (finding, at) in &found {
        println!(
            "START_STILL\t{}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{}",
            place.name,
            finding.kind,
            finding.what,
            if at.warm { "rail" } else { "start" },
            at.order,
            at.ms,
            at.reply,
            at.changed
        );
    }
    let unexpected: Vec<_> = actual.difference(&expected).collect();
    let gone: Vec<_> = expected.difference(&actual).collect();
    assert!(
        unexpected.is_empty() && gone.is_empty(),
        "{}\nnew: {unexpected:#?}\nremove: {gone:#?}",
        place.name
    );
}

macro_rules! probes {
    ($($test:ident: $place:ident),+ $(,)?) => {$(
        #[test]
        fn $test() {
            test_place(&startup::places::$place);
        }
    )+};
}

probes! {
    computers: COMPUTERS,
    backup: BACKUP,
    memories: MEMORIES,
    details_about: DETAILS,
}
