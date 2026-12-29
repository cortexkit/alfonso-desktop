//! Raw HTML in an agent's words shows as the literal text written. Rune drops
//! it unless a Markdown view asks for it as text.

use rune::{Cx, El, Env, Runtime, TextStyle};

use crate::state::{App, Options};

const WORDS: &str = "Replace <name> with **it**.\n\n<div>\nkept\n</div>\n";

#[test]
fn a_reply_shows_raw_html_as_the_words_written() {
    fn draw(s: &App, _: &mut Cx<App>) -> El {
        super::markdown_reply(
            s,
            WORDS.to_owned(),
            || "reply".to_owned(),
            TextStyle::new(13., super::REGULAR),
            |_, _, _| {},
        )
    }
    let app = App::with_config(
        Options {
            sample: true,
            ..Options::default()
        },
        None,
        false,
    );
    let mut rt = Runtime::new(app, draw, (700., 400.), Env::new(false, 1.));
    rt.frame(0.);
    rt.frame(0.);
    let texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|el| el.text)
        // Rune sets literal tags apart with directional isolates, so a tag
        // keeps its shape inside right-to-left words.
        .map(|text| text.replace(['\u{2066}', '\u{2069}'], ""))
        .collect();
    assert!(
        texts.iter().any(|text| text == "Replace <name> with it."),
        "an inline tag shows in its line: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("<div>") && text.contains("</div>")),
        "an HTML block shows as a paragraph of its lines: {texts:?}"
    );
}
