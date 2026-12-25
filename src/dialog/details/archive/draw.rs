use alfonso_core::model::{Agent, harness_name};
use alfonso_core::panes::archive::{Facts, Phase, Progress, ProgressWords};
use alfonso_core::wire::archive::Status;
use rune::{El, TextStyle, Tx, col, row, text_input};

use super::*;
use crate::dialog::{BODY_TAB, Foot, Frame, Ground, Head, Weight};
use crate::panes::LINE_HEIGHT;
use crate::ui::{MEDIUM, REGULAR, avatar, icon};
use crate::{dialog::words, icons};

use super::super::draw::{button, caption, line, subtitle, wrap};
use crate::state::InWindow;
use crate::ui::scale::{CONTROL_LARGE, RADIUS_CONTROL, S4, S6, S8, S10, S12, S16};

/// The Archive row; `offer` says what archiving does, and `control` says
/// whether it has its button, or the words that stand in its place for an
/// Alfonso only another computer archives.
pub(in crate::dialog::details) fn archive_row(
    s: &App,
    name: &str,
    offer: &str,
    control: alfonso_core::panes::details_dialog::elsewhere::Control,
    tab: i32,
) -> El {
    use alfonso_core::panes::details_dialog::elsewhere::Control;
    let p = &s.palette;
    let action = match control {
        Control::Button { enabled } => Some(
            button(s, ROW, rules::ARCHIVE_MORE, Weight::Plain, enabled, enter)
                .control
                .tab_index(tab),
        ),
        Control::There(words) => Some(super::super::elsewhere::there(
            s,
            "details-archive-there",
            words,
        )),
        Control::Nothing => None,
    };
    row()
        .key("details-archive-row")
        .w_full()
        .min_w(0.)
        .px(20.)
        .py(S12)
        .gap(S16)
        .center_y()
        .fill(p.sheet_2)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .child(line(rules::archive_button(name), 13., p.ink))
                .child(wrap(offer, 12., p.ink_3)),
        )
        .children(action)
}

/// Archive instead on the Retire page, whose press is `press`: the page
/// decides what it must still find before the archive form opens.
pub(in crate::dialog::details) fn instead(s: &App, name: &str, press: fn(&mut App, &mut Tx)) -> El {
    row()
        .key("details-archive-alternative")
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .px(S10)
        .py(S6)
        .radius(8.)
        .fill(s.palette.sheet_2)
        .child(
            wrap(rules::archive_instead(name), 12., s.palette.ink_2)
                .grow(1.)
                .shrink(),
        )
        .child(
            button(
                s,
                INSTEAD,
                rules::ARCHIVE_INSTEAD,
                Weight::Plain,
                true,
                press,
            )
            .control,
        )
}

pub(in crate::dialog::details) fn frame(
    s: &InWindow,
    opened: &Opened,
    form: &Form,
    agent: &Agent,
) -> Frame {
    let entry = s.data.archives.get(opened.agent());
    let origin = entry.and_then(|entry| entry.origin.as_ref());
    let computer = entry
        .map(|entry| entry.computer.as_str())
        .or(s.data.this_computer.as_deref())
        .unwrap_or_default();
    let facts = Facts {
        name: &agent.name,
        computer,
        source_computer: None,
        holder_name: None,
        modules: &[],
    };
    // What a press on the start or Cancel is checked against: the dialog as
    // drawn now, for a change that goes to a paired computer.
    let review = || remote::review(s, s.id());
    let start_drawn = if origin.is_some() || paired(s, opened.agent()) {
        review()
    } else {
        None
    };
    let (title, body, foot, done) = match entry.map(|entry| &entry.state) {
        Some(State::Accepted(held)) => progress(s, opened, form, held, &facts),
        Some(State::Starting) => {
            let words = Progress::new(Kind::Archive, String::new(), agent.id.clone()).words(&facts);
            let mut foot = close_foot(s, rules::CLOSE);
            foot.note = words.close_note.map(str::to_owned);
            foot.actions.push(button(
                s,
                START,
                &rules::archive_button(&agent.name),
                Weight::Primary,
                false,
                |_, _| {},
            ));
            (words.title, body(), foot, false)
        }
        Some(State::Rejected(rejection)) if rejection.retry.is_some() => {
            let mut foot = close_foot(s, rules::CLOSE);
            foot.actions.push(button(
                s,
                START,
                rules::TRY_AGAIN,
                Weight::Primary,
                can_start(s, opened, form),
                move |s, tx| press_start(s, tx, start_drawn.as_ref()),
            ));
            (
                rules::archive_title(&agent.name),
                body().child(error_note(
                    s,
                    &rejection.error,
                    &facts,
                    13.,
                    origin.is_none(),
                )),
                foot,
                false,
            )
        }
        state => {
            let rejected = match state {
                Some(State::Rejected(rejection)) => Some(&rejection.error),
                _ => None,
            };
            let (body, foot) = confirm(s, opened, form, agent, &facts, rejected, start_drawn);
            (rules::archive_title(&agent.name), body, foot, false)
        }
    };
    let mut head = Head::new(s, title.clone()).wrap_title();
    head.close_last = true;
    head.close_on_return = true;
    head.subtitle = Some(match (done, origin) {
        // The file stays on the paired computer that made it.
        (true, Some(origin)) => rules::saved_on(origin.computer()),
        (true, None) => rules::file_location(computer),
        (false, _) => subtitle(s, agent),
    });
    head.tile = Some(avatar(s, agent, 32.).a11y_hidden());
    Frame {
        width: super::super::rules::WIDTH,
        label: title,
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

fn body() -> El {
    col()
        .key("details-archive-step")
        .w_full()
        .min_w(0.)
        .px(20.)
        .py(S16)
        .gap(14.)
}

fn error_note(s: &InWindow, error: &Error, facts: &Facts<'_>, size: f32, here: bool) -> El {
    let prompt = here.then(|| s.data.operator_prompt()).flatten();
    let note = match error {
        Error::Refused(refusal) => rules::refusal_words_with_prompt(refusal, facts, prompt),
        _ => super::super::rules::UNANSWERED.into(),
    };
    crate::ui::refusal_text(&note, !s.windows.get(s.id()).gate.looks_only(), |words| {
        wrap(words, size, s.palette.danger)
    })
}

fn confirm(
    s: &InWindow,
    opened: &Opened,
    form: &Form,
    agent: &Agent,
    facts: &Facts<'_>,
    error: Option<&Error>,
    drawn: Option<Review<WindowId>>,
) -> (El, Foot) {
    let p = &s.palette;
    let held_there = paired(s, &agent.id);
    let mut foot = Foot::new([]);
    foot.escape_action(rules::BACK);
    foot.actions.push(button(
        s,
        "details-archive-back",
        rules::CANCEL,
        Weight::Plain,
        true,
        |s, tx| {
            back(s, tx);
        },
    ));
    foot.actions.push(button(
        s,
        START,
        &rules::archive_button(&agent.name),
        Weight::Primary,
        can_start(s, opened, form),
        move |s, tx| press_start(s, tx, drawn.as_ref()),
    ));
    let intro = if agent.harness.is_empty() {
        rules::ARCHIVE_OFFER.to_owned()
    } else {
        rules::archive_intro(&agent.name, &harness_name(&agent.harness))
    };
    let mut body = body().child(wrap(intro, 13., p.ink));
    body = match form.before() {
        BeforeArchive::Blocked(blocked) => body.child(super::work::blocked(s, &agent.id, blocked)),
        BeforeArchive::CheckingWork => body.child(wrap(
            if form.work == Reading::Failed {
                super::super::rules::WORK_FAILED
            } else {
                super::super::rules::CHECKING
            },
            12.,
            p.ink_3,
        )),
        _ => body
            .child(contents(s, rules::IN_THE_FILE))
            .child(contents(s, rules::NOT_IN_THE_FILE)),
    };
    if s.data.chat_of(&agent.id).is_some() {
        body = body.child(wrap(rules::CHAT_OPEN, 12., p.ink_2));
    }
    let mut check_again = false;
    if !matches!(
        form.before(),
        BeforeArchive::Blocked(_) | BeforeArchive::CheckingWork
    ) {
        if held_there {
            // How the holder would protect the file, from its own reply,
            // or what a start it refused said instead.
            let notice = there::notice(
                &form.holder,
                form.verdict,
                &holder_name(s, &agent.id),
                &agent.name,
            );
            check_again = notice.check_again;
            let ink = if notice.refused { p.danger } else { p.ink_2 };
            body = body.child(wrap(notice.words, 12., ink));
        } else {
            let notice = match form.protection() {
                Some(protection) => rules::protection_words(protection),
                None if form.protection == Reading::Failed => rules::PROTECTION_UNANSWERED,
                None => rules::CHECKING_PROTECTION,
            };
            body = body.child(wrap(notice, 12., p.ink_2));
        }
        if !held_there && form.protection() == Some(Protection::Password) {
            body = body.child(
                col()
                    .min_w(0.)
                    .gap(S6)
                    .child(field(s, PASSWORD, rules::PASSWORD, &form.password, |f| {
                        &mut f.password
                    }))
                    .child(field(s, AGAIN, rules::AGAIN, &form.again, |f| &mut f.again)),
            );
        }
    }
    let local_failed = !held_there
        && form.protection == Reading::Failed
        && !matches!(form.before(), BeforeArchive::Blocked(_));
    if form.work == Reading::Failed || local_failed || check_again {
        body = body.child(
            button(
                s,
                "details-archive-reread",
                if held_there {
                    rules::CHECK_AGAIN
                } else {
                    rules::TRY_AGAIN
                },
                Weight::Plain,
                true,
                read_again,
            )
            .control,
        );
    }
    // A refusal the protection notice already says isn't said twice.
    let said = |error: &&Error| match error {
        Error::Refused(refusal) => {
            rules::blocked_at_press(refusal).is_some()
                || (held_there && Verdict::of(refusal).is_some())
        }
        _ => false,
    };
    if let Some(error) = error.filter(|error| !said(error)) {
        let here = !held_there
            && s.data
                .archives
                .get(opened.agent())
                .is_none_or(|entry| entry.origin.is_none());
        body = body.child(error_note(s, error, facts, 12., here));
    }
    (body, foot)
}

fn contents(s: &App, (title, items): (&str, &[&str])) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .px(14.)
        .py(S10)
        .gap(S4)
        .radius(8.)
        .fill(p.sheet_2)
        .child(words(title, 12., MEDIUM, p.ink).wrap_anywhere())
        .children(items.iter().map(|item| wrap(*item, 12., p.ink).pl(S12)))
}

fn field(
    s: &InWindow,
    key: &'static str,
    label: &'static str,
    edit: &TextEdit,
    read: fn(&mut Form) -> &mut TextEdit,
) -> El {
    let window = s.id();
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .shrink()
        .gap(S8)
        .child(caption(s, label))
        .child(
            text_input(edit, TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
                .key(key)
                .label(label)
                .single_line()
                .color(p.ink)
                .caret(p.ink, p.text_selection)
                .grow(1.)
                .min_w(0.)
                .h(CONTROL_LARGE)
                .align_y(rune::Align::Center)
                .px(S10)
                .radius(RADIUS_CONTROL)
                .border(1., p.control_rule)
                .border_layout()
                .focus_visible_within_ring(2., 0., p.picked_rule_strong)
                .tab_index(BODY_TAB)
                .on_edit(move |s: &mut App| s.editor_or_spare(|s| form_mut(s, window).map(read))),
        )
}

fn close(s: &mut App, tx: &mut Tx) {
    s.close_dialog(tx.window_key());
    tx.instant();
}

fn close_foot(s: &App, label: &str) -> Foot {
    let mut foot = Foot::new([]);
    foot.escape_action(rules::CLOSE);
    foot.actions.push(button(
        s,
        "details-archive-close",
        label,
        Weight::Plain,
        true,
        close,
    ));
    foot
}

fn progress(
    s: &InWindow,
    opened: &Opened,
    form: &Form,
    held: &Accepted,
    facts: &Facts<'_>,
) -> (String, El, Foot, bool) {
    let which = s.id();
    // An archive a paired computer makes is followed, and cancelled, there.
    let origin = s
        .data
        .archives
        .get(opened.agent())
        .and_then(|entry| entry.origin.as_ref());
    let ProgressWords {
        title,
        line: current,
        note,
        close_note,
    } = held.progress.words(facts);
    let phase = held.progress.phase();
    let done = phase == Phase::Done;
    let failure = matches!(phase, Phase::Failed { .. });
    // Where the file is says the head's subtitle; the note keeps only the
    // warning.
    let note = match origin {
        Some(_) if done => Some(rules::NOT_IN_BACKUP.to_owned()),
        _ => note,
    };
    let mut foot = close_foot(s, if done { rules::DONE } else { rules::CLOSE });
    let mut steps = col().w_full().min_w(0.).gap(S4);
    let mut words_seen = Vec::new();
    for stage in &held.earlier {
        let mut earlier = Progress::new(
            Kind::Archive,
            held.progress.cut_id.clone(),
            held.progress.agent_id.clone(),
        );
        earlier.apply_status(Status {
            cut_id: earlier.cut_id.clone(),
            agent_id: earlier.agent_id.clone(),
            state: stage.clone(),
        });
        if let Some(line) = earlier.words(facts).line
            && current.as_ref() != Some(&line)
            && !words_seen.contains(&line)
        {
            steps = steps.child(step(s, &line, Tone::Done));
            words_seen.push(line);
        }
    }
    if let Some(line) = current {
        steps = steps.child(step(
            s,
            &line,
            if failure { Tone::Failed } else { Tone::Current },
        ));
    }
    let mut body = body().child(steps);
    if let Some(note) = note {
        body = body.child(wrap(note, 13., s.palette.ink));
    }
    // A turn on another computer is never stopped from here: the archive
    // there waits for it to end.
    if let Some(turn) = held.progress.stop_turn().filter(|_| origin.is_none()) {
        use alfonso_core::wire::stop::StopControl;
        let status = s.data.stops.get(&turn.chat_key());
        if status
            .is_none_or(|stop| stop.control(Some(&turn.run_id), false) == Some(StopControl::Ready))
        {
            body = body.child(super::stop::button(s));
        }
        if let Some(failure) = status.and_then(|stop| stop.failure_words(Some(&turn.run_id))) {
            body = body.child(wrap(failure, 12., s.palette.danger));
        }
    }
    foot.note = close_note.map(str::to_owned);
    let unreachable = origin
        .is_some_and(|origin| source::origin_link(&s.data, origin) == source::OriginLink::Gone);
    if let Some(origin) = origin.filter(|_| unreachable && held.active()) {
        // Only that computer can say how its archive goes, and nothing
        // else is asked in its place.
        body = body.child(wrap(
            alfonso_core::panes::approval_key::watch_closed(origin.computer()),
            12.,
            s.palette.ink_2,
        ));
    } else if held.progress.offers_cancel()
        && held.progress.stage().is_some()
        && let Some(action) = cancel_action(s, which, opened.agent())
    {
        let enabled = match origin {
            Some(_) => cancel_control(s, opened).and_then(|control| control.button()) == Some(true),
            None => held.can_cancel(),
        };
        foot.actions.insert(
            0,
            button(s, CANCEL, rules::CANCEL, Weight::Plain, enabled, action),
        );
    }
    if let source::Cancel::Failed(error) = &held.cancel
        && held.active()
    {
        body = body.child(error_note(s, error, facts, 12., origin.is_none()));
    }
    if failure || phase == Phase::Cancelled {
        let again = match origin {
            Some(_) => row_control(s, opened).button() == Some(true),
            None => local_agent(s, &held.progress.agent_id),
        };
        foot.actions.push(button(
            s,
            START,
            rules::TRY_AGAIN,
            Weight::Primary,
            again,
            enter,
        ));
    }
    if done && origin.is_some() {
        // The file stays on that computer: no copy is offered here.
        return (title, body, foot, done);
    }
    if done {
        body = body.child(wrap(rules::copy_note(facts.name), 13., s.palette.ink_2));
        body = body.children(
            form.picker_problem
                .map(|words| wrap(words, 12., s.palette.danger)),
        );
        let saving = matches!(held.copy, source::Copy::Saving { .. });
        foot.actions.push(button(
            s,
            SAVE,
            rules::SAVE_COPY,
            Weight::Primary,
            matches!(held.file, Reading::Read(_)) && !saving && !form.save_panel,
            choose_copy,
        ));
        if held.file == Reading::Failed {
            body = body
                .child(wrap(rules::COPY_FAILED, 12., s.palette.danger))
                .child(
                    button(
                        s,
                        "details-archive-find-file",
                        rules::TRY_AGAIN,
                        Weight::Plain,
                        true,
                        find_file_again,
                    )
                    .control,
                );
        }
        body = match &held.copy {
            source::Copy::Idle => body,
            source::Copy::PickerFailed(words) => body.child(wrap(*words, 12., s.palette.danger)),
            source::Copy::Saving { percent, .. } => body.child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S12)
                    .center_y()
                    .child(
                        wrap(rules::saving_copy(*percent), 12., s.palette.ink_2)
                            .grow(1.)
                            .shrink()
                            .role("status"),
                    )
                    .child(
                        button(
                            s,
                            "details-archive-cancel-copy",
                            rules::CANCEL,
                            Weight::Plain,
                            true,
                            cancel_copy,
                        )
                        .control,
                    ),
            ),
            source::Copy::Saved(path) => body.child(
                wrap(
                    rules::copy_saved_to(&path.display().to_string()),
                    12.,
                    s.palette.ink_2,
                )
                .selectable(!s.windows.get(which).gate.looks_only()),
            ),
            source::Copy::Failed(error) => body.child(wrap(
                rules::transfer_error_words(error, facts),
                12.,
                s.palette.danger,
            )),
        };
    }
    (title, body, foot, done)
}

enum Tone {
    Done,
    Current,
    Failed,
}

fn step(s: &App, line: &str, tone: Tone) -> El {
    let p = &s.palette;
    let (mark, mark_ink, ink) = match tone {
        Tone::Done => (&icons::CHECK, p.ok, p.ink),
        Tone::Current => (&icons::CIRCLE_DASHED, p.ink_2, p.ink),
        Tone::Failed => (&icons::X, p.danger, p.danger),
    };
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(icon(mark, 13., mark_ink).a11y_hidden())
        .child(wrap(line, 13., ink).grow(1.).shrink())
}
