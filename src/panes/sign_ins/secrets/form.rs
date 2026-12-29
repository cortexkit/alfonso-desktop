use alfonso_core::sign_ins::secrets::{self as rules, Kind};
use alfonso_core::wire::sealed::SecretText;
use alfonso_core::wire::secrets::{HostRule, Put, PutScope, PutValues};
use rune::{El, Key, Mods, TextEdit, Tx, col, row};

use super::{Question, cancel, draw, driver};
use crate::panes::sign_ins::{
    list::{button, command},
    note,
    session::{DISMISSES, ENDS, action, field_line, input, input_row},
};
use crate::ui::action::{Size, Weight};
use crate::ui::choice_card::{Card, Mark, choice_card};
use crate::ui::scale::{QUESTION, RADIUS_CONTROL, S2, S8};
use crate::{
    panes::flows::line,
    state::App,
    ui::{REGULAR, SEMIBOLD},
};

pub(super) const STORE: &str = "secrets-store";
pub(super) const NAME: &str = "secrets-name";
pub(super) const VALUE: &str = "secrets-value";
pub(super) const USERNAME: &str = "secrets-username";
pub(super) const CODE: &str = "secrets-code-link";
/// The line under a host that says why it can't be used.
pub(super) const HOST_PROBLEM: &str = "secrets-host-problem";

#[derive(Default)]
pub(super) struct Destination {
    pub(super) host: TextEdit,
    pub(super) path: TextEdit,
}

#[derive(Default)]
enum Place {
    #[default]
    Bearer,
    Basic,
    Header,
    Query,
    Json,
}

const PLACES: [&str; 5] = [
    "Authorization: Bearer",
    "Sign in with this token",
    "A named header",
    "A query parameter",
    "A field in a JSON body",
];

pub(super) struct Form {
    pub(super) kind: Kind,
    pub(super) name: TextEdit,
    pub(super) hosts: Vec<Destination>,
    pub(super) site: TextEdit,
    pub(super) value: TextEdit,
    pub(super) user: TextEdit,
    pub(super) code: TextEdit,
    place: Place,
    choosing_place: bool,
    qualifier: TextEdit,
    pub(super) problem: Option<String>,
    /// Why the vault wouldn't take one of `hosts`, by its place there. It
    /// stands under that field, and `problem` under the whole form.
    pub(super) host_problem: Option<(usize, &'static str)>,
    /// The service key's field has been left, or Save was pressed on a short
    /// key: its length may be said. False while typing for the first time.
    key_touched: bool,
    /// `problem` holds the too-short line (not another field's or the
    /// vault's refusal), so editing can clear it as soon as key is long enough.
    length_problem: bool,
    /// Whether a password for sudo is offered. The form stores only on the
    /// computer it is open on, and on Windows no Fonso runs sudo, so such a
    /// password could never be used there.
    pub(super) sudo: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            kind: Kind::AgentApiKey,
            name: TextEdit::default(),
            hosts: vec![Destination::default()],
            site: TextEdit::default(),
            value: TextEdit::default().secure(),
            user: TextEdit::default(),
            code: TextEdit::default().secure(),
            place: Place::Bearer,
            choosing_place: false,
            qualifier: TextEdit::default(),
            problem: None,
            host_problem: None,
            key_touched: false,
            length_problem: false,
            sudo: !cfg!(windows),
        }
    }
}

/// Why the form can't be stored as it is.
#[derive(Debug)]
pub(super) struct Refused {
    words: &'static str,
    /// The field in [`Form::hosts`] it is about; none for any other.
    host: Option<usize>,
}

impl From<&'static str> for Refused {
    fn from(words: &'static str) -> Self {
        Self { words, host: None }
    }
}

fn clear(edit: &mut TextEdit, secure: bool) {
    drop(SecretText::new(std::mem::take(&mut edit.text)));
    *edit = if secure {
        TextEdit::default().secure()
    } else {
        TextEdit::default()
    };
}

impl Form {
    pub(super) fn clear_values(&mut self) {
        clear(&mut self.value, true);
        clear(&mut self.code, true);
        clear(&mut self.user, false);
    }

    fn take_values(&mut self) -> PutValues {
        let values = PutValues::new(
            std::mem::take(&mut self.value.text),
            std::mem::take(&mut self.user.text),
            std::mem::take(&mut self.code.text),
        );
        self.clear_values();
        values
    }

    /// What the form would store. `takes_ports` is whether this computer's
    /// vault takes a key for a port or an IP address.
    pub(super) fn put(&self, takes_ports: bool) -> Result<Put, Refused> {
        let name = self.name.text.trim();
        if name.len() > 64 {
            return Err("A secret’s name can be at most 64 characters long.".into());
        }
        if !name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(
                "A secret’s name must start with a letter or digit and use only letters, digits, dots, underscores and hyphens."
                    .into(),
            );
        }
        match self.kind {
            Kind::AgentApiKey => self.api_key(name, takes_ports),
            Kind::SiteLogin => Ok(rules::site_login(
                name,
                &self.site.text,
                &self.user.text,
                &self.value.text,
                &self.code.text,
            )?),
            Kind::LocalProgram => Ok(rules::sudo_password(name, &self.value.text)?),
            Kind::Unknown => unreachable!("the Add form offers only known kinds"),
        }
    }

    /// Whether this form saves a service key the vault's usability rule
    /// applies to: an API key that isn't a Basic sign-in. Website sign-ins,
    /// Basic sign-ins and sudo passwords are never checked for this length.
    pub(super) fn service_key(&self) -> bool {
        self.kind == Kind::AgentApiKey && !matches!(self.place, Place::Basic)
    }

    /// Shows why the form can't be stored: under the host it is about, or
    /// under the form.
    pub(super) fn show(&mut self, refused: Refused) {
        self.host_problem = refused.host.map(|at| (at, refused.words));
        self.problem = refused.host.is_none().then(|| refused.words.to_owned());
    }

    /// The vault refused a put and its words are to be shown as they are.
    pub(super) fn refused(&mut self, words: String) {
        self.host_problem = None;
        self.problem = Some(words);
        self.length_problem = false;
        self.key_touched = false;
    }

    fn sync_key_length(&mut self) {
        let short = self.service_key()
            && self.key_touched
            && self.value.text.len() < rules::MIN_SERVICE_KEY_BYTES;
        if short {
            self.problem = Some(rules::TOO_SHORT.to_owned());
            self.length_problem = true;
        } else if self.length_problem {
            self.problem = None;
            self.length_problem = false;
        }
    }

    /// The service key's field lost the keyboard. An untouched empty field
    /// says nothing on the way out; a short key typed into it says why.
    pub(super) fn key_left(&mut self) {
        if self.service_key() && !self.value.text.is_empty() {
            self.key_touched = true;
            self.sync_key_length();
        }
    }

    fn key_edited(&mut self) {
        if self.length_problem || self.key_touched {
            self.sync_key_length();
        }
    }

    /// A Save press with a short service key stops here and says why.
    fn stop_short_key(&mut self) -> bool {
        if self.service_key() && self.value.text.len() < rules::MIN_SERVICE_KEY_BYTES {
            self.key_touched = true;
            self.sync_key_length();
            true
        } else {
            false
        }
    }

    fn api_key(&self, name: &str, takes_ports: bool) -> Result<Put, Refused> {
        if self.value.text.is_empty() {
            return Err("The key is empty.".into());
        }
        if !matches!(self.place, Place::Basic)
            && self.value.text.len() < rules::MIN_SERVICE_KEY_BYTES
        {
            return Err(rules::TOO_SHORT.into());
        }
        if self.value.text.len() > 8_192 {
            return Err("A key can be at most 8,192 bytes long.".into());
        }
        let mut places = Vec::new();
        for (at, field) in self.hosts.iter().enumerate() {
            let about_host = |words| Refused {
                words,
                host: Some(at),
            };
            let place = rules::key_place(&field.host.text, takes_ports).map_err(about_host)?;
            // A path typed with the address is the same as one in its own
            // field, and stands there only once.
            let prefix = match (field.path.text.trim(), place.path) {
                (typed, "") => typed,
                ("", with_host) => with_host,
                _ => {
                    return Err(about_host(
                        "The path is written twice. Leave it in one of the two fields.",
                    ));
                }
            };
            if prefix.len() > 1024 {
                return Err("The path prefix is too long.".into());
            }
            if !prefix.is_empty()
                && (!prefix.starts_with('/')
                    || prefix.ends_with('/')
                    || prefix.contains("//")
                    || prefix.split('/').any(|part| matches!(part, "." | "..")))
            {
                return Err(
                    "A path prefix must start with /, must not end with /, and can’t contain . or .. segments."
                        .into(),
                );
            }
            let rule = HostRule {
                host: place.host,
                path_prefix: (!prefix.is_empty()).then(|| prefix.into()),
                port: place.port,
            };
            if places.contains(&rule) {
                return Err(
                    "Up to 8 different hosts. A wildcard is *. followed by a domain, such as *.example.com."
                        .into(),
                );
            }
            places.push(rule);
        }
        Ok(Put {
            name: name.into(),
            scope: PutScope::AgentApiKey {
                rules: places,
                location: self.location()?,
            },
        })
    }

    fn location(&self) -> Result<String, &'static str> {
        let value = self.qualifier.text.trim();
        let prefix = match self.place {
            Place::Bearer => return Ok("authorization_bearer".into()),
            Place::Basic => {
                if value.is_empty() {
                    return Err("Enter the sign-in user.");
                }
                if value.len() > 128 {
                    return Err("The user can be at most 128 characters.");
                }
                if !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._@+-".contains(&b))
                {
                    return Err("Use only letters, numbers and . _ @ + - in the user.");
                }
                "authorization_basic"
            }
            Place::Header => {
                if value.len() > 64 {
                    return Err("A header name can be at most 64 characters long.");
                }
                if value.is_empty()
                    || !value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
                {
                    return Err(
                        "A header name can use only letters, digits and the punctuation HTTP allows in a name.",
                    );
                }
                if ["Host", "Cookie", "Content-Length", "Authorization"]
                    .iter()
                    .any(|name| value.eq_ignore_ascii_case(name))
                {
                    return Err(
                        "The key can’t go in the Host, Cookie, Content-Length or Authorization header. The vault refuses those names.",
                    );
                }
                "header"
            }
            Place::Query => {
                if value.len() > 64 {
                    return Err("A query parameter name can be at most 64 characters long.");
                }
                if value.is_empty()
                    || !value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                {
                    return Err(
                        "A query parameter name can use only letters, digits, dots, underscores and hyphens.",
                    );
                }
                "query"
            }
            Place::Json => {
                if value.len() > 256 {
                    return Err("A JSON pointer can be at most 256 characters long.");
                }
                if !value.starts_with('/')
                    || value.chars().any(char::is_control)
                    || value
                        .split('~')
                        .skip(1)
                        .any(|part| !part.starts_with(['0', '1']))
                {
                    return Err(
                        "A JSON pointer must start with /, use printable characters, and write ~ as ~0 and / as ~1.",
                    );
                }
                "json_pointer"
            }
        };
        Ok(format!("{prefix}:{value}"))
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        self.clear_values();
    }
}

pub(super) fn start(s: &mut App, tx: &mut Tx) {
    let page = &mut s.panes.sign_ins.secrets;
    if page.add.is_none() && page.book.writable() && !page.busy && !page.waits() {
        page.add = Some(Form::default());
        page.question = None;
        crate::ui::focus(tx, NAME);
    }
}

fn ask_store(s: &mut App, tx: &mut Tx) {
    let result = driver::control(s, STORE, tx, |page, input| {
        let ports = page.book.takes_ports();
        if !page.book.writable() || input.gate.check_press(input.press, input.now).is_err() {
            return false;
        }
        let Some(form) = &mut page.add else {
            return false;
        };
        if form.stop_short_key() {
            return false;
        }
        match form.put(ports) {
            Ok(put) if page.book.entry(&put.name).is_none() => {
                form.problem = None;
                form.host_problem = None;
                page.question = Some(Question::Store(put));
                true
            }
            Ok(_) => {
                form.show(
                    "The computer already has a secret with this name. Choose another name.".into(),
                );
                false
            }
            Err(refused) => {
                form.show(refused);
                false
            }
        }
    });
    let form = s.panes.sign_ins.secrets.add.as_ref();
    let short_key = form.is_some_and(|form| form.length_problem);
    let host = form.and_then(|form| form.host_problem).map(|(at, _)| at);
    if result == Some(true) {
        draw::show_question(s, tx);
    } else if short_key {
        crate::ui::focus(tx, VALUE);
    } else if result == Some(false)
        && let Some(at) = host
    {
        crate::ui::focus(tx, format!("secrets-host-{at}"));
    }
}

fn confirm(s: &mut App, tx: &mut Tx) {
    let call = driver::control(s, draw::CONFIRM, tx, |page, input| {
        let ports = page.book.takes_ports();
        let (Some(Question::Store(put)), Some(form)) = (&page.question, &mut page.add) else {
            return None;
        };
        if form.put(ports).ok().as_ref() != Some(put) {
            return None;
        }
        page.book.put(put, || form.take_values(), input)
    })
    .flatten();
    if let Some(call) = call {
        s.panes.sign_ins.secrets.question = None;
        driver::send(s, driver::Call::Put(call), driver::Purpose::Store, tx);
    }
}

fn form_mut(s: &mut App) -> &mut Form {
    s.panes
        .sign_ins
        .secrets
        .add
        .as_mut()
        .expect("an editor belongs to an open form")
}

fn field(
    s: &App,
    edit: &TextEdit,
    key: String,
    label: &str,
    placeholder: &str,
    secret: bool,
    access: impl Fn(&mut Form) -> Option<&mut TextEdit> + 'static,
) -> El {
    field_inner(s, edit, key, label, placeholder, secret, false, access)
}

#[allow(clippy::too_many_arguments)]
fn field_inner(
    s: &App,
    edit: &TextEdit,
    key: String,
    label: &str,
    placeholder: &str,
    secret: bool,
    key_value: bool,
    access: impl Fn(&mut Form) -> Option<&mut TextEdit> + 'static,
) -> El {
    let page = &s.panes.sign_ins.secrets;
    let mut field = input(s, edit, &key, label, placeholder);
    if key == VALUE && page.preview.is_some() {
        field = field.autofocus();
    }
    if secret {
        field = field
            .secure()
            .a11y_value(alfonso_core::sign_ins::words::HIDDEN_VALUE);
    }
    if !page.busy && page.question.is_none() {
        if key_value {
            field = field
                .on_edit(move |s: &mut App| {
                    s.editor_or_spare(|s| {
                        let form = s.panes.sign_ins.secrets.add.as_mut()?;
                        form.key_edited();
                        Some(&mut form.value)
                    })
                })
                .on_focus_change(|s: &mut App, focused: bool, _: &mut Tx| {
                    if !focused && let Some(form) = s.panes.sign_ins.secrets.add.as_mut() {
                        form.key_left();
                    }
                });
        } else {
            field = field.on_edit(move |s: &mut App| {
                s.editor_or_spare(|s| s.panes.sign_ins.secrets.add.as_mut().and_then(&access))
            });
        }
    }
    let field = field.on_input_key(move |s: &mut App, event, tx| {
        if event.mods != Mods::default() {
            return false;
        }
        match event.key {
            Key::Enter if !tx.key_repeat() => ask_store(s, tx),
            Key::Escape if !tx.key_repeat() && !s.panes.sign_ins.secrets.busy => cancel(s, tx),
            Key::Enter | Key::Escape => {}
            _ => return false,
        }
        true
    });
    field_line(s, label, input_row(s, field))
}

pub(super) fn draw(s: &App, form: &Form, computer: &str) -> El {
    let page = &s.panes.sign_ins.secrets;
    let p = &s.palette;
    let mut panel = crate::panes::sign_ins::detail::panel_surface(s)
        .key("secrets-form")
        .role("group")
        .label("Add a secret")
        .w_full()
        .max_w(crate::panes::sign_ins::add::WIDTH)
        .child(line("Add a secret", 13., SEMIBOLD, p.ink).role("heading"))
        .child(kinds(s, form, computer));
    panel = panel.child(field(
        s,
        &form.name,
        NAME.into(),
        "Name",
        "Name, such as github",
        false,
        |f| Some(&mut f.name),
    ));
    match form.kind {
        Kind::AgentApiKey => {
            panel = panel.child(api_fields(s, form));
            panel = panel.child(field_inner(
                s,
                &form.value,
                VALUE.into(),
                "Key",
                "Key",
                true,
                true,
                |f| Some(&mut f.value),
            ));
            panel = panel.child(note(s, "Fonsos ask for it by this name. Leave the prefix empty to allow every path on the host."));
        }
        Kind::SiteLogin => {
            panel = panel.child(site_fields(s, form));
        }
        Kind::LocalProgram | Kind::Unknown => {
            panel = panel.child(field(
                s,
                &form.value,
                VALUE.into(),
                "Password",
                "Password",
                true,
                |f| Some(&mut f.value),
            ));
        }
    }
    panel = panel.child(note(s, "Fonsos never see it."));
    if let Some(problem) = &form.problem {
        panel = panel.child(
            line(problem, 12.5, REGULAR, p.danger)
                .key("secrets-form-problem")
                .min_w(0.)
                .wrap_anywhere()
                .role("status"),
        );
    }
    let tail = match &page.question {
        Some(Question::Store(put)) => draw::confirm_panel(
            s,
            &format!("Store {}?", put.name),
            None,
            "Store",
            false,
            confirm,
        ),
        _ => row()
            .gap(S8)
            .min_w(0.)
            .flex_wrap()
            .child(action(
                s,
                if page.busy { "Storing…" } else { "Store" },
                STORE,
                ENDS,
                Some("Return"),
                page.busy,
                ask_store,
            ))
            .child(action(
                s,
                "Cancel",
                "secrets-cancel-add",
                DISMISSES,
                Some("Esc"),
                page.busy,
                cancel,
            )),
    };
    panel.child(tail.key("secrets-form-tail"))
}

/// What kind of secret it is, as one choice: arrows move between the cards
/// and pick, and Tab stops only on the picked one. A click, Enter or Space on
/// a card picks it and moves the keyboard to the form's first field.
fn kinds(s: &App, form: &Form, computer: &str) -> El {
    let page = &s.panes.sign_ins.secrets;
    let free = !page.busy && page.question.is_none();
    let sudo = format!("Password for sudo on {computer}");
    let kinds = [
        (
            Kind::AgentApiKey,
            "API key",
            "A Fonso sends it to a website\u{2019}s API",
        ),
        (
            Kind::SiteLogin,
            "Site login",
            "A Fonso signs in to a website with it",
        ),
        (
            Kind::LocalProgram,
            sudo.as_str(),
            "A Fonso runs sudo on this computer",
        ),
    ];
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .role("radiogroup")
        .label("Kind")
        .focus_group()
        .children(
            kinds
                .into_iter()
                .filter(|(kind, ..)| form.sudo || *kind != Kind::LocalProgram)
                .map(|(kind, label, use_of_it)| {
                    let selected = kind == form.kind;
                    choice_card(
                        s,
                        Card {
                            key: format!("secrets-kind-{}", kind.wire_name()),
                            label,
                            detail: &[use_of_it.to_owned()],
                            mark: Mark::Radio(selected),
                            current: selected,
                            aside: None,
                            note: None,
                            danger: false,
                        },
                        move |s: &mut App, tx: &mut Tx| {
                            pick_kind(s, kind);
                            if editable(s) {
                                crate::ui::focus(tx, NAME);
                            }
                        },
                    )
                    .focusable(free)
                    .focus_selected(selected)
                    .on_focus_change(move |s: &mut App, focused, _| {
                        if focused {
                            pick_kind(s, kind);
                        }
                    })
                }),
        )
}

/// Makes the open form one for `kind`, without what was typed for another
/// kind.
fn pick_kind(s: &mut App, kind: Kind) {
    if !editable(s) || form_mut(s).kind == kind {
        return;
    }
    let form = form_mut(s);
    form.clear_values();
    form.kind = kind;
    form.problem = None;
    form.host_problem = None;
    form.key_touched = false;
    form.length_problem = false;
    form.choosing_place = false;
}

fn api_fields(s: &App, form: &Form) -> El {
    let mut group = col().min_w(0.).gap(S8);
    for (i, host) in form.hosts.iter().enumerate() {
        group = group
            .child(field(
                s,
                &host.host,
                format!("secrets-host-{i}"),
                "Used on",
                "api.example.com or *.example.com",
                false,
                move |f| f.hosts.get_mut(i).map(|host| &mut host.host),
            ))
            .children(
                form.host_problem
                    .filter(|(at, _)| *at == i)
                    .map(|(_, words)| {
                        // Under the field, not under its label.
                        rune::text(words)
                            .font(QUESTION)
                            .color(s.palette.danger)
                            .key(HOST_PROBLEM)
                            .ml(102.)
                            .min_w(0.)
                            .wrap_anywhere()
                            .role("status")
                    }),
            )
            .child(field(
                s,
                &host.path,
                format!("secrets-prefix-{i}"),
                "Path prefix",
                "Optional, such as /v1",
                false,
                move |f| f.hosts.get_mut(i).map(|host| &mut host.path),
            ));
        if i > 0 {
            group = group.child(
                command(
                    s,
                    "Remove",
                    Weight::Plain,
                    Size::Compact,
                    true,
                    move |s: &mut App, _: &mut Tx| {
                        if editable(s) && form_mut(s).hosts.get(i).is_some() {
                            let form = form_mut(s);
                            form.hosts.remove(i);
                            form.host_problem = None;
                        }
                    },
                )
                .key(format!("secrets-remove-host-{i}")),
            );
        }
    }
    if form.hosts.len() < 8 {
        group = group.child(
            row().min_w(0.).child(
                command(
                    s,
                    "Add another host",
                    Weight::Plain,
                    Size::Compact,
                    true,
                    |s: &mut App, tx: &mut Tx| {
                        if editable(s) && form_mut(s).hosts.len() < 8 {
                            let form = form_mut(s);
                            crate::ui::focus(tx, format!("secrets-host-{}", form.hosts.len()));
                            form.hosts.push(Destination::default());
                        }
                    },
                )
                .key("secrets-add-host"),
            ),
        );
    }
    let selected = match form.place {
        Place::Bearer => 0,
        Place::Basic => 1,
        Place::Header => 2,
        Place::Query => 3,
        Place::Json => 4,
    };
    let p = &s.palette;
    let picker = row()
        .key("secrets-placement")
        .role("button")
        .label(format!("Key goes: {}", PLACES[selected]))
        .expanded(form.choosing_place)
        .focusable(editable(s))
        .cursor(rune::Cursor::Pointer)
        .w(260.)
        .min_w(0.)
        .shrink()
        .h(34.)
        .gap(S8)
        .center_y()
        .justify_between()
        .px(9.)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .child(
            line(PLACES[selected], 13., REGULAR, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(crate::ui::icon(&crate::icons::CHEVRONS_UP_DOWN, 12., p.ink_3).a11y_hidden())
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if editable(s) {
                let form = form_mut(s);
                form.choosing_place = !form.choosing_place;
                if form.choosing_place {
                    crate::ui::focus(tx, format!("secrets-placement-{selected}"));
                }
            }
        });
    group = group.child(field_line(s, "Key goes", picker));
    if form.choosing_place {
        group = group.child(
            col()
                .role("group")
                .label("Place")
                .ml(102.)
                .gap(S2)
                .children(PLACES.into_iter().enumerate().map(|(i, label)| {
                    button(label, false)
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            if !editable(s) {
                                return;
                            }
                            let form = form_mut(s);
                            form.place = match i {
                                1 => Place::Basic,
                                2 => Place::Header,
                                3 => Place::Query,
                                4 => Place::Json,
                                _ => Place::Bearer,
                            };
                            form.qualifier = TextEdit::default();
                            form.sync_key_length();
                            form.choosing_place = false;
                            crate::ui::focus(
                                tx,
                                if i == 0 {
                                    "secrets-placement"
                                } else {
                                    "secrets-qualifier"
                                },
                            );
                        })
                        .build(&s.kit)
                        .key(format!("secrets-placement-{i}"))
                })),
        );
    }
    let specific = match form.place {
        Place::Bearer => None,
        Place::Basic => Some(("Sign in as", "User, such as git")),
        Place::Header => Some(("Header name", "Header name, such as X-Api-Key")),
        Place::Query => Some(("Parameter name", "Parameter name, such as api_key")),
        Place::Json => Some(("Pointer", "Pointer, such as /auth/token")),
    };
    group.children(specific.map(|(label, placeholder)| {
        field(
            s,
            &form.qualifier,
            "secrets-qualifier".into(),
            label,
            placeholder,
            false,
            |f| Some(&mut f.qualifier),
        )
    }))
}

fn editable(s: &App) -> bool {
    let page = &s.panes.sign_ins.secrets;
    !page.busy && page.question.is_none() && page.add.is_some()
}

fn site_fields(s: &App, form: &Form) -> El {
    col()
        .min_w(0.)
        .gap(S8)
        .child(field(
            s,
            &form.site,
            "secrets-site-0".into(),
            "Site",
            "https://example.com",
            false,
            |f| Some(&mut f.site),
        ))
        .child(field(
            s,
            &form.user,
            USERNAME.into(),
            "Username",
            "Username",
            false,
            |f| Some(&mut f.user),
        ))
        .child(field(
            s,
            &form.value,
            VALUE.into(),
            "Password",
            "Password",
            true,
            |f| Some(&mut f.value),
        ))
        .child(field(
            s,
            &form.code,
            CODE.into(),
            "One-time code",
            "Optional link that starts with otpauth://totp/",
            true,
            |f| Some(&mut f.code),
        ))
        .child(note(s, "The login is used on this site only."))
}
