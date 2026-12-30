//! The requests to a website for its icon, over the app's HTTP client
//! (reqwest), held to the rules of [`alfonso_core::site_icons::host`]:
//! `https` only, no proxy, no cookies, no referrer, a plain user agent, at most three
//! redirects that stay on the website's registrable domain, ten seconds a
//! request, and a lookup of every name that connects only to addresses
//! checked to be public.

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::{Arc, OnceLock};

use alfonso_core::site_icons::find::{Request, Response};
use alfonso_core::site_icons::{self as rules, host};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// Looks a name up and hands the client only addresses that may be
/// connected to. A name refused by its form, or one any of whose addresses
/// is on this computer or its own network, gives the client none to try.
struct CheckedLookup;

impl Resolve for CheckedLookup {
    fn resolve(&self, name: Name) -> Resolving {
        let name = name.as_str().to_owned();
        Box::pin(async move {
            if !host::allowed_name(&name) {
                return Err("the name may not be asked for an icon".into());
            }
            // The system's lookup blocks, as the client's own does: on a
            // thread for slow work.
            let found: Vec<SocketAddr> =
                tokio::task::spawn_blocking(move || (name.as_str(), 0).to_socket_addrs())
                    .await??
                    .collect();
            let checked = host::checked_addresses(found, |address| address.ip())
                .map_err(|refusal| refusal.to_string())?;
            Ok(Box::new(checked.into_iter()) as Addrs)
        })
    }
}

/// The one client for websites' icons.
fn client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::tls::internet_http()
                .map_err(|error| error.to_string())?
                .dns_resolver(Arc::new(CheckedLookup))
                // A proxy would look the name up itself, past the checks.
                .no_proxy()
                .https_only(true)
                .user_agent(rules::USER_AGENT)
                // A redirect would otherwise tell the next address where
                // the request came from.
                .referer(false)
                .redirect(reqwest::redirect::Policy::custom(|attempt| {
                    // `previous` holds the first address and each redirect
                    // followed so far.
                    if attempt.previous().len() > rules::MAX_REDIRECTS {
                        return attempt.error("too many redirects");
                    }
                    let allowed = attempt
                        .previous()
                        .first()
                        .is_some_and(|from| host::redirect_allowed(from, attempt.url()));
                    if allowed {
                        attempt.follow()
                    } else {
                        attempt.error("a redirect left the website")
                    }
                }))
                .connect_timeout(rules::TIMEOUT)
                .timeout(rules::TIMEOUT)
                .build()
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Runs one request, reading at most its limit of the body.
pub(super) async fn fetch(request: Request) -> Result<Response, String> {
    if host::checked_url(&request.url).is_none() {
        return Err("the address may not be asked for an icon".into());
    }
    crate::tls::no_internet_in_tests().await;
    let mut response = client()?
        .get(request.url.clone())
        .send()
        .await
        .map_err(describe)?;
    let status = response.status().as_u16();
    let url = response.url().clone();
    let mut body = Vec::new();
    let mut cut = false;
    while let Some(piece) = response.chunk().await.map_err(describe)? {
        let room = request.limit - body.len();
        if piece.len() > room {
            body.extend_from_slice(&piece[..room]);
            cut = true;
            break;
        }
        body.extend_from_slice(&piece);
    }
    Ok(Response {
        url,
        status,
        body,
        cut,
    })
}

/// The error with its causes, which say what actually went wrong (the
/// lookup's refusal, a certificate, a timeout), without the address: the
/// log names the website only, never a path or a query.
fn describe(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut words = error.to_string();
    let mut cause = std::error::Error::source(&error);
    while let Some(next) = cause {
        words.push_str(": ");
        words.push_str(&next.to_string());
        cause = next.source();
    }
    words
}
