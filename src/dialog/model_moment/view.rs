//! Draw the library’s decision without supplying any of its wording.

use model_change::{Around, ButtonId, Filling, LineKind, Names, Of, Where};
use rune::{El, Tx, col, el, row as horizontal, text};
use sentences::Piece;

use super::{Choice, For, facts, next_model, press, to_wire};
use crate::dialog::{BODY_TAB, Foot, Frame, Ground, Head, Weight};
use crate::source::quick_sessions::{area, deletes::Asked, models};
use crate::source::reach::ChatDestination;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size};
use crate::ui::scale::{BODY, S8, S10, S12, S16, TEXT};

impl Names for App {
    fn name(&self, of: Of, id: &str) -> Option<String> {
        match of {
            Of::Fonso => self.agent(id).map(|agent| agent.name.clone()),
            Of::Computer => self.data.known_computer_name(id),
            Of::Model => self
                .data
                .model_names
                .get(id)
                .and_then(Option::as_ref)
                .map(|name| name.name.clone()),
            _ => None,
        }
    }
}

pub(super) fn around<'a>(s: &'a App, paired: Option<&str>) -> Around<'a> {
    let on = paired.map_or(Where::Here, |id| {
        Where::On(
            s.data
                .known_computer_name(id)
                .and_then(|name| Filling::name(&name, Of::Computer, Some(id)))
                .unwrap_or_else(|| Filling::unnamed("the paired computer", "the paired computer")),
        )
    });
    Around { on, names: s }
}

fn words(s: &App, line: &model_change::Shown) -> String {
    let mut line = line.clone();
    for piece in &mut line.pieces {
        match piece {
            Piece::Time { at, .. } => {
                if let Some(time) = chrono::DateTime::from_timestamp_millis(*at) {
                    *piece =
                        Piece::Words(time.with_timezone(&s.zone()).format("%H:%M").to_string());
                }
            }
            Piece::Money { nanos, currency } => {
                let cents = *nanos / 10_000_000;
                let amount = format!("{}.{:02}", cents / 100, cents % 100);
                *piece = Piece::Words(if currency == "USD" {
                    format!("${amount}")
                } else {
                    format!("{currency} {amount}")
                });
            }
            _ => {}
        }
    }
    sentences::text(&line)
}

pub(crate) fn draw(s: &InWindow, tile: Option<El>) -> Option<Frame> {
    let choice = s.window().model_moment.as_ref()?;
    let sheet = choice.sheet.as_ref()?;
    Some(frame(s, sheet, Some(choice), tile))
}

pub(crate) fn pending_frame(s: &InWindow) -> Frame {
    let tile = s
        .window()
        .model_moment
        .as_ref()
        .and_then(|c| match (&c.target, &c.facts.about) {
            (For::Fonso { agent, .. }, model_change::About::Fonso(_)) => s
                .agent(agent)
                .map(|agent| crate::ui::avatar(s, agent, 32.).a11y_hidden()),
            _ => None,
        });
    draw(s, tile).unwrap_or_else(|| {
        let title = "Model change";
        Frame {
            width: 520.,
            label: title.into(),
            ground: Ground::Flat(s.palette.sheet),
            focus_surface: true,
            scroll: true,
            head: Head::new(s, title),
            body: el(),
            foot: Foot::new([]),
        }
    })
}

fn frame(
    s: &InWindow,
    sheet: &model_change::Sheet,
    choice: Option<&Choice>,
    tile: Option<El>,
) -> Frame {
    let p = &s.palette;
    let title = words(s, &sheet.title);
    let mut head = Head::new(s, title.clone());
    head.tile = tile;
    head.subtitle = choice.map(|choice| words(s, &choice.facts.current.full));
    let paragraph =
        |line: String, style, ink| text(line).font(style).color(ink).min_w(0.).wrap_anywhere();
    let mut body = col().w_full().min_w(0.).padding(S16).gap(S10);
    let unread = sheet
        .buttons
        .iter()
        .any(|button| button.id == ButtonId::TryAgain);
    for line in &sheet.lines {
        let warning = matches!(line.kind, LineKind::Problem | LineKind::Holds);
        let ink = if warning && !unread {
            p.page_warning
        } else {
            p.ink
        };
        let line = paragraph(words(s, &line.says), BODY, ink).shrink();
        body = if sheet.lines.len() == 1 && unread {
            body.child(line)
        } else {
            body.child(
                horizontal()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(text("•").font(BODY).color(ink).a11y_hidden())
                    .child(line),
            )
        };
    }
    body = body.child(el().w_full().h(1.).fill(p.rule));
    let mut foot = Foot::new([]);
    foot.cancel = sheet
        .buttons
        .iter()
        .any(|button| button.id == ButtonId::Cancel);
    let buttons = sheet
        .buttons
        .iter()
        .filter(|button| button.id != ButtonId::TryAgain)
        .chain(
            sheet
                .buttons
                .iter()
                .filter(|button| button.id == ButtonId::TryAgain),
        );
    for button in buttons {
        let id = button.id;
        let key = format!("model-time-{}", id.as_str());
        let control = key.clone();
        let label = words(s, &button.title);
        let notes: Vec<_> = button.below.iter().map(|line| words(s, line)).collect();
        let weight = if matches!(id, ButtonId::Now | ButtonId::Change) {
            Weight::Primary
        } else {
            Weight::Plain
        };
        let stamp = choice.map(|choice| (choice.id, choice.version));
        let on_press = move |s: &mut App, tx: &mut Tx| {
            if let Some((opening, version)) = stamp {
                press(s, opening, version, id, &control, tx);
            }
        };
        if matches!(id, ButtonId::Cancel | ButtonId::Close) && notes.is_empty() {
            let key = if id == ButtonId::Cancel {
                "model-time-cancel"
            } else {
                "model-time-close"
            };
            foot.actions.push(
                crate::dialog::foot_action(s, key, &label, weight).bind(|el| {
                    el.focusable(true)
                        .tab_index(BODY_TAB)
                        .press_on_return()
                        .on_press(on_press)
                }),
            );
        } else {
            let button = action::button(p, &label, weight, Size::Form, true)
                .key(key)
                .description(notes.join(" "))
                .w(190.)
                .min_w(0.)
                .shrink()
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(on_press);
            body = body.child(
                horizontal()
                    .w_full()
                    .min_w(0.)
                    .gap(S12)
                    .center_y()
                    .child(button)
                    .child(
                        col()
                            .min_w(0.)
                            .grow(1.)
                            .shrink()
                            .gap(S8)
                            .a11y_hidden()
                            .children(notes.into_iter().map(|note| paragraph(note, TEXT, p.ink_2))),
                    ),
            );
        }
    }
    Frame {
        width: 520.,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

pub(crate) fn fonso_row(s: &InWindow, agent: &str) -> Option<El> {
    // Only this Fonso's entry: every chat asks here, and details of another
    // one must not build them all again.
    let details = crate::shown::ShownBy::of(&s.data.details, agent);
    let (runner, _) = super::names::hosted(details, agent)?;
    pending_row(
        s,
        For::Fonso {
            agent: agent.into(),
            destination: ChatDestination::of(&s.data, agent),
            runner: runner.clone(),
            picker: String::new(),
        },
    )
}

pub(crate) fn quick_row(s: &InWindow) -> Option<El> {
    let visit = area::visit(s, s.id())?;
    let link = models::link(s, &visit.shown)?;
    let asked = Asked::visit(visit.shown.clone(), visit.at());
    pending_row(s, For::Quick { asked, link })
}

fn pending_row(s: &InWindow, target: For) -> Option<El> {
    let key = target.key()?;
    let now = s.data.chat_now(&key)?;
    let change = now.model_change.as_ref()?;
    let picked = next_model(now.model.as_ref()?);
    let current = to_wire(change.running.clone());
    if let For::Fonso { agent, .. } = &target
        && !super::fonso_entry_agrees(s, agent, &key, &current)
    {
        return None;
    }
    let facts = facts(
        s,
        Some(&key),
        target.about(s),
        &current,
        &picked,
        &model_change::Pays::Unknown,
    );
    let row = model_change::row(Some(change), &facts, &around(s, target.paired()))?;
    let line = words(s, &row.text);
    let color = if row.problem {
        s.palette.page_warning
    } else {
        s.palette.ink_2
    };
    let line = horizontal()
        .key("chat-model-moment")
        .w_full()
        .min_w(0.)
        .px(S8)
        .child(
            text(line.clone())
                .font(TEXT)
                .color(color)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        );
    if matches!(facts.turn, model_change::Turn::None) || target.current(s, s.id()).is_none() {
        return Some(line.role("note").label(words(s, &row.text)));
    }
    let change = change.clone();
    Some(
        line.role("button")
            .label(words(s, &row.text))
            .focusable(true)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .press_on_return()
            .cursor(rune::Cursor::Pointer)
            .hover(s.palette.sheet_3)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                super::open_pending(s, target.clone(), &change, &picked, tx)
            }),
    )
}
