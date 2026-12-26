//! The creature picker's pictures: the candidate's preview, each type's
//! tile and the earlier candidates, drawn off the window's thread at the
//! sizes the picker shows them. A plain space holds a picture's place until
//! it is drawn.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

use alfonso_core::{panes::details_dialog::AvatarPicker, wire::agent_details::Avatar};
use rune::{El, Image, ImageCache, Waker, el};

use crate::creatures::PickerSize;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::dialog) struct Picture(
    pub(in crate::dialog) Avatar,
    pub(in crate::dialog) PickerSize,
);

/// Every picture the picker shows: the preview, the type tiles and the earlier candidates.
pub(in crate::dialog) fn wanted(picker: &AvatarPicker) -> Vec<Picture> {
    std::iter::once(Picture(picker.candidate().clone(), PickerSize::Preview))
        .chain(
            (0..picker.kinds().len())
                .filter_map(|at| picker.tile(at))
                .map(|one| Picture(one, PickerSize::Tile)),
        )
        .chain(
            picker
                .earlier()
                .iter()
                .cloned()
                .map(|one| Picture(one, PickerSize::Earlier)),
        )
        .collect()
}

pub(in crate::dialog) type Tile = (Picture, Option<Image>);

#[derive(Default)]
pub(in crate::dialog) struct Artwork {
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

impl Artwork {
    pub(in crate::dialog) fn scale(&self) -> f32 {
        self.scale
    }

    pub(in crate::dialog) fn matches(&self, wanted: &[Picture], scale: f32) -> bool {
        self.scale == scale && self.wanted == wanted
    }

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

    pub(in crate::dialog) fn arrivals(&self) -> Vec<Tile> {
        self.pending
            .as_ref()
            .map_or_else(Vec::new, |job| job.inbox.try_iter().collect())
    }

    pub(in crate::dialog) fn take(&mut self, ready: Vec<Tile>) {
        self.ready.extend(ready);
    }

    pub(in crate::dialog) fn has(&self, avatar: &Avatar, size: PickerSize) -> bool {
        self.image(avatar, size).is_some()
    }

    fn image(&self, avatar: &Avatar, size: PickerSize) -> Option<&Image> {
        self.ready
            .iter()
            .find(|(picture, _)| picture.1 == size && &picture.0 == avatar)
            .and_then(|(_, image)| image.as_ref())
    }

    pub(in crate::dialog) fn paint(&self, avatar: &Avatar, size: PickerSize) -> El {
        let side = f32::from(size.points());
        self.image(avatar, size)
            .map_or_else(
                || el().size(side, side),
                |image| crate::ui::avatar_picture(image, side),
            )
            .a11y_hidden()
    }

    #[cfg(test)]
    pub(in crate::dialog) fn raster_size(
        &self,
        avatar: &Avatar,
        size: PickerSize,
    ) -> Option<[u32; 2]> {
        self.image(avatar, size)?.size()
    }

    /// Draws every picture at once at `scale`, for a scene, which has no
    /// window to wake and keeps only its first frames.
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

    /// Named pictures have no window to wake and capture only their first frame.
    pub(in crate::dialog) fn scene(&mut self, wanted: Vec<Picture>) {
        let cache = ImageCache::new(Arc::new(|| {}));
        self.ready = wanted
            .into_iter()
            .map(|picture| render(picture, 2., &cache))
            .collect();
    }

    #[cfg(test)]
    pub(in crate::dialog) fn all_ready(&self) -> bool {
        !self.wanted.is_empty()
            && self.ready.len() == self.wanted.len()
            && self.ready.iter().all(|(_, ready)| ready.is_some())
    }
}

fn render(picture: Picture, scale: f32, cache: &ImageCache) -> Tile {
    let image = crate::creatures::picker_picture(&picture.0, picture.1, scale, cache)
        .map_err(|why| alfonso_core::log_line!("avatar preview of {}: {why}", picture.0.wire))
        .ok();
    (picture, image)
}
