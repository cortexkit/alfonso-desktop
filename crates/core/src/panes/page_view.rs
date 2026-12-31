//! What the readers show around a native page or a video. The apps own the views.

use crate::wire::page::{Bundle, Network};

/// A page from an agent or an app-written page that plays a video.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// An agent's page.
    Page,
    /// A video in the app's player page.
    Video,
}

impl Kind {
    /// The name the reader uses while getting the view ready.
    pub fn label(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Video => "video",
        }
    }

    /// What the reader says before its view or its page is ready.
    pub fn preparing(self) -> String {
        format!("Preparing the {}\u{2026}", self.label())
    }
}

/// Preparation and display, with each host's own view as `V`.
pub enum State<V> {
    /// A view is being made, or its loads held to the rules.
    Preparing(Option<V>),
    /// The guarded view is ready to show.
    Showing(V),
    /// Why the view cannot be shown.
    Failed(String),
}

impl<V> State<V> {
    /// The words in place of the view until it can show.
    pub fn words(&self, kind: Kind) -> Option<String> {
        match self {
            Self::Preparing(_) => Some(kind.preparing()),
            Self::Failed(reason) => Some(reason.clone()),
            Self::Showing(_) => None,
        }
    }
}

/// Why the page couldn't be read, before the native view was made.
pub fn read_failed(reason: &str) -> String {
    format!("{reason} The source still shows under Source.")
}

/// Notes above the rendered page when scripts are off or a file was left out.
pub fn notes(bundle: &Bundle) -> [Option<String>; 2] {
    let network = bundle.network == Network::Yes;
    let missing = bundle
        .omitted
        .iter()
        .filter(|left| !(network && left.reason == "remote"))
        .count();
    [
        (!bundle.scripts())
            .then(|| "Scripts are off: the Fonso that wrote this page has no network.".to_string()),
        match missing {
            0 => None,
            1 => Some(
                "1 file this page uses wasn\u{2019}t sent with it, so it doesn\u{2019}t show."
                    .into(),
            ),
            n => Some(format!(
                "{n} files this page uses weren\u{2019}t sent with it, so they don\u{2019}t show."
            )),
        },
    ]
}

/// What might be drawn over the native page, which paints above the app.
#[derive(Clone, Copy, Default)]
pub struct Cover {
    /// The reader has turned to Source instead of Page.
    pub source: bool,
    /// A higher dialog stands over the reader.
    pub dialog: bool,
    /// A sheet or panel stands over the reader: the Notices panel, or for a
    /// page in a pane the Approvals panel too, which opens only while no
    /// dialog does.
    pub sheet: bool,
    /// A menu is open over the reader.
    pub menu: bool,
    /// The reader is asking whether to open a page's link in the browser.
    pub link_question: bool,
    /// The person is arranging the window's panes, which draws over a page
    /// that stands in a pane.
    pub arranging: bool,
}

impl Cover {
    /// Whether the app must hide the native view.
    pub fn hides(self) -> bool {
        self.source
            || self.dialog
            || self.sheet
            || self.menu
            || self.link_question
            || self.arranging
    }
}

/// A checked, canonical browser address from the standalone Linux renderer.
/// A name can still resolve to a local address; the app asks before opening it.
#[cfg(target_os = "linux")]
pub fn helper_link(raw: &str) -> Option<String> {
    use url::{Host, Url};

    const MAX_LINK: usize = 4096;
    if raw.len() > MAX_LINK
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        || !super::document::web_address(raw)
    {
        return None;
    }
    let (_, after_scheme) = raw.split_once("://")?;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let external = match url.host()? {
        Host::Domain(name) => {
            let name = name.strip_suffix('.').unwrap_or(name);
            name.contains('.')
                && name.split('.').all(|label| !label.is_empty())
                && ![".localhost", ".local", ".home.arpa"]
                    .iter()
                    .any(|suffix| name.ends_with(suffix))
                && name != "home.arpa"
        }
        Host::Ipv4(ip) => public_v4(ip),
        Host::Ipv6(ip) => {
            if let Some(ip) = ip.to_ipv4_mapped() {
                public_v4(ip)
            } else {
                // Only global unicast, not transition/tunnel or documentation addresses.
                matches!(ip.segments(), [0x2000..=0x3fff, ..])
                    && !matches!(
                        ip.segments(),
                        [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002 | 0x3fff, ..]
                    )
            }
        }
    };
    (external && url.as_str().len() <= MAX_LINK).then(|| url.into())
}

#[cfg(target_os = "linux")]
fn public_v4(ip: std::net::Ipv4Addr) -> bool {
    !matches!(
        ip.octets(),
        [0 | 10 | 127 | 224..=255, ..]
            | [100, 64..=127, ..]
            | [169, 254, ..]
            | [172, 16..=31, ..]
            | [192, 0, 0 | 2, _]
            | [192, 88, 99, _]
            | [192, 168, ..]
            | [198, 18 | 19, ..]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
    )
}

/// A web link the page asked to open in the browser.
#[derive(Clone)]
pub struct LinkQuestion(String);

impl LinkQuestion {
    /// The question for `url`, a web address (http or https) that a link
    /// in the page pointed to. The page's view never follows such a link
    /// itself: it hands the address over, and the person decides whether
    /// the browser opens it.
    pub fn new(url: String) -> Self {
        Self(url)
    }

    /// The question, naming the host above the full address.
    pub fn heading(&self) -> String {
        let host = self
            .0
            .split("://")
            .nth(1)
            .and_then(|rest| rest.split(['/', '?', '#']).next())
            .unwrap_or("");
        format!("The page links to {host}")
    }

    /// The full address the question shows.
    pub fn url(&self) -> &str {
        &self.0
    }

    /// What the app opens after the person answers. Either answer ends the question.
    pub fn answer(&self, answer: LinkAnswer) -> Option<&str> {
        match answer {
            LinkAnswer::Open => Some(&self.0),
            LinkAnswer::Stay => None,
        }
    }
}

/// The two ways to answer the page's link question.
#[derive(Clone, Copy)]
pub enum LinkAnswer {
    /// Open the link in the browser, not in the page.
    Open,
    /// Leave the page as it is.
    Stay,
}

impl LinkAnswer {
    /// The words on the answer's control.
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open in browser",
            Self::Stay => "Stay on the page",
        }
    }
}

/// Why an X11-only view cannot show in a Linux Wayland window.
pub const WAYLAND: &str = "Pages show on Linux in an X11 session, and this one runs on Wayland. \
                           The page\u{2019}s source is under Source.";
/// [`WAYLAND`]'s reason alone, for a reader that shows the page's source
/// with no Page and Source switch to point at.
pub const WAYLAND_REASON: &str =
    "Pages show on Linux in an X11 session, and this one runs on Wayland.";
/// A page is shown only with macOS's Lockdown Mode turned on for its
/// view, the system's strictest setting for web content, which exists
/// from macOS 13. On an older system no page shows.
pub const MACOS_VERSION: &str = "Pages show on macOS 13 or later.";
/// A macOS view or rule store cannot be started on the current thread.
pub const MAIN_THREAD: &str = "The page view must start on the main thread.";
/// The Linux view has nowhere to install its load rules.
pub const NO_CONTENT_MANAGER: &str = "This web view has no content manager.";
/// The Linux view has no directory to hold its load rules.
pub const NO_RULE_CACHE: &str =
    "This computer has no cache folder for the page\u{2019}s load rules.";
/// The Linux rule store cannot take its path or identifier.
pub const RULES_NOT_STORED: &str = "The page\u{2019}s load rules couldn\u{2019}t be stored.";
/// WebKit on macOS did not provide a store for load rules.
pub const NO_RULE_STORE: &str = "This computer\u{2019}s web view has no rule store.";
/// The caller never received confirmation that the load rules were installed.
pub const RULES_NOT_APPLIED: &str = "The page\u{2019}s load rules didn\u{2019}t take effect.";
/// The native host did not receive an X11 window handle on Linux.
pub const NEED_X11: &str = "The page view needs an X11 window.";
/// The native host could not open its X11 connection.
pub const X11_CONNECT: &str = "The page view couldn’t connect to X11.";
/// GTK did not realize its own child window.
pub const NO_GTK_WINDOW: &str = "GTK did not realize a window.";
/// GTK did not start on the app's X11 backend.
pub const NO_GTK_X11: &str = "GTK did not start on X11.";
/// The native host did not receive an AppKit window handle on macOS.
pub const NEED_APPKIT: &str = "The page view needs an AppKit window.";
/// The native host did not get the AppKit content view to parent the child.
pub const NEED_APPKIT_CONTENT: &str = "The page view needs an AppKit content view.";

/// What a view's failure shows, with the engine's reason where one is given.
pub enum Failure {
    /// Failed to create the view.
    Open,
    /// Failed to load the page.
    Load,
    /// Failed to store the load rules.
    StoreRules,
    /// Failed to compile the load rules.
    CompileRules,
    /// Failed to install guards on the view.
    HoldRules,
}

impl Failure {
    /// Puts the engine's reason after the reader's words for the failed step.
    pub fn words(self, reason: impl std::fmt::Display) -> String {
        match self {
            Self::Open => format!("The page view didn\u{2019}t open: {reason}"),
            Self::Load => format!("The page didn\u{2019}t load: {reason}"),
            Self::StoreRules => {
                format!("The page\u{2019}s load rules couldn\u{2019}t be stored: {reason}")
            }
            Self::CompileRules => {
                format!("The page\u{2019}s load rules didn\u{2019}t compile: {reason}")
            }
            Self::HoldRules => {
                format!("The page view couldn\u{2019}t hold the page to its rules: {reason}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_and_video_states_keep_the_readers_words() {
        assert_eq!(
            State::<()>::Preparing(None).words(Kind::Page).as_deref(),
            Some("Preparing the page…")
        );
        assert_eq!(
            State::<()>::Preparing(None).words(Kind::Video).as_deref(),
            Some("Preparing the video…")
        );
        assert_eq!(
            State::<()>::Failed("The page didn’t load: test".into())
                .words(Kind::Page)
                .as_deref(),
            Some("The page didn’t load: test")
        );
        assert_eq!(State::Showing(()).words(Kind::Page), None);
    }

    #[test]
    fn page_view_refusals_keep_the_exact_words() {
        assert_eq!(
            WAYLAND,
            "Pages show on Linux in an X11 session, and this one runs on Wayland. The page’s source is under Source."
        );
        assert_eq!(
            WAYLAND_REASON,
            "Pages show on Linux in an X11 session, and this one runs on Wayland."
        );
        assert!(WAYLAND.starts_with(WAYLAND_REASON));
        assert_eq!(MACOS_VERSION, "Pages show on macOS 13 or later.");
        assert_eq!(MAIN_THREAD, "The page view must start on the main thread.");
        assert_eq!(NO_CONTENT_MANAGER, "This web view has no content manager.");
        assert_eq!(
            NO_RULE_CACHE,
            "This computer has no cache folder for the page’s load rules."
        );
        assert_eq!(
            RULES_NOT_STORED,
            "The page’s load rules couldn’t be stored."
        );
        assert_eq!(NO_RULE_STORE, "This computer’s web view has no rule store.");
        assert_eq!(
            RULES_NOT_APPLIED,
            "The page’s load rules didn’t take effect."
        );
        assert_eq!(NEED_X11, "The page view needs an X11 window.");
        assert_eq!(X11_CONNECT, "The page view couldn’t connect to X11.");
        assert_eq!(NO_GTK_WINDOW, "GTK did not realize a window.");
        assert_eq!(NO_GTK_X11, "GTK did not start on X11.");
        assert_eq!(NEED_APPKIT, "The page view needs an AppKit window.");
        assert_eq!(
            NEED_APPKIT_CONTENT,
            "The page view needs an AppKit content view."
        );
        assert_eq!(Failure::Open.words("why"), "The page view didn’t open: why");
        assert_eq!(Failure::Load.words("why"), "The page didn’t load: why");
        assert_eq!(
            Failure::StoreRules.words("why"),
            "The page’s load rules couldn’t be stored: why"
        );
        assert_eq!(
            Failure::CompileRules.words("why"),
            "The page’s load rules didn’t compile: why"
        );
        assert_eq!(
            Failure::HoldRules.words("why"),
            "The page view couldn’t hold the page to its rules: why"
        );
    }

    #[test]
    fn a_page_hides_under_each_cover() {
        let clear = Cover::default();
        assert!(!clear.hides());
        for cover in [
            Cover {
                source: true,
                ..clear
            },
            Cover {
                dialog: true,
                ..clear
            },
            Cover {
                sheet: true,
                ..clear
            },
            Cover {
                menu: true,
                ..clear
            },
            Cover {
                link_question: true,
                ..clear
            },
            Cover {
                arranging: true,
                ..clear
            },
        ] {
            assert!(cover.hides());
        }
    }

    #[test]
    fn a_page_link_names_its_host_and_only_opens_on_open() {
        let url = "https://example.com?query";
        let question = LinkQuestion::new(url.into());
        assert_eq!(question.heading(), "The page links to example.com");
        assert_eq!(question.url(), url);
        assert_eq!(LinkAnswer::Open.label(), "Open in browser");
        assert_eq!(LinkAnswer::Stay.label(), "Stay on the page");
        assert_eq!(question.answer(LinkAnswer::Open), Some(url));
        assert_eq!(question.answer(LinkAnswer::Stay), None);
    }
}
