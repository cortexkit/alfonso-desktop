//! The page view's engine on Linux: WebKitGTK with a data store that keeps
//! nothing, its WebRTC and media stream settings off, every permission a page
//! asks for refused, and WebKit's content filter for loads, compiled from the
//! same rules as on macOS ([`super::rules`]).
//!
//! GTK embeds the view only in an X11 window. Under a Wayland session the
//! page view doesn't open, and the reader shows the page's source instead.

use std::{
    ffi::{CString, c_void},
    os::unix::ffi::OsStrExt as _,
    sync::Arc,
};

use alfonso_core::panes::page_view::{
    Failure, NO_CONTENT_MANAGER, NO_RULE_CACHE, RULES_NOT_STORED, WAYLAND,
};
use alfonso_core::wire::page::Bundle;
use tokio::sync::{mpsc, oneshot};
use webkit2gtk::glib::{self, object::ObjectType as _, translate::ToGlibPtr as _};
use webkit2gtk::{
    NavigationPolicyDecision, NavigationPolicyDecisionExt, PermissionRequestExt as _,
    PolicyDecisionExt as _, PolicyDecisionType, SettingsExt as _, URIRequestExt as _,
    WebViewExt as _, ffi, gio, glib::prelude::Cast as _,
};
use wry::raw_window_handle::RawWindowHandle;
use wry::{WebView, WebViewExtUnix as _};

use super::{NO_WEBRTC, SCHEME, respond, rules, stays, web};

/// Nothing: GTK keeps the view's signal handlers as long as the view lives.
pub type Keep = ();

/// The native child view cannot be embedded on Wayland.
pub(super) fn check_window(handle: RawWindowHandle) -> Result<(), String> {
    if matches!(handle, RawWindowHandle::Wayland(_)) {
        return Err(WAYLAND.into());
    }
    Ok(())
}

/// Makes the web view for `bundle`, with no page loaded yet. Web addresses
/// the page asks to go to are sent to `links`.
pub(super) fn make<'a, V>(
    bundle: &Arc<Bundle>,
    links: mpsc::UnboundedSender<String>,
    refused: Option<mpsc::UnboundedSender<String>>,
    attach: impl FnOnce(wry::WebViewBuilder<'a>) -> Result<V, String>,
    raw: impl FnOnce(&V) -> &WebView,
) -> Result<(V, Keep), String> {
    let served = bundle.clone();
    let mut builder = wry::WebViewBuilder::new()
        .with_custom_protocol(SCHEME.into(), move |_, request| respond(&served, &request))
        .with_incognito(true)
        .with_devtools(false)
        .with_clipboard(false)
        .with_autoplay(false)
        .with_back_forward_navigation_gestures(false)
        .with_hotkeys_zoom(false)
        .with_initialization_script_for_main_only(NO_WEBRTC, false)
        .with_download_started_handler(|_, _| false);
    if !bundle.scripts() {
        builder = builder.with_javascript_disabled();
    }
    let view = attach(builder)?;
    let native = raw(&view).webview();
    native.connect_decide_policy(move |_, decision, kind| {
        if !matches!(
            kind,
            PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction
        ) {
            return false;
        }
        let action = decision
            .downcast_ref::<NavigationPolicyDecision>()
            .and_then(NavigationPolicyDecisionExt::navigation_action);
        if let Some(action) = action
            && let Some(url) = action.request().and_then(|request| request.uri())
        {
            if kind == PolicyDecisionType::NavigationAction && stays(&url) {
                return false;
            }
            if web(&url) && action.is_user_gesture() {
                let _ = links.send(url.to_string());
            } else if let Some(refused) = &refused {
                let _ = refused.send(url.to_string());
            }
        }
        decision.ignore();
        true
    });
    if let Some(settings) = native.settings() {
        // Off by default since WebKitGTK 2.38, but the default isn't
        // promised, so the view says so itself.
        settings.set_enable_webrtc(false);
        settings.set_enable_media_stream(false);
        settings.set_enable_developer_extras(false);
        settings.set_javascript_can_open_windows_automatically(false);
    }
    native.connect_permission_request(|_, request| {
        request.deny();
        true
    });
    Ok((view, ()))
}

/// What the content filter's compile carries to its end.
struct Pending {
    manager: webkit2gtk::UserContentManager,
    done: oneshot::Sender<Result<(), String>>,
}

/// Holds `view`'s loads to the page's content rules, network or not, and
/// tells `done` once they apply. WebKitGTK compiles a filter into a store on
/// disk, which needs GTK's main loop, so this runs once the view exists and
/// the host has started that loop. The compiled filters are kept under
/// the user's cache folder; each page compiles its rules afresh.
pub(super) fn guard_loads(
    view: &WebView,
    network: bool,
    done: oneshot::Sender<Result<(), String>>,
) {
    let Some(manager) = view.webview().user_content_manager() else {
        let _ = done.send(Err(NO_CONTENT_MANAGER.into()));
        return;
    };
    let Some(dir) = dirs::cache_dir().map(|dir| dir.join("Alfonso").join("page-rules")) else {
        let _ = done.send(Err(NO_RULE_CACHE.into()));
        return;
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        let _ = done.send(Err(Failure::StoreRules.words(error)));
        return;
    }
    let (Ok(path), Ok(identifier)) = (
        CString::new(dir.as_os_str().as_bytes()),
        CString::new(if network {
            "alfonso-page-network"
        } else {
            "alfonso-page-no-network"
        }),
    ) else {
        let _ = done.send(Err(RULES_NOT_STORED.into()));
        return;
    };
    let source = glib::Bytes::from_owned(rules(network).into_bytes());
    let bytes: *const glib::ffi::GBytes = source.to_glib_none().0;
    let pending = Box::into_raw(Box::new(Pending { manager, done }));
    // SAFETY: the store is a new object this function owns until `saved`
    // releases it; `save` keeps its own reference to the identifier's text and
    // the rules for as long as the compile runs, and hands `pending` back to
    // `saved` exactly once.
    unsafe {
        let store = ffi::webkit_user_content_filter_store_new(path.as_ptr());
        ffi::webkit_user_content_filter_store_save(
            store,
            identifier.as_ptr(),
            bytes as *mut _,
            std::ptr::null_mut(),
            Some(saved),
            pending.cast::<c_void>(),
        );
    }
}

/// The end of the content filter's compile: adds the filter to the view's
/// content manager and tells the page view.
unsafe extern "C" fn saved(
    store: *mut glib::gobject_ffi::GObject,
    result: *mut gio::ffi::GAsyncResult,
    data: glib::ffi::gpointer,
) {
    // SAFETY: `data` is the `Pending` `guard_loads` handed to the compile, and
    // the compile calls this once; `store` is the store it was started on.
    let pending = unsafe { Box::from_raw(data.cast::<Pending>()) };
    let mut error = std::ptr::null_mut();
    let filter = unsafe {
        ffi::webkit_user_content_filter_store_save_finish(store.cast(), result, &mut error)
    };
    let outcome = if filter.is_null() {
        let error: glib::Error = unsafe { glib::translate::from_glib_full(error) };
        Err(Failure::CompileRules.words(error))
    } else {
        unsafe {
            ffi::webkit_user_content_manager_add_filter(pending.manager.as_ptr(), filter);
            ffi::webkit_user_content_filter_unref(filter);
        }
        Ok(())
    };
    unsafe { glib::gobject_ffi::g_object_unref(store) };
    let _ = pending.done.send(outcome);
}
