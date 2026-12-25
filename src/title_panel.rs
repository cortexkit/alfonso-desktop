//! Shared window layer and focus handling for title-bar panels.

use rune::{Cx, El, Tx, col, el};

use crate::{approvals_panel, notices_panel, palette::Palette, state::App};

#[derive(Default)]
pub struct Focus {
    previous: Option<String>,
}

impl Focus {
    pub fn capture(tx: &Tx) -> Self {
        Self {
            previous: tx.focused().map(str::to_owned),
        }
    }

    pub fn restore(self, tx: &mut Tx) {
        tx.instant();
        if let Some(previous) = self.previous {
            crate::ui::focus(tx, previous);
        } else {
            tx.blur();
        }
    }
}

pub fn size(cx: &Cx<App>) -> Option<[f32; 2]> {
    cx.layout_size("kit-root")
}

pub fn surface(
    p: &Palette,
    key: &'static str,
    title: &'static str,
    left: f32,
    width: f32,
    max_height: f32,
) -> El {
    let panel = col()
        .key(key)
        .role("dialog")
        .label(title)
        .absolute(left, crate::shell::TITLE_BAR + 4.)
        .w(width)
        .max_h(max_height)
        .instant_changes()
        .focusable(true)
        .tab_index(-1)
        .autofocus()
        .no_focus_ring()
        .preserve_focus_on_press(true);
    crate::ui::floating(panel, p, 12.)
}

pub fn outside(
    cx: &Cx<App>,
    layer: &mut Vec<El>,
    key: &str,
    [width, height]: [f32; 2],
    close: fn(&mut App, &mut Tx),
) {
    // Both title-bar toggles must still take a press. An outside press on
    // anything else only closes; it isn't replayed against the pane below.
    let mut buttons: Vec<_> = [notices_panel::TRIGGER, approvals_panel::TRIGGER]
        .into_iter()
        .filter_map(|trigger| cx.layout(trigger))
        .collect();
    buttons.sort_by(|left, right| left[0].total_cmp(&right[0]));
    // The buttons share a height and are centred on the same band.
    let [_, top, _, high] = buttons.first().copied().unwrap_or_default();
    let mut boxes = vec![
        [0., 0., width, top],
        [0., top + high, width, (height - top - high).max(0.)],
    ];
    let mut next = 0.;
    for [x, _, w, _] in buttons {
        boxes.push([next, top, (x - next).max(0.), high]);
        next = x + w;
    }
    boxes.push([next, top, (width - next).max(0.), high]);
    for (at, [left, top, w, h]) in boxes.into_iter().enumerate() {
        layer.push(
            el().key(format!("{key}-outside-{at}"))
                .absolute(left, top)
                .size(w, h)
                .role("none")
                .instant_changes()
                // It only closes the panel, so it keeps the arrow, not the
                // hand the window gives whatever takes a press.
                .cursor(rune::Cursor::Default)
                .preserve_focus_on_press(true)
                .on_press(close)
                .on_secondary_press(move |s: &mut App, _, tx| close(s, tx))
                .press_on_down(),
        );
    }
}
