//! The review of installing Linear with two Fonsos ticked, whose
//! permissions count on several of the person's computers: under the list
//! stand the sentence that Install signs and the computers it counts on.
//! The review is the recorded one of the long list of Fonsos; the sentence
//! and the computers' names are made up, and nothing is signed or sent.

use alfonso_core::approval_registration::LocalState;
use alfonso_core::panes::catalog::review::picks;
use alfonso_core::panes::lasting::{Computers, Presented, Said, Sentence, Signs, Who};

use super::linear_list;
use crate::dialog::Dialog;
use crate::panes::catalog::sample_logos;
use crate::shown::Shown;
use crate::state::App;

pub(super) fn setup(s: &mut App, state: Option<LocalState>) {
    show(s);
    if let Some(state) = state {
        crate::source::approval_key::local_setup::scene(s, state);
    } else if let Some(Dialog::CatalogReview(opened)) = s.windows.scene_mut().dialog.as_mut() {
        opened.scene_without_setup();
    }
}

/// The review with the list's first two Fonsos ticked.
pub(crate) fn show(s: &mut App) {
    linear_list(s);
    sample_logos::hold(s);
    let attempts = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
    if let Some(Dialog::CatalogReview(opened)) = s.windows.scene_mut().dialog.as_mut() {
        let list = opened.dialog.reviewed().and_then(|shown| {
            let lists = &shown.assessment().picks;
            lists
                .iter()
                .find(|list| picks::for_fonsos(lists, &list.key))
                .cloned()
        });
        if let Some(list) = list {
            let mut keys = || "scene-key".to_owned();
            let first: Vec<_> = list.options.iter().take(2).collect();
            for option in &first {
                opened
                    .dialog
                    .toggle_pick(&list.key, &option.id, &attempts, &mut keys);
            }
            let names: Vec<&str> = first.iter().map(|option| option.label.as_str()).collect();
            let ids = first.iter().map(|option| option.id.clone()).collect();
            let mut signs = Signs::new([list.key.clone()]);
            let asked = opened.dialog.reviewed().and_then(|shown| {
                signs.choose(&shown.review().review_id.to_string(), shown.picked())
            });
            if let Some(asked) = asked {
                signs.answered(asked, Some(vec![said(&names, ids)]));
            }
            opened.signs = Presented::sample(signs);
        }
    }
    Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts = attempts;
}

fn said(names: &[&str], ids: Vec<String>) -> Said {
    Said {
        sentences: vec![Sentence {
            words: format!("{} may use Linear", names.join(" and ")),
            who: Some(Who::Fonsos(ids)),
            service: Some(sample_logos::LINEAR.into()),
        }],
        computers: Computers {
            names: vec!["studio".into(), "laptop".into()],
            unknown: 0,
            asked: "studio".into(),
        },
        lasts: alfonso_core::permission_words::UNTIL_REVOKED.into(),
        ..Said::default()
    }
}
