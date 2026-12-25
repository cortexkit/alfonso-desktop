//! The order a website's icon is looked for in, over whatever runs the
//! requests (the app's HTTP client, or a test's stand-in):
//!
//! 1. The front page, `https://<host>/`: the first icon link in its head
//!    that a request may go to, on the same registrable domain as the
//!    website asked (an icon named on another website is never fetched).
//! 2. When the page names none, or the one it names is no icon,
//!    `https://<host>/favicon.ico`.
//! 3. When the host has nothing, the same two on its registrable domain
//!    (`example.com` for `api.example.com`), once, and never above it.

use std::future::Future;

use url::Url;

use super::body::{self, Format};
use super::host::{checked_url, redirect_allowed, registrable, same_site};
use super::links::icon_links;

/// One request: an address, and how many bytes of its answer to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub url: Url,
    /// The most bytes of the body to read; what lies past them is never
    /// read.
    pub limit: usize,
}

/// An answer to a [`Request`].
#[derive(Clone, Debug)]
pub struct Response {
    /// Where the answer finally came from, after any redirects.
    pub url: Url,
    pub status: u16,
    /// At most the request's `limit` bytes of the body.
    pub body: Vec<u8>,
    /// Whether the body went on past `limit`.
    pub cut: bool,
}

/// How looking for a website's icon ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Icon {
        url: Url,
        format: Format,
        bytes: Vec<u8>,
    },
    /// Every place answered, and none had an icon.
    None,
    /// Nothing was found, and at least one request failed for this reason.
    Failed(String),
}

/// Looks for `host`'s icon, `fetch` running each request. `host` is one
/// [`super::host::website`] gave.
pub async fn find<F, Fut>(host: &str, mut fetch: F) -> Found
where
    F: FnMut(Request) -> Fut,
    Fut: Future<Output = Result<Response, String>>,
{
    let mut failure = None;
    let mut sites = vec![host.to_owned()];
    if let Some(domain) = registrable(host).filter(|domain| domain != host) {
        sites.push(domain);
    }
    for site in sites {
        let Ok(front) = Url::parse(&format!("https://{site}/")) else {
            continue;
        };
        if checked_url(&front).is_none() {
            continue;
        }
        let page = get(&mut fetch, front.clone(), super::PAGE_LIMIT).await;
        match page {
            Ok(page) if (200..300).contains(&page.status) => {
                let link = icon_links(&page.body, &page.url)
                    .into_iter()
                    .find(|link| checked_url(link).is_some_and(|to| same_site(&site, &to)));
                if let Some(link) = link {
                    match icon(&mut fetch, link).await {
                        Ok(found) => return found,
                        Err(Some(error)) => keep_first(&mut failure, error),
                        Err(None) => {}
                    }
                }
            }
            Ok(_) => {}
            Err(error) => keep_first(&mut failure, error),
        }
        let Ok(favicon) = front.join("/favicon.ico") else {
            continue;
        };
        match icon(&mut fetch, favicon).await {
            Ok(found) => return found,
            Err(Some(error)) => keep_first(&mut failure, error),
            Err(None) => {}
        }
    }
    failure.map_or(Found::None, Found::Failed)
}

fn keep_first(failure: &mut Option<String>, error: String) {
    failure.get_or_insert(error);
}

/// The icon at `url`. `Err(None)` when it answered with no icon, and
/// `Err(Some(reason))` when the request failed.
async fn icon<F, Fut>(fetch: &mut F, url: Url) -> Result<Found, Option<String>>
where
    F: FnMut(Request) -> Fut,
    Fut: Future<Output = Result<Response, String>>,
{
    let answer = get(fetch, url, super::ICON_LIMIT).await.map_err(Some)?;
    if !(200..300).contains(&answer.status) || answer.cut {
        return Err(None);
    }
    let format = body::usable(&answer.body).map_err(|_| None)?;
    Ok(Found::Icon {
        url: answer.url,
        format,
        bytes: answer.body,
    })
}

/// Runs one request, and refuses an answer that came from somewhere a
/// redirect may not lead (the client is asked to refuse those itself; this
/// holds whatever ran the request to the same rule).
async fn get<F, Fut>(fetch: &mut F, url: Url, limit: usize) -> Result<Response, String>
where
    F: FnMut(Request) -> Fut,
    Fut: Future<Output = Result<Response, String>>,
{
    let answer = fetch(Request {
        url: url.clone(),
        limit,
    })
    .await?;
    if answer.url != url && !redirect_allowed(&url, &answer.url) {
        return Err("a redirect left the website".into());
    }
    Ok(answer)
}
