//! The languages a model understands, in words: their names for the codes the
//! engine gives, and how many of them stand in sight before the rest is
//! opened.

/// The languages by the codes speech models name them with. Two letters where
/// the language has a code of two.
const NAMES: &[(&str, &str)] = &[
    ("af", "Afrikaans"),
    ("am", "Amharic"),
    ("ar", "Arabic"),
    ("as", "Assamese"),
    ("az", "Azerbaijani"),
    ("ba", "Bashkir"),
    ("be", "Belarusian"),
    ("bg", "Bulgarian"),
    ("bn", "Bengali"),
    ("bo", "Tibetan"),
    ("br", "Breton"),
    ("bs", "Bosnian"),
    ("ca", "Catalan"),
    ("cs", "Czech"),
    ("cy", "Welsh"),
    ("da", "Danish"),
    ("de", "German"),
    ("el", "Greek"),
    ("en", "English"),
    ("es", "Spanish"),
    ("et", "Estonian"),
    ("eu", "Basque"),
    ("fa", "Persian"),
    ("fi", "Finnish"),
    ("fil", "Filipino"),
    ("fo", "Faroese"),
    ("fr", "French"),
    ("ga", "Irish"),
    ("gl", "Galician"),
    ("gu", "Gujarati"),
    ("ha", "Hausa"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hr", "Croatian"),
    ("ht", "Haitian Creole"),
    ("hu", "Hungarian"),
    ("hy", "Armenian"),
    ("id", "Indonesian"),
    ("is", "Icelandic"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("jv", "Javanese"),
    ("ka", "Georgian"),
    ("kk", "Kazakh"),
    ("km", "Khmer"),
    ("kn", "Kannada"),
    ("ko", "Korean"),
    ("la", "Latin"),
    ("lb", "Luxembourgish"),
    ("ln", "Lingala"),
    ("lo", "Lao"),
    ("lt", "Lithuanian"),
    ("lv", "Latvian"),
    ("mg", "Malagasy"),
    ("mi", "Maori"),
    ("mk", "Macedonian"),
    ("ml", "Malayalam"),
    ("mn", "Mongolian"),
    ("mr", "Marathi"),
    ("ms", "Malay"),
    ("mt", "Maltese"),
    ("my", "Burmese"),
    ("nb", "Norwegian"),
    ("ne", "Nepali"),
    ("nl", "Dutch"),
    ("nn", "Norwegian Nynorsk"),
    ("no", "Norwegian"),
    ("oc", "Occitan"),
    ("pa", "Punjabi"),
    ("pl", "Polish"),
    ("ps", "Pashto"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sa", "Sanskrit"),
    ("sd", "Sindhi"),
    ("si", "Sinhala"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("sn", "Shona"),
    ("so", "Somali"),
    ("sq", "Albanian"),
    ("sr", "Serbian"),
    ("su", "Sundanese"),
    ("sv", "Swedish"),
    ("sw", "Swahili"),
    ("ta", "Tamil"),
    ("te", "Telugu"),
    ("tg", "Tajik"),
    ("th", "Thai"),
    ("tk", "Turkmen"),
    ("tl", "Filipino"),
    ("tr", "Turkish"),
    ("tt", "Tatar"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("uz", "Uzbek"),
    ("vi", "Vietnamese"),
    ("yi", "Yiddish"),
    ("yo", "Yoruba"),
    ("yue", "Cantonese"),
    ("zh", "Chinese"),
];

/// How many lines the languages take before the rest has to be opened.
const LINES: usize = 2;

/// The name of the language `code`, whose region ("pt-BR") doesn't matter
/// here.
pub fn language(code: &str) -> Option<&'static str> {
    let code = code.split(['-', '_']).next()?.to_ascii_lowercase();
    let at = NAMES.binary_search_by_key(&code.as_str(), |(code, _)| code);
    at.ok().map(|at| NAMES[at].1)
}

/// The names for `codes`, each once and in their order. Codes this app has no
/// name for are counted at the end ("2 others"), since a code says nothing to
/// a person.
pub(super) fn names(codes: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut others = 0;
    for code in codes {
        match language(code) {
            Some(name) if names.iter().any(|held| held == name) => {}
            Some(name) => names.push(name.to_owned()),
            None => others += 1,
        }
    }
    match others {
        0 => {}
        1 => names.push("1 other".into()),
        _ => names.push(format!("{others} others")),
    }
    names
}

/// The first `count` of `names` as the words that stand after one another,
/// each with its comma, so that a line can break between any two. The last
/// name of all comes after an "and".
pub fn pieces(names: &[String], count: usize) -> Vec<String> {
    let all = count >= names.len();
    let count = count.min(names.len());
    names[..count]
        .iter()
        .enumerate()
        .map(|(at, name)| match count - 1 - at {
            // "and 12 more" follows it.
            0 if !all => name.clone(),
            0 if count > 1 => format!("and {name}"),
            0 => name.clone(),
            1 if all => name.clone(),
            _ => format!("{name},"),
        })
        .collect()
}

/// The words of the button that opens the `count` names out of sight.
pub fn and_more(count: usize) -> String {
    format!("and {count} more")
}

/// How many of the names stand in sight: all of them where they take at most
/// two lines of `room` points, else as many as leave room there for the button
/// after them. `gap` is the space between two words, and `width` measures one.
pub fn names_in_sight(names: &[String], gap: f32, room: f32, width: impl Fn(&str) -> f32) -> usize {
    let whole: Vec<f32> = pieces(names, names.len())
        .iter()
        .map(|piece| width(piece))
        .collect();
    if lines(&whole, gap, room) <= LINES {
        return names.len();
    }
    let widths: Vec<f32> = names
        .iter()
        .map(|name| width(&format!("{name},")))
        .collect();
    (1..names.len())
        .rev()
        .find(|&count| {
            let mut line = widths[..count].to_vec();
            line.push(width(&and_more(names.len() - count)));
            lines(&line, gap, room) <= LINES
        })
        // At least one name stands before the button, however narrow it is.
        .unwrap_or(1)
}

/// How many lines words of these widths take, broken only between two words.
fn lines(widths: &[f32], gap: f32, room: f32) -> usize {
    let (mut lines, mut used) = (1, 0.);
    for width in widths {
        let after = if used > 0. {
            used + gap + width
        } else {
            *width
        };
        if used > 0. && after > room {
            lines += 1;
            used = *width;
        } else {
            used = after;
        }
    }
    lines
}
