//! The creatures on the start page's two choices. Each is drawn at random
//! once for the run, as New Fonso draws one, and goes along into the form its
//! choice opens, so the Fonso hired looks like the one on the card.

use alfonso_core::panes::start::First;
use alfonso_core::wire::import_run::NewAvatar;
use rune::{El, Waker};

use crate::creatures::PickerSize;
use crate::dialog::import049::art::{self, Art, Picture};

/// The size the import sheet's project cards draw a new creature at.
const SIZE: PickerSize = PickerSize::Tile;

#[derive(Default)]
pub(crate) struct Faces {
    avatars: Option<[Option<NewAvatar>; 2]>,
    art: Art,
}

fn at(which: First) -> usize {
    match which {
        First::Assistant => 0,
        First::Partner => 1,
    }
}

impl Faces {
    pub(crate) fn avatar(&self, which: First) -> Option<&NewAvatar> {
        self.avatars.as_ref()?[at(which)].as_ref()
    }

    fn wanted(&mut self) -> Vec<Picture> {
        self.avatars
            .get_or_insert_with(|| [art::random(None), art::random(None)])
            .iter()
            .flatten()
            .map(|avatar| (avatar.clone(), SIZE))
            .collect()
    }

    /// Takes the pictures drawn since, and starts drawing those still
    /// missing. Returns whether one arrived.
    pub(crate) fn refresh(&mut self, scale: f32, wake: Option<Waker>) -> bool {
        let arrived = self.art.arrivals();
        let changed = !arrived.is_empty();
        self.art.take(arrived);
        let wanted = self.wanted();
        self.art.start(wanted, scale, wake);
        changed
    }

    /// The same two creatures each time, drawn at once, for a picture.
    pub(crate) fn picture(&mut self, scale: f32) {
        self.avatars = Some([art::random(Some(37)), art::random(Some(92))]);
        let wanted = self.wanted();
        self.art.draw_now(wanted, scale);
    }

    /// The creature of `which`, or its room until it is drawn.
    pub(crate) fn paint(&self, which: First) -> El {
        self.art.paint(self.avatar(which), SIZE)
    }
}
