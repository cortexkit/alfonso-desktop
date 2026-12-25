//! What a page may ask of the app on macOS, decided as the iPhone app
//! decides it: nothing.
//!
//! WebKit asks its view's UI delegate before it opens the camera or
//! microphone, a file picker or a new window. wry's own delegate grants the
//! camera and microphone and opens a file picker, which a page must not get,
//! so the page view puts this delegate in its place right after the view is
//! made, before the page loads. It refuses the camera and microphone, opens
//! no new window, and leaves the file picker unanswered, which WebKit takes
//! as Cancel. A new window for a web address is passed on as a link, so the
//! page view can ask the person before the browser opens it.

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_web_kit::{
    WKFrameInfo, WKMediaCaptureType, WKNavigationAction, WKPermissionDecision, WKSecurityOrigin,
    WKUIDelegate, WKWebView, WKWebViewConfiguration, WKWindowFeatures,
};
use tokio::sync::mpsc::UnboundedSender;

/// The guard's state: where links the page asks to open in a new window go.
pub struct Ivars {
    links: UnboundedSender<String>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AlfonsoPageGuard"]
    #[ivars = Ivars]
    /// The delegate that refuses media permission and new native windows.
    pub struct Guard;

    unsafe impl NSObjectProtocol for Guard {}

    unsafe impl WKUIDelegate for Guard {
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media_capture(
            &self,
            _web_view: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _kind: WKMediaCaptureType,
            decision: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decision.call((WKPermissionDecision::Deny,));
        }

        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn new_window(
            &self,
            _web_view: &WKWebView,
            _configuration: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            let url = unsafe { action.request().URL() }
                .and_then(|url| url.absoluteString())
                .map(|url| url.to_string());
            if let Some(url) = url.filter(|url| super::web(url)) {
                let _ = self.ivars().links.send(url);
            }
            None
        }
    }
);

impl Guard {
    /// Creates a delegate that forwards denied web links for confirmation.
    pub fn new(links: UnboundedSender<String>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars { links });
        unsafe { msg_send![super(this), init] }
    }
}
