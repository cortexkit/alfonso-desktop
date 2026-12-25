use std::{rc::Rc, sync::Arc};

use alfonso_core::panes::page_view::Failure;
use alfonso_core::wire::page::Bundle;
use tokio::sync::mpsc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_UP,
    COREWEBVIEW2_PHYSICAL_KEY_STATUS,
};
use webview2_com::{AcceleratorKeyPressedEventHandler, FocusChangedEventHandler};
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            GetFocus, GetKeyState, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{IsChild, SW_HIDE, SW_SHOWNA, ShowWindow},
    },
};
use windows::core::BOOL;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::WindowHandle;
use wry::{WebView, WebViewExtWindows as _};

use super::Rect;
use crate::engine;
use crate::keyboard::{Key, Keyboard};

pub(super) struct Child {
    web: WebView,
    window: HWND,
}

fn rect(bounds: Rect) -> wry::Rect {
    let (x, y, width, height) = bounds.physical();
    wry::Rect {
        position: PhysicalPosition::new(x, y).into(),
        size: PhysicalSize::new(width, height).into(),
    }
}

fn hook_keyboard(web: &WebView, keyboard: Rc<Keyboard>) -> windows::core::Result<()> {
    let controller = web.controller();
    let keys = keyboard.clone();
    let mut token = 0;
    // SAFETY: The controller owns these handlers until wry closes it. Both
    // callbacks and the controller are confined to the window's UI thread.
    unsafe {
        controller.add_LostFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                keyboard.cancel();
                Ok(())
            })),
            &mut token,
        )?;
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |sender, args| {
                let (Some(sender), Some(args)) = (sender, args) else {
                    return Ok(());
                };
                let mut vk = 0;
                args.VirtualKey(&mut vk)?;
                let mut kind = Default::default();
                args.KeyEventKind(&mut kind)?;
                let key = match (vk == u32::from(VK_ESCAPE.0), kind) {
                    (
                        true,
                        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        | COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
                    ) => {
                        let mut physical = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                        args.PhysicalKeyStatus(&mut physical)?;
                        let mut fullscreen = BOOL::default();
                        sender
                            .CoreWebView2()?
                            .ContainsFullScreenElement(&mut fullscreen)?;
                        Key::EscapeDown {
                            modified: physical.IsMenuKeyDown.as_bool()
                                || [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                                    .into_iter()
                                    .any(|modifier| GetKeyState(i32::from(modifier.0)) < 0),
                            fullscreen: fullscreen.as_bool(),
                            repeat: physical.WasKeyDown.as_bool(),
                        }
                    }
                    (
                        true,
                        COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP
                        | COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_UP,
                    ) => Key::EscapeUp,
                    _ => Key::Other,
                };
                if keys.consume(key) {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )
    }
}

pub(super) fn make(
    bundle: &Arc<Bundle>,
    links: mpsc::UnboundedSender<String>,
    window: WindowHandle<'_>,
    bounds: Rect,
    keyboard: Rc<Keyboard>,
) -> Result<(Child, engine::Keep), String> {
    let (web, keep) = engine::make(
        bundle,
        links,
        |builder| {
            builder
                .with_visible(false)
                .with_focused(false)
                .with_bounds(rect(bounds))
                .build_as_child(&window)
                .map_err(|error| Failure::Open.words(error))
        },
        |view| view,
    )?;
    let mut window = HWND::default();
    // SAFETY: The controller is live on the UI thread; it writes the HWND
    // of wry's child container, not the app's parent window.
    unsafe { web.controller().ParentWindow(&mut window) }.map_err(|error| error.to_string())?;
    hook_keyboard(&web, keyboard).map_err(|error| Failure::Open.words(error))?;
    Ok((Child { web, window }, keep))
}

impl Child {
    pub(super) fn webview(&self) -> &WebView {
        &self.web
    }

    pub(super) fn place(&self, bounds: Rect) -> Result<(), String> {
        self.web
            .set_bounds(rect(bounds))
            .map_err(|err| err.to_string())
    }

    pub(super) fn set_visible(&self, visible: bool) -> Result<(), String> {
        // SAFETY: The controller and its child HWND live on this thread.
        // SW_SHOWNA maps the child without activating the app's window.
        unsafe {
            let _ = ShowWindow(self.window, if visible { SW_SHOWNA } else { SW_HIDE });
            self.web
                .controller()
                .SetIsVisible(visible)
                .map_err(|err| err.to_string())
        }
    }

    pub(super) fn return_keyboard(&self) {
        // SAFETY: Read the UI thread's focus and compare it with the live
        // container. Do not focus the parent on an unrelated focus change.
        let in_page = unsafe {
            let focus = GetFocus();
            focus == self.window || IsChild(self.window, focus).as_bool()
        };
        if in_page {
            let _ = self.web.focus_parent();
        }
    }
}
