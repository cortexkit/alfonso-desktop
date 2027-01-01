//! How the review dialog draws: the package's mark, name, publisher and
//! version, then what stands in place of a review (checking, saving, or
//! why there is none) or the review itself, block by block as core lays it
//! out, then each computer's result once the choice is saved; the foot
//! names Return and Esc, with Cancel (or Close, or Done) and Install.
//!
//! Every block is one of the app's existing parts: the approval sheet's
//! cards, captions, disclosures and source view, the Sign-ins & keys rows
//! for what a package needs connected, and the approval card's lists to
//! pick from. A frame only reads the app; what a press does is decided
//! again when it is handled ([`super::install_pressed`]).

use alfonso_core::panes::catalog::approval;
use alfonso_core::panes::catalog::review::present::{self, Block, Fact, FlowView};
use alfonso_core::panes::catalog::review::{
    self as rules, Compared, Disclosure as Shown, Drawn, NewAccess, Noun, Operation, Point, View,
    picks,
};
use alfonso_core::panes::computer_check;
use alfonso_core::phrases::Sentences as _;
use alfonso_core::phrases::capitalized;
use alfonso_core::spoken;
use alfonso_core::wire::cloud_catalog::browse::Kind;
use alfonso_core::wire::consent::Source;
use rune::{Cursor, El, Tx, col, row, text};

use super::{ACT, BODY_KEY, CANCEL, Disclosure, INSTALL, Opened};
use crate::dialog::{BODY_TAB, Foot, Frame, Ground, Head, Hint, Weight, foot_action};
use crate::icons;
use crate::panes::ask_dialog::approval_view::{self as sheet, sections};
use crate::panes::catalog::mark;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, GROUP_BELOW, PACKAGE_DIALOG, PACKAGE_DIALOG_COMPACT, PACKAGE_ICON, PACKAGE_LOGO,
    PACKAGE_LOGO_NARROW, PACKAGE_META_ICON, PACKAGE_NARROW, PACKAGE_POINT, PACKAGE_POINT_ICON,
    PAGE, RADIUS_CARD, REVIEW_CARD_INSET, REVIEW_VALUE_COLUMN, S2, S4, S6, S8, S10, S12, S16, TEXT,
    TITLE,
};
use crate::ui::tick::tick_box;

/// The Tab order of the review's own controls, the lists to pick from and
/// the Sign-ins & keys rows: after the head, before the foot.
const TAB: i32 = BODY_TAB;

mod plugin;
mod update;
pub(super) mod update_all;
mod used_by;

#[cfg(test)]
pub(crate) use plugin::PLUGIN_TITLE_TEST;

/// How far a line of text that stands outside any panel sits inside the
/// panels' edge, as the captions over them do, so that panels and tiles
/// share one left edge and every free line of text another, 4 pt inside.
/// The approval card keeps the same rule.
pub(super) const LINE_INSET: f32 = S4;

/// A line of text that stands outside any panel: a lead under the
/// heading, or a note under a group.
fn free_line(s: &App, value: &str, ink: rune::Color) -> El {
    words(s, value, BODY, ink).px(LINE_INSET)
}

/// The room between the review's blocks: closer below the narrow
/// breakpoint.
fn gap(narrow: bool) -> f32 {
    if narrow { S6 } else { S10 }
}

/// A section of the review: its caption over its card, the group spacing
/// apart.
fn under_heading(heading: El, card: El) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(GROUP_BELOW)
        .child(heading)
        .child(card)
}

/// The review over a window `window_width` points wide.
pub(crate) fn draw(s: &InWindow, opened: &Opened, window_width: f32) -> Frame {
    // A first sign-in with the person's own app that a row of the review
    // opened stands in the review's place until it ends.
    if let Some(step) = crate::panes::sign_ins::card_setup_frame(s, s.id(), opened.opening_id()) {
        return step;
    }
    let p = &s.palette;
    let catalog = &s.data.cloud_catalog;
    let attempts = &catalog.reviews.attempts;
    let outstanding = opened
        .dialog
        .attempt_key()
        .and_then(|key| attempts.get(key))
        .is_some_and(|attempt| attempt.state == rules::AttemptState::Sent);
    let waiting = outstanding
        .then_some(opened.waiting_install.as_ref())
        .flatten();
    let (view, pending, drawn) = match waiting {
        Some((view, drawn)) => (view.clone(), None, drawn.clone()),
        None => super::shown(s, opened),
    };
    let operation = opened.dialog.opening().operation;
    let local = operation == Operation::ApproveHere;
    let narrow = window_width < PACKAGE_NARROW;
    let id = opened.opening_id();
    let setup = view.point.as_ref().and_then(|point| {
        if super::remote::fingerprint(&opened.dialog).is_some()
            || !opened.dialog.can_resume_after_setup()
        {
            return None;
        }
        use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};
        let line = crate::ui::setup_offer::cannot_ask(
            s,
            presence_words(PRESENCE_UNAVAILABLE).unwrap_or(""),
            &point.label,
        );
        line.button.then_some(line)
    });
    let reviewed = if waiting.is_some() {
        opened.dialog.approved()
    } else {
        opened.dialog.reviewed()
    }
    .filter(|_| view.review);
    let noun = reviewed.map_or_else(
        || kind_noun(s, &view.package),
        |shown| Noun::of_review(&shown.review().subject.kind),
    );
    // A skill reviewed alone for installing, and every dialog that shows
    // no review, stands at the compact width; a review of anything more, an
    // approval's review, and the computers a saved choice is ready on, at
    // the full one.
    // An approval's review stands at the full width whatever it holds.
    let full = view.saved.is_some() || (reviewed.is_some() && (noun != Noun::Skill || local));
    let width = if full {
        PACKAGE_DIALOG
    } else {
        PACKAGE_DIALOG_COMPACT
    };
    let gap = gap(narrow);
    let update = reviewed.filter(|_| operation == Operation::Update);
    let changes =
        update.is_some_and(|shown| opened.details_tab.as_ref() != Some(&shown.review().review_id));
    let mut body = col()
        // The frame scrolls the whole review. If the body shrinks instead,
        // long reviews paint below the footer with no scroll range.
        .key(BODY_KEY)
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .px(S16)
        .pb(S12)
        .gap(gap)
        .children(view.banner.as_ref().map(|banner| {
            let mut facts = banner.facts.clone();
            facts.extend(banner.closing.map(str::to_owned));
            callout(
                s,
                "catalog-review-changed",
                &banner.label,
                &facts.join("\n"),
            )
        }))
        .child(identity(s, opened, &view, noun, narrow));
    if let Some(shown) = update {
        body = body.child(update::tabs(s, shown, changes));
    }
    if let Some(point) = view.point.as_ref().filter(|_| setup.is_none()) {
        let act = move |s: &mut App, act, tx: &mut Tx| super::act_pressed(s, id, act, tx);
        body = body.child(point_line(s, point, ACT, act));
    }
    if let Some(pending) = &pending {
        body = body.child(pending_line(s, opened, pending));
    }
    if let Some(saved) = &view.saved {
        // A later install can replace the result in the Catalog sidebar,
        // but this dialog still belongs to the request that opened it.
        let rows = opened
            .dialog
            .key()
            .and_then(|key| attempts.get(key))
            .and_then(|attempt| {
                let attempt = attempt.of_package(&view.package);
                super::results::attempt(s, opened, &attempt, narrow)
            });
        // A saved choice's computers speak for themselves under the
        // package; an approval's receipt says first what it approved.
        body = body
            .children(local.then(|| free_line(s, saved, p.ink_2)))
            .children(crate::panes::sign_ins::connect_after_install(
                s,
                &opened.dialog,
                TAB,
            ))
            .children(rows);
    }
    // The ticks of a review that is shown can give permissions that only
    // the person's signature gives.
    let signing = super::signed::signing(s, opened);
    super::signed::keep_drawn(s, opened, &signing);
    let approvals = view
        .confirm
        .as_ref()
        .and_then(|_| super::signed::setup(s, s.id(), opened, &signing));
    let revision = opened.lasting.setup_drawn.keep(approvals.as_ref());
    let signs = reviewed.is_some() && signing.checks() && approvals.is_none();
    let mut foot = foot(
        s,
        id,
        operation,
        &view,
        (drawn, waiting.is_some()),
        signs,
        approvals.as_ref().map(|offer| (offer, revision)),
    );
    if let Some(shown) = reviewed.filter(|_| view.confirm.is_some()) {
        if let Some(note) = approvals
            .as_ref()
            .map(|offer| offer.note.clone())
            .or_else(|| super::signed::note(opened, &signing))
        {
            foot.note = Some(note);
            foot.note_wraps = true;
        }
        if approvals.is_none() {
            foot.under = super::signed::under(&signing, shown);
        }
    }
    if let Some(shown) = reviewed.filter(|_| local) {
        let mut blocks = approval::blocks(shown, opened.computer());
        present::note_open_approvals(
            blocks.iter_mut().filter_map(|block| match block {
                approval::Block::Plugin(plugin) => Some(plugin),
                _ => None,
            }),
            super::approval_note::effective(s, opened),
            super::approval_note::version(s, opened),
        );
        for (at, block) in blocks.iter().enumerate() {
            body = body.child(spaced(
                approval_block(s, opened, shown, at, block, narrow),
                block_is_caption(block),
                gap,
            ));
        }
    } else if let Some(shown) = reviewed {
        let mut blocks = if changes {
            present::update::changes(shown, noun)
        } else {
            present::blocks(shown, operation, noun)
        };
        present::note_open_approvals(
            blocks.iter_mut().filter_map(|block| match block {
                Block::Plugin(plugin) => Some(plugin),
                _ => None,
            }),
            super::approval_note::effective(s, opened),
            super::approval_note::version(s, opened),
        );
        let usage = if changes {
            present::update::use_line(&blocks)
        } else {
            None
        };
        if usage.is_some() {
            blocks.truncate(blocks.len() - 2);
        }
        let connected = connected_on_cards(s, shown, &blocks);
        // A caption stands over the block after it, the group spacing
        // apart, and the two stand the review's gap from what comes before.
        let mut caption: Option<El> = None;
        for (at, block) in blocks.iter().enumerate() {
            // Keep the reason beside the disabled button on a narrow
            // plugin review. It remains visible when the list scrolls.
            if narrow
                && noun == Noun::Plugin
                && let Block::Callout(warning) = block
                && warning.label == rules::ACCESS_UNCHECKED
                && warning.body.is_none()
                && view.confirm.as_ref().is_some_and(|c| !c.enabled)
                && foot.fits_note(width.min(window_width - 2. * S16), &warning.label)
            {
                foot.note = Some(warning.label.clone());
                foot.note_key = Some("catalog-review-callout-access");
                foot.note_ink = Some(p.ask_ink);
                continue;
            }
            // Every need is connected and shown on its card's Address row:
            // the section to connect them has nothing left to say.
            if connected.is_some() && matches!(block, Block::Connections(_)) {
                continue;
            }
            let element = self::block(
                s,
                opened,
                shown,
                at,
                block,
                narrow,
                connected.as_deref().unwrap_or_default(),
            );
            if matches!(block, Block::Caption(_)) {
                body = body.children(caption.replace(element));
                continue;
            }
            body = body.child(match caption.take() {
                Some(heading) => under_heading(heading, element),
                None => element,
            });
        }
        body = body.children(caption);
        if changes {
            body = body.child(update::notes(s, shown));
            if let Some((line, users)) = usage {
                body = body.child(used_by::strip(s, &line, &users, narrow));
            }
        }
    }
    if let Some(line) = setup {
        foot.note = None;
        foot.over = Some(crate::ui::setup_offer::element(
            s,
            "catalog-review-setup-operator-prompt",
            &line,
            |note| words(s, note, BODY, p.page_warning),
        ));
    }
    let mut head = Head::new(s, view.heading.clone());
    if local {
        // A long computer name in the heading wraps onto a second line
        // rather than being cut.
        let room = width.min(window_width - 2. * S16) - HEAD_ROOM;
        let one_line = fits(&view.heading, room);
        head = head.wrap_title().title_on_two_lines(!one_line);
    }
    head.close_on_return = true;
    Frame {
        width,
        label: view.heading,
        ground: Ground::Flat(p.paper),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// The room a dialog's head takes from its title: its padding on both
/// sides, the gap before the close button, and the button.
const HEAD_ROOM: f32 = S16 + S12 + 10. + 28.;

/// Whether `heading`, in the head's title type, fits the head's `room` on
/// one line.
fn fits(heading: &str, room: f32) -> bool {
    room > 0. && rune::text::measure(heading, &[], TITLE, None).0 <= room + 0.5
}

fn block_is_caption(block: &approval::Block<'_>) -> bool {
    matches!(block, approval::Block::Caption(_))
}

/// `element`, a block of the review; a caption keeps the full group
/// spacing below it when compact cards sit closer together.
fn spaced(element: El, caption: bool, gap: f32) -> El {
    if caption && gap < GROUP_BELOW {
        // Compact cards sit closer together, but a heading still clears the
        // first card's fill by the full group spacing.
        col().w_full().pb(GROUP_BELOW - gap).child(element)
    } else {
        element
    }
}

/// The noun of a package by the kind the catalog lists it as.
fn kind_noun(s: &App, name: &str) -> Noun {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|package| package.name == name)
        .map_or(Noun::Package, |package| Noun::of_catalog(package.kind))
}

/// The catalog's kind for a noun, for the package's mark.
fn noun_kind(noun: Noun) -> Kind {
    match noun {
        Noun::Skill => Kind::Skill,
        Noun::Flow => Kind::Flow,
        Noun::Persona => Kind::Persona,
        Noun::Plugin => Kind::Plugin,
        Noun::MemoryPack => Kind::MemoryProfile,
        Noun::Ability => Kind::Ability,
        Noun::Package => Kind::Other,
    }
}

fn words(s: &App, value: &str, style: rune::TextStyle, ink: rune::Color) -> El {
    sheet::words(s, value, style, ink)
}

/// The package under review: its mark and title, and under them one line
/// with its publisher and version, or both versions of an update. Where a
/// title stands for the package, its exact name is in that line's tooltip
/// and in what a screen reader says of it.
fn identity(s: &InWindow, opened: &Opened, view: &View, noun: Noun, narrow: bool) -> El {
    let p = &s.palette;
    let logo = if narrow {
        PACKAGE_LOGO_NARROW
    } else {
        PACKAGE_LOGO
    };
    let reviewed = opened.dialog.reviewed();
    let title = reviewed
        .filter(|shown| {
            let subject = &shown.review().subject;
            subject.name == view.package && subject.version == view.version
        })
        .and_then(present::release_title)
        .or_else(|| listed_title(s, &view.package, &view.version))
        // The Catalog may list another release by now; its title is still
        // more use to a person than the package's name.
        .or_else(|| part_title(s, &view.package));
    let local = opened.dialog.opening().operation == Operation::ApproveHere;
    // An approval here, and a saved choice's result, name the publisher
    // this computer's installed list gives the selected release, while no
    // checked review is shown.
    let origin = reviewed
        .and_then(|shown| shown.assessment().line(&view.package))
        .map(|line| line.origin.clone())
        .or_else(|| {
            let rows = s.data.cloud_catalog.installed.as_ref()?.read()?;
            (local || view.saved.is_some())
                .then(|| approval::installed_publisher(rows, &view.package, &view.version))
                .flatten()
        });
    let meta = |value: &str| words(s, value, TEXT, p.ink_3);
    let from_whom = match &origin {
        Some(origin) if origin.first_party => "CortexKit".to_owned(),
        Some(origin) => origin.scope.clone(),
        None => capitalized(noun.word()),
    };
    let publisher = if origin.as_ref().is_some_and(|origin| origin.first_party) {
        row()
            .center_y()
            .gap(S4)
            .child(icon(&icons::CIRCLE_CHECK, PACKAGE_META_ICON, p.ink_3).a11y_hidden())
            .child(meta(&from_whom).nowrap())
    } else {
        row().child(meta(&from_whom))
    };
    // A shown review of an update names both versions here; every other
    // heading names its version alone.
    let from = reviewed
        .filter(|_| view.review)
        .and_then(present::updated_from);
    let versions = present::meta_versions(&view.version, from);
    let exact = title.map(|_| view.package.as_str());
    let spoken = std::iter::once(from_whom.as_str())
        .chain(exact)
        .chain([versions.as_str()])
        .collect::<Vec<_>>()
        .join(", ");
    // The publisher keeps the separator at its end, so a line too narrow for
    // both breaks after it. A part breaks inside itself only when it is
    // wider than a whole line.
    let line = row()
        .key(META)
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .role("group")
        .label(spoken)
        .help(exact.unwrap_or_default())
        .child(
            row().min_w(0.).shrink().center_y().child(publisher).child(
                text("\u{b7}")
                    .font(TEXT)
                    .color(p.ink_3)
                    .px(S4)
                    .a11y_hidden(),
            ),
        )
        .child(row().min_w(0.).shrink().child(meta(&versions)));
    row()
        .key("catalog-review-identity")
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(mark::draw(
            s,
            noun_kind(noun),
            mark::listed_digest(s, &view.package),
            mark::Mark::ReviewHead(logo),
        ))
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .child(words(s, title.unwrap_or(&view.package), PAGE, p.ink))
                .child(line),
        )
}

/// The title the public listing gives exactly this release, for the dialog
/// once its review is gone: what the person installed keeps the name it had
/// when they pressed Install. A listing of another release gives none.
fn listed_title<'a>(s: &'a App, package: &str, version: &str) -> Option<&'a str> {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|listed| listed.name == package && listed.version == version)
        .and_then(|listed| listed.title.as_deref())
        .filter(|title| !title.trim().is_empty() && *title != package)
}

/// The title the Catalog gives the package `name`: in its public list,
/// whatever version that names by now, or in what is installed here.
fn part_title<'a>(s: &'a App, name: &str) -> Option<&'a str> {
    let catalog = &s.data.cloud_catalog;
    let listed = catalog
        .packages
        .iter()
        .flatten()
        .find(|listed| listed.name == name)
        .and_then(|listed| listed.title.as_deref());
    listed
        .or_else(|| {
            let rows = catalog.installed.as_ref()?.read()?;
            rows.iter().find(|row| row.name == name)?.title.as_deref()
        })
        .filter(|title| !title.trim().is_empty() && *title != name)
}

/// A name with its version, or whatever else stands quietly behind it, on
/// one baseline. Where both don't fit on one line, each keeps a line of its
/// own.
fn name_and_version(s: &App, name: &str, version: &str, exact: Option<&str>) -> El {
    let p = &s.palette;
    row()
        .min_w(0.)
        .shrink()
        .flex_wrap()
        .items_baseline()
        .help(exact.unwrap_or_default())
        .child(words(s, name, TITLE, p.ink).pr(S6).test_id(PART_NAME_TEST))
        .child(words(s, version, TEXT, p.ink_3).test_id(PART_VERSION_TEST))
}

/// A part of the review by its name and version. A screen reader hears its
/// exact name too, where a title stands in its place.
fn part(s: &App, name: &present::PartName) -> El {
    name_and_version(s, &name.name, &name.version, name.exact.as_deref())
        .role("group")
        .label(name.spoken())
}

/// The key of the line under the review's title.
pub(crate) const META: &str = "catalog-review-meta";

/// The key of the box that allows the new access of the flow `package`.
pub(crate) fn allow_key(package: &str) -> String {
    format!("catalog-review-allow-{package}")
}

/// What a flow may do that it couldn't before, in the box of a warning, with
/// the tick that allows it. A press anywhere on it ticks.
fn new_access(s: &InWindow, id: u64, access: &NewAccess, allowed: bool) -> El {
    let p = &s.palette;
    let title = format!("Allow more access for {}", access.title);
    let spoken = access.lines.iter().flat_map(|line| {
        let exact = line.exact.as_deref();
        [Some(line.words.as_str()), exact].into_iter().flatten()
    });
    let spoken = std::iter::once(title.as_str()).chain(spoken);
    let spoken = spoken.collect::<Vec<_>>().sentences();
    let package = access.package.clone();
    let line = row()
        .key(allow_key(&access.package))
        .role("checkbox")
        .label(spoken)
        .checked(allowed)
        .focusable(true)
        .tab_index(TAB)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S10)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.ask_wash)
        .child(col().pt(1.).child(tick_box(p, allowed, true)))
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S4)
                .child(words(s, &title, TITLE, p.ask_ink))
                .children(access_lines(s, access))
                .a11y_hidden(),
        );
    crate::ui::pressable(line, move |s: &mut App, tx: &mut Tx| {
        super::allow(s, id, &package, tx)
    })
}

fn access_lines<'a>(s: &'a App, access: &'a NewAccess) -> impl Iterator<Item = El> + 'a {
    access.lines.iter().map(|line| {
        col()
            .min_w(0.)
            .child(words(s, &line.words, BODY, s.palette.ink))
            .children(
                line.exact
                    .as_deref()
                    .map(|exact| words(s, exact, TEXT, s.palette.ink_3)),
            )
    })
}

/// A box that warns: its label, and the lines under it.
fn callout(s: &InWindow, key: &str, label: &str, body: &str) -> El {
    let p = &s.palette;
    col()
        .key(key.to_owned())
        .w_full()
        .min_w(0.)
        .gap(S4)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.ask_wash)
        .role("status")
        .label(if body.is_empty() {
            label.to_owned()
        } else {
            format!("{label}. {body}")
        })
        .child(
            row()
                .min_w(0.)
                .center_y()
                .gap(S8)
                .child(icon(&icons::CIRCLE_ALERT, PACKAGE_ICON, p.ask_ink).a11y_hidden())
                .child(crate::ui::refusal_text(
                    label,
                    !s.windows.get(s.id()).gate.looks_only(),
                    |text| words(s, text, TITLE, p.ask_ink),
                )),
        )
        .children((!body.is_empty()).then(|| words(s, body, BODY, p.ask_ink)))
}

/// The line in place of a review: a mark (a spinner while something is
/// under way), what it says and the quiet line under it, and the one
/// control that recovers, where there is one: keyed `key`, its press
/// carried out by `press`.
fn point_line(
    s: &InWindow,
    point: &Point,
    key: &'static str,
    press: impl Fn(&mut App, rules::Act, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let mark = if point.busy {
        &icons::LOADER_CIRCLE
    } else if point.label == rules::words::LOST || point.act == Some(rules::Act::CheckStatus) {
        &icons::CIRCLE_QUESTION_MARK
    } else {
        &icons::CIRCLE_ALERT
    };
    let act = point.act.map(|act| {
        let words = act.words();
        crate::ui::pressable(
            super::super::command(p, words, action::Weight::Plain, Size::Form, true)
                .key(key)
                .tab_index(TAB),
            move |s: &mut App, tx: &mut Tx| press(s, act, tx),
        )
    });
    sheet::panel(p)
        .key("catalog-review-point")
        .min_h(PACKAGE_POINT)
        .px(S12)
        .py(S10)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S10)
                .role("status")
                .label(match &point.aside {
                    Some(aside) => format!("{} {aside}", point.label),
                    None => point.label.clone(),
                })
                .child(icon(mark, PACKAGE_POINT_ICON, p.info).a11y_hidden())
                .child(
                    col()
                        .min_w(0.)
                        .shrink()
                        .grow(1.)
                        .gap(S4)
                        .child(crate::ui::refusal_text(
                            &point.label,
                            !s.windows.get(s.id()).gate.looks_only(),
                            |text| words(s, text, TITLE, p.ink),
                        ))
                        .children(
                            point
                                .aside
                                .as_deref()
                                .map(|aside| words(s, aside, TEXT, p.ink_3)),
                        ),
                )
                .children(act),
        )
}

const SEARCH: &str = "catalog-filter-fonsos";
const FONSOS: &str = "catalog-fonso-list";

/// The key of `part` of the list `list`. A review can ask about several
/// plugins one by one, each in a list with a search of its own.
fn in_list(part: &str, list: &str) -> String {
    match list.strip_prefix("alfonsos") {
        Some(more) => format!("{part}{more}"),
        None => format!("{part}-{list}"),
    }
}

fn clear_search(s: &mut App, id: u64, list: &str, tx: &mut Tx) {
    if let Some(crate::dialog::Dialog::CatalogReview(opened)) =
        s.windows.get_mut(tx.window_key()).dialog.as_mut()
        && opened.opening_id() == id
    {
        opened.queries.remove(list);
        tx.scroll_page(in_list(FONSOS, list), -1_000);
        crate::ui::focus(tx, in_list(SEARCH, list));
    }
}

/// Filter the list, never the choices that the review will submit.
fn fonso_list(
    s: &InWindow,
    opened: &Opened,
    section: &alfonso_core::panes::ask_dialog::approval::picks::ShownSection<'_>,
    narrow: bool,
) -> El {
    use crate::ui::scale::{
        LABEL, PACKAGE_PICK_NARROW_ROWS, PACKAGE_PICK_ROW, PACKAGE_PICK_ROWS, PACKAGE_PICK_SEARCH,
        RADIUS_CONTROL, S24,
    };
    use rune_kit::ScrollBar as _;
    let p = &s.palette;
    let id = opened.opening_id();
    let window = s.id();
    let part = |name: &str| in_list(name, section.key);
    let nothing_typed = rune::TextEdit::default();
    let query = opened.queries.get(section.key).unwrap_or(&nothing_typed);
    let (shown, count) = picks::matching(section, &query.text);
    let filtering = !query.text.is_empty();
    let (edited, escaped, cleared) = (
        section.key.to_owned(),
        section.key.to_owned(),
        section.key.to_owned(),
    );
    let scrolled = part(FONSOS);
    // Keep the search and footer still as each keystroke changes the list.
    let rows = if narrow {
        PACKAGE_PICK_NARROW_ROWS
    } else {
        PACKAGE_PICK_ROWS
    };
    let height = section.options.len().min(rows) as f32 * PACKAGE_PICK_ROW;
    let field = row()
        .w_full()
        .h(PACKAGE_PICK_SEARCH)
        .center_y()
        .gap(S8)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet_2)
        .child(icon(&icons::SEARCH, S16, p.ink_3).a11y_hidden())
        .child(
            rune::text_input(query, BODY)
                .key(part(SEARCH))
                .label("Search Fonsos")
                .single_line()
                .placeholder("Search Fonsos", p.ink_3)
                .color(p.ink)
                .caret(p.ink, p.text_selection)
                .min_w(0.)
                .grow(1.)
                .tab_index(TAB)
                .on_input_change(move |_: &mut App, tx: &mut Tx| {
                    tx.scroll_page(scrolled.clone(), -1_000)
                })
                .on_input_key(move |s: &mut App, ev, tx| {
                    if ev.key == rune::Key::Escape && filtering && ev.mods == rune::Mods::default()
                    {
                        if !tx.key_repeat() {
                            clear_search(s, id, &escaped, tx);
                        }
                        return true;
                    }
                    ev.key == rune::Key::Enter
                })
                .on_edit(move |s: &mut App| {
                    s.editor_or_spare(|s| match s.windows.get_mut(window).dialog.as_mut() {
                        Some(crate::dialog::Dialog::CatalogReview(o)) if o.opening_id() == id => {
                            Some(o.queries.entry(edited.clone()).or_default())
                        }
                        _ => None,
                    })
                }),
        )
        .children(filtering.then(|| {
            crate::ui::pressable(
                row()
                    .key(part("catalog-filter-clear"))
                    .role("button")
                    .label("Clear search")
                    .focusable(true)
                    .tab_index(TAB)
                    .cursor(Cursor::Pointer)
                    .size(S24, S24)
                    .center()
                    .child(icon(&icons::CIRCLE_X, S16, p.ink_2).a11y_hidden()),
                move |s, tx| clear_search(s, id, &cleared, tx),
            )
        }));
    let mut list = col().w_full().min_w(0.).shrink_by(0.);
    if shown.is_empty() {
        list = list.child(
            words(s, "No matching Fonsos.", BODY, p.ink_2)
                .key(part("catalog-no-fonsos"))
                .py(S8),
        );
    }
    for opt in shown {
        let agent = s.model.agent(opt.id);
        let key = section.key.to_owned();
        let option = opt.id.to_owned();
        let line = row()
            .w_full()
            .min_w(0.)
            .center_y()
            .h(PACKAGE_PICK_ROW)
            .gap(S10)
            .px(S4)
            .hover(p.sheet_2)
            .key(format!("approval-pick-{key}-{option}"))
            .role("checkbox")
            .label(opt.label.to_owned())
            .checked(opt.picked)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .tab_index(TAB)
            .child(tick_box(p, opt.picked, true))
            .children(agent.map(|a| crate::ui::avatar(s, a, 24.).a11y_hidden()))
            .child(
                text(opt.label.to_owned())
                    .font(BODY)
                    .color(p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            );
        list = list.child(crate::ui::pressable(
            line,
            move |s: &mut App, tx: &mut Tx| super::pick(s, id, &key, &option, tx),
        ));
    }
    let scroller = col()
        .key(part(FONSOS))
        .role("group")
        .label(section.label.to_owned())
        .w_full()
        .h(height)
        .scroll(rune::ScrollSpec::default())
        .child(list)
        .scroll_bar(&s.kit);
    sheet::panel(p)
        .w_full()
        .min_w(0.)
        .padding(S12)
        .gap(S8)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(S10)
                .child(
                    text(section.label.to_owned())
                        .font(TITLE)
                        .color(p.ink)
                        .grow(1.)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(
                    text(count.clone())
                        .key(part("catalog-fonso-count"))
                        .role("status")
                        .label(count)
                        .font(LABEL)
                        .color(p.ink_2)
                        .nowrap(),
                ),
        )
        // The service's note under the question, as one quiet line.
        .children(
            section
                .note
                .map(|note| words(s, note, TEXT, p.ink_3).key(part("catalog-fonso-note"))),
        )
        .child(field)
        .child(col().h(height).w_full().child(scroller))
}

/// The addresses whose Address rows on the review's plugin cards say
/// "Connected" in place of the "Connect what it needs" section, once the
/// vault has said every need is connected ([`present::connected_on_cards`]).
fn connected_on_cards<'b>(
    s: &InWindow,
    shown: &rules::Reviewed,
    blocks: &'b [Block<'_>],
) -> Option<Vec<&'b str>> {
    let needs = blocks.iter().find_map(|block| match block {
        Block::Connections(needs) => Some(alfonso_core::connect::review_needs(needs)),
        _ => None,
    })?;
    let rows: Vec<_> = needs
        .iter()
        .filter_map(|need| crate::panes::sign_ins::connect_row_of(s, s.id(), need))
        .collect();
    present::connected_on_cards(blocks, shown.assessment(), &needs, &rows)
}

/// One block of the review. `connected` are the addresses whose rows on a
/// plugin card say "Connected".
fn block(
    s: &InWindow,
    opened: &Opened,
    shown: &rules::Reviewed,
    at: usize,
    block: &Block<'_>,
    narrow: bool,
    connected: &[&str],
) -> El {
    let p = &s.palette;
    let id = opened.opening_id();
    match block {
        Block::Lead(line) => free_line(s, line, p.ink_2),
        Block::Callout(callout) => self::callout(
            s,
            &format!("catalog-review-callout-{at}"),
            &callout.label,
            callout.body.as_deref().unwrap_or(""),
        ),
        Block::NewAccess(access) => new_access(s, id, access, shown.allows(&access.package)),
        Block::Caption(words) => sheet::caption(s, words),
        Block::Package(row) => package_row(s, opened, shown, at, row, narrow),
        Block::Flow(view) => flow_card(s, opened, shown, view, None, narrow),
        Block::SharedPluginWarning(warning) => free_line(s, warning, p.page_warning),
        Block::Plugin(view) => plugin::card(s, opened, shown, view, narrow, connected),
        Block::Report(report) => sheet::panel(p)
            .key(format!("catalog-review-report-{at}"))
            .px(S12)
            .py(S10)
            .child(words(s, report, BODY, p.ink)),
        Block::Compare(package) => sheet::panel(p)
            .key(format!("catalog-review-compare-{at}"))
            .children(compare(s, opened, shown, package)),
        Block::Connections(needs) => {
            let needs = alfonso_core::connect::review_needs(needs);
            crate::panes::sign_ins::connect_section(
                s,
                &needs,
                TAB,
                crate::panes::sign_ins::ConnectLook::Review,
            )
        }
        Block::Picks => {
            let lists = picks::shown(&shown.assessment().picks, shown.picked());
            col()
                // Keyed by the review shown, so a press held from a review
                // since replaced lands on no list of this one.
                .key(format!("catalog-review-picks-{}", shown.review().review_id))
                .w_full()
                .min_w(0.)
                .gap(S8)
                .children(lists.iter().map(|lists| {
                    let packages: Vec<String> = lists
                        .packages
                        .iter()
                        .map(|one| format!("{}-{}", one.package, one.version))
                        .collect();
                    col()
                        .key(format!("catalog-review-picks-{}", packages.join("-")))
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .children(lists.sections.iter().map(|section| {
                            if picks::for_fonsos(&shown.assessment().picks, section.key) {
                                return fonso_list(s, opened, section, narrow);
                            }
                            crate::panes::ask_dialog::approval_view::picks::list(
                                s,
                                section,
                                false,
                                TAB,
                                move |s: &mut App, list: &str, option: &str, tx: &mut Tx| {
                                    super::pick(s, id, list, option, tx)
                                },
                            )
                        }))
                }))
                .children(super::signed::block(s, opened).and_then(|signs| {
                    sheet::signs::draw(s, &signs, TAB, move |s, tx| super::signs_again(s, id, tx))
                }))
        }
        Block::UsedBy { names, more } => used_by::card(s, names, *more, narrow),
    }
}

/// One block of the review of an approval here.
fn approval_block(
    s: &InWindow,
    opened: &Opened,
    shown: &rules::Reviewed,
    at: usize,
    block: &approval::Block<'_>,
    narrow: bool,
) -> El {
    let p = &s.palette;
    match block {
        approval::Block::Lead(line) => free_line(s, line, p.ink_2),
        approval::Block::Callout(callout) => self::callout(
            s,
            &format!("catalog-review-callout-{at}"),
            &callout.label,
            callout.body.as_deref().unwrap_or(""),
        ),
        approval::Block::Caption(words) => sheet::caption(s, words),
        approval::Block::Release(release) => release_row(s, at, release, narrow),
        approval::Block::Flow(view, release) => {
            flow_card(s, opened, shown, view, Some(release), narrow)
        }
        approval::Block::Plugin(view) => plugin::card(s, opened, shown, view, narrow, &[]),
        approval::Block::Report(report) => sheet::panel(p)
            .key(format!("catalog-review-report-{at}"))
            .px(S12)
            .py(S10)
            .child(words(s, report, BODY, p.ink)),
        approval::Block::Note(note) => free_line(s, note, p.ink_2).key("catalog-review-note"),
    }
}

/// A reviewed package on a row of its own: its kind's mark, its exact name
/// and version, and its kind.
fn release_row(s: &InWindow, at: usize, release: &approval::Release, narrow: bool) -> El {
    let p = &s.palette;
    let kind = release.kind();
    let release_name = present::PartName::new(
        &release.release.package,
        &release.release.version,
        part_title(s, &release.release.package),
    );
    // With no title the row names the exact release, as its approval does.
    let (line, name) = match &release_name.exact {
        Some(_) => (release_name.spoken(), part(s, &release_name)),
        None => (release.line(), words(s, &release.line(), TITLE, p.ink)),
    };
    sheet::panel(p)
        .key(format!("catalog-review-release-{at}"))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S8)
                .px(S12)
                .py(S10)
                .role("group")
                .label(format!("{line}, {kind}"))
                .child(mark::draw(
                    s,
                    noun_kind(release.noun),
                    mark::listed_digest(s, &release.release.package),
                    mark::Mark::ReviewRow,
                ))
                .child(name.grow(1.))
                .child(words(s, &kind, TEXT, p.ink_3).nowrap().shrink_by(0.)),
        )
        .children(skill_names(s, release.skills.as_ref(), narrow))
}

/// What a review an earlier approval here holds says in place of its
/// button, with View status, which shows that approval.
fn pending_line(s: &InWindow, opened: &Opened, pending: &super::Pending) -> El {
    let p = &s.palette;
    let key = pending.key.clone();
    let (pane, control) = (opened.pane, opened.return_focus.clone());
    let view = crate::ui::action::button(
        p,
        approval::VIEW_STATUS,
        crate::ui::action::Weight::Plain,
        crate::ui::action::Size::Compact,
        true,
    )
    .focus_on_press()
    .press_on_return()
    .key(super::VIEW_STATUS)
    .tab_index(TAB)
    .on_press(move |s: &mut App, tx: &mut Tx| {
        super::view_status(s, pane, control.clone(), &key, tx)
    });
    sheet::panel(p)
        .key("catalog-review-pending")
        .min_h(PACKAGE_POINT)
        .px(S12)
        .py(S10)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S10)
                .child(
                    row()
                        .min_w(0.)
                        .shrink()
                        .grow(1.)
                        .center_y()
                        .gap(S10)
                        .role("status")
                        .label(pending.words.clone())
                        .child(icon(&icons::CIRCLE_ALERT, PACKAGE_POINT_ICON, p.info).a11y_hidden())
                        .child(words(s, &pending.words, TITLE, p.ink).grow(1.)),
                )
                .child(view),
        )
}

/// One package no card shows, on its own row, with what the change does
/// to it, and its comparison when the update claims one.
fn package_row(
    s: &InWindow,
    opened: &Opened,
    shown: &rules::Reviewed,
    at: usize,
    package: &present::PackageRow,
    narrow: bool,
) -> El {
    let p = &s.palette;
    let line = row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .px(S12)
        .py(S10)
        .child(
            words(s, &package.role, BODY, p.ink_2)
                .nowrap()
                .shrink_by(0.),
        )
        // A name, its version and what happens to it each keep their own
        // width and go on to a next line whole. Side by side in one line
        // however long they are, the longest would squeeze the others.
        .child(
            row()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .flex_wrap()
                .center_y()
                .children(package.package.as_ref().map(|one| {
                    let title = part_title(s, &one.package);
                    part(
                        s,
                        &present::PartName::new(&one.package, &one.version, title),
                    )
                    .pr(S8)
                }))
                .child(row().grow(1.))
                .children(
                    package
                        .status
                        .as_ref()
                        .map(|status| words(s, status, TEXT, p.ink_3)),
                ),
        );
    let compared = package.comparable.then(|| {
        let name = package
            .package
            .as_ref()
            .map_or(&shown.opening().package, |one| &one.package);
        compare(s, opened, shown, name)
    });
    sheet::panel(p)
        .key(format!("catalog-review-package-{at}"))
        .child(line)
        .children(skill_names(s, package.skills.as_ref(), narrow))
        .children(compared.into_iter().flatten())
}

fn skill_names(s: &App, skills: Option<&Fact>, narrow: bool) -> Option<El> {
    skills.map(|fact| facts(s, std::slice::from_ref(fact), narrow).px(REVIEW_CARD_INSET))
}

/// The rows of a card's facts, one under another.
fn facts(s: &App, facts: &[Fact], narrow: bool) -> El {
    stacked(s, fact_rows(s, facts, &[], narrow))
}

/// `rows` one under another, a rule between each two, as a group's rows
/// stand. The rule stands on a holder of its own, so every row keeps the
/// same height whether a rule stands over it or not.
fn stacked(s: &App, rows: Vec<El>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .children(rows.into_iter().enumerate().map(|(at, row)| {
            if at == 0 {
                row
            } else {
                sections::divide(col().w_full().min_w(0.).child(row), p)
            }
        }))
}

/// The room above and below one row of a card (a fact, a change, the
/// Fonso access line), closer below the narrow breakpoint, so the smallest
/// window still shows a review's sign-in row before the person scrolls.
fn row_pad(narrow: bool) -> f32 {
    if narrow { S4 } else { S8 }
}

/// The room above and below a card's rows, inside its edge.
fn rows_edge(narrow: bool) -> f32 {
    if narrow { ROWS_EDGE_NARROW } else { S2 }
}

/// The room above and below a card's rows at the narrow size.
const ROWS_EDGE_NARROW: f32 = 1.;

/// A label-and-value row of the review: `label` in the label column and
/// `value` from the value column on, which every such row of the review
/// shares, so values line up whatever their labels say.
fn value_row(label: El, value: El, narrow: bool) -> El {
    row()
        .test_id(ROW_TEST)
        .w_full()
        .min_w(0.)
        .items_start()
        .py(row_pad(narrow))
        .child(row().w(REVIEW_VALUE_COLUMN).shrink_by(0.).child(label))
        .child(value.test_id(VALUE_TEST).grow(1.))
}

/// The test ids of a label-and-value row and of its value, which a test
/// measures, with [`CONTENT_TEST`], to see that rows, values and cards line
/// up.
pub(crate) const ROW_TEST: &str = "review-row";
pub(crate) const VALUE_TEST: &str = "review-value";
/// The test ids of a flow card's title and of the line that says when it
/// runs, and of a part's name on its own row.
pub(crate) const FLOW_TITLE_TEST: &str = "review-flow-title";
pub(crate) const FLOW_RUNS_TEST: &str = "review-flow-runs";
pub(crate) const PART_NAME_TEST: &str = "review-part-name";
pub(crate) const PART_VERSION_TEST: &str = "review-part-version";
use sheet::CONTENT_TEST;

/// Each fact on a row of its own: the label, with its icon, beside its
/// words, with "Connected" at the end of each Address row whose address is
/// one of `connected`, as the row to connect it would say.
fn fact_rows(s: &App, facts: &[Fact], connected: &[&str], narrow: bool) -> Vec<El> {
    let p = &s.palette;
    facts
        .iter()
        .map(|fact| {
            let mark = match fact.label {
                present::CAN_READ | present::READ_TOOLS => &icons::EYE,
                present::CAN_CHANGE | "Permissions" => &icons::LOCK,
                "Saved data" => &icons::CIRCLE_ALERT,
                "Notifies" => &icons::BELL,
                "Settings" => &icons::SETTINGS,
                "Script" | "Author’s note" => &icons::FILE_TEXT,
                present::WRITE_TOOLS => &icons::PENCIL,
                present::TOOLS => &icons::LIST_TREE,
                present::INCLUDED_SKILLS => &icons::BOOK_OPEN,
                present::SIGN_IN
                | present::REMOVED_SIGN_IN
                | present::NEW_SIGN_IN
                | present::SIGN_IN_BEFORE
                | present::SIGN_IN_AFTER => &icons::KEY_ROUND,
                _ => &icons::LINK,
            };
            let label = row()
                .center_y()
                .gap(S6)
                .child(icon(mark, PACKAGE_ICON, p.ink_3).a11y_hidden())
                .child(words(s, fact.label, BODY, p.ink_3).nowrap());
            value_row(label, words(s, &fact.words, BODY, p.ink), narrow).children(
                (fact.label == present::ADDRESS && connected.contains(&fact.words.as_str()))
                    .then(|| crate::panes::sign_ins::connect_connected(s)),
            )
        })
        .collect()
}

/// The warnings a card's module wrote, each as written.
fn card_warnings(s: &App, warnings: &[String]) -> Option<El> {
    let p = &s.palette;
    (!warnings.is_empty()).then(|| {
        col().w_full().min_w(0.).gap(S4).children(
            warnings
                .iter()
                .map(|line| words(s, line, BODY, p.page_warning)),
        )
    })
}

/// A flow's card: its title with when it runs under it, for an approval here
/// its exact name and version (`release`), what it is for, what it can read
/// and change, its warnings, and its disclosures.
fn flow_card(
    s: &InWindow,
    opened: &Opened,
    shown: &rules::Reviewed,
    view: &FlowView<'_>,
    release: Option<&str>,
    narrow: bool,
) -> El {
    let p = &s.palette;
    let card = view.card;
    let id = opened.opening_id();
    let key = format!("{}@{}", card.package, card.version);
    let copy = col()
        .w_full()
        .min_w(0.)
        .gap(if narrow { S4 } else { S6 })
        .px(S12)
        .py(if narrow { S8 } else { S12 })
        .child(
            row()
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(
                    row()
                        .min_h(TITLE.line_px())
                        .center_y()
                        .child(icon(&icons::WORKFLOW, PACKAGE_ICON, p.info).a11y_hidden()),
                )
                // What starts a flow can take several lines to say, so it
                // stands under the title in every card. Beside it, it would
                // leave the title no room.
                .child(
                    col()
                        .min_w(0.)
                        .shrink()
                        .grow(1.)
                        .gap(S2)
                        .child(words(s, &card.title, TITLE, p.ink).test_id(FLOW_TITLE_TEST))
                        .child(words(s, &card.runs, TEXT, p.ink_3).test_id(FLOW_RUNS_TEST))
                        .children(release.map(|release| words(s, release, TEXT, p.ink_3))),
                ),
        )
        .child(words(s, &card.purpose, BODY, p.ink_2))
        .child(facts(s, &view.facts, narrow))
        .children(card_warnings(s, &view.warnings));
    let details_open = shown_details(opened, shown, &card.package, &card.version);
    // Every flow of the review has these, so each says whose they are.
    let named = |words: &str, open: bool| {
        let state = if open { "open" } else { "folded" };
        format!(
            "{}, {state}",
            spoken::about(words, &card.title, sentences::Language::English)
        )
    };
    let mut tools = vec![
        sections::disclosure(
            s,
            "catalog-review-details",
            present::DETAILS,
            details_open,
            false,
            TAB,
            fold(
                s.id(),
                id,
                Disclosure::Details(card.package.clone(), card.version.clone()),
            ),
        )
        .label(named(present::DETAILS, details_open)),
    ];
    if let Some(script) = &card.script {
        let open = shown.script(&script.source_ref) != Shown::Closed;
        let source = sections::disclosure(
            s,
            "catalog-review-source",
            present::SOURCE_CODE,
            open,
            false,
            TAB,
            fold(s.id(), id, Disclosure::Source(script.source_ref.clone())),
        );
        tools.push(source.label(named(present::SOURCE_CODE, open)));
    }
    if view.comparable {
        let state = shown.comparison(&card.package);
        let waiting = state == Shown::Loading;
        let open = state != Shown::Closed && !waiting;
        let compare = sections::disclosure(
            s,
            "catalog-review-compare",
            present::COMPARE_FILES,
            open,
            false,
            TAB,
            fold(s.id(), id, Disclosure::Compare(card.package.clone())),
        );
        let compare = compare.label(named(present::COMPARE_FILES, open));
        tools.push(if waiting {
            action::dim_waiting(compare)
        } else {
            compare
        });
    }
    let mut parts = vec![
        copy,
        // Side by side, sharing the card's width.
        sections::divide(
            row()
                .w_full()
                .min_w(0.)
                .children(tools.into_iter().map(|tool| tool.shrink())),
            p,
        ),
    ];
    if details_open {
        parts.push(sections::divide(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .px(S12)
                .py(S10)
                .child(words(s, &card.explanation, BODY, p.ink))
                .child(words(
                    s,
                    &format!("{} {}", card.package, card.version),
                    TEXT,
                    p.ink_3,
                )),
            p,
        ));
    }
    if let Some(script) = &card.script {
        parts.extend(script_body(s, id, shown, script));
    }
    if view.comparable {
        parts.extend(compared_body(s, id, shown, &card.package));
    }
    sheet::panel(p)
        .key(format!("catalog-review-flow-{key}"))
        .children(parts)
}

/// Whether the Details of the flow `package` at `version` are open in the
/// review shown.
fn shown_details(opened: &Opened, shown: &rules::Reviewed, package: &str, version: &str) -> bool {
    opened.details.contains(&(
        shown.review().review_id.to_string(),
        package.to_owned(),
        version.to_owned(),
    ))
}

/// The press on a disclosure of the opening `id`, in the window `window`.
fn fold(window: WindowId, id: u64, fold: Disclosure) -> impl Fn(&mut App) + Clone + 'static {
    move |s: &mut App| super::toggle(s, window, id, fold.clone())
}

/// The Compare files disclosure of `package`, and what it shows while open.
fn compare(s: &InWindow, opened: &Opened, shown: &rules::Reviewed, package: &str) -> Vec<El> {
    let p = &s.palette;
    let id = opened.opening_id();
    let state = shown.comparison(package);
    let waiting = state == Shown::Loading;
    let open = state != Shown::Closed;
    let control = sections::disclosure_at(
        s,
        "catalog-review-compare",
        present::COMPARE_FILES,
        open && !waiting,
        false,
        TAB,
        REVIEW_CARD_INSET,
        fold(s.id(), id, Disclosure::Compare(package.to_owned())),
    );
    let mut parts = vec![sections::divide(
        if waiting {
            action::dim_waiting(control)
        } else {
            control
        },
        p,
    )];
    parts.extend(compared_body(s, id, shown, package));
    parts
}

/// What an open script disclosure shows: that it is read, that its read got
/// no answer with Try again, or the script itself, checked in full.
fn script_body(
    s: &InWindow,
    id: u64,
    shown: &rules::Reviewed,
    script: &rules::Declared,
) -> Option<El> {
    let p = &s.palette;
    let retry = Disclosure::Source(script.source_ref.clone());
    match shown.script(&script.source_ref) {
        Shown::Closed => None,
        Shown::Loading => Some(info(s, &rules::reading(&script.version), None)),
        Shown::Retry => Some(info(s, rules::SOURCE_FAILED, Some((id, retry)))),
        Shown::Shown(text) => Some(sections::divide(
            sections::code(
                s,
                &Source {
                    language: Some(script.language.clone()),
                    text: text.to_owned(),
                },
            ),
            p,
        )),
    }
}

/// What an open comparison shows: that it is read, that its read got no
/// answer with Try again, or each file it changes.
fn compared_body(s: &InWindow, id: u64, shown: &rules::Reviewed, package: &str) -> Option<El> {
    let retry = Disclosure::Compare(package.to_owned());
    match shown.comparison(package) {
        Shown::Closed | Shown::Loading => None,
        Shown::Retry => Some(info(s, rules::COMPARE_FAILED, Some((id, retry)))),
        Shown::Shown(compared) => Some(files(s, compared)),
    }
}

/// The line inside a disclosure while its read is out, or once it got no
/// answer, with Try again beside its words, at the row height.
fn info(s: &InWindow, line: &str, retry: Option<(u64, Disclosure)>) -> El {
    let p = &s.palette;
    let again = retry.map(|(id, fold)| {
        let words = rules::words::TRY_AGAIN;
        crate::ui::pressable(
            super::super::command(p, words, action::Weight::Plain, Size::Compact, true)
                .key("catalog-review-retry")
                .tab_index(TAB),
            move |s: &mut App, tx: &mut Tx| super::retry(s, id, fold.clone(), tx),
        )
    });
    sections::divide(
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S10)
            .px(S12)
            .py(S10)
            .fill(p.sheet_2)
            .role("status")
            .label(line.to_owned())
            .child(icon(&icons::INFO, PACKAGE_ICON, p.ink_3).a11y_hidden())
            .child(words(s, line, BODY, p.ink_2).grow(1.))
            .children(again),
        p,
    )
}

/// The files a comparison lists, each with how it changed and its text
/// diff as the service gave it, never read for meaning.
fn files(s: &App, compared: &Compared) -> El {
    let p = &s.palette;
    let mut list = col().w_full().min_w(0.).gap(S8).px(S12).py(S10);
    if compared.files.is_empty() {
        list = list.child(words(
            s,
            "The Catalog listed no file changes.",
            BODY,
            p.ink_2,
        ));
    }
    for file in &compared.files {
        list = list.child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .child(words(s, &file.path, TITLE, p.ink).grow(1.))
                        .child(
                            words(s, present::file_change(&file.change), TEXT, p.ink_3)
                                .nowrap()
                                .shrink_by(0.),
                        ),
                )
                .children(file.text_diff.as_ref().map(|diff| {
                    text(diff.clone())
                        .font(crate::ui::scale::CODE)
                        .color(p.ink_2)
                        .selectable(true)
                        .selection_color(s.kit.selection())
                        .min_w(0.)
                        .wrap_anywhere()
                })),
        );
    }
    for line in present::compared_notes(compared) {
        list = list.child(words(s, &line, TEXT, p.ink_3));
    }
    sections::divide(list, p)
}

/// The foot: Return and Esc, Cancel (or Close, or Done) and the button
/// that approves. A saved result's computers each have their own Review…,
/// so its foot only closes. Where the press also `signs` permissions, a
/// quiet note before the button says that this computer checks it's the
/// person.
fn foot(
    s: &App,
    id: u64,
    operation: Operation,
    view: &View,
    (drawn, waiting): (Drawn, bool),
    signs: bool,
    setup: Option<(&crate::source::approval_key::local_setup::Offer, u64)>,
) -> Foot {
    const RETURN: &[&str] = &["Return"];
    let confirm = view.confirm.as_ref();
    let ready = confirm.is_some_and(|confirm| confirm.enabled);
    let mut hints: Vec<Hint> = Vec::new();
    let mut named = None;
    if let Some((offer, _)) = setup.filter(|(offer, _)| offer.ready()) {
        named = Some(offer.label.clone());
    } else if let Some(confirm) = confirm.filter(|_| ready) {
        // The hint names the action; an install's button names the version
        // too, and an approval's names its computer in both.
        if operation == Operation::ApproveHere {
            named = Some(confirm.words.clone());
        } else {
            hints.push((RETURN, rules::words::confirm_hint(operation)));
        }
    }
    let mut foot = Foot::new(hints);
    if let Some(words) = named {
        foot.named_hint(RETURN, words);
    }
    foot.cancel = confirm.is_some();
    foot.escape_action(view.close);
    foot.note = confirm.and_then(|confirm| confirm.held).map(str::to_owned);
    foot.actions.push(
        foot_action(s, CANCEL, view.close, Weight::Plain).bind(|control| {
            crate::ui::pressable(
                control
                    .focusable(true)
                    .tab_index(TAB)
                    .cursor(Cursor::Pointer),
                crate::dialog::close_pressed,
            )
        }),
    );
    if let Some((offer, revision)) = setup {
        let step = offer.step.clone();
        let ready = offer.ready();
        let weight = if ready {
            Weight::Primary
        } else {
            Weight::Preparing
        };
        foot.actions.push(
            foot_action(s, super::SET_UP, &offer.label, weight)
                .bind(move |button| {
                    let button = button.focusable(ready).disabled(!ready).tab_index(TAB);
                    match step {
                        Some(step) => {
                            crate::ui::pressable(button.cursor(Cursor::Pointer), move |s, tx| {
                                super::signed::setup_pressed(s, id, &step, tx)
                            })
                        }
                        None => button,
                    }
                })
                .for_review(id, revision, None, None, ready),
        );
    } else if let Some(confirm) = confirm {
        let weight = if ready {
            Weight::Primary
        } else {
            Weight::Preparing
        };
        let (revision, connection, inventory) = drawn.revisions();
        let check = signs.then(computer_check::badge);
        // The button's spoken label says it, so the note is silent.
        foot.actions.extend(check.map(|check| {
            crate::dialog::permission_review::footer(s, check).bind(|note| note.a11y_hidden())
        }));
        let spoken = check
            .map(|check| format!("{}, {}", confirm.words, computer_check::badge_spoken(check)));
        foot.actions.push(
            foot_action(s, INSTALL, &confirm.words, weight)
                .bind(|control| match spoken {
                    Some(spoken) => control.label(spoken),
                    None => control,
                })
                .bind(move |control| {
                    let control = control.focusable(ready).disabled(!ready).tab_index(TAB);
                    if waiting {
                        action::dim_waiting(control)
                    } else if ready {
                        crate::ui::pressable(control.cursor(Cursor::Pointer), move |s, tx| {
                            super::install_pressed(s, id, &drawn, tx)
                        })
                    } else {
                        control
                    }
                })
                .for_review(id, revision, connection, Some(inventory), ready)
                .bind(|control| {
                    row()
                        .key(format!(
                            "catalog-account-{}",
                            s.data.approval_keys.settings.features().revision
                        ))
                        .child(control)
                }),
        );
    }
    foot
}
