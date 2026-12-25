//! The text, memories, and entries read from a session's context.

use alfonso_core::context_parts::{Block, Entry, EntryBody, Memory, Param, size};
use rune::{El, SurfaceFit, col, el, row};

use super::{control, markdown, mono, words};
use crate::state::InWindow;
use crate::ui::scale::{S2, S6, S8, S10, S12};
use crate::{
    state::App,
    ui::{REGULAR, SEMIBOLD},
};

pub(super) fn block(s: &InWindow, block: &Block, width: f32) -> El {
    match block {
        Block::Text {
            caption: title,
            text,
        } => col()
            .gap(S8)
            .children(title.as_ref().map(|title| caption(title, s)))
            .child(markdown(s, text)),
        Block::Memories {
            caption: title,
            rows,
        } => col()
            .gap(S8)
            .children(title.as_ref().map(|title| caption(title, s)))
            .child(col().children(rows.iter().map(|memory| memory_row(s, memory, width)))),
        Block::Image {
            caption: text,
            mime,
            bytes,
        } => {
            let picture = s.creatures.picture(bytes.clone());
            let ready = picture
                .as_ref()
                .is_some_and(|image| s.picture_decodes.ready_in(image, s.id()));
            // Its words below say it can't be shown; the reason is logged.
            if ready && let Some(image) = &picture {
                crate::pictures::failed(&s.picture_decodes, image, Some(bytes), "a memory image");
            }
            // Use the decoded dimensions so the scroll holds the whole image.
            let image = picture
                .as_ref()
                .filter(|_| ready)
                .and_then(|image| image.size().map(|size| (image, size)));
            let shown = if let Some((image, [w, h])) = image {
                let factor = (width / w as f32).clamp(0., 1.);
                el().key("context-part-image")
                    .size(w as f32 * factor, h as f32 * factor)
                    .role("img")
                    .label("Memory image")
                    .pixels_fit(image.pixels(), SurfaceFit::Fit)
            } else if picture.is_some() && !ready {
                // Its header gives the size before it has decoded, so the words
                // below it are in their place from the first draw.
                alfonso_core::attachments::pixel_size(bytes).map_or_else(
                    || el().size(0., 0.),
                    |(w, h)| {
                        let factor = (width / w.max(1) as f32).clamp(0., 1.);
                        el().size(w as f32 * factor, h as f32 * factor)
                    },
                )
            } else {
                words(
                    format!("This image’s type, {mime}, can’t be shown here."),
                    12.,
                    REGULAR,
                    s.palette.ink_3,
                )
                .wrap()
            };
            col()
                .gap(S8)
                .child(caption("Memory image", s))
                .child(shown)
                .child(markdown(s, text))
        }
    }
}

fn memory_row(s: &InWindow, memory: &Memory, width: f32) -> El {
    let p = &s.palette;
    let label = match (&memory.category, &memory.source) {
        (Some(category), Some(source)) => format!("{category} · {source}"),
        (a, b) => a.as_ref().or(b.as_ref()).cloned().unwrap_or_default(),
    };
    col()
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .py(S6)
                .child(
                    words(label.replace('_', " "), 10.5, SEMIBOLD, p.ink_3)
                        .w((width * 0.24).clamp(0., 130.))
                        .pt(S2)
                        .wrap_anywhere(),
                )
                .child(el().grow(1.).min_w(0.).child(markdown(s, &memory.text)))
                .children(
                    size(memory.tokens).map(|n| words(n, 12., REGULAR, p.ink_3).pt(S2).nowrap()),
                ),
        )
        .child(el().w_full().h(1.).fill(p.rule))
}

pub(super) fn entry(s: &InWindow, entry: &Entry, schema_open: bool, width: f32) -> El {
    let window = s.id();
    let p = &s.palette;
    let name = match entry.body {
        EntryBody::Tool(_) => mono(&entry.name, 15., SEMIBOLD, p.ink),
        EntryBody::Text(_) => words(&entry.name, 15., SEMIBOLD, p.ink),
    };
    let header = row()
        .min_w(0.)
        .gap(S10)
        .center_y()
        .child(name.min_w(0.).shrink().wrap_anywhere())
        .children(
            size(entry.tokens)
                .map(|n| words(format!("{n} tokens"), 12., REGULAR, p.ink_3).nowrap()),
        );
    let body = col().w_full().min_w(0.).gap(S12).child(header);
    match &entry.body {
        EntryBody::Text(value) => body.child(markdown(s, value)),
        EntryBody::Tool(tool) => body
            .children(tool.provider.as_ref().map(|provider| {
                words(format!("from {provider}"), 12., REGULAR, p.ink_3).wrap_anywhere()
            }))
            .children((!tool.description.is_empty()).then(|| markdown(s, &tool.description)))
            .children((!tool.params.is_empty()).then(|| {
                col()
                    .gap(S8)
                    .child(caption("Parameters", s))
                    .child(table(s, &tool.params, width))
            }))
            .child(
                row().child(
                    control("context-tool-schema", "Schema as sent", s)
                        .expanded(schema_open)
                        .on_press(move |s: &mut App| {
                            if let Some(view) = super::super::active(s, window) {
                                view.schema_open = !view.schema_open;
                            }
                        }),
                ),
            )
            .children(schema_open.then(|| markdown(s, &format!("```json\n{}\n```", tool.schema)))),
    }
}

fn caption(title: &str, s: &App) -> El {
    words(title.to_uppercase(), 10.5, SEMIBOLD, s.palette.ink_3).wrap_anywhere()
}

fn table(s: &InWindow, params: &[Param], width: f32) -> El {
    let p = &s.palette;
    let cell = || col().px(S10).py(S6).min_w(0.);
    let name = (width * 0.28).clamp(0., 170.);
    let kind = (width * 0.31).clamp(0., 190.);
    let head = row()
        .min_w(0.)
        .fill(p.sheet_2)
        .child(
            cell()
                .w(name)
                .child(words("Name", 12., REGULAR, p.ink_2).wrap_anywhere()),
        )
        .child(
            cell()
                .w(kind)
                .child(words("Type", 12., REGULAR, p.ink_2).wrap_anywhere()),
        )
        .child(
            cell()
                .grow(1.)
                .child(words("Description", 12., REGULAR, p.ink_2).wrap_anywhere()),
        );
    col()
        .key("context-part-params")
        .w_full()
        .min_w(0.)
        .radius(8.)
        .border(1., p.rule)
        .border_layout()
        .child(head)
        .children(params.iter().map(|param| {
            col().child(el().w_full().h(1.).fill(p.rule)).child(
                row()
                    .min_w(0.)
                    .child(
                        cell()
                            .w(name)
                            .child(mono(&param.name, 12., REGULAR, p.ink).wrap_anywhere())
                            .children(
                                param.required.then(|| {
                                    words("required", 11., REGULAR, p.warn).wrap_anywhere()
                                }),
                            ),
                    )
                    .child(
                        cell()
                            .w(kind)
                            .child(mono(&param.kind, 12., REGULAR, p.ink_2).wrap_anywhere()),
                    )
                    .child(cell().grow(1.).child(if param.description.is_empty() {
                        words("–", 12., REGULAR, p.ink_3)
                    } else {
                        markdown(s, &param.description)
                    })),
            )
        }))
}
