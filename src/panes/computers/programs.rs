use alfonso_core::panes::computers::programs as rules;
use rune::{El, row, text};

use crate::source::harness_programs::paired::{self, Line};
use crate::state::InWindow;
use crate::ui::scale::{COMPUTER_NOTE, COMPUTER_PROGRAM_GAP, S8, S10};

pub(super) fn draw(s: &InWindow, pane: u64, id: &str, computer: &str) -> Option<El> {
    let p = &s.palette;
    let words = |words: String| {
        text(words.clone())
            .font(COMPUTER_NOTE)
            .color(p.ink_2)
            .min_w(0.)
            .shrink()
            .truncate()
            .help(words)
    };
    let value = match paired::line(s, s.id(), pane, id)? {
        Line::Reading => words(rules::READING.into()),
        Line::Update => words(rules::update(computer)),
        Line::Programs(rows) => {
            let items = rules::items(rows, computer);
            if items.is_empty() {
                words(rules::empty(computer))
            } else {
                let count = items.len();
                row().min_w(0.).shrink().gap(COMPUTER_PROGRAM_GAP).children(
                    items.into_iter().enumerate().map(|(index, item)| {
                        let colour = if item.warns { p.page_warning } else { p.ink };
                        let label = if index + 1 == count {
                            item.label
                        } else {
                            format!("{},", item.label)
                        };
                        let face = text(label.clone())
                            .font(COMPUTER_NOTE)
                            .color(colour)
                            .min_w(0.)
                            .shrink()
                            .truncate();
                        face.help(item.tip.unwrap_or(label))
                    }),
                )
            }
        }
    };
    Some(
        row()
            .min_w(0.)
            .shrink()
            .min_h(36.)
            .py(S8)
            .center_y()
            .gap(S10)
            .child(
                text(rules::LABEL)
                    .font(COMPUTER_NOTE)
                    .color(p.ink_3)
                    .w(88.)
                    .nowrap(),
            )
            .child(value),
    )
}
