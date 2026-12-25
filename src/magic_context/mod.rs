//! The Magic Context place, including the memory list and its detail column.

mod dreamer;
mod memories;
pub(crate) mod notes;
mod panes;
mod place;
mod simulator;
mod workspace_scenes;
mod you;

pub(crate) use dreamer::open_memories;
pub(crate) use panes::{group_key, group_pane};
pub(crate) use place::draw_projects;
pub(crate) use simulator::SCENES as SIMULATOR_SCENES;
pub(crate) use workspace_scenes::SCENES as WORKSPACE_SCENES;

use alfonso_core::{
    magic_context::{category_words, dispatch::Step, memories::Platform, place::Action},
    wire::commands::AppPreviewRequest,
};
use rune::{
    Cursor, El, GrowthSpec, Key, KeyEvent, Mods, PhysicalInput, ScrollSpec, Tx, col, el, row,
};
use std::{ops::Range, rc::Rc};

use crate::state::InWindow;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S2, S24};
use crate::{
    icons, menu,
    panes::Drawn,
    shown::Shown,
    source::magic_context as source,
    state::{
        App,
        magic_context::{ProjectTabs, Seen, Slot, TabLine},
    },
    ui::{REGULAR, icon, label, picker, pressable},
};

const ROOT: &str = "magic-context-place";
const TAB_LIST: &str = "mc-tab-list";

/// The rows of the project tab's two lists a window's view shows: the
/// tasks', then the runs'.
pub(crate) fn tab_lists(seen: Seen) -> (Vec<TabLine>, Vec<TabLine>) {
    use alfonso_core::magic_context::place::Tab;
    match seen.view.tab {
        Tab::Dreamer => (dreamer::task_lines(seen), dreamer::run_lines(seen)),
        Tab::Memories | Tab::Simulator => (Vec::new(), Vec::new()),
    }
}

/// The rows of the project tab's lists that are in sight in a window, each
/// list by its own range: the rows it asks reads, previews and model names
/// for.
pub(crate) fn tab_lines_in_sight(seen: Seen) -> Vec<TabLine> {
    let (tasks, runs) = tab_lists(seen);
    let tabs = &seen.view.tabs;
    let within = |lines: Vec<TabLine>, sight: &Range<usize>| {
        lines.into_iter().skip(sight.start).take(sight.len())
    };
    within(tasks, &tabs.task_sight)
        .chain(within(runs, &tabs.sight))
        .collect()
}

fn tab_view(s: &InWindow) -> El {
    if let Some(idle) = dreamer::idle_view(s) {
        return idle;
    }
    let (tasks, runs) = tab_lists(s.magic());
    let runs_scroll = dreamer::runs_scroll(s.magic());
    dreamer::body(
        s,
        tab_list(
            s,
            dreamer::TASK_LIST,
            format!("{}-scroll", dreamer::TASK_LIST),
            tasks,
            [dreamer::TASKS_EDGE; 2],
            |tabs| &mut tabs.task_sight,
        ),
        tab_list(
            s,
            TAB_LIST,
            runs_scroll,
            runs,
            [dreamer::RUNS_START, S24],
            |tabs| &mut tabs.sight,
        ),
    )
}

/// One of the project tab's lists, keyed `key`: it scrolls in an element
/// keyed `scroll`, which starts at its top again when that key changes,
/// builds only the rows near sight, `inset` in from its left and right,
/// and keeps the range of rows in sight in the window's view where `sight`
/// points.
fn tab_list(
    s: &InWindow,
    key: &'static str,
    scroll: String,
    lines: Vec<TabLine>,
    [left, right]: [f32; 2],
    sight: fn(&mut ProjectTabs) -> &mut Range<usize>,
) -> El {
    let window = s.id();
    let seen = s.magic();
    let lines = Rc::new(lines);
    let keys = lines.clone();
    let names_revision = seen
        .run_detail()
        .is_some()
        .then(|| Shown::version(&s.data.model_names));
    let rows = col()
        .w_full()
        .min_w(0.)
        .pl(left)
        .pr(right)
        .pt(S24)
        .pb(S24)
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines.len(),
            32.,
            move |s: &App, at| {
                let key = dreamer::line_key(s.magic_context(window), keys[at]);
                format!("slot-{key}").into()
            },
            move |s: &App, at| {
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                dreamer::draw(s, lines[at])
            },
        )
        .virtual_rows_version((
            Shown::version(&s.data.magic_context),
            Shown::version(&s.window().magic),
            s.model.now,
            names_revision,
        ))
        .virtual_overscan(0., 0.)
        .on_visible_rows(move |s: &mut App, range| {
            if let Some(state) = s.windows.live_mut(window) {
                let held = sight(&mut Shown::quiet(&mut state.magic).tabs);
                if *held != range {
                    *held = range;
                    s.wake_for_poll();
                }
            }
            false
        });
    col().key(key).w_full().grow(1.).min_h(0.).min_w(0.).child(
        col()
            .key(scroll)
            .w_full()
            .grow(1.)
            .min_h(0.)
            .min_w(0.)
            .scroll(ScrollSpec::default())
            .child(rows),
    )
}

fn available(s: &InWindow, slot: Slot, params: &AppPreviewRequest) -> bool {
    s.magic()
        .view
        .commands
        .get(&slot)
        .is_some_and(|dispatch| dispatch.control(params).is_some())
}

fn chevron(s: &App, open: bool) -> El {
    icon(
        if open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        },
        12.,
        s.palette.ink_3,
    )
    .a11y_hidden()
}

fn tab_control(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || ev.key != Key::Escape {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(id) = s.windows.get(window).magic.tabs.run else {
        return false;
    };
    dreamer::toggle_run(s, window, id);
    crate::ui::focus_when_shown(tx, dreamer::run_key(id));
    true
}

pub(crate) fn pane(s: &InWindow) -> Drawn {
    Drawn {
        body: place::draw(s).key(ROOT),
        count: None,
        bare: true,
        trailing: None,
        recessed: false,
        column: None,
    }
}

pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    place::key(s, ev, tx)
}

pub(crate) fn tab_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Tab
        || ev.mods.cmd
        || ev.mods.ctrl
        || ev.mods.alt
        || ev.mods.logo
        || s.windows.get(tx.window_key()).menu.is_some()
    {
        return false;
    }
    if !source::visible(s, tx.window_key()) {
        return panes::group_tab(s, ev.mods.shift, tx);
    }
    if !(tx.focus_within(ROOT)
        || s.windows
            .get(tx.window_key())
            .focused_pane
            .is_some_and(|pane| tx.focused() == Some(crate::holder::pane_key(pane).as_str())))
    {
        return false;
    }
    place::next_control(s, ev.mods.shift, tx);
    true
}

fn control(
    s: &App,
    key: &str,
    words: &str,
    weight: Weight,
    glyph: Option<&'static rune::Icon>,
    enabled: bool,
) -> El {
    action::pointer_focus(&s.palette, words, weight, Size::Compact, glyph, enabled)
        .key(key.to_owned())
        .min_w(0.)
        .shrink()
}

fn button(
    s: &App,
    key: &str,
    words: &str,
    act: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(control(s, key, words, Weight::Plain, None, true), act)
}

fn command(
    s: &InWindow,
    slot: Slot,
    key: &str,
    words: &str,
    params: Option<AppPreviewRequest>,
    unavailable: Option<&str>,
) -> El {
    bind_command(s, slot, key, words, params, unavailable, |ready| {
        control(s, key, words, Weight::Plain, None, ready)
    })
}

fn detail_command(
    s: &InWindow,
    key: &str,
    action: Action,
    params: Option<AppPreviewRequest>,
) -> El {
    let words = action.words();
    let (weight, glyph) = match action {
        Action::Archive => (Weight::Plain, Some(&icons::ARCHIVE)),
        Action::Delete => (Weight::PlainDanger, None),
        Action::Undo => (Weight::Plain, Some(&icons::UNDO_2)),
        _ => return command(s, Slot::Detail, key, words, params, None),
    };
    bind_command(s, Slot::Detail, key, words, params, None, |ready| {
        control(s, key, words, weight, glyph, ready)
    })
}

fn bind_command(
    s: &InWindow,
    slot: Slot,
    key: &str,
    words: &str,
    params: Option<AppPreviewRequest>,
    unavailable: Option<&str>,
    face: impl FnOnce(bool) -> El,
) -> El {
    let (c, notice) = bound_command(s, slot, key, words, params, unavailable, face);
    col()
        .gap(S2)
        .child(c)
        .children(notice.map(|notice| label(notice, 11., REGULAR, s.palette.ink_3)))
}

/// A command's face and handlers use the same readiness decision. A refused
/// preview or run can also have a message beside the disabled control.
fn bound_command(
    s: &InWindow,
    slot: Slot,
    key: &str,
    words: &str,
    params: Option<AppPreviewRequest>,
    unavailable: Option<&str>,
    face: impl FnOnce(bool) -> El,
) -> (El, Option<&'static str>) {
    let window = s.id();
    let dispatch = s.magic().view.commands.get(&slot);
    let notice = params
        .as_ref()
        .and_then(|params| dispatch.and_then(|dispatch| dispatch.words(params)));
    let ready = params.and_then(|params| Some((dispatch?.control(&params)?, params)));
    let c = face(ready.is_some());
    let Some((shown, params)) = ready else {
        return (c.label(unavailable.unwrap_or(words).to_owned()), notice);
    };
    let k = key.to_owned();
    let c = c.focusable(true).cursor(Cursor::Pointer);
    let c = match shown.step {
        Step::Press => pressable(c, move |s, tx| {
            source::press(s, slot, &params, &shown, &k, tx)
        }),
        Step::Hold => {
            let keys = k.clone();
            let key_shown = shown.clone();
            let key_params = params.clone();
            let up = keys.clone();
            let lost = keys.clone();
            c.children(s.windows.get(window).holds.progress(key).map(|progress| {
                row()
                    .absolute(0., 0.)
                    .w_full()
                    .h_full()
                    .a11y_hidden()
                    .children([
                        el().grow(progress.max(0.001))
                            .h_full()
                            .fill(s.palette.ink_4),
                        el().grow((1. - progress).max(0.001)).h_full(),
                    ])
            }))
            .on_drag(move |s: &mut App, drag, tx| match drag.phase {
                rune::Phase::Down => source::hold(
                    s,
                    slot,
                    &params,
                    &shown,
                    &k,
                    source::HoldInput::Pointer(alfonso_core::gate::Press::of_pointer(
                        false,
                        drag.clicks as usize,
                    )),
                    tx,
                ),
                rune::Phase::Up => {
                    source::release(s, tx.window_key(), &k);
                }
                rune::Phase::Move => {}
            })
            .on_key(move |s: &mut App, ev, tx| {
                if ev.key == Key::Escape && ev.mods == Mods::default() {
                    return source::release(s, tx.window_key(), &keys);
                }
                if !activation_key(ev) {
                    return false;
                }
                if !tx.key_repeat() {
                    source::hold(
                        s,
                        slot,
                        &key_params,
                        &key_shown,
                        &keys,
                        source::HoldInput::Key,
                        tx,
                    );
                }
                true
            })
            .on_key_up(move |s: &mut App, ev, _| {
                activation_key(ev) && source::release(s, window, &up)
            })
            .on_physical_input(move |s: &mut App, event, _| {
                matches!(event, PhysicalInput::FocusLost) && source::release(s, window, &lost)
            })
        }
    };
    (c, notice)
}

fn activation_key(ev: &KeyEvent) -> bool {
    ev.mods == Mods::default()
        && (ev.key == Key::Enter || matches!(&ev.key, Key::Text(text) if text == " "))
}

fn words(text: impl Into<String>, size: f32, weight: f32, color: rune::Color) -> El {
    rune::text(text.into())
        .font(rune::TextStyle::new(size, weight))
        .color(color)
}

/// A category dropdown: the face of the app's shared picker
/// ([`picker::button`]), showing `words` and opening the short menu of
/// categories (`open_categories`) under it. The categories are few, so they
/// open as a menu rather than the picker's list with its search field.
fn selector(s: &InWindow, key: &str, words: &str, spoken: &'static str) -> El {
    let anchor = key.to_owned();
    let open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(key));
    let face = picker::button(
        s,
        key.to_owned(),
        words,
        None,
        words.to_owned(),
        open,
        move |s, tx| open_categories(s, tx, &anchor, spoken),
    );
    menu::trigger(face, open)
}

fn open_categories(s: &mut App, tx: &mut Tx, key: &str, spoken: &'static str) {
    let seen = s.magic_context(tx.window_key());
    let mut keys: Vec<String> = seen
        .stats()
        .into_iter()
        .flat_map(|stats| stats.by_category.keys().cloned())
        .collect();
    let target = key.to_owned();
    if let Some(id) = key
        .strip_prefix("mc-keep-in-")
        .and_then(|id| id.parse::<u64>().ok())
        && let Some(proposed) = seen
            .held
            .observations
            .as_deref()
            .and_then(|rows| rows.iter().find(|row| row.id == id))
            .and_then(|row| row.proposed_category.clone())
        && !keys.contains(&proposed)
    {
        keys.push(proposed);
    }
    let mut items = Vec::new();
    if key == memories::CATEGORY {
        items.push(menu::Item::action(
            alfonso_core::magic_context::memories::ANY_CATEGORY,
            |s, tx| {
                s.change_magic(tx.window_key(), |view, pages| {
                    let status = view.memories.key().status;
                    view.filter(status, None, pages);
                });
            },
        ));
    }
    items.extend(keys.into_iter().map(|category| {
        let target = target.clone();
        menu::Item::action(category_words(&category), move |s, tx| {
            let window = tx.window_key();
            if target == memories::CATEGORY {
                s.change_magic(window, |view, pages| {
                    let status = view.memories.key().status;
                    view.filter(status, Some(category), pages);
                });
            } else if target == memories::EDIT_CATEGORY {
                let picked = s
                    .magic_context(window)
                    .detail()
                    .map(|detail| detail.memory.category != category);
                if let (Some(picked), Some(draft)) =
                    (picked, &mut s.windows.get_mut(window).magic.draft)
                {
                    draft.category = picked.then_some(category);
                }
            } else if let Some(id) = target
                .strip_prefix("mc-keep-in-")
                .and_then(|id| id.parse().ok())
            {
                s.windows.get_mut(window).magic.keep_in.insert(id, category);
            }
        })
    }));
    if !items.is_empty() {
        menu::Opened::new(key.to_owned(), spoken, items)
            .highlight_first()
            .show(s, tx);
    }
}

fn mods(mods: Mods) -> alfonso_core::magic_context::memories::Modifiers {
    let mac = Platform::current() == Platform::MacOs;
    alfonso_core::magic_context::memories::Modifiers {
        command: if mac { mods.cmd } else { mods.logo },
        control: mods.ctrl || (!mac && mods.cmd),
        shift: mods.shift,
        alt: mods.alt,
    }
}
