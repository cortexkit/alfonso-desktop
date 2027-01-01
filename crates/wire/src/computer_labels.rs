//! What each computer is called, for every page, dialog, card and notice.
//!
//! Connected Devices names the person's computers, and the person renames
//! them there. A host name shows its first part and any other name shows
//! whole. Where two computers would then read the same, ignoring capitals,
//! each takes the start of its own id behind its name. That is worked out
//! over every computer the app knows, not over the ones a page happens to
//! list, so a computer reads the same on every page.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::LazyLock;

/// Stands for the name of a computer that has none, before its id.
const UNNAMED: &str = "Another computer";
/// Between a name and the id behind it.
const DOT: &str = " \u{b7} ";
/// The fewest digits of an id that tell two computers apart.
const SHORTEST: usize = 8;

/// What one computer is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Called {
    label: String,
    whole: String,
    /// How much of `whole` is the name itself.
    given: usize,
}

impl Called {
    fn new(name: &str, id: Option<&str>) -> Self {
        let with_id = |name: &str| match id {
            Some(id) if !id.is_empty() => format!("{name}{DOT}{id}"),
            _ => name.to_owned(),
        };
        Self {
            label: with_id(shown(name)),
            whole: with_id(name),
            given: name.len(),
        }
    }

    /// What a page shows.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The same with a host name in full, for the hover help and a screen
    /// reader. It equals the label where nothing was shortened.
    pub fn whole(&self) -> &str {
        &self.whole
    }

    /// The name as it was given, which a typed command needs. Another
    /// computer may have the same one, so no page shows it.
    pub fn given(&self) -> &str {
        &self.whole[..self.given]
    }

    pub fn into_label(self) -> String {
        self.label
    }
}

/// One computer Connected Devices knows.
#[derive(Clone, Copy, Debug)]
pub struct Known<'a> {
    pub id: &'a str,
    pub name: Option<&'a str>,
    /// Whether it is this computer, paired, or in the account now. One that
    /// was unpaired or removed gives no other computer an id: after setting a
    /// computer up again, only its old self carries one.
    pub live: bool,
}

/// What every computer that Connected Devices knows is called.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    here: Option<String>,
    called: BTreeMap<String, Called>,
    /// The live computers by their shown names, in small letters.
    live: BTreeMap<String, Vec<String>>,
    ids: Vec<String>,
    /// The id of each computer by its machine id, as Connected Devices has
    /// them both.
    machines: BTreeMap<String, String>,
}

impl Names {
    /// `here` is this computer's id, which is among `known` where it is known.
    /// An id that comes twice keeps its first name, and is live if either says
    /// so.
    pub fn new<'a>(here: Option<&'a str>, known: impl IntoIterator<Item = Known<'a>>) -> Self {
        let mut all: Vec<Known<'a>> = Vec::new();
        for mut one in known {
            one.name = usable(one.name, one.id);
            match all.iter_mut().find(|held| held.id == one.id) {
                Some(held) => {
                    held.name = held.name.or(one.name);
                    held.live |= one.live;
                }
                None => all.push(one),
            }
        }
        let ids: Vec<&str> = all.iter().map(|one| one.id).collect();
        let key = |one: &Known| one.name.map(|name| shown(name).to_lowercase());
        let keys: Vec<_> = all.iter().map(key).collect();
        let called = all
            .iter()
            .zip(&keys)
            .filter_map(|(one, key)| {
                let shared = all.iter().zip(&keys).any(|(other, its)| {
                    other.id != one.id && its == key && (other.live || !one.live)
                });
                let id = shared.then(|| short_id(one.id, &ids));
                Some((one.id.to_owned(), Called::new(one.name?, id)))
            })
            .collect();
        let mut live: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (one, key) in all.iter().zip(&keys) {
            if let Some(key) = key.clone().filter(|_| one.live) {
                live.entry(key).or_default().push(one.id.to_owned());
            }
        }
        Self {
            here: here.map(str::to_owned),
            called,
            live,
            ids: ids.into_iter().map(str::to_owned).collect(),
            machines: BTreeMap::new(),
        }
    }

    /// The same names, found by machine id as well: each of `machines` with
    /// the id Connected Devices has for that computer.
    pub fn with_machines<'a>(
        mut self,
        machines: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        self.machines = machines
            .into_iter()
            .map(|(machine, id)| (machine.to_owned(), id.to_owned()))
            .collect();
        self
    }

    /// What the computer `id` is called; none where Connected Devices knows no
    /// name for it.
    pub fn of(&self, id: &str) -> Option<&Called> {
        self.called.get(id)
    }

    pub fn label(&self, id: &str) -> Option<&str> {
        self.of(id).map(Called::label)
    }

    /// Every computer that has a name: its id and its label.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.called
            .iter()
            .map(|(id, called)| (id.as_str(), called.label()))
    }

    /// This computer's id, to look its name up by. Connected Devices can give
    /// its name without an id: the id is then empty, and still finds the name.
    pub fn this_id(&self) -> Option<&str> {
        let id = self.here.as_deref()?;
        (!id.is_empty() || self.of(id).is_some()).then_some(id)
    }

    /// What this computer is called, where it is named at all.
    pub fn here(&self) -> Option<&Called> {
        self.of(self.here.as_deref()?)
    }

    /// `label` with the whole name of the computer it stands for, where it has
    /// a shortened one: a computer's label, alone or with more words after it,
    /// such as "· This computer".
    pub fn whole(&self, label: &str) -> Option<String> {
        self.called
            .values()
            .filter(|called| called.whole != called.label)
            .find_map(|called| {
                let rest = label.strip_prefix(called.label.as_str())?;
                (rest.is_empty() || rest.starts_with(' '))
                    .then(|| format!("{}{rest}", called.whole))
            })
    }

    /// What the computer `id` is called, or for one that Connected Devices
    /// has no name for, what the name `sent` by another module makes of it.
    pub fn or_sent(&self, id: &str, sent: Option<&str>) -> Option<Called> {
        self.of(id)
            .cloned()
            .or_else(|| self.sent(id, sent, false, std::iter::empty()))
    }

    /// What each computer of a list from another module is called, with the
    /// name that module sent; none for one without any name. Two that only
    /// that list knows are told apart as well.
    pub fn list<'a>(
        &self,
        sent: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
    ) -> BTreeMap<String, Called> {
        let rows: Vec<_> = sent
            .into_iter()
            .map(|(id, name)| (id, usable(name, id)))
            .collect();
        let named = rows.iter().filter_map(|&(id, name)| {
            let called = self.of(id).cloned().or_else(|| {
                let twice = rows.iter().any(|&(other, its)| {
                    other != id && self.of(other).is_none() && same(name, its)
                });
                self.sent(id, name, twice, rows.iter().map(|(id, _)| *id))
            })?;
            Some((id.to_owned(), called))
        });
        named.collect()
    }

    /// The start of `id` that no other computer's id has.
    pub fn start_of<'a>(&self, id: &'a str) -> &'a str {
        short_id(id, &self.ids(std::iter::empty()))
    }

    /// The words for the computer `id` that nothing names, where a list has
    /// to tell it from the others in it.
    pub fn unnamed<'a>(&'a self, id: &str, others: impl Iterator<Item = &'a str>) -> String {
        let ids = self.ids(others);
        format!("{UNNAMED}{DOT}{}", short_id(id, &ids))
    }

    /// `twice` says that another computer in the same list, which Connected
    /// Devices doesn't name either, has the same name.
    fn sent<'a>(
        &'a self,
        id: &str,
        name: Option<&str>,
        twice: bool,
        others: impl Iterator<Item = &'a str>,
    ) -> Option<Called> {
        let name = usable(name, id)?;
        let shared = twice || self.live.contains_key(&shown(name).to_lowercase());
        let ids = self.ids(others);
        Some(Called::new(name, shared.then(|| short_id(id, &ids))))
    }

    /// The id of the one live computer called `name`; none where two are.
    fn only(&self, name: &str) -> Option<&str> {
        match self.live.get(&shown(name).to_lowercase())?.as_slice() {
            [id] => Some(id),
            _ => None,
        }
    }

    fn ids<'a>(&'a self, others: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        self.ids.iter().map(String::as_str).chain(others).collect()
    }
}

/// The names for the modules that know a computer by its machine id, where
/// Connected Devices knows it by the id of its pairing key.
#[derive(Clone, Debug)]
pub struct Machines<'a> {
    names: &'a Names,
    /// The key's id by machine id, for this computer and those the app itself
    /// is connected to; none for a machine id that came with two keys.
    keys: HashMap<&'a str, Option<&'a str>>,
}

/// Knows no computer, so every one goes by the name its module sent.
impl Default for Machines<'_> {
    fn default() -> Self {
        static NONE: LazyLock<Names> = LazyLock::new(Names::default);
        Self::new(&NONE, [])
    }
}

impl<'a> Machines<'a> {
    /// `keys` are the ones the app knows from its own connections. They go
    /// before what Connected Devices says of the same machine. A machine id
    /// that comes with two different keys says nothing of whose it is, so
    /// neither names it.
    pub fn new(names: &'a Names, keys: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut found: HashMap<&str, Option<&str>> = HashMap::new();
        for (machine, key) in keys {
            found
                .entry(machine)
                .and_modify(|held| *held = held.filter(|held| *held == key))
                .or_insert(Some(key));
        }
        Self { names, keys: found }
    }

    /// The id Connected Devices has for the computer with the machine id
    /// `machine`; none where nobody here knows it.
    pub fn id_of(&self, machine: &str) -> Option<&'a str> {
        match self.keys.get(machine) {
            Some(key) => *key,
            None => self.names.machines.get(machine).map(String::as_str),
        }
    }

    /// The id Connected Devices has for `machine`, or `machine` itself for a
    /// computer it doesn't know, and for one already given by its key's id.
    fn key<'b>(&self, machine: &'b str) -> &'b str
    where
        'a: 'b,
    {
        self.id_of(machine).unwrap_or(machine)
    }

    pub fn here(&self) -> Option<&'a Called> {
        self.names.here()
    }

    /// The id Connected Devices has for the computer that a module names
    /// `sent` and knows as `machine`. The app learns which machine a computer
    /// is only from its own pairing with it, so two computers paired with each
    /// other and not with this app would both be there twice. Modules take a
    /// computer's name from Connected Devices, so a machine that nothing
    /// places is the one live computer of that name, as long as no other
    /// machine is known to be that computer.
    fn placed<'b>(&'b self, machine: &'b str, sent: Option<&str>) -> &'b str
    where
        'a: 'b,
    {
        let key = self.key(machine);
        if machine.is_empty() || key != machine || self.names.of(machine).is_some() {
            return key;
        }
        usable(sent, machine)
            .and_then(|name| self.names.only(name))
            .filter(|found| {
                let from_modules = self.names.machines.values().map(String::as_str);
                !self
                    .keys
                    .values()
                    .copied()
                    .flatten()
                    .chain(from_modules)
                    .any(|key| key == *found)
            })
            .unwrap_or(machine)
    }

    /// [`Names::or_sent`], by machine id: an empty one where a module names a
    /// computer without saying which it is.
    pub fn or_sent(&self, machine: &str, sent: Option<&str>) -> Option<Called> {
        if self.conflicted(machine) {
            return None;
        }
        self.names.or_sent(self.placed(machine, sent), sent)
    }

    fn conflicted(&self, machine: &str) -> bool {
        self.keys.get(machine) == Some(&None)
    }

    pub fn label(&self, machine: &str, sent: Option<&str>) -> Option<String> {
        self.or_sent(machine, sent).map(Called::into_label)
    }

    /// The label by the id that Connected Devices itself has for the computer.
    /// One it doesn't know stays another computer, whatever it's called.
    pub fn label_by_key(&self, id: &str, sent: Option<&str>) -> Option<String> {
        self.names.or_sent(id, sent).map(Called::into_label)
    }

    /// [`Names::unnamed`], by machine id.
    pub fn unnamed<'b>(&'b self, machine: &'b str, others: impl Iterator<Item = &'b str>) -> String
    where
        'a: 'b,
    {
        let others = others.map(|other| self.key(other));
        self.names.unnamed(self.key(machine), others)
    }

    /// [`Names::list`], by machine id.
    pub fn list<'b>(
        &self,
        sent: impl IntoIterator<Item = (&'b str, Option<&'b str>)>,
    ) -> BTreeMap<String, Called>
    where
        'a: 'b,
    {
        let rows: Vec<_> = sent
            .into_iter()
            .filter(|(machine, _)| !self.conflicted(machine))
            .collect();
        // Two machines of one name in the same list aren't one computer.
        let place = |machine: &'b str, name: Option<&'b str>| {
            let twice = rows
                .iter()
                .any(|&(other, its)| other != machine && same(name, its));
            if twice {
                self.key(machine)
            } else {
                self.placed(machine, name)
            }
        };
        let placed: Vec<_> = rows
            .iter()
            .map(|&(machine, name)| (machine, place(machine, name), name))
            .collect();
        let mut called = self
            .names
            .list(placed.iter().map(|&(_, key, name)| (key, name)));
        placed
            .iter()
            .filter_map(|&(machine, key, _)| Some((machine.to_owned(), called.remove(key)?)))
            .collect()
    }
}

fn same(one: Option<&str>, other: Option<&str>) -> bool {
    matches!((one, other), (Some(one), Some(other))
        if shown(one).to_lowercase() == shown(other).to_lowercase())
}

/// A name a person can read: a blank one, one that only repeats the id, and
/// one that would break the line it stands in are none.
pub fn usable<'a>(name: Option<&'a str>, id: &str) -> Option<&'a str> {
    let name = name?.trim();
    (!name.is_empty() && name != id.trim() && !name.chars().any(char::is_control)).then_some(name)
}

/// A label's name, the id behind it with its dot, and whatever follows. A
/// narrow row lets the name and what follows give way, never the id.
pub fn parts(label: &str) -> (&str, &str, &str) {
    let digits = |rest: &str| {
        let end = rest
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(rest.len());
        let whole = rest[end..].is_empty() || rest[end..].starts_with(' ');
        (end >= SHORTEST && whole).then_some(end)
    };
    for (at, _) in label.match_indices(DOT) {
        let id = at + DOT.len();
        if let Some(len) = digits(&label[id..]) {
            return (&label[..at], &label[at..id + len], &label[id + len..]);
        }
    }
    (label, "", "")
}

/// The first part of a host name, or any other name whole. Pages take
/// [`Names`]; this is for a name no computer's id is known for.
pub fn shown(name: &str) -> &str {
    match name.split_once('.') {
        Some((first, _)) if host_name(name) => first,
        _ => name,
    }
}

// The account doesn't distinguish host names from names a person chose. Only
// DNS-shaped names with three or more parts, or a familiar local suffix on a
// two-part name, are distinctive enough to shorten without mangling names
// like "studio.v2". A network address is already a useful name in full.
fn host_name(name: &str) -> bool {
    if name.parse::<IpAddr>().is_ok() {
        return false;
    }
    let mut count = 0;
    let mut last = "";
    for part in name.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return false;
        }
        count += 1;
        last = part;
    }
    count >= 3
        || (count == 2
            && ["local", "lan", "home", "internal", "localdomain"]
                .iter()
                .any(|suffix| last.eq_ignore_ascii_case(suffix)))
}

/// The shortest start of `machine`, at least 8 digits, that no other id
/// in `ids` starts with.
pub(crate) fn short_id<'m>(machine: &'m str, ids: &[&str]) -> &'m str {
    (SHORTEST..machine.len())
        .filter_map(|len| machine.get(..len))
        .find(|start| {
            ids.iter()
                .all(|other| *other == machine || !other.starts_with(start))
        })
        .unwrap_or(machine)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The machine ids of two computers, unlike the ids of their keys.
    const A_MACHINE: &str = "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a";
    const B_MACHINE: &str = "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b";
    const HERE: &str = "00000000000000000000000000000001";
    const A: &str = "aaaaaaaa100000000000000000000001";
    const B: &str = "aaaaaaaa200000000000000000000002";
    const C: &str = "cccccccc300000000000000000000003";

    fn names<'a>(known: &[(&'a str, &'a str, bool)]) -> Names {
        let known = known.iter().map(|&(id, name, live)| Known {
            id,
            name: Some(name),
            live,
        });
        Names::new(Some(HERE), known)
    }

    fn labels<'a>(names: &'a Names, ids: &[&str]) -> Vec<&'a str> {
        ids.iter().map(|id| names.label(id).unwrap()).collect()
    }

    #[test]
    fn only_hostname_shaped_names_shorten() {
        for (name, expected) in [
            ("build-gate.zone-a.example.internal", "build-gate"),
            ("example.LAN", "example"),
            ("studio.v2", "studio.v2"),
            ("node.js box", "node.js box"),
            ("Studio's Mac", "Studio's Mac"),
            ("192.0.2.1", "192.0.2.1"),
            ("2001:db8::1", "2001:db8::1"),
        ] {
            assert_eq!(shown(name), expected);
        }
    }

    #[test]
    fn computers_that_read_the_same_all_carry_enough_of_their_ids() {
        let held = names(&[
            (HERE, "MacBook Pro", true),
            (A, "macbook pro", true),
            (B, " MacBook Pro ", true),
            (C, "Studio", true),
        ]);
        assert_eq!(
            labels(&held, &[HERE, A, B, C]),
            [
                "MacBook Pro \u{b7} 00000000",
                "macbook pro \u{b7} aaaaaaaa1",
                "MacBook Pro \u{b7} aaaaaaaa2",
                "Studio",
            ]
        );
        assert_eq!(held.here().unwrap().label(), "MacBook Pro \u{b7} 00000000");
    }

    #[test]
    fn host_names_with_the_same_first_part_carry_ids_and_keep_their_whole_names() {
        let held = names(&[
            (A, "box.west.example.internal", true),
            (C, "box.east.example.internal", true),
            (HERE, "tool.home", true),
        ]);
        assert_eq!(
            labels(&held, &[A, C, HERE]),
            ["box \u{b7} aaaaaaaa", "box \u{b7} cccccccc", "tool"]
        );
        assert_eq!(
            held.whole("box \u{b7} cccccccc"),
            Some("box.east.example.internal \u{b7} cccccccc".into())
        );
        assert_eq!(
            held.whole("tool \u{b7} This computer"),
            Some("tool.home \u{b7} This computer".into())
        );
        assert_eq!(held.whole("toolbox"), None);
        assert_eq!(names(&[(A, "Studio", true)]).whole("Studio"), None);
    }

    #[test]
    fn a_computer_that_is_gone_carries_its_id_and_gives_none_to_the_live_one() {
        let held = names(&[(A, "Studio", true), (C, "studio", false)]);
        assert_eq!(labels(&held, &[A, C]), ["Studio", "studio \u{b7} cccccccc"]);
    }

    #[test]
    fn the_same_computer_from_two_lists_is_one_and_keeps_its_first_name() {
        let held = names(&[
            (A, "New name", false),
            (A, "Old name", true),
            (C, "Old name", true),
        ]);
        assert_eq!(labels(&held, &[A, C]), ["New name", "Old name"]);
    }

    #[test]
    fn a_name_that_is_missing_blank_or_the_id_is_none() {
        for name in ["", "  ", A, "two\nlines"] {
            assert_eq!(names(&[(A, name, true)]).of(A), None, "{name:?}");
        }
    }

    #[test]
    fn a_sent_name_shows_only_for_a_computer_that_has_none_here() {
        let held = names(&[(A, "Studio", true)]);
        let label = |id, sent| held.or_sent(id, sent).map(Called::into_label);
        assert_eq!(label(A, Some("Old studio")).as_deref(), Some("Studio"));
        assert_eq!(label(C, Some("Shed")).as_deref(), Some("Shed"));
        assert_eq!(
            label(C, Some("studio")).as_deref(),
            Some("studio \u{b7} cccccccc")
        );
        assert_eq!(label(C, None), None);
        assert_eq!(label(C, Some(C)), None);
    }

    #[test]
    fn a_list_tells_its_own_unknown_computers_apart() {
        let held = names(&[(HERE, "Desk", true)]);
        let list = held.list([
            (HERE, Some("Old desk")),
            (A, Some("Shed")),
            (B, Some("shed")),
        ]);
        assert_eq!(list[HERE].label(), "Desk");
        assert_eq!(list[A].label(), "Shed \u{b7} aaaaaaaa1");
        assert_eq!(list[B].label(), "shed \u{b7} aaaaaaaa2");
        let list = held.list([(A, None), (C, Some("Shed"))]);
        assert!(!list.contains_key(A));
        assert_eq!(
            held.unnamed(A, [B].into_iter()),
            "Another computer \u{b7} aaaaaaaa1"
        );
        assert_eq!(list[C].label(), "Shed");
    }

    #[test]
    fn a_module_that_knows_machine_ids_gets_the_names_of_their_keys() {
        let held = names(&[(HERE, "Desk", true), (A, "desk", true)]);
        let machines = Machines::new(&held, [("m-here", HERE), ("m-a", A)]);
        let list = machines.list([
            ("m-here", None),
            ("m-a", Some("Old")),
            ("m-c", Some("Shed")),
        ]);
        assert_eq!(list["m-here"].label(), "Desk \u{b7} 00000000");
        assert_eq!(list["m-a"].label(), "desk \u{b7} aaaaaaaa");
        assert_eq!(list["m-c"].label(), "Shed");
        assert_eq!(
            machines.or_sent(A, None).unwrap().label(),
            "desk \u{b7} aaaaaaaa"
        );
    }

    /// Two computers paired with each other, while the app itself is paired
    /// with neither: nothing says which machine the other one is.
    #[test]
    fn a_machine_nothing_places_is_the_one_computer_of_its_name() {
        let held = names(&[(HERE, "Desk", true), (A, "Shed", true)]);
        let machines = Machines::new(&held, [("m-here", HERE)]);
        assert_eq!(machines.label("m-a", Some("shed")).as_deref(), Some("Shed"));
        let list = machines.list([("m-here", Some("Desk")), ("m-a", Some("Shed"))]);
        assert_eq!(list["m-a"].label(), "Shed");

        // This computer's machine is known, so another "Desk" is another one.
        assert_eq!(
            machines.label("m-b", Some("Desk")).as_deref(),
            Some("Desk \u{b7} m-b")
        );
        // So are two of one name in the same list.
        let list = machines.list([("m-a", Some("Shed")), ("m-b", Some("Shed"))]);
        assert_eq!(list["m-a"].label(), "Shed \u{b7} m-a");
        assert_eq!(list["m-b"].label(), "Shed \u{b7} m-b");

        // Of two known ones it can be either.
        let held = names(&[(A, "Shed", true), (B, "shed", true)]);
        let machines = Machines::new(&held, []);
        assert_eq!(
            machines.label("m-a", Some("Shed")).as_deref(),
            Some("Shed \u{b7} m-a")
        );
    }

    #[test]
    fn this_computer_is_no_namesake_of_itself_while_its_id_is_unknown() {
        let desk = Known {
            id: "",
            name: Some("Desk"),
            live: true,
        };
        let held = Names::new(Some(""), [desk]);
        let machines = Machines::new(&held, held.this_id().map(|id| ("m-here", id)));
        assert_eq!(
            machines.label("m-here", Some("Desk")).as_deref(),
            Some("Desk")
        );
        assert_eq!(Names::new(Some(""), []).this_id(), None);
    }

    #[test]
    fn a_label_parts_before_its_id() {
        assert_eq!(parts("Studio"), ("Studio", "", ""));
        assert_eq!(parts("Studio \u{b7} west"), ("Studio \u{b7} west", "", ""));
        assert_eq!(
            parts("Studio \u{b7} aaaaaaaa1 \u{b7} This computer"),
            ("Studio", " \u{b7} aaaaaaaa1", " \u{b7} This computer")
        );
    }

    /// A module names a computer by its machine id, with a name or without.
    /// Connected Devices' name goes first wherever it has both ids; without
    /// one the module's own stays, and without either there is none.
    #[test]
    fn a_machine_id_finds_the_name_connected_devices_has() {
        let held = names(&[(HERE, "Desk", true), (A, "Birch", true)]);
        let bridged = held.clone().with_machines([(A_MACHINE, A)]);
        let by_devices = Machines::new(&bridged, []);
        assert_eq!(by_devices.id_of(A_MACHINE), Some(A));
        assert_eq!(by_devices.label(A_MACHINE, None).as_deref(), Some("Birch"));
        assert_eq!(
            by_devices.label(A_MACHINE, Some("Old name")).as_deref(),
            Some("Birch")
        );
        assert_eq!(
            by_devices.label(B_MACHINE, Some("Willow")).as_deref(),
            Some("Willow")
        );
        assert_eq!(by_devices.label(B_MACHINE, None), None);
        assert_eq!(by_devices.id_of(B_MACHINE), None);
        // The app's own connection to a computer goes first, and one it holds
        // two keys for is nobody's.
        let own = Machines::new(&bridged, [(A_MACHINE, B)]);
        assert_eq!(own.id_of(A_MACHINE), Some(B));
        let two = Machines::new(&bridged, [(A_MACHINE, A), (A_MACHINE, B)]);
        assert_eq!(two.label(A_MACHINE, None), None);
        // The ids can arrive after the names, and that is a change.
        assert_ne!(held, bridged);
        assert_eq!(Machines::new(&held, []).label(A_MACHINE, None), None);
    }

    #[test]
    fn two_computers_of_one_name_keep_their_ids_when_found_by_machine() {
        let held = names(&[(HERE, "Desk", true), (A, "Birch", true), (B, "birch", true)])
            .with_machines([(A_MACHINE, A), (B_MACHINE, B)]);
        let machines = Machines::new(&held, []);
        assert_eq!(
            machines.label(A_MACHINE, None).as_deref(),
            Some("Birch \u{b7} aaaaaaaa1")
        );
        assert_eq!(
            machines.label(B_MACHINE, None).as_deref(),
            Some("birch \u{b7} aaaaaaaa2")
        );
    }

    #[test]
    fn two_pairings_with_the_same_machine_id_cannot_name_it() {
        let held =
            names(&[(A, "Birch", true), (B, "Willow", true)]).with_machines([(A_MACHINE, A)]);
        let machines = Machines::new(&held, [(A_MACHINE, A), (A_MACHINE, B)]);
        assert_eq!(machines.id_of(A_MACHINE), None);
        for name in [None, Some("Birch"), Some("Willow")] {
            assert_eq!(machines.label(A_MACHINE, name), None);
            assert!(!machines.list([(A_MACHINE, name)]).contains_key(A_MACHINE));
        }
    }
}
