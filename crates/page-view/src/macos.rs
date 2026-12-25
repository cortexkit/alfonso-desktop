//! The page view's engine on macOS: WKWebView with Lockdown Mode, a data
//! store that keeps nothing, WebKit's content rule list for loads, and a UI
//! delegate that refuses whatever the page asks of the app, as the phone sets
//! them.

use std::sync::Arc;

use alfonso_core::panes::page_view::{Failure, MACOS_VERSION, MAIN_THREAD, NO_RULE_STORE};
use alfonso_core::wire::page::Bundle;
use objc2::{rc::Retained, runtime::NSObjectProtocol as _, sel};
use objc2_foundation::{MainThreadMarker, NSError, NSString};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKContentRuleList, WKContentRuleListStore, WKUserContentController,
    WKWebViewConfiguration, WKWebsiteDataStore,
};
use tokio::sync::{mpsc, oneshot};
use wry::{
    WebView, WebViewBuilderExtDarwin as _, WebViewBuilderExtMacos as _, WebViewExtMacOS as _,
};

use super::{NO_WEBRTC, SCHEME, guard, respond, rules, stays, web};

/// The UI delegate, which the web view holds only weakly.
pub type Keep = Retained<guard::Guard>;

/// Makes the web view for `bundle`, with no page loaded yet. Web addresses
/// the page asks to go to are sent to `links`.
pub(super) fn make<'a, V>(
    bundle: &Arc<Bundle>,
    links: mpsc::UnboundedSender<String>,
    attach: impl FnOnce(wry::WebViewBuilder<'a>) -> Result<V, String>,
    raw: impl FnOnce(&V) -> &WebView,
) -> Result<(V, Keep), String> {
    let mtm = MainThreadMarker::new().ok_or(MAIN_THREAD)?;
    let configuration = unsafe { WKWebViewConfiguration::new(mtm) };
    unsafe {
        configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        let preferences = configuration.defaultWebpagePreferences();
        // Lockdown Mode's switch exists from macOS 13. Without it a page
        // isn't shown, rather than shown with less protection.
        if !preferences.respondsToSelector(sel!(setLockdownModeEnabled:)) {
            return Err(MACOS_VERSION.into());
        }
        preferences.setLockdownModeEnabled(true);
        configuration.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::All);
    }
    let served = bundle.clone();
    let asked = links.clone();
    let guard = guard::Guard::new(links.clone(), mtm);
    let mut builder = wry::WebViewBuilder::new()
        .with_webview_configuration(configuration)
        .with_custom_protocol(SCHEME.into(), move |_, request| respond(&served, &request))
        .with_devtools(false)
        .with_clipboard(false)
        .with_autoplay(false)
        .with_back_forward_navigation_gestures(false)
        .with_hotkeys_zoom(false)
        .with_allow_link_preview(false)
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
    let native = raw(&view).webview();
    unsafe {
        native.setUIDelegate(Some(objc2::runtime::ProtocolObject::from_ref(&*guard)));
    }
    Ok((view, guard))
}

/// Holds `view`'s loads to the page's content rules, network or not, and
/// tells `done` once they apply. The rules are compiled for the view's own
/// content controller, which the view shares with its configuration, so they
/// apply to the page's first load.
pub(super) fn guard_loads(
    view: &WebView,
    network: bool,
    done: oneshot::Sender<Result<(), String>>,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        let _ = done.send(Err(MAIN_THREAD.into()));
        return;
    };
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else {
        let _ = done.send(Err(NO_RULE_STORE.into()));
        return;
    };
    let controller: Retained<WKUserContentController> =
        unsafe { view.webview().configuration().userContentController() };
    let identifier = if network {
        "alfonso-page-network"
    } else {
        "alfonso-page-no-network"
    };
    let done = std::cell::Cell::new(Some(done));
    let block = block2::RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
        let Some(done) = done.take() else { return };
        let list = unsafe { Retained::retain(list) };
        let _ = done.send(match list {
            Some(list) => {
                unsafe { controller.addContentRuleList(&list) };
                Ok(())
            }
            None => {
                let error = unsafe { Retained::retain(error) };
                Err(Failure::CompileRules.words(
                    error.map_or_else(String::new, |e| e.localizedDescription().to_string()),
                ))
            }
        });
    });
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str(identifier)),
            Some(&NSString::from_str(&rules(network))),
            Some(&block),
        );
    }
}
