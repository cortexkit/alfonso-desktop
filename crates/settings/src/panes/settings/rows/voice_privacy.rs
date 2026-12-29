//! Only the two audio controls have shortcuts on Voice and Media. The
//! privacy page still has the spelling switches and other media types.

use super::{Field, Level, Schema, Sight, forms, member_shows, only_everywhere, outside_project};
use crate::panes::settings::{self, dependencies, depth, editing};

const PATHS: [&str; 2] = [
    "/privacy/transcribe/media",
    "/privacy/stream_transcribe/media",
];

fn fields<'a>(schema: &'a Schema, path: &str) -> Option<(&'a Field, &'a Field, &'a Field)> {
    if schema.module_id != "colliculus" || !PATHS.contains(&path) {
        return None;
    }
    let privacy = editing::known_field(schema, "/privacy")?;
    let parent = path.rsplit_once('/')?.0;
    let group = privacy.children.iter().find(|f| f.pointer == parent)?;
    let media = group.children.iter().find(|f| f.pointer == path)?;
    (super::opens_page(privacy)
        && forms::form(media, forms::Position::Row) == forms::Form::Scalar(forms::Scalar::Menu))
    .then_some((privacy, group, media))
}

pub(super) fn is_shortcut(schema: &Schema, path: &str) -> bool {
    PATHS.contains(&path) && fields(schema, path).is_some()
}

pub(super) fn shown(
    schema: &Schema,
    level: &Level,
    path: &str,
    folded: &dyn Fn(&str) -> bool,
    sight: &Sight<'_>,
) -> bool {
    let Some((privacy, group, media)) = fields(schema, path) else {
        return false;
    };
    let section = privacy
        .section
        .as_deref()
        .map(|name| format!("{}{name}", settings::NAMED_SECTION_KEY))
        .unwrap_or_default();
    !folded(&section)
        && dependencies::shows(privacy, sight.value_of)
        && depth::row_shows(privacy, None, sight.at, sight.reveal)
        && [privacy, group, media].iter().all(|field| {
            !only_everywhere(schema, level, &field.pointer)
                && !outside_project(schema, level, &field.pointer)
        })
        && member_shows(schema, &privacy.pointer, privacy, group, sight)
        && member_shows(schema, &group.pointer, group, media, sight)
}

/// Keep the declared pointer and the setting's own rules. Only the title
/// changes: both leaf settings would otherwise be called “Audio”.
pub fn shortcuts<'a>(
    schema: &'a Schema,
    level: &'a Level,
    sight: &'a Sight<'a>,
) -> impl Iterator<Item = Field> + 'a {
    PATHS.into_iter().filter_map(move |path| {
        if !shown(schema, level, path, &|_| false, sight) {
            return None;
        }
        let (_, group, media) = fields(schema, path)?;
        let mut row = media.clone();
        row.title = Some(settings::label_of(group));
        Some(row)
    })
}
