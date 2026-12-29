//! These lines describe the edit. They are never a source of approval text
//! or links, even when a command description looks like Markdown.

use super::*;
use alfonso_core::wire::settings::authors::Writers;
use sentences::Language;

const FACE: f32 = 24.;

pub(super) fn draw(s: &App, writers: &Writers) -> (El, String) {
    let p = &s.palette;
    let report = rules::writers::lines(writers, Language::English, |id| {
        let name = &s.model.agent(id)?.name;
        if name.trim().is_empty() || !name.chars().all(alfonso_core::visible_text::shows) {
            return None;
        }
        let unique = !s.model.agents.iter().any(|a| a.id != id && a.name == *name);
        Some((name.clone(), unique))
    });
    let mut body = col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .px(S8)
        .py(S6)
        .radius(scale::RADIUS_CARD)
        .fill(p.ask_wash);
    let mut spoken = Vec::new();
    for author in report.authors {
        let agent = author.agent.as_deref().and_then(|id| s.model.agent(id));
        let mut line = author.text;
        if author.show_id
            && let Some(id) = author.agent.as_deref()
        {
            line.push_str(" · ");
            line.push_str(&alfonso_core::visible_text::confirmation(id));
        }
        spoken.push(line.clone());
        let mut said = text(line)
            .font(scale::BODY)
            .color(p.ink)
            .min_w(0.)
            .wrap_anywhere();
        if let Some(name) = author.name {
            said = said.spans(vec![rune::Span::new(name.start, name.end).weight(SEMIBOLD)]);
        }
        let mut lines = col().grow(1.).shrink().min_w(0.).gap(S2).child(said);
        if let Some(quote) = author.quote {
            spoken.push(quote.clone());
            lines = lines.child(
                text(quote)
                    .font(scale::TEXT)
                    .color(p.ink_2)
                    .min_w(0.)
                    .wrap_anywhere(),
            );
        }
        body = body.child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .items_start()
                .children(agent.map(|a| crate::ui::avatar(s, a, FACE).a11y_hidden()))
                .child(lines),
        );
    }
    if let Some(others) = report.others {
        spoken.push(others.clone());
        body = body.child(
            text(others)
                .font(scale::BODY)
                .color(p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        );
    }
    (body, spoken.join(" "))
}
