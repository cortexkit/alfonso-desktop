//! System notification transport. Native callbacks only put a typed click
//! in the window's inbox; none acts on the application from another thread.

use std::sync::mpsc::Receiver;

use crate::source::Live;

use super::{Click, Post, Poster};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::post_startup_failure;

#[cfg(any(target_os = "macos", windows))]
const RUN_KEY: &str = "alfonso.run";
#[cfg(windows)]
const APP_ID: &str = "dev.cortexkit.alfonso";
#[cfg(any(target_os = "linux", windows))]
const APP_NAME: &str = "Alfonso";

pub(crate) fn identify() {
    #[cfg(windows)]
    if let Err(error) = rune_notify::register(&rune_notify::Identity::new(APP_ID, APP_NAME)) {
        alfonso_core::log_line!("notifications: Windows could not register the app: {error}");
    }
}

/// Brings the app forward for a click on one of its notifications, with
/// `window`, the window that shows what was clicked, in front. That window is
/// always asked for by its handle: while another app is in front, macOS names no
/// main window, and `rune_notify::bring_to_front` then raises the window that
/// was opened first. On Linux `_token` is the permission the desktop sent along
/// with the click. Wayland brings no window forward without one and at most
/// marks it.
pub(super) fn focus(window: Option<&rune::WindowHandle>, _token: Option<String>) {
    // Windows lets a process choose the window in front only once it holds the
    // foreground, which this call takes.
    #[cfg(windows)]
    rune_notify::bring_to_front();
    let Some(window) = window else {
        #[cfg(target_os = "macos")]
        rune_notify::bring_to_front();
        return;
    };
    #[cfg(target_os = "linux")]
    if let Some(token) = _token {
        window.activate(token);
        return;
    }
    window.focus();
}

pub(super) struct System {
    #[cfg(target_os = "linux")]
    requests: tokio::sync::mpsc::UnboundedSender<linux::Request>,
}

impl System {
    pub(super) fn new(_live: &Live, click: impl Fn(Click) + Send + Sync + 'static) -> Self {
        #[cfg(any(target_os = "macos", windows))]
        rune_notify::on_click(move |received| {
            if received.action().is_none()
                && let Some(run) = received.get(RUN_KEY)
            {
                click(Click {
                    run: run.into(),
                    key: received.id.clone(),
                    token: None,
                });
            }
        });
        #[cfg(target_os = "linux")]
        let requests = linux::start(_live, click);
        #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
        let _ = click;
        Self {
            #[cfg(target_os = "linux")]
            requests,
        }
    }
}

impl Poster for System {
    fn post(&mut self, post: Post) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        {
            let mut notification = rune_notify::Notification::new(post.key, post.title)
                .body(post.body)
                .info(RUN_KEY, post.run);
            if let Some(picture) = post.picture {
                notification = notification.image(picture);
            }
            rune_notify::post(&notification)
        }
        #[cfg(target_os = "linux")]
        {
            self.requests.send(linux::Request::Post(post)).is_ok()
        }
        #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
        {
            let _ = post;
            false
        }
    }

    fn remove(&mut self, _key: &str) {
        #[cfg(any(target_os = "macos", windows))]
        rune_notify::remove(&[_key]);
        #[cfg(target_os = "linux")]
        let _ = self.requests.send(linux::Request::Remove(_key.to_owned()));
    }
}

// Linux's notification service exposes no per-app permission. On macOS an
// undecided permission is also unknown, so the first post may ask for it.
pub(super) fn allowed(_live: &Live) -> Option<Receiver<Option<bool>>> {
    #[cfg(target_os = "macos")]
    {
        use objc2::{class, msg_send, runtime::AnyObject};
        if !rune_notify::available() {
            return None;
        }
        let (send, receive) = std::sync::mpsc::channel();
        let wake = _live.poll_waker();
        // SAFETY: only used in a bundle. The system retains the block and
        // supplies a live settings object for the duration of the callback.
        unsafe {
            let completion = block2::RcBlock::new(move |settings: *mut AnyObject| {
                let status: isize = msg_send![settings, authorizationStatus];
                let _ = send.send(match status {
                    0 => None,
                    1 => Some(false),
                    _ => Some(true),
                });
                wake();
            });
            let center: *mut AnyObject =
                msg_send![class!(UNUserNotificationCenter), currentNotificationCenter];
            let _: () =
                msg_send![center, getNotificationSettingsWithCompletionHandler: &*completion];
        }
        Some(receive)
    }
    #[cfg(windows)]
    {
        use windows::UI::Notifications::{NotificationSetting, ToastNotificationManager};
        Some(_live.document_task(async {
            let id = windows::core::HSTRING::from(APP_ID);
            let notifier = ToastNotificationManager::CreateToastNotifierWithId(&id).ok()?;
            Some(notifier.Setting().ok()? == NotificationSetting::Enabled)
        }))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        None
    }
}
