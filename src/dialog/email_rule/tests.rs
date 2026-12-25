//! The six email rule pictures at the three reference window sizes, each
//! measured for what a person can read: the dialog inside the window at its
//! width, every word in it and in an open menu whole (not clipped across, cut
//! short or wider than its box), the lines each sentence takes, what scrolls
//! below the body's fold, the room between the last line and the foot, and both
//! buttons whole inside the foot. The measures print as a table; run the test
//! with `--nocapture` to read it. Each picture is also compared, text by text
//! and in its measure, with what its reference picture shows. Then the dialog's
//! own presses: a picture's Allow sending does nothing, Cancel closes, and a
//! new computer clears the address that belonged to the old one.
//!
//! Then what binds a choice, an edit and a press to the dialog drawn: a menu
//! row or an edit made for an earlier dialog, an earlier list or another To
//! choice changes nothing. A live form is opened from the Permissions page in
//! its window and driven there, over the email offer's test rig: this computer
//! and the paired workshop are recorders standing in for their daemons, and the
//! rules module's stand-in takes a save's calls on this computer, so request
//! calls and the requests that reached a module are counted apart for each. A
//! pointer held on Allow sending while what it draws changes sends nothing, a
//! fresh press sends exactly the drawn rule once, and covering, closing or
//! losing the window, a Fonso moving or a new connection ends a press with
//! nothing sent. A confirmed save closes the form and gives the keyboard back
//! to Permissions; a refusal or a lost answer leaves its line, and the computer
//! and Fonso stay held until that computer's whole list is read again.
//!
//! Last, all of it from the keyboard: Tab through every picture, each menu
//! opened, walked, chosen in and put away, every way through the live form
//! saved, and every way out of it. The controls, and the small boxes that name
//! shortcut keys round the dialog, are checked to be the app's shared ones.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use alfonso_core::gate::Gate;
use alfonso_core::panes::email_rule::{self as rules, Field, Senders, ToPick};
use alfonso_core::wire::connection_rules::email::EmailRule;
use alfonso_core::wire::permissions::{self, EmailAccount};
use rune::runtime::ElementInfo;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::RouteTargetPin;
use tokio::sync::mpsc::UnboundedSender;

use super::{
    ALLOW, BODY_KEY, CANCEL, OUTCOME, Opening, SUMMARY, TYPED, WIDTH, field_key, find_mut, pick,
    top, typed_editor, window_closing,
};
use crate::dialog::{CLOSE_BUTTON, Dialog, FOOT, SURFACE};
use crate::holder::pane_key;
use crate::palette::{Palette, Theme};
use crate::panes::permissions::email_rule_scenes::SCENES;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::permission_reads::PermissionsAt;
use crate::source::permission_reads::email_offer::tests::{
    ADA, HERE, Rig, SENDERS, WATCH, WORKSHOP, WORKSHOP_BOX, bytes, computer, frame, place,
    republish_rules, rig, saves_of, sender, senders, stand_in_rules, workshop,
};
use crate::source::permission_reads::email_offer::{Answer, SaveState, StandIn};
use crate::source::reach::fake::Recorder;
use crate::state::App;
use crate::ui::KEY_CAP_ID;
use crate::views::Component;

/// The reference window sizes: the first is compact, the others regular.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

fn drawn(name: &str, size: (f32, f32)) -> Runtime<App> {
    let scene = SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    let mut rt = window_of(size);
    rt.update(move |s, _| scene(s));
    settle(&mut rt, 8);
    rt
}

fn live(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn find<'a>(elements: &'a [ElementInfo], key: &str) -> Option<&'a ElementInfo> {
    elements.iter().find(|e| e.key.as_deref() == Some(key))
}

fn right(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2]
}

fn bottom(rect: [f32; 4]) -> f32 {
    rect[1] + rect[3]
}

/// Whether `inner` lies inside `outer`, to within half a point.
fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && right(inner) <= right(outer) + 0.5
        && bottom(inner) <= bottom(outer) + 0.5
}

/// Whether the whole of `e` is in sight.
fn whole(e: &ElementInfo) -> bool {
    e.rect[2] > 0.
        && e.rect[3] > 0.
        && (e.visible[2] - e.rect[2]).abs() <= 0.5
        && (e.visible[3] - e.rect[3]).abs() <= 0.5
}

/// How many lines the words of `e` take, by their laid-out height.
fn lines(e: &ElementInfo) -> usize {
    match (e.text_size, e.text_style.as_ref()) {
        (Some([_, high]), Some(style)) if style.line_height > 0. => {
            (high / style.line_height).round() as usize
        }
        _ => 0,
    }
}

fn words(e: &ElementInfo) -> Option<&str> {
    e.text.as_deref().filter(|text| !text.trim().is_empty())
}

/// The words inside `area`, by element.
fn words_in<'a>(elements: &'a [ElementInfo], area: &ElementInfo) -> Vec<&'a ElementInfo> {
    let within = format!("{}/", area.path);
    elements
        .iter()
        .filter(|e| e.path.starts_with(&within) && e.rect[3] > 0. && words(e).is_some())
        .collect()
}

/// Words in sight inside `area` that a person can't read whole: clipped
/// across, cut short, wider than their box or out of the area across.
/// Words the body has scrolled out of sight are left to [`below_fold`].
fn cut_words(elements: &[ElementInfo], area: &ElementInfo) -> Vec<String> {
    let mut faults = Vec::new();
    for e in words_in(elements, area) {
        if e.visible[3] < e.rect[3] - 0.5 {
            continue;
        }
        let text = words(e).unwrap_or_default();
        if (e.visible[0] - e.rect[0]).abs() > 0.5 || (e.visible[2] - e.rect[2]).abs() > 0.5 {
            faults.push(format!(
                "{text:?} is clipped across: {:?} of {:?}",
                e.visible, e.rect
            ));
        }
        if e.text_cut {
            faults.push(format!("{text:?} is cut short"));
        }
        if let Some([wide, _]) = e.text_size
            && wide > e.rect[2] + 0.5
        {
            faults.push(format!("{text:?} is {wide} wide in {}", e.rect[2]));
        }
        if e.rect[0] < area.rect[0] - 0.5 || right(e.rect) > right(area.rect) + 0.5 {
            faults.push(format!(
                "{text:?} sticks out: {:?} in {:?}",
                e.rect, area.rect
            ));
        }
    }
    faults
}

/// The words inside `area` that the body has scrolled wholly or partly
/// out of sight.
fn below_fold(elements: &[ElementInfo], area: &ElementInfo) -> Vec<String> {
    words_in(elements, area)
        .into_iter()
        .filter(|e| e.visible[3] < e.rect[3] - 0.5)
        .map(|e| {
            let text = words(e).unwrap_or_default();
            text.chars().take(24).collect()
        })
        .collect()
}

/// The lines the first words in `area` that `matches` takes, or 0 where
/// none are drawn.
fn lines_of(elements: &[ElementInfo], area: &ElementInfo, matches: impl Fn(&str) -> bool) -> usize {
    words_in(elements, area)
        .into_iter()
        .find(|e| words(e).is_some_and(&matches))
        .map_or(0, lines)
}

/// A foot button: whole, inside the foot and the dialog, its words whole.
/// Returns its measure for the table, and any fault.
fn button(
    elements: &[ElementInfo],
    key: &str,
    foot: &ElementInfo,
    surface: &ElementInfo,
) -> (String, Option<String>) {
    let Some(e) = find(elements, key) else {
        return ("missing".into(), Some(format!("{key} is not drawn")));
    };
    let label = words_in(elements, e).into_iter().next();
    let label_whole = label.is_some_and(|label| {
        !label.text_cut
            && label
                .text_size
                .is_some_and(|[wide, _]| wide <= label.rect[2] + 0.5)
    });
    let fits = whole(e) && inside(e.rect, foot.rect) && inside(e.rect, surface.rect);
    let measure = format!(
        "{}×{}{}{}",
        e.rect[2].round(),
        e.rect[3].round(),
        if e.disabled { " off" } else { "" },
        if fits && label_whole {
            " fits"
        } else {
            " DOESN'T FIT"
        },
    );
    let fault = (!fits || !label_whole).then(|| format!("{key} doesn't fit: {:?}", e.rect));
    (measure, fault)
}

/// What one reference picture shows, read off the picture itself, never
/// computed by the form's own rules.
struct Approved {
    scene: &'static str,
    /// The dialog's height in the compact window and in the two larger
    /// ones, to the nearest point.
    heights: [f32; 2],
    /// How far its body runs past the room shown for it in the compact
    /// window. In the larger ones it never does.
    compact_overflow: f32,
    /// How many lines of text it shows.
    lines: usize,
    /// Each row's label and what it reads, top to bottom.
    rows: &'static [&'static str],
    /// The domain or address typed under To.
    typed: Option<&'static str>,
    /// The sentence saying what the rule allows, and the line under it.
    allows: Option<[&'static str; 2]>,
    /// Every text of the open menu, top to bottom.
    menu: &'static [&'static str],
}

/// The overflow of the three compact reference pictures whose body runs past
/// its room, measured as 0.33 pt to two places. It comes from line heights that
/// aren't whole points, and nothing in them is hidden.
const APPROVED_OVERFLOW: f32 = 0.335;

/// What every reference picture reads above its rows, and at its end.
const APPROVED_HEAD: [&str; 3] = [
    "Permissions",
    "Allow sending email",
    "Choose when a Fonso can send without asking.",
];
const APPROVED_END: [&str; 3] = [
    "Verify it\u{2019}s you to save. Revoke at any time in Permissions.",
    "Cancel",
    "Allow sending",
];

const APPROVED: [Approved; 6] = [
    Approved {
        scene: "email-rule-one",
        heights: [569., 585.],
        compact_overflow: 0.,
        lines: 21,
        rows: &[
            "Fonso",
            "Ada",
            "Computer",
            "Studio",
            "Send with",
            "Apple Mail",
            "ADDRESSES",
            "From",
            "ana@work.example",
            "To",
            "Anyone",
        ],
        typed: None,
        allows: Some([
            "Ada can send email through Apple Mail on Studio from ana@work.example to anyone \
             without asking.",
            "Other sender addresses are not included.",
        ]),
        menu: &[],
    },
    Approved {
        scene: "email-rule-all",
        heights: [608., 624.],
        compact_overflow: APPROVED_OVERFLOW,
        lines: 23,
        rows: &[
            "Fonso",
            "Ada",
            "Computer",
            "Studio",
            "Send with",
            "Gmail",
            "ADDRESSES",
            "From",
            "All enabled addresses (2)",
            "Included",
            "ana@work.example, ana@studio.example",
            "To",
            "Anyone",
        ],
        typed: None,
        allows: Some([
            "Ada can send email through Gmail on Studio from both addresses listed above to \
             anyone without asking.",
            "Only the addresses listed here are included.",
        ]),
        menu: &[],
    },
    Approved {
        scene: "email-rule-domain",
        heights: [608., 624.],
        compact_overflow: APPROVED_OVERFLOW,
        lines: 23,
        rows: &[
            "Fonso",
            "Ada",
            "Computer",
            "Studio",
            "Send with",
            "Gmail",
            "ADDRESSES",
            "From",
            "ana@work.example",
            "To",
            "Anyone at this domain",
            "Domain",
            "supplier.example",
        ],
        typed: Some("supplier.example"),
        allows: Some([
            "Ada can send email through Gmail on Studio from ana@work.example to anyone at \
             supplier.example without asking.",
            "Every To, Cc and Bcc address must match. Other sender addresses are not included.",
        ]),
        menu: &[],
    },
    Approved {
        scene: "email-rule-exact",
        heights: [608., 624.],
        compact_overflow: APPROVED_OVERFLOW,
        lines: 23,
        rows: &[
            "Fonso",
            "Ada",
            "Computer",
            "Studio",
            "Send with",
            "Gmail",
            "ADDRESSES",
            "From",
            "ana@work.example",
            "To",
            "Only this address",
            "Address",
            "zoe@example.com",
        ],
        typed: Some("zoe@example.com"),
        allows: Some([
            "Ada can send email through Gmail on Studio from ana@work.example to \
             zoe@example.com without asking.",
            "Every To, Cc and Bcc address must match. Other sender addresses are not included.",
        ]),
        menu: &[],
    },
    Approved {
        scene: "email-rule-blank",
        heights: [458., 470.],
        compact_overflow: 0.,
        lines: 17,
        rows: &[
            "Fonso",
            "Choose\u{2026}",
            "Computer",
            "Choose\u{2026}",
            "Send with",
            "Choose\u{2026}",
            "ADDRESSES",
            "From",
            "Choose\u{2026}",
            "To",
            "Choose\u{2026}",
        ],
        typed: None,
        allows: None,
        menu: &[],
    },
    Approved {
        scene: "email-rule-shared",
        heights: [587., 603.],
        compact_overflow: 0.,
        lines: 22,
        rows: &[
            "Fonso",
            "Ada",
            "Computer",
            "Studio",
            "Send with",
            "Gmail",
            "ADDRESSES",
            "From",
            "ana@work.example",
            "Work Gmail",
            "To",
            "Anyone",
        ],
        typed: None,
        allows: Some([
            "Ada can send email through Gmail on Studio from ana@work.example (Work Gmail) to \
             anyone without asking.",
            "Other sender addresses are not included.",
        ]),
        menu: &[
            "ana@work.example",
            "Work Gmail",
            "ana@work.example",
            "Unknown connection \u{b7} Connection ID: gmail-conn-7f3a",
            "All enabled addresses (2)",
        ],
    },
];

fn approved(scene: &str) -> &'static Approved {
    APPROVED
        .iter()
        .find(|approved| approved.scene == scene)
        .unwrap_or_else(|| panic!("no approved picture {scene}"))
}

/// How far the body runs past what the dialog shows of it.
fn overflow(elements: &[ElementInfo]) -> Option<f32> {
    let body = find(elements, BODY_KEY)?;
    let room = find(elements, "dialog-content")?;
    Some(body.rect[3] - room.rect[3])
}

/// Why a person can't read all of the text `e` inside `area`, if they
/// can't: any side of it out of sight, cut short, wider than its box, faded
/// or out of the area. Unlike [`cut_words`] this counts words scrolled out
/// of sight too.
fn unreadable(e: &ElementInfo, area: &ElementInfo) -> Option<&'static str> {
    if !whole(e) {
        return Some("is not whole in sight");
    }
    if e.text_cut
        || e.text_size
            .is_none_or(|[wide, _]| wide > e.rect[2] + 0.5 || wide <= 0.)
    {
        return Some("is cut short");
    }
    if e.opacity * e.layer_opacity < 0.99 {
        return Some("is faded");
    }
    (!inside(e.rect, area.rect)).then_some("sticks out")
}

/// Every way the dialog drawn in a `size` window differs from the reference
/// picture in what a person can read or in its measure in logical points: its
/// place and height, how far its body runs past its room, each text of it whole
/// and in the picture's order, the typed domain or address and the sentence
/// among them, and each text of the open menu, or no menu.
fn differs(elements: &[ElementInfo], approved: &Approved, size: (f32, f32)) -> Vec<String> {
    let mut faults = Vec::new();
    let Some(surface) = find(elements, SURFACE) else {
        return vec!["no dialog is drawn".into()];
    };
    let compact = size.1 <= super::COMPACT_HEIGHT;
    let high = approved.heights[usize::from(!compact)];
    let [x, y, wide, tall] = surface.rect;
    if (wide - WIDTH).abs() > 0.5 || (tall - high).abs() > 0.5 {
        faults.push(format!("the dialog is {wide}×{tall}, not {WIDTH}×{high}"));
    }
    if (x + wide / 2. - size.0 / 2.).abs() > 0.5 || (y + tall / 2. - size.1 / 2.).abs() > 0.5 {
        faults.push(format!(
            "the dialog isn't in the middle: {:?}",
            surface.rect
        ));
    }
    let allowed = if compact {
        approved.compact_overflow
    } else {
        0.
    };
    match overflow(elements) {
        Some(over) if over <= allowed + 0.005 => {}
        over => faults.push(format!("the body runs {over:?} past its room")),
    }

    let shown = words_in(elements, surface);
    let mut expected = APPROVED_HEAD.to_vec();
    expected.extend(approved.rows);
    if let Some([sentence, note]) = approved.allows {
        expected.extend(["WHAT THIS ALLOWS", sentence, note]);
    }
    expected.extend(APPROVED_END);
    let texts: Vec<&str> = shown.iter().filter_map(|e| words(e)).collect();
    if texts != expected {
        faults.push(format!("the dialog reads {texts:?}, not {expected:?}"));
    }
    for e in &shown {
        if let Some(why) = unreadable(e, surface) {
            faults.push(format!("{:?} {why}", words(e).unwrap_or_default()));
        }
    }
    let lines: usize = shown.iter().map(|e| lines(e)).sum();
    if lines != approved.lines {
        faults.push(format!(
            "the dialog shows {lines} lines, not {}",
            approved.lines
        ));
    }

    // The two texts that say whom the rule lets the Fonso send to are looked
    // for by where they stand too, not only among the dialog's words.
    match (approved.typed, find(elements, TYPED)) {
        (None, None) => {}
        (Some(typed), Some(field)) if field.text.as_deref() == Some(typed) => {
            if let Some(why) = unreadable(field, surface) {
                faults.push(format!("the typed {typed:?} {why}"));
            }
        }
        (typed, field) => faults.push(format!(
            "the field under To reads {:?}, not {typed:?}",
            field.map(|field| field.text.clone())
        )),
    }
    let allows: Option<Vec<&str>> = find(elements, SUMMARY).map(|card| {
        words_in(elements, card)
            .into_iter()
            .filter(|e| unreadable(e, card).is_none())
            .filter_map(words)
            .collect()
    });
    if allows.as_deref() != approved.allows.as_ref().map(|texts| &texts[..]) {
        faults.push(format!(
            "the sentence in sight is {allows:?}, not {:?}",
            approved.allows
        ));
    }

    let menu = find(elements, crate::menu::SURFACE);
    let rows = menu
        .map(|menu| words_in(elements, menu))
        .unwrap_or_default();
    let texts: Vec<&str> = rows.iter().filter_map(|e| words(e)).collect();
    if texts != approved.menu {
        faults.push(format!("the menu reads {texts:?}, not {:?}", approved.menu));
    }
    if let Some(menu) = menu {
        for e in &rows {
            if let Some(why) = unreadable(e, menu) {
                faults.push(format!(
                    "the menu's {:?} {why}",
                    words(e).unwrap_or_default()
                ));
            }
        }
    }
    faults
}

/// Every picture at every reference size matches its reference picture in each
/// text a person reads and in its measure. The From menu lies over part of the
/// sentence in the picture of two connections, as in the reference picture, so
/// there Escape then puts the menu away and the whole sentence is bare.
#[test]
fn every_picture_shows_every_reference_text_whole_at_its_size() {
    let mut faults = Vec::new();
    let mut runs = 0;
    for approved in &APPROVED {
        for size in SIZES {
            let at = format!("{} at {}×{}", approved.scene, size.0, size.1);
            let mut rt = drawn(approved.scene, size);
            faults.extend(
                differs(&live(&rt), approved, size)
                    .into_iter()
                    .map(|fault| format!("{at}: {fault}")),
            );
            if !approved.menu.is_empty() {
                press_key(&mut rt, Key::Escape);
                assert!(dialog_open(&rt), "{at}: Escape closes the menu alone");
                let bare = Approved {
                    menu: &[],
                    ..*approved
                };
                faults.extend(
                    differs(&live(&rt), &bare, size)
                        .into_iter()
                        .map(|fault| format!("{at}, menu closed: {fault}")),
                );
            }
            runs += 1;
        }
    }
    assert_eq!(runs, 18);
    assert_eq!(
        SCENES.len(),
        APPROVED.len(),
        "a scene has no approved picture"
    );
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The comparison with the reference pictures tells when a person can't read
/// something: in a window too short for the dialog, the line about saving is
/// scrolled out of sight; a domain longer than its field is cut there; one no
/// rule can name leaves no sentence; and with the menu closed its five texts
/// are gone.
#[test]
fn the_comparison_sees_what_is_cut_or_missing() {
    let told = |faults: &[String], what: &str| {
        assert!(
            faults.iter().any(|fault| fault.contains(what)),
            "nothing says {what:?}: {faults:?}"
        );
    };
    let domain = approved("email-rule-domain");
    let size = (980., 600.);
    let short = differs(&live(&drawn(domain.scene, size)), domain, size);
    told(&short, "past its room");
    told(
        &short,
        &format!("{:?} is not whole in sight", rules::SAVE_NOTE),
    );

    let size = SIZES[0];
    let mut rt = drawn(domain.scene, size);
    assert_eq!(differs(&live(&rt), domain, size), Vec::<String>::new());
    let serial = top_of(&rt).serial;
    edit(&mut rt, serial, ToPick::Domain, &".example".repeat(12));
    settle(&mut rt, 2);
    let elements = live(&rt);
    let surface = find(&elements, SURFACE).expect("the dialog");
    let field = find(&elements, TYPED).expect("the Domain field");
    assert_eq!(unreadable(field, surface), Some("is cut short"));
    told(
        &differs(&elements, domain, size),
        "the field under To reads",
    );
    edit(&mut rt, serial, ToPick::Domain, "..");
    settle(&mut rt, 2);
    told(&differs(&live(&rt), domain, size), "the sentence in sight");

    let shared = approved("email-rule-shared");
    let mut rt = drawn(shared.scene, size);
    press_key(&mut rt, Key::Escape);
    told(&differs(&live(&rt), shared, size), "the menu reads []");
}

/// Every picture at every reference size: the dialog at its width inside
/// the window, its words and its open menu's words whole, and both
/// buttons whole in the foot; Allow sending off only while nothing is
/// chosen, the sentence only once everything is, and the menu of two
/// connections with the same address telling them apart. In the compact
/// window each of the six also fits: the line about saving whole and at
/// least 8 pt clear of the foot, with no scrolling.
#[test]
fn every_picture_reads_whole_at_the_three_reference_sizes() {
    let mut faults = Vec::new();
    let (mut runs, mut compact_runs) = (0, 0);
    let mut table = vec![
        "scene | window | dialog | body scrolls | below the fold | line about saving: in sight, \
         room to the foot | lines: title, intro, sentence, note, bottom | lines in sight | \
         clipped or cut | Cancel | Allow sending | menu"
            .to_owned(),
    ];
    for &(name, _) in SCENES {
        for size in SIZES {
            let rt = drawn(name, size);
            let elements = live(&rt);
            let at = format!("{name} at {}×{}", size.0, size.1);
            let Some(surface) = find(&elements, SURFACE) else {
                faults.push(format!("{at}: no dialog is drawn"));
                continue;
            };
            if (surface.rect[2] - WIDTH).abs() > 0.5 {
                faults.push(format!("{at}: the dialog is {} wide", surface.rect[2]));
            }
            if !inside(surface.rect, [0., 0., size.0, size.1]) {
                faults.push(format!("{at}: the dialog leaves the window"));
            }
            let mut cut = cut_words(&elements, surface);
            let below = below_fold(&elements, surface);
            // How far the body runs past what the dialog shows of it: more
            // than nothing means it scrolls.
            let over = match (find(&elements, BODY_KEY), find(&elements, "dialog-content")) {
                (Some(body), Some(viewport)) => Some(body.rect[3] - viewport.rect[3]),
                _ => {
                    faults.push(format!("{at}: no body"));
                    None
                }
            };
            let scrolls = match over {
                Some(over) if over > 0.005 => format!("yes, {over:.2} pt more"),
                Some(over) => format!("no ({:.2} pt to spare)", -over),
                None => "-".to_owned(),
            };
            let in_sight: usize = words_in(&elements, surface)
                .into_iter()
                .filter(|e| whole(e))
                .map(lines)
                .sum();
            let line_counts = [
                lines_of(&elements, surface, |t| t == rules::TITLE),
                lines_of(&elements, surface, |t| t == rules::INTRO),
                lines_of(&elements, surface, |t| t.starts_with("Ada can send")),
                lines_of(&elements, surface, |t| {
                    t.ends_with("are not included.") || t.ends_with("listed here are included.")
                }),
                lines_of(&elements, surface, |t| t == rules::SAVE_NOTE),
            ];
            let (cancel, allow, clearance) = match find(&elements, FOOT) {
                Some(foot) => {
                    let (cancel, fault) = button(&elements, CANCEL, foot, surface);
                    faults.extend(fault.map(|fault| format!("{at}: {fault}")));
                    let (allow, fault) = button(&elements, ALLOW, foot, surface);
                    faults.extend(fault.map(|fault| format!("{at}: {fault}")));
                    // The line about saving, last in the body: whether it
                    // is wholly in sight, and the room between it and the
                    // foot's top edge.
                    let note = words_in(&elements, surface)
                        .into_iter()
                        .find(|e| words(e) == Some(rules::SAVE_NOTE))
                        .map(|note| (whole(note), foot.rect[1] - bottom(note.rect)));
                    (cancel, allow, note)
                }
                None => {
                    faults.push(format!("{at}: no foot"));
                    ("-".into(), "-".into(), None)
                }
            };
            // In the compact window the parts stand closer so that each
            // state fits: the last line whole, clear of the foot, and no
            // scrolling a person could see.
            if size.1 <= 640. {
                compact_runs += 1;
                match clearance {
                    Some((true, room)) if room >= 8. => {}
                    other => faults.push(format!(
                        "{at}: the line about saving isn't whole 8 pt clear of the foot: \
                         {other:?}"
                    )),
                }
                if over.is_some_and(|over| over > 0.5) {
                    faults.push(format!("{at}: the body scrolls: {scrolls}"));
                }
            }
            runs += 1;
            let blank = name == "email-rule-blank";
            if find(&elements, ALLOW).is_some_and(|allow| allow.disabled != blank) {
                faults.push(format!(
                    "{at}: Allow sending is off only while nothing is chosen"
                ));
            }
            if find(&elements, SUMMARY).is_some() == blank {
                faults.push(format!(
                    "{at}: the sentence shows only once everything is chosen"
                ));
            }
            let menu = match find(&elements, crate::menu::SURFACE) {
                Some(menu) => {
                    if !inside(menu.rect, [0., 0., size.0, size.1]) {
                        faults.push(format!("{at}: the menu leaves the window"));
                    }
                    let menu_cut = cut_words(&elements, menu);
                    let shown: Vec<&str> = words_in(&elements, menu)
                        .into_iter()
                        .filter_map(words)
                        .collect();
                    for expected in [
                        "Work Gmail",
                        "Unknown connection \u{b7} Connection ID: gmail-conn-7f3a",
                        "All enabled addresses (2)",
                    ] {
                        if !shown.contains(&expected) {
                            faults.push(format!("{at}: the menu doesn't show {expected:?}"));
                        }
                    }
                    let measure = format!(
                        "{}×{}, {} words, {} cut",
                        menu.rect[2].round(),
                        menu.rect[3].round(),
                        shown.len(),
                        menu_cut.len()
                    );
                    cut.extend(menu_cut);
                    measure
                }
                None => {
                    if name == "email-rule-shared" {
                        faults.push(format!("{at}: the From menu isn't open"));
                    }
                    "-".into()
                }
            };
            faults.extend(cut.iter().map(|fault| format!("{at}: {fault}")));
            faults.extend(
                below
                    .iter()
                    .map(|words| format!("{at}: {words:?} is below the fold")),
            );
            table.push(format!(
                "{name} | {}×{} | {}×{} | {} | {} | {} | {} | {in_sight} | {} | {cancel} | {allow} | {menu}",
                size.0,
                size.1,
                surface.rect[2].round(),
                surface.rect[3].round(),
                scrolls,
                if below.is_empty() {
                    "none".to_owned()
                } else {
                    format!("{} ({})", below.len(), below.join("; "))
                },
                match clearance {
                    Some((whole, room)) => format!(
                        "{}, {room:.1} pt",
                        if whole { "whole" } else { "NOT WHOLE" }
                    ),
                    None => "-".to_owned(),
                },
                line_counts.map(|count| count.to_string()).join(", "),
                cut.len(),
            ));
        }
    }
    table.push(format!(
        "cases measured: {runs} of 18; compact cases checked for fit: {compact_runs} of 6"
    ));
    if runs != 18 || compact_runs != 6 {
        faults.push(format!(
            "{runs} cases ran, {compact_runs} of them compact; 18 and 6 were meant to"
        ));
    }
    let table = table.join("\n");
    println!("{table}");
    // A run by hand can keep the table in the file this names.
    if let Ok(path) = std::env::var("EMAIL_RULE_MEASURES") {
        std::fs::write(path, &table).expect("the measures file is written");
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The texts drawn inside the row keyed `key`.
fn row_words(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let elements = live(rt);
    let Some(row) = find(&elements, key) else {
        return Vec::new();
    };
    words_in(&elements, row)
        .into_iter()
        .filter_map(words)
        .map(str::to_owned)
        .collect()
}

fn dialog_open(rt: &Runtime<App>) -> bool {
    let window = rt.state.windows.first_id();
    matches!(
        &*rt.state.windows.get(window).dialog,
        Some(Dialog::EmailRule(_))
    )
}

/// A picture's Allow sending has nothing behind it, so a press on it
/// leaves the dialog as it was and asks the gate nothing; Cancel closes it.
#[test]
fn a_pictures_allow_sending_does_nothing_and_cancel_closes() {
    let mut rt = drawn("email-rule-one", (1280., 800.));
    crate::gate::take_authorized();
    let allow = rect_of(&rt, ALLOW).expect("Allow sending is drawn");
    click(&mut rt, allow);
    settle(&mut rt, 3);
    assert!(
        dialog_open(&rt),
        "a press on Allow sending closed the dialog"
    );
    assert!(rect_of(&rt, SUMMARY).is_some());
    assert!(crate::gate::take_authorized().is_empty());
    let cancel = rect_of(&rt, CANCEL).expect("Cancel is drawn");
    click(&mut rt, cancel);
    settle(&mut rt, 3);
    assert!(!dialog_open(&rt), "Cancel left the dialog open");
}

/// Picking another computer in its menu clears the way of sending and the
/// address, which belonged to the old one, and with them the sentence and
/// Allow sending; the Fonso, the To choice and the typed domain stay.
#[test]
fn a_new_computer_clears_the_old_account_and_its_sentence() {
    let mut rt = drawn("email-rule-domain", (1280., 800.));
    assert!(rect_of(&rt, SUMMARY).is_some());
    rt.update(|s, tx| super::open_menu(s, Field::Computer, tx));
    settle(&mut rt, 3);
    let elements = live(&rt);
    let menu = find(&elements, crate::menu::SURFACE).expect("the Computer menu opened");
    let portable = words_in(&elements, menu)
        .into_iter()
        .find(|e| words(e) == Some("Portable"))
        .expect("the menu lists Portable")
        .rect;
    click(&mut rt, portable);
    settle(&mut rt, 3);
    assert!(row_words(&rt, field_key(Field::Computer)).contains(&"Portable".to_owned()));
    for field in [Field::Method, Field::From] {
        assert!(
            row_words(&rt, field_key(field)).contains(&rules::CHOOSE.to_owned()),
            "{field:?} still shows {:?}",
            row_words(&rt, field_key(field))
        );
    }
    assert!(
        rect_of(&rt, SUMMARY).is_none(),
        "the sentence outlived the account"
    );
    let elements = live(&rt);
    assert!(find(&elements, ALLOW).is_some_and(|allow| allow.disabled));
    assert!(row_words(&rt, field_key(Field::Fonso)).contains(&"Ada".to_owned()));
    assert!(row_words(&rt, field_key(Field::To)).contains(&"Anyone at this domain".to_owned()));
    assert!(
        find(&elements, TYPED)
            .is_some_and(|field| field.text.as_deref() == Some("supplier.example"))
    );
}

/// The email rule dialog on top of the first window.
fn top_of(rt: &Runtime<App>) -> &super::Opened {
    top(&rt.state, rt.state.windows.first_id()).expect("an email rule dialog is on top")
}

/// What From shows in the dialog on top: its line under the address.
fn from_line(rt: &Runtime<App>) -> Option<String> {
    top_of(rt)
        .form
        .shown(Field::From)
        .and_then(|shown| shown.line)
}

/// Opens the picture `name` again in the first window, in place of the
/// dialog there.
fn redraw_scene(rt: &mut Runtime<App>, name: &str) {
    let scene = SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    rt.update(move |s, _| scene(s));
    settle(rt, 3);
}

/// A menu row hands back the row core drew for its dialog, never its place
/// in the menu. Once the list behind the From menu is reordered, a row
/// drawn before chooses nothing, though its place now holds the other
/// connection; a row of the menu as drawn now chooses. A row drawn for a
/// dialog since replaced chooses nothing in the one that took its place.
#[test]
fn a_menu_row_chooses_only_in_the_dialog_and_list_it_was_drawn_for() {
    let mut rt = drawn("email-rule-shared", (1280., 800.));
    let window = rt.state.windows.first_id();
    let serial = top_of(&rt).serial;
    let drawn_rows = top_of(&rt).form.choices(Field::From);
    const UNNAMED: &str = "Unknown connection \u{b7} Connection ID: gmail-conn-7f3a";
    assert_eq!(from_line(&rt).as_deref(), Some("Work Gmail"));
    // The service now lists the same two connections the other way round.
    rt.update(move |s, _| {
        let opened = find_mut(s, window, serial).expect("the dialog");
        let mut offer = opened.form.offer().clone();
        let gmail = &mut offer.computers[0].methods[1];
        let mut senders = gmail.senders.list().expect("a list").to_vec();
        senders.reverse();
        gmail.senders = Senders::read(senders);
        opened.form.refresh(offer);
    });
    assert_eq!(
        from_line(&rt).as_deref(),
        Some("Work Gmail"),
        "a reorder keeps the choice"
    );
    let now_rows = top_of(&rt).form.choices(Field::From);
    assert_eq!(now_rows[0].shown.line.as_deref(), Some(UNNAMED));
    let stale = drawn_rows[0].clone();
    rt.update(move |s, tx| pick(s, window, serial, &stale, tx));
    assert_eq!(
        from_line(&rt).as_deref(),
        Some("Work Gmail"),
        "a row drawn before the reorder chose what its place holds now"
    );
    let fresh = now_rows[0].clone();
    rt.update(move |s, tx| pick(s, window, serial, &fresh, tx));
    assert_eq!(from_line(&rt).as_deref(), Some(UNNAMED));

    redraw_scene(&mut rt, "email-rule-shared");
    let new_serial = top_of(&rt).serial;
    assert_ne!(new_serial, serial, "each dialog has its own number");
    let row = top_of(&rt).form.choices(Field::From)[1].clone();
    let again = row.clone();
    rt.update(move |s, tx| pick(s, window, serial, &row, tx));
    assert_eq!(
        from_line(&rt).as_deref(),
        Some("Work Gmail"),
        "the replaced dialog's row chose in the new one"
    );
    rt.update(move |s, tx| pick(s, window, new_serial, &again, tx));
    assert_eq!(from_line(&rt).as_deref(), Some(UNNAMED));
}

/// Adds `words` to the field under To as an edit made for the dialog
/// numbered `serial` and the To choice `to` reaches it: through the
/// editor the field's edits take, or the spare one where that is none.
fn edit(rt: &mut Runtime<App>, serial: u64, to: ToPick, words: &str) {
    let window = rt.state.windows.first_id();
    let words = words.to_owned();
    rt.update(move |s, _| {
        s.editor_or_spare(|s| typed_editor(s, window, serial, to))
            .text
            .push_str(&words);
    });
}

/// The words in the Domain and the Address fields of the dialog on top.
fn fields(rt: &Runtime<App>) -> (String, String) {
    let opened = top_of(rt);
    (opened.domain.text.clone(), opened.address.text.clone())
}

/// The words typed under To reach only the field of the To choice and the
/// dialog they were typed for. An edit made for Domain after Only this
/// address was chosen, or for a dialog since replaced, reaches no field,
/// and each To choice keeps its own words.
#[test]
fn an_edit_reaches_only_the_field_and_dialog_it_was_made_for() {
    let mut rt = drawn("email-rule-domain", (1280., 800.));
    let window = rt.state.windows.first_id();
    let serial = top_of(&rt).serial;
    edit(&mut rt, serial, ToPick::Domain, "s");
    assert_eq!(fields(&rt), ("supplier.examples".into(), String::new()));

    let exact = top_of(&rt).form.choices(Field::To)[2].clone();
    rt.update(move |s, tx| pick(s, window, serial, &exact, tx));
    assert_eq!(top_of(&rt).form.to(), Some(ToPick::Exact));
    edit(&mut rt, serial, ToPick::Domain, ".evil");
    assert_eq!(
        fields(&rt),
        ("supplier.examples".into(), String::new()),
        "an edit made for Domain reached a field after the To choice changed"
    );
    edit(&mut rt, serial, ToPick::Exact, "zoe@example.com");
    assert_eq!(
        fields(&rt),
        ("supplier.examples".into(), "zoe@example.com".into())
    );

    redraw_scene(&mut rt, "email-rule-domain");
    assert_ne!(top_of(&rt).serial, serial);
    edit(&mut rt, serial, ToPick::Domain, "x");
    assert_eq!(
        fields(&rt),
        ("supplier.example".into(), String::new()),
        "the replaced dialog's edit reached the new one"
    );
}

/// The daemon connection and the spawn the rules module's pin is
/// published on, for the live form's save on this computer.
const EPOCH: u64 = 1;
const SPAWN: u64 = 11;
/// The one Gmail address the pinned sender discovery offers.
const ADDRESS: &str = "fixture@example.test";
/// The Permissions pane's number in the rig's window, where the form opens
/// from.
const PANE: u64 = 2;
/// The Approvals read of a computer's whole list of permissions.
const LIST: &str = "permissions.list_all";

/// A live window showing Permissions alone, the keyboard on its pane, over
/// the email offer's test rig: this computer and the paired workshop are
/// recorders standing in for their daemons, each answering the pinned
/// sender discovery under a watch whose frames the test sends, and a list
/// of its permissions in which Plexus answers with none. The rules module's
/// stand-in takes a save's two calls on this computer, apart from the
/// workshop's link.
struct Window {
    rig: Rig,
    here_frames: UnboundedSender<Vec<u8>>,
    module: StandIn,
    workshop: Arc<Recorder>,
    workshop_frames: UnboundedSender<Vec<u8>>,
}

impl Window {
    fn new() -> Self {
        let (here, here_frames) = computer();
        let (workshop, workshop_frames) = workshop();
        workshop.reply(LIST, list_reply("workshop-1", &[]));
        let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
        let module = StandIn::default();
        let stand_in = module.clone();
        rig.rt.update(move |s, tx| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            stand_in_rules(s, stand_in, EPOCH, SPAWN);
            crate::pane_outside(s, Component::Permissions);
            tx.focus(pane_key(PANE), false);
        });
        settle(&mut rig.rt, 3);
        Self {
            rig,
            here_frames,
            module,
            workshop,
            workshop_frames,
        }
    }

    fn rt(&mut self) -> &mut Runtime<App> {
        &mut self.rig.rt
    }

    /// Opens the form from the Permissions pane, as the page's entry will,
    /// and waits for the Fonsos and computers it offers.
    fn open(&mut self) -> Opening {
        let opened = Rc::new(Cell::new(None));
        let out = opened.clone();
        self.rt().update(move |s, tx| {
            out.set(crate::panes::permissions::open_email_rule(s, PANE, tx));
        });
        let opening = opened.get().expect("the form opens from Permissions");
        assert_eq!(top_of(&self.rig.rt).live, Some(opening), "the live form");
        self.rig.until("the Fonsos and computers offered", |s| {
            top(s, s.windows.first_id()).is_some_and(|opened| {
                !opened.form.choices(Field::Fonso).is_empty()
                    && !opened.form.choices(Field::Computer).is_empty()
            })
        });
        opening
    }

    /// The recorder, its frames and the machine id of the computer named
    /// `computer` in the menu.
    fn computer(&self, computer: &str) -> (Arc<Recorder>, UnboundedSender<Vec<u8>>, &'static str) {
        match computer {
            "Workshop" => (
                self.workshop.clone(),
                self.workshop_frames.clone(),
                WORKSHOP_BOX,
            ),
            _ => (self.rig.here.clone(), self.here_frames.clone(), HERE),
        }
    }

    /// Chooses Ada and `computer` through their menus, has that computer's
    /// watch tell its first frame, then chooses Gmail and the discovery's
    /// address.
    fn fill(&mut self, computer: &str) {
        choose(self.rt(), Field::Fonso, "Ada");
        choose(self.rt(), Field::Computer, computer);
        let (recorder, frames, machine) = self.computer(computer);
        let watching = recorder.clone();
        self.rig
            .until("the watch", move |_| watching.watching() == 1);
        frames.send(frame("first")).unwrap();
        self.rig.ready(machine);
        choose(self.rt(), Field::Method, "Gmail");
        self.choose_from();
    }

    /// Chooses the discovery's address once From offers it.
    fn choose_from(&mut self) {
        self.rig.until("From offering the address", |s| {
            top(s, s.windows.first_id())
                .is_some_and(|opened| !opened.form.choices(Field::From).is_empty())
        });
        choose(self.rt(), Field::From, ADDRESS);
    }
}

/// A live form in the rig's window over this computer, opened from
/// Permissions: Ada, This computer, Gmail and the discovery's address are
/// chosen through their menus.
fn live_form() -> (Rig, UnboundedSender<Vec<u8>>, StandIn) {
    let mut window = Window::new();
    window.open();
    window.fill("This computer");
    let Window {
        rig,
        here_frames,
        module,
        ..
    } = window;
    (rig, here_frames, module)
}

/// Opens `field`'s menu as its row's press does and clicks the row that
/// reads `choice`.
fn choose(rt: &mut Runtime<App>, field: Field, choice: &str) {
    rt.update(move |s, tx| super::open_menu(s, field, tx));
    settle(rt, 3);
    let elements = live(rt);
    let list = if field == Field::Fonso {
        crate::ui::picker::PANEL
    } else {
        crate::menu::SURFACE
    };
    let menu = find(&elements, list).unwrap_or_else(|| panic!("the {field:?} menu opened"));
    let row = words_in(&elements, menu)
        .into_iter()
        .find(|e| words(e) == Some(choice))
        .unwrap_or_else(|| panic!("the {field:?} menu lists {choice}"))
        .rect;
    click(rt, row);
    settle(rt, 3);
}

/// Types `words` into the field under To from the keyboard.
fn type_into(rt: &mut Runtime<App>, words: &str) {
    rt.update(|_, tx| tx.focus(TYPED.to_owned(), false));
    settle(rt, 2);
    rt.key(KeyEvent {
        key: Key::Text(words.into()),
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// The live form's opening.
fn opening_of(rt: &Runtime<App>) -> Opening {
    top_of(rt).live.expect("a live form")
}

/// Waits until the live form draws Allow sending on.
fn allow_ready(rig: &mut Rig) {
    rig.until("Allow sending on", |s| {
        top(s, s.windows.first_id()).is_some_and(|opened| opened.allow.is_some())
    });
    settle(&mut rig.rt, 2);
    let elements = live(&rig.rt);
    assert!(
        find(&elements, ALLOW).is_some_and(|allow| !allow.disabled),
        "Allow sending is drawn on"
    );
}

/// The sentence the dialog draws.
fn sentence(rt: &Runtime<App>) -> String {
    let elements = live(rt);
    let summary = find(&elements, SUMMARY).expect("the sentence is drawn");
    words_in(&elements, summary)
        .into_iter()
        .filter_map(words)
        .find(|text| text.starts_with("Ada can send"))
        .expect("the sentence")
        .to_owned()
}

/// The rule the live form reviews with `typed` under To.
fn rule_with(rt: &Runtime<App>, typed: &str) -> EmailRule {
    let review = top_of(rt).form.review(typed).expect("a review");
    review.rule().expect("a rule this app saves")
}

/// A click on Allow sending, a press of its own: Rune's clock, which the
/// gate's follows in a test, moves on a second first, so the click doesn't
/// continue an earlier run of clicks.
fn press_allow(rt: &mut Runtime<App>) {
    rt.frame(1.);
    let rect = rect_of(rt, ALLOW).expect("Allow sending is drawn");
    click(rt, rect);
    rt.frame(1. / 60.);
}

/// A pointer goes down on Allow sending and is held there while the words
/// under To change; its release presses nothing and nothing is sent. A
/// fresh press then authorizes and sends exactly the rule the sentence
/// draws now, with the domain as it shows, once.
#[test]
fn a_pointer_held_while_the_recipient_changes_sends_nothing_and_a_fresh_press_sends_whats_drawn() {
    let (mut rig, _frames, module) = live_form();
    let opening = opening_of(&rig.rt);
    choose(&mut rig.rt, Field::To, ToPick::Domain.words());
    type_into(&mut rig.rt, "Example.CO");
    assert!(
        sentence(&rig.rt).contains(" to anyone at example.co without asking."),
        "{:?}",
        sentence(&rig.rt)
    );
    allow_ready(&mut rig);
    let before = rule_with(&rig.rt, "Example.CO");
    crate::gate::take_authorized();

    let [x, y, w, h] = rect_of(&rig.rt, ALLOW).expect("Allow sending is drawn");
    let (x, y) = (x + w / 2., y + h / 2.);
    rig.rt.pointer_move(x, y);
    rig.rt.pointer_down(x, y);
    rig.rt.frame(0.);
    // The words change as an edit in the field changes them: through the
    // field's editor, then its change hook.
    let window = rig.rt.state.windows.first_id();
    let serial = top_of(&rig.rt).serial;
    edit(&mut rig.rt, serial, ToPick::Domain, "M");
    rig.rt.update(move |s, _| super::told_by(s, window, serial));
    rig.rt.frame(0.);
    assert_eq!(top_of(&rig.rt).typed_text(), "Example.COM");
    rig.rt.pointer_up(x, y);
    rig.rt.frame(0.);
    rig.idle();
    assert!(
        sentence(&rig.rt).contains(" to anyone at example.com without asking."),
        "{:?}",
        sentence(&rig.rt)
    );
    assert_eq!(rig.rt.state.data.email_save_state(opening), SaveState::Idle);
    assert!(crate::gate::take_authorized().is_empty(), "nothing passed");
    let after = rule_with(&rig.rt, "Example.COM");
    let gate = &rig.rt.state.windows.get(window).gate;
    let now = crate::gate::now(&rig.rt.state);
    assert!(!gate.authorized(&before.operation(), now));
    assert!(!gate.authorized(&after.operation(), now));
    assert!(module.requests().is_empty(), "the held press sent nothing");

    allow_ready(&mut rig);
    press_allow(&mut rig.rt);
    let sent = module.clone();
    rig.until("the request", move |_| !sent.requests().is_empty());
    assert_eq!(
        module.requests(),
        [json!({ "method": "rules.add", "params": after.params() })],
        "one request, for the rule drawn now"
    );
    let body = module.requests()[0].to_string();
    assert!(body.contains("\"example.com\"") && !body.contains("Example.CO"));
    assert_eq!(crate::gate::take_authorized(), [after.operation()]);
    rig.idle();
    assert_eq!(module.requests().len(), 1, "sent once");
}

/// A press whose senders read is still out ends, with nothing sent, when
/// another dialog covers the form; once it shows again it takes a new
/// press, which ends the same way when Cancel closes the form.
#[test]
fn covering_or_closing_the_form_ends_its_press_with_nothing_sent() {
    let (mut rig, _frames, module) = live_form();
    let opening = opening_of(&rig.rt);
    let window = opening.window;
    choose(&mut rig.rt, Field::To, ToPick::Anyone.words());
    allow_ready(&mut rig);

    let read = rig.here.pause_reply(SENDERS);
    press_allow(&mut rig.rt);
    assert_eq!(
        rig.rt.state.data.email_save_state(opening),
        SaveState::Resolving
    );
    rig.rt.update(move |s, _| {
        let cover = super::Opened::picture(Default::default(), "");
        s.cover_with_reader(window, Dialog::EmailRule(Box::new(cover)), None);
    });
    assert_eq!(rig.rt.state.data.email_save_state(opening), SaveState::Idle);
    let _ = read.send(());
    rig.idle();
    assert!(
        module.requests().is_empty(),
        "the covered press sent nothing"
    );

    rig.rt.update(move |s, _| s.close_dialog(window));
    assert_eq!(top_of(&rig.rt).live, Some(opening), "the form shows again");
    allow_ready(&mut rig);
    let read = rig.here.pause_reply(SENDERS);
    press_allow(&mut rig.rt);
    assert_eq!(
        rig.rt.state.data.email_save_state(opening),
        SaveState::Resolving
    );
    let cancel = rect_of(&rig.rt, CANCEL).expect("Cancel is drawn");
    click(&mut rig.rt, cancel);
    settle(&mut rig.rt, 2);
    assert!(!dialog_open(&rig.rt), "Cancel closed the form");
    assert_eq!(rig.rt.state.data.email_save_state(opening), SaveState::Idle);
    let _ = read.send(());
    rig.idle();
    assert!(
        module.requests().is_empty(),
        "the closed form's press sent nothing"
    );
}

/// A window that closes with a form in it lets go of the form's press
/// before it goes: nothing is sent.
#[test]
fn a_closing_window_ends_its_forms_press() {
    let (mut rig, _frames, module) = live_form();
    let opening = opening_of(&rig.rt);
    choose(&mut rig.rt, Field::To, ToPick::Anyone.words());
    allow_ready(&mut rig);
    let read = rig.here.pause_reply(SENDERS);
    press_allow(&mut rig.rt);
    assert_eq!(
        rig.rt.state.data.email_save_state(opening),
        SaveState::Resolving
    );
    rig.rt.update(move |s, _| window_closing(s, opening.window));
    assert_eq!(rig.rt.state.data.email_save_state(opening), SaveState::Idle);
    let _ = read.send(());
    rig.idle();
    assert!(module.requests().is_empty());
    std::thread::sleep(Duration::from_millis(20));
    rig.idle();
    assert!(module.requests().is_empty());
}

// ---- Opened from Permissions, through the window

/// A whole list of a computer's permissions at `version`, in which Plexus
/// answered with `rows`.
fn list_reply(version: &str, rows: &[Value]) -> Vec<u8> {
    bytes(&json!({"result": {
        "modules": [{"module": "plexus", "status": "ok", "grants": rows}],
        "version": version,
    }}))
}

/// The rows Plexus saves `rule` as on `computer`, one for each account, as
/// its `rules.add` answers with them and its list then shows them.
fn saved_rows(rule: &EmailRule, computer: &str) -> Vec<Value> {
    let params = rule.params();
    let agent = &params["holder"]["agent_id"];
    let recipients = &params["email"]["recipients"];
    params["email"]["accounts"]
        .as_array()
        .expect("the accounts")
        .iter()
        .enumerate()
        .map(|(at, account)| {
            json!({
                "id": format!("plxe_saved_{at}"),
                "module": "plexus",
                "scope": "email_send",
                "agent_id": agent,
                "holder": {"kind": "agent", "agent_id": agent},
                "email_scope": {
                    "account": {
                        "account_id": account["account_id"],
                        "address": account["address"],
                        "credential_id": account["credential_id"],
                    },
                    "computer": computer,
                    "connection_id": account["connection_id"],
                    "from": [account["address"]],
                    "method": "gmail",
                    "recipients": recipients,
                },
            })
        })
        .collect()
}

/// Lands the read of this computer's whole list that its schedule starts
/// now, as Approvals answers it with Plexus's `rows` at `version`. A test
/// window has no connection to Approvals of its own, so the test answers
/// in its place; the read must be due and ask for the whole list.
fn land_list(rt: &mut Runtime<App>, version: &str, rows: &[Value]) {
    let body = list_reply(version, rows);
    rt.update(move |s, _| {
        let (ticket, call) = s
            .data
            .begin_permission_read(false)
            .expect("a read of this computer's list is due");
        assert!(
            call.params().get("since_version").is_none(),
            "it reads the whole list"
        );
        s.data
            .permission_reply_landed(ticket, permissions::list_outcome_with_coverage(Ok(body)));
    });
    settle(rt, 2);
}

/// This computer's rules module confirming exactly `rows`.
fn confirms(rows: &[Value]) -> Answer {
    Answer::Reply(bytes(&json!({ "result": { "rules": rows } })))
}

/// The rule the live form on top reviews now, with what it draws under To.
fn drawn_rule(rt: &Runtime<App>) -> EmailRule {
    let typed = top_of(rt).typed_text().to_owned();
    rule_with(rt, &typed)
}

/// The pin a route to the rules module is opened to.
fn pin(spawn: u64) -> RouteTargetPin {
    RouteTargetPin {
        incarnation: "daemon".into(),
        spawn,
    }
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    live(rt).into_iter().find(|e| e.focused).and_then(|e| e.key)
}

/// The line the save left, and the role it is read out with.
fn outcome(rt: &Runtime<App>) -> Option<(String, String)> {
    let elements = live(rt);
    let line = find(&elements, OUTCOME)?;
    Some((line.text.clone().unwrap_or_default(), line.role.to_string()))
}

fn allow_on(rt: &Runtime<App>) -> bool {
    find(&live(rt), ALLOW).is_some_and(|allow| !allow.disabled)
}

/// The parameters of each `rules.add` that reached `recorder`.
fn writes(recorder: &Recorder) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.write && asked.method == "rules.add")
        .map(|asked| asked.params)
        .collect()
}

/// The parameters of each read of `method` `recorder` was asked.
fn reads(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| !asked.write && !asked.watch && asked.method == method)
        .map(|asked| asked.params)
        .collect()
}

fn reserved(s: &App, at: PermissionsAt) -> bool {
    s.data.email_pair_reserved(&at, ADA)
}

fn form_shows(s: &App) -> bool {
    matches!(
        &*s.windows.get(s.windows.first_id()).dialog,
        Some(Dialog::EmailRule(_))
    )
}

/// Ids of the rows this computer's own list holds.
fn listed_here(s: &App) -> Vec<String> {
    s.data
        .permissions
        .inventory
        .as_ref()
        .map(|inventory| {
            inventory
                .grants
                .iter()
                .map(|grant| grant.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Opened from Permissions with the keyboard on its pane, the form keeps
/// that place. One click on Allow sending sends exactly the drawn rule
/// once, over the route to this computer's rules module opened before Allow
/// was enabled, and nowhere else. The service confirms it: the form closes
/// with no message, the keyboard is back on the pane, and the whole list
/// this computer then owes is read over its own connection, shows the saved
/// row and frees the computer and Fonso.
#[test]
fn a_confirmed_save_closes_the_form_and_gives_the_keyboard_back_to_permissions() {
    let mut window = Window::new();
    window.rt().update(|s, tx| {
        assert!(
            crate::panes::permissions::open_email_rule(s, PANE + 7, tx).is_none(),
            "nothing opens from a pane the window doesn't show"
        );
    });
    window.open();
    assert_eq!(
        top_of(&window.rig.rt).return_focus.as_deref(),
        Some(pane_key(PANE).as_str()),
        "the pane had the keyboard"
    );
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    let rows = saved_rows(&rule, HERE);
    window.module.answer(confirms(&rows));
    crate::gate::take_authorized();
    press_allow(window.rt());
    window.rig.until("the form closed", |s| !form_shows(s));
    settle(window.rt(), 3);
    assert_eq!(focused_key(&window.rig.rt), Some(pane_key(PANE)));
    assert!(
        window.rig.rt.state.windows.first().dialog.is_none(),
        "no message"
    );
    assert_eq!(
        window.module.requests(),
        [json!({ "method": "rules.add", "params": rule.params() })],
        "one request call"
    );
    assert_eq!(window.module.forwards().len(), 1, "one reached the module");
    assert_eq!(window.module.opens(), [pin(SPAWN)]);
    assert_eq!(crate::gate::take_authorized(), [rule.operation()]);
    assert!(writes(&window.rig.here).is_empty() && writes(&window.workshop).is_empty());
    assert!(reserved(&window.rig.rt.state, PermissionsAt::Here));
    land_list(window.rt(), "here-2", &rows);
    assert!(listed_here(&window.rig.rt.state).contains(&"plxe_saved_0".to_owned()));
    assert!(!reserved(&window.rig.rt.state, PermissionsAt::Here));
    assert!(
        reads(&window.workshop, LIST).is_empty(),
        "nor the workshop's"
    );
    window.rig.idle();
    assert_eq!(window.module.requests().len(), 1, "never sent again");
}

/// The same form saves through the paired workshop when it chooses it: the
/// one `rules.add` goes over that computer's own link, none to this
/// computer's rules module, and the read owed after it is the workshop's,
/// over the same link, which alone frees the workshop and Fonso. The form
/// closes and the keyboard is back on the pane.
#[test]
fn a_paired_save_from_the_window_goes_once_over_the_workshops_own_link() {
    let mut window = Window::new();
    window.open();
    window.fill("Workshop");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    let rows = saved_rows(&rule, WORKSHOP_BOX);
    window
        .workshop
        .reply("rules.add", bytes(&json!({ "rules": rows })))
        .replace_reply_when(LIST, json!({}), &list_reply("workshop-2", &rows));
    let list = window.workshop.pause_reply(LIST);
    crate::gate::take_authorized();
    press_allow(window.rt());
    window.rig.until("the form closed", |s| !form_shows(s));
    settle(window.rt(), 3);
    assert_eq!(focused_key(&window.rig.rt), Some(pane_key(PANE)));
    assert_eq!(writes(&window.workshop), [rule.params()]);
    assert!(window.module.requests().is_empty() && window.module.opens().is_empty());
    assert!(writes(&window.rig.here).is_empty());
    assert_eq!(crate::gate::take_authorized(), [rule.operation()]);
    let at = PermissionsAt::Paired(WORKSHOP_BOX.into());
    assert!(
        reserved(&window.rig.rt.state, at.clone()),
        "until read back"
    );
    list.send(()).unwrap();
    window.rig.until("the workshop's owed list", move |s| {
        !reserved(s, at.clone())
            && s.data
                .paired_permissions(WORKSHOP_BOX)
                .and_then(|rows| rows.held.inventory.as_ref())
                .is_some_and(|inventory| inventory.grants.iter().any(|g| g.id == "plxe_saved_0"))
    });
    assert!(
        !listed_here(&window.rig.rt.state).contains(&"plxe_saved_0".to_owned()),
        "the workshop's row stays out of this computer's list"
    );
    window.rig.idle();
    assert_eq!(writes(&window.workshop).len(), 1);
}

/// A domain the service refuses as a public one leaves the existing line
/// under the field that names it, read out at once, saves nothing, and
/// hides the sentence: the service has just said no to it. A new To choice
/// and address take the line away and draw a new sentence. The computer
/// and Fonso stay held until this computer's whole list is read again, so
/// Allow stays off until then, and the next press saves once.
#[test]
fn a_refused_domain_names_itself_under_its_field_and_a_new_press_waits_for_the_read_back() {
    let mut window = Window::new();
    let opening = window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Domain.words());
    type_into(window.rt(), "Gmail.com");
    allow_ready(&mut window.rig);
    window.module.answer(Answer::Refused(json!({
        "code": "public_mail_domain",
        "message": "A public mail domain can't be allowed",
    })));
    press_allow(window.rt());
    window.rig.until("the refusal", move |s| {
        matches!(s.data.email_save_state(opening), SaveState::Refused(_))
    });
    settle(window.rt(), 3);
    assert_eq!(
        outcome(&window.rig.rt),
        Some((
            "Many people share gmail.com, so only an exact address can be allowed.".into(),
            "alert".into()
        ))
    );
    let line = rect_of(&window.rig.rt, OUTCOME).unwrap();
    let field = rect_of(&window.rig.rt, TYPED).unwrap();
    assert!(line[1] > field[1], "under the field");
    assert!(
        rect_of(&window.rig.rt, SUMMARY).is_none(),
        "no sentence while the refusal shows"
    );
    assert!(!allow_on(&window.rig.rt));
    window.rig.idle();
    assert!(outcome(&window.rig.rt).is_some(), "it stays until an edit");

    choose(window.rt(), Field::To, ToPick::Exact.words());
    assert!(
        outcome(&window.rig.rt).is_none(),
        "a new choice takes it away"
    );
    type_into(window.rt(), "Ana@Work.Example");
    assert!(sentence_of(&window.rig.rt).contains("ana@work.example"));
    window.rig.idle();
    assert!(
        !allow_on(&window.rig.rt),
        "held until the list is read back"
    );
    assert!(reserved(&window.rig.rt.state, PermissionsAt::Here));
    assert_eq!(window.module.requests().len(), 1);

    land_list(window.rt(), "here-2", &[]);
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    window.module.answer(confirms(&saved_rows(&rule, HERE)));
    press_allow(window.rt());
    window.rig.until("the form closed", |s| !form_shows(s));
    let requests = window.module.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1]["params"], rule.params());
    assert_eq!(
        requests[1]["params"]["email"]["recipients"],
        json!({"kind": "exact", "value": "ana@work.example"})
    );
}

/// The sentence the dialog on top draws, if any.
fn sentence_of(rt: &Runtime<App>) -> String {
    let elements = live(rt);
    let Some(summary) = find(&elements, SUMMARY) else {
        return String::new();
    };
    words_in(&elements, summary)
        .into_iter()
        .filter_map(words)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A save the service refused because a reviewed sign-in changed, told as
/// a module's error and as an error in its answer's body alike, shows the
/// line for it, read out at once. From is chosen again: it shows Choose…
/// and no sentence, while the senders are read again. Nothing the refusal
/// said, nor any address it named, is drawn, spoken or logged.
#[test]
fn a_changed_account_shows_its_line_chooses_from_anew_and_echoes_nothing() {
    let private = "private-recipient@example.test";
    let refusal = json!({
        "code": "email_scope_changed",
        "message": format!("The sign-in for {private} changed"),
        "detail": {"address": private},
    });
    for body in [false, true] {
        let mut window = Window::new();
        let opening = window.open();
        window.fill("This computer");
        choose(window.rt(), Field::To, ToPick::Anyone.words());
        allow_ready(&mut window.rig);
        window.module.answer(if body {
            Answer::Reply(bytes(&json!({ "error": refusal })))
        } else {
            Answer::Refused(refusal.clone())
        });
        let asked = reads(&window.rig.here, SENDERS).len();
        let logged = alfonso_core::log::capture(|| {
            press_allow(window.rt());
            window.rig.until("the refusal", move |s| {
                s.data.email_save_state(opening) != SaveState::Resolving
                    && s.data.email_save_state(opening) != SaveState::Idle
            });
            let here = window.rig.here.clone();
            window.rig.until("the senders read again", move |_| {
                reads(&here, SENDERS).len() > asked + 1
            });
        });
        settle(window.rt(), 3);
        assert_eq!(
            outcome(&window.rig.rt),
            Some((rules::ACCOUNTS_CHANGED.into(), "alert".into())),
            "as a body error: {body}"
        );
        assert!(row_words(&window.rig.rt, field_key(Field::From)).contains(&rules::CHOOSE.into()));
        assert!(rect_of(&window.rig.rt, SUMMARY).is_none());
        assert!(!allow_on(&window.rig.rt));
        assert!(
            live(&window.rig.rt).iter().all(|e| {
                !e.text.as_deref().unwrap_or_default().contains(private)
                    && !e.label.as_deref().unwrap_or_default().contains(private)
            }),
            "nothing the refusal named is drawn or spoken"
        );
        assert!(
            logged.iter().all(|line| !line.contains(private)),
            "{logged:?}"
        );
        // Choosing From again takes the line away and draws the sentence.
        window.choose_from();
        assert!(outcome(&window.rig.rt).is_none());
        assert!(rect_of(&window.rig.rt, SUMMARY).is_some());
        assert_eq!(window.module.requests().len(), 1);
    }
}

/// An answer lost just after the request was handed on, with this
/// computer's connection dropping meanwhile, leaves the save unknown: the
/// form says so, quietly, and stays open with Allow off for good. The
/// computer and Fonso stay held through the drop; once the connection is
/// back, the whole list owed is read over it and frees them, and nothing
/// is sent again.
#[test]
fn an_answer_lost_after_handoff_stays_unconfirmed_and_holds_the_pair_until_read_back() {
    let mut window = Window::new();
    let opening = window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    window.module.answer(Answer::Lost);
    let reply = window.module.hold_reply();
    press_allow(window.rt());
    let module = window.module.clone();
    window
        .rig
        .until("the request call", move |_| module.requests().len() == 1);
    window.rig.drop_connection();
    window.rig.idle();
    assert!(
        reserved(&window.rig.rt.state, PermissionsAt::Here),
        "it may have left"
    );
    reply.send(()).unwrap();
    window.rig.until("the loss", move |s| {
        s.data.email_save_state(opening) == SaveState::Unconfirmed
    });
    settle(window.rt(), 3);
    assert_eq!(
        outcome(&window.rig.rt),
        Some((rules::NOT_CONFIRMED.into(), "status".into()))
    );
    assert!(form_shows(&window.rig.rt.state) && !allow_on(&window.rig.rt));
    assert_eq!(
        row_words(&window.rig.rt, CANCEL),
        [rules::CLOSE],
        "the request has gone, so Cancel is named Close"
    );
    window.rig.connect_again();
    land_list(window.rt(), "here-2", &[]);
    assert!(!reserved(&window.rig.rt.state, PermissionsAt::Here));
    window.rig.idle();
    assert_eq!(
        window.rig.rt.state.data.email_save_state(opening),
        SaveState::Unconfirmed
    );
    assert!(!allow_on(&window.rig.rt), "never pressed again");
    assert_eq!(window.module.requests().len(), 1);
    assert_eq!(window.module.forwards().len(), 1);
    let close = rect_of(&window.rig.rt, CANCEL).expect("Close is drawn");
    click(window.rt(), close);
    settle(window.rt(), 2);
    assert!(
        !form_shows(&window.rig.rt.state),
        "Close closes as Cancel does"
    );
    assert_eq!(window.module.requests().len(), 1);
}

/// What stops a save before its request is handed on.
#[derive(Clone, Copy, Debug)]
enum Stop {
    /// Cancel closes the form.
    Close,
    /// Another dialog covers it.
    Cover,
    /// Ada moves to the workshop.
    Move,
    /// The computer's connection is replaced.
    Replace,
}

impl Stop {
    const ALL: [Stop; 4] = [Stop::Close, Stop::Cover, Stop::Move, Stop::Replace];

    fn apply(self, window: &mut Window, paired: bool) {
        match self {
            Stop::Close => {
                let cancel = rect_of(&window.rig.rt, CANCEL).expect("Cancel is drawn");
                click(window.rt(), cancel);
            }
            Stop::Cover => window.rt().update(|s, _| {
                let cover = super::Opened::picture(Default::default(), "");
                let first = s.windows.first_id();
                s.cover_with_reader(first, Dialog::EmailRule(Box::new(cover)), None);
            }),
            Stop::Move => window.rt().update(|s, _| {
                s.data.apply_places(
                    vec![(ADA.into(), String::new())],
                    Some(vec![place(ADA, WORKSHOP_BOX)]),
                );
            }),
            Stop::Replace if paired => {
                window.workshop.replace_session();
                // The app sees the workshop's new session before the held
                // read may answer.
                window.rig.until("the workshop's new session", |s| {
                    !s.data.email_senders_usable(WORKSHOP_BOX)
                });
            }
            Stop::Replace => {
                window.rig.drop_connection();
                window.rig.connect_again();
            }
        }
        settle(window.rt(), 3);
    }
}

/// A save held just before its request call, on this computer's route, or
/// whose senders read is held on the workshop's, sends nothing at all once
/// its form closes or is covered, its Fonso moves or its connection is
/// replaced: no request call and nothing reaching either computer, and the
/// computer and Fonso are free again. A covered form's press is gone: its
/// old Allow sending presses nothing, and the dialog over it stays.
#[test]
fn a_save_stopped_before_its_handoff_sends_nothing_on_either_route() {
    for paired in [false, true] {
        for stop in Stop::ALL {
            let mut window = Window::new();
            let opening = window.open();
            window.fill(if paired { "Workshop" } else { "This computer" });
            choose(window.rt(), Field::To, ToPick::Anyone.words());
            allow_ready(&mut window.rig);
            let token = top_of(&window.rig.rt).allow.expect("a token");
            let rule = drawn_rule(&window.rig.rt);
            window.module.answer(confirms(&saved_rows(&rule, HERE)));
            window.workshop.reply(
                "rules.add",
                bytes(&json!({ "rules": saved_rows(&rule, WORKSHOP_BOX) })),
            );
            let (handoff, read) = if paired {
                (None, Some(window.workshop.pause_reply(SENDERS)))
            } else {
                (Some(window.module.hold_handoff()), None)
            };
            let before = reads(&window.workshop, SENDERS).len();
            press_allow(window.rt());
            if paired {
                let workshop = window.workshop.clone();
                window.rig.until("the press's read", move |_| {
                    reads(&workshop, SENDERS).len() > before
                });
            } else {
                window
                    .rig
                    .until("the save waiting for its handoff", |s| saves_of(s).1 == 1);
            }
            stop.apply(&mut window, paired);
            if let Some(handoff) = handoff {
                let _ = handoff.send(());
            }
            if let Some(read) = read {
                let _ = read.send(());
            }
            window.rig.idle();
            let at = format!("{stop:?}, paired: {paired}");
            assert!(window.module.requests().is_empty(), "{at}: a request call");
            assert!(writes(&window.workshop).is_empty(), "{at}: a write");
            assert!(writes(&window.rig.here).is_empty(), "{at}: a write here");
            assert_eq!(window.workshop.changes_waiting(), 0, "{at}");
            let state = &window.rig.rt.state;
            assert_eq!(saves_of(state).0, 0, "{at}");
            assert!(!reserved(state, PermissionsAt::Here), "{at}");
            assert!(
                !reserved(state, PermissionsAt::Paired(WORKSHOP_BOX.into())),
                "{at}"
            );
            assert_ne!(
                state.data.email_save_state(opening),
                SaveState::Resolving,
                "{at}"
            );
            if let Stop::Move = stop {
                let opened = top_of(&window.rig.rt);
                assert!(
                    Field::ALL
                        .iter()
                        .all(|field| opened.form.shown(*field).is_some()),
                    "{at}: every choice stays"
                );
            }
            if let Stop::Cover = stop {
                let pressed = Rc::new(Cell::new(true));
                let out = pressed.clone();
                window
                    .rt()
                    .update(move |s, tx| out.set(s.press_email_allow(token, tx)));
                assert!(!pressed.get(), "{at}: the covered form's old press");
                let on_top = top(&window.rig.rt.state, window.rig.rt.state.windows.first_id());
                assert!(
                    on_top.is_some_and(|opened| opened.live.is_none()),
                    "{at}: the cover stays"
                );
            }
        }
    }
}

/// A window that closes, through the app's own window close, while a save
/// pressed in it waits just before its request call stops that save: no
/// request call, and the computer and Fonso are free.
#[test]
fn closing_its_window_stops_a_save_held_before_its_handoff() {
    const B: &str = "second";
    let mut window = Window::new();
    // The first window lets go of the page, so the second can show it.
    window.rt().update(|s, _| s.open_test_window(B));
    window.rt().set_window_key(Some(B));
    let opened = Rc::new(Cell::new(None));
    let out = opened.clone();
    window.rt().update(move |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(PANE), false);
        out.set(crate::panes::permissions::open_email_rule(s, PANE, tx));
    });
    let opening = opened.get().expect("the form opens in the second window");
    settle(window.rt(), 3);
    choose(window.rt(), Field::Fonso, "Ada");
    choose(window.rt(), Field::Computer, "This computer");
    let here = window.rig.here.clone();
    window.rig.until("the watch", move |_| here.watching() == 1);
    window.here_frames.send(frame("first")).unwrap();
    window.rig.ready(HERE);
    choose(window.rt(), Field::Method, "Gmail");
    window.rig.until("From offering the address", move |s| {
        top(s, opening.window).is_some_and(|opened| !opened.form.choices(Field::From).is_empty())
    });
    choose(window.rt(), Field::From, ADDRESS);
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    window.rig.until("Allow sending on", move |s| {
        top(s, opening.window).is_some_and(|opened| opened.allow.is_some())
    });
    settle(window.rt(), 2);
    let handoff = window.module.hold_handoff();
    press_allow(window.rt());
    window
        .rig
        .until("the save waiting for its handoff", |s| saves_of(s).1 == 1);
    window.rt().set_window_key(None);
    window
        .rt()
        .update(|s, _| crate::placement::forget_window(s, Some(B)));
    settle(window.rt(), 2);
    let _ = handoff.send(());
    window.rig.idle();
    assert!(window.module.requests().is_empty());
    let state = &window.rig.rt.state;
    assert_eq!(saves_of(state).0, 0);
    assert_eq!(saves_of(state).1, 0);
    assert!(!reserved(state, PermissionsAt::Here));
}

/// Return held down on the control that has the keyboard: the key's
/// repeat.
fn repeat_return(rt: &mut Runtime<App>) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Enter,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed: true,
            repeat: true,
        },
        KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        },
        None,
    );
    settle(rt, 2);
}

/// With the module holding its answer, a double click on Allow sending, a
/// held Return, a fresh Return and a screen reader's press send one
/// request. While it is out, the menus and the field under To take
/// nothing, and Cancel still closes the form; nothing is sent again.
#[test]
fn a_double_click_a_held_key_and_an_assistive_press_send_once_while_the_answer_is_held() {
    let mut window = Window::new();
    let opening = window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Domain.words());
    type_into(window.rt(), "example.com");
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    window.module.answer(confirms(&saved_rows(&rule, HERE)));
    let reply = window.module.hold_reply();
    window.rt().frame(1.);
    let rect = rect_of(&window.rig.rt, ALLOW).expect("Allow sending is drawn");
    click(window.rt(), rect);
    click(window.rt(), rect);
    let module = window.module.clone();
    window
        .rig
        .until("the request call", move |_| module.requests().len() == 1);
    window
        .rt()
        .update(|_, tx| crate::ui::focus(tx, ALLOW.to_owned()));
    settle(window.rt(), 2);
    repeat_return(window.rt());
    window.rt().key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(window.rt(), 2);
    let _ = window
        .rt()
        .accessibility_action(ALLOW, rune::accesskit::Action::Click, None);
    window.rig.idle();
    assert_eq!(window.module.requests().len(), 1);
    assert_eq!(
        window.rig.rt.state.data.email_save_state(opening),
        SaveState::Resolving
    );
    window
        .rt()
        .update(|s, tx| super::open_menu(s, Field::To, tx));
    settle(window.rt(), 2);
    assert!(
        window.rig.rt.state.windows.first().menu.is_none(),
        "the menus take nothing"
    );
    type_into(window.rt(), "x");
    assert_eq!(top_of(&window.rig.rt).typed_text(), "example.com");
    let cancel = rect_of(&window.rig.rt, CANCEL).expect("Cancel is drawn");
    click(window.rt(), cancel);
    settle(window.rt(), 2);
    assert!(!form_shows(&window.rig.rt.state), "Cancel still closes");
    reply.send(()).unwrap();
    window
        .rig
        .until("the answer taken in", |s| saves_of(s).1 == 0);
    window.rig.idle();
    assert_eq!(window.module.requests().len(), 1);
    assert_eq!(window.module.forwards().len(), 1);
}

/// The `connections.watch` subscriptions `recorder` was asked to open.
fn watches(recorder: &Recorder) -> usize {
    recorder
        .asked()
        .iter()
        .filter(|asked| asked.watch && asked.method == WATCH)
        .count()
}

/// Two windows each press for Ada on this computer while both their senders
/// reads are held. The first to be handed on lets the other go: the other
/// window's read, answering only once the save was read back, sends
/// nothing, and that window saves only on a new press of its own.
#[test]
fn of_two_windows_pressing_for_one_pair_the_first_handoff_lets_the_other_go() {
    const B: &str = "second";
    let mut window = Window::new();
    window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    let rows = saved_rows(&rule, HERE);
    window.rt().update(|s, _| s.open_test_window(B));
    window.rt().set_window_key(Some(B));
    let opened = Rc::new(Cell::new(None));
    let out = opened.clone();
    window.rt().update(move |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        out.set(crate::panes::permissions::open_email_rule(s, PANE, tx));
    });
    let second = opened.get().expect("the second window's form");
    settle(window.rt(), 3);
    for (field, words) in [
        (Field::Fonso, "Ada"),
        (Field::Computer, "This computer"),
        (Field::Method, "Gmail"),
        (Field::From, ADDRESS),
        (Field::To, ToPick::Anyone.words()),
    ] {
        choose(window.rt(), field, words);
    }
    let in_second =
        move |s: &App| top(s, second.window).is_some_and(|opened| opened.allow.is_some());
    window
        .rig
        .until("Allow sending on in the second window", in_second);
    settle(window.rt(), 2);
    let asked = reads(&window.rig.here, SENDERS).len();
    let late = window.rig.here.pause_reply(SENDERS);
    press_allow(window.rt());
    let here = window.rig.here.clone();
    window.rig.until("the second press's read", move |_| {
        reads(&here, SENDERS).len() > asked
    });
    window.rt().set_window_key(None);
    settle(window.rt(), 2);
    window.rig.here.hold();
    press_allow(window.rt());
    let here = window.rig.here.clone();
    window.rig.until("the first press's read", move |_| {
        reads(&here, SENDERS).len() > asked + 1
    });
    window.module.answer(confirms(&rows));
    window.rig.here.answer();
    window
        .rig
        .until("the first form saved and closed", |s| !form_shows(s));
    let state = &window.rig.rt.state;
    assert_eq!(
        state.data.email_save_state(second),
        SaveState::Idle,
        "let go"
    );
    assert!(
        !state
            .windows
            .get(second.window)
            .gate
            .authorized(&rule.operation(), crate::gate::now(state)),
        "its authorization is gone"
    );
    assert!(
        state.data.email_allow(second).is_none(),
        "held for the pair"
    );
    land_list(window.rt(), "here-2", &rows);
    assert!(!reserved(&window.rig.rt.state, PermissionsAt::Here));
    late.send(()).unwrap();
    window.rig.idle();
    assert_eq!(window.module.requests().len(), 1, "one save for the pair");
    assert_eq!(
        window.rig.rt.state.data.email_save_state(second),
        SaveState::Idle
    );

    window.rt().set_window_key(Some(B));
    window
        .rig
        .until("the second window's Allow again", in_second);
    settle(window.rt(), 2);
    window.module.answer(confirms(&rows));
    press_allow(window.rt());
    let module = window.module.clone();
    window.rig.until("the second window's own save", move |_| {
        module.requests().len() == 2
    });
    window.rt().set_window_key(None);
}

/// Cancel closes the form while its save is on its way, and the form opened
/// again in its place starts with nothing chosen. A list read begun before
/// the answer and a new connection change nothing: no second `rules.add`
/// goes, the new form is left as it is, and the read owed on this computer
/// after the answer shows the saved row, with the form long closed.
#[test]
fn closing_and_reopening_with_a_save_on_its_way_sends_no_second_and_the_owed_read_shows_it() {
    let mut window = Window::new();
    let first = window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    let rows = saved_rows(&rule, HERE);
    window.module.answer(confirms(&rows));
    let reply = window.module.hold_reply();
    press_allow(window.rt());
    let module = window.module.clone();
    window
        .rig
        .until("the request call", move |_| module.requests().len() == 1);
    let cancel = rect_of(&window.rig.rt, CANCEL).expect("Cancel is drawn");
    click(window.rt(), cancel);
    settle(window.rt(), 2);
    assert!(!form_shows(&window.rig.rt.state));
    let second = window.open();
    assert_ne!(second, first);

    // A read of this computer's list begins before the answer and answers
    // only after it, over a connection that has since dropped and come back.
    let stale = Rc::new(RefCell::new(None));
    let out = stale.clone();
    window.rt().update(move |s, _| {
        s.data.force_permission_read(false);
        *out.borrow_mut() = s
            .data
            .begin_permission_read(false)
            .map(|(ticket, _)| ticket);
    });
    let stale = stale.borrow_mut().take().expect("a read begins");
    window.rig.drop_connection();
    window.rig.connect_again();
    reply.send(()).unwrap();
    window
        .rig
        .until("the answer taken in", |s| saves_of(s).1 == 0);
    let old = list_reply("here-1", &[]);
    window.rt().update(move |s, _| {
        s.data
            .permission_reply_landed(stale, permissions::list_outcome_with_coverage(Ok(old)));
    });
    assert!(
        reserved(&window.rig.rt.state, PermissionsAt::Here),
        "a read begun before the answer pays nothing"
    );
    land_list(window.rt(), "here-2", &rows);
    assert!(listed_here(&window.rig.rt.state).contains(&"plxe_saved_0".to_owned()));
    assert!(!reserved(&window.rig.rt.state, PermissionsAt::Here));
    window.rig.idle();
    assert_eq!(window.module.requests().len(), 1, "no second add");
    let opened = top_of(&window.rig.rt);
    assert_eq!(opened.live, Some(second), "the new form stays");
    assert!(
        Field::ALL
            .iter()
            .all(|field| opened.form.shown(*field).is_none())
    );
    assert!(outcome(&window.rig.rt).is_none());
    assert_eq!(
        window.rig.rt.state.data.email_save_state(second),
        SaveState::Idle
    );
}

/// The route to the rules module is opened before Allow sending is enabled.
/// The module starting again while it opens leaves that handle unused, and
/// another opens over the new pin. Once Allow is on, the connection drops:
/// From is chosen again while Computer and Send with stay, and Allow is
/// off. Once it is back and From chosen again, a third handle opens on the
/// new connection, and the save goes once.
#[test]
fn a_connection_change_while_the_route_opens_or_after_leaves_that_handle_unused() {
    let mut window = Window::new();
    window.open();
    window.fill("This computer");
    let held = window.module.hold_open();
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    let module = window.module.clone();
    window
        .rig
        .until("the route opening", move |_| module.opens().len() == 1);
    window
        .rt()
        .update(|s, _| republish_rules(s, EPOCH, SPAWN + 1));
    held.send(()).unwrap();
    allow_ready(&mut window.rig);
    assert_eq!(window.module.opens(), [pin(SPAWN), pin(SPAWN + 1)]);

    let frames = window.rig.here.next_live_events(WATCH);
    let watched = watches(&window.rig.here);
    window.rig.drop_connection();
    settle(window.rt(), 3);
    assert!(row_words(&window.rig.rt, field_key(Field::From)).contains(&rules::CHOOSE.into()));
    assert!(
        row_words(&window.rig.rt, field_key(Field::Computer)).contains(&"This computer".into())
    );
    assert!(row_words(&window.rig.rt, field_key(Field::Method)).contains(&"Gmail".into()));
    assert!(!allow_on(&window.rig.rt));
    window.rig.connect_again();
    let here = window.rig.here.clone();
    window
        .rig
        .until("a new watch", move |_| watches(&here) > watched);
    frames.send(frame("again")).unwrap();
    window.rig.ready(HERE);
    window.choose_from();
    allow_ready(&mut window.rig);
    assert_eq!(
        window.module.opens().len(),
        3,
        "{:?}",
        window.module.opens()
    );
    let rule = drawn_rule(&window.rig.rt);
    window.module.answer(confirms(&saved_rows(&rule, HERE)));
    press_allow(window.rt());
    window.rig.until("the form closed", |s| !form_shows(s));
    assert_eq!(window.module.requests().len(), 1);
}

/// The workshop stops sharing what saving takes while the form reviews a
/// rule for it: Computer and Send with stay, From can't be chosen and Allow
/// is off. Once the workshop shares it again, From must be chosen anew
/// before the save, which then goes once.
#[test]
fn a_withdrawn_save_offer_clears_from_and_a_returning_one_needs_a_new_review() {
    use alfonso_core::wire::Op;
    let mut window = Window::new();
    window.open();
    window.fill("Workshop");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    let frames = window.workshop.next_live_events(WATCH);
    let watched = watches(&window.workshop);
    window.workshop.offer(&[
        Op::ConnectionsEmailSenders,
        Op::ConnectionsOverview,
        Op::ConnectionsWatch,
        Op::PermissionsList,
        Op::PermissionsRevoke,
    ]);
    window.rig.until("From let go", |s| {
        top(s, s.windows.first_id()).is_some_and(|opened| opened.form.shown(Field::From).is_none())
    });
    settle(window.rt(), 3);
    assert!(row_words(&window.rig.rt, field_key(Field::Computer)).contains(&"Workshop".into()));
    assert!(row_words(&window.rig.rt, field_key(Field::Method)).contains(&"Gmail".into()));
    assert!(row_words(&window.rig.rt, field_key(Field::From)).contains(&rules::CHOOSE.into()));
    assert!(find(&live(&window.rig.rt), field_key(Field::From)).is_some_and(|row| row.disabled));
    assert!(!allow_on(&window.rig.rt) && rect_of(&window.rig.rt, SUMMARY).is_none());

    window.workshop.offer(&[
        Op::ConnectionsEmailSenders,
        Op::ConnectionsOverview,
        Op::ConnectionsWatch,
        Op::ConnectionRuleAdd,
        Op::PermissionsList,
        Op::PermissionsRevoke,
    ]);
    let workshop = window.workshop.clone();
    window.rig.until("the workshop's new watch", move |_| {
        watches(&workshop) > watched
    });
    frames.send(frame("back")).unwrap();
    window.rig.ready(WORKSHOP_BOX);
    settle(window.rt(), 3);
    assert!(row_words(&window.rig.rt, field_key(Field::From)).contains(&rules::CHOOSE.into()));
    assert!(
        !allow_on(&window.rig.rt),
        "the old review doesn't come back"
    );
    window.choose_from();
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    window.workshop.reply(
        "rules.add",
        bytes(&json!({ "rules": saved_rows(&rule, WORKSHOP_BOX) })),
    );
    press_allow(window.rt());
    window.rig.until("the form closed", |s| !form_shows(s));
    assert_eq!(writes(&window.workshop), [rule.params()]);
}

/// A pointer goes down on Allow sending and is held while the watch tells
/// of a change and the senders now list the address on another connection:
/// From is chosen again, and the release presses nothing. Chosen again,
/// the new account saves once.
#[test]
fn a_pointer_held_while_the_senders_change_presses_nothing() {
    let mut window = Window::new();
    window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    crate::gate::take_authorized();
    let [x, y, w, h] = rect_of(&window.rig.rt, ALLOW).expect("Allow sending is drawn");
    let (x, y) = (x + w / 2., y + h / 2.);
    window.rt().frame(1.);
    window.rt().pointer_move(x, y);
    window.rt().pointer_down(x, y);
    window.rt().frame(0.);
    window.rig.here.replace_reply_when(
        SENDERS,
        json!({}),
        &senders(&[sender("gmail-replaced", ADDRESS)]),
    );
    window.here_frames.send(frame("second")).unwrap();
    window.rig.until("From chosen again", |s| {
        top(s, s.windows.first_id()).is_some_and(|opened| opened.form.shown(Field::From).is_none())
    });
    window.rt().pointer_up(x, y);
    window.rt().frame(0.);
    window.rig.idle();
    assert!(window.module.requests().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    window.choose_from();
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    assert_eq!(
        rule.params()["email"]["accounts"][0]["connection_id"],
        "gmail-replaced"
    );
    window.module.answer(confirms(&saved_rows(&rule, HERE)));
    press_allow(window.rt());
    window.rig.until("the form closed", |s| !form_shows(s));
    assert_eq!(window.module.requests().len(), 1);
}

/// A window a script drives presses nothing: a click, Return or a screen
/// reader's press on Allow sending reads nothing and sends nothing.
#[test]
fn a_window_a_script_drives_saves_nothing() {
    let mut window = Window::new();
    let opening = window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    window
        .rt()
        .update(|s, _| s.windows.first_mut().gate.look_only());
    let asked = reads(&window.rig.here, SENDERS).len();
    press_allow(window.rt());
    window
        .rt()
        .update(|_, tx| crate::ui::focus(tx, ALLOW.to_owned()));
    settle(window.rt(), 2);
    window.rt().key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    let _ = window
        .rt()
        .accessibility_action(ALLOW, rune::accesskit::Action::Click, None);
    window.rig.idle();
    assert_eq!(
        reads(&window.rig.here, SENDERS).len(),
        asked,
        "nothing read"
    );
    assert!(window.module.requests().is_empty());
    assert_eq!(
        window.rig.rt.state.data.email_save_state(opening),
        SaveState::Idle
    );
}

fn press_key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn shift_tab(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

/// Presses Tab until the control keyed `key` has the keyboard, which Tab
/// must reach within one round of the dialog.
fn tab_to(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..12 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press_key(rt, Key::Tab);
    }
    panic!(
        "Tab never reached {key}; it stands on {:?}",
        focused_key(rt)
    );
}

/// The menu row that has the keyboard: its words and its line.
fn row_on(rt: &Runtime<App>) -> Vec<String> {
    let elements = live(rt);
    let on = elements
        .iter()
        .find(|e| e.focused)
        .expect("a menu row has the keyboard");
    words_in(&elements, on)
        .into_iter()
        .filter_map(words)
        .map(str::to_owned)
        .collect()
}

fn menu_open(rt: &Runtime<App>) -> bool {
    find(&live(rt), crate::menu::SURFACE).is_some()
}

/// Chooses the row reading `choice` in `field`'s menu from the keyboard
/// alone: Tab to the field's row, `opens` to open its menu, Down to the
/// row, Return to choose it. The keyboard is then back on the field's row.
fn choose_by_keys(rt: &mut Runtime<App>, field: Field, opens: Key, choice: &str) {
    tab_to(rt, field_key(field));
    press_key(rt, opens);
    if field == Field::Fonso {
        // The fleet's list is searched: the typing names the row.
        settle(rt, 3);
        assert_eq!(focused_key(rt).as_deref(), Some(crate::ui::picker::FIELD));
        press_key(rt, Key::Text(choice.into()));
        settle(rt, 2);
        press_key(rt, Key::Enter);
        settle(rt, 3);
        assert!(find(&live(rt), crate::ui::picker::PANEL).is_none());
        assert_eq!(focused_key(rt).as_deref(), Some(field_key(field)));
        return;
    }
    for _ in 0..8 {
        if row_on(rt).iter().any(|words| words == choice) {
            press_key(rt, Key::Enter);
            settle(rt, 2);
            assert!(!menu_open(rt), "the {field:?} menu closed");
            assert_eq!(focused_key(rt).as_deref(), Some(field_key(field)));
            return;
        }
        press_key(rt, Key::Down);
    }
    panic!("the {field:?} menu never reached {choice}");
}

fn space() -> Key {
    Key::Text(" ".into())
}

/// One way through the live form, from the keyboard alone.
struct Path {
    computer: &'static str,
    /// The From row chosen, over two addresses.
    from: &'static str,
    to: ToPick,
    typed: &'static str,
    /// The key that opens each menu.
    opens: Key,
    /// The key that presses Allow sending.
    presses: Key,
    /// What the saved rule must name: how many accounts, and to whom.
    accounts: usize,
    recipients: Value,
}

/// The whole form from the keyboard, through every To choice, one address
/// and every address, and this computer and a paired one: Tab reaches each
/// row, Return, Space or Down opens its menu, Down and Return choose in it,
/// the domain or address is typed, and Return or Space on Allow sending
/// saves exactly the drawn rule once. Each field's row is a button whose
/// spoken name says the field and its choice. The keyboard is back on the
/// Permissions pane once the form closed.
#[test]
fn every_way_through_the_form_is_filled_and_saved_from_the_keyboard_alone() {
    const SECOND: &str = "second@example.test";
    let paths = [
        Path {
            computer: "This computer",
            from: ADDRESS,
            to: ToPick::Domain,
            typed: "Example.COM",
            opens: Key::Enter,
            presses: Key::Enter,
            accounts: 1,
            recipients: json!({"kind": "domain", "value": "example.com"}),
        },
        Path {
            computer: "This computer",
            from: SECOND,
            to: ToPick::Exact,
            typed: "Ana@Work.Example",
            opens: space(),
            presses: space(),
            accounts: 1,
            recipients: json!({"kind": "exact", "value": "ana@work.example"}),
        },
        Path {
            computer: "This computer",
            from: "All enabled addresses (2)",
            to: ToPick::Anyone,
            typed: "",
            opens: Key::Down,
            presses: Key::Enter,
            accounts: 2,
            recipients: json!({"kind": "anyone"}),
        },
        Path {
            computer: "Workshop",
            from: ADDRESS,
            to: ToPick::Anyone,
            typed: "",
            opens: Key::Enter,
            presses: space(),
            accounts: 1,
            recipients: json!({"kind": "anyone"}),
        },
    ];
    for path in paths {
        let at = format!("{} from {} to {:?}", path.computer, path.from, path.to);
        let mut window = Window::new();
        let (recorder, frames, machine) = window.computer(path.computer);
        let offered = senders(&[
            sender("gmail-first", ADDRESS),
            sender("gmail-second", SECOND),
        ]);
        recorder.replace_reply_when(SENDERS, json!({}), &offered);
        window.open();
        let opens = path.opens;
        choose_by_keys(window.rt(), Field::Fonso, opens.clone(), "Ada");
        choose_by_keys(window.rt(), Field::Computer, opens.clone(), path.computer);
        let watching = recorder.clone();
        window
            .rig
            .until("the watch", move |_| watching.watching() == 1);
        frames.send(frame("first")).unwrap();
        window.rig.ready(machine);
        choose_by_keys(window.rt(), Field::Method, opens.clone(), "Gmail");
        window.rig.until("From offering the addresses", |s| {
            top(s, s.windows.first_id())
                .is_some_and(|opened| !opened.form.choices(Field::From).is_empty())
        });
        choose_by_keys(window.rt(), Field::From, opens.clone(), path.from);
        choose_by_keys(window.rt(), Field::To, opens, path.to.words());
        if path.to.typed_label().is_some() {
            press_key(window.rt(), Key::Tab);
            assert_eq!(focused_key(&window.rig.rt).as_deref(), Some(TYPED), "{at}");
            press_key(window.rt(), Key::Text(path.typed.into()));
        }
        allow_ready(&mut window.rig);
        let elements = live(&window.rig.rt);
        for field in Field::ALL {
            let row = find(&elements, field_key(field)).expect("the field's row");
            assert_eq!(row.role, "button");
            assert_eq!(
                row.label.as_deref(),
                Some(top_of(&window.rig.rt).form.spoken(field).as_str())
            );
        }
        let rule = drawn_rule(&window.rig.rt);
        let params = rule.params();
        assert_eq!(params["email"]["recipients"], path.recipients, "{at}");
        assert_eq!(
            params["email"]["accounts"].as_array().map(Vec::len),
            Some(path.accounts),
            "{at}"
        );
        let rows = saved_rows(&rule, machine);
        window.module.answer(confirms(&rows));
        window
            .workshop
            .reply("rules.add", bytes(&json!({ "rules": rows })));
        tab_to(window.rt(), ALLOW);
        press_key(window.rt(), path.presses);
        window.rig.until("the form closed", |s| !form_shows(s));
        settle(window.rt(), 3);
        window.rig.idle();
        let here = window.module.requests();
        let paired = writes(&window.workshop);
        if machine == HERE {
            assert_eq!(
                here,
                [json!({ "method": "rules.add", "params": params })],
                "{at}"
            );
            assert!(paired.is_empty(), "{at}");
        } else {
            assert_eq!(paired, [params], "{at}");
            assert!(here.is_empty(), "{at}");
        }
        assert_eq!(focused_key(&window.rig.rt), Some(pane_key(PANE)), "{at}");
    }
}

/// What Tab reaches in the picture `scene`, in order: the fields top to
/// bottom, the foot, the dialog itself, where the keyboard starts, and
/// Close. A field with nothing to choose from yet, and Allow sending while
/// nothing is chosen, are passed over.
fn stops_of(scene: &str) -> Vec<&'static str> {
    let field = |field: Field| field_key(field);
    let mut stops = vec![field(Field::Fonso), field(Field::Computer)];
    if scene != "email-rule-blank" {
        stops.extend([field(Field::Method), field(Field::From)]);
    }
    stops.push(field(Field::To));
    if approved(scene).typed.is_some() {
        stops.push(TYPED);
    }
    stops.push(CANCEL);
    if scene != "email-rule-blank" {
        stops.push(ALLOW);
    }
    stops.extend([SURFACE, CLOSE_BUTTON]);
    stops
}

/// In the standard light window, Tab walks every control of every picture
/// in the order it is read and comes round again, Shift and Tab walks it
/// back, and each control shows that it has the keyboard and is whole in
/// sight. Nothing behind the dialog is reached.
#[test]
fn tab_walks_every_control_of_every_picture_in_order_and_back() {
    for &(scene, _) in SCENES {
        for size in SIZES {
            let at = format!("{scene} at {}×{}", size.0, size.1);
            let mut rt = drawn(scene, size);
            assert_eq!(
                rt.state.palette.sheet,
                Palette::of(&Theme::DEFAULT_LIGHT).sheet
            );
            if menu_open(&rt) {
                press_key(&mut rt, Key::Escape);
            }
            let stops = stops_of(scene);
            let check = |rt: &Runtime<App>, stop: &str| {
                let elements = live(rt);
                let on = elements.iter().find(|e| e.focused);
                assert_eq!(on.and_then(|e| e.key.as_deref()), Some(stop), "{at}");
                let on = on.expect("a control has the keyboard");
                assert!(on.focus_visible, "{at}: {stop} doesn't show the keyboard");
                assert!(whole(on), "{at}: {stop} isn't whole in sight");
            };
            tab_to(&mut rt, stops[0]);
            for stop in stops.iter().skip(1).chain(&stops[..1]) {
                press_key(&mut rt, Key::Tab);
                check(&rt, stop);
            }
            for stop in stops.iter().rev() {
                shift_tab(&mut rt);
                check(&rt, stop);
            }
        }
    }
}

/// In the compact window, where there is least room, Return, Space and Down
/// each open every field's menu on its checked row, whole inside the
/// window. Escape puts away the menu alone and gives the keyboard back to
/// the field's row, with nothing chosen anew; a second Escape closes the
/// dialog, also from the words under To.
#[test]
fn each_key_opens_every_menu_and_escape_goes_back_one_step_at_a_time() {
    let size = SIZES[0];
    let mut rt = drawn("email-rule-domain", size);
    let before = sentence(&rt);
    for field in Field::ALL {
        for key in [Key::Enter, space(), Key::Down] {
            let at = format!("{field:?} opened with {key:?}");
            tab_to(&mut rt, field_key(field));
            press_key(&mut rt, key);
            settle(&mut rt, 3);
            let elements = live(&rt);
            let searched = field == Field::Fonso;
            let surface = if searched {
                crate::ui::picker::PANEL
            } else {
                crate::menu::SURFACE
            };
            let menu = find(&elements, surface).unwrap_or_else(|| panic!("{at}: no menu opened"));
            assert!(inside(menu.rect, [0., 0., size.0, size.1]), "{at}");
            let shown = top_of(&rt).form.shown(field).expect("a choice").words;
            if searched {
                // The list scrolls inside itself, and its search field holds
                // the keyboard.
                assert_eq!(
                    focused_key(&rt).as_deref(),
                    Some(crate::ui::picker::FIELD),
                    "{at}"
                );
                assert!(
                    words_in(&elements, menu)
                        .into_iter()
                        .any(|e| words(e) == Some(&shown)),
                    "{at}: it shows its choice"
                );
            } else {
                for e in words_in(&elements, menu) {
                    assert_eq!(unreadable(e, menu), None, "{at}: {:?}", words(e));
                }
                assert_eq!(row_on(&rt), [shown], "{at}: it opens on its choice");
            }
            press_key(&mut rt, Key::Escape);
            settle(&mut rt, 3);
            assert!(!menu_open(&rt) && dialog_open(&rt), "{at}");
            assert!(find(&live(&rt), crate::ui::picker::PANEL).is_none(), "{at}");
            assert_eq!(focused_key(&rt).as_deref(), Some(field_key(field)), "{at}");
        }
    }
    assert_eq!(sentence(&rt), before);
    tab_to(&mut rt, TYPED);
    press_key(&mut rt, Key::Escape);
    assert!(!dialog_open(&rt), "Escape closes the dialog");
}

/// Cancel by Return and by Space, Close by Space, and Escape each close the
/// dialog from the keyboard. On a picture, Return and Space on Allow
/// sending do nothing: the input gate, which decides whether a press may
/// write, lets nothing through.
#[test]
fn cancel_close_and_escape_close_from_the_keyboard_and_a_pictures_allow_does_nothing() {
    for (stop, key) in [
        (CANCEL, Key::Enter),
        (CANCEL, space()),
        (CLOSE_BUTTON, space()),
        (field_key(Field::Fonso), Key::Escape),
    ] {
        let mut rt = drawn("email-rule-all", SIZES[0]);
        tab_to(&mut rt, stop);
        press_key(&mut rt, key.clone());
        assert!(!dialog_open(&rt), "{key:?} on {stop} left the dialog open");
    }
    let mut rt = drawn("email-rule-exact", SIZES[0]);
    crate::gate::take_authorized();
    tab_to(&mut rt, ALLOW);
    press_key(&mut rt, Key::Enter);
    press_key(&mut rt, space());
    assert!(dialog_open(&rt) && rect_of(&rt, SUMMARY).is_some());
    assert!(crate::gate::take_authorized().is_empty());
}

/// Two connections that send from one address, told apart from the keyboard
/// at each reference size: Down and Return choose the one with no name, and
/// the closed row, its spoken name and the sentence then say which it is.
/// Down again and Return choose every address, which lists each address over
/// its own line, and the sentence counts connections.
#[test]
fn the_shared_menu_is_told_apart_and_chosen_from_the_keyboard() {
    const UNNAMED: &str = "Unknown connection \u{b7} Connection ID: gmail-conn-7f3a";
    for size in SIZES {
        let mut rt = drawn("email-rule-shared", size);
        press_key(&mut rt, Key::Escape);
        tab_to(&mut rt, field_key(Field::From));
        press_key(&mut rt, Key::Enter);
        assert_eq!(row_on(&rt), ["ana@work.example", "Work Gmail"]);
        press_key(&mut rt, Key::Down);
        assert_eq!(row_on(&rt), ["ana@work.example", UNNAMED]);
        press_key(&mut rt, Key::Enter);
        assert_eq!(
            row_words(&rt, field_key(Field::From)),
            ["From", "ana@work.example", UNNAMED]
        );
        assert_eq!(
            find(&live(&rt), field_key(Field::From)).and_then(|row| row.label.clone()),
            Some(format!("From: ana@work.example, {UNNAMED}"))
        );
        assert_eq!(
            sentence(&rt),
            format!(
                "Ada can send email through Gmail on Studio from ana@work.example ({UNNAMED}) \
                 to anyone without asking."
            )
        );
        press_key(&mut rt, Key::Enter);
        assert_eq!(
            row_on(&rt),
            ["ana@work.example", UNNAMED],
            "it opens on the choice"
        );
        press_key(&mut rt, Key::Down);
        assert_eq!(row_on(&rt), ["All enabled addresses (2)"]);
        press_key(&mut rt, Key::Enter);
        assert_eq!(
            row_words(&rt, "email-rule-included"),
            [
                "Included",
                "ana@work.example",
                "Work Gmail",
                "ana@work.example",
                UNNAMED
            ]
        );
        assert_eq!(
            sentence(&rt),
            "Ada can send email through Gmail on Studio from both connections listed above to \
             anyone without asking."
        );
        tab_to(&mut rt, ALLOW);
        let elements = live(&rt);
        assert!(find(&elements, ALLOW).is_some_and(|allow| whole(allow) && allow.focus_visible));
    }
}

/// A live list may be longer than any reference picture: with sixteen addresses
/// the From menu of the compact window stays inside it and scrolls, Down brings
/// each row whole into sight, and the last one still chooses every address.
/// With seventeen, that last row is drawn but the keyboard passes it over.
#[test]
fn a_longer_from_menu_scrolls_and_the_keyboard_reaches_every_row() {
    for count in [16, 17] {
        let mut rt = drawn("email-rule-all", SIZES[0]);
        let window = rt.state.windows.first_id();
        let serial = top_of(&rt).serial;
        rt.update(move |s, _| {
            let opened = find_mut(s, window, serial).expect("the dialog");
            let mut offer = opened.form.offer().clone();
            let gmail = &mut offer.computers[0].methods[1];
            let first = gmail.senders.list().expect("a list")[0].clone();
            let many = (0..count)
                .map(|at| {
                    let mut sender = first.clone();
                    sender.account = EmailAccount::Gmail {
                        connection_id: format!("gmail-conn-{at}"),
                        address: format!("person-{at}@work.example"),
                        credential_id: format!("oauth:{at}"),
                        account_id: format!("google-subject-{at}"),
                    };
                    sender
                })
                .collect();
            gmail.senders = Senders::read(many);
            opened.form.refresh(offer);
        });
        settle(&mut rt, 3);
        tab_to(&mut rt, field_key(Field::From));
        press_key(&mut rt, Key::Enter);
        let all = format!("All enabled addresses ({count})");
        {
            let elements = live(&rt);
            let menu = find(&elements, crate::menu::SURFACE).expect("the menu");
            let last = words_in(&elements, menu)
                .into_iter()
                .find(|e| words(e) == Some(all.as_str()))
                .expect("the last row is drawn");
            assert!(
                !whole(last),
                "the menu {:?} has no need to scroll: its last row is at {:?}",
                menu.rect,
                last.rect
            );
        }
        for at in 0..count {
            assert_eq!(row_on(&rt), [format!("person-{at}@work.example")]);
            let elements = live(&rt);
            let menu = find(&elements, crate::menu::SURFACE).expect("the menu");
            assert!(inside(menu.rect, [0., 0., SIZES[0].0, SIZES[0].1]));
            let on = elements.iter().find(|e| e.focused).expect("a row");
            assert!(whole(on), "row {at} of {count} isn't whole in sight");
            press_key(&mut rt, Key::Down);
        }
        if count == 16 {
            assert_eq!(row_on(&rt), [all]);
            press_key(&mut rt, Key::Enter);
            assert!(sentence(&rt).contains(" from all 16 addresses listed above to anyone "));
        } else {
            assert_ne!(
                row_on(&rt),
                std::slice::from_ref(&all),
                "seventeen can't be chosen at once"
            );
            let elements = live(&rt);
            let menu = find(&elements, crate::menu::SURFACE).expect("the menu");
            assert!(
                words_in(&elements, menu)
                    .into_iter()
                    .any(|e| words(e) == Some(all.as_str())),
                "it is still drawn"
            );
        }
    }
}

/// How a control looks, apart from its words: its height, corners, fill,
/// edge and lettering.
fn look(rt: &Runtime<App>, key: &str) -> impl PartialEq + std::fmt::Debug + use<> {
    let elements = live(rt);
    let control = find(&elements, key).unwrap_or_else(|| panic!("{key} is drawn"));
    let words = words_in(&elements, control)
        .into_iter()
        .next()
        .map(|words| (words.text_style.clone(), words.text_color));
    (
        control.rect[3],
        control.radius,
        control.fill,
        control.border_color,
        control.role,
        words,
    )
}

/// The dialog has no look of its own. Its ground and edge, Cancel and Close
/// look as they do in the dialog that removes a permission
/// (`crate::dialog::permission_review`), and Allow sending as the main button
/// of the dialog that renames a page (`crate::dialog::rename_page`). It names
/// no shortcut key of its own, and every key named round it, as in the
/// reference pictures, stands in the app's shared box for one (`ui::key_cap`)
/// in the theme's own colours.
#[test]
fn the_dialogs_controls_and_the_key_boxes_round_it_are_the_shared_ones() {
    let size = SIZES[1];
    let review = {
        let scene = crate::panes::permissions::scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "permission-results-all")
            .expect("the scene of the dialog that removes a permission")
            .1;
        let mut rt = window_of(size);
        rt.update(move |s, _| scene(s));
        settle(&mut rt, 8);
        rt
    };
    let mut rename = window_of(size);
    rename.update(|s, _| crate::dialog::rename_page::open(s, crate::state::FIRST));
    settle(&mut rename, 4);
    let edge = |rt: &Runtime<App>| {
        let elements = live(rt);
        let surface = find(&elements, SURFACE).expect("a dialog");
        (surface.radius, surface.fill, surface.border_color)
    };
    for &(scene, _) in SCENES {
        let rt = drawn(scene, size);
        assert_eq!(edge(&rt), edge(&review), "{scene}");
        assert_eq!(
            look(&rt, CANCEL),
            look(&review, crate::dialog::permission_review::CANCEL),
            "{scene}"
        );
        assert_eq!(
            look(&rt, CLOSE_BUTTON),
            look(&review, CLOSE_BUTTON),
            "{scene}"
        );
        if scene != "email-rule-blank" {
            assert_eq!(look(&rt, ALLOW), look(&rename, "rename-page"), "{scene}");
        }
        let elements = live(&rt);
        let inside_dialog = format!("{}/", find(&elements, SURFACE).expect("a dialog").path);
        let mut named = Vec::new();
        for cap in elements
            .iter()
            .filter(|e| e.test_id.as_deref() == Some(KEY_CAP_ID))
        {
            assert!(
                !cap.path.starts_with(&inside_dialog),
                "{scene}: {}",
                cap.path
            );
            let palette = &rt.state.palette;
            // The bar at the bottom only tints its keys.
            let in_the_bar = cap.path.contains("/status-keys/");
            let (fill, border) = if in_the_bar {
                (palette.ink.alpha(0.05), None)
            } else {
                (palette.raised, Some(palette.control_rule))
            };
            assert_eq!(cap.fill, fill, "{scene}: {}", cap.path);
            assert_eq!(cap.border_color, border, "{scene}: {}", cap.path);
            named.extend(words_in(&elements, cap).into_iter().filter_map(words));
        }
        for key in ["x", "e", "Tab", "g"] {
            assert!(named.contains(&key), "{scene} names no {key}: {named:?}");
        }
    }
}

/// A screen reader's press on Allow sending, which names its button, saves
/// once.
#[test]
fn a_screen_readers_press_on_allow_sending_saves_once() {
    let mut window = Window::new();
    window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    let elements = live(&window.rig.rt);
    let allow = find(&elements, ALLOW).expect("Allow sending");
    assert_eq!(allow.role, "button");
    let rule = drawn_rule(&window.rig.rt);
    window.module.answer(confirms(&saved_rows(&rule, HERE)));
    // The computer asks the person first; the press after that saves.
    crate::source::screen_reader::played::person_agrees(window.rt());
    for _ in 0..2 {
        assert!(window.module.requests().is_empty());
        assert!(
            window
                .rt()
                .accessibility_action(ALLOW, rune::accesskit::Action::Click, None)
        );
        settle(window.rt(), 3);
    }
    window.rig.until("the form closed", |s| !form_shows(s));
    assert_eq!(window.module.requests().len(), 1);
}

/// The service confirms a save after another dialog covered its form: the
/// form no longer draws exactly what was pressed, so nothing closes. The
/// covering dialog stays on top with the keyboard where it was, and the
/// form under it shows again, still open, with Allow sending off for good.
#[test]
fn a_confirmation_after_the_form_was_covered_closes_nothing_and_moves_no_focus() {
    let mut window = Window::new();
    let opening = window.open();
    window.fill("This computer");
    choose(window.rt(), Field::To, ToPick::Anyone.words());
    allow_ready(&mut window.rig);
    let rule = drawn_rule(&window.rig.rt);
    window.module.answer(confirms(&saved_rows(&rule, HERE)));
    let reply = window.module.hold_reply();
    press_allow(window.rt());
    let module = window.module.clone();
    window
        .rig
        .until("the request call", move |_| module.requests().len() == 1);
    window.rt().update(|s, _| {
        let cover = super::Opened::picture(Default::default(), "");
        let first = s.windows.first_id();
        s.cover_with_reader(first, Dialog::EmailRule(Box::new(cover)), None);
    });
    settle(window.rt(), 3);
    let focus = focused_key(&window.rig.rt);
    reply.send(()).unwrap();
    window
        .rig
        .until("the answer taken in", |s| saves_of(s).1 == 0);
    settle(window.rt(), 3);
    assert_eq!(
        window.rig.rt.state.data.email_save_state(opening),
        SaveState::Confirmed { current: false }
    );
    let on_top = top(&window.rig.rt.state, window.rig.rt.state.windows.first_id());
    assert!(
        on_top.is_some_and(|opened| opened.live.is_none()),
        "the covering dialog stays"
    );
    assert_eq!(focused_key(&window.rig.rt), focus, "the keyboard stays");
    window.rt().update(|s, _| {
        let first = s.windows.first_id();
        s.close_dialog(first);
    });
    settle(window.rt(), 3);
    assert_eq!(top_of(&window.rig.rt).live, Some(opening), "still open");
    window.rig.idle();
    assert!(!allow_on(&window.rig.rt) && outcome(&window.rig.rt).is_none());
    assert_eq!(window.module.requests().len(), 1);
}
