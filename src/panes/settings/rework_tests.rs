//! The Settings pages with reference pictures, each drawn by its scene at
//! the picture's window size, and the reference boxes measured on what the
//! app draws: the bar and its controls, the list of pages and its fold, the
//! title and parent links held over the rows, the rows, the foot and the
//! review dialog.

use rune::ElementInfo;

use alfonso_core::panes::settings::depth::Depth;

use super::*;
use crate::panes::settings::ReworkState;
use crate::scene_table::picture_scenes;
use crate::ui::scale::{
    SETTINGS_BAR_HEIGHT, SETTINGS_COLUMN_WIDTH, SETTINGS_DIALOG_WIDTH, SETTINGS_FOLD_WIDTH,
    SETTINGS_LIST_WIDTH, SETTINGS_PAGES_WIDTH, SETTINGS_ROW_MIN, SETTINGS_SCOPE_WIDTH,
};

/// The window drawn the way `script/try.sh` draws a scene, at the picture's
/// size.
fn drawn(scene: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = picture_scenes()
        .iter()
        .find(|(name, _)| *name == scene)
        .unwrap_or_else(|| panic!("no scene {scene}"))
        .1;
    rt.update(|s, _| show(s));
    settle(&mut rt, 8);
    rt
}

fn shown(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn keyed(elements: &[ElementInfo], key: &str) -> Option<[f32; 4]> {
    elements
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .map(|e| e.rect)
}

fn inside(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

/// A rectangle as `x,y wxh` relative to `origin`.
fn at(rect: Option<[f32; 4]>, origin: (f32, f32)) -> String {
    rect.map_or_else(
        || "-".to_owned(),
        |[x, y, w, h]| format!("{:.1},{:.1} {:.1}x{:.1}", x - origin.0, y - origin.1, w, h),
    )
}

/// Every box this file compares, as one line per part, relative to the
/// pane's top left.
fn measure(rt: &Runtime<App>) -> Vec<String> {
    let pane = pane_id(&rt.state);
    let all = shown(rt);
    let pane_rect = keyed(&all, &crate::holder::pane_key(pane)).expect("the Settings pane");
    let origin = (pane_rect[0], pane_rect[1]);
    let get = |key: &str| keyed(&all, key);
    let mut lines = vec![
        format!("pane {}", at(Some(pane_rect), (0., 0.))),
        format!("bar {}", at(get(&format!("settings-bar-{pane}")), origin)),
        format!("pages {}", at(get(&toolbar::pages_key(pane)), origin)),
        format!("search {}", at(get(&toolbar::search_box_key(pane)), origin)),
    ];
    for depth in [Depth::Simple, Depth::Advanced, Depth::Expert] {
        lines.push(format!(
            "depth {depth:?} {}",
            at(get(&toolbar::depth_key(pane, depth)), origin)
        ));
    }
    lines.push(format!("lock {}", at(get(&protection::key(pane)), origin)));
    lines.push(format!("nav {}", at(get(&scroll(pane, "nav")), origin)));
    let head = get(&format!("settings-head-{pane}"));
    lines.push(format!("head {}", at(head, origin)));
    lines.push(format!(
        "crumb {}",
        at(get(&format!("settings-crumb-{pane}-0")), origin)
    ));
    if let Some(head) = head {
        let title = all
            .iter()
            .find(|e| e.role == "heading" && inside(head, e.rect))
            .map(|e| e.rect);
        lines.push(format!("title {}", at(title, origin)));
    }
    lines.push(format!(
        "scope {}",
        at(get(&scope_picker::key(pane)), origin)
    ));
    lines.push(format!("rows {}", at(get(&scroll(pane, "page")), origin)));
    let prefix = format!("settings-field-{pane}-");
    let mut rows: Vec<&ElementInfo> = all
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with(&prefix)))
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    for row in rows.iter().take(3) {
        let words = all
            .iter()
            .filter(|e| e.text.is_some() && inside(row.rect, e.rect))
            .map(|e| e.rect)
            .min_by(|a, b| (a[1], a[0]).partial_cmp(&(b[1], b[0])).unwrap());
        lines.push(format!(
            "row {} words {}",
            at(Some(row.rect), origin),
            at(words, (row.rect[0], row.rect[1]))
        ));
    }
    lines.push(format!("foot {}", at(get("settings-edits"), origin)));
    lines.push(format!("discard {}", at(get(review::DISCARD), origin)));
    lines.push(format!("review {}", at(get(review::REVIEW), origin)));
    let dialog = get(crate::dialog::SURFACE);
    lines.push(format!("dialog {}", at(dialog, origin)));
    if let Some(dialog) = dialog {
        let corner = (dialog[0], dialog[1]);
        for part in [crate::dialog::HEAD, "dialog-content", crate::dialog::FOOT] {
            lines.push(format!("dialog {part} {}", at(get(part), corner)));
        }
    }
    lines.push(format!(
        "popover {}",
        at(get(crate::ui::picker::PANEL), origin)
    ));
    lines
}

/// Prints every box of every picture, for comparing with reference
/// pictures.
#[test]
#[ignore = "a survey of the pictures' boxes, run by hand"]
fn survey_the_rework_pictures() {
    for picture in rework_pictures() {
        let rt = drawn(&picture.scene, picture.size);
        for line in measure(&rt) {
            println!("{}\t{line}", picture.file);
        }
    }
}

/// How far a box may be from its reference position.
const SLACK: f32 = 1.;

/// Where the reference pictures put the parts of the Settings pane, in
/// points from the pane's top left, for a pane `width` wide.
struct Drawn {
    folded: bool,
    /// Where the page's column starts: past the list, or at the pane's
    /// edge when the list folds.
    list: f32,
    /// The page column's width.
    main: f32,
    /// The bar's room at either end.
    bar_side: f32,
    /// The gap between the bar's parts.
    bar_gap: f32,
    /// The left and right edges of the rows' cards.
    content: (f32, f32),
    /// The left and right edges of the foot's row.
    foot: (f32, f32),
    /// The room above the title, and between the parent links and it.
    head_top: f32,
    trail_gap: f32,
    /// A row's room before its words and above them.
    row_pad: (f32, f32),
}

/// The search box's width in the reference pictures by the pane's width.
const DRAWN_SEARCH: [(f32, f32); 3] = [(728., 260.), (1028., 305.), (1476., 390.)];

impl Drawn {
    fn at(width: f32) -> Self {
        let folded = width < SETTINGS_FOLD_WIDTH;
        let list = if folded { 0. } else { SETTINGS_LIST_WIDTH };
        let main = width - list;
        let room = if folded { 16. } else { 24. };
        let page = main.min(SETTINGS_COLUMN_WIDTH);
        let page_x = list + (main - page) / 2.;
        let foot = (main - 2. * room).min(SETTINGS_COLUMN_WIDTH);
        let foot_x = list + (main - foot) / 2.;
        Self {
            folded,
            list,
            main,
            bar_side: if main > SETTINGS_COLUMN_WIDTH {
                24.
            } else {
                16.
            },
            bar_gap: if folded { 10. } else { 12. },
            content: (page_x + room, page_x + page - room),
            foot: (foot_x, foot_x + foot),
            head_top: SETTINGS_BAR_HEIGHT + if folded { 12. } else { 16. },
            trail_gap: if folded { 8. } else { 12. },
            row_pad: if folded { (12., 10.) } else { (16., 12.) },
        }
    }
}

/// Collects what differs from the reference position by more than
/// [`SLACK`].
struct Check<'a> {
    picture: &'a str,
    found: Vec<String>,
}

impl Check<'_> {
    fn near(&mut self, what: &str, got: f32, want: f32) {
        if (got - want).abs() > SLACK {
            self.found.push(format!(
                "{}: {what} is {got:.1}, the drawing's {want:.1}",
                self.picture
            ));
        }
    }

    fn holds(&mut self, what: &str, ok: bool) {
        if !ok {
            self.found.push(format!("{}: {what}", self.picture));
        }
    }
}

/// Every element keyed with `prefix`, by its place in `all`, top first.
fn starting(all: &[ElementInfo], prefix: &str) -> Vec<usize> {
    let mut found: Vec<usize> = (0..all.len())
        .filter(|&at| {
            !all[at].exiting
                && all[at]
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with(prefix))
        })
        .collect();
    found.sort_by(|a, b| all[*a].rect[1].total_cmp(&all[*b].rect[1]));
    found
}

/// Whether element `at` is drawn inside element `of`.
fn descends(all: &[ElementInfo], at: usize, of: usize) -> bool {
    let mut next = all[at].parent;
    while let Some(up) = next {
        if up == of {
            return true;
        }
        next = all[up].parent;
    }
    false
}

/// Where row `row`'s content starts and its words start highest: the
/// leftmost of its words, each counted from the box it is drawn in when
/// that box is a control narrower than half the row (a list item's text
/// box), and the box of its highest words.
fn words_in(all: &[ElementInfo], row: usize) -> Option<(f32, [f32; 4])> {
    let width = all[row].rect[2];
    let words: Vec<usize> = (0..all.len())
        .filter(|&at| {
            let e = &all[at];
            !e.exiting && e.text.is_some() && e.rect[2] > 0. && descends(all, at, row)
        })
        .collect();
    let left = words
        .iter()
        .map(|&at| {
            let mut x = all[at].rect[0];
            let mut next = all[at].parent;
            while let Some(up) = next.filter(|up| *up != row) {
                let rect = all[up].rect;
                if rect[2] < width / 2. && rect[0] < x {
                    x = rect[0];
                }
                next = all[up].parent;
            }
            x
        })
        .min_by(f32::total_cmp)?;
    let top = words
        .iter()
        .map(|&at| all[at].rect)
        .min_by(|a, b| a[1].total_cmp(&b[1]))?;
    Some((left, top))
}

/// The reference boxes, measured on the window as `rt` draws it.
fn check_boxes(check: &mut Check, rt: &mut Runtime<App>, state: ReworkState) {
    let pane = pane_id(&rt.state);
    let all = shown(rt);
    let outer = keyed(&all, &crate::holder::pane_key(pane)).expect("the Settings pane");
    // The pane's box holds its one-point border.
    let (x0, y0) = (outer[0] + 1., outer[1] + 1.);
    let (width, height) = (outer[2] - 2., outer[3] - 2.);
    let d = Drawn::at(width);
    let get = |key: &str| keyed(&all, key).map(|[x, y, w, h]| [x - x0, y - y0, w, h]);
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.;
    // Inside the bar's bottom rule.
    let bar_middle = (SETTINGS_BAR_HEIGHT - 1.) / 2.;

    // The bar, its parts in order, and the list of pages or its button.
    let bar = get(&format!("settings-bar-{pane}")).expect("the bar");
    check.near("the bar's left", bar[0], d.list);
    check.near("the bar's top", bar[1], 0.);
    check.near("the bar's width", bar[2], d.main);
    check.near("the bar's height", bar[3], SETTINGS_BAR_HEIGHT);
    let pages = get(&toolbar::pages_key(pane));
    check.holds(
        "the list folds behind its button only in a narrow pane",
        pages.is_some() == d.folded && get(&scroll(pane, "nav")).is_some() != d.folded,
    );
    let search = get(&toolbar::search_box_key(pane)).expect("the search box");
    let simple = get(&toolbar::depth_key(pane, Depth::Simple)).expect("Simple");
    let advanced = get(&toolbar::depth_key(pane, Depth::Advanced)).expect("Advanced");
    let expert = get(&toolbar::depth_key(pane, Depth::Expert)).expect("Expert");
    let lock = get(&protection::key(pane)).expect("the lock");
    let start = match pages {
        Some(pages) => {
            check.near("the Settings button's left", pages[0], d.list + d.bar_side);
            check.near("the Settings button's middle", middle(pages), bar_middle);
            pages[0] + pages[2] + d.bar_gap
        }
        None => d.list + d.bar_side,
    };
    check.near("the search box's left", search[0], start);
    check.near("the search box's height", search[3], 32.);
    check.near("the search box's middle", middle(search), bar_middle);
    check.holds(
        "the bar's parts run search, Simple, Advanced, Expert, lock",
        search[0] + search[2] <= simple[0]
            && simple[0] < advanced[0]
            && advanced[0] < expert[0]
            && expert[0] + expert[2] <= lock[0],
    );
    let end = d.list + d.main - d.bar_side;
    check.near("the lock's right", lock[0] + lock[2], end);
    check.near("the lock's middle", middle(lock), bar_middle);
    // The switch's own room around its choices.
    let switch = (simple[0] - 2., expert[0] + expert[2] + 2.);
    check.near("the switch's right", switch.1, lock[0] - d.bar_gap);
    check.near("the switch's middle", middle(simple), bar_middle);
    // The search box's reference width, measured on the reference pictures. Its
    // width follows from the other parts' words, so another pane width has no
    // reference picture to compare with.
    if let Some(&(_, want)) = DRAWN_SEARCH
        .iter()
        .find(|(pane_width, _)| (pane_width - width).abs() < 0.5)
    {
        check.near("the search box's width", search[2], want);
    }

    // The title and its parent links, held over the rows.
    let head = get(&format!("settings-head-{pane}")).expect("the title");
    let rows = get(&scroll(pane, "page")).expect("the rows");
    check.near("the title's top", head[1], d.head_top);
    check.near("the title's left", head[0], d.content.0);
    check.near("the title's width", head[2], d.content.1 - d.content.0);
    check.near("the rows' top", rows[1], head[1] + head[3] + 12.);
    let crumb = get(&crate::panes::settings::pages::crumb_key(pane, 0));
    let title = all
        .iter()
        .find(|e| e.role == "heading" && inside(outer, e.rect) && e.rect[1] - y0 >= head[1] - 0.5)
        .map(|e| [e.rect[0] - x0, e.rect[1] - y0, e.rect[2], e.rect[3]])
        .expect("the page's title");
    let name_top = match crumb {
        Some(crumb) => {
            check.near("the parent links' top", crumb[1], head[1]);
            check.near("the parent links' line", crumb[3], 17.4);
            head[1] + 17.4 + d.trail_gap
        }
        None => head[1],
    };
    check.near("the page title's top", title[1], name_top);
    check.near("the page title's line", title[3], 28.);
    if let Some(scope) = get(&scope_picker::key(pane)) {
        check.near("the scope button's top", scope[1], name_top);
        check.near("the scope button's right", scope[0] + scope[2], d.content.1);
        check.near("the scope button's height", scope[3], 28.);
    }

    // Rows on the cards: a setting's rows, inside the card's left rule, and
    // a search's matches, each drawn with its piece of the card. A group's
    // heading and a list's items are laid out on their own.
    let card = d.content.0 + 1.;
    let every = rt.elements();
    let mut cards: Vec<usize> = starting(&every, &format!("settings-field-{pane}-"))
        .into_iter()
        .filter(|&at| (every[at].rect[0] - x0 - card).abs() <= 0.5)
        .collect();
    cards.extend(starting(&every, &format!("settings-row-{pane}-")));
    for at in cards {
        let row = every[at].rect;
        let local = [row[0] - x0, row[1] - y0, row[2], row[3]];
        if local[1] + local[3] > height {
            continue;
        }
        check.holds(
            &format!("a row at {:.1} is {:.1} high, under 46", local[1], local[3]),
            local[3] >= SETTINGS_ROW_MIN - 0.5,
        );
        let Some((left, top)) = words_in(&every, at) else {
            continue;
        };
        check.near(
            "a row's room before its words",
            left - x0 - card,
            d.row_pad.0,
        );
        if row[3] > SETTINGS_ROW_MIN + 2. * SLACK {
            check.near("a row's room above its words", top[1] - row[1], d.row_pad.1);
        }
    }

    // The foot, along the bottom of the page column.
    if let Some(foot) = get("settings-edits") {
        check.near("the foot's left", foot[0], d.list);
        check.near("the foot's width", foot[2], d.main);
        check.near("the foot's bottom", foot[1] + foot[3], height);
        check.holds("the foot is 53 high or more", foot[3] >= 53. - SLACK);
        let review = get(review::REVIEW).expect("Review…");
        let discard = get(review::DISCARD).expect("Discard");
        check.near("Review…'s right", review[0] + review[2], d.foot.1);
        check.near("Review…'s height", review[3], 28.);
        check.near("Discard's height", discard[3], 28.);
        check.near("Discard's right", discard[0] + discard[2], review[0] - 8.);
        check.near(
            "Review…'s middle",
            middle(review),
            foot[1] + (foot[3] + 1.) / 2.,
        );
        let summary = get(review::SUMMARY).expect("the count");
        check.holds(
            "the foot's words start inside its row",
            summary[0] >= d.foot.0 - SLACK,
        );
    }

    // The review dialog and the pickers over the page.
    if let Some(dialog) = get(crate::dialog::SURFACE) {
        check.near("the dialog's width", dialog[2], SETTINGS_DIALOG_WIDTH);
    }
    let picker = match state {
        ReworkState::Scope => Some(SETTINGS_SCOPE_WIDTH),
        ReworkState::Menu if d.folded => Some(SETTINGS_PAGES_WIDTH),
        _ => None,
    };
    if let Some(want) = picker {
        let panel = get(crate::ui::picker::PANEL).expect("the open picker");
        check.near("the picker's width", panel[2], want);
    }

    // The title stays over the rows while they scroll.
    let before = (head, crumb);
    rt.update(|_, tx| tx.scroll_to_instant(scroll(pane, "page"), 0., 160.));
    settle(rt, 2);
    let all = shown(rt);
    let get = |key: &str| keyed(&all, key).map(|[x, y, w, h]| [x - x0, y - y0, w, h]);
    let after = (
        get(&format!("settings-head-{pane}")).expect("the title"),
        get(&crate::panes::settings::pages::crumb_key(pane, 0)),
    );
    check.holds(
        "the title and its parent links stay put while the rows scroll",
        before == after,
    );
}

/// Every reference picture's scene, at the picture's size, keeps the
/// reference boxes within a point: the bar's height and its parts' order
/// and places, the list's width and fold, the title and parent links held
/// over the rows, the rows' least height and room, the foot, and the review
/// dialog's width. Words, values, counts and the app around Settings are
/// the app's own.
#[test]
fn rework_pictures_keep_the_reference_boxes() {
    let pictures = rework_pictures();
    assert_eq!(pictures.len(), 23 * 3 + 1, "one picture per state and size");
    let mut found = Vec::new();
    for picture in &pictures {
        let mut rt = drawn(&picture.scene, picture.size);
        let mut check = Check {
            picture: &picture.file,
            found: Vec::new(),
        };
        check_boxes(&mut check, &mut rt, picture.state);
        found.extend(check.found);
    }
    assert!(
        found.is_empty(),
        "{} boxes differ from the drawings:\n{}",
        found.len(),
        found.join("\n")
    );
}
