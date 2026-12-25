//! Measurements for the Settings scenes. The caption at the top of each picture
//! describes the drawing and isn't part of the window.

/// One of the sample pictures, at its full image size. Layout measurements
/// use picture pixels, not window points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene {
    pub picture: &'static str,
    pub size_px: (u32, u32),
    pub caption_height_px: u32,
    pub layout: &'static str,
}

/// Shared measurements; these swatches are references, not colours for the app to hard-code.
pub const SHARED_LAYOUT: &str = "600 px rail, then a 50 px inset to the content card. \
    The card is 1556 px wide with 32 px inner padding. Module title glyphs stand about \
    32–39 px high, group headings 23–30 px, labels 18–25 px and muted copy 16–22 px. \
    Page and nested panels #EDEDED; rail and cards #FCFCFC; selected rail row #F0F0F0; \
    main text #171717; secondary text #737373.";

pub const SCENES: &[Scene] = &[
    scene(
        "story-nav.png",
        1956,
        156,
        "Appearance then Modules; secondary module names under their readable names. \
         Module rows repeat every 100 px; the selected row precedes the indented group \
         labels, 58 px apart. Main title, General, then three roughly 156 px rows with \
         the description below the label and the control aligned at the right.",
    ),
    scene(
        "story-levels.png",
        1660,
        220,
        "Module title, 56 px level strip, level description, General, then four rows \
         about 197 px high. A smaller source or restriction line follows each description; \
         the set-here dot is #2563EB. The drawing's Set in this project and Comes from \
         Everywhere lines are examples: use the dot and Remove for a value set here, \
         and From Everywhere for an inherited value.",
    ),
    scene(
        "story-switches.png",
        2188,
        188,
        "Module title, Code health, Checks to run and its description, then seven inset \
         switch rows on a 74 px pitch. The light reset card overlays the first two \
         switches; the time limit follows below the inset panel. The reset card belongs \
         to a value line, not the object heading shown in the drawing.",
    ),
    scene(
        "story-object.png",
        1524,
        124,
        "Module title, Search and its description, then Result reranking and its description. \
         The inset panel starts at y=440 and ends at y=712: Backend, Model (with a muted \
         second line) and Results to rerank, all with right-aligned controls. The parent \
         dot and reset shown here are not marks on an object row; the model picker waits \
         for a schema hint.",
    ),
    scene(
        "story-list.png",
        1596,
        156,
        "Module title, General, Protected tools, description, three tool-name rows in a \
         grey panel on an 82 px pitch, then Add tool about 22 px below the panel. \
         Each code-style name is left of a 210 px number field and an end remove button. \
         The drawing's dot and reset at the map heading don't belong to the heading.",
    ),
    scene(
        "story-per-model.png",
        2156,
        156,
        "Module title, General, Execute threshold, then description, a default row, six \
         model-name rows on an 82 px pitch, and Add model. Keys use code-style text and \
         values align with the percent controls at right. Every other model illustrates \
         the intended separation; the schema's default key is an ordinary map key, and \
         that separate row waits for the table hint.",
    ),
    scene(
        "story-entries.png",
        1828,
        188,
        "Module title, Consumers group and field header, then the open entry in the grey \
         nested panel at y=470. Mode, ladder items 56 px apart, Add model, Projects, and \
         Add a project precede three folded entries on an 82 px pitch and Add consumer. \
         The pinned ladder has no ordered mark, so omit the handles and positions shown. \
         The projects map gives no empty words, so use None, not the example sentence.",
    ),
    scene(
        "story-key.png",
        1676,
        156,
        "Module title, Embeddings, then provider, key and model rows on a 123 px pitch. \
         The picker drops below the right-aligned key button and overlays the model row; \
         the white #FFFFFF card is about 600 px wide with 56 px item spacing. \
         The footer link to Sign-ins & keys waits for that place.",
    ),
    scene(
        "story-invalid.png",
        1596,
        156,
        "Module title, General, then two invalid rows and one untouched row. Reason text \
         sits below the description, with #DC2626 for reason and input edge. A fix count \
         and disabled Review sit in a 92 px footer, about 44 px below the rows. Use the \
         approved reason and count wording rather than the picture's example wording.",
    ),
    scene(
        "story-features.png",
        1708,
        188,
        "Module title, GitHub heading, then the feature's own switch, description and \
         proposed-change line, followed by three switch rows. A 92 px review footer \
         follows a 44 px gap, with the change summary left of the dark Review button.",
    ),
    scene(
        "story-feature-off.png",
        1612,
        92,
        "Module title, GitHub heading, then one 168 px card with the off switch at the \
         right. The muted fold line is below the description, 38 px from its baseline; \
         no settings or review footer follow.",
    ),
];

const fn scene(picture: &'static str, height: u32, caption: u32, layout: &'static str) -> Scene {
    Scene {
        picture,
        size_px: (2360, height),
        caption_height_px: caption,
        layout,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_sizes_keep_the_full_picture_and_its_caption_separate() {
        let measurements: Vec<_> = SCENES
            .iter()
            .map(|scene| (scene.picture, scene.size_px, scene.caption_height_px))
            .collect();
        assert_eq!(
            measurements,
            [
                ("story-nav.png", (2360, 1956), 156),
                ("story-levels.png", (2360, 1660), 220),
                ("story-switches.png", (2360, 2188), 188),
                ("story-object.png", (2360, 1524), 124),
                ("story-list.png", (2360, 1596), 156),
                ("story-per-model.png", (2360, 2156), 156),
                ("story-entries.png", (2360, 1828), 188),
                ("story-key.png", (2360, 1676), 156),
                ("story-invalid.png", (2360, 1596), 156),
                ("story-features.png", (2360, 1708), 188),
                ("story-feature-off.png", (2360, 1612), 92),
            ],
        );
        assert!(SCENES.iter().all(|scene| !scene.layout.is_empty()));
    }
}
