use alfonso_core::computer_labels::Called;
use alfonso_core::{
    model,
    panes::archive::{Facts, Phase, Progress, Suitability},
    sizes,
    wire::archive::{Kind, Status},
};
use rune::{Color, El, TextStyle, Tx, col, row, text, text_input};

use super::{
    super::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, Weight, foot_action},
    *,
};
use crate::icons;
use crate::panes::{LINE_HEIGHT, fleet::archived::date};
use crate::source::archive_fleet::{Import, Track};
use crate::state::InWindow;
use crate::ui::scale::{BODY, CONTROL_LARGE, RADIUS_CONTROL, S4, S8, S10, S12, S16};
use crate::ui::{MEDIUM, REGULAR, avatar, icon};

const WIDTH: f32 = 600.;

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    match &opened.input {
        Input::File(file) => s.data.archive_fleet.restores.get(file).map_or_else(
            || {
                frame(
                    s,
                    rules::LOCKED_TITLE.into(),
                    None,
                    None,
                    body(),
                    foot(s, rules::CLOSE),
                )
            },
            |restore| file_frame(s, opened, restore),
        ),
        Input::Import(key) => s
            .data
            .archive_fleet
            .import
            .as_ref()
            .filter(|import| import.key == *key)
            .map_or_else(
                || {
                    frame(
                        s,
                        rules::LOCKED_TITLE.into(),
                        None,
                        None,
                        body(),
                        foot(s, rules::CLOSE),
                    )
                },
                |import| import_frame(s, import),
            ),
    }
}

fn frame(
    s: &App,
    title: String,
    subtitle: Option<String>,
    agent: Option<&model::Agent>,
    body: El,
    foot: Foot,
) -> Frame {
    let mut head = Head::new(s, title.clone()).wrap_title();
    head.close_last = true;
    head.close_on_return = true;
    head.subtitle = subtitle;
    head.tile = Some(
        agent
            .map_or_else(
                || {
                    row()
                        .size(32., 32.)
                        .center()
                        .radius(8.)
                        .fill(s.palette.sheet_2)
                        .child(icon(&icons::FILE, 18., s.palette.ink_2))
                },
                |agent| avatar(s, agent, 32.),
            )
            .a11y_hidden(),
    );
    Frame {
        width: WIDTH,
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
    col().w_full().min_w(0.).px(20.).py(S16).gap(S12)
}

fn words(value: impl Into<String>, size: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, REGULAR).lh(size * LINE_HEIGHT))
        .color(ink)
        .min_w(0.)
        .shrink()
        .wrap_anywhere()
}

fn button(
    s: &App,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(s, key, label, weight)
        .bind(|el| el.disabled(!enabled).focusable(enabled).on_press(action))
}

fn foot(s: &App, label: &str) -> Foot {
    let mut foot = Foot::new([]);
    foot.escape_action(if label == rules::CANCEL {
        rules::BACK
    } else {
        rules::CLOSE
    });
    foot.actions.push(button(
        s,
        CLOSE,
        label,
        Weight::Plain,
        true,
        crate::dialog::close,
    ));
    foot
}

fn error_note(s: &InWindow, error: &Error, facts: &Facts<'_>) -> El {
    let note = match error {
        Error::Refused(refusal) => {
            rules::refusal_words_with_prompt(refusal, facts, s.data.operator_prompt())
        }
        Error::Unanswered { maybe_sent: false } => {
            alfonso_core::panes::details_dialog::NOT_SENT.into()
        }
        _ => alfonso_core::panes::details_dialog::UNANSWERED.into(),
    };
    crate::ui::refusal_text(&note, !s.windows.get(s.id()).gate.looks_only(), |text| {
        words(text, 13., s.palette.danger)
    })
}

fn with_error_note(
    s: &InWindow,
    body: El,
    foot: &mut Foot,
    error: &Error,
    facts: &Facts<'_>,
) -> El {
    use crate::ui::setup_offer;
    use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};

    if let Error::Refused(refusal) = error
        && error.cannot_ask()
    {
        let today = rules::refusal_words_with_prompt(refusal, facts, s.data.operator_prompt());
        let line = setup_offer::cannot_ask(
            s,
            presence_words(PRESENCE_UNAVAILABLE).unwrap_or(""),
            &today,
        );
        if line.button {
            foot.note = None;
            foot.over = Some(setup_offer::element(
                s,
                "restore-setup-operator-prompt",
                &line,
                |note| words(note, BODY.size, s.palette.danger),
            ));
            return body;
        }
    }
    body.child(error_note(s, error, facts))
}

fn file_frame(s: &InWindow, opened: &Opened, restore: &Restore) -> Frame {
    let label = restore.label.as_ref();
    let agent = restore
        .known_agent
        .as_deref()
        .or_else(|| label.map(|label| label.agent_id.as_str()))
        .and_then(|id| s.agent(id));
    let name = label
        .map(|label| label.name.as_str())
        .or_else(|| agent.map(|agent| agent.name.as_str()))
        .unwrap_or(rules::FILE);
    let computer = s.data.this_label().unwrap_or("this computer");
    // The place of a Fonso in the fleet comes with today's names; the file has
    // only the name its computer had then.
    let place = agent.and_then(|agent| agent.place.as_ref());
    let sent = restore
        .origin_name
        .as_deref()
        .or_else(|| label.map(|label| label.computer_name.as_str()));
    let origin = place
        .filter(|place| place.archive_id.as_deref() == Some(&restore.file.archive_id))
        .and_then(|place| place.archived_on_name.clone())
        .or_else(|| s.data.machines().label("", sent));
    let holder = agent
        .and_then(|agent| agent.place.as_ref())
        .filter(|place| !place.stale)
        .and_then(|place| place.holder_name.as_deref());
    let facts = Facts {
        name,
        computer,
        source_computer: origin.as_deref(),
        holder_name: holder,
        modules: &[],
    };
    let when = date(s, restore.file.created_at, false);
    let size = sizes::size(restore.file.size);
    if matches!(
        restore.start,
        RestoreStart::Finding(_) | RestoreStart::Unread(_)
    ) {
        let mut foot = foot(s, rules::CLOSE);
        let message = if matches!(restore.start, RestoreStart::Unread(_)) {
            foot.actions.push(button(
                s,
                "restore-check",
                rules::CHECK_AGAIN,
                Weight::Plain,
                true,
                check_again,
            ));
            "Alfonso couldn’t check whether a restore is in progress."
        } else {
            "Checking for a restore in progress…"
        };
        return frame(
            s,
            rules::bring_back_title(name),
            None,
            agent,
            body().child(
                text(message)
                    .font(BODY)
                    .color(s.palette.ink_2)
                    .min_w(0.)
                    .wrap_anywhere(),
            ),
            foot,
        );
    }
    if let RestoreStart::Tracking(track) = &restore.start {
        let (title, body, foot) = progress(s, track, &facts, &restore.file.archive_id);
        return frame(
            s,
            title,
            Some(rules::archive_age(Some(&when), origin.as_deref())),
            agent,
            body,
            foot,
        );
    }
    if matches!(
        restore.start,
        RestoreStart::CheckFleet(_) | RestoreStart::Unanswered(_)
    ) {
        // A used file shows that a restore was accepted, not that the Fonso has started.
        let used = source::local_file(s, &restore.file.archive_id).is_some_and(|file| file.spent);
        if used || matches!(restore.start, RestoreStart::CheckFleet(_)) {
            let note = if used {
                rules::RESTORE_ACCEPTED
            } else {
                rules::RESTORE_UNCONFIRMED
            };
            return frame(
                s,
                rules::bring_back_title(name),
                Some(rules::archive_age(Some(&when), origin.as_deref())),
                agent,
                body().child(words(note, BODY.size, s.palette.ink).role("status")),
                foot(s, rules::CLOSE),
            );
        }
    }
    if password_needed(restore) {
        let (body, foot) = locked(s, opened, restore, &facts, agent.is_some());
        let title = agent.map_or_else(
            || rules::LOCKED_TITLE.into(),
            |_| rules::bring_back_title(name),
        );
        return frame(
            s,
            title,
            Some(rules::password_file(&when, &size)),
            agent,
            body,
            foot,
        );
    }
    if label.is_none() {
        let refusal = rules::locked_row_words(restore.file.reason.unwrap_or(LockReason::Unknown));
        return frame(
            s,
            rules::LOCKED_TITLE.into(),
            Some(rules::file_from(&when)),
            agent,
            body().child(words(refusal, 13., s.palette.danger)),
            foot(s, rules::CLOSE),
        );
    }
    if matches!(restore.start, RestoreStart::Sending { .. }) {
        // Only a reply with an operation id establishes that the restore started.
        return frame(
            s,
            rules::restoring_title(name),
            Some(rules::archive_age(Some(&when), origin.as_deref())),
            agent,
            body().child(words(rules::RESTORE_REQUESTED, BODY.size, s.palette.ink).role("status")),
            foot(s, rules::CLOSE),
        );
    }
    confirm(s, restore, &facts, agent, &when, &size)
}

fn locked(
    s: &InWindow,
    opened: &Opened,
    restore: &Restore,
    facts: &Facts<'_>,
    known: bool,
) -> (El, Foot) {
    let window = s.id();
    let p = &s.palette;
    let body = body()
        .children((!known).then(|| words(rules::LOCKED_FILE, 14., p.ink)))
        .child(words(rules::OPEN_PASSWORD, 13., p.ink_2))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .shrink()
                .center_y()
                .gap(S8)
                .child(words(rules::PASSWORD, 13., p.ink_2).w(86.))
                .child(
                    text_input(
                        &opened.password,
                        TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT),
                    )
                    .key(PASSWORD)
                    .label(rules::PASSWORD)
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
                    .on_edit(move |s: &mut App| {
                        s.editor_or_spare(|s| {
                            opened_mut(s, window).map(|opened| &mut opened.password)
                        })
                    }),
                ),
        )
        .children(
            restore
                .error
                .as_ref()
                .map(|error| error_note(s, error, facts).pl(94.).role("status")),
        );
    let mut foot = foot(s, rules::CANCEL);
    foot.actions.push(button(
        s,
        OPEN,
        rules::OPEN_FILE,
        Weight::Primary,
        !restore.opening && !opened.password.text.is_empty(),
        open_file,
    ));
    (body, foot)
}

fn fact(s: &App, label: &str, value: impl Into<String>) -> El {
    row()
        .w_full()
        .gap(S10)
        .min_w(0.)
        .shrink()
        .child(words(label, 12., s.palette.ink_2).w(120.))
        .child(words(value, 13., s.palette.ink).grow(1.))
}

fn confirm(
    s: &InWindow,
    restore: &Restore,
    facts: &Facts<'_>,
    agent: Option<&model::Agent>,
    when: &str,
    size: &str,
) -> Frame {
    let p = &s.palette;
    let is_old = old(s, restore);
    let suitability = target(s, restore);
    let incompatible = local_target(s, restore).is_some_and(|target| !target.can_take);
    let runner = agent.map(|agent| model::harness_name(&agent.harness));
    let targets: Vec<_> = restore
        .targets
        .as_ref()
        .and_then(|answer| answer.as_ref().ok())
        .into_iter()
        .flat_map(rules::can_come_back_on)
        .map(|target| (target.box_id.as_str(), target.name.as_deref()))
        .collect();
    let called = s.data.machines().list(targets.iter().copied());
    let computers: Vec<_> = targets
        .iter()
        .filter_map(|(id, _)| called.get(*id).map(Called::label))
        .collect();
    let compatible = runner
        .as_ref()
        .and_then(|_| rules::compatible_computers(&computers));
    let target_reason = if let Some(runner) = runner.as_deref() {
        rules::target_words(facts.name, runner, suitability, &computers)
    } else {
        rules::target_words(facts.name, "", Suitability::Unknown, &[])
    };
    let long_date = date(s, restore.file.created_at, true);
    let mut body = body().child(
        col()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(fact(
                s,
                rules::ARCHIVED,
                rules::archived_fact(&long_date, facts.source_computer),
            ))
            .child(fact(s, rules::FILE, size))
            .children((!is_old && !incompatible).then(|| {
                fact(
                    s,
                    rules::BROUGHT_BACK_TO,
                    s.data
                        .this_label()
                        .map_or_else(|| rules::THIS_COMPUTER.into(), rules::this_computer),
                )
            }))
            .children(
                (!is_old)
                    .then_some(compatible)
                    .flatten()
                    .map(|line| fact(s, rules::CAN_COME_BACK_ON, line)),
            ),
    );
    let mut footer = foot(
        s,
        if is_old || incompatible {
            rules::CLOSE
        } else {
            rules::CANCEL
        },
    );
    let title = if is_old {
        let older = wire::Refusal {
            code: "archive_superseded".into(),
            detail: None,
        };
        body = body.child(words(rules::refusal_words(&older, facts), 13., p.danger));
        rules::older_file_title(facts.name)
    } else if incompatible {
        body = body.child(words(
            target_reason
                .filter(|_| suitability != Suitability::Unknown && runner.is_some())
                .unwrap_or_else(|| rules::REFUSED.into()),
            13.,
            p.danger,
        ));
        rules::target_title(facts.name, target(s, restore))
            .unwrap_or_else(|| rules::bring_back_title(facts.name))
    } else {
        let (heading, lines) = rules::COMES_BACK;
        body = body
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .px(14.)
                    .py(S10)
                    .gap(S4)
                    .radius(8.)
                    .fill(p.sheet_2)
                    .child(
                        text(heading)
                            .font(TextStyle::new(13., MEDIUM).lh(13. * LINE_HEIGHT))
                            .color(p.ink)
                            .wrap_anywhere(),
                    )
                    .children(lines.iter().map(|line| words(*line, 13., p.ink).pl(S12))),
            )
            .child(words(rules::PROJECT_MEMORIES, 13., p.ink_2))
            .children(
                restore
                    .targets
                    .as_ref()
                    .and(target_reason)
                    .map(|line| words(line, 13., p.ink_2)),
            );
        let label = if matches!(restore.start, RestoreStart::Unanswered(_)) {
            body = body.child(words(rules::RESTORE_UNCONFIRMED, BODY.size, p.ink_2));
            rules::TRY_AGAIN.into()
        } else {
            if let Some(error) = &restore.error {
                body = with_error_note(s, body, &mut footer, error, facts);
            }
            rules::bring_back_button(facts.name)
        };
        footer.actions.push(button(
            s,
            START,
            &label,
            Weight::Primary,
            can_start(s, restore),
            start,
        ));
        rules::bring_back_title(facts.name)
    };
    let subtitle = if is_old {
        rules::file_from(when)
    } else {
        rules::archive_age(Some(when), facts.source_computer)
    };
    frame(s, title, Some(subtitle), agent, body, footer)
}

/// A step of bringing the Fonso back, after the mark that says how it stands:
/// done, going on or failed.
fn step(line: El, mark: &'static rune::Icon, mark_ink: Color) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(icon(mark, 13., mark_ink).a11y_hidden())
        .child(line.grow(1.))
}

fn progress(s: &InWindow, track: &Track, facts: &Facts<'_>, file: &str) -> (String, El, Foot) {
    let words_now = track.progress.words(facts);
    let p = &s.palette;
    let failure = matches!(track.progress.phase(), Phase::Failed { .. });
    let mut steps = col().w_full().min_w(0.).gap(S8);
    let mut last = None;
    for stage in &track.earlier {
        let mut earlier = Progress::new(
            Kind::Restore,
            track.progress.cut_id.clone(),
            track.progress.agent_id.clone(),
        );
        earlier.apply_status(Status {
            cut_id: earlier.cut_id.clone(),
            agent_id: earlier.agent_id.clone(),
            state: stage.clone(),
            kept_chat_copy: false,
        });
        if let Some(line) = earlier.words(facts).line
            && words_now.line.as_ref() != Some(&line)
            && last.as_ref() != Some(&line)
        {
            last = Some(line.clone());
            steps = steps.child(step(words(line, 13., p.ink), &icons::CHECK, p.ok));
        }
    }
    let any = last.is_some() || words_now.line.is_some();
    if let Some(line) = words_now.line {
        let (mark, mark_ink, ink) = if failure {
            (&icons::X, p.danger, p.danger)
        } else {
            (&icons::CIRCLE_DASHED, p.ink_2, p.ink)
        };
        let line = words(line, 13., ink).role("status");
        steps = steps.child(step(line, mark, mark_ink));
    }
    let mut body = body().children(any.then_some(steps));
    if let Some(note) = words_now.note {
        body = body.child(words(note, 13., p.ink_2));
    }
    let mut foot = foot(
        s,
        if track.progress.phase() == Phase::Done {
            rules::DONE
        } else {
            rules::CLOSE
        },
    );
    if track.progress.stage().is_some() && track.progress.offers_cancel() {
        let file = file.to_owned();
        let cut = track.progress.cut_id.clone();
        foot.actions.insert(
            0,
            button(
                s,
                CANCEL,
                rules::CANCEL,
                Weight::Plain,
                track.can_cancel(),
                move |s, tx| cancel(s, tx, &file, &cut),
            ),
        );
    }
    foot.note = words_now.close_note.map(str::to_owned);
    if let crate::source::archive::Cancel::Failed(error) = &track.cancel
        && matches!(track.progress.phase(), Phase::Working | Phase::Cancelling)
    {
        body = with_error_note(s, body, &mut foot, error, facts);
    }
    (words_now.title, body, foot)
}

fn import_frame(s: &App, import: &Import) -> Frame {
    let mut body = body();
    let mut foot = foot(s, rules::CANCEL);
    match &import.state {
        ImportState::Ready { candidate, error } => {
            body = body.child(fact(s, rules::FILE, sizes::size(candidate.size())));
            if error.is_some() {
                body = body.child(words(rules::REFUSED, 13., s.palette.danger));
            }
            foot.actions.push(button(
                s,
                OPEN,
                if error.is_some() {
                    rules::TRY_AGAIN
                } else {
                    rules::OPEN_FILE
                },
                Weight::Primary,
                true,
                open_file,
            ));
        }
        ImportState::Unreadable => {
            body = body.child(words(rules::COPY_FAILED, 13., s.palette.danger))
        }
        ImportState::Reading | ImportState::Uploading | ImportState::Imported(_) => {
            foot.actions.push(button(
                s,
                OPEN,
                rules::OPEN_FILE,
                Weight::Preparing,
                false,
                open_file,
            ));
        }
    }
    frame(
        s,
        rules::LOCKED_TITLE.into(),
        Some(import.name.clone()),
        None,
        body,
        foot,
    )
}
