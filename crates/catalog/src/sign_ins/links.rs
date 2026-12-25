use url::Url;

use crate::wire::login::{Mode, Rules, Session};

/// An HTTPS page with no userinfo. The address itself may contain account data.
#[derive(Clone, PartialEq, Eq)]
pub struct PageLink(Url);

impl PageLink {
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub(super) fn https(raw: &str) -> Option<Self> {
        let (scheme, rest) = raw.split_once("://")?;
        let authority = rest.split(['/', '?', '#']).next()?;
        // The parser normalizes an empty userinfo marker away, and browsers can
        // treat backslashes as separators. Reject both before parsing.
        if !scheme.eq_ignore_ascii_case("https")
            || authority.is_empty()
            || authority.contains('@')
            || raw
                .bytes()
                .any(|byte| byte.is_ascii_control() || byte == b'\\')
        {
            return None;
        }
        let url = Url::parse(raw).ok()?;
        (url.scheme() == "https"
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none())
        .then_some(Self(url))
    }

    /// The page with a provider's rules, from the warning before its
    /// sign-in.
    pub fn rules(rules: &Rules) -> Option<Self> {
        Self::https(&rules.url)
    }

    pub(super) fn condition(raw: &str) -> Option<Self> {
        let link = Self::https(raw)?;
        (link.0.host_str() == Some("accounts.google.com")).then_some(link)
    }
}

impl std::fmt::Debug for PageLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageLink").finish_non_exhaustive()
    }
}

/// A complete device address takes precedence over the code entry page.
pub fn sign_in_page(session: &Session) -> Option<PageLink> {
    let raw = match session.mode {
        Mode::Device => session.url_complete.as_deref().or(session.url.as_deref()),
        Mode::Loopback | Mode::Paste => session.url.as_deref(),
        Mode::Key | Mode::Unknown => None,
    }?;
    PageLink::https(raw)
}
