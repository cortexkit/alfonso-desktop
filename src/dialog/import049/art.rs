//! The pictures of the new Alfonsos' avatars, drawn off the window's thread
//! at the sizes the sheet shows them: a project page's cards and the
//! review's and the run's rows. A creature appears once drawn; a plain
//! space holds its place until then. The hire form picks and draws its new
//! Alfonso's avatar with these too, and offers the same Another avatar.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

use alfonso_core::panes::details_dialog::{GENOME_BYTES, avatar_os_bytes};
use alfonso_core::panes::import049 as rules;
use alfonso_core::wire::agent_details::Avatar;
use alfonso_core::wire::import_run::NewAvatar;
use rune::{Cursor, El, Image, ImageCache, Tx, Waker, el, row};

use crate::creatures::{AVATAR_KINDS, PickerSize, picker_picture};
use crate::dialog::{BODY_TAB, words};
use crate::state::App;
use crate::ui::MEDIUM;
use crate::ui::scale::{CONTROL_LARGE, LABEL, RADIUS_CONTROL, S10};

/// Another avatar draws from the same types as the picker. They share a
/// genome layout, so the person can change type without losing the colours.
/// A test passes `seed` to get the same creature each time.
pub(in crate::dialog) fn random(seed: Option<u8>) -> Option<NewAvatar> {
    let mut pick = [0u8];
    match seed {
        Some(seed) => pick[0] = seed,
        None => {
            if let Err(why) = avatar_os_bytes(&mut pick) {
                alfonso_core::log_line!("random avatar bytes were not available: {why}");
                return None;
            }
        }
    }
    let kind = AVATAR_KINDS.get(usize::from(pick[0]).checked_rem(AVATAR_KINDS.len())?)?;
    let mut genome = vec![0; GENOME_BYTES];
    match seed {
        Some(seed) => genome.fill(seed),
        None => {
            if let Err(why) = avatar_os_bytes(&mut genome) {
                alfonso_core::log_line!("random avatar bytes were not available: {why}");
                return None;
            }
        }
    }
    Some(NewAvatar {
        kind: kind.wire.into(),
        genome: genome.into(),
        version: Some(kind.current_version),
    })
}

/// The avatar a picture is drawn from.
fn as_avatar(new: &NewAvatar) -> Option<Avatar> {
    Some(Avatar {
        wire: new.kind.clone(),
        version: new.version?,
        genome: Arc::clone(&new.genome),
    })
}

/// A new avatar and the size it is drawn at.
pub(in crate::dialog) type Picture = (NewAvatar, PickerSize);
/// A picture and its image, none when it couldn't be drawn.
pub(in crate::dialog) type Tile = (Picture, Option<Image>);

/// The pictures wanted and those drawn so far.
#[derive(Default)]
pub(in crate::dialog) struct Art {
    wanted: Vec<Picture>,
    scale: f32,
    ready: Vec<Tile>,
    pending: Option<Pending>,
}

struct Pending {
    cancelled: Arc<AtomicBool>,
    inbox: mpsc::Receiver<Tile>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn render((new, size): Picture, scale: f32, cache: &ImageCache) -> Tile {
    let image = as_avatar(&new).and_then(|one| {
        picker_picture(&one, size, scale, cache)
            .map_err(|why| alfonso_core::log_line!("import avatar {}: {why}", one.wire))
            .ok()
    });
    ((new, size), image)
}

impl Art {
    pub(in crate::dialog) fn matches(&self, wanted: &[Picture], scale: f32) -> bool {
        self.scale == scale && self.wanted == wanted
    }

    /// Draws what `wanted` holds that isn't drawn yet, off the window's
    /// thread, waking the window as each picture is ready.
    pub(in crate::dialog) fn start(
        &mut self,
        wanted: Vec<Picture>,
        scale: f32,
        wake: Option<Waker>,
    ) {
        if self.matches(&wanted, scale) {
            return;
        }
        self.pending = None;
        if self.scale != scale {
            self.ready.clear();
        }
        self.scale = scale;
        self.ready.retain(|(picture, _)| wanted.contains(picture));
        self.wanted = wanted;
        let missing: Vec<_> = self
            .wanted
            .iter()
            .filter(|picture| !self.ready.iter().any(|(held, _)| held == *picture))
            .cloned()
            .collect();
        if missing.is_empty() {
            return;
        }
        let (send, inbox) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.pending = Some(Pending {
            cancelled: Arc::clone(&cancelled),
            inbox,
        });
        std::thread::spawn(move || {
            let cache = ImageCache::new(Arc::new(|| {}));
            for picture in missing {
                if cancelled.load(Ordering::Relaxed)
                    || send.send(render(picture, scale, &cache)).is_err()
                {
                    break;
                }
                if let Some(wake) = &wake {
                    wake();
                }
            }
        });
    }

    /// Draws every picture at once, for a scene, which has no window to
    /// wake and keeps only its first frames.
    pub(in crate::dialog) fn draw_now(&mut self, wanted: Vec<Picture>, scale: f32) {
        let cache = ImageCache::new(Arc::new(|| {}));
        self.pending = None;
        self.scale = scale;
        self.ready = wanted
            .iter()
            .cloned()
            .map(|picture| render(picture, scale, &cache))
            .collect();
        self.wanted = wanted;
    }

    pub(in crate::dialog) fn arrivals(&self) -> Vec<Tile> {
        self.pending
            .as_ref()
            .map_or_else(Vec::new, |job| job.inbox.try_iter().collect())
    }

    pub(in crate::dialog) fn take(&mut self, ready: Vec<Tile>) {
        self.ready.extend(ready);
    }

    /// The picture of `new` at `size`, or a space of that size until drawn.
    pub(in crate::dialog) fn paint(&self, new: Option<&NewAvatar>, size: PickerSize) -> El {
        let side = f32::from(size.points());
        new.and_then(|new| {
            self.ready
                .iter()
                .find(|((held, at), _)| *at == size && held == new)
                .and_then(|(_, image)| image.as_ref())
        })
        .map_or_else(
            || el().size(side, side),
            |image| crate::ui::avatar_picture(image, side),
        )
        .a11y_hidden()
    }
}

/// Another avatar, the button beside a new avatar that draws a new random
/// one in its place: `key` names it, `label` is what a screen reader says
/// of it (the words and whose avatar it changes), and `press` draws the
/// new avatar.
pub(in crate::dialog) fn another_button(
    s: &App,
    key: String,
    label: String,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    small_button(s, key, rules::ANOTHER_AVATAR, label, press)
}

/// Change…, beside Another avatar: opens the creature picker over the new
/// avatar, as an Alfonso's details open it over its own.
pub(in crate::dialog) fn change_button(
    s: &App,
    key: String,
    label: String,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    small_button(s, key, alfonso_core::panes::hire::CHANGE, label, press)
}

/// How much room the two buttons take after what they stand beside, with
/// `gap` before each.
pub(super) fn buttons_width(gap: f32) -> f32 {
    [rules::ANOTHER_AVATAR, alfonso_core::panes::hire::CHANGE]
        .into_iter()
        .map(|shown| gap + width(shown))
        .sum()
}

/// How wide a button around `shown` is.
fn width(shown: &str) -> f32 {
    let (words, _) = rune::text::measure(shown, &[], LABEL, None);
    words.ceil() + 2. * S10 + 2.
}

/// The creature itself, pressed as Change… is; the keyboard reaches the
/// picker by Change….
pub(in crate::dialog) fn creature_button(
    picture: El,
    label: String,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    row()
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .on_press(press)
        .child(picture)
}

fn small_button(
    s: &App,
    key: String,
    shown: &str,
    label: String,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    crate::ui::pressable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(BODY_TAB)
            .cursor(Cursor::Pointer)
            .size(width(shown), CONTROL_LARGE)
            .center()
            .radius(RADIUS_CONTROL)
            .fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
            .hover(p.sheet_3)
            .child(words(shown, 12., MEDIUM, p.ink).nowrap().a11y_hidden()),
        press,
    )
}
