//! A schedule setting's control, on one row in the setting's control
//! column: a picker of Off, Every day, Every week and Custom, and beside it
//! what the choice adds. Every day adds a time field, Every week a day
//! picker and the time field, and Custom the cron text itself, with a line
//! under it saying what the five fields are. What the control drafts, and
//! when, is core's [`schedule::Control`].

use alfonso_core::panes::settings::schedule::{self, Choice, Control};

use super::*;

/// The time field's width: "HH:MM" and the caret, in the box's padding.
const TIME_WIDTH: f32 = 72.;
/// The narrowest the custom text's box draws, so a short expression still
/// reads as a field to type a schedule in.
const CUSTOM_MIN: f32 = 140.;

pub(in crate::panes::settings) fn day_key(pane: u64, path: &str) -> String {
    format!("settings-schedule-day-{pane}-{path}")
}

pub(in crate::panes::settings) fn time_key(pane: u64, path: &str) -> String {
    format!("settings-schedule-time-{pane}-{path}")
}

pub(in crate::panes::settings) fn text_key(pane: u64, path: &str) -> String {
    format!("settings-schedule-text-{pane}-{path}")
}

impl View<'_> {
    pub(super) fn schedule_control(
        &self,
        path: &str,
        title: &str,
        value: Option<&Value>,
        keys: impl Fn(&mut App, &rune::KeyEvent, &mut Tx) -> bool + Clone + 'static,
    ) -> El {
        let s = self.s;
        let p = &s.palette;
        let pane = self.pane;
        let window = self.window;
        let target = self.target(path);
        let control = s
            .data
            .settings
            .drafts
            .get(self.key)
            .and_then(|draft| draft.schedule(path))
            .cloned()
            .unwrap_or_else(|| Control::of(value.and_then(Value::as_str).unwrap_or_default()));
        let invalid = self.issue(path).is_some();
        let picked = control.choice;

        let anchor = control_key(pane, path);
        let pressed = target.clone();
        let picker = activate_with(
            dropdown(picked.name(), p).label(title),
            anchor.clone(),
            move |s, tx| {
                let items = Choice::ALL
                    .into_iter()
                    .map(|choice| {
                        let target = pressed.clone();
                        Item::action(choice.name(), move |s, _| {
                            change(s, window, &target, |now| now.choose(choice));
                        })
                    })
                    .collect();
                Opened::new(anchor.clone(), "Choices", items)
                    .checked(Choice::ALL.iter().position(|choice| *choice == picked))
                    .highlight_checked()
                    .show(s, tx);
            },
            keys.clone(),
        );

        let day = (picked == Choice::Weekly).then(|| {
            let anchor = day_key(pane, path);
            let pressed = target.clone();
            let shown = control.day % 7;
            activate_with(
                dropdown(schedule::day_name(shown), p)
                    .label(format!("{title}, {}", words::SCHEDULE_DAY)),
                anchor.clone(),
                move |s, tx| {
                    let items = schedule::WEEK
                        .into_iter()
                        .map(|day| {
                            let target = pressed.clone();
                            Item::action(schedule::day_name(day), move |s, _| {
                                change(s, window, &target, |now| Control { day, ..now });
                            })
                        })
                        .collect();
                    Opened::new(anchor.clone(), "Choices", items)
                        .checked(schedule::WEEK.iter().position(|day| *day == shown))
                        .highlight_checked()
                        .show(s, tx);
                },
                keys.clone(),
            )
        });

        let time = matches!(picked, Choice::Daily | Choice::Weekly).then(|| {
            let name = time_key(pane, path);
            let typed = name.clone();
            let typing = target.clone();
            editor::Input {
                name,
                label: format!("{title}, {}", words::SCHEDULE_AT),
                text: control.time.clone(),
                invalid,
            }
            .boxed(
                s,
                pane,
                TIME_WIDTH,
                "HH:MM",
                false,
                move |s, text| {
                    // The field takes digits and the colon only; anything
                    // else typed or pasted into it is left out.
                    let time = editor::keep_only(s, &typed, |c| c.is_ascii_digit() || c == ':')
                        .unwrap_or(text);
                    change(s, window, &typing, |now| Control { time, ..now });
                },
                keys.clone(),
            )
        });

        let custom = (picked == Choice::Custom).then(|| {
            let typing = target.clone();
            editor::Input {
                name: text_key(pane, path),
                label: format!("{title}, {}", words::SCHEDULE_CUSTOM),
                text: control.custom.clone(),
                invalid,
            }
            .boxed(
                s,
                pane,
                text_width(&control.custom, self.text_room(false)).max(CUSTOM_MIN),
                "",
                false,
                move |s, custom| {
                    change(s, window, &typing, |now| Control { custom, ..now });
                },
                keys,
            )
        });

        let pieces = row()
            .min_w(0.)
            .shrink()
            .gap(S6)
            .center_y()
            .child(picker)
            .children(day)
            .children(time)
            .children(custom);
        if picked != Choice::Custom {
            return pieces;
        }
        col()
            .min_w(0.)
            .shrink()
            .gap(S4)
            .child(pieces)
            .child(secondary(words::SCHEDULE_HELP, p).max_w(320.))
    }
}

/// Changes the schedule control drawn as `target`, as it stands in the
/// draft now, by `edit`, for a press or a keystroke in `window`. A change
/// that leaves the control as it was drafts nothing: picking the choice
/// already shown is no edit.
fn change(s: &mut App, window: WindowId, target: &Bound, edit: impl FnOnce(Control) -> Control) {
    act(s, window, target, |forms| {
        let now = forms
            .draft()
            .schedule(target.path())
            .cloned()
            .unwrap_or_else(|| {
                Control::of(
                    forms
                        .preview(target.path())
                        .as_ref()
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                )
            });
        let next = edit(now.clone());
        next != now && forms.type_schedule(target.path(), next)
    });
}
