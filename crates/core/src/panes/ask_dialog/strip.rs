//! Which attachments fit in the pinned strip above an ask's conversation.

use std::ops::Range;

const FOLDED_LINES: usize = 3;
pub const EXPANDED_LINES: usize = 6;

#[derive(Debug, PartialEq, Eq)]
pub struct Chips {
    /// Consecutive ranges into the ordered list of file chips.
    pub lines: Vec<Range<usize>>,
    /// When folded, the final line ends with a chip counting these files.
    pub hidden: usize,
}

impl Chips {
    pub fn visible_lines(&self) -> usize {
        self.lines.len().min(EXPANDED_LINES)
    }
}

/// Wrap measured chips in order. With `folded_lines`, show up to that many
/// lines (one to three) and leave room for the measured "+N" on the last one.
/// Without a folded limit, return all the lines so the person can scroll them.
pub fn chips(
    widths: &[f32],
    available: f32,
    gap: f32,
    folded_lines: Option<usize>,
    more_width: impl Fn(usize) -> f32,
) -> Chips {
    let folded_lines = folded_lines.map(|lines| lines.clamp(1, FOLDED_LINES));
    let mut lines = Vec::new();
    let mut start = 0;
    let mut used = 0.;
    let width_of = |at: usize| widths[at].min(available);
    for at in 0..widths.len() {
        let w = width_of(at);
        if at > start && used + gap + w > available {
            if folded_lines == Some(lines.len() + 1) {
                let mut end = at;
                while end > start && used + gap + more_width(widths.len() - end) > available {
                    end -= 1;
                    used -= width_of(end) + gap;
                }
                lines.push(start..end);
                return Chips {
                    lines,
                    hidden: widths.len() - end,
                };
            }
            lines.push(start..at);
            start = at;
            used = 0.;
        }
        used += w + if at > start { gap } else { 0. };
    }
    if start < widths.len() {
        lines.push(start..widths.len());
    }
    Chips { lines, hidden: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirteen_files_wrap_to_two_lines_with_room_to_spare() {
        let layout = chips(&[144.; 13], 1160., 8., Some(3), |_| 32.);
        assert_eq!(layout.lines, [0..7, 7..13]);
        assert_eq!(layout.hidden, 0);
    }

    #[test]
    fn exact_three_lines_need_no_count_but_a_fourth_reserves_space_on_the_third() {
        let folded = |count| chips(&vec![100.; count], 208., 8., Some(3), |_| 32.);
        assert_eq!(folded(6).hidden, 0);
        assert_eq!(folded(7).lines, [0..2, 2..4, 4..5]);
        assert_eq!(folded(7).hidden, 2);
    }

    #[test]
    fn a_short_viewport_reserves_its_last_available_line_for_the_count() {
        let layout = chips(&[100.; 7], 208., 8., Some(2), |_| 32.);
        assert_eq!(layout.lines, [0..2, 2..3]);
        assert_eq!(layout.hidden, 4);
    }

    #[test]
    fn expansion_shows_every_file_in_order_but_only_six_lines_at_once() {
        let layout = chips(&[100.; 13], 208., 8., None, |_| unreachable!());
        assert_eq!(
            layout.lines,
            [0..2, 2..4, 4..6, 6..8, 8..10, 10..12, 12..13]
        );
        assert_eq!(layout.visible_lines(), 6);
        assert_eq!(layout.hidden, 0);
    }
}
