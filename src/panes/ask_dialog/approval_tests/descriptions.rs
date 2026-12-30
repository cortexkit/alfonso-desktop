use super::*;
use rune::accesskit::Role;
use std::collections::BTreeSet;

fn description(rt: &Runtime<App>) -> Option<(String, String)> {
    let tree = rt.accessibility_tree();
    tree.nodes.iter().find_map(|(_, node)| {
        (node.role() == Role::Dialog)
            .then(|| Some((node.label()?.to_owned(), node.description()?.to_owned())))
            .flatten()
    })
}

fn speech_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().filter(|ch| {
        !matches!(
            ch,
            '\u{200b}' | '\u{202d}' | '\u{202c}' | '\u{2068}' | '\u{2069}'
        )
    })
}

fn readable(text: &str, limit: usize) -> String {
    speech_chars(text.trim())
        .take(limit)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("→ ", "→")
}

fn within(path: &str, ancestor: &str) -> bool {
    path == ancestor
        || path
            .strip_prefix(ancestor)
            .is_some_and(|tail| tail.starts_with('/'))
}

fn named_control(shown: &[rune::ElementInfo], value: &rune::ElementInfo, text: &str) -> bool {
    shown.iter().any(|el| {
        el.focusable
            && !el.exiting
            && !el.inert
            && el
                .label
                .as_ref()
                .is_some_and(|label| readable(label, usize::MAX).to_lowercase().contains(text))
            && (within(&value.path, &el.path)
                // Input captions may stand beside the textbox they name.
                || (matches!(el.role, "textbox" | "button")
                    && value.path.rsplit_once('/').is_some_and(|(row, _)| within(&el.path, row))))
    })
}

#[test]
fn approval_scenes_put_the_drawn_facts_in_the_accessible_description() {
    let scenes: &[&[crate::Scene]] = &[
        scenes::APPROVAL_SCENES,
        sandbox_scenes::SCENES,
        file_access_scenes::SCENES,
        vault_access_scenes::SCENES,
        fleet_scenes::SCENES,
        paired_fleet_scenes::SCENES,
        choice_scenes::SCENES,
        program_input_scenes::SCENES,
        settings_card_scenes::SCENES,
        connect_scenes::SCENES,
        email_scenes::SCENES,
        lasting_scenes::SCENES,
        picks_scenes::SCENES,
        preview_scenes::SCENES,
        media_scenes::SCENES,
        more_access_scenes::SCENES,
        tick_scenes::SCENES,
        recovery_transfer_scenes::SCENES,
        &[
            ("permission-keep-existing", |s| {
                permission_scenes::show_case(s, "keep-existing-37-rows", false)
            }),
            ("permission-use-mixed", |s| {
                permission_scenes::show_case(s, "use-mixed", false)
            }),
            ("permission-details", |s| {
                permission_scenes::show_case(s, "use-mixed", true)
            }),
            ("permission-one-repository", |s| {
                permission_scenes::show_case(s, "use-one-repository", false)
            }),
        ],
    ];
    let mut counted = 0;
    let mut scene_names = BTreeSet::new();
    let mut missing = BTreeSet::new();
    for (name, scene) in scenes.iter().flat_map(|group| group.iter()).chain(
        crate::SCENES
            .iter()
            .filter(|(name, _)| name.starts_with("approval-")),
    ) {
        if !scene_names.insert(name) {
            continue;
        }
        let mut rt = window_of((1440., 1080.));
        rt.update(|s, _| scene(s));
        settle(&mut rt, 3);
        if !matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.is_approval())
        {
            continue;
        }
        counted += 1;
        let Some((headline, first)) = description(&rt) else {
            missing.insert(format!("{name}: no opening description"));
            continue;
        };
        if std::env::var_os("ALFONSO_PRINT_APPROVAL_DESCRIPTIONS").is_some() {
            println!(
                "APPROVAL DESCRIPTION {name}: {}",
                readable(&first, usize::MAX)
            );
        }
        // Ask the already shown card to draw again: paint-only children that
        // Rune keeps or virtualizes must not lose their words on a later draw.
        rt.update(|s, _| crate::shown::Shown::touch(&s.windows.first().dialog));
        settle(&mut rt, 3);
        if Some(first.as_str()) != description(&rt).as_ref().map(|(_, words)| words.as_str()) {
            missing.insert(format!("{name}: opening description changed on redraw"));
        }
        let description = readable(&first, usize::MAX).to_lowercase();
        let headline = readable(&headline, 600).to_lowercase();
        if !description.contains(&headline) {
            missing.insert(format!("{name}: missing headline {headline:?}"));
        }
        let shown = rt.elements();
        // The entire middle of the card, not a list of known fact keys. This
        // includes new sections that don't go through the common fact row.
        let body = shown.iter().filter(|el| {
            el.key.as_deref().is_some_and(|key| {
                matches!(
                    key,
                    "approval-sections"
                        | "permission-body"
                        | "approval-question"
                        | "approval-no-answer"
                )
            }) && !el.exiting
        });
        let command = shown
            .iter()
            .find(|el| el.key.as_deref() == Some("sandbox-command") && !el.exiting);
        let body: Vec<_> = body.collect();
        for section in &body {
            if body
                .iter()
                .any(|parent| parent.path != section.path && within(&section.path, &parent.path))
            {
                continue;
            }
            let mut command_chars = 0;
            for value in shown
                .iter()
                .filter(|el| within(&el.path, &section.path) && !el.exiting && el.opacity > 0.)
            {
                let Some(text) = &value.text else { continue };
                let mut limit = 600;
                if command.is_some_and(|command| within(&value.path, &command.path)) {
                    // Skip the line numbers and the part after the single
                    // 600-character limit for the full command.
                    if text.parse::<usize>().is_ok() || command_chars >= limit {
                        continue;
                    }
                    limit -= command_chars;
                    command_chars += speech_chars(text).count() + 1;
                }
                let text = readable(text, limit).to_lowercase();
                if text == "·" || text.is_empty() || named_control(&shown, value, &text) {
                    continue;
                }
                if !description.contains(&text) {
                    missing.insert(format!("{name}: missing {text:?} at {:?}", value.key));
                }
            }
        }
    }
    assert!(counted >= 20, "only {counted} approval scenes opened");
    assert!(
        missing.is_empty(),
        "{} missing words over {counted} approval scenes:\n{}",
        missing.len(),
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}
