//! The fixed header and footer frame one independently scrolling tab.

use alfonso_core::{
    panes::{
        call_dialog::{self as rules, LaidOut, Piece, Raw, RawValue, Tab, Tone, page},
        call_view::{Body, Head, Part, aft::is_bash, is_codemode},
    },
    step_log::Syntax,
    wire::tool_display::PinView,
};
use rune::{Color, Cursor, El, ScrollSpec, Span, TextStyle, Tx, col, el, rich, row, text};

use super::{
    Opened, active_mut, copy, files, now, parts, report_description_height, select, step, view,
};
use crate::panes::shells::stop as shell_stop;
use crate::state::InWindow;
use crate::ui::scale::{
    CONTROL_LARGE, CONTROL_REGULAR, CONTROL_SMALL, RADIUS_CONTROL, S2, S6, S8, S10, S12, S16,
};
use crate::ui::tables::id_of;
use crate::{
    chat::items::{Tone as RowTone, Trailing},
    dialog::{FOOT_HEIGHT, Foot, Frame, Ground, Head as FrameHead, head_icon_button, head_tile},
    icons,
    palette::Palette,
    panes::LINE_HEIGHT,
    source::call_dialog::{Pending, retry_context},
    state::App,
    ui::{MEDIUM, REGULAR, SEMIBOLD, icon, pressable},
};
use alfonso_core::panes::shells::Line as ShellLine;
use alfonso_core::wire::stop::StopControl;

const WIDTH: f32 = 860.;
const WIDE: f32 = 1240.;
const SIDE_BY_SIDE: f32 = 900.;
const TABS_HEIGHT: f32 = 33.;
const INSET: f32 = 20.;
/// Stop in the head, for a command that runs: as on its Shells row.
const STOP_SIZE: f32 = 24.;
const STOP_KEY: &str = "call-stop";
/// What the head says of a call that runs, until its time is worth a number.
const RUNNING: &str = "Running";

/// Stop for the command a bash call runs, while the dialog follows the
/// command's row on this computer: whom it stops, and the row's words,
/// which say how Stop shows and what line goes under the head.
fn shell_stop(s: &InWindow, opened: &Opened) -> Option<(shell_stop::Target, ShellLine)> {
    if !opened.state_from_row(s) {
        return None;
    }
    let agent = opened.reads.shell.as_ref()?.follows()?;
    let row = opened.reads.live_shell()?.row;
    Some(shell_stop::in_dialog(s, agent, row))
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened, [wide, high]: [f32; 2]) -> Frame {
    let p = &s.palette;
    let available = (wide - 64.).max(480.).min((wide - 32.).max(0.));
    let height = (high - 56.).max(0.);
    if let Some(words) = opened.read_notice(s) {
        opened.show_page_shell(s, None);
        opened.show_named_reads(s, false);
        // The chat this call was in can't be shown, and what was read of
        // the call is released with it. The frame stays, so the dialog
        // still closes as every other does, under a name that takes
        // nothing from the call.
        let head = FrameHead::new(s, rules::NOT_SHOWN_TITLE);
        let body_height = (height - head.height(WIDTH.min(available)) - FOOT_HEIGHT).max(0.);
        return Frame {
            width: WIDTH.min(available),
            label: words.to_string(),
            ground: Ground::Flat(p.sheet_2),
            scroll: false,
            focus_surface: true,
            head,
            body: col()
                .w_full()
                .h(body_height)
                .min_h(0.)
                .padding(INSET)
                .child(notice(s, &words, false)),
            foot: Foot::new([]),
        };
    }
    let raw = opened.raw(s);
    let selected = opened.view_with_raw(s, &raw);
    let tab = opened.shown_tab(&selected);
    opened.show_page_shell(
        s,
        match (&selected, tab) {
            (Body::Page(tree, _), Tab::View) => Some(tree),
            _ => None,
        },
    );
    opened.show_named_reads(s, matches!((&selected, tab), (Body::Page(..), Tab::View)));
    let wants_wide = match &selected {
        Body::Page(tree, _) => parts::wants_wide(&tree.blocks),
        Body::Built(view) => view
            .parts
            .iter()
            .any(|p| matches!(p, Part::Changes(changes) if !changes.is_empty())),
        Body::Reading | Body::Nothing => false,
    };
    let wanted = if wants_wide && available >= SIDE_BY_SIDE {
        WIDE
    } else {
        WIDTH
    };
    let width = opened.scene_width.unwrap_or(wanted).min(available);
    let position = opened.position(s);
    let head = match &selected {
        Body::Built(view) if tab == Tab::View => view.head.as_ref(),
        _ => None,
    };
    let spoken = format!(
        "{}, {}, {}",
        head.map_or(opened.heading.title.as_str(), |head| head.title.as_str()),
        opened.author,
        position.label()
    );
    let (head, tabs) = header(s, opened, tab, position, head, &selected);
    let body_height = (height - head.height(width) - TABS_HEIGHT - FOOT_HEIGHT).max(0.);
    let content = match tab {
        Tab::View => view_body(s, opened, &selected, &raw, width, body_height),
        Tab::Raw => raw_body(s, opened, raw),
        Tab::Tool => tool(s, opened),
    };
    let scroll_key = format!("call-scroll-{:?}-{tab:?}", opened.call);
    let following =
        tab == Tab::View && matches!(&selected, Body::Built(_)) && opened.follows_output();
    let mut viewport = col()
        .w_full()
        .h_full()
        .min_h(0.)
        .key(&scroll_key)
        .scroll(if following {
            ScrollSpec::stick_bottom()
        } else {
            ScrollSpec::default()
        })
        .child(
            col()
                .w_full()
                .min_w(0.)
                .px(INSET)
                .py(S16)
                .gap(S16)
                .child(content),
        );
    if tab == Tab::View && matches!(&selected, Body::Built(_) | Body::Page(..)) {
        // A reader covering the call unmounts its viewport. Keep its last
        // offset with its folds so returning to it doesn't start at the top.
        let scroll = opened.view_scroll.clone();
        let top = scroll.get();
        viewport = viewport
            .on_scroll_offset(move |position| {
                let top = position.offset[1];
                if scroll.get() != top {
                    scroll.set(top);
                }
            })
            .on_mount(move |_: &mut App, tx| {
                if top > 0. {
                    tx.scroll_to_instant(scroll_key.clone(), 0., top);
                }
            });
    }
    let body = col()
        .key("call-dialog-body")
        .w_full()
        .h(body_height)
        .min_h(0.)
        .shrink()
        .child(viewport);
    let mut foot = Foot::new(
        [alfonso_core::history::HISTORY_HINT]
            .into_iter()
            .chain(rules::HINTS.iter().copied()),
    );
    foot.fill = Some(p.sheet);
    Frame {
        width,
        label: spoken,
        ground: Ground::Flat(p.sheet_2),
        scroll: false,
        focus_surface: true,
        head,
        body: col()
            .w_full()
            .h(body_height + TABS_HEIGHT)
            .min_h(0.)
            .child(tabs)
            .children(
                opened
                    .files
                    .error
                    .as_ref()
                    .map(|message| notice(s, message, true).px(INSET).py(S8)),
            )
            .children(
                opened
                    .note()
                    .map(|words| notice(s, words, false).px(INSET).py(S8)),
            )
            // Why the person's stop of the command didn't go through, or
            // that its end wasn't confirmed.
            .children(
                shell_stop(s, opened)
                    .and_then(|(_, line)| line.under)
                    .map(|under| notice(s, under.words(), true).px(INSET).py(S8)),
            )
            .child(body),
        foot,
    }
}

/// What is being loaded, for the turning mark beside the call's place.
fn progress(opened: &Opened, position: &rules::Position) -> Option<&'static str> {
    let loads = opened.visit.as_ref().is_some_and(|visit| visit.progress());
    if loads {
        return Some("Loading call");
    }
    position.reads_on.then_some("Reading more calls")
}

fn header(
    s: &InWindow,
    opened: &Opened,
    tab: Tab,
    position: rules::Position,
    head: Option<&Head>,
    body: &Body,
) -> (FrameHead, El) {
    let window = s.id();
    let p = &s.palette;
    let heading = &opened.heading;
    let title = head.map_or(heading.title.as_str(), |head| &head.title);
    // A view of its own is titled with the command's name once the answer gave
    // it.
    let command = opened.command_name(s).filter(|name| *name != title);
    let beside = head.map_or(heading.subtitle.as_str(), |head| {
        head.beside.as_deref().unwrap_or_default()
    });
    let mut h = rules::header(
        title,
        command.unwrap_or(beside),
        &opened.author,
        (opened.view_part(s), opened.shows_running(s)),
        now(s),
        s.zone(),
    );
    let shaped_outcome = head.and_then(|head| head.outcome.as_ref());
    if let Some(outcome) = shaped_outcome {
        h.outcome = Some(outcome.clone());
        h.elapsed = None;
    }
    // A command whose state the row AFT keeps for it gives, or will once
    // the command list answers, is headed by that state on every tab, and
    // by none while it is awaited: what the runner says of the call is not
    // how its command went.
    let from_row = opened.state_from_row(s);
    if from_row {
        h.outcome = match body {
            Body::Built(view) => view.head.as_ref().and_then(|head| head.outcome.clone()),
            _ => None,
        };
        h.elapsed = None;
    }
    let stop = shell_stop(s, opened);
    // While the person's stop is on its way, the head says so in the
    // outcome's place, as the command's Shells row does.
    if let Some((_, line)) = &stop
        && line.stop == Some(StopControl::Stopping)
    {
        h.outcome = Some(rules::Outcome {
            label: line.place.clone().into(),
            tone: Tone::Muted,
            running: false,
        });
        h.elapsed = None;
    }
    let danger = heading.failed && !from_row
        || h.outcome
            .as_ref()
            .is_some_and(|outcome| outcome.tone == Tone::Danger);
    // The transcript already names the call. Keep the outcome hidden until
    // the whole view can supply it, rather than show a provisional result.
    let waiting = tab == Tab::View && *body == Body::Reading;
    let mut frame = FrameHead::new(s, h.title).key_title("call-title");
    frame.subtitle = (!h.subtitle.is_empty()).then(|| h.subtitle.to_owned());
    frame.fill = Some(p.sheet);
    frame.close_on_return = true;
    frame.tile = Some(head_tile(
        head.map_or(heading.icon, |head| view::glyph(head.icon)),
        p.sheet_2,
        if danger { p.danger } else { p.ink_2 },
    ));
    frame.commands.extend(files::buttons(s, opened, body));
    if !waiting {
        frame
            .commands
            .extend(outcome(s, opened, &h, shaped_outcome.is_some() || from_row));
    }
    if let Some((target, line)) = &stop
        && let Some(control) = line.stop
    {
        let look = shell_stop::Look::of(s, &target.task, control);
        frame.commands.push(shell_stop::control(
            p,
            STOP_KEY,
            STOP_SIZE,
            target,
            &look,
            0,
            shell_stop::Keys::ReturnOrSpace,
        ));
    }
    frame.commands.push(
        row()
            .gap(S2)
            .center_y()
            .child(head_icon_button(
                s,
                "call-before",
                "The call before",
                &icons::CHEVRON_LEFT,
                position.before.is_none(),
                |s, tx| step(s, tx, false),
            ))
            .child(
                words(position.label(), 12., 16., REGULAR, p.ink_3)
                    .mx(4.)
                    .nowrap(),
            )
            .child(head_icon_button(
                s,
                "call-after",
                "The call after",
                &icons::CHEVRON_RIGHT,
                position.after.is_none(),
                |s, tx| step(s, tx, true),
            ))
            .child(
                row()
                    .w(16.)
                    .center_y()
                    .children(progress(opened, &position).map(|label| {
                        icon(&icons::LOADER_CIRCLE, 12., p.ink_3)
                            .key("call-progress")
                            .role("status")
                            .label(label)
                    })),
            ),
    );
    // Who made the call, when and how long it took stand at the end of the
    // tabs' line. On a line of their own under the title they made the head
    // three lines tall, with the least important one in the middle.
    let mut about = row()
        .key("call-about")
        .h(32.)
        .min_w(0.)
        .shrink()
        .gap(S6)
        .center_y();
    if let Some(agent) = opened.agent.as_deref().and_then(|id| s.agent(id)) {
        about = about.child(crate::ui::avatar(s, agent, 16.));
    }
    about = about.child(
        words(h.author, 12., 16., MEDIUM, p.ink_2)
            .min_w(0.)
            .shrink()
            .truncate(),
    );
    let mark = opened.mark(s);
    for fact in [
        h.clock,
        h.duration.map(|took| format!("took {took}")),
        if mark.not_sent {
            Some(rules::NOT_SENT.to_string())
        } else {
            (mark.tokens > 0).then(|| format!("{} tokens", mark.tokens))
        },
    ]
    .into_iter()
    .flatten()
    {
        about = about
            .child(dot(p))
            .child(words(fact, 12., 16., REGULAR, p.ink_3).nowrap());
    }
    let mark = if mark.dropped {
        Some("Dropped from what the Fonso keeps")
    } else if mark.stamped {
        Some("To be dropped")
    } else {
        None
    };
    if let Some(mark) = mark {
        about = about.child(dot(p)).child(
            words(mark, 12., 16., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    }
    let tabs = row()
        .key("call-tabs")
        .role("tablist")
        .h(32.)
        .gap(20.)
        .children(Tab::ALL.into_iter().map(|candidate| {
            let active = candidate == tab;
            pressable(
                row()
                    .key(format!("call-tab-{}", candidate.label()))
                    .h(CONTROL_LARGE)
                    .center_y()
                    .role("tab")
                    .label(candidate.label())
                    .focus_selected(active)
                    .focusable(true)
                    .keyboard_focus_only()
                    .cursor(Cursor::Pointer)
                    .child(
                        words(
                            candidate.label(),
                            13.,
                            18.,
                            if active { MEDIUM } else { REGULAR },
                            if active { p.ink } else { p.ink_3 },
                        )
                        .selectable(false),
                    )
                    .children(active.then(|| {
                        el().pin(Some(0.), None, Some(0.), Some(0.))
                            .h(2.)
                            .radius(1.)
                            .fill(p.ink)
                    })),
                move |s, _| select(s, window, candidate),
            )
        }));
    (
        frame,
        row()
            .key("call-tab-bar")
            .h(TABS_HEIGHT)
            .w_full()
            .min_w(0.)
            .px(INSET)
            .gap(S16)
            .fill(p.sheet)
            .border_sides([0., 0., 1., 0.], p.rule)
            .border_layout()
            .child(tabs)
            .child(el().grow(1.))
            .child(about),
    )
}

fn outcome(s: &InWindow, opened: &Opened, h: &rules::Header<'_>, shaped: bool) -> Option<El> {
    let p = &s.palette;
    let danger = h
        .outcome
        .as_ref()
        .is_some_and(|ended| ended.tone == Tone::Danger);
    let trailing = match (opened.heading.trailing.as_ref().filter(|_| !shaped), danger) {
        (Some(Trailing::Changes { added, removed }), false) => {
            return Some(
                row()
                    .gap(S6)
                    .center_y()
                    .child(code(format!("+{added}"), 12., 18., REGULAR, p.ok))
                    .child(code(format!("−{removed}"), 12., 18., REGULAR, p.danger)),
            );
        }
        (Some(Trailing::Text(note)), _)
            if !danger
                || note.tone == RowTone::Danger
                    && h.outcome.as_ref().is_some_and(|o| o.label != "Refused") =>
        {
            Some((
                note.text.as_str(),
                match note.tone {
                    RowTone::Danger => p.danger,
                    RowTone::Warning => p.page_warning,
                    RowTone::Success => p.ok,
                    RowTone::Plain => p.ink,
                    RowTone::Muted => p.ink_3,
                },
            ))
        }
        _ => None,
    };
    if let Some((text, colour)) = trailing {
        return Some(words(text, 12., 16., MEDIUM, colour).max_w(140.).truncate());
    }
    if let Some(ended) = &h.outcome {
        let colour = match ended.tone {
            Tone::Danger => p.danger,
            Tone::Success => p.ok,
            Tone::Muted => p.ink_3,
            Tone::Warning => p.page_warning,
        };
        // Words of a view's own, such as "Gathering evidence", say more than a
        // number would.
        let counts = ended.running && (ended.label == RUNNING || is_bash(opened.tool_name(s)));
        let time = opened.counts_since(s).filter(|_| counts);
        let time = time.and_then(|began| s.dialogs_running_time(began, RUNNING));
        let says = |says: &str| words(says, 13., 18., MEDIUM, colour);
        let words = match time {
            Some(time) => says("").nowrap().live_text_reflow(&time).label(RUNNING),
            None => says(h.elapsed.as_deref().unwrap_or(ended.label.as_ref()))
                .label(ended.label.as_ref()),
        };
        return Some(
            row()
                .gap(S6)
                .center_y()
                .children(ended.running.then(|| icon(&icons::CLOCK, 12., p.ink_4)))
                .child(words),
        );
    }
    None
}

fn view_body(
    s: &InWindow,
    opened: &Opened,
    selected: &Body,
    raw: &Raw,
    width: f32,
    height: f32,
) -> El {
    let p = &s.palette;
    if *selected == Body::Reading {
        return col().w_full().min_w(0.);
    }
    if let Body::Built(built) = selected {
        let body = view::draw(
            s,
            built,
            (width - 2. * INSET).max(0.),
            view::Controls {
                key: "call-view",
                files: super::file_open::Scope::new(s, opened),
                chat: opened.chat.as_ref(),
                expanded: &opened.expanded,
                words_heights: &opened.words_heights,
                block: &[],
                faces: &opened.file_faces,
                syntax: &opened.syntax,
                followed_output: if opened.follows_output() {
                    built.parts.iter().position(
                        |part| matches!(part, Part::Caption { label, .. } if label == "OUTPUT"),
                    )
                } else {
                    None
                },
                expand: std::rc::Rc::new(|s, tx, index| {
                    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(super::Dialog::Call(opened)) if !opened.expanded.contains(&index))
                        && let Some(opened) = active_mut(s, tx.window_key())
                    {
                        opened.expanded.insert(index);
                    }
                }),
                report_height: std::rc::Rc::new(|s, tx, index, height| {
                    super::report_words_height(s, index, height, tx);
                }),
                picture_loading: None,
                bind: None,
            },
        );
        if is_codemode(opened.tool_name(s))
            && let Some(message) = whole_notice(s, opened, raw)
        {
            return col().w_full().min_w(0.).gap(S16).child(message).child(body);
        }
        return body;
    }
    let mut body = col().w_full().min_w(0.).gap(S16);
    if opened.reads.reading_page() {
        body = body.child(notice(s, "Reading the view…", false));
    }
    for error in &opened.reads.errors {
        body = body.child(notice(s, error, true));
    }
    if let Body::Page(tree, slots) = selected {
        let lowered = opened.lowered(s, tree);
        return body.child(parts::draw(
            s,
            opened,
            (tree, slots),
            lowered.as_ref(),
            (width - 2. * INSET).max(0.),
            width >= SIDE_BY_SIDE,
        ));
    }
    if opened.reads.reading_page() {
        return body;
    }
    let provider = match opened.part(s) {
        alfonso_core::wire::transcript::Part::Tool {
            schema_pin: Some(pin),
            ..
        } => match opened.reads.display.pin(pin) {
            Some(PinView::View(view)) => Some(view.provider.as_str()),
            _ => None,
        },
        _ => None,
    }
    .or_else(|| opened.info(s).and_then(|info| info.provider));
    let (title, why) = page::missing(opened.tool_name(s), provider);
    body.child(
        col()
            .key("call-no-view")
            .w_full()
            .min_h((height - 32.).max(0.))
            .gap(S8)
            .center()
            .child(icon(&icons::FILE_TEXT, 24., p.ink_4))
            .child(words(title, 13., 18., MEDIUM, p.ink_2).min_w(0.).wrap())
            .child(words(why, 12., 16., REGULAR, p.ink_3).max_w(380.).wrap()),
    )
}

fn whole_notice(s: &App, opened: &Opened, raw: &Raw) -> Option<El> {
    raw.notice.as_ref().map(|message| {
        notice(
            s,
            message,
            !matches!(
                opened.reads.exact,
                Some(alfonso_core::step_log::ExactRead::Reading)
            ),
        )
    })
}

fn raw_body(s: &InWindow, opened: &Opened, raw: Raw) -> El {
    let tokens = opened.mark(s).tokens;
    let missing = alfonso_core::panes::call_view::aft::is_bash(opened.tool_name(s)).then(|| {
        alfonso_core::panes::call_view::aft::missing_raw_result(
            opened
                .reads
                .shell_row()
                .and_then(alfonso_core::panes::call_view::aft::ShellRow::held)
                .map(|shell| shell.row),
        )
    });
    col()
        .w_full()
        .gap(S16)
        .children(whole_notice(s, opened, &raw))
        .child(raw_section(
            s,
            "Input",
            raw.input,
            opened.all_input,
            |view| &mut view.all_input,
            None,
            None,
        ))
        .child(raw_section(
            s,
            "Output",
            raw.output,
            opened.all_output,
            |view| &mut view.all_output,
            (tokens > 0).then_some(tokens),
            missing,
        ))
}

fn raw_section(
    s: &InWindow,
    title: &'static str,
    raw: RawValue,
    expanded: bool,
    showing: fn(&mut Opened) -> &mut bool,
    tokens: Option<u64>,
    missing: Option<&str>,
) -> El {
    let window = s.id();
    let p = &s.palette;
    let mut size = raw.size();
    if let Some(tokens) = tokens {
        size.push_str(&format!(" · {tokens} tokens"));
    }
    if raw.shortened {
        size.push_str(" · Shortened");
    }
    let button = raw.value.as_ref().map(|value| {
        let value = value.clone();
        let label = format!("Copy the {}", title.to_lowercase());
        icon_button(
            format!("call-copy-{title}"),
            &icons::COPY,
            &label,
            s.windows.get(window).gate.looks_only(),
            p,
            move |s, tx| copy(s, value.clone(), tx),
        )
    });
    let content =
        match raw.value {
            Some(value) => {
                let laid_out = LaidOut::new(&value);
                card(p, 8.).children(laid_out.pieces(expanded).into_iter().map(
                    |piece| match piece {
                        Piece::Text(lines, value) => {
                            let spans = laid_out
                                .colours
                                .iter()
                                .filter_map(|(token, syntax)| {
                                    let start = lines.start.max(token.start);
                                    let end = lines.end.min(token.end);
                                    (start < end).then(|| {
                                        Span::new(start - lines.start, end - lines.start).color(
                                            match syntax {
                                                Syntax::Key => p.ink,
                                                Syntax::String => p.ok,
                                                Syntax::Number => p.ink,
                                                Syntax::Boolean => p.page_warning,
                                            },
                                        )
                                    })
                                })
                                .collect();
                            col().w_full().px(S12).py(S10).child(
                                rich(value.to_owned(), spans)
                                    .font(TextStyle::new(11., REGULAR).mono().lh(17.))
                                    .color(p.ink)
                                    .w_full()
                                    .min_w(0.)
                                    .wrap()
                                    .wrap_anywhere()
                                    .selectable(!s.windows.get(window).gate.looks_only()),
                            )
                        }
                        Piece::Cut(count) => cut_bar(
                            p,
                            format!("{count} lines not shown"),
                            format!("call-show-{title}"),
                            showing,
                        ),
                    },
                ))
            }
            None => col()
                .w_full()
                .radius(8.)
                .border(1., p.rule_2)
                .border_layout()
                .border_dash(3., 3.)
                .padding(S12)
                .child(
                    words(
                        if let Some(missing) = missing {
                            missing
                        } else if title == "Output" && raw.bytes.is_some() {
                            "The output is read when the dialog opens."
                        } else {
                            "Not reported"
                        },
                        12.,
                        16.,
                        REGULAR,
                        p.ink_3,
                    )
                    .wrap(),
                ),
        };
    col()
        .w_full()
        .gap(S6)
        .child(caption(title, &size, button, p))
        .child(content)
}

fn tool(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let info = opened.info(s);
    let from = info
        .as_ref()
        .and_then(|info| info.provider)
        .map(|provider| format!("from {provider}"));
    let cost = info.as_ref().and_then(|info| info.tokens).map(|tokens| {
        format!(
            "{}{n} tokens in every request",
            if tokens.exact { "" } else { "~" },
            n = tokens.count
        )
    });
    let mut section = col().w_full().min_w(0.).gap(S16).child(
        row()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .center_y()
            .child(
                code(opened.tool_name(s), 15., 20., SEMIBOLD, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .children(from.map(|from| {
                words(from, 12., 16., REGULAR, p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .truncate()
            }))
            .child(el().grow(1.))
            .children(cost.map(|cost| words(cost, 12., 16., REGULAR, p.ink_3).nowrap())),
    );
    let Some(info) = info else {
        return section.child(match &opened.reads.context {
            Pending::Queued | Pending::Reading(_) => {
                notice(s, "Reading the session’s tools…", false)
            }
            Pending::Answer(Err(error)) => {
                col()
                    .gap(S6)
                    .child(notice(s, error, true))
                    .child(
                        row().child(action("call-retry-tool", "Try again", p, |s, tx| {
                            retry_context(s, tx.window_key())
                        })),
                    )
            }
            Pending::Answer(Ok(_)) => notice(s, rules::TOOL_NOT_LISTED, false),
        });
    };
    section = section.child(notice(s, rules::CURRENT_TOOL, false));
    let description = match info.description {
        Some(description) => {
            const PREVIEW_HEIGHT: f32 = 232.;
            let painted = col()
                .key("call-tool-description-text")
                .w_full()
                .px(S16)
                .py(S12)
                .child(markdown(s, description));
            let characters = description.chars().count();
            let may_fold = !opened.all_description && characters > 900;
            let folded = may_fold && opened.description_height.is_none_or(|h| h > PREVIEW_HEIGHT);
            let painted = if may_fold {
                let call = opened.call.clone();
                painted.on_layout_tx(move |s, [_, _, _, height], tx| {
                    report_description_height(s, &call, height, tx);
                })
            } else {
                painted
            };
            // Report the padded Markdown inside the clipping box, not the box itself.
            let painted = if folded {
                col()
                    .w_full()
                    .max_h(PREVIEW_HEIGHT)
                    .clip_rounded(0.)
                    .child(painted)
            } else {
                painted
            };
            card(p, 12.).child(painted).children(folded.then(|| {
                cut_bar(
                    p,
                    format!("{characters} characters"),
                    "call-show-description",
                    |view| &mut view.all_description,
                )
            }))
        }
        None => card(p, 12.).child(col().padding(S12).child(words(
            "Not reported",
            12.,
            16.,
            REGULAR,
            p.ink_3,
        ))),
    };
    section
        .child(
            col()
                .w_full()
                .gap(S6)
                .child(caption(
                    "What the Fonso is told",
                    "its description, as sent with every request",
                    None,
                    p,
                ))
                .child(description),
        )
        .child(
            col()
                .w_full()
                .gap(S6)
                .child(caption(
                    "Parameters",
                    &info.params.len().to_string(),
                    None,
                    p,
                ))
                .child(
                    card(p, 12.).children(info.params.iter().enumerate().flat_map(|(i, param)| {
                        let label = row()
                            .w_full()
                            .min_w(0.)
                            .gap(S6)
                            .center_y()
                            .child(
                                code(param.name.clone(), 12., 18., MEDIUM, p.ink)
                                    .min_w(0.)
                                    .shrink()
                                    .truncate(),
                            )
                            .children(param.required.then(|| {
                                row()
                                    .px(S6)
                                    .radius(5.)
                                    .fill(p.sheet_2)
                                    .child(words("Required", 11., 14., MEDIUM, p.ink_2))
                            }));
                        let one = row()
                            .w_full()
                            .min_w(0.)
                            .px(S16)
                            .py(S10)
                            .gap(S16)
                            .child(
                                col().w(168.).min_w(0.).gap(S2).child(label).child(
                                    words(param.kind.clone(), 11., 14., REGULAR, p.ink_3)
                                        .wrap()
                                        .wrap_anywhere(),
                                ),
                            )
                            .child(
                                words(param.description.clone(), 12., 17., REGULAR, p.ink_2)
                                    .grow(1.)
                                    .min_w(0.)
                                    .shrink()
                                    .wrap()
                                    .wrap_anywhere(),
                            );
                        (i > 0).then(|| rule(p)).into_iter().chain([one])
                    })),
                ),
        )
}

pub(super) fn caption(title: &str, about: &str, button: Option<El>, p: &Palette) -> El {
    row()
        .w_full()
        .h(24.)
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(words(title.to_uppercase(), 10.5, 14., SEMIBOLD, p.ink_3).nowrap())
        .children((!about.is_empty()).then(|| {
            words(about, 12., 16., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }))
        .child(el().grow(1.))
        .children(button)
}

pub(super) fn notice(s: &App, message: &str, failed: bool) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .items_start()
        .child(icon(
            if failed { &icons::INFO } else { &icons::CLOCK },
            14.,
            if failed { p.danger } else { p.ink_4 },
        ))
        .child(
            words(message, 12., 16., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .wrap()
                .wrap_anywhere(),
        )
}

pub(super) fn cut_bar(
    p: &Palette,
    label: String,
    key: impl Into<String>,
    showing: fn(&mut Opened) -> &mut bool,
) -> El {
    expand_bar(p, label, key, move |s, tx| {
        if let Some(opened) = active_mut(s, tx.window_key()) {
            *showing(opened) = true;
        }
    })
}

pub(super) fn expand_bar(
    p: &Palette,
    label: String,
    key: impl Into<String>,
    expand: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(
        row()
            .key(key.into())
            .role("button")
            .label(format!("{label}, Show all"))
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .w_full()
            .h(CONTROL_REGULAR)
            .center()
            .gap(S8)
            .fill(p.sheet)
            .hover(p.sheet_2)
            .border_sides([1., 0., 1., 0.], p.rule)
            .border_layout()
            .child(icon(&icons::ELLIPSIS, 14., p.ink_4))
            .child(words(label, 12., 16., REGULAR, p.ink_3).selectable(false))
            .child(words("Show all", 12., 16., MEDIUM, p.ink).selectable(false)),
        expand,
    )
}

pub(super) fn action(
    key: impl Into<String>,
    label: &str,
    p: &Palette,
    do_it: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(
        row()
            .key(key.into())
            .role("button")
            .label(label)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .hover(p.sheet_3)
            .radius(RADIUS_CONTROL)
            .center_y()
            .gap(S8)
            .px(S8)
            .h(CONTROL_SMALL)
            .child(words(label, 12., 16., MEDIUM, p.ink_2).selectable(false)),
        do_it,
    )
}

pub(super) fn icon_button(
    key: impl Into<String>,
    glyph: &'static rune::Icon,
    label: &str,
    disabled: bool,
    p: &Palette,
    do_it: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(
        row()
            .key(key.into())
            .size(24., 24.)
            .center()
            .radius(RADIUS_CONTROL)
            .role("button")
            .label(label)
            .focusable(!disabled)
            .disabled(disabled)
            .keyboard_focus_only()
            .cursor(crate::ui::hand_if(!disabled))
            .hover(p.sheet_3)
            .child(icon(glyph, 14., if disabled { p.ink_4 } else { p.ink_3 })),
        do_it,
    )
}

pub(super) fn card(p: &Palette, radius: f32) -> El {
    col()
        .w_full()
        .min_w(0.)
        .radius(radius)
        .clip_rounded(radius)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
}

pub(super) fn words(
    text_: impl Into<String>,
    size: f32,
    line: f32,
    weight: f32,
    colour: Color,
) -> El {
    text(text_.into())
        .font(TextStyle::new(size, weight).lh(line))
        .color(colour)
        .selectable(true)
}

pub(super) fn code(
    text_: impl Into<String>,
    size: f32,
    line: f32,
    weight: f32,
    colour: Color,
) -> El {
    text(text_.into())
        .font(TextStyle::new(size, weight).mono().lh(line))
        .color(colour)
        .selectable(true)
}

pub(super) const SOURCE_LINE: f32 = 11.5 * LINE_HEIGHT;

pub(super) fn source_code(s: &InWindow, shown: &str, spans: Vec<Span>) -> El {
    let window = s.id();
    code(shown, 11.5, SOURCE_LINE, REGULAR, s.palette.ink_2)
        .wrap()
        .wrap_anywhere()
        .spans(spans)
        .selectable(!s.windows.get(window).gate.looks_only())
}

pub(super) fn rule(p: &Palette) -> El {
    el().w_full().h(1.).fill(p.rule)
}

fn dot(p: &Palette) -> El {
    words("·", 12., 16., REGULAR, p.faint_words())
}

pub(super) fn markdown(s: &InWindow, words: &str) -> El {
    let window = s.id();
    let style = crate::ui::markdown_fonts(
        crate::ui::markdown_style(s),
        TextStyle::new(13., REGULAR).lh(20.),
    )
    .text(s.palette.ink)
    .selection(s.palette.text_selection);
    crate::ui::tables::with_tables(
        s,
        words,
        || id_of(words),
        style,
        |style| {
            let markdown = rune_kit::markdown::Markdown::new(words.to_owned())
                .html_as_text(true)
                .style(style)
                .tasks_read_only()
                .wrap_anywhere(true)
                .selectable(!s.windows.get(window).gate.looks_only());
            crate::ui::links::linked_alone(s, markdown, words, None, super::open_link)
        },
    )
    .w_full()
    .min_w(0.)
}
