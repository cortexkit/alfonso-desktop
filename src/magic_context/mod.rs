//! The Magic Context place, including the memory list and its detail column.

mod dreamer;
pub(crate) mod home;
mod memories;
pub(crate) mod notes;
mod panes;
mod place;
mod removed;
mod simulator;
mod workspace_scenes;
mod you;

pub(crate) use dreamer::{open_dreamer, open_memories};
pub(crate) use memories::settle_text;
pub(crate) use panes::{group_key, group_pane};
pub(crate) use place::{CHOOSE as CHOOSE_PROJECT, dismiss_projects, draw_projects};
pub(crate) use removed::{
    is_question as is_leftovers_question, note_gone as project_note_gone,
    question as delete_all_question,
};
pub(crate) use simulator::SCENES as SIMULATOR_SCENES;
pub(crate) use workspace_scenes::SCENES as WORKSPACE_SCENES;

use alfonso_core::{
    magic_context::{
        category_words,
        dispatch::{Control, EARLIER_CHANGE_WAITS, OTHER_MEMORY_WAITS, SHOW_IT, Step, TRY_AGAIN},
        memories::Platform,
        place::Action,
    },
    wire::commands::{AppPreviewRequest, Commands},
};
use rune::{
    Cursor, El, GrowthSpec, Key, KeyEvent, Mods, PhysicalInput, ScrollSpec, Tx, col, el, row,
};
use std::{ops::Range, rc::Rc};

use crate::state::InWindow;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{META, S2, S6, S24};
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
        Tab::Memories | Tab::Simulator | Tab::Notes => (Vec::new(), Vec::new()),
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
        .drawn_run()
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

/// What a press on the button for `params` sends now: `params`, or, once
/// more, an earlier run of the same command whose answer was lost. None
/// while neither can go.
fn ready_control(s: &InWindow, slot: Slot, params: &AppPreviewRequest) -> Option<Control> {
    let dispatch = s.magic().view.commands.get(&slot)?;
    let Some(open) = dispatch.unsettled(&params.id) else {
        return dispatch.control(params);
    };
    // Of a history's many Undo buttons, only the one that was pressed.
    let revision = params.args.get("revision");
    open.again
        .filter(|again| again.params().args.get("revision") == revision)
}

/// Whether an earlier run of `params`' command on the very thing in sight
/// waits to be sent once more.
fn goes_again(s: &InWindow, slot: Slot, params: &AppPreviewRequest) -> bool {
    ready_control(s, slot, params).is_some_and(|control| control.goes_again())
}

fn available(s: &InWindow, slot: Slot, params: &AppPreviewRequest) -> bool {
    ready_control(s, slot, params).is_some()
}

/// What the first of `buttons` that waits for a change to something else
/// waits for: the memories, or the note, by their numbers.
fn waits_for<'a>(
    s: &InWindow,
    slot: Slot,
    buttons: impl IntoIterator<Item = &'a AppPreviewRequest>,
) -> Option<Vec<u64>> {
    let dispatch = s.magic().view.commands.get(&slot)?;
    buttons.into_iter().find_map(|params| {
        let open = dispatch.unsettled(&params.id)?;
        open.again.is_none().then_some(open.ids)
    })
}

/// The line under buttons that wait for a change to something else, with
/// the link to it (keyed `key`), which `show` follows.
fn waits_line(
    s: &App,
    key: &'static str,
    memory: bool,
    show: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let why = if memory {
        OTHER_MEMORY_WAITS
    } else {
        EARLIER_CHANGE_WAITS
    };
    let link = row()
        .key(key)
        .role("button")
        .label(SHOW_IT)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .child(rune::text(SHOW_IT).font(META).color(p.link_ink));
    row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S6)
        .child(
            rune::text(why)
                .font(META)
                .color(p.ink_3)
                .wrap()
                .min_w(0.)
                .shrink(),
        )
        .child(pressable(link, show))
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
    bind_command(s, slot, key, words, params, unavailable, |ready, words| {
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
    // A history's row has no room for the long line beside a Try again; it
    // stands under the history.
    let again = params
        .as_ref()
        .is_some_and(|params| goes_again(s, Slot::Detail, params));
    let face = |ready: bool, words: &str| control(s, key, words, weight, glyph, ready);
    let (c, notice) = bound_command(s, Slot::Detail, key, words, params, None, face);
    with_notice(s, c, notice.filter(|_| !again))
}

fn bind_command(
    s: &InWindow,
    slot: Slot,
    key: &str,
    words: &str,
    params: Option<AppPreviewRequest>,
    unavailable: Option<&str>,
    face: impl FnOnce(bool, &str) -> El,
) -> El {
    let (c, notice) = bound_command(s, slot, key, words, params, unavailable, face);
    with_notice(s, c, notice)
}

fn with_notice(s: &App, button: El, notice: Option<&str>) -> El {
    col()
        .gap(S2)
        .child(button)
        .children(notice.map(|notice| label(notice, 11., REGULAR, s.palette.ink_3)))
}

/// A command's face and handlers use the same readiness decision: `face`
/// draws the button with its words, which are Try again while an earlier run
/// on the same thing is still open. A refused preview or run can also have a
/// message beside the disabled control.
fn bound_command(
    s: &InWindow,
    slot: Slot,
    key: &str,
    words: &str,
    params: Option<AppPreviewRequest>,
    unavailable: Option<&str>,
    face: impl FnOnce(bool, &str) -> El,
) -> (El, Option<&'static str>) {
    let window = s.id();
    let dispatch = s.magic().view.commands.get(&slot);
    let open = params
        .as_ref()
        .and_then(|params| dispatch?.unsettled(&params.id));
    let ready = params
        .as_ref()
        .and_then(|params| Some((ready_control(s, slot, params)?, params.clone())));
    let again = ready
        .as_ref()
        .is_some_and(|(control, _)| control.goes_again());
    let notice = match (open, slot) {
        (Some(open), _) if again => Some(open.words),
        // What these buttons wait for stands under them, with a link to it.
        (Some(_), Slot::Detail | Slot::Bulk | Slot::Note(_) | Slot::ProjectNote) => None,
        (Some(_), _) => Some(EARLIER_CHANGE_WAITS),
        // The bar over the picked rows says what became of the last press.
        (None, Slot::Bulk) if s.magic().bulk_bar().is_some_and(|bar| bar.notice.is_some()) => None,
        (None, _) => params.as_ref().and_then(|params| dispatch?.words(params)),
    };
    let words = if again { TRY_AGAIN } else { words };
    let c = face(ready.is_some(), words);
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

/// The categories the menu under `key` lists, each with its label. The
/// filter over the list has those in use; a memory's own picker has every
/// one its command takes, as the command itself names them, so that the
/// first memory of a kind can be put there.
fn categories_for(seen: Seen, key: &str) -> Vec<(String, String)> {
    let named = |category: &String| (category.clone(), category_words(category));
    let in_use = || {
        let stats = seen.stats().into_iter();
        stats
            .flat_map(|stats| stats.by_category.keys().map(named))
            .collect()
    };
    let noticed = key
        .strip_prefix("mc-keep-in-")
        .and_then(|id| id.parse::<u64>().ok());
    let (slot, command, current) = match noticed {
        Some(id) => {
            let proposed = seen
                .held
                .observations
                .as_deref()
                .and_then(|rows| rows.iter().find(|row| row.id == id))
                .and_then(|row| row.proposed_category.as_ref());
            let command = Commands::observation_promote(id, "").ok();
            (Slot::Observation(id), command, proposed)
        }
        None if key == memories::EDIT_CATEGORY => {
            let memory = seen.detail().map(|detail| &detail.memory);
            let command = memory.and_then(|memory| {
                let subject = seen.view.destination.subject();
                Commands::memory_edit(&subject, memory.id, None, None, None).ok()
            });
            (Slot::Detail, command, memory.map(|memory| &memory.category))
        }
        None => return in_use(),
    };
    let mut choices = command
        .zip(seen.view.commands.get(&slot))
        .map(|(command, dispatch)| dispatch.choices(&command.id, "category"))
        .unwrap_or_default();
    // Before the command is read, those in use are better than none.
    if choices.is_empty() {
        choices = in_use();
    }
    if let Some(current) = current
        && !choices.iter().any(|(value, _)| value == current)
    {
        choices.push(named(current));
    }
    choices
}

/// The category the picker of a memory under `key` shows: the one the person
/// picked there, else the memory's. None for the filter over the list.
fn category_shown<'a>(seen: Seen<'a>, key: &str) -> Option<&'a str> {
    if key == memories::EDIT_CATEGORY {
        let picked = seen.view.draft.as_ref()?.category.as_ref();
        return Some(picked.unwrap_or(&seen.detail()?.memory.category));
    }
    let id: u64 = key.strip_prefix("mc-keep-in-")?.parse().ok()?;
    let rows = seen.held.observations.as_deref()?;
    seen.view
        .keep_category(rows.iter().find(|row| row.id == id)?)
}

fn open_categories(s: &mut App, tx: &mut Tx, key: &str, spoken: &'static str) {
    let seen = s.magic_context(tx.window_key());
    let choices = categories_for(seen, key);
    // A memory's own picker starts on the category it shows, so that opening
    // it and pressing Return changes nothing.
    let filed = category_shown(seen, key)
        .and_then(|shown| choices.iter().position(|(value, _)| value == shown));
    let target = key.to_owned();
    let mut items = Vec::new();
    if key == memories::CATEGORY {
        items.push(menu::Item::action(
            alfonso_core::magic_context::memories::ANY_CATEGORY,
            |s, tx| {
                s.change_magic(tx.window_key(), |view, pages| {
                    let status = view.chosen_memories().status;
                    view.filter(status, None, pages);
                });
            },
        ));
    }
    items.extend(choices.into_iter().map(|(category, label)| {
        let target = target.clone();
        menu::Item::action(label, move |s, tx| {
            let window = tx.window_key();
            if target == memories::CATEGORY {
                s.change_magic(window, |view, pages| {
                    let status = view.chosen_memories().status;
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
            .checked(filed)
            .highlight_checked()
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
