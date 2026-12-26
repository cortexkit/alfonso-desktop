use alfonso_core::panes::command_sheet::{
    self as rules, Bar, Fact, FigureWords, PreviewBody, RunControl, TableWords, Tone,
};
use alfonso_core::panes::context::summarizer::{self as summarizing, Progress, Tone as Doing};
use alfonso_core::wire::commands::{ArgKind, Given};
use rune::{Color, Cursor, El, Key, Mods, Phase, TextStyle, col, el, row, text, text_input};
use rune_kit::{Combobox, ComboboxOption, Switch, TextArea};

use super::{Field, Opened, RETRY, RUN, down, edited, opened_mut, press, retry};
use crate::dialog::{
    BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint, Weight, foot_action, frame_text, words,
};
use crate::icons;
use crate::palette::Palette;
use crate::panes::context::{no_summary_model, summarizer_bar, summarizer_mark};
use crate::state::{App, InWindow, Which, WindowId, command_hold::Input};
use crate::ui::scale::{CONTROL_REGULAR, RADIUS_CONTROL, S4, S6, S8, S10, S12, S16};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon};

/// The foot's note that closing the sheet doesn't stop its run.
const KEEPS_GOING_NOTE: &str = "command-keeps-going";

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened, layers: &mut Vec<El>) -> Frame {
    let window = s.id();
    let p = &s.palette;
    let all = &s.data.commands.all;
    let state = opened.state(all);
    let wanted = opened.wanted();
    let selected = rules::select_preview(
        all,
        opened.params.as_ref(),
        &mut opened.shown.clone(),
        &wanted,
        !opened.fields.is_empty(),
    );
    let preview = selected.held.and_then(|held| held.reply.as_ref());
    // What the chat's summarizer does, for the "Summarize history" sheet:
    // how far its run has got once accepted, or, before it runs, that the
    // summarizer already works on the chat and a run joins it.
    let read = super::summarizer(s, opened);
    let (module, id) = (opened.module.as_str(), opened.command.id.as_str());
    let progress = summarizing::after_run(
        (module, id),
        state,
        read,
        opened.earlier_run,
        s.fleet_model().now,
        s.zone(),
        *s.data.sample_context_commands,
    );
    let no_model = progress
        .is_none()
        .then(|| {
            summarizing::no_model(
                read?,
                s.fleet_model().now,
                s.zone(),
                *s.data.sample_context_commands,
            )
        })
        .flatten();
    let already = state.is_none()
        && no_model.is_none()
        && summarizing::summarizes_history(module, id)
        && read.is_some_and(summarizing::already_summarizing);
    let header = rules::header(&opened.module, &opened.command);
    let name = header.title.to_owned();
    let mut head = Head::new(s, &name);
    head.subtitle = Some(header.module);
    let header = col()
        .gap(S6)
        .child(line_height(header.summary, 13., 19., p.ink_2).wrap_anywhere())
        .child(
            row()
                .flex_wrap()
                .gap(S6)
                .children(header.tags.into_iter().map(|tag| {
                    row()
                        .center_y()
                        .px(7.)
                        .py(1.)
                        .radius(5.)
                        .border(
                            1.,
                            if tag.strong {
                                p.warn.alpha(0.45)
                            } else {
                                p.rule
                            },
                        )
                        .border_layout()
                        .fill(if tag.strong {
                            p.warn.alpha(0.08)
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(words(
                            tag.words,
                            11.,
                            REGULAR,
                            if tag.strong { p.page_warning } else { p.ink_2 },
                        ))
                })),
        );
    let settings = (!opened.fields.is_empty()).then(|| {
        col()
            .key("command-settings")
            .w_full()
            .min_w(0.)
            .radius(10.)
            .border(1., p.rule)
            .border_layout()
            .children(
                opened
                    .command
                    .args
                    .iter()
                    .zip(&opened.fields)
                    .enumerate()
                    .map(|(i, (arg, field))| {
                        let view = rules::setting(arg, field.given(), &wanted);
                        let control = match (field, view.given) {
                            (Field::Typed(edit), Given::Typed(_)) => {
                                typed(s, i, view.kind, view.label, edit, view.error.is_some())
                            }
                            (Field::Choice(_, combo), Given::Choice(picked)) => {
                                let options: Vec<_> = arg
                                    .options
                                    .iter()
                                    .flatten()
                                    .map(|option| ComboboxOption::new(&option.value, &option.label))
                                    .collect();
                                Combobox::new(
                                    format!("command-choice-{i}"),
                                    combo,
                                    &options,
                                    move |s: &mut App| {
                                        let Field::Choice(_, combo) = &mut opened_mut(s, window)
                                            .expect("the open command choice")
                                            .fields[i]
                                        else {
                                            unreachable!()
                                        };
                                        combo
                                    },
                                )
                                .label(view.label)
                                .placeholder(rules::CHOOSE)
                                .width(200.)
                                .animate_filtering(false)
                                .current(picked.as_deref())
                                .on_choose(move |s, value, tx| {
                                    if let Some(opened) = opened_mut(s, tx.window_key())
                                        && let Field::Choice(picked, _) = &mut opened.fields[i]
                                    {
                                        *picked = Some(value.to_owned());
                                        edited(s, false, tx);
                                    }
                                })
                                .build(&s.kit, layers)
                                .tab_index(BODY_TAB)
                                .w(200.)
                                .min_w(0.)
                                .shrink()
                            }
                            (Field::Toggle(_), Given::Toggle(on)) => Switch::new(on)
                                .label(view.label)
                                .hide_label()
                                .on_toggle_tx(move |s: &mut App, tx| {
                                    if let Some(opened) = opened_mut(s, tx.window_key())
                                        && let Field::Toggle(on) = &mut opened.fields[i]
                                    {
                                        *on = !*on;
                                        edited(s, false, tx);
                                    }
                                })
                                .build(&s.kit)
                                .tab_index(BODY_TAB)
                                .key(format!("command-toggle-{i}")),
                            _ => words(rules::SET_BY_MODULE, 12., REGULAR, p.ink_3),
                        };
                        let setting = row()
                            .key(format!("command-setting-{}", arg.key))
                            .w_full()
                            .min_w(0.)
                            .gap(S12)
                            .min_h(34.)
                            .pl(S12)
                            .pr(S8)
                            .py(7.);
                        let setting = if i > 0 {
                            setting
                                .border_sides([1., 0., 0., 0.], p.rule)
                                .border_layout()
                        } else {
                            setting
                        };
                        let setting = if view.kind == ArgKind::Text {
                            setting.items_start()
                        } else {
                            setting.center_y()
                        };
                        setting
                            .child(
                                row()
                                    .grow(1.)
                                    .shrink()
                                    .min_w(0.)
                                    .gap(S6)
                                    .center_y()
                                    .child(
                                        words(view.label, 13., REGULAR, p.ink_2)
                                            .shrink()
                                            .wrap_anywhere(),
                                    )
                                    .children(
                                        view.needed
                                            .then(|| words(rules::NEEDED, 11.5, REGULAR, p.ink_3)),
                                    ),
                            )
                            .child(
                                col()
                                    .gap(S4)
                                    .items_end()
                                    .shrink()
                                    .min_w(0.)
                                    .child(control)
                                    .children(view.error.map(|error| {
                                        words(error, 11.5, REGULAR, p.danger)
                                            .key("command-setting-error")
                                    })),
                            )
                    }),
            )
    });
    let body = col()
        .gap(S12)
        .children(rules::callout(state).map(|result| {
            let notice = match progress.clone() {
                // A "Summarize history" run goes on for minutes after it is
                // accepted, so the sheet says how far it has got, not "Done".
                Some(progress) => progress_box(p, progress),
                None => {
                    let ink = colour(result.tone, p);
                    let glyph = if result.tone == Tone::Success {
                        &icons::CIRCLE_CHECK
                    } else {
                        &icons::TRIANGLE_ALERT
                    };
                    boxed(
                        "command-callout",
                        glyph,
                        result.words,
                        ink.alpha(0.09),
                        p.in_words(ink),
                        ink,
                    )
                }
            };
            col()
                .gap(S12)
                .child(notice)
                .children((!result.facts.is_empty()).then(|| facts_grid(p, result.facts)))
        }))
        .children(no_model.map(|cause| {
            progress_box(
                p,
                Progress {
                    tone: cause.tone,
                    head: summarizing::NO_MODEL.into(),
                    count: None,
                    share: None,
                    line: None,
                    no_model: Some(cause),
                    goes_on: false,
                },
            )
        }))
        .children(already.then(|| {
            progress_box(
                p,
                Progress {
                    tone: Doing::Run,
                    head: summarizing::ALREADY.into(),
                    count: None,
                    share: None,
                    line: Some(summarizing::JOINS.into()),
                    no_model: None,
                    goes_on: false,
                },
            )
        }))
        .children(preview_block(
            p,
            rules::preview_body(selected.held, &wanted, state),
            selected.caption,
            selected.faded,
        ));
    let runnable = opened
        .ready()
        .is_some_and(|params| all.runnable(params).is_some());
    let rules::Footer { hint, control } =
        rules::footer(&opened.command, &opened.name, state, preview, runnable);
    let mut foot = footer(s, s.id(), control, opened.picture_progress);
    if let Some(progress) = &progress {
        // Once Magic Context has taken the run, Escape only closes the sheet:
        // "Cancel" would read as stopping a run that goes on without it. The
        // foot says so at its end while the run goes on.
        foot.cancel = false;
        if progress.goes_on {
            foot.note = Some(rules::KEEPS_GOING.into());
            foot.note_key = Some(KEEPS_GOING_NOTE);
        }
    } else {
        foot.cancel = !opened.fields.is_empty();
    }
    Frame {
        width: 640.,
        label: name,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S16)
            .child(header)
            .children(settings)
            .child(body)
            .children((!hint.is_empty()).then(|| {
                line_height(hint, 12., 17., p.ink_3)
                    .key("command-footer-hint")
                    .wrap_anywhere()
            })),
        foot,
    }
}

fn typed(
    s: &InWindow,
    index: usize,
    kind: ArgKind,
    label: &str,
    edit: &rune::TextEdit,
    invalid: bool,
) -> El {
    let window = s.id();
    let p = &s.palette;
    let key = format!("command-field-{index}");
    if kind == ArgKind::Text {
        TextArea::new(edit)
            .width(Some(300.))
            .auto_grow(2, 6)
            .label(label)
            .on_edit(move |s: &mut App| typed_edit(s, window, index))
            .on_change(move |s: &mut App, tx| edited(s, true, tx))
            .build(&s.kit)
            .key(key)
            .tab_index(BODY_TAB)
            .min_w(0.)
            .shrink()
    } else {
        let width = if kind == ArgKind::Number { 96. } else { 300. };
        text_input(
            edit,
            TextStyle::new(13., REGULAR).lh(13. * crate::panes::LINE_HEIGHT),
        )
        .key(key)
        .tab_index(BODY_TAB)
        .label(label)
        .single_line()
        .w(width)
        .h(CONTROL_REGULAR)
        .align_y(rune::Align::Center)
        .min_w(0.)
        .shrink()
        .px(S8)
        .center_y()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .fill(p.sheet)
        .radius(RADIUS_CONTROL)
        .border(1., if invalid { p.danger } else { p.rule })
        .border_layout()
        .on_edit(move |s: &mut App| typed_edit(s, window, index))
        .on_input_change(move |s: &mut App, tx| edited(s, true, tx))
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key == Key::Enter && ev.mods == Mods::default() {
                edited(s, false, tx);
                true
            } else {
                false
            }
        })
    }
}

fn typed_edit(s: &mut App, which: WindowId, index: usize) -> &mut rune::TextEdit {
    s.editor_or_spare(|s| match opened_mut(s, which)?.fields.get_mut(index)? {
        Field::Typed(edit) => Some(edit),
        _ => None,
    })
}

fn colour(tone: Tone, p: &Palette) -> Color {
    match tone {
        Tone::Neutral => p.ink,
        Tone::Info => p.ink,
        Tone::Success => p.ok,
        Tone::Warning => p.warn,
        Tone::Danger => p.danger,
        Tone::Quiet => p.ink_3,
    }
}

fn line_height(value: impl Into<String>, size: f32, height: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, REGULAR).lh(height))
        .color(ink)
        .min_w(0.)
}

fn boxed(
    key: &'static str,
    glyph: &'static rune::Icon,
    value: impl Into<String>,
    fill: Color,
    ink: Color,
    icon_ink: Color,
) -> El {
    row()
        .key(key)
        .items_start()
        .gap(S8)
        .px(S12)
        .py(S10)
        .radius(9.)
        .fill(fill)
        .child(icon(glyph, 15., icon_ink))
        .child(words(value, 13., REGULAR, ink).shrink().wrap_anywhere())
}

fn reason(p: &Palette, value: impl Into<String>) -> El {
    boxed(
        "command-reason",
        &icons::INFO,
        value,
        p.sheet_2,
        p.ink_2,
        p.ink_3,
    )
}

/// What Magic Context's summarizer is doing, for the "Summarize history"
/// sheet: how far its run has got, or that a run would join one going on.
fn progress_box(p: &Palette, progress: Progress) -> El {
    let (glyph, ink) = summarizer_mark(progress.tone, p);
    let (head_ink, fill) = match progress.tone {
        Doing::Run => (p.ink, p.sheet_2),
        _ => (p.in_words(ink), ink.alpha(0.09)),
    };
    // The bar and the line below the head start under its words, past the mark.
    let under = 23.;
    col()
        .key("command-progress")
        .w_full()
        .min_w(0.)
        .gap(7.)
        .px(S12)
        .py(S10)
        .radius(9.)
        .fill(fill)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(icon(glyph, 15., ink))
                .child(
                    words(progress.head, 13., MEDIUM, head_ink)
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .children(progress.count.map(|count| {
                    words(count, 12., REGULAR, p.ink_2).key("command-progress-count")
                })),
        )
        .children(progress.share.map(|share| {
            row()
                .w_full()
                .pl(under)
                .child(summarizer_bar(share, progress.tone, 5., p))
        }))
        .children(progress.line.map(|line| {
            line_height(line, 12., 17., p.ink_2)
                .pl(under)
                .wrap_anywhere()
        }))
        .children(
            progress
                .no_model
                .map(|cause| no_summary_model(p, cause, true).pl(under)),
        )
}

fn preview_block(
    p: &Palette,
    body: PreviewBody<'_>,
    live: Option<&'static str>,
    faded: bool,
) -> Option<El> {
    let caption = |live: Option<&'static str>| {
        row()
            .gap(S6)
            .center_y()
            .child(words(rules::NOW, 11., SEMIBOLD, p.ink_3))
            .children(live.map(|live| words(live, 11., REGULAR, p.ink_3)))
    };
    let block = match body {
        PreviewBody::Hidden => return None,
        PreviewBody::Needed(value) => return Some(reason(p, value)),
        PreviewBody::Quiet(line) => col()
            .gap(S6)
            .child(caption(None))
            .child(words(line, 13., REGULAR, p.ink_3)),
        PreviewBody::Unavailable(value) => {
            col().gap(S10).child(caption(live)).child(reason(p, value))
        }
        PreviewBody::Available {
            effect,
            facts,
            figure,
            table,
        } => col()
            .gap(S10)
            .child(caption(live))
            .children(effect.map(|line| words(line, 13.5, REGULAR, p.ink).wrap_anywhere()))
            .children((!facts.is_empty()).then(|| facts_grid(p, facts)))
            .children(figure.map(|figure| figure_row(p, figure)))
            .children(table.map(|table| table_rows(p, table))),
    };
    Some(
        block
            .key("command-preview")
            .opacity(if faded { 0.45 } else { 1. }),
    )
}

fn facts_grid(p: &Palette, facts: Vec<Fact>) -> El {
    let tile = |fact: &Fact| {
        col()
            .w(0.)
            .grow(1.)
            .min_w(0.)
            .gap(3.)
            .px(11.)
            .py(9.)
            .child(words(&fact.label, 11., REGULAR, p.ink_3).truncate())
            .child(words(&fact.text, 15., REGULAR, p.in_words(colour(fact.tone, p))).truncate())
    };
    col()
        .key("command-facts")
        .w_full()
        .radius(10.)
        .border(1., p.rule)
        .border_layout()
        .clip_rounded(10.)
        .children(facts.chunks(2).enumerate().map(|(i, pair)| {
            let right = if let Some(right) = pair.get(1) {
                tile(right)
                    .border_sides([0., 0., 0., 1.], p.rule)
                    .border_layout()
            } else {
                el().w(0.).grow(1.)
            };
            let line = row().w_full().child(tile(&pair[0])).child(right);
            if i == 0 {
                line
            } else {
                line.border_sides([1., 0., 0., 0.], p.rule).border_layout()
            }
        }))
}

fn track(value: f32, ink: Color) -> El {
    el().absolute(0., 0.)
        .h_full()
        .w_frac(value)
        .fill(ink)
        .a11y_hidden()
}

fn figure_row(p: &Palette, figure: FigureWords<'_>) -> El {
    col()
        .key("command-figure")
        .gap(S6)
        .child(
            row()
                .gap(S8)
                .center_y()
                .min_w(0.)
                .shrink()
                .child(
                    words(figure.label, 12.5, REGULAR, p.ink_2)
                        .shrink()
                        .truncate(),
                )
                .child(words(figure.now, 15., SEMIBOLD, p.ink).shrink().truncate())
                .children(
                    figure
                        .was
                        .map(|words_| words(words_, 12.5, REGULAR, p.ink_3).shrink().truncate()),
                ),
        )
        .children(figure.bar.map(|Bar { now, was }| {
            row()
                .w_full()
                .h(8.)
                .radius(4.)
                .clip_rounded(4.)
                .fill(p.sheet_2)
                .children(was.map(|was| track(was, p.ink_3.alpha(0.4))))
                .child(track(now, p.ink_2))
        }))
}

fn table_rows(p: &Palette, table: TableWords<'_>) -> El {
    let several = table.columns.is_some();
    let value = |label: String, size, ink| {
        let cell = row()
            .justify_end()
            .min_w(0.)
            .shrink()
            .child(words(label, size, REGULAR, ink).shrink().truncate());
        if several { cell.w(150.) } else { cell }
    };
    col()
        .key("command-table")
        .w_full()
        .min_w(0.)
        .children(table.columns.map(|columns| {
            row().py(5.).child(el().grow(1.)).children(
                columns
                    .iter()
                    .map(|column| value(column.clone(), 11., p.ink_3)),
            )
        }))
        .children(table.rows.into_iter().map(|row_| {
            row()
                .w_full()
                .min_w(0.)
                .py(5.)
                .border_sides([1., 0., 0., 0.], p.rule)
                .border_layout()
                .center_y()
                .child(
                    words(row_.label, 12.5, REGULAR, p.ink)
                        .grow(1.)
                        .shrink()
                        .truncate(),
                )
                .children(
                    row_.cells
                        .into_iter()
                        .map(|fact| value(fact.text, 12.5, p.in_words(colour(fact.tone, p)))),
                )
        }))
}

fn footer(
    s: &App,
    which: impl Which,
    control: RunControl<'_>,
    picture_progress: Option<f32>,
) -> Foot {
    // Closures keep the window's id, which outlives the key it came from.
    let which = s.windows.id_of(which);
    let p = &s.palette;
    let button = |key: &'static str, label: &str, enabled: bool| {
        foot_action(s, key, label, Weight::Primary).bind(|el| el.disabled(!enabled))
    };
    let hint: Option<Hint> = match control {
        RunControl::Retry(_) => Some((&["Return", "Space"], rules::RETRY_HINT)),
        RunControl::Press { enabled: true, .. } => Some((&["Return", "Space"], rules::RUN_HINT)),
        RunControl::Hold { enabled: true, .. } => Some((&["Return", "Space"], rules::HOLD_HINT)),
        _ => None,
    };
    let control = match control {
        RunControl::None => None,
        RunControl::Busy(label) => Some(button("command-busy", label, false)),
        RunControl::Retry(label) => Some(button(RETRY, label, true).bind(|el| {
            el.focusable(true)
                .tab_index(BODY_TAB)
                .cursor(Cursor::Pointer)
                .on_press(retry)
        })),
        RunControl::Press {
            title,
            enabled: true,
        } => Some(button(RUN, title, true).bind(|el| {
            el.focusable(true)
                .tab_index(BODY_TAB)
                .cursor(Cursor::Pointer)
                .on_press(press)
        })),
        RunControl::Press {
            title,
            enabled: false,
        }
        | RunControl::Hold {
            title,
            enabled: false,
        } => Some(button(RUN, title, false).bind(|el| el.description(rules::NOT_AVAILABLE))),
        RunControl::Hold {
            title,
            enabled: true,
        } => {
            let progress = s
                .windows
                .get(which)
                .holds
                .progress(RUN)
                .or(picture_progress);
            let label = progress.map_or(title, |_| rules::KEEP_HOLDING);
            // Deliberately no press handler: an accessibility activation has no release.
            Some(FootAction::fixed(
                row()
                    .key(RUN)
                    .role("button")
                    .label(label)
                    .h(CONTROL_REGULAR)
                    .w(150.)
                    .radius(RADIUS_CONTROL)
                    .clip_rounded(6.)
                    .fill(p.main_fill)
                    .center()
                    .px(S12)
                    .cursor(Cursor::Pointer)
                    .preserve_focus_on_press(true)
                    .on_drag(move |s: &mut App, drag, tx| match drag.phase {
                        Phase::Down => down(
                            s,
                            Input::Pointer,
                            alfonso_core::gate::Press::of_pointer(false, drag.clicks as usize),
                            tx,
                        ),
                        Phase::Up => {
                            s.release_command_hold(which, Input::Pointer);
                            tx.instant();
                        }
                        Phase::Move => {}
                    })
                    .children(progress.map(|held| track(held, p.sheet.alpha(0.25))))
                    .child(
                        frame_text(label, 12., 16., MEDIUM, p.main_ink)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
                150.,
            ))
        }
    };
    let mut foot = Foot::new(hint);
    foot.actions.extend(control);
    foot
}
