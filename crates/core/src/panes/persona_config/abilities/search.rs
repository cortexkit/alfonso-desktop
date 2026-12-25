//! A list under an ability that is long enough to search, such as the
//! chats Messages may read. The options that must be the only pick ("All
//! chats") stay above the search whatever is typed; the rest narrow to
//! those whose label or detail holds what is typed, in the source's order.
//! Narrowing never changes what is picked, and the count over the list
//! counts every pick, those out of sight too.

use super::PickList;

/// What the search field says before anything is typed, and what a screen
/// reader calls it. Messages' chats are the only list that can be searched
/// yet, so the words name what that list holds.
pub const SEARCH: &str = "Search names, numbers or email addresses";
/// The line in place of the rows when nothing matches what is typed.
pub const NO_MATCHES: &str = "No matches";
/// What a screen reader calls the press that empties the search, as the
/// Catalog review's search over Fonsos says it.
pub const CLEAR: &str = "Clear search";

/// What a list that can be searched adds to its card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Searchable {
    /// What the list says when it offers nothing besides the options that
    /// must stand alone, as the source words it ("No chats yet.").
    pub empty: Option<String>,
}

/// Indices in the original list, so filtering does not copy names and
/// addresses into a second list for the rows outside the viewport.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    /// The options that must stand alone, shown above the search.
    pub alone: Vec<usize>,
    /// The other options that hold what is typed, in the source's order;
    /// all of them before anything is typed.
    pub shown: Vec<usize>,
    /// Over the list: "3 of 300 selected", or "12 matches · 3 selected"
    /// while something is typed, counting every pick that doesn't stand
    /// alone; or, while one that stands alone is picked, its label. None
    /// when the list offers nothing to search and nothing is picked.
    pub count: Option<String>,
    /// The line in place of the rows: the list's own words when it offers
    /// nothing to search, or "No matches" when nothing holds what is typed.
    pub none: Option<String>,
    /// Whether the list offers anything to search. With nothing, no search
    /// field is drawn.
    pub searches: bool,
}

/// `list` narrowed to what `query` finds. Case doesn't count, nor space
/// around what is typed.
pub fn found(list: &PickList, query: &str) -> Found {
    let mut alone = Vec::new();
    let mut shown = Vec::new();
    let mut selected = 0;
    let query = query.trim().to_lowercase();
    let holds = |text: &str| text.to_lowercase().contains(&query);
    for (index, option) in list.options.iter().enumerate() {
        if option.alone {
            alone.push(index);
            continue;
        }
        if option.picked {
            selected += 1;
        }
        if query.is_empty() || holds(&option.label) || option.detail.as_deref().is_some_and(holds) {
            shown.push(index);
        }
    }
    let total = list.options.len() - alone.len();
    let count = match alone
        .iter()
        .map(|&i| &list.options[i])
        .find(|option| option.picked)
    {
        Some(option) => Some(option.label.clone()),
        None if total == 0 => None,
        None if query.is_empty() => Some(format!("{selected} of {total} selected")),
        None if shown.len() == 1 => Some(format!("1 match \u{b7} {selected} selected")),
        None => Some(format!(
            "{} matches \u{b7} {selected} selected",
            shown.len()
        )),
    };
    let none = if total == 0 {
        list.search.as_ref().and_then(|search| search.empty.clone())
    } else if shown.is_empty() {
        Some(NO_MATCHES.to_owned())
    } else {
        None
    };
    Found {
        searches: total > 0,
        alone,
        shown,
        count,
        none,
    }
}

#[cfg(test)]
mod tests;
