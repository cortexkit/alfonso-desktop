//! How tall the box the person writes in may grow, in a chat and in a room.
//!
//! The box starts one line tall and grows upward as the person writes. Past
//! a number of lines it stops growing and its words scroll inside it. That
//! number follows the pane: the box may take half the pane's height, so a
//! long message is written in a box large enough to read it in, while the
//! conversation above keeps the other half.

/// The height of one line of the message field, in points. Rune's control kit,
/// which draws the field, sets its type at 13 points on a 17.5 point line.
const LINE: f32 = 17.5;

/// The share of its pane the box may fill.
const SHARE: f32 = 0.5;

/// The lines the box grows to in a pane too short for more, and before the
/// pane's first frame, when its height isn't known.
pub const LEAST: usize = 6;

/// The most lines the box grows to, however tall the pane.
pub const MOST: usize = 24;

/// How many lines the box grows to before its words scroll inside it, in a
/// pane `pane_height` points tall.
pub fn grows_to(pane_height: Option<f32>) -> usize {
    let Some(height) = pane_height.filter(|height| height.is_finite() && *height > 0.) else {
        return LEAST;
    };
    ((height * SHARE / LINE).floor() as usize).clamp(LEAST, MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_grows_to_half_its_pane_within_its_limits() {
        // 600 points: half is 300, which holds 17 lines of 17.5 points.
        assert_eq!(grows_to(Some(600.)), 17);
        // A short pane keeps the least, and a very tall one stops at the most.
        assert_eq!(grows_to(Some(120.)), LEAST);
        assert_eq!(grows_to(Some(4000.)), MOST);
        // Before the first frame, and for a height that says nothing.
        assert_eq!(grows_to(None), LEAST);
        assert_eq!(grows_to(Some(0.)), LEAST);
        assert_eq!(grows_to(Some(f32::NAN)), LEAST);
    }
}
