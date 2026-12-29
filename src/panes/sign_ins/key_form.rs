//! The values of a key the vault keeps as several values, such as App
//! Store Connect's issuer, key id and private key, as a form holds them
//! while the person fills it in: one value per field the vault lists, the
//! optional name, and the voice-and-media switch where the provider's key
//! row asks it. An install card's key form and the Add dialog's form both
//! keep their values here, so both fill, read files, check and clear them
//! the same way. Core holds the rules (`alfonso_core::sign_ins::key_fields`).

use alfonso_core::sign_ins::key_fields::{self, Chosen};
use alfonso_core::wire::connect::{Field, FieldKind};
use alfonso_core::wire::login::create::KeyText;
use rune::{Cursor, El, TextEdit, row, text};

use crate::icons::EXTERNAL_LINK;
use crate::state::App;
use crate::ui::icon;
use crate::ui::scale::{LABEL, RADIUS_CONTROL, S4, S6, TEXT};

/// The link's visible words.
pub(super) const GET_A_KEY_WORDS: &str = "Get a key";

/// How big the "opens in the browser" mark beside the link's words stands.
const LINK_ICON: f32 = 12.;

/// The key of the "Get a key" link beside the field named `field`.
pub(super) fn link_key(field: &str) -> String {
    format!("{field}-get-a-key")
}

/// The link's spoken name: what it does, whose page it opens and that it
/// leaves for the browser.
pub(super) fn spoken_name(provider_name: &str) -> String {
    format!("Get a key for {provider_name}, opens in the browser")
}

/// A provider's sentence for a person before they type its key: small quiet
/// text as a form's explanations, wrapped in full and never cut, with no box
/// and no icon. Drawn word for word, and never focusable, so it asks for
/// nothing and Tab passes straight over it.
pub(super) fn note(s: &App, words: &str) -> El {
    text(words)
        .font(TEXT)
        .color(s.palette.ink_2)
        .w_full()
        .min_w(0.)
        .wrap_anywhere()
}

/// A quiet link to `url`, the page where `provider_name`'s key is made, with
/// the mark for opening in the browser. None when no address was given or the
/// provider has no name. Tab reaches it right after the field it stands
/// beside. A press opens only `url`, once, through the app's guarded way out to
/// the browser: the form and what was typed in it are left alone, and a
/// look-only window opens nothing.
pub(super) fn link(
    s: &App,
    key: String,
    url: Option<&str>,
    provider_name: &str,
    tab: Option<i32>,
    still_open: impl Fn(&App) -> bool + Clone + 'static,
) -> Option<El> {
    if provider_name.trim().is_empty() {
        return None;
    }
    let url = url?.to_owned();
    let link = page_link(
        s,
        key,
        GET_A_KEY_WORDS,
        spoken_name(provider_name),
        url,
        still_open,
    );
    Some(match tab {
        Some(tab) => link.tab_index(tab),
        None => link,
    })
}

/// A quiet link to a provider's page at `url`, spoken as `label`, with the
/// mark for opening in the browser. A press opens only `url`, once, while
/// what the link was drawn for is `still_open`.
pub(super) fn page_link(
    s: &App,
    key: String,
    words: &'static str,
    label: String,
    url: String,
    still_open: impl Fn(&App) -> bool + Clone + 'static,
) -> El {
    let p = &s.palette;
    let link = row()
        .key(key)
        .role("link")
        .label(label)
        .focusable(true)
        .keyboard_focus_only()
        .center_y()
        .gap(S6)
        .px(S4)
        .radius(RADIUS_CONTROL)
        .shrink_by(0.)
        .cursor(Cursor::Pointer)
        .child(
            text(words)
                .font(LABEL)
                .color(p.link_ink)
                .nowrap()
                .a11y_hidden(),
        )
        .child(icon(&EXTERNAL_LINK, LINK_ICON, p.link_ink).a11y_hidden());
    crate::ui::pressable(link, move |s: &mut App, tx: &mut rune::Tx| {
        if tx.key_repeat() || !still_open(s) {
            return;
        }
        crate::panes::document::outside::web(s, url.clone(), tx);
    })
}

/// One value per field the vault lists, the optional name and, where the
/// provider's key row asks it, the voice-and-media switch (off until the
/// person turns it on).
pub(super) struct KeyForm {
    pub(super) fields: Vec<Field>,
    pub(super) values: Vec<Value>,
    pub(super) label: TextEdit,
    pub(super) media: bool,
}

pub(super) enum Value {
    Text(Box<TextEdit>),
    /// A file's contents, read when chosen, with its name to show. Too large
    /// a file is not kept; the form says so instead.
    File {
        name: Option<String>,
        text: Option<KeyText>,
        too_large: bool,
        picker_problem: Option<&'static str>,
    },
}

impl KeyForm {
    pub(super) fn new(fields: &[Field]) -> Self {
        Self {
            fields: fields.to_vec(),
            values: fields
                .iter()
                .map(|field| match field.kind {
                    FieldKind::File => Value::File {
                        name: None,
                        text: None,
                        too_large: false,
                        picker_problem: None,
                    },
                    FieldKind::Text | FieldKind::Unknown => Value::Text(Box::default()),
                })
                .collect(),
            label: TextEdit::default(),
            media: false,
        }
    }

    /// Whether every value is there, so Add key can send.
    pub(super) fn complete(&self) -> bool {
        self.values.iter().all(|value| match value {
            Value::Text(edit) => !edit.text.trim().is_empty(),
            Value::File { text, .. } => text.is_some(),
        })
    }

    /// Whether every typed value fits its field's size, as the vault
    /// counts it.
    pub(super) fn fits(&self) -> bool {
        self.fields
            .iter()
            .zip(&self.values)
            .all(|(field, value)| match value {
                Value::Text(edit) => key_fields::fits(field, &edit.text),
                Value::File { .. } => true,
            })
    }

    /// Moves every value out of the form, which is left empty, as the
    /// request takes them.
    pub(super) fn take(&mut self) -> Vec<(String, KeyText)> {
        self.fields
            .iter()
            .zip(&mut self.values)
            .map(|(field, value)| {
                let text = match value {
                    Value::Text(edit) => {
                        let text = KeyText::new(std::mem::take(&mut edit.text));
                        **edit = TextEdit::default();
                        text
                    }
                    Value::File { text, name, .. } => {
                        *name = None;
                        text.take().unwrap_or_else(|| KeyText::new(String::new()))
                    }
                };
                (field.name.clone(), text)
            })
            .collect()
    }

    /// The name shown for each field's file; none for a field typed in.
    pub(super) fn file_names(&self) -> Vec<Option<String>> {
        self.values
            .iter()
            .map(|value| match value {
                Value::Text(_) => None,
                Value::File { name, .. } => name.clone(),
            })
            .collect()
    }

    /// Puts back the values [`Self::take`] moved out, in the same order,
    /// with the names [`Self::file_names`] gave before it.
    pub(super) fn put_back(&mut self, kept: Vec<(String, KeyText)>, files: Vec<Option<String>>) {
        for ((value, (_, text)), file) in self.values.iter_mut().zip(kept).zip(files) {
            match value {
                Value::Text(edit) => **edit = TextEdit::new(text.into_field()),
                Value::File {
                    name,
                    text: held,
                    too_large,
                    picker_problem,
                } => {
                    *name = file;
                    *held = Some(text);
                    *too_large = false;
                    *picker_problem = None;
                }
            }
        }
    }

    /// Each field's name with the vault's label for it, so a refusal names
    /// a value as the form does.
    pub(super) fn labels(&self) -> Vec<(String, String)> {
        self.fields
            .iter()
            .map(|field| (field.name.clone(), field.label.clone()))
            .collect()
    }

    /// The most bytes file field `at` takes, while `at` is a file field.
    pub(super) fn file_room(&self, at: usize) -> Option<u64> {
        match self.values.get(at)? {
            Value::File { .. } => self.fields.get(at).map(|field| field.max_bytes),
            Value::Text(_) => None,
        }
    }

    pub(super) fn set_file_problem(&mut self, at: usize, words: Option<&'static str>) -> bool {
        let Some(Value::File { picker_problem, .. }) = self.values.get_mut(at) else {
            return false;
        };
        if *picker_problem == words {
            return false;
        }
        *picker_problem = words;
        true
    }

    /// Puts what was read from the file `name` into file field `at`, in
    /// place of what the field held. A file too large is named as too
    /// large; one that isn't text, or couldn't be read, leaves the field
    /// empty, so a value the person meant to replace is never sent.
    pub(super) fn choose(&mut self, at: usize, name: Option<String>, chosen: Chosen) {
        let Some(Value::File {
            name: shown,
            text: kept,
            too_large,
            picker_problem,
        }) = self.values.get_mut(at)
        else {
            return;
        };
        let (named, text, large) = match chosen {
            Chosen::Text(text) => (name, Some(text), false),
            Chosen::TooLarge => (name, None, true),
            Chosen::NotText => {
                alfonso_core::log_line!("key form: the chosen file isn't a text file");
                (None, None, false)
            }
            Chosen::Unreadable(kind) => {
                alfonso_core::log_line!("key form: the chosen file couldn't be read: {kind}");
                (None, None, false)
            }
        };
        *shown = named;
        *kept = text;
        *too_large = large;
        *picker_problem = None;
    }
}

impl Drop for KeyForm {
    fn drop(&mut self) {
        // What was typed or read leaves memory erased, as a key's text does.
        for value in &mut self.values {
            if let Value::Text(edit) = value {
                drop(KeyText::new(std::mem::take(&mut edit.text)));
            }
        }
    }
}

/// Reads the file at `path` for file field `at` of `form`, bounded by what
/// the field takes, with the name to show for it. None when `at` isn't a
/// file field. The file's bytes are never logged.
pub(super) fn read_file(
    form: &KeyForm,
    at: usize,
    path: &std::path::Path,
) -> Option<(Option<String>, Chosen)> {
    let room = form.file_room(at)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    Some((name, key_fields::read_file(path, room)))
}
