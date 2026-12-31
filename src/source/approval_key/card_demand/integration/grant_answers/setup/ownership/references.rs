//! The permission review's footer for first-use setup, drawn from the grant
//! driver's own states over the Permissions page, in the seven reference states of
//! that footer (14 reference pictures, which aren't in this repository), each at
//! 980x640 and 1280x800 points and two pixels a point.
//!
//! Each window stands over the same page as the reference pictures: the Permissions
//! page's offline scene, the sample's Alfonsos and asks, and a clock that stands
//! still at the served cards' creation. The review is the served card listed over
//! the route it was filed on and opened as the reference pictures open it. Its
//! footer is whatever the driver projects after synthetic recorders answered its
//! reads and writes: nothing reaches a real computer, key or service.
//!
//! Every run checks the footer's words, spoken labels, marks, geometry and the
//! contrast of its notes against the picture's own ground. With
//! `ALFONSO_PERMISSION_REFERENCES` naming the folder that holds the 14 reference
//! pictures, each picture must also equal its reference picture pixel for pixel
//! once both are decoded: the same size and the same RGBA bytes, with no tolerance.
//! The reference pictures word times in Madrid, so that run needs
//! `TZ=Europe/Madrid`. One reference state (a request too long to confirm here) was
//! made over a short card that fits, so only its pinned footer is compared, with
//! the footer of a real review that can't fit; that review's own body and geometry
//! are checked apart. With `ALFONSO_PERMISSION_PICTURES` naming a folder, each
//! picture is written to its `grant-setup-native-references` folder, beside one
//! that marks where it differs from its reference picture.

use std::path::{Path, PathBuf};

use alfonso_core::approval_registration::Permission;
use alfonso_core::wire::computers::Device;
use rune::Runtime;
use sha2::{Digest, Sha256};

use super::native::{assert_footer_whole, assert_later_last, element, footer_words, served_case};
use super::*;
use crate::dialog::one_holder::By;
use crate::panes::ask_dialog::permission_scenes;
use crate::screen_tests::gpu::Pictures;
use crate::source::approval_key::card_demand::integration::grant_answers::keys as keyboard;
use crate::source::approval_key::grant::setup::StatusNote;

mod reviewed;

/// The folder holding the reference pictures, when this run compares them.
const REFERENCES: &str = "ALFONSO_PERMISSION_REFERENCES";
/// The folder pictures are written to, when this run writes them.
const PICTURES: &str = "ALFONSO_PERMISSION_PICTURES";

/// Each reference picture by its file name and SHA-256, so only those exact files
/// are compared.
const DRAWINGS: [(&str, &str); 14] = [
    (
        "1-local-first-use-980.png",
        "76ce57ab3918d2f5051f1d02389a6478692d1be44a9c609b2cf068ecb40f047b",
    ),
    (
        "1-local-first-use-1280.png",
        "ca9fb708ff383f4aa00035777637c0032c13af4572891cb0c9fc86541fd81e53",
    ),
    (
        "2-paired-first-use-980.png",
        "66d246519dcde7ccaee6adc6a09d791bc510a5c613f256472f81ad8c44afff0e",
    ),
    (
        "2-paired-first-use-1280.png",
        "af2c85ecf38e853e1be79169759e8014ebf898673c9d12ea11221de403c321ce",
    ),
    (
        "3-setting-up-980.png",
        "7f89e6b6b9c931cd921bd47121c3ca14148668ca290829e06a4b7e9228d4dba7",
    ),
    (
        "3-setting-up-1280.png",
        "f69b47684c4d5d2f84e4c28a0d9b6327c90d3bf92aa55bd0eefd2b0631211695",
    ),
    (
        "4-reply-lost-980.png",
        "5a9090db6e3c363ff81cc91be392279000e57cf8e4ad3203a1b0639e1724d55e",
    ),
    (
        "4-reply-lost-1280.png",
        "b3ab666c0978e6bcc7aeaae2b1cfb5fe46b445b95bd08b78b34d25ff5b93adff",
    ),
    (
        "5-cannot-fit-980.png",
        "bf0d38d58c530608c9eb28fb589c306f98eea02f13bcbf14d0f9b868400733b4",
    ),
    (
        "5-cannot-fit-1280.png",
        "d446d9321aab766dd61586d26c6f3d5e46ebfb6035ac74fca99a15d0be724773",
    ),
    (
        "6-ready-980.png",
        "2535851661ef1c09c9459208d59c86266796986506e6de4e4efcc3e53fc01c88",
    ),
    (
        "6-ready-1280.png",
        "3714af944ba4b1a3d8b358b99b5862272b84fce7bbabb6e401e10c3945dc27e5",
    ),
    (
        "7-keep-37-end-980.png",
        "abb5a180db08592247e1240384555a07f65665ff3f82a98ba0c76780935ec348",
    ),
    (
        "7-keep-37-end-1280.png",
        "48674e9c79480629f303aaf2614af7096541140a8d0b186720c389325d71a004",
    ),
];

/// The reference window sizes in points, each drawn at [`SCALE`] pixels a point.
const SIZES: [(u32, u32); 2] = [(980, 640), (1280, 800)];
const SCALE: u32 = 2;

/// The name the reference pictures give the paired computer the request was filed
/// on, as the Computers list names it.
const FILED_ON: &str = "Portable";

const FOOT: &str = "approval-foot";
const BODY: &str = "approval-card-scroll";
const NOTE: &str = "permission-setup-note";
const LATER_KEY: &str = "permission-later";
const MARK: &str = "permission-check-mark";
const VERIFY: &str = "Verify it\u{2019}s you";
const LATER: &str = "A listed computer may apply this approval later without asking again.";
const CANNOT_FIT: &str = "This computer can\u{2019}t show the whole request when you verify it\u{2019}s you. Use another device to approve it.";

/// What a state's window must keep alive: its recorders and daemon.
type Kept = Vec<Box<dyn std::any::Any>>;

/// Drives a window over the backdrop to one state.
type Drive = fn(&mut Window, &tokio::runtime::Runtime) -> Kept;

/// One reference state: its name, how the driver is brought to its state, whether
/// the review is scrolled to its end, and the footer's words.
struct Drawing {
    name: &'static str,
    drive: Drive,
    end: bool,
    /// Only the pinned footer is compared with the reference picture; the review itself
    /// is a different one.
    footer_only: bool,
    words: &'static [&'static str],
}

const LOCAL_FIRST: &str =
    "Set up approvals on this computer first. You\u{2019}ll still need to choose Allow.";
const PAIRED_FIRST: &str =
    "Set up approvals for Portable first. You\u{2019}ll still need to choose Allow.";
const FINISH: &str = "Verify it\u{2019}s you to finish setup.";
const REPLY_LOST: &str = "Portable didn\u{2019}t confirm setup. Check before trying again.";

const STATES: [Drawing; 7] = [
    Drawing {
        name: "1-local-first-use",
        drive: local_first_use,
        end: false,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            "Set up approvals",
            VERIFY,
            "1",
            "Decline",
            "2",
            LOCAL_FIRST,
        ],
    },
    Drawing {
        name: "2-paired-first-use",
        drive: paired_first_use,
        end: false,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            "Set up approvals",
            VERIFY,
            "1",
            "Decline",
            "2",
            PAIRED_FIRST,
        ],
    },
    Drawing {
        name: "3-setting-up",
        drive: setting_up,
        end: false,
        footer_only: false,
        words: &["YOUR ANSWER", "Setting up\u{2026}", "Decline", "2", FINISH],
    },
    Drawing {
        name: "4-reply-lost",
        drive: reply_lost,
        end: false,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            "Check again",
            "1",
            "Decline",
            "2",
            REPLY_LOST,
        ],
    },
    Drawing {
        name: "5-cannot-fit",
        drive: cannot_fit,
        end: false,
        footer_only: true,
        words: &["YOUR ANSWER", "Decline", "2", CANNOT_FIT],
    },
    Drawing {
        name: "6-ready",
        drive: ready,
        end: false,
        footer_only: false,
        words: &["YOUR ANSWER", "Allow", VERIFY, "1", "Decline", "2"],
    },
    Drawing {
        name: "7-keep-37-end",
        drive: keep_ready,
        end: true,
        footer_only: false,
        words: &[
            "YOUR ANSWER",
            "Keep all 37 permissions",
            VERIFY,
            "1",
            "Decline",
            "2",
            LATER,
        ],
    },
];

/// Opens the review listed under [`ID`] in the first window as the reference
/// pictures open it.
fn open_itself(w: &mut Window) {
    w.rt.update(|s, _| {
        let window = s.windows.first_id();
        assert!(crate::panes::ask_dialog::open(s, By::Itself(window), ID));
    });
}

/// Waits for `ready`, and says what the driver drew and what the daemon was
/// asked if it never comes.
#[track_caller]
fn waits(w: &mut Window, daemon: &Daemon, what: &str, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        w.rt.frame(0.);
        if ready(w.state()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "never saw {what}: the driver draws {:?}; the daemon was asked {:?}",
            drawn(w.state()),
            daemon.calls()
        );
        thread::sleep(Duration::from_millis(2));
    }
}

/// Names paired computer A as the reference pictures do, in the Computers list the
/// daemon gave.
fn name_filing_computer(w: &mut Window) {
    w.rt.update(|s, _| {
        s.data
            .computers
            .inventory
            .as_mut()
            .expect("the daemon's list of computers")
            .devices
            .push(Device {
                fingerprint: A.into(),
                name: Some(FILED_ON.into()),
                platform: None,
                class: "computer".into(),
                trust: None,
                tunnel: "established".into(),
                carrier: None,
                last_seen: None,
                shares: None,
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            });
    });
}

fn kept(daemon: Daemon, there: Option<Arc<Recorder>>) -> Kept {
    let mut kept: Kept = vec![Box::new(daemon)];
    kept.extend(there.map(|there| Box::new(there) as Box<dyn std::any::Any>));
    kept
}

/// Filed here, with approvals off here.
fn local_review(w: &mut Window, daemon: &Daemon) {
    w.list(None, &[ID]);
    open_itself(w);
    waits(w, daemon, "Off on the local filing route", |s| {
        offer(s) == Some((GrantSetupAction::Local, HERE.into()))
    });
}

/// Filed on paired computer A, whose status read answers `reply`, with
/// `record` listed and open.
fn paired_review(w: &mut Window, daemon: &Daemon, reply: Vec<u8>, record: &Value) -> Arc<Recorder> {
    name_filing_computer(w);
    let there = recorder();
    there.reply(PAIRED, reply);
    there.reply(VAULT, br#"{"status":"stored"}"#.to_vec());
    w.rt.update(|s, _| links(s, &there, None));
    waits(w, daemon, "ordinary paired registration status", |s| {
        settled(s, A)
    });
    let body = list_of(record);
    w.rt.update(|s, _| assert_eq!(list_reply(s, Some(A), &body), ID));
    open_itself(w);
    there
}

fn local_first_use(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    local_review(w, &daemon);
    kept(daemon, None)
}

fn paired_first_use(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let there = paired_review(w, &daemon, off(), &card(ID));
    waits(w, &daemon, "Off on the paired filing route", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    kept(daemon, Some(there))
}

/// Setup started from the person's own number key, so no pointer rests on
/// the footer, and waiting on this computer's registration.
fn setting_up(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    local_review(w, &daemon);
    settle_gate(w);
    keyboard::physical_number(w, '1');
    waits(w, &daemon, "setup under way", |s| {
        setup(s) == Some(Setup::SettingUp)
    });
    kept(daemon, None)
}

/// Paired setup whose confirmation reply was lost on its way back, with the
/// status read after it failing, so the outcome stays unknown.
fn reply_lost(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    daemon.record.lock().unwrap().lose_confirm = true;
    let there = paired_review(w, &daemon, off(), &card(ID));
    waits(w, &daemon, "Off on the paired filing route", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    settle_gate(w);
    keyboard::physical_number(w, '1');
    waits(w, &daemon, "a setup whose reply was lost", |s| {
        setup(s)
            == Some(Setup::CheckAgain(StatusNote::Paired(
                Permission::SetupUnconfirmed,
            )))
    });
    kept(daemon, Some(there))
}

fn cannot_fit(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    name_filing_computer(w);
    let there = recorder();
    there.reply(PAIRED, off());
    w.rt.update(|s, _| links(s, &there, None));
    waits(w, &daemon, "ordinary paired registration status", |s| {
        settled(s, A)
    });
    let body = super::super::too_wide();
    w.rt.update(|s, _| assert_eq!(list_reply(s, Some(A), &body), ID));
    open_itself(w);
    waits(w, &daemon, "the oversized review", |s| {
        setup(s) == Some(Setup::CannotFit)
    });
    kept(daemon, Some(there))
}

fn ready(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let positive = positive(&w.approval);
    let there = paired_review(w, &daemon, positive, &card(ID));
    waits(w, &daemon, "Allow", allow);
    kept(daemon, Some(there))
}

fn keep_ready(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let positive = positive(&w.approval);
    let there = paired_review(w, &daemon, positive, &served_case("keep-existing-37-rows"));
    waits(w, &daemon, "Keep", allow);
    kept(daemon, Some(there))
}

/// Whether the reference pictures are compared in this run: their folder, after
/// each picture there is checked against its expected SHA-256.
fn references() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os(REFERENCES)?);
    for (file, approved) in DRAWINGS {
        let bytes = std::fs::read(folder.join(file))
            .unwrap_or_else(|error| panic!("{REFERENCES}: {file} doesn't read: {error}"));
        assert_eq!(
            hex::encode(Sha256::digest(&bytes)),
            approved,
            "{REFERENCES}: {file} is not the approved drawing"
        );
    }
    Some(folder)
}

/// The pixels of the element rect `[x, y, w, h]`, in points, as columns
/// and rows from and to: `[left, top, right, bottom]`.
fn pixels([x, y, w, h]: [f32; 4]) -> [usize; 4] {
    let at = |points: f32| (points * SCALE as f32).round().max(0.) as usize;
    [at(x), at(y), at(x + w), at(y + h)]
}

/// WCAG's relative luminance of a pixel's sRGB colour.
fn luminance([r, g, b]: [u8; 3]) -> f32 {
    let linear = |v: u8| {
        let v = f32::from(v) / 255.;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The colour most of `area` is painted in, which is the ground its words
/// stand on, read from the picture `rgba` `wide` pixels wide.
fn ground(rgba: &[u8], wide: usize, [left, top, right, bottom]: [usize; 4]) -> [u8; 3] {
    let mut counts = std::collections::HashMap::<[u8; 3], usize>::new();
    for row in top..bottom {
        for column in left..right {
            let at = (row * wide + column) * 4;
            *counts
                .entry([rgba[at], rgba[at + 1], rgba[at + 2]])
                .or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|&(colour, count)| (count, colour))
        .map(|(colour, _)| colour)
        .expect("a note covers some pixels")
}

/// Each note in the footer against the ground the picture shows under it:
/// every one reads at 4.5:1 at least. Gives what was measured.
fn note_contrast(w: &Window, name: &str, rgba: &[u8], wide: usize) -> Vec<String> {
    [NOTE, LATER_KEY, "permission-challenge"]
        .into_iter()
        .filter_map(|key| {
            let line = element(w, key)?;
            let words = super::native::inside(w, key)
                .into_iter()
                .find(|element| element.text.is_some())
                .unwrap_or_else(|| panic!("{name}: {key} shows no words"));
            assert!(words.wrap, "{name}: {key} doesn't wrap");
            let ink = words.text_color.expect("words have a colour");
            let under = ground(rgba, wide, pixels(line.rect));
            let (a, b) = (ink.luminance(), luminance(under));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            let under = format!("#{:02x}{:02x}{:02x}", under[0], under[1], under[2]);
            assert!(
                ratio >= 4.5,
                "{name}: {key} reads at {ratio:.2}:1 on its ground {under}"
            );
            Some(format!("{key} {} on {under} {ratio:.2}:1", ink.hex()))
        })
        .collect()
}

/// How the picture `native` differs from the reference picture `drawn`, both `wide`
/// pixels wide, within `area` (`[left, top, right, bottom]`): the number of pixels
/// whose RGBA differ and the box they fall in.
fn differences(
    native: &[u8],
    drawn: &[u8],
    wide: usize,
    [left, top, right, bottom]: [usize; 4],
) -> (usize, Option<[usize; 4]>) {
    let mut count = 0;
    let mut within: Option<[usize; 4]> = None;
    for row in top..bottom {
        for column in left..right {
            let at = (row * wide + column) * 4;
            if native[at..at + 4] != drawn[at..at + 4] {
                count += 1;
                let [l, t, r, b] = within.get_or_insert([column, row, column, row]);
                *l = (*l).min(column);
                *t = (*t).min(row);
                *r = (*r).max(column);
                *b = (*b).max(row);
            }
        }
    }
    (count, within)
}

/// The picture `native` with every pixel that differs from the reference `drawn`
/// within `area` painted magenta, to show where they part.
fn marked(native: &[u8], drawn: &[u8], wide: usize, area: [usize; 4]) -> Vec<u8> {
    let mut marked = native.to_vec();
    let [left, top, right, bottom] = area;
    for row in top..bottom {
        for column in left..right {
            let at = (row * wide + column) * 4;
            if native[at..at + 4] != drawn[at..at + 4] {
                marked[at..at + 4].copy_from_slice(&[255, 0, 255, 255]);
            }
        }
    }
    marked
}

/// Compares the picture `rgba` of `drawing` at `size` with its reference picture in
/// `folder`, writing a marked copy to `pictures` where they differ. Gives whether
/// they match and what was found.
fn compare(
    w: &Window,
    drawing: &Drawing,
    (width, height): (u32, u32),
    rgba: &[u8],
    folder: &Path,
    pictures: Option<&Path>,
) -> (bool, String) {
    let file = format!("{}-{width}.png", drawing.name);
    let drawn = image::open(folder.join(&file))
        .unwrap_or_else(|error| panic!("{file} doesn't decode: {error}"))
        .into_rgba8();
    let (wide, high) = (width * SCALE, height * SCALE);
    if drawn.dimensions() != (wide, high) {
        return (
            false,
            format!("{file}: {:?} pixels, not {wide}x{high}", drawn.dimensions()),
        );
    }
    let drawn = drawn.into_raw();
    let wide = wide as usize;
    // The reference picture of a request that can't fit was made over a shorter card
    // that fits, so only its pinned footer is compared, where the real one stands: the
    // dialog is as tall either way.
    let (area, what) = if drawing.footer_only {
        let foot = pixels(element(w, FOOT).expect("the footer").rect);
        (foot, format!("footer {foot:?}"))
    } else {
        ([0, 0, wide, high as usize], "whole picture".to_owned())
    };
    let (count, within) = differences(rgba, &drawn, wide, area);
    // A positive control: the same comparison against another state's reference
    // picture finds pixels that differ.
    let other = DRAWINGS
        .iter()
        .map(|(file, _)| *file)
        .find(|other| other.ends_with(&format!("-{width}.png")) && !other.starts_with(drawing.name))
        .expect("another drawing at this size");
    let control = image::open(folder.join(other))
        .unwrap_or_else(|error| panic!("{other} doesn't decode: {error}"))
        .into_rgba8()
        .into_raw();
    assert_ne!(
        differences(rgba, &control, wide, area).0,
        0,
        "{file}: the picture equals {other} as well"
    );
    if count == 0 {
        return (true, format!("{file}: {what}: identical RGBA"));
    }
    if let Some(folder) = pictures {
        rune::render::write_png(
            &folder.join(format!("{}-{width}-differs.png", drawing.name)),
            width * SCALE,
            height * SCALE,
            &marked(rgba, &drawn, wide, area),
        )
        .expect("the marked picture");
    }
    (
        false,
        format!("{file}: {what}: {count} pixels differ, within {within:?}"),
    )
}

/// The review that can't fit, checked on its own: the dialog stands in
/// the window, the long computer name wraps whole in the body, and the
/// footer stays pinned outside the scrolling body.
fn assert_oversized_body(w: &Window, name: &str, (width, height): (u32, u32)) {
    let dialog = element(w, crate::dialog::SURFACE).expect("the dialog");
    let [x, y, wide, high] = dialog.rect;
    assert!(
        x >= 0. && y >= 0. && x + wide <= width as f32 && y + high <= height as f32,
        "{name}: the dialog at {:?} leaves the window",
        dialog.rect
    );
    let foot = element(w, FOOT).expect("the footer");
    assert!(
        !foot.path.split('/').any(|part| part == BODY),
        "{name}: the footer scrolls with the body"
    );
    let long = "\u{e9}".repeat(65);
    let label = super::native::inside(w, "permission-computer-0")
        .into_iter()
        .find(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|text| text.contains(&long))
        })
        .unwrap_or_else(|| panic!("{name}: the long computer name is not drawn"));
    assert!(!label.text_cut, "{name}: the long name is cut");
}

/// What a footer shows, says and where: every word in drawn order, then each
/// control, note and mark by key.
#[derive(Debug, PartialEq)]
struct Seen {
    words: Vec<String>,
    parts: Vec<Part>,
}

/// One control, note or mark of a footer: its key, role, spoken label, box
/// and whether its words wrap.
#[derive(Debug, PartialEq)]
struct Part {
    key: &'static str,
    role: &'static str,
    label: Option<String>,
    rect: [f32; 4],
    wraps: Option<bool>,
}

/// The keys of everything [`Seen`] records apart from the words.
const PARTS: [&str; 10] = [
    FOOT,
    "permission-setup-action",
    "permission-setup-cancel",
    "permission-answer-1",
    "permission-answer-2",
    "permission-challenge",
    NOTE,
    LATER_KEY,
    "permission-status",
    MARK,
];

fn seen(w: &Window) -> Seen {
    Seen {
        words: footer_words(w),
        parts: PARTS
            .into_iter()
            .filter_map(|key| {
                let part = element(w, key)?;
                let wraps = super::native::inside(w, key)
                    .into_iter()
                    .find_map(|element| element.text.is_some().then_some(element.wrap));
                Some(Part {
                    key,
                    role: part.role,
                    label: part.label,
                    rect: part.rect,
                    wraps,
                })
            })
            .collect(),
    }
}

/// What [`check`] found for one state at one size.
struct Checked {
    /// The picture equals its reference picture, or wasn't compared.
    same: bool,
    found: String,
    seen: Seen,
    /// Each note's ink and the ground under it, with their contrast.
    contrast: Vec<String>,
}

/// Draws `drawing` at `size` from the real driver over the backdrop, in the warm
/// theme when `warm` says so, checks what it shows and says, and compares it with
/// its reference picture when this run compares them. The reference pictures are of
/// the light theme only.
fn check(
    drawing: &Drawing,
    (width, height): (u32, u32),
    warm: bool,
    references: Option<&Path>,
    pictures: Option<&Path>,
) -> Checked {
    let name = format!(
        "{}-{width}{}",
        drawing.name,
        if warm { "-warm" } else { "" }
    );
    let runtime = daemon_runtime();
    let mut rt: Runtime<App> =
        crate::screen_tests::window_at_scale((width as f32, height as f32), SCALE as f32);
    // One renderer for the window's whole life, from its first frame, so
    // every glyph it uploaded is there for the picture.
    let mut renderer = Pictures::sized(width * SCALE, height * SCALE);
    renderer.capture(&mut rt);
    rt.update(|s, _| {
        permission_scenes::backdrop(s);
        if warm {
            s.pick_theme(alfonso_core::appearance::Theme::Warm);
        }
    });
    rt.frame(0.);
    let mut w = Window::over(rt);
    let kept = (drawing.drive)(&mut w, &runtime);
    // Wait for the real driver's footer, then freeze this frame for the
    // picture. A late fleet reply could otherwise replace the Fonsos in
    // the permission scene while the renderer uploads its glyphs.
    let until = Instant::now() + Duration::from_secs(8);
    while footer_words(&w) != drawing.words {
        assert!(
            Instant::now() < until,
            "{name}: driver drew {:?}",
            footer_words(&w)
        );
        w.rt.frame(0.);
        thread::sleep(Duration::from_millis(2));
    }
    w.rt.poll = None;
    w.rt.update(|s, _| permission_scenes::sample_with(s, ID));
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    renderer.capture(&mut w.rt);
    if drawing.end {
        permission_scenes::to_end(&mut w.rt);
    }
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(w.state().sample(), "{name}: the page left the sample");
    assert_eq!(footer_words(&w), drawing.words, "{name}: the footer");
    assert_footer_whole(&w, &name);
    assert_later_last(&w);
    assert_eq!(
        element(&w, MARK).is_some(),
        drawing.words.contains(&VERIFY),
        "{name}: the mark of this computer's check"
    );
    if drawing.footer_only {
        assert_oversized_body(&w, &name, (width, height));
    }
    // The picture after a frame with nothing new, so every glyph the last
    // change brought is already uploaded.
    renderer.capture(&mut w.rt);
    let rgba = renderer.capture(&mut w.rt);
    let contrast = note_contrast(&w, &name, &rgba, (width * SCALE) as usize);
    if let Some(folder) = pictures {
        std::fs::create_dir_all(folder).expect("the pictures' folder");
        rune::render::write_png(
            &folder.join(format!("{name}.png")),
            width * SCALE,
            height * SCALE,
            &rgba,
        )
        .expect("the picture");
    }
    let (same, found) = match references.filter(|_| !warm) {
        Some(folder) => {
            permission_scenes::assert_madrid(&w.rt);
            compare(&w, drawing, (width, height), &rgba, folder, pictures)
        }
        None => (true, format!("{name}: not compared")),
    };
    let seen = seen(&w);
    drop(kept);
    Checked {
        same,
        found: format!("{found}; notes: {contrast:?}"),
        seen,
        contrast,
    }
}

/// The folder this run writes pictures to, if any.
fn pictures() -> Option<PathBuf> {
    std::env::var_os(PICTURES)
        .map(|folder| PathBuf::from(folder).join("grant-setup-native-references"))
}

#[test]
fn verification_words_signed_card_keeps_its_check_with_every_setting() {
    let runtime = daemon_runtime();
    let rt = crate::screen_tests::window_of((1280., 800.));
    let mut w = Window::over(rt);
    let _kept = ready(&mut w, &runtime);
    assert!(footer_words(&w).iter().any(|word| word == VERIFY));
    for setting in ["app_only", "no_prompt", "prompt"] {
        w.rt.update(|s, _| crate::source::verification_words::pictured(&mut s.data, setting));
        w.rt.frame(0.);
        assert!(
            footer_words(&w).iter().any(|word| word == VERIFY),
            "{setting}"
        );
    }
}

#[test]
fn the_real_driver_draws_each_reference_state_at_both_sizes() {
    let references = references();
    let pictures = pictures();
    let mut results = Vec::new();
    for drawing in &STATES {
        for size in SIZES {
            results.push(check(
                drawing,
                size,
                false,
                references.as_deref(),
                pictures.as_deref(),
            ));
        }
    }
    for checked in &results {
        println!("{}", checked.found);
    }
    if references.is_some() {
        let differ: Vec<&String> = results
            .iter()
            .filter(|checked| !checked.same)
            .map(|checked| &checked.found)
            .collect();
        println!(
            "{} of {} drawings identical",
            results.len() - differ.len(),
            results.len()
        );
        assert!(
            differ.is_empty(),
            "pictures differ from their drawings: {differ:#?}"
        );
    }
}

/// The warm theme has no reference pictures. Each state there shows and says the
/// same as in the light theme, in the same places and with the same wrapping, and
/// every note still reads at 4.5:1 at least on the ground the warm picture shows
/// under it, which is not the light one's.
#[test]
fn the_warm_theme_shows_each_drawn_state_alike_with_readable_notes() {
    let pictures = pictures();
    for drawing in &STATES {
        for size in SIZES {
            let light = check(drawing, size, false, None, None);
            let warm = check(drawing, size, true, None, pictures.as_deref());
            let name = format!("{}-{}", drawing.name, size.0);
            assert_eq!(warm.seen, light.seen, "{name}: the warm footer");
            if !light.contrast.is_empty() {
                assert_ne!(warm.contrast, light.contrast, "{name}: still light");
            }
            println!("{name} warm: {:?}", warm.contrast);
        }
    }
}
