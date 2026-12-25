use std::rc::Rc;

use alfonso_core::wire::flows::Template;
use rune::{Cursor, El, GrowthSpec, TextEdit, Tx, col, row};

use super::{
    App, Drawn, GUTTER, Palette, REGULAR, SEMIBOLD, caption, code, controls, line, note, rows,
    rules, step_index, viewport,
};
use crate::state::InWindow;
use crate::ui::scale::{RADIUS_CONTROL, S2, S4, S6, S8, S10, S12};

fn list_key(pane: u64) -> String {
    format!("flow-templates-{pane}")
}
fn key(pane: u64, id: &str) -> String {
    format!("flow-template-{pane}-{id}")
}

pub(super) fn list(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let query = &s.window().panes.flows.template_query.text;
    let rows = match rules::templates(&s.data.flows, query) {
        Ok(rows) if rows.is_empty() => {
            let words = if query.trim().is_empty() {
                "No templates."
            } else {
                "No matching templates."
            };
            return col().px(GUTTER).child(note(words, p));
        }
        Ok(rows) => rows,
        Err(rules::Notice::Failed(_)) => {
            return col().px(GUTTER).child(note(
                &rules::templates_unavailable(s.data.display_this_name()),
                p,
            ));
        }
        Err(reason) => return col().px(GUTTER).child(note(reason.words(), p)),
    };
    let rows = Rc::new(rows.into_iter().cloned().collect::<Vec<_>>());
    let keys = rows.clone();
    let picked = s.data.flows.picked_template.clone();
    viewport(pane, list_key(pane)).child(
        col()
            .w_full()
            .px(GUTTER)
            .pb(S12)
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                78.,
                move |_: &App, i| format!("slot-{}", key(pane, &keys[i].name)).into(),
                move |s: &App, i| {
                    col().w_full().pb(S8).child(template_row(
                        pane,
                        &rows[i],
                        picked.as_ref() == Some(&rows[i].name),
                        &s.palette,
                    ))
                },
            )
            .virtual_rows_version((
                crate::shown::Shown::version(&s.data.flows),
                crate::shown::Shown::version(&s.panes.flow_details),
                crate::shown::Shown::version(&s.window().panes.flows),
            )),
    )
}

fn template_row(pane: u64, template: &Template, picked: bool, p: &Palette) -> El {
    let id = template.name.clone();
    let title = template.title.as_deref().unwrap_or(&id);
    let access = rules::template_access(template);
    let count = rules::template_count(template);
    let spoken = [
        Some(title),
        template.purpose.as_deref(),
        access.as_deref(),
        Some(&count),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(". ");
    rows::surface(picked, p)
        .key(key(pane, &id))
        .role("button")
        .label(spoken)
        .focusable(true)
        .focus_selected(picked)
        .cursor(Cursor::Pointer)
        .child(rows::glyph(template.icon.as_deref(), &key(pane, &id), p))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(3.)
                .child(rows::title(title, template.title.is_none(), p))
                .children(
                    template
                        .purpose
                        .as_deref()
                        .map(|words| line(words, 12., REGULAR, p.ink_2).min_w(0.).wrap_anywhere()),
                )
                .children(
                    access
                        .map(|words| line(words, 11., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()),
                ),
        )
        .child(line(count, 11.5, REGULAR, p.ink_3))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if s.data.flows.picked_template.as_deref() != Some(&id) {
                s.data.flows.picked_template = Some(id.clone());
            }
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        })
}

pub(super) fn step(s: &mut App, pane: u64, by: isize, tx: &mut Tx) {
    let Ok(rows) = rules::templates(
        &s.data.flows,
        &s.windows
            .get(tx.window_key())
            .panes
            .flows
            .template_query
            .text,
    ) else {
        return;
    };
    let current = rows
        .iter()
        .position(|row| s.data.flows.picked_template.as_deref() == Some(&row.name));
    if let Some(i) = step_index(rows.len(), current, by) {
        let id = rows[i].name.clone();
        tx.scroll_into_view_in(list_key(pane), format!("slot-{}", key(pane, &id)));
        s.data.flows.picked_template = Some(id);
    }
}

pub(in crate::panes) fn details(s: &InWindow, pane: u64) -> Drawn {
    let held = &s.data.flows;
    let p = &s.palette;
    let template = held.picked_template.as_deref().and_then(|id| {
        rules::templates(held, &s.window().panes.flows.template_query.text)
            .ok()?
            .into_iter()
            .find(|row| row.name == id)
    });
    let body = if let Some(template) = template {
        let (title, small_title) = rules::template_title(held, &template.name);
        let asks = template
            .params
            .iter()
            .filter_map(|param| param.title.as_deref())
            .collect::<Vec<_>>()
            .join(", ");
        let made = template.copies.map_or_else(
            || "Made from it · —".into(),
            |n| format!("Made from it · {n}"),
        );
        let header = col()
            .w_full()
            .min_w(0.)
            .gap(5.)
            .child(caption("Template", p))
            .child(rows::title(title, small_title, p))
            .children((!small_title).then(|| code(&template.name, p)))
            .children(template.purpose.as_deref().map(|words| {
                line(words, 12.5, REGULAR, p.ink_2)
                    .min_w(0.)
                    .wrap_anywhere()
            }))
            .children(rules::template_access(template).map(|who| fact("Who may make one", who, p)))
            .children((!asks.is_empty()).then(|| fact("What it asks for", asks, p)))
            .child(fact("Version", template.version.to_string(), p))
            .child(caption(&made, p).pt(S6));
        let copies = match rules::template_copies(
            held,
            template,
            &s.model,
            super::selection(s, s.id()).clock,
        ) {
            Ok(copies) => {
                let copies = Rc::new(copies);
                let keys = copies.clone();
                col()
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        copies.len(),
                        24.,
                        move |_: &App, i| format!("flow-template-copy-{}", keys[i].id).into(),
                        move |s: &App, i| copy_row(s, &copies[i]),
                    )
                    .virtual_rows_version(crate::shown::Shown::version(&s.data.flows))
            }
            Err(reason) => note(reason.words(), p),
        };
        let id = template.name.clone();
        let show = row()
            .key(format!("flow-template-{pane}-show"))
            .role("button")
            .label("Show its flows")
            .focusable(true)
            .cursor(Cursor::Pointer)
            .px(S10)
            .py(5.)
            .radius(RADIUS_CONTROL)
            .fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
            .child(line("Show its flows", 12.5, SEMIBOLD, p.ink))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let query = rules::show_template_flows(&mut s.data.flows, &id);
                s.windows.get_mut(tx.window_key()).panes.flows.query = TextEdit::new(query);
                if let Some((list, _)) = s
                    .shown_panes(tx.window_key())
                    .into_iter()
                    .find(|(_, kind)| *kind == crate::views::Component::Flows)
                {
                    crate::ui::focus(tx, controls::search_key(list));
                }
            });
        crate::panes::flow_details::scroll_body(
            s,
            pane,
            col()
                .w_full()
                .min_w(0.)
                .px(GUTTER)
                .pt(14.)
                .pb(14.)
                .gap(S6)
                .child(header)
                .child(copies)
                .child(row().pt(S4).child(show)),
        )
    } else {
        // With no template picked the side says how to fill it, under the
        // same caption a picked template has.
        col()
            .w_full()
            .min_w(0.)
            .px(GUTTER)
            .pt(14.)
            .gap(5.)
            .child(caption("Template", p))
            .child(note("Pick a template to see it in full.", p))
    };
    Drawn {
        body,
        recessed: false,
        column: None,
        count: None,
        bare: true,
        trailing: None,
    }
}

fn fact(label: &str, value: String, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .child(line(label, 11.5, REGULAR, p.ink_3).w(96.).wrap())
        .child(
            line(value, 12.5, REGULAR, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

fn copy_row(s: &App, copy: &rules::TemplateCopy) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .py(S2)
        .center_y()
        .justify_between()
        .child(
            row()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .children(rows::avatar(s, copy.avatar.as_deref(), 16.))
                .child(rows::title(&copy.title, copy.small_title, p).shrink()),
        )
        .child(line(&copy.state, 11.5, REGULAR, p.ink_3).wrap())
}
