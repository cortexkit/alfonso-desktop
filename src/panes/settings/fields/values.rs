//! The page of a setting with many values: each value on one white card,
//! what the person can do with it, and the way to add one. A key the
//! module ships returns to the module's value with its arrow; a key or an
//! item the person added has a bin that takes it out at once.

use alfonso_core::panes::settings::editing::complete_add::Place;
use alfonso_core::panes::settings::media_limits;

use super::super::sheet;
use super::*;
use crate::state::InWindow;
use crate::ui::scale::{S4, S6, S8, S10, S12, S16, SETTINGS_KEY, SETTINGS_ROW_MIN};

/// How tall one value's row is on a setting's own page: the same height as
/// any row there.
const VALUE_PITCH: f32 = SETTINGS_ROW_MIN;

/// The values of the setting at `path` on its own page, for the module and
/// level of `key`. `field` is what the schema declares there. Inside a
/// map's entries or a list's items its pointer is relative to the entry
/// or item, so only `path` says whose values these are: it names every
/// entry on the way, escaped as a JSON pointer.
pub(in crate::panes::settings) fn values(
    s: &App,
    window: WindowId,
    key: &DraftKey,
    pane: u64,
    width: f32,
    field: &Field,
    path: &str,
) -> El {
    let view = View {
        s,
        window,
        key,
        pane,
        width,
    };
    let Some(marks) = view.level_line(field, path, rows::RowRole::Field(forms::Position::Row))
    else {
        return el();
    };
    let value = match &marks.preview {
        rows::Preview::Value(value) => value.as_ref(),
        rows::Preview::ReadingAbove => None,
    };
    // A value the reply left out, or one this setting doesn't take, has no
    // values to list and nothing to change: never an empty list.
    let usable = marks.tag.as_ref().is_none_or(rows::Tag::usable);
    let enabled = view.writable(path) && marks.preview.notice().is_none() && usable;
    let form = forms::form(field, forms::Position::Row);
    // Only a setting that is itself one of a table's columns draws the
    // table. A map inside an entry may carry the same mark, but the
    // table's columns are settings the module's page lists, not the
    // entry's own map.
    let table_id = forms::table_at(&view.schema().fields, field, path);
    let body = match (form, table_id) {
        _ if !usable => el(),
        (_, Some(id)) => table(s, window, key, pane, width, path, id),
        // A preferred account order that is routing's keeps to the order's
        // own rules ahead of any list's: no typed item, and no change at
        // all where routing only declares it.
        _ if super::super::routing::order_rule(s, key, path) != OrderRule::Generic => {
            view.account_order(path, enabled)
        }
        (forms::Form::Map(map), None) => view.map(field, path, map, value, enabled),
        (forms::Form::List(scalar), None) => view.list(field, path, scalar, value, enabled),
        _ => view.read_only(field, value),
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .children(
            marks
                .preview
                .notice()
                .or(marks.change_at)
                .map(|why| secondary(why, &s.palette)),
        )
        // Where the values stand: whose they are, that they are changed,
        // or why there are none to use.
        .children(
            marks
                .tag
                .as_ref()
                .and_then(|tag| tag_of(s, Some(tag)))
                .map(|tag| row().min_w(0.).child(tag)),
        )
        .children(view.why_none(marks.tag.as_ref(), path))
        // What a routing list holds here and what it comes to.
        .children(
            super::super::routing::list_lines(s, key, path)
                .into_iter()
                .map(|line| secondary(line, &s.palette)),
        )
        .children(view.issue(path).map(|why| danger(why, &s.palette)))
        .child(body)
}

/// A setting's values as one card in a virtual list: `count` rows keyed
/// by `key_of`, each drawn by `draw` on its piece of the card.
pub(super) fn card(
    list: String,
    count: usize,
    key_of: impl Fn(usize) -> String + 'static,
    draw: impl Fn(&App, usize) -> El + 'static,
) -> El {
    col()
        .key(list)
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            VALUE_PITCH,
            move |_: &App, i| key_of(i).into(),
            move |s, i| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Settings.built();
                super::super::frame(draw(s, i), super::super::Edge::at(i, count), &s.palette)
            },
        )
}

/// The words for a setting that holds no values: "None" for an empty list
/// or map, "Not set" for one no one has set, never the one for the other.
fn empty(p: &Palette, set: bool, pane: u64) -> El {
    super::super::frame(
        row()
            .w_full()
            .min_w(0.)
            .px(super::super::row_room(pane).0)
            .min_h(VALUE_PITCH)
            .center_y()
            .child(secondary(
                if set {
                    words::EMPTY_MAP
                } else {
                    rules::NOT_SET
                },
                p,
            )),
        super::super::Edge::at(0, 1),
        p,
    )
}

/// How a map keyed by models shows one of its entries: by the model's
/// name where the catalog gives one no other entry shares, and with a
/// percentage's unit after its value.
#[derive(Clone)]
struct ModelEntry {
    label: Option<models::page::Label>,
    percent: bool,
}

impl View<'_> {
    fn map(
        &self,
        field: &Field,
        path: &str,
        map: forms::Map<'_>,
        value: Option<&Value>,
        enabled: bool,
    ) -> El {
        if map.model_keys && !matches!(map.entry(), forms::Form::Object | forms::Form::Switches) {
            return self.model_map(field, path, map, value, enabled);
        }
        let window = self.window;
        let p = &self.s.palette;
        // The key that covers every key the map doesn't name comes first.
        let mut names: Vec<String> = rows::map_keys(field, value)
            .into_iter()
            .map(str::to_owned)
            .collect();
        names.sort_by_key(|name| name != rows::EVERY_OTHER);
        let names = Rc::new(names);
        let keys = names.clone();
        let parent = path.to_owned();
        let at = parent.clone();
        let key = self.key.clone();
        let template = map.value.clone();
        let entries = matches!(map.entry(), forms::Form::Object | forms::Form::Switches);
        let (pane, width) = (self.pane, self.width);
        let count = names.len();
        let list = if count == 0 {
            (field.children.is_empty()).then(|| empty(p, value.is_some(), self.pane))
        } else {
            Some(card(
                format!("settings-map-{pane}-{path}"),
                count,
                move |i| row_key(pane, &editing::join(&at, &keys[i])),
                move |s, i| {
                    let name = &names[i];
                    let path = editing::join(&parent, name);
                    let view = View {
                        s,
                        window,
                        key: &key,
                        pane,
                        width,
                    };
                    if entries {
                        view.entry(&template, &path, name)
                    } else {
                        view.key_row(&template, &path, name, None)
                    }
                },
            ))
        };
        col()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .children((!field.children.is_empty()).then(|| self.members(field, path)))
            .children(list)
            .children(
                (enabled && value_template_allows(map.value, self.key))
                    .then(|| self.add_entry(path))
                    .flatten(),
            )
    }

    /// The way to add an entry to the map at `path`, whose entries hold more
    /// than one value: its Add sheet, or for a map keyed by models the model
    /// dialog, which leads on to that sheet with the model as the new key.
    fn add_entry(&self, path: &str) -> Option<El> {
        if self.key.part == DraftPart::Module
            && editing::model_keys::takes_entries(self.schema(), self.key, path)
        {
            let target = models::Target::Entry;
            let add = models::add(self.s, self.key, self.pane, path, target);
            return Some(row().child(add));
        }
        self.add_sheet(path, Place::Map(path))
    }

    /// A map keyed by models on its own page: the entry for every model
    /// without its own first, on a card of its own; then the heading over
    /// the models' own entries, with the button that adds one at its
    /// right, and their card. A map the model choice can't add to, as its
    /// values aren't numbers, menus or switches it can edit, offers no Add
    /// of any kind, while its entries still edit as before.
    fn model_map(
        &self,
        field: &Field,
        path: &str,
        map: forms::Map<'_>,
        value: Option<&Value>,
        enabled: bool,
    ) -> El {
        let p = &self.s.palette;
        let (window, pane, width) = (self.window, self.pane, self.width);
        let mut names: Vec<String> = rows::map_keys(field, value)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let default = names
            .iter()
            .position(|name| name == rows::EVERY_OTHER)
            .map(|at| names.remove(at));
        let columns = editing::model_keys::model_columns(self.schema(), &self.key.level, path);
        let percent = columns
            .as_ref()
            .is_some_and(|columns| matches!(columns.as_slice(), [column] if column.percent));
        let can_add = enabled && value_template_allows(map.value, self.key) && columns.is_some();
        let labels = models::page::labels(&self.s.data.model_names, &names);
        let entries: Rc<Vec<(String, ModelEntry)>> = Rc::new(
            names
                .into_iter()
                .zip(labels)
                .map(|(name, label)| (name, ModelEntry { label, percent }))
                .collect(),
        );
        let template = Rc::new(map.value.clone());
        let key = Rc::new(self.key.clone());
        let parent = Rc::new(path.to_owned());
        let card_of = |list: String, entries: Rc<Vec<(String, ModelEntry)>>| {
            let (keys, at) = (entries.clone(), parent.clone());
            let (template, key, parent) = (template.clone(), key.clone(), parent.clone());
            card(
                list,
                entries.len(),
                move |i| row_key(pane, &editing::join(&at, &keys[i].0)),
                move |s, i| {
                    let (name, entry) = &entries[i];
                    let view = View {
                        s,
                        window,
                        key: &key,
                        pane,
                        width,
                    };
                    view.key_row(&template, &editing::join(&parent, name), name, Some(entry))
                },
            )
        };
        let default_card = default.map(|name| {
            card_of(
                format!("settings-map-default-{pane}-{path}"),
                Rc::new(vec![(
                    name,
                    ModelEntry {
                        label: None,
                        percent,
                    },
                )]),
            )
        });
        let overrides = if entries.is_empty() {
            empty(p, value.is_some(), pane)
        } else {
            card_of(format!("settings-map-{pane}-{path}"), entries)
        };
        let toolbar = row()
            .key(format!("settings-overrides-{pane}-{path}"))
            .w_full()
            .min_w(0.)
            .gap(S12)
            .center_y()
            .pt(if default_card.is_some() { S16 } else { 0. })
            .child(
                models::page::heading(p).key(format!("settings-overrides-heading-{pane}-{path}")),
            )
            .child(el().grow(1.))
            .children(
                can_add
                    .then(|| models::add(self.s, self.key, self.pane, path, models::Target::Keys)),
            );
        col()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .children((!field.children.is_empty()).then(|| self.members(field, path)))
            .children(default_card)
            .child(toolbar)
            .child(overrides)
    }

    /// One key of a map of plain values: its name, the caption for the key
    /// that covers every other or where an inherited key comes from, its
    /// value, and its arrow back to the module's value or its bin.
    fn key_row(&self, field: &Field, path: &str, name: &str, model: Option<&ModelEntry>) -> El {
        let Some(marks) = self.level_line(field, path, rows::RowRole::Field(forms::Position::Row))
        else {
            return el();
        };
        let s = self.s;
        let p = &s.palette;
        // Voice and Media's request limits name each key by its provider,
        // and say when Voice and Media serves that provider no more.
        let limit = path
            .rsplit_once('/')
            .filter(|(map, _)| media_limits::is_limits(&self.key.module_id, map))
            .map(|_| media_limits::limit(s.data.module_names.media_providers_drawn(), name));
        let shown = limit.as_ref().map_or(name, |limit| limit.name.as_str());
        let value = match &marks.preview {
            rows::Preview::Value(value) => value.as_ref(),
            rows::Preview::ReadingAbove => None,
        };
        let usable = marks.tag.as_ref().is_none_or(rows::Tag::usable);
        let enabled = self.writable(path) && marks.preview.notice().is_none() && usable;
        let control = match forms::form(field, forms::Position::Row) {
            // A value the reply wrote wrong is never shown as the key's.
            _ if !usable => el(),
            forms::Form::Scalar(kind) if enabled => {
                self.scalar(field, path, shown, (value, false), kind, None)
            }
            _ => value_text(field, value, p),
        };
        // The tag beside the value says whose it is; the key that covers
        // every other key says so too.
        let caption = marks
            .preview
            .notice()
            .map(str::to_owned)
            .or_else(|| {
                (name == rows::EVERY_OTHER).then(|| match model {
                    Some(model) => models::page::default_caption(model.percent).into(),
                    None => rows::every_other_caption(false).into(),
                })
            })
            .or_else(|| {
                limit
                    .as_ref()
                    .filter(|limit| limit.not_served)
                    .map(|_| media_limits::words::NOT_SERVED.into())
            });
        // A percentage's value reads with its unit.
        let unit = (usable && model.is_some_and(|model| model.percent))
            .then(|| text("%").font(scale::BODY).color(p.ink_2));
        let tag = tag_of(s, marks.tag.as_ref());
        // A key a level above holds goes back to that value with its arrow;
        // a key only this level holds goes with its bin. A key whose value
        // is a map has no arrow, so its bin stays even where a level above
        // holds the key, as an entry of named settings keeps its Remove.
        let whole = matches!(
            forms::form(field, forms::Position::Row),
            forms::Form::Map(_)
        );
        let tail = if !enabled {
            el().w(26.)
        } else if marks.remove && (!marks.falls_back || whole) {
            self.bin(path, shown)
        } else if let Some(arrow) = marks
            .clear
            .filter(|_| marks.falls_back)
            .map(Arrow::Clear)
            .or(marks.reset.filter(|_| !marks.dot).map(Arrow::Reset))
        {
            self.arrow(field, path, shown, arrow)
        } else {
            el().w(26.)
        };
        let changed = self.changed(path);
        let folded = super::super::fit(self.pane).folded;
        // A provider's name reads as words; any other key as the code it is.
        let key_words = if limit.is_some() {
            line(shown, SETTINGS_KEY, REGULAR, p.ink)
        } else {
            mono(name, SETTINGS_KEY, p.ink)
        };
        let line_row = row()
            .w_full()
            .min_w(0.)
            .min_h(VALUE_PITCH)
            .pl(if folded { FOLDED_ROW_START } else { 13. })
            .pr(if folded { S12 } else { S16 })
            .gap(S12)
            .center_y();
        let caption = caption.map(|caption| {
            line(caption, 12., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        });
        // A model's entry reads by the model's name, the entry for every
        // other model as Default; any other key by its exact name, or by
        // its provider's name on Voice and Media's request limits.
        let line_row = match model {
            Some(model) => line_row.child(
                row()
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .gap(S12)
                    .center_y()
                    .child(if name == rows::EVERY_OTHER {
                        models::page::default_title(p)
                    } else {
                        models::page::entry_title(p, name, model.label.as_ref())
                    })
                    .children(caption),
            ),
            None => line_row
                .child(key_words.min_w(0.).grow(1.).shrink().truncate())
                .children(caption),
        }
        .children(tag)
        .child(control)
        .children(unit)
        .child(tail);
        let body = col()
            .w_full()
            .min_w(0.)
            .child(line_row)
            .children(self.issue(path).map(|why| danger(why, p).px(S16).pb(S8)))
            .children(
                self.why_none(marks.tag.as_ref(), path)
                    .map(|why| why.px(S16).pb(S8)),
            );
        washed(body, changed, p)
            .key(row_key(self.pane, path))
            .role("group")
            .label(shown)
    }

    /// A bin that takes a key out at once. The row goes, so the keyboard
    /// moves to the button that adds one.
    fn bin(&self, path: &str, name: &str) -> El {
        let target = self.target(path);
        let pane = self.pane;
        let parent = path
            .rsplit_once('/')
            .map_or("", |(parent, _)| parent)
            .to_owned();
        activate(
            icon_button(bin_icon(), &self.s.palette).label(words::remove_named(name)),
            format!("settings-remove-{pane}-{path}"),
            move |s, tx| {
                act_stage(s, tx.window_key(), &target, EditAction::Remove);
                crate::ui::focus_when_shown(tx, control_key(pane, &parent));
            },
        )
    }

    /// The button inside an opened entry of a map of named settings that
    /// takes the whole entry out: removing an entry is done from its own
    /// settings, not from the list of entries. The entry goes, so the
    /// keyboard moves to the button that adds one.
    fn remove_entry(&self, path: &str, name: &str) -> El {
        let target = self.target(path);
        let pane = self.pane;
        let parent = path
            .rsplit_once('/')
            .map_or("", |(parent, _)| parent)
            .to_owned();
        let label = words::remove_named(name);
        row().min_w(0.).pt(S4).child(activate(
            command(&self.s.palette, &label, Weight::Plain, Size::Compact, true),
            format!("settings-remove-{pane}-{path}"),
            move |s, tx| {
                act_stage(s, tx.window_key(), &target, EditAction::Remove);
                crate::ui::focus_when_shown(tx, control_key(pane, &parent));
            },
        ))
    }

    /// One entry of a map of named settings, folded open with its chevron.
    fn entry(&self, field: &Field, path: &str, name: &str) -> El {
        let Some(marks) = self.level_line(field, path, rows::RowRole::Entry) else {
            return el();
        };
        let p = &self.s.palette;
        let entry = (self.key.clone(), path.to_owned());
        let open = self.own().open_entries.contains(&entry);
        // A task routing knows by name shows that name, its exact id
        // beside it; any other entry shows its key as it is.
        let task = super::super::routing::task_title(self.s, self.key, path, name);
        let face = row()
            .role("button")
            .label(task.map_or_else(|| name.to_owned(), |task| format!("{task}, {name}")))
            .focusable(true)
            .expanded(open)
            .cursor(Cursor::Pointer)
            .min_w(0.)
            .grow(1.)
            .shrink()
            .gap(S8)
            .center_y()
            .child(
                icon(
                    if open {
                        &crate::icons::CHEVRON_DOWN
                    } else {
                        &crate::icons::CHEVRON_RIGHT
                    },
                    13.,
                    p.ink_3,
                )
                .a11y_hidden(),
            )
            .children(task.map(|task| {
                super::super::toolbar::styled(task, scale::LABEL, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate()
            }))
            .child(
                mono(name, 13., if task.is_some() { p.ink_3 } else { p.ink })
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            );
        let toggle = activate(face, control_key(self.pane, path), move |s, tx| {
            let window = s.windows.id_of(tx.window_key());
            crate::panes::settings::places::open_entry(s, window, &entry, !open);
        });
        let changed = self.changed(path);
        // As far from the card's edges as a setting's own row, and as tall.
        let folded = super::super::fit(self.pane).folded;
        washed(
            col()
                .w_full()
                .min_w(0.)
                .min_h(SETTINGS_ROW_MIN)
                .justify_center()
                .pl(if folded { FOLDED_ROW_START } else { 13. })
                .pr(if folded { S12 } else { S16 })
                .py(S8)
                .gap(S4)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .min_h(28.)
                        .gap(S6)
                        .center_y()
                        .child(toggle),
                )
                .children(self.issue(path).map(|why| danger(why, p)))
                .children(open.then(|| self.members(field, path)))
                .children(
                    (open && marks.remove && self.writable(path))
                        .then(|| self.remove_entry(path, name)),
                ),
            changed,
            p,
        )
    }

    /// The values of a setting this app can't change yet, listed for
    /// reading, without controls.
    fn read_only(&self, field: &Field, value: Option<&Value>) -> El {
        let p = &self.s.palette;
        let items: Vec<String> = match value {
            Some(Value::Array(items)) => items.iter().map(rows::readable).collect(),
            Some(Value::Object(members)) => members
                .iter()
                .map(|(name, value)| format!("{name}: {}", rows::readable(value)))
                .collect(),
            Some(other) => vec![rows::readable(other)],
            None => Vec::new(),
        };
        let note = forms::form(field, forms::Position::Row);
        let why = match note {
            forms::Form::ReadOnly(why) => Some(why),
            _ => None,
        };
        let count = items.len();
        col()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .children(why.map(|why| secondary(why, p)))
            .child(if items.is_empty() {
                empty(p, value.is_some(), self.pane)
            } else {
                col()
                    .w_full()
                    .min_w(0.)
                    .children(items.into_iter().enumerate().map(|(i, item)| {
                        super::super::frame(
                            row()
                                .w_full()
                                .min_w(0.)
                                .min_h(VALUE_PITCH)
                                .px(S16)
                                .py(S10)
                                .center_y()
                                .child(
                                    line(&item, 13., REGULAR, p.ink)
                                        .label(&item)
                                        .min_w(0.)
                                        .wrap_anywhere()
                                        .selectable(true),
                                ),
                            super::super::Edge::at(i, count),
                            p,
                        )
                    }))
            })
    }

    /// The Add under the values of the setting at `path`, where the new
    /// value is typed in on the Add sheet rather than picked by a chooser of
    /// the setting's own (a model, a file or folder), which the callers draw
    /// ahead of this.
    ///
    /// Every setting whose new value is typed comes here, and the sheet
    /// tells apart those given a form of their own, by module and pointer,
    /// before its generic words (`sheet::grammar`). The rules a list's new
    /// items keep beyond their schema are core's (`editing::entry_rules`),
    /// so the sheet's Add and a change on the page are judged alike. Where
    /// the new entry needs an editor the sheet doesn't have, the opener is
    /// drawn disabled with the reason beside it.
    pub(super) fn add_sheet(&self, path: &str, place: Place<'_>) -> Option<El> {
        sheet::opener(
            &InWindow::new(self.s, self.window),
            self.pane,
            self.key,
            path,
            place,
        )
    }

    fn list(
        &self,
        field: &Field,
        path: &str,
        scalar: forms::Scalar,
        value: Option<&Value>,
        enabled: bool,
    ) -> El {
        let window = self.window;
        let Some(item) = field.items.as_deref() else {
            return el();
        };
        let p = &self.s.palette;
        // A list inside another list's item is written whole with the list
        // around it, which this scope may not be able to hold.
        let refusal = self.list_refusal(path);
        let editable = enabled && value_template_allows(item, self.key) && refusal.is_none();
        let count = value.and_then(Value::as_array).map_or(0, Vec::len);
        let (pane, width) = (self.pane, self.width);
        let ordered = forms::ordered(field);
        let parent = path.to_owned();
        let at = parent.clone();
        let key = self.key.clone();
        let item = item.clone();
        let label = rules::label_of(field);
        // A list of models or of paths adds through its own chooser, ahead
        // of the sheet.
        let picks = self.key.part == DraftPart::Module && Kind::of(path, &item).is_some();
        let add = editable
            .then(|| match scalar {
                _ if picks || scalar == forms::Scalar::Model => Some(models::add(
                    self.s,
                    &key,
                    pane,
                    path,
                    models::Target::Append,
                )),
                forms::Scalar::Path(kind) => {
                    let key = key.clone();
                    let list = path.to_owned();
                    Some(activate(
                        command(
                            p,
                            paths::add_words(kind),
                            Weight::Plain,
                            Size::Compact,
                            true,
                        ),
                        control_key(pane, path),
                        move |s, tx| {
                            paths::pick(s, tx, pane, &key, &list, kind, paths::Target::Append);
                        },
                    ))
                }
                _ => self.add_sheet(path, Place::List(path)),
            })
            .flatten();
        let items = card(
            format!("settings-list-{pane}-{path}"),
            count,
            move |i| row_key(pane, &item_path(&at, i)),
            move |s, i| {
                let path = item_path(&parent, i);
                let title = format!("{label}, {}", i + 1);
                let view = View {
                    s,
                    window,
                    key: &key,
                    pane,
                    width,
                };
                let p = &s.palette;
                // A kept item reads the current draft. The list's build
                // may have supplied its index before the value was moved.
                let line =
                    view.level_line(&item, &path, rows::RowRole::Field(forms::Position::Row));
                let tag = line.as_ref().and_then(|line| line.tag.clone());
                let value = line.and_then(|line| match line.preview {
                    rows::Preview::Value(value) => value,
                    rows::Preview::ReadingAbove => None,
                });
                // An item the reply wrote wrong has no control and shows no
                // value, as a setting's own row doesn't: its tag says it is
                // unavailable, and the line under it how to read it again.
                let usable = tag.as_ref().is_none_or(rows::Tag::usable);
                let control = if !usable {
                    tag_of(s, tag.as_ref()).unwrap_or_else(el)
                } else if editable {
                    view.scalar(
                        &item,
                        &path,
                        &title,
                        (value.as_ref(), false),
                        scalar,
                        Some((&parent, i, count, ordered)),
                    )
                } else {
                    value_text(&item, value.as_ref(), p)
                };
                let drawn = view.target(&path).item(value.clone());
                let reorder: Reorder = (drawn.clone(), parent.clone(), i, count, pane);
                let handle = (ordered && editable).then(|| reorder_handle(p, reorder.clone()));
                let moves = if ordered && editable {
                    move_buttons(p, &reorder, &title)
                } else {
                    Vec::new()
                };
                let remove = editable.then(|| {
                    let parent = parent.clone();
                    activate(
                        icon_button(bin_icon(), p).label(words::remove_named(&title)),
                        format!("settings-item-remove-{pane}-{path}"),
                        move |s, tx| {
                            act(s, tx.window_key(), &drawn, |draft| {
                                draft.list_edit(&parent, editing::ListEdit::Remove(i))
                            });
                            crate::ui::focus_when_shown(tx, control_key(pane, &parent));
                        },
                    )
                });
                // As far from the card's edges as a setting's own row.
                let (side, _) = super::super::row_room(pane);
                col()
                    .w_full()
                    .min_w(0.)
                    .px(side)
                    .child(
                        row()
                            .w_full()
                            .min_w(0.)
                            .min_h(VALUE_PITCH)
                            .gap(S8)
                            .center_y()
                            .children(handle)
                            .child(control)
                            .child(el().grow(1.))
                            .children(moves)
                            .children(remove),
                    )
                    .children(view.issue(&path).map(|why| danger(why, p).pb(S8)))
                    .children(view.why_none(tag.as_ref(), &path).map(|why| why.pb(S8)))
                    .key(row_key(pane, &path))
            },
        );
        col()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .children(refusal.map(|why| secondary(why, p)))
            .child(if count > 0 {
                items
            } else {
                empty(p, value.is_some(), pane)
            })
            .children(add.map(|add| row().child(add)))
    }
}
