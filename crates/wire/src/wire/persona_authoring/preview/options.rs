//! The options a preview's reply says the persona ends up with once the
//! service has compiled its whole chain of bases: each option's choices in
//! order, the choice taken when nothing is picked, and which persona
//! declared the option and which one set that default.
//!
//! A reply may leave the list out (a service from before it was added). A
//! reply without it says nothing about the options, which is not the same
//! as saying there are none. A list that is there is checked as a whole:
//! ids given twice or empty, an origin member left out, an origin that is
//! neither a private persona's nor a Catalog package's full name, a default
//! that isn't one of the option's own choices, or a `local` flag that
//! disagrees with the origins makes the whole reply malformed.
//!
//! An origin may be `null`: the service couldn't say which persona it was,
//! as for a version kept before origins were recorded. The option itself,
//! its choices, title and default are still kept.
//!
//! Who declared an option is read from its origins only. The current layer is
//! the persona being previewed: `local:persona-<slug>` for a flat draft,
//! the kept version's own name for a stored one. A base is never a private
//! persona, so the only private name an origin can give is the current
//! layer's. An option is local when the current layer supplies its default,
//! whether it declares the option itself or only overrides a base's default.
//! Nothing is concluded from `local` alone, from the rendered text, from any
//! other member of the reply, or from the draft's own option declarations.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Deserializer, de};

use super::super::{LOCAL_PREFIX, Object, PackageName, Slug, nullable};
use super::PreviewDraft;

/// One choice of a compiled option, as the reply lists it. It is the same
/// choice a persona's own option declares, read just as strictly: the
/// service's optional `message_tool` is kept exactly as sent, left out when
/// the choice names no tool and never `null`. Which tool a choice names says
/// nothing about who may change the option.
pub use super::super::Choice as CompiledChoice;

/// The persona an option's declaration or default comes from: a private
/// persona by its full `local:persona-<slug>` name, or a Catalog package by
/// its full `@<scope>/<name>`. The built-in base's bare name is neither, nor
/// is an empty or malformed name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Private(Slug),
    Catalog(PackageName),
}

impl Origin {
    pub fn parse(name: &str) -> Option<Self> {
        if name.starts_with(LOCAL_PREFIX) {
            return Slug::of_local_name(name).map(Self::Private);
        }
        PackageName::parse(name).map(Self::Catalog)
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Private(slug) => formatter.write_str(&slug.local_name()),
            Self::Catalog(package) => formatter.write_str(package.as_str()),
        }
    }
}

impl<'de> Deserialize<'de> for Origin {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::parse(&name).ok_or_else(|| de::Error::custom("not an option’s origin"))
    }
}

/// One option of the compiled persona, with its labels exactly as the
/// reply gives them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Object<OptionFields>")]
pub struct CompiledOption {
    pub id: String,
    pub title: String,
    /// The choices in the order the service lists them.
    pub values: Vec<CompiledChoice>,
    /// The id of the choice taken when nothing is picked; always one of
    /// `values`.
    pub default: String,
    /// The persona that first declared the option, even when a persona
    /// built on it changes its default; `None` when the service sent
    /// `null` because it couldn't say.
    pub declared_by: Option<Origin>,
    /// The persona whose default is the one in effect; `None` when the
    /// service sent `null` because it couldn't say.
    pub default_from: Option<Origin>,
    /// Whether the current layer supplies the default, by declaring the
    /// option or by overriding a base's default.
    pub local: bool,
}

/// Both origins must be there; either may be `null`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionFields {
    #[serde(deserialize_with = "nullable")]
    declared_by: Option<Origin>,
    default: String,
    #[serde(deserialize_with = "nullable")]
    default_from: Option<Origin>,
    id: String,
    local: bool,
    title: String,
    values: Vec<CompiledChoice>,
}

impl TryFrom<Object<OptionFields>> for CompiledOption {
    type Error = &'static str;

    fn try_from(Object(fields): Object<OptionFields>) -> Result<Self, Self::Error> {
        if fields.id.is_empty() {
            return Err("an option with an empty id");
        }
        let mut choices = BTreeSet::new();
        for choice in &fields.values {
            if choice.id.is_empty() || !choices.insert(choice.id.as_str()) {
                return Err("an option choice with an empty or repeated id");
            }
        }
        if !choices.contains(fields.default.as_str()) {
            return Err("an option default that isn’t one of its choices");
        }
        // The current layer is the only private persona in the chain, and a
        // local option is exactly one whose default it supplies, so a local
        // option names that layer as `default_from` and never `null`. A
        // private declarer is that same layer, so it supplies the default
        // too, and says so.
        let local_default = matches!(fields.default_from, Some(Origin::Private(_)));
        if fields.local != local_default {
            return Err("an option whose local flag disagrees with its origins");
        }
        if let Some(Origin::Private(declarer)) = &fields.declared_by
            && fields.default_from != Some(Origin::Private(declarer.clone()))
        {
            return Err("an option declared locally with its default from elsewhere");
        }
        Ok(Self {
            id: fields.id,
            title: fields.title,
            values: fields.values,
            default: fields.default,
            declared_by: fields.declared_by,
            default_from: fields.default_from,
            local: fields.local,
        })
    }
}

/// The compiled persona's options in the service's compiled order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<CompiledOption>")]
pub struct CompiledOptions {
    entries: Vec<CompiledOption>,
    /// The private persona every private origin names, when any does.
    layer: Option<Slug>,
}

impl TryFrom<Vec<CompiledOption>> for CompiledOptions {
    type Error = &'static str;

    fn try_from(entries: Vec<CompiledOption>) -> Result<Self, Self::Error> {
        let mut ids = BTreeSet::new();
        let mut layer: Option<&Slug> = None;
        for entry in &entries {
            if !ids.insert(entry.id.as_str()) {
                return Err("an option id given twice");
            }
            for origin in [&entry.declared_by, &entry.default_from] {
                let Some(Origin::Private(slug)) = origin else {
                    continue;
                };
                match layer {
                    Some(seen) if seen != slug => {
                        return Err("options local to two different personas");
                    }
                    _ => layer = Some(slug),
                }
            }
        }
        let layer = layer.cloned();
        Ok(Self { entries, layer })
    }
}

impl CompiledOptions {
    /// Every option, in compiled order.
    pub fn entries(&self) -> &[CompiledOption] {
        &self.entries
    }

    /// The option with this id, if the persona has it.
    pub fn get(&self, id: &str) -> Option<&CompiledOption> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The private persona the reply names as an origin; `None` when no
    /// origin is private.
    pub fn layer(&self) -> Option<&Slug> {
        self.layer.as_ref()
    }

    /// Whether the list can be the options of what `draft` previews. A flat
    /// draft's layer is its slug's name, so private origins must be that
    /// name. A stored preview names its kept version by digest only, so it
    /// fits any list.
    pub fn fits(&self, draft: &PreviewDraft) -> bool {
        match draft {
            PreviewDraft::Flat(flat) => self
                .layer
                .as_ref()
                .is_none_or(|layer| *layer == flat.draft().slug),
            PreviewDraft::Stored(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    //! Made-up option lists, with fictional names, for the shapes no
    //! published recording holds yet.

    use serde_json::{Value, json};

    use super::super::super::private::FlatDraft;
    use super::super::super::{Digest, Slug};
    use super::super::{FlatPreview, PreviewDraft, StoredPreview};
    use super::*;

    const SORTER: &str = "local:persona-sorter";
    const DESK: &str = "@acme/persona-desk";

    fn slug(slug: &str) -> Slug {
        Slug::parse(slug).unwrap()
    }

    /// A base's option with the base's own default.
    fn inherited() -> Value {
        json!({
            "declared_by": DESK,
            "default": "say",
            "default_from": DESK,
            "id": "reply",
            "local": false,
            "title": "Reply with",
            "values": [{"id": "say", "title": "Say"}, {"id": "post", "title": "Post"}],
        })
    }

    /// A base's option whose default the sorter changes.
    fn overridden() -> Value {
        json!({
            "declared_by": DESK,
            "default": "plain",
            "default_from": SORTER,
            "id": "tone",
            "local": true,
            "title": "Tone",
            "values": [{"id": "warm", "title": "Warm"}, {"id": "plain", "title": "Plain"}],
        })
    }

    /// An option the sorter declares itself.
    fn declared() -> Value {
        json!({
            "declared_by": SORTER,
            "default": "short",
            "default_from": SORTER,
            "id": "length",
            "local": true,
            "title": "Length",
            "values": [{"id": "short", "title": "Short"}, {"id": "detailed", "title": "Detailed"}],
        })
    }

    fn read(list: Value) -> Result<CompiledOptions, serde_json::Error> {
        serde_json::from_value(list)
    }

    fn origin(name: &str) -> Option<Origin> {
        Some(Origin::parse(name).unwrap())
    }

    fn with(entry: Value, member: &str, value: Value) -> Value {
        let mut entry = entry;
        entry[member] = value;
        entry
    }

    fn choice(id: &str, title: &str) -> CompiledChoice {
        CompiledChoice {
            id: id.into(),
            message_tool: None,
            title: title.into(),
        }
    }

    #[test]
    fn compiled_order_origins_and_labels_are_kept() {
        let options = read(json!([inherited(), overridden(), declared()])).unwrap();
        assert_eq!(
            options.entries(),
            &[
                CompiledOption {
                    id: "reply".into(),
                    title: "Reply with".into(),
                    values: vec![choice("say", "Say"), choice("post", "Post")],
                    default: "say".into(),
                    declared_by: origin(DESK),
                    default_from: origin(DESK),
                    local: false,
                },
                CompiledOption {
                    id: "tone".into(),
                    title: "Tone".into(),
                    values: vec![choice("warm", "Warm"), choice("plain", "Plain")],
                    default: "plain".into(),
                    declared_by: origin(DESK),
                    default_from: origin(SORTER),
                    local: true,
                },
                CompiledOption {
                    id: "length".into(),
                    title: "Length".into(),
                    values: vec![choice("short", "Short"), choice("detailed", "Detailed")],
                    default: "short".into(),
                    declared_by: origin(SORTER),
                    default_from: origin(SORTER),
                    local: true,
                },
            ]
        );
        assert_eq!(options.layer(), Some(&slug("sorter")));
        let tone = options.get("tone").unwrap();
        assert_eq!(tone.declared_by.as_ref().unwrap().to_string(), DESK);
        assert_eq!(tone.default_from.as_ref().unwrap().to_string(), SORTER);
        assert!(options.get("absent").is_none());

        // The same entries in another order are another compiled order.
        let reordered = read(json!([declared(), overridden(), inherited()])).unwrap();
        assert_ne!(reordered, options);
        let ids: Vec<&str> = reordered.entries().iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["length", "tone", "reply"]);

        assert_eq!(read(json!([])).unwrap().entries(), &[]);
    }

    #[test]
    fn a_null_origin_keeps_the_option_with_its_choices_and_default() {
        let undeclared = with(overridden(), "declared_by", Value::Null);
        let unknown_base = with(inherited(), "default_from", Value::Null);
        let both = with(
            with(
                with(inherited(), "declared_by", Value::Null),
                "default_from",
                Value::Null,
            ),
            "id",
            json!("mode"),
        );
        let options = read(json!([undeclared, unknown_base, both, declared()])).unwrap();
        // The options, their labels, choices and defaults are all kept.
        let tone = &options.entries()[0];
        assert_eq!(
            (tone.id.as_str(), tone.title.as_str(), tone.default.as_str()),
            ("tone", "Tone", "plain")
        );
        assert_eq!(
            tone.values,
            [choice("warm", "Warm"), choice("plain", "Plain")]
        );
        assert_eq!(tone.declared_by, None);
        assert_eq!(tone.default_from, origin(SORTER));
        assert!(tone.local);
        let reply = &options.entries()[1];
        assert_eq!(reply.declared_by, origin(DESK));
        assert_eq!(reply.default_from, None);
        assert!(!reply.local);
        let both = &options.entries()[2];
        assert_eq!((&both.declared_by, &both.default_from), (&None, &None));
        assert_eq!(both.values, [choice("say", "Say"), choice("post", "Post")]);
    }

    /// A base's `reply_style` option whose choices each name the tool the
    /// persona replies with.
    fn reply_style() -> Value {
        json!({
            "declared_by": DESK,
            "default": "say",
            "default_from": DESK,
            "id": "reply_style",
            "local": false,
            "title": "Reply style",
            "values": [
                {"id": "say", "message_tool": "say", "title": "Say"},
                {"id": "notify", "message_tool": "notify", "title": "Notify"},
            ],
        })
    }

    fn tool_choice(id: &str, tool: &str, title: &str) -> CompiledChoice {
        CompiledChoice {
            id: id.into(),
            message_tool: Some(tool.into()),
            title: title.into(),
        }
    }

    #[test]
    fn a_choices_message_tool_is_kept_exactly() {
        let unknown_origin = with(
            with(
                with(reply_style(), "declared_by", Value::Null),
                "default_from",
                Value::Null,
            ),
            "id",
            json!("reply_style_old"),
        );
        let options = read(json!([reply_style(), unknown_origin, declared()])).unwrap();
        let mapped = [
            tool_choice("say", "say", "Say"),
            tool_choice("notify", "notify", "Notify"),
        ];
        assert_eq!(options.entries()[0].values, mapped);
        assert_eq!(options.entries()[1].values, mapped);
        // A choice naming no tool reads as naming none.
        assert_eq!(options.entries()[2].values[0].message_tool, None);

        // The tool's name is kept as sent, character for character.
        let unusual = "notify_caf\u{e9} \"x\"\t";
        let entry = with(
            reply_style(),
            "values",
            json!([
                {"id": "say", "message_tool": unusual, "title": "Say"},
                {"id": "notify", "title": "Notify"},
            ]),
        );
        let kept = read(json!([entry])).unwrap();
        let values = &kept.entries()[0].values;
        assert_eq!(values[0].message_tool.as_deref(), Some(unusual));
        assert_eq!(values[1].message_tool, None);

        // `null` is not a tool left out; a tool that isn't text, a member
        // given twice and an unknown member are refused.
        for (what, choice) in [
            (
                "null",
                json!({"id": "say", "message_tool": null, "title": "Say"}),
            ),
            (
                "not text",
                json!({"id": "say", "message_tool": 7, "title": "Say"}),
            ),
            (
                "an unknown member",
                json!({"id": "say", "message_tool": "say", "title": "Say", "via": "x"}),
            ),
        ] {
            let entry = with(reply_style(), "values", json!([choice]));
            assert!(read(json!([entry])).is_err(), "{what}");
        }
        let text = serde_json::to_string(&json!([reply_style()])).unwrap();
        let repeated = text.replacen(
            "\"message_tool\":\"say\"",
            "\"message_tool\":\"say\",\"message_tool\":\"notify\"",
            1,
        );
        assert_ne!(repeated, text);
        assert!(serde_json::from_str::<CompiledOptions>(&repeated).is_err());
    }

    #[test]
    fn an_origin_is_a_private_persona_or_a_catalog_package_by_its_full_name() {
        assert_eq!(Origin::parse(SORTER), Some(Origin::Private(slug("sorter"))));
        assert!(matches!(Origin::parse(DESK), Some(Origin::Catalog(_))));
        for name in [
            "",
            " ",
            "base",
            "sorter",
            "local:persona-",
            "local:persona-Sorter",
            "local:persona-sorter--x",
            "local:sorter",
            "acme/persona-desk",
            "@Acme/persona-desk",
            "@acme/",
            "@acme/persona-desk@1.0.0",
        ] {
            assert_eq!(Origin::parse(name), None, "{name:?}");
            for member in ["declared_by", "default_from"] {
                let entry = with(inherited(), member, json!(name));
                assert!(read(json!([entry])).is_err(), "{member} {name:?}");
            }
        }
    }

    #[test]
    fn a_list_that_contradicts_itself_is_malformed() {
        let without = |entry: Value, member: &str| {
            let mut entry = entry;
            entry.as_object_mut().unwrap().remove(member);
            entry
        };
        let mut cases = vec![
            ("an id given twice", json!([declared(), declared()])),
            ("an empty id", json!([with(declared(), "id", json!(""))])),
            ("no choices", json!([with(declared(), "values", json!([]))])),
            (
                "a choice id given twice",
                json!([with(
                    declared(),
                    "values",
                    json!([{"id": "short", "title": "Short"}, {"id": "short", "title": "Brief"}])
                )]),
            ),
            (
                "an empty choice id",
                json!([with(
                    declared(),
                    "values",
                    json!([{"id": "short", "title": "Short"}, {"id": "", "title": "None"}])
                )]),
            ),
            (
                "a default that isn't a choice",
                json!([with(declared(), "default", json!("long"))]),
            ),
            (
                "a default given by its title",
                json!([with(declared(), "default", json!("Short"))]),
            ),
            (
                "a local flag on a base's default",
                json!([with(inherited(), "local", json!(true))]),
            ),
            (
                "no local flag on the layer's own default",
                json!([with(overridden(), "local", json!(false))]),
            ),
            (
                "no local flag on the layer's own declaration",
                json!([with(declared(), "local", json!(false))]),
            ),
            (
                "a local declaration with a base's default",
                json!([with(
                    with(declared(), "default_from", json!(DESK)),
                    "local",
                    json!(false)
                )]),
            ),
            (
                "two private personas",
                json!([
                    declared(),
                    with(overridden(), "default_from", json!("local:persona-stamp"))
                ]),
            ),
            (
                "a declaration and a default from two private personas",
                json!([with(
                    declared(),
                    "declared_by",
                    json!("local:persona-stamp")
                )]),
            ),
            ("a positional entry", json!([["length", "Length"]])),
            (
                "a positional choice",
                json!([with(declared(), "values", json!([["short", "Short"]]))]),
            ),
            (
                "an unknown entry member",
                json!([with(declared(), "since", json!("later"))]),
            ),
            (
                "an unknown choice member",
                json!([with(
                    declared(),
                    "values",
                    json!([{"id": "short", "title": "Short", "hint": "x"}])
                )]),
            ),
            (
                "local not a flag",
                json!([with(declared(), "local", json!("yes"))]),
            ),
            ("not a list", json!({"length": declared()})),
            ("null", Value::Null),
            (
                "a local flag on an unknown default",
                json!([with(overridden(), "default_from", Value::Null)]),
            ),
            (
                "a local declaration with an unknown default",
                json!([with(
                    with(declared(), "default_from", Value::Null),
                    "local",
                    json!(false)
                )]),
            ),
            (
                "a local declaration with an unknown default and a local flag",
                json!([with(declared(), "default_from", Value::Null)]),
            ),
            (
                "two private personas beside an unknown declarer",
                json!([
                    declared(),
                    with(
                        with(overridden(), "declared_by", Value::Null),
                        "default_from",
                        json!("local:persona-stamp")
                    )
                ]),
            ),
        ];
        for member in ["declared_by", "default_from"] {
            cases.push((member, json!([without(overridden(), member)])));
            cases.push((member, json!([with(overridden(), member, json!(""))])));
            cases.push((member, json!([with(overridden(), member, json!(7))])));
        }
        for member in ["default", "id", "local", "title", "values"] {
            cases.push((member, json!([without(declared(), member)])));
        }
        for (what, list) in cases {
            assert!(read(list).is_err(), "{what}");
        }

        let text = serde_json::to_string(&json!([declared()])).unwrap();
        let repeated = text.replacen("\"local\":true", "\"local\":true,\"local\":true", 1);
        assert_ne!(repeated, text);
        assert!(serde_json::from_str::<CompiledOptions>(&repeated).is_err());
        let repeated_choice =
            text.replacen("\"id\":\"short\"", "\"id\":\"short\",\"id\":\"brief\"", 1);
        assert_ne!(repeated_choice, text);
        assert!(serde_json::from_str::<CompiledOptions>(&repeated_choice).is_err());
    }

    fn flat(name: &str) -> PreviewDraft {
        let draft = FlatDraft {
            capabilities: vec![],
            extends: None,
            flows: vec![],
            options: vec![],
            prompt: "Sort.".into(),
            skills: vec![],
            slug: slug(name),
            summary: "Sorts the mail.".into(),
            title: "Sorter".into(),
        };
        PreviewDraft::Flat(FlatPreview::new(draft, None).unwrap())
    }

    #[test]
    fn a_flat_drafts_local_options_are_its_slugs() {
        let options = read(json!([inherited(), overridden(), declared()])).unwrap();
        assert!(options.fits(&flat("sorter")));
        assert!(!options.fits(&flat("stamp")));
        let bases_only = read(json!([inherited()])).unwrap();
        assert!(bases_only.fits(&flat("stamp")));
        // A stored preview names its kept version by digest only.
        let stored =
            PreviewDraft::Stored(StoredPreview::of(Digest::parse(&"a".repeat(64)).unwrap()));
        assert!(options.fits(&stored));
    }
}
