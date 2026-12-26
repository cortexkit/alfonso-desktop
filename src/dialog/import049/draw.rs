//! The import sheet's pages, drawn from the rules in
//! `alfonso_core::panes::import049`: the steps across the top, then what
//! the scan found, the chats, a project's page, the review or the run.

use std::borrow::Cow;
use std::rc::Rc;

use alfonso_core::panes::details_dialog::harness::Label;
use alfonso_core::panes::import049::chats::{self, Group, Mark as ChipMark, Place};
use alfonso_core::panes::import049::found::{self, Card, Page as Found};
use alfonso_core::panes::import049::run::{self as rows, Button, Line as RunLine, Mark};
use alfonso_core::panes::import049::setup;
use alfonso_core::panes::import049::{self as rules, ChatRef, Known, STEPS, Stage, review};
use alfonso_core::panes::import049::{counts, gone, memories, no_model};
use rune::{Color, Cursor, El, GrowthSpec, Key, Mods, TextStyle, Tx, col, el, row, text_input};

use super::{
    BACK, CLOSE, IMPORT, NEW_WORKSPACE, NEXT, Opened, SCAN, WORKSPACE, another_avatar, avatar_key,
    back, change_project, change_workspace, chat_key, head_key, import, known, model_key, name_key,
    named, next_project, open_catalog, opened_mut, pick_chats, press_row, rename_key, retag_key,
    row_button_key, row_catalog_key, row_key, scan_again, set_up, toggle, workspace_named,
};
use crate::creatures::PickerSize;
use crate::dialog::choose_model::{self, Of};
use crate::dialog::{
    BODY_TAB, Foot, FootAction, Frame, Ground, Head, Weight, foot_action, head_tile, words,
};
use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::state::{App, InWindow};
use crate::ui::scale::{
    CONTROL_LARGE, CONTROL_REGULAR, META, RADIUS_CARD, RADIUS_CHIP, RADIUS_CONTROL, S2, S4, S6, S8,
    S10, S12, S16, S24, TEXT,
};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon};

/// From this many lines on, the chats' list builds only those near sight.
const VIRTUAL_AT: usize = 60;
/// Every line of the chats' list, a folder's heading or a chat, is as tall.
pub(super) const LINE: f32 = 44.;
/// The widths of the chats' columns.
const HARNESS_W: f32 = 92.;
const WHEN_W: f32 = 92.;
const HISTORY_W: f32 = 120.;
/// The type size of a fact a project's page writes in place of a choice,
/// as its folder is written.
const FACT_TYPE: f32 = 13.;
/// The type size of a quiet line under a name or a card's lines, as the
/// sheet's other secondary lines.
const QUIET_TYPE: f32 = 12.;
/// The type size of a chip's words.
const CHIP_TYPE: f32 = 11.;

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let scan = s.data.import049.scan.as_ref();
    // Only the pages that group the chats by project read the registry.
    let (body, foot) = match (opened.stage, scan) {
        (Stage::Import, _) => {
            super::programs::run_page(s, opened).unwrap_or_else(|| run_page(s, opened))
        }
        (Stage::Chats | Stage::Project(_) | Stage::Review, Some(Ok(scan))) => {
            let known = known(s);
            let scan = super::programs::scan(s, opened).unwrap_or(Cow::Borrowed(scan));
            let groups = super::groups(s, opened, &scan, &known);
            match opened.stage {
                Stage::Chats => {
                    let marked = super::places::scan(s, opened).unwrap_or(Cow::Borrowed(&scan));
                    let folders = super::places::folders(s, opened, &marked, &known).groups;
                    chats_page(s, opened, &groups, &folders, &known)
                }
                Stage::Project(at) => project_page(s, opened, &groups, &known, at),
                _ => review_page(s, opened, &groups, &known),
            }
        }
        _ => found_page(s, opened),
    };
    let mut head = Head::new(s, rules::TITLE);
    head.subtitle = Some(rules::SUBTITLE.into());
    head.tile = Some(head_tile(&icons::DOWNLOAD, p.sheet_3, p.ink_2));
    head.close_last = true;
    Frame {
        width: rules::WIDTH,
        label: rules::TITLE.into(),
        ground: Ground::Flat(p.sheet_2),
        focus_surface: false,
        scroll: true,
        head,
        body: col()
            .key("import049-body")
            .w_full()
            .min_w(0.)
            .min_h(560.)
            .child(steps(s, opened.stage))
            .child(body),
        foot,
    }
}

/// The five steps across the top: those done ticked, the one here filled.
fn steps(s: &App, stage: Stage) -> El {
    let p = &s.palette;
    let at = stage.step();
    let mut line = row()
        .key("import049-steps")
        .w_full()
        .min_w(0.)
        .px(S24)
        .py(S12)
        .gap(S8)
        .center_y()
        .role("list")
        .label("Steps");
    for (i, name) in STEPS.iter().enumerate() {
        let (fill, ink) = if i < at {
            (p.ink_3, p.sheet)
        } else if i == at {
            (p.ink, p.sheet)
        } else {
            (p.sheet_3, p.ink_3)
        };
        let mark = row()
            .size(18., 18.)
            .center()
            .radius(9.)
            .fill(fill)
            .child(if i < at {
                icon(&icons::CHECK, 12., ink)
            } else {
                words((i + 1).to_string(), 11., SEMIBOLD, ink).nowrap()
            });
        let spoken = if i < at {
            format!("{name}, done")
        } else if i == at {
            format!("{name}, this step")
        } else {
            (*name).to_owned()
        };
        line = line.child(
            row()
                .gap(S6)
                .center_y()
                .role("listitem")
                .label(spoken)
                .child(mark.a11y_hidden())
                .child(
                    words(
                        *name,
                        12.,
                        if i == at { MEDIUM } else { REGULAR },
                        if i == at { p.ink } else { p.ink_3 },
                    )
                    .nowrap()
                    .a11y_hidden(),
                ),
        );
        if i + 1 < STEPS.len() {
            line = line.child(el().size(24., 1.).fill(p.rule).a11y_hidden());
        }
    }
    line
}

/// A foot button that acts on its own press, or stays off while it can't.
pub(super) fn button(
    s: &App,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    pressing(
        foot_action(
            s,
            key,
            label,
            if enabled { weight } else { Weight::Preparing },
        ),
        enabled,
        action,
    )
}

/// The widest Import gets, which says how many chats and whose memories come:
/// more than a dialog's usual button has room for.
const IMPORT_W: f32 = 400.;

fn import_button(s: &App, label: &str, enabled: bool) -> FootAction {
    use crate::ui::action::{self, Size};
    let weight = if enabled {
        Weight::Primary
    } else {
        Weight::Preparing
    };
    let (control, width) = action::draw(&s.palette, label, weight, Size::Form, None, IMPORT_W);
    pressing(
        FootAction::fixed(control.key(IMPORT), width),
        enabled,
        import,
    )
}

fn pressing(
    button: FootAction,
    enabled: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    button.bind(|el| {
        el.focusable(enabled)
            .disabled(!enabled)
            .tab_index(BODY_TAB)
            .keyboard_focus_only()
            .press_on_return()
            .cursor(if enabled {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .on_press(action)
    })
}

/// A white card on the sheet's grey.
pub(super) fn card(s: &App) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .radius(12.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
}

/// `content` at the end of a column `width` points wide.
fn right(content: El, width: f32) -> El {
    row().w(width).justify_end().child(content)
}

/// How wide a review line's harness and model are: room for a model's
/// provider and "Pay per token" on one line under them.
const RUNS_W: f32 = 200.;

/// What a review line's Fonso runs, and under it the model's detail as
/// its Model field gives it. The detail wraps rather than being cut short.
fn runs_words(s: &App, line: &review::Line) -> El {
    let p = &s.palette;
    // Keep the billing detail close to the model it describes.
    let runs = rune::text(line.runs.clone())
        .font(TEXT)
        .color(p.ink)
        .nowrap()
        .min_w(0.)
        .shrink()
        .truncate();
    let Some(detail) = &line.detail else {
        return runs;
    };
    col().min_w(0.).shrink().items_end().child(runs).child(
        rune::text(detail.clone())
            .font(META)
            .color(p.ink_2)
            .min_w(0.)
            .wrap(),
    )
}

/// A small grey chip of words.
fn chip(s: &App, words_: &str) -> El {
    let p = &s.palette;
    row()
        .px(S6)
        .py(S2)
        .radius(RADIUS_CHIP)
        .fill(p.sheet_3)
        .child(words(words_.to_owned(), 11., MEDIUM, p.ink_2).nowrap())
}

/// A card's role chip on a project's page. It gives way before the rest of
/// its row: the name of a head the project already has can be any length.
fn role_chip(s: &App, words_: &str) -> El {
    let p = &s.palette;
    row()
        .min_w(0.)
        .shrink()
        .px(S6)
        .py(S2)
        .radius(RADIUS_CHIP)
        .fill(p.sheet_3)
        .child(
            words(words_.to_owned(), CHIP_TYPE, MEDIUM, p.ink_2)
                .nowrap()
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

/// The foot of a page: its keys, then Esc, its note and its buttons.
pub(super) fn foot(
    hints: Vec<rules::Hint>,
    menu: bool,
    note: Option<(String, bool)>,
    s: &App,
) -> Foot {
    let mut foot = Foot::new(hints);
    foot.escape_action(rules::escape(menu));
    if let Some((note, failed)) = note {
        foot.note = Some(note);
        foot.note_ink = failed.then_some(s.palette.danger);
        foot.note_key = Some("import049-foot-note");
    }
    foot
}

fn found_page(s: &InWindow, opened: &Opened) -> (El, Foot) {
    let p = &s.palette;
    let scan = s.data.import049.fresh_scan();
    // The cards count a chat whose program keeps it out as one that can't
    // come. Pick chats stays on for it: the next page says why.
    let page = match scan.and_then(|_| super::programs::left(s, opened)) {
        Some(Cow::Owned(scan)) => found::page(Some(&Ok(scan))),
        _ => found::page(scan),
    };
    let body = match page {
        Found::Reading => words(found::READING, 13., REGULAR, p.ink_3).key("import049-reading"),
        Found::Failed(why) => words(why, 13., REGULAR, p.danger).key("import049-scan-failed"),
        Found::Found { store, cards } => {
            let mut grid = col().w_full().min_w(0.).gap(S12);
            for pair in cards.chunks(2) {
                grid = grid.child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S12)
                        .children(pair.iter().map(|one| found_card(s, one)))
                        .children((pair.len() == 1).then(|| el().grow(1.).w(0.))),
                );
            }
            col()
                .w_full()
                .min_w(0.)
                .gap(S16)
                .child(
                    row()
                        .gap(S8)
                        .center_y()
                        .child(icon(&icons::DATABASE, 16., p.ink_3).a11y_hidden())
                        .child(words(store, 13., REGULAR, p.ink_2)),
                )
                .child(grid)
                .child(words(
                    if s.data.import049.memories_alone {
                        found::AFTER_MEMORIES
                    } else {
                        found::AFTER
                    },
                    12.,
                    REGULAR,
                    p.ink_3,
                ))
        }
    };
    let mut foot = foot(rules::hints(Stage::Found, false, None), false, None, s);
    foot.actions = vec![
        button(
            s,
            SCAN,
            found::SCAN_AGAIN,
            Weight::Plain,
            !s.data.import049.scanning,
            scan_again,
        ),
        button(
            s,
            NEXT,
            found::PICK_CHATS,
            Weight::Primary,
            opened.resume.is_none()
                && scan.is_some()
                && (found::can_pick(scan) || super::any_row(s, opened)),
            pick_chats,
        ),
    ];
    let mut page = col().w_full().min_w(0.).px(S24).py(S16).gap(S12);
    for run in s.data.import049.resumable() {
        let label = rows::resume_label(run, s.zone());
        let id = run.import_id.clone();
        let key = format!("import049-resume-{id}");
        let resume = crate::ui::action::compact(
            s,
            "Resume import",
            None,
            opened.resume.is_none(),
            move |s, tx| super::resume(s, &id, tx),
        )
        .key(key)
        .label(format!("Resume import, {label}"))
        .tab_index(BODY_TAB)
        .press_on_return();
        page = page.child(
            card(s).px(S12).py(S8).child(
                row()
                    .w_full()
                    .center_y()
                    .gap(S12)
                    .child(
                        words(label, FACT_TYPE, MEDIUM, p.ink)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .wrap(),
                    )
                    .child(resume),
            ),
        );
    }
    if opened.resume_failed {
        page = page.child(words(
            "Couldn’t open that import. Close Import and try again.",
            FACT_TYPE,
            REGULAR,
            p.danger,
        ));
    } else if opened.resume.is_some() {
        page = page.child(words("Checking the import…", FACT_TYPE, REGULAR, p.ink_2));
    }
    (page.child(body), foot)
}

fn found_card(s: &App, one: &Card) -> El {
    let p = &s.palette;
    let mut text = col().grow(1.).w(0.).min_w(0.).shrink().gap(S2).child(
        row()
            .gap(S8)
            .center_y()
            .child(words(one.name.clone(), 13., SEMIBOLD, p.ink).nowrap())
            .children(
                one.count
                    .clone()
                    .map(|count| words(count, 12., REGULAR, p.ink_3).nowrap()),
            ),
    );
    for line in &one.lines {
        text = text.child(words(line.clone(), 12., REGULAR, p.ink_2));
    }
    if let Some(say) = one.say {
        text = text.child(words(say, 12., REGULAR, p.ink_3));
    }
    card(s).grow(1.).w(0.).px(S16).py(14.).child(
        row()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .child(
                row()
                    .size(32., 32.)
                    .center()
                    .radius(RADIUS_CARD)
                    .fill(p.sheet_3)
                    .child(icon(
                        &icons::TERMINAL,
                        16.,
                        if one.quiet { p.ink_4 } else { p.ink_2 },
                    ))
                    .a11y_hidden(),
            )
            .child(text),
    )
}

/// One line of the chats' list. `at` is its place among the rows the arrows
/// move through.
#[derive(Clone)]
enum ChatLine {
    Heading {
        folder: String,
        says: String,
        menu: Option<(super::places::Menu, usize)>,
    },
    Memories {
        row: memories::Row,
        at: Option<usize>,
    },
    /// Where the folder's memories go, when it has no row for them.
    Elsewhere(String),
    Chat {
        row: chats::Row,
        at: Option<usize>,
    },
}

/// `groups` are the projects the chats go into, which say what is picked, and
/// `folders` where the chats are, which the list shows.
fn chats_page(
    s: &InWindow,
    opened: &Opened,
    groups: &[Group],
    folders: &[Group],
    known: &Known,
) -> (El, Foot) {
    let p = &s.palette;
    let (now, zone) = (s.fleet_model().now, s.zone());
    let order = chats::order(folders);
    let place = |one: Place| order.iter().position(|held| *held == one);
    let picks = &opened.picks;
    let mut lines = Vec::new();
    for group in folders {
        let at = place(Place::Goes(group.key.clone()));
        lines.push(ChatLine::Heading {
            folder: group.folder.clone(),
            says: group.going_words().unwrap_or_else(|| group.says()),
            menu: at.and_then(|at| Some((super::places::Menu::of(s, s.id(), group, at)?, at))),
        });
        // What is picked under another folder of the project counts for its
        // row, too.
        let whole = groups
            .iter()
            .find(|one| group.going.is_none() && one.key == group.key);
        if let Some(row) = memories::row(whole.unwrap_or(group), picks) {
            let at = place(Place::Memories(row.key.clone()));
            lines.push(ChatLine::Memories { row, at });
        } else if let Some(note) = &group.note {
            lines.push(ChatLine::Elsewhere(note.clone()));
        } else if let Some((_, folder)) = &group.elsewhere {
            lines.push(ChatLine::Elsewhere(counts::elsewhere_words(folder)));
        }
        for one in chats::rows(group, known, picks, now, zone) {
            let at = place(Place::Chat(one.chat.clone()));
            lines.push(ChatLine::Chat { row: one, at });
        }
    }
    let any = chats::any_picked(groups, picks);
    let all = |key: &'static str, label: &'static str, enabled, select| {
        crate::ui::action::compact(s, label, None, enabled, move |s, tx| {
            super::set_all(s, select, tx)
        })
        .key(key)
        .tab_index(BODY_TAB)
        .press_on_return()
    };
    let heads = row()
        .w_full()
        .min_w(0.)
        .px(20.)
        .gap(S12)
        .center_y()
        .child(
            words(chats::about(groups, picks), 13., REGULAR, p.ink_2)
                .key("import049-about")
                .grow(1.)
                .w(0.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            row()
                .gap(S6)
                .center_y()
                .child(all(
                    super::SELECT_ALL,
                    chats::SELECT_ALL,
                    chats::any_unpicked(groups, picks),
                    true,
                ))
                .child(all(super::DESELECT_ALL, chats::DESELECT_ALL, any, false)),
        )
        .child(
            words(chats::HARNESS, 12., REGULAR, p.ink_3)
                .w(HARNESS_W)
                .nowrap(),
        )
        .child(right(
            words(chats::LAST_ACTIVE, 12., REGULAR, p.ink_3).nowrap(),
            WHEN_W,
        ))
        .child(right(
            words(chats::HISTORY, 12., REGULAR, p.ink_3).nowrap(),
            HISTORY_W,
        ));
    // One stop for Tab, at the row that had the keyboard last.
    let on = opened.chat_at;
    let list = card(s)
        .key("import049-chats")
        .role("list")
        .label("Chats")
        .focus_group()
        .px(S8)
        .py(S8);
    let list = if lines.len() < VIRTUAL_AT {
        list.children(lines.iter().map(|line| chat_line(s, line, on)))
    } else {
        let lines: Rc<Vec<ChatLine>> = Rc::new(lines);
        let keys = lines.clone();
        list.growth(GrowthSpec::default()).virtual_rows(
            lines.len(),
            LINE,
            move |_: &App, i| {
                Cow::Owned(match keys.get(i) {
                    Some(
                        ChatLine::Chat { at: Some(at), .. }
                        | ChatLine::Memories { at: Some(at), .. },
                    ) => chat_key(*at),
                    Some(ChatLine::Heading {
                        menu: Some((_, at)),
                        ..
                    }) => super::places::heading_key(*at),
                    _ => format!("import049-line-{i}"),
                })
            },
            move |s: &App, i| lines.get(i).map_or_else(el, |line| chat_line(s, line, on)),
        )
    };
    let mut foot = foot(rules::hints(Stage::Chats, false, None), false, None, s);
    foot.actions = vec![
        button(s, BACK, rules::BACK, Weight::Plain, true, back),
        button(s, NEXT, chats::NEXT, Weight::Primary, any, set_up),
    ];
    (
        col()
            .w_full()
            .min_w(0.)
            .px(20.)
            .py(S16)
            .gap(S8)
            .children(super::programs::over_chats(s, opened))
            .child(heads)
            .child(list)
            .children(super::memories_row::notes(s)),
        foot,
    )
}

/// A box that is ticked, empty, or greyed for a chat that can't come.
pub(super) fn check(s: &App, picked: bool, can: bool) -> El {
    let p = &s.palette;
    let mark = row().size(16., 16.).center().radius(4.);
    if !can {
        mark.fill(p.sheet_3).border(1., p.rule).border_layout()
    } else if picked {
        mark.fill(p.ink).child(icon(&icons::CHECK, 12., p.sheet))
    } else {
        mark.fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
    }
}

/// `on` is the place of the row at which Tab enters the list.
fn chat_line(s: &App, line: &ChatLine, on: usize) -> El {
    let p = &s.palette;
    match line {
        ChatLine::Heading { folder, says, menu } => {
            let menu = menu.as_ref().map(|(menu, at)| (menu, *at));
            super::places::heading(s, folder, says, menu, on)
        }
        ChatLine::Memories { row: one, at } => {
            super::memories_row::draw(s, one, *at).focus_selected(*at == Some(on))
        }
        ChatLine::Elsewhere(says) => super::memories_row::elsewhere(s, says),
        ChatLine::Chat { row: one, at } => {
            let (ink, sub_ink) = if one.can {
                (p.ink, p.ink_3)
            } else {
                (p.faint_words(), p.ink_3)
            };
            let spoken = match (one.can, one.picked) {
                (false, _) => format!("{}, {}", one.title, one.why.as_deref().unwrap_or(&one.sub)),
                (true, true) => format!("{}, picked", one.title),
                (true, false) => format!("{}, not picked", one.title),
            };
            let line = row()
                .w_full()
                .min_w(0.)
                .h(LINE)
                .px(S12)
                .gap(S12)
                .center_y()
                .radius(RADIUS_CARD)
                .role("checkbox")
                .label(spoken)
                .child(check(s, one.picked, one.can).a11y_hidden())
                .child(
                    col()
                        .grow(1.)
                        .w(0.)
                        .min_w(0.)
                        .shrink()
                        .child(
                            row()
                                .w_full()
                                .min_w(0.)
                                .gap(S8)
                                .center_y()
                                .child(
                                    words(one.title.clone(), 13., REGULAR, ink)
                                        .nowrap()
                                        .min_w(0.)
                                        .shrink()
                                        .truncate(),
                                )
                                .children(one.mark.as_ref().map(|ChipMark(mark)| chip(s, mark))),
                        )
                        .child(
                            words(one.sub.clone(), 12., REGULAR, sub_ink)
                                .nowrap()
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        ),
                )
                .child(
                    words(one.harness.clone(), 12., REGULAR, sub_ink)
                        .w(HARNESS_W)
                        .nowrap(),
                )
                .child(right(
                    words(one.when.clone(), 12., REGULAR, sub_ink).nowrap(),
                    WHEN_W,
                ))
                .child(right(
                    words(one.history.clone(), 12., REGULAR, sub_ink).nowrap(),
                    HISTORY_W,
                ));
            match at {
                Some(at) => {
                    let chat = one.chat.clone();
                    line.key(chat_key(*at))
                        .focusable(true)
                        .focus_selected(*at == on)
                        .keyboard_focus_only()
                        .tab_index(BODY_TAB)
                        .hover(p.sheet_2)
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut App, tx: &mut Tx| toggle(s, &chat, tx))
                }
                None => line.disabled(true),
            }
        }
    }
}

/// A caption beside a project page's field.
fn caption(s: &App, label: &str, width: f32) -> El {
    words(label.to_owned(), 12., REGULAR, s.palette.ink_3)
        .w(width)
        .nowrap()
        .pt(S8)
}

/// A one-line field of the sheet.
fn field(s: &InWindow, edit: &rune::TextEdit, key: String, label: &str) -> El {
    let p = &s.palette;
    text_input(edit, TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
        .key(key)
        .label(label)
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .h(CONTROL_LARGE)
        .align_y(rune::Align::Center)
        .min_w(0.)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.picked_rule_strong)
        .tab_index(BODY_TAB)
}

/// A dropdown that opens a menu: Settings' face, as the hire form draws it.
/// A press, or Return or Space while it holds the keyboard, opens it. A
/// choice's detail, such as a model's provider and billing, goes on a line
/// under it, which the face grows to hold; a screen reader hears it once,
/// in the label.
fn dropdown(
    s: &InWindow,
    key: String,
    label: &str,
    shown: &Label,
    width: f32,
    open: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    crate::menu::trigger(choice(s, key, label, shown, width, open), menu_open)
}

/// The face of a field that opens its choices, as [`dropdown`] draws it.
pub(super) fn choice(
    s: &App,
    key: String,
    label: &str,
    shown: &Label,
    width: f32,
    open: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let open = Rc::new(open);
    let by_key = open.clone();
    crate::panes::settings::dropdown_with_detail(&shown.name, shown.detail.as_deref(), &s.palette)
        .key(key)
        .label(format!("{label}, {}", shown.spoken()))
        .w(width)
        .min_h(CONTROL_LARGE)
        .justify_between()
        .tab_index(BODY_TAB)
        .keyboard_focus_only()
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, tx))
        .on_key(move |s: &mut App, ev, tx| {
            let opens =
                matches!(&ev.key, Key::Enter) || matches!(&ev.key, Key::Text(text) if text == " ");
            if !opens || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                by_key(s, tx);
            }
            true
        })
}

/// Whether the sheet's Workspace menu is open in this window.
fn menu_open(s: &InWindow) -> bool {
    s.window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(super::WORKSPACE))
}

/// The Workspace menu: the registry's workspaces with their projects, those
/// that the pages before make, then New workspace…. Picking one sets the
/// page's workspace; nothing is sent before Import.
pub(super) fn open_workspaces(s: &mut App, at: usize, tx: &mut Tx) {
    let known = known(s);
    let Some(opened) = super::opened(s, tx.window_key()) else {
        return;
    };
    let spaces = setup::workspace_menu(&opened.setup, at, &known);
    let picked = opened
        .setup
        .projects
        .get(at)
        .map(|project| &project.workspace);
    let checked = if opened.setup.named_here(at).is_some() {
        Some(spaces.len())
    } else {
        spaces.iter().position(|(held, _, _)| Some(held) == picked)
    };
    let descriptions = spaces
        .iter()
        .enumerate()
        .map(|(row, (_, _, projects))| (row, projects.clone()))
        .collect();
    let mut items: Vec<crate::menu::Item> = spaces
        .into_iter()
        .map(|(workspace, name, _)| {
            crate::menu::Item::action(name, move |s: &mut App, tx: &mut Tx| {
                if change_workspace(s, tx.window_key(), |setup| {
                    setup.pick_workspace(at, workspace)
                }) {
                    tx.instant();
                }
            })
        })
        .collect();
    let new_at = items.len();
    items.push(crate::menu::Item::action(
        setup::NEW_WORKSPACE,
        move |s: &mut App, tx: &mut Tx| {
            change_workspace(s, tx.window_key(), |setup| setup.make_workspace(at));
            crate::ui::focus_when_shown(tx, NEW_WORKSPACE);
            tx.instant();
        },
    ));
    crate::menu::Opened::new(WORKSPACE.into(), setup::WORKSPACE, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .separators(vec![new_at])
        .descriptions(descriptions)
        .show(s, tx);
}

/// The dialog the model of the Alfonso continuing `chat` is chosen in, over
/// the sheet. `place` is its card's on the page.
pub(super) fn open_models(s: &mut App, chat: ChatRef, place: usize, tx: &mut Tx) {
    choose_model::open(s, Of::Import(chat), model_key(place), tx);
}

fn project_page(
    s: &InWindow,
    opened: &Opened,
    groups: &[Group],
    known: &Known,
    at: usize,
) -> (El, Foot) {
    let p = &s.palette;
    let window = s.id();
    let total = opened.setup.projects.len();
    let models = &s.data.import049.models;
    let Some((project, group)) = opened.setup.projects.get(at).and_then(|project| {
        Some((
            project,
            groups.iter().find(|group| group.key == project.key)?,
        ))
    }) else {
        return found_page(s, opened);
    };
    let page = setup::page(project, group, known, at, total);
    let shown = setup::workspace_words(&opened.setup, project, group, known);
    let folder_gone = super::folders::gone(s, opened, project);
    let named_here = opened.setup.named_here(at);
    let stands = super::programs::stands(s, opened);
    let no_model = no_model::on_page(project, models, stands);
    // A project that already has a head stays in its workspace: the page
    // names it, with no menu.
    let workspace = match &page.kept_workspace {
        Some(kept) => col().grow(1.).w(0.).min_w(0.).child(
            words(kept.clone(), FACT_TYPE, REGULAR, p.ink)
                .key("import049-workspace-kept")
                .wrap_anywhere(),
        ),
        None => col()
            .grow(1.)
            .w(0.)
            .min_w(0.)
            .gap(S6)
            .child(dropdown(
                s,
                super::WORKSPACE.into(),
                setup::WORKSPACE,
                &Label {
                    name: match named_here {
                        Some(_) => setup::NEW_WORKSPACE,
                        None => shown.as_deref().unwrap_or(setup::PICK_WORKSPACE),
                    }
                    .into(),
                    detail: None,
                },
                300.,
                move |s, tx| open_workspaces(s, at, tx),
            ))
            .children(named_here.map(|key| {
                let typed = opened.setup.typed(key).to_owned();
                let edit = opened.workspaces.get(key);
                let fresh = rune::TextEdit::new(typed.clone());
                field(
                    s,
                    edit.unwrap_or(&fresh),
                    NEW_WORKSPACE.into(),
                    setup::NAME_WORKSPACE,
                )
                .w(300.)
                .placeholder(setup::NAME_WORKSPACE, p.ink_3)
                .on_edit({
                    let key = key.clone();
                    move |s: &mut App| {
                        s.editor_or_spare(|s| {
                            let opened = opened_mut(s, window)?;
                            let workspace = opened.workspaces.entry(key.clone());
                            Some(workspace.or_insert_with(|| rune::TextEdit::new(typed.clone())))
                        })
                    }
                })
                .on_input_change(move |s: &mut App, _| workspace_named(s, window, at))
            }))
            .child(words(page.workspace_says, 12., REGULAR, p.ink_3)),
    };
    // The head a project already has is a fact, not a choice: every chat
    // picked becomes its hire.
    let heads = match &page.head {
        Some(head) => col().grow(1.).w(0.).min_w(0.).child(
            words(head.clone(), FACT_TYPE, MEDIUM, p.ink)
                .key("import049-head-existing")
                .wrap_anywhere(),
        ),
        None => head_choices(s, &page, at),
    };
    let facts = card(s)
        .px(S16)
        .py(S12)
        .gap(S10)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .child(caption(s, setup::FOLDER, 92.).pt(0.))
                .child(
                    col()
                        .grow(1.)
                        .w(0.)
                        .min_w(0.)
                        .child(words(page.folder.clone(), 13., REGULAR, p.ink).wrap_anywhere())
                        .child(if folder_gone {
                            super::folders::draw(s, group, project, at)
                        } else {
                            words(page.folder_says.clone(), 12., REGULAR, p.ink_3)
                        })
                        .children(
                            group
                                .from_words()
                                .map(|says| words(says, QUIET_TYPE, REGULAR, p.ink_3)),
                        ),
                ),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .child(fact_caption(
                    s,
                    setup::WORKSPACE,
                    page.kept_workspace.is_some(),
                ))
                .child(workspace),
        )
        .children(page.alone.is_none().then(|| {
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .child(fact_caption(s, setup::HEAD, page.head.is_some()))
                .child(heads)
        }));
    let cards = page.cards.iter().enumerate().map(|(place, one)| {
        let alfonso = project.alfonsos.iter().find(|held| held.chat == one.chat);
        let edit = opened.names.get(&one.chat);
        let empty = rune::TextEdit::new("");
        let chat = one.chat.clone();
        let name = field(s, edit.unwrap_or(&empty), name_key(place), setup::NAME)
            .w(230.)
            .on_edit({
                let chat = chat.clone();
                move |s: &mut App| {
                    s.editor_or_spare(|s| {
                        let opened = opened_mut(s, window)?;
                        let name = opened.names.entry(chat.clone());
                        Some(name.or_insert_with(|| rune::TextEdit::new("")))
                    })
                }
            })
            .on_input_change({
                let chat = chat.clone();
                move |s: &mut App, _| named(s, window, &chat)
            });
        let label = alfonso.and_then(|one| {
            setup::model_label(models, one, &s.data.model_names).or_else(|| {
                setup::has_to_choose(models, one).then(|| Label {
                    name: setup::CHOOSE_MODEL.into(),
                    detail: None,
                })
            })
        });
        let model: El = match label {
            Some(label) => {
                let chat = chat.clone();
                let spoken = format!(
                    "{}, {}, {}",
                    setup::MODEL_MENU,
                    label.spoken(),
                    one.continues
                );
                choose_model::opener(choice(
                    s,
                    model_key(place),
                    setup::MODEL_MENU,
                    &label,
                    230.,
                    move |s, tx| open_models(s, chat.clone(), place, tx),
                ))
                .label(spoken)
            }
            None => no_model
                .iter()
                .find(|held| held.chat == one.chat)
                .map_or_else(el, |held| super::no_model::draw(s, held, place)),
        };
        let another = {
            let chat = chat.clone();
            super::art::another_button(
                s,
                avatar_key(place),
                format!("{}, {}", rules::ANOTHER_AVATAR, one.continues),
                move |s: &mut App, tx: &mut Tx| another_avatar(s, &chat, tx),
            )
        };
        let open_picker = {
            let chat = chat.clone();
            move |s: &mut App, tx: &mut Tx| super::avatar::open(s, &chat, tx)
        };
        let label = format!(
            "{}, {}",
            alfonso_core::panes::details_dialog::CHANGE_AVATAR,
            one.continues
        );
        let change = super::art::change_button(
            s,
            super::avatar::change_key(place),
            label.clone(),
            open_picker.clone(),
        );
        // The picker opens under the card of the Alfonso it chooses for.
        let picker = opened
            .choosing
            .as_ref()
            .filter(|(held, _)| *held == chat)
            .map(|(_, choosing)| {
                row()
                    .w_full()
                    .min_w(0.)
                    .pt(S4)
                    .child(crate::dialog::avatar_picker::editor(
                        s,
                        crate::dialog::avatar_picker::Editor {
                            prompt: None,
                            selectable: false,
                            guard: None,
                            picker: &choosing.picker,
                            art: &choosing.art,
                            keys: &super::avatar::KEYS,
                            actions: super::avatar::ACTIONS,
                        },
                    ))
            });
        card(s)
            .key(format!("import049-alfonso-{place}"))
            .px(S16)
            .py(S12)
            .gap(S8)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .child(role_chip(s, &one.role))
                    .child(icon(&icons::MESSAGE_SQUARE, 14., p.ink_3).a11y_hidden())
                    .child(
                        words(one.continues.clone(), 12., REGULAR, p.ink_3)
                            .nowrap()
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S12)
                    .center_y()
                    .child(super::art::creature_button(
                        opened
                            .art
                            .paint(alfonso.map(|one| &one.avatar), PickerSize::Tile),
                        label,
                        open_picker,
                    ))
                    .child(
                        col()
                            .grow(1.)
                            .w(0.)
                            .min_w(0.)
                            .gap(S6)
                            .child(
                                row()
                                    .gap(S8)
                                    .center_y()
                                    .child(caption(s, setup::NAME, 44.).pt(0.))
                                    .child(name)
                                    .child(another)
                                    .child(change),
                            )
                            .child(
                                row()
                                    .w_full()
                                    .min_w(0.)
                                    .gap(S8)
                                    .center_y()
                                    .child(caption(s, setup::RUNS, 44.).pt(0.))
                                    .child(
                                        row()
                                            .w(120.)
                                            .h(32.)
                                            .px(S10)
                                            .center_y()
                                            .radius(6.)
                                            .fill(p.sheet_3)
                                            .label(format!("Harness, {}", one.harness))
                                            .child(
                                                words(one.harness.clone(), 13., REGULAR, p.ink_2)
                                                    .nowrap(),
                                            ),
                                    )
                                    .child(model),
                            ),
                    ),
            )
            .children(picker)
    });
    let body = col()
        .w_full()
        .min_w(0.)
        .px(S24)
        .py(S16)
        .gap(S12)
        .child(
            row()
                .gap(S8)
                .center_y()
                .child(words(page.count.clone(), 12., REGULAR, p.ink_3).nowrap())
                .child(words(page.name.clone(), 15., SEMIBOLD, p.ink).role("heading")),
        )
        .child(facts)
        .children(page.alone.map(|says| {
            words(says, QUIET_TYPE, REGULAR, p.ink_3)
                .key("import049-alone")
                .px(S16)
        }))
        .children(cards);
    let menu = menu_open(s);
    let missing = if super::folders::looked_gone(s, project) {
        Some(gone::FOOT.to_owned())
    } else {
        setup::missing(project, group, &opened.setup, models, stands)
    };
    let mut foot = foot(
        rules::hints(Stage::Project(at), menu, None),
        menu,
        missing.clone().map(|why| (why, false)),
        s,
    );
    foot.actions = vec![
        button(s, BACK, rules::BACK, Weight::Plain, true, back),
        button(
            s,
            NEXT,
            setup::next_words(at, total),
            Weight::Primary,
            // While a creature is being chosen, the page waits for Use or
            // Cancel.
            missing.is_none() && opened.choosing.is_none(),
            move |s, tx| next_project(s, at, tx),
        ),
    ];
    (body, foot)
}

/// The caption of a project page's Workspace or Head row: level with a fact
/// written beside it, or lowered to the middle of the control beside it.
fn fact_caption(s: &App, label: &str, fact: bool) -> El {
    let caption = caption(s, label, 92.);
    if fact { caption.pt(0.) } else { caption }
}

/// The Head row's choices: each picked chat as a radio, then the line that
/// says the others become its hires.
fn head_choices(s: &App, page: &setup::Page, at: usize) -> El {
    let p = &s.palette;
    col()
        .grow(1.)
        .w(0.)
        .min_w(0.)
        .gap(S2)
        .role("radiogroup")
        .label(setup::HEAD)
        .children(page.heads.iter().enumerate().map(|(place, choice)| {
            let chat = choice.chat.clone();
            crate::ui::pressable(
                row()
                    .key(head_key(place))
                    .role("radio")
                    .label(format!("{}, {}", choice.title, choice.harness))
                    .focusable(true)
                    .focus_selected(choice.on)
                    .keyboard_focus_only()
                    .tab_index(BODY_TAB)
                    .cursor(Cursor::Pointer)
                    .radius(6.)
                    .px(S8)
                    .py(S4)
                    .gap(S8)
                    .center_y()
                    .hover(p.sheet_2)
                    .child(radio(s, choice.on).a11y_hidden())
                    .child(
                        words(choice.title.clone(), 13., REGULAR, p.ink)
                            .nowrap()
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .a11y_hidden(),
                    )
                    .child(
                        words(choice.harness.clone(), 12., REGULAR, p.ink_3)
                            .nowrap()
                            .a11y_hidden(),
                    ),
                move |s: &mut App, tx: &mut Tx| {
                    if change_project(s, tx.window_key(), at, |project| {
                        let changed = project.head.as_ref() != Some(&chat);
                        project.head = Some(chat.clone());
                        changed
                    }) {
                        tx.instant();
                    }
                },
            )
        }))
        .child(
            words(setup::OTHERS_HIRES, 12., REGULAR, p.ink_3)
                .pl(S8)
                .pt(S4),
        )
}

/// A round mark, filled when on.
fn radio(s: &App, on: bool) -> El {
    let p = &s.palette;
    let mark = row().size(16., 16.).center().radius(8.);
    if on {
        mark.fill(p.ink)
            .child(el().size(6., 6.).radius(3.).fill(p.sheet))
    } else {
        mark.fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
    }
}

fn review_page(s: &InWindow, opened: &Opened, groups: &[Group], known: &Known) -> (El, Foot) {
    let p = &s.palette;
    let cards = review::cards(
        &opened.setup,
        groups,
        known,
        &s.data.import049.models,
        &s.data.model_names,
    );
    let avatar_of = |chat: &ChatRef| {
        opened
            .setup
            .projects
            .iter()
            .flat_map(|project| &project.alfonsos)
            .find(|one| one.chat == *chat)
            .map(|one| &one.avatar)
    };
    let launching = opened.launching.as_ref();
    let sending = launching.is_some_and(|one| one.sending);
    let refusal = launching.and_then(|one| one.failure.as_ref());
    let on_card = |project: &setup::Project| {
        let id = launching?.launch.id_of(&project.key);
        refusal?.on_card_of(project, id, s.data.operator_prompt())
    };
    // What went through before the stop isn't sent again.
    let added =
        |project: &setup::Project| launching.is_some_and(|one| one.launch.added(&project.key));
    let body = col()
        .w_full()
        .min_w(0.)
        .px(S24)
        .py(S16)
        .gap(S12)
        .children(super::programs::over_review(s, opened))
        .children((!opened.setup.projects.is_empty()).then(|| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(
                    words(review::about(&opened.setup, groups), 13., REGULAR, p.ink_2)
                        .key("import049-review-about"),
                )
                .children(
                    refusal
                        .and_then(|refusal| refusal.over_cards(s.data.operator_prompt()))
                        .map(|why| {
                            words(why.into_owned(), QUIET_TYPE, REGULAR, p.danger)
                                .key("import049-refused-all")
                                .role("status")
                        }),
                )
        }))
        .children(cards.iter().enumerate().map(|(at, one)| {
            let project = opened.setup.projects.get(at);
            let folder = project
                .filter(|project| super::folders::gone(s, opened, project))
                .and_then(|project| {
                    let group = groups.iter().find(|group| group.key == project.key)?;
                    Some(super::folders::draw(s, group, project, at))
                });
            let refused = project.and_then(on_card).filter(|_| folder.is_none());
            let added = project.is_some_and(added);
            card(s)
                .key(format!("import049-review-{at}"))
                .px(S16)
                .py(S12)
                .gap(S4)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .pb(S4)
                        .child(
                            words(one.name.clone(), 13., SEMIBOLD, p.ink)
                                .nowrap()
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        )
                        .child(
                            words(one.sub.clone(), 12., REGULAR, p.ink_3)
                                .nowrap()
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        ),
                )
                .children(added.then(|| {
                    row()
                        .key(format!("import049-added-{at}"))
                        .role("status")
                        .label(review::ADDED)
                        .gap(S8)
                        .center_y()
                        .child(icon(&icons::CIRCLE_CHECK, 14., p.ok).a11y_hidden())
                        .child(
                            words(review::ADDED, QUIET_TYPE, REGULAR, p.ink_2)
                                .nowrap()
                                .a11y_hidden(),
                        )
                }))
                .child(
                    row()
                        .gap(S8)
                        .center_y()
                        .child(icon(&icons::BRAIN, 14., p.ink_3).a11y_hidden())
                        .child(
                            words(one.knowledge.clone(), 12., REGULAR, p.ink_2)
                                .grow(1.)
                                .w(0.)
                                .min_w(0.),
                        ),
                )
                .children(folder)
                .children(refused.map(|why| {
                    words(why.into_owned(), QUIET_TYPE, REGULAR, p.danger)
                        .key("import049-refused")
                        .role("status")
                }))
                .children(one.lines.iter().map(|line| {
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S12)
                        .py(S4)
                        .center_y()
                        .child(opened.art.paint(avatar_of(&line.chat), PickerSize::Earlier))
                        .child(
                            words(line.name.clone(), 13., MEDIUM, p.ink)
                                .w(120.)
                                .nowrap()
                                .truncate(),
                        )
                        .child(
                            words(line.role.clone(), 12., REGULAR, p.ink_3)
                                .w(150.)
                                .nowrap()
                                .truncate(),
                        )
                        .child(
                            words(line.title.clone(), 12., REGULAR, p.ink_2)
                                .grow(1.)
                                .w(0.)
                                .min_w(0.)
                                .shrink()
                                .nowrap()
                                .truncate(),
                        )
                        .child(right(runs_words(s, line), RUNS_W))
                }))
                .children(
                    one.note
                        .clone()
                        .map(|note| words(note, QUIET_TYPE, REGULAR, p.ink_3).pt(S4)),
                )
        }))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .px(S12)
                .py(S10)
                .radius(8.)
                .fill(p.sheet_3)
                .child(icon(&icons::SHIELD_CHECK, 16., p.ink_3).a11y_hidden())
                .child(
                    words(review::promise(&opened.setup), 12., REGULAR, p.ink_2)
                        .grow(1.)
                        .w(0.),
                ),
        );
    // A refused start that stands on its project's card isn't said again. A
    // stopped registry change is, in short: its card may be out of sight.
    let failure = refusal
        .filter(|refusal| {
            refusal.in_both()
                || opened
                    .setup
                    .projects
                    .iter()
                    .all(|one| on_card(one).is_none())
        })
        .map(|refusal| refusal.words.clone());
    // Without the list of projects nobody can say which folders are projects
    // already, so a press could send nothing.
    let unlisted = s.data.projects.registry.is_none();
    let off = unlisted
        .then_some(alfonso_core::panes::projects::LIST_UNREAD)
        .or_else(|| super::programs::off_words(s, opened))
        .map(str::to_owned)
        .or_else(|| super::folders::off_words(s, opened, groups))
        .or_else(|| {
            let stands = super::programs::stands(s, opened);
            review::no_model_words(&opened.setup, &s.data.import049.models, stands)
        });
    let note = match &off {
        Some(why) => Some((why.clone(), false)),
        None => failure.map(|why| (why, true)),
    };
    let mut foot = foot(rules::hints(Stage::Review, false, None), false, note, s);
    foot.actions = vec![
        button(s, BACK, rules::BACK, Weight::Plain, !sending, back),
        import_button(
            s,
            &review::import_words(&opened.setup),
            !sending && off.is_none(),
        )
        // The keyboard arrives here, so it can stay while Import is off.
        .bind(|el| {
            el.disabled(sending)
                .focusable(!sending)
                .aria_disabled(sending || off.is_some())
        }),
    ];
    (body, foot)
}

fn run_page(s: &InWindow, opened: &Opened) -> (El, Foot) {
    let p = &s.palette;
    let run = opened
        .run
        .as_deref()
        .and_then(|id| s.data.import049.run(id));
    let steps = super::programs::steps(s, opened);
    let view = run.map(|run| super::run_view(s, &opened.projects, run));
    let ids: Vec<&str> = steps
        .iter()
        .chain(
            view.iter()
                .flat_map(|view| &view.groups)
                .flat_map(|group| &group.lines),
        )
        .map(|line| line.row.as_str())
        .collect();
    let stop = stop_of(opened, &ids);
    let Some(view) = &view else {
        let failure = opened
            .launching
            .as_ref()
            .and_then(|one| one.failure.as_ref())
            .map(|refusal| refusal.words.clone());
        let body = col()
            .w_full()
            .min_w(0.)
            .px(S24)
            .py(S16)
            .gap(S12)
            .children((!steps.is_empty()).then(|| {
                card(s)
                    .key("import049-run")
                    .px(S8)
                    .py(S8)
                    .children(steps.iter().map(|line| run_line(s, opened, line, stop)))
            }))
            .child(match failure {
                Some(why) => words(why, 13., REGULAR, p.danger),
                None => words(rows::STARTING, 13., REGULAR, p.ink_2).key("import049-starting"),
            });
        let mut foot = foot(Vec::new(), false, None, s);
        foot.actions = vec![button(
            s,
            CLOSE,
            rules::CLOSE,
            Weight::Plain,
            true,
            crate::dialog::close_pressed,
        )];
        return (body, foot);
    };
    let mut top = row().gap(S12).center_y().child(
        words(view.line.clone(), 13., MEDIUM, p.ink)
            .nowrap()
            .key("import049-run-line"),
    );
    if let Some(done) = view.progress {
        top = top.child(
            row()
                .w(220.)
                .h(6.)
                .radius(3.)
                .fill(p.rule)
                .a11y_hidden()
                .child(
                    el().w(220. * done.clamp(0., 1.))
                        .h(6.)
                        .radius(3.)
                        .fill(p.ink_2),
                ),
        );
    }
    let groups = card(s)
        .key("import049-run")
        .px(S8)
        .py(S8)
        .children(steps.iter().map(|line| run_line(s, opened, line, stop)))
        .children(view.groups.iter().map(|group| {
            col()
                .w_full()
                .min_w(0.)
                .child(
                    words(group.name.clone(), 12., SEMIBOLD, p.ink_2)
                        .px(S12)
                        .pt(S8)
                        .pb(S4)
                        .role("heading"),
                )
                .children(
                    group
                        .lines
                        .iter()
                        .map(|line| run_line(s, opened, line, stop)),
                )
        }));
    let body = col()
        .w_full()
        .min_w(0.)
        .px(S24)
        .py(S16)
        .gap(S12)
        .child(top)
        .child(groups)
        .children((!view.ended).then(|| words(rows::AFTER, 12., REGULAR, p.ink_3)));
    let does = rows::foot_return(view);
    let mut foot = foot(rules::hints(Stage::Import, false, does), false, None, s);
    foot.actions = vec![if view.ended {
        button(
            s,
            CLOSE,
            rules::DONE,
            Weight::Primary,
            true,
            crate::dialog::close_pressed,
        )
    } else {
        button(
            s,
            CLOSE,
            rules::CLOSE,
            Weight::Plain,
            true,
            crate::dialog::close_pressed,
        )
    }];
    (body, foot)
}

/// A row's mark: ticked, failed, under way or still to come.
fn mark(s: &App, mark: Mark) -> El {
    let p = &s.palette;
    match mark {
        Mark::Done => icon(&icons::CIRCLE_CHECK, 16., p.ok),
        Mark::Failed => icon(&icons::CIRCLE_ALERT, 16., p.danger),
        Mark::Running => el()
            .size(16., 16.)
            .radius(8.)
            .border(2., p.ink_3)
            .border_layout(),
        Mark::Pending => el()
            .size(16., 16.)
            .radius(8.)
            .border(1., p.rule)
            .border_layout(),
    }
}

fn dot_ink(p: &crate::palette::Palette, dot: Mark) -> Color {
    match dot {
        Mark::Done => p.ink_3,
        Mark::Running => p.ink,
        Mark::Failed => p.danger,
        Mark::Pending => p.rule,
    }
}

/// The row at which Tab enters `rows`: the one that had the keyboard last,
/// else the first.
pub(super) fn stop_of<'a>(opened: &Opened, rows: &[&'a str]) -> Option<&'a str> {
    let held = opened.row_at.as_deref();
    rows.iter()
        .find(|row| Some(**row) == held)
        .or(rows.first())
        .copied()
}

/// How one of a run row's buttons is drawn: plain (`strong` false) or filled
/// for a field replacement, with where Tab stops on it.
struct RowActionSpec {
    key: String,
    label: &'static str,
    strong: bool,
    enabled: bool,
    tab: i32,
}

/// Draws a run row's button, spoken as `<label>, <name>` so its name says
/// which row's action it is.
fn row_action(
    s: &App,
    name: &str,
    spec: RowActionSpec,
    action: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    crate::ui::pressable(
        row()
            .key(spec.key)
            .role("button")
            .label(format!("{}, {name}", spec.label))
            .focusable(spec.enabled)
            .disabled(!spec.enabled)
            .keyboard_focus_only()
            .tab_index(spec.tab)
            .cursor(crate::ui::hand_if(spec.enabled))
            .h(CONTROL_REGULAR)
            .px(S12)
            .center()
            .radius(6.)
            .fill(if spec.strong { p.main_fill } else { p.sheet })
            .border(
                1.,
                if spec.strong {
                    p.main_fill
                } else {
                    p.control_rule
                },
            )
            .border_layout()
            .child(
                words(
                    spec.label,
                    12.,
                    MEDIUM,
                    if spec.strong { p.main_ink } else { p.ink },
                )
                .nowrap()
                .a11y_hidden(),
            ),
        action,
    )
}

/// `stop` is the row at which Tab enters the rows.
pub(super) fn run_line(s: &InWindow, opened: &Opened, line: &RunLine, stop: Option<&str>) -> El {
    let p = &s.palette;
    let stop = stop == Some(line.row.as_str());
    let failed = line.mark == Mark::Failed;
    let creature: El = if line.program {
        row()
            .size(28., 28.)
            .center()
            .child(icon(&icons::DOWNLOAD, 16., p.ink_3))
            .a11y_hidden()
    } else if line.knowledge {
        row()
            .size(28., 28.)
            .center()
            .child(icon(&icons::BRAIN, 16., p.ink_3))
            .a11y_hidden()
    } else if let Some(new) = line.chat.as_ref().and_then(|chat| opened.avatars.get(chat)) {
        opened.art.paint(Some(new), PickerSize::Earlier)
    } else if let Some(agent) = line.agent.as_deref().and_then(|id| s.agent(id)) {
        crate::ui::avatar(s, agent, 28.).a11y_hidden()
    } else {
        el().size(28., 28.)
    };
    let retrying = opened.retrying.contains(&line.row);
    let tab = if stop { BODY_TAB } else { -1 };
    // Drawn before the row's own button, so Tab goes row, "Open the Catalog",
    // Try again, and the arrows between rows are untouched.
    let catalog_button = line.catalog_package.as_ref().map(|_| {
        let row_id = line.row.clone();
        row_action(
            s,
            &line.name,
            RowActionSpec {
                key: row_catalog_key(&line.row),
                label: rules::OPEN_CATALOG,
                strong: false,
                enabled: !retrying,
                tab,
            },
            move |s, tx| open_catalog(s, &row_id, tx),
        )
    });
    let button = line.button.as_ref().map(|button| {
        let (label, strong) = match button {
            Button::Open(_) | Button::Memories(_) => (rules::OPEN_ALFONSO, false),
            Button::TryAgain => (
                rules::TRY_AGAIN,
                line.retry_edits.name || line.retry_edits.tag,
            ),
        };
        let row_id = line.row.clone();
        row_action(
            s,
            &line.name,
            RowActionSpec {
                key: row_button_key(&line.row),
                label,
                strong,
                enabled: !retrying,
                tab,
            },
            move |s, tx| press_row(s, &row_id, tx),
        )
    });
    let dots = line.dots.as_ref().map(|dots| {
        row().gap(3.).a11y_hidden().children(
            dots.iter()
                .map(|dot| el().size(14., 6.).radius(3.).fill(dot_ink(p, *dot))),
        )
    });
    let mut said = line.says.clone();
    if let Some(why) = opened.retry_failed.get(&line.row) {
        said = format!("{said} {why}");
    }
    let heard = match &line.why {
        Some(why) => format!("{said} {why}"),
        None => said.clone(),
    };
    let spoken = match &line.role {
        Some(role) => format!("{}, {role}, {heard}", line.name),
        None => format!("{}, {heard}", line.name),
    };
    // A failure can explain both what stopped the import and what was
    // already created. Let the row grow rather than cutting off the result.
    let status = words(said, 12., REGULAR, if failed { p.danger } else { p.ink_3 });
    // Rows without the extra button draw exactly as before.
    let buttons = match (catalog_button, button) {
        (None, button) => button.unwrap_or_else(|| el().w(74.).h(28.)),
        (catalog, button) => row().gap(S8).center_y().children(catalog).children(button),
    };
    let main = row()
        .key(row_key(&line.row))
        .role("group")
        .label(spoken)
        .focusable(true)
        // The arrows move through the rows; Tab stops at one of them, then
        // at its button or buttons.
        .tab_index(if stop { BODY_TAB } else { -1 })
        .keyboard_focus_only()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S12)
        .py(S8)
        .center_y()
        .radius(RADIUS_CARD)
        .child(mark(s, line.mark).a11y_hidden())
        .child(creature)
        // The name, with its role as the run reports it under it.
        .child(
            col()
                .w(170.)
                .min_w(0.)
                .gap(S2)
                .a11y_hidden()
                .child(
                    words(line.name.clone(), 13., MEDIUM, p.ink)
                        .nowrap()
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(line.role.clone().map(|role| {
                    words(role, QUIET_TYPE, REGULAR, p.ink_3)
                        .nowrap()
                        .min_w(0.)
                        .shrink()
                        .truncate()
                })),
        )
        .child(
            col()
                .grow(1.)
                .w(0.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .a11y_hidden()
                .child(if failed {
                    status.w_full().min_w(0.)
                } else {
                    status.w_full().min_w(0.).nowrap().truncate()
                })
                .children(line.why.clone().map(|why| {
                    words(why, QUIET_TYPE, REGULAR, p.ink_2)
                        .key(format!("import049-why-{}", line.row))
                        .w_full()
                        .min_w(0.)
                        .wrap()
                })),
        )
        .children(dots)
        .child(buttons);
    col()
        .w_full()
        .min_w(0.)
        .child(main)
        .children(
            line.retry_edits
                .name
                .then(|| retry_field(s, opened, line, true)),
        )
        .children(
            line.retry_edits
                .tag
                .then(|| retry_field(s, opened, line, false)),
        )
}

fn retry_field(s: &InWindow, opened: &Opened, line: &RunLine, name: bool) -> El {
    let window = s.id();
    let row_id = line.row.clone();
    let (edits, key, label, fallback) = if name {
        (
            &opened.renames,
            rename_key(&line.row),
            setup::NAME,
            line.name.clone(),
        )
    } else {
        (
            &opened.retags,
            retag_key(&line.row),
            "Tag",
            line.tag.clone().unwrap_or_default(),
        )
    };
    let hint = if name {
        Some(rows::PICK_ANOTHER)
    } else if !line.retry_edits.name {
        Some(rows::PICK_ANOTHER_TAG)
    } else {
        None
    };
    let empty = rune::TextEdit::new(fallback.clone());
    row()
        .pl(68.)
        .pb(S6)
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(caption(s, label, 44.).pt(0.).a11y_hidden())
        .child(
            field(s, edits.get(&line.row).unwrap_or(&empty), key, label)
                .w(200.)
                .on_edit(move |s: &mut App| {
                    s.editor_or_spare(|s| {
                        let opened = opened_mut(s, window)?;
                        let edits = if name {
                            &mut opened.renames
                        } else {
                            &mut opened.retags
                        };
                        Some(
                            edits
                                .entry(row_id.clone())
                                .or_insert_with(|| rune::TextEdit::new(fallback.clone())),
                        )
                    })
                }),
        )
        .children(hint.map(|hint| {
            words(hint, 12., REGULAR, s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .nowrap()
                .truncate()
        }))
}
