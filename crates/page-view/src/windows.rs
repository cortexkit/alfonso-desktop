//! The page view's engine on Windows: WebView2 with InPrivate data, the
//! app's scheme served under https at `alfonso-page.localhost`, WebRTC held
//! to proxied traffic, every permission a page asks for refused, and each
//! load checked in code against the page's rules ([`super::refused`]).
//!
//! WebView2 has no rule list like WebKit's, so the view asks about every
//! request of every kind (frames, workers and the rest) before it goes out,
//! and answers a refused one itself with an empty 403. Microsoft doesn't
//! promise that speculative loads, such as a prefetch the engine starts on
//! its own, pass through that question.

use std::sync::Arc;

use alfonso_core::panes::page_view::Failure;
use alfonso_core::wire::page::{Bundle, Network};
use tokio::sync::{mpsc, oneshot};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_STATE_DENY, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL, ICoreWebView2_22,
};
use webview2_com::{PermissionRequestedEventHandler, WebResourceRequestedEventHandler, take_pwstr};
use windows::core::{HSTRING, Interface as _, PWSTR};
use wry::{WebView, WebViewBuilderExtWindows as _, WebViewExtWindows as _};

use super::{NO_WEBRTC, SCHEME, refused, respond, stays, web};

/// Nothing: WebView2 keeps its event handlers as long as the view lives.
pub type Keep = ();

/// The switches wry gives WebView2 when given none, plus one: WebRTC may
/// only use a proxy, so it neither reveals this computer's addresses nor
/// reaches the local network directly. The script that runs before the
/// page's own takes WebRTC away besides.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                            --force-webrtc-ip-handling-policy=disable_non_proxied_udp";

/// Makes the web view for `bundle`, with no page loaded yet and its loads
/// already held to the page's rules. Web addresses the page asks to go to are
/// sent to `links`.
pub(super) fn make<'a, V>(
    bundle: &Arc<Bundle>,
    links: mpsc::UnboundedSender<String>,
    attach: impl FnOnce(wry::WebViewBuilder<'a>) -> Result<V, String>,
    raw: impl FnOnce(&V) -> &WebView,
) -> Result<(V, Keep), String> {
    let served = bundle.clone();
    let asked = links.clone();
    let mut builder = wry::WebViewBuilder::new()
        .with_custom_protocol(SCHEME.into(), move |_, request| respond(&served, &request))
        .with_https_scheme(true)
        .with_incognito(true)
        .with_additional_browser_args(BROWSER_ARGS)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_devtools(false)
        .with_clipboard(false)
        .with_autoplay(false)
        .with_hotkeys_zoom(false)
        .with_initialization_script_for_main_only(NO_WEBRTC, false)
        .with_navigation_handler(move |url| {
            if stays(&url) {
                return true;
            }
            if web(&url) {
                let _ = links.send(url);
            }
            false
        })
        .with_new_window_req_handler(move |url, _| {
            if web(&url) {
                let _ = asked.send(url);
            }
            wry::NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false);
    if !bundle.scripts() {
        builder = builder.with_javascript_disabled();
    }
    let view = attach(builder)?;
    hold(raw(&view), bundle.network != Network::No)
        .map_err(|error| Failure::HoldRules.words(error))?;
    Ok((view, ()))
}

/// Refuses every permission the page asks for, and answers every request
/// [`refused`] refuses with an empty 403, before the page's first load.
fn hold(view: &WebView, network: bool) -> windows::core::Result<()> {
    let native = view.webview();
    let environment = view.environment();
    // Where WebView2 writes each handler's registration, which is never
    // removed: the handlers live as long as the view.
    let mut token: i64 = 0;
    unsafe {
        native.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let every = HSTRING::from("*");
        match native.cast::<ICoreWebView2_22>() {
            // Also asks about requests from workers and frames the older
            // filter misses.
            Ok(newer) => newer.AddWebResourceRequestedFilterWithRequestSourceKinds(
                &every,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => native
                .AddWebResourceRequestedFilter(&every, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
        }
        native.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                // The page's own files pass on to wry's scheme handler.
                if refused(&take_pwstr(uri), network) {
                    let response = environment.CreateWebResourceResponse(
                        None,
                        403,
                        &HSTRING::from("Forbidden"),
                        &HSTRING::new(),
                    )?;
                    args.SetResponse(&response)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

/// The view's loads are held to the rules when it is made, so they apply
/// already.
pub(super) fn guard_loads(
    _view: &WebView,
    _network: bool,
    done: oneshot::Sender<Result<(), String>>,
) {
    let _ = done.send(Ok(()));
}
