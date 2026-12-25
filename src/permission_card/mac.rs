//! What the card asks of macOS: to open a list in System Settings, where that
//! window is, a file's icon, and Finder.
//!
//! Only the place and size of System Settings' window are asked for. macOS
//! gives those to every program; a window's title and what is drawn in it
//! would need a permission of their own.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use alfonso_core::permission_card::{Rect, holds_the_lists};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::CGRect;
use objc2_foundation::NSString;

use super::System;

type CFTypeRef = *const c_void;

#[link(name = "CoreGraphics", kind = "framework")]
#[allow(non_upper_case_globals, non_snake_case)]
unsafe extern "C" {
    static kCGWindowOwnerPID: *const AnyObject;
    static kCGWindowLayer: *const AnyObject;
    static kCGWindowBounds: *const AnyObject;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFTypeRef;
    fn CGRectMakeWithDictionaryRepresentation(dict: *const AnyObject, rect: *mut CGRect) -> bool;
}

#[link(name = "AppKit", kind = "framework")]
#[allow(non_upper_case_globals)]
unsafe extern "C" {
    static NSCalibratedRGBColorSpace: *const AnyObject;
}

/// `kCGWindowListOptionOnScreenOnly` and `kCGWindowListExcludeDesktopElements`.
const ON_SCREEN: u32 = 1 | 1 << 4;
/// System Settings kept the bundle id it had as System Preferences.
const SETTINGS: &str = "com.apple.systempreferences";

pub(super) struct Mac;

impl System for Mac {
    fn open_list(&self, address: &str) -> bool {
        autoreleasepool(|_| {
            // SAFETY: an NSURL from a valid string, opened by the shared
            // workspace on the window's thread.
            unsafe {
                let address = NSString::from_str(address);
                let url: Option<Retained<AnyObject>> =
                    msg_send![class!(NSURL), URLWithString: &*address];
                let workspace: Retained<AnyObject> =
                    msg_send![class!(NSWorkspace), sharedWorkspace];
                url.is_some_and(|url| msg_send![&*workspace, openURL: &*url])
            }
        })
    }

    fn settings_window(&self) -> Option<Rect> {
        autoreleasepool(|_| {
            // SAFETY: NSRunningApplication and the window list may be asked
            // from any thread. The list is an array of dictionaries whose
            // values have the types CGWindow.h gives, and NSArray,
            // NSDictionary and NSNumber are the same objects as their
            // CoreFoundation twins. The copied list is given back at the end
            // by the `Retained` that takes it over.
            unsafe {
                let id = NSString::from_str(SETTINGS);
                let running: Retained<AnyObject> = msg_send![
                    class!(NSRunningApplication),
                    runningApplicationsWithBundleIdentifier: &*id
                ];
                let settings: Option<Retained<AnyObject>> = msg_send![&*running, firstObject];
                let settings: i32 = msg_send![&*settings?, processIdentifier];
                let list = CGWindowListCopyWindowInfo(ON_SCREEN, 0);
                let list: Retained<AnyObject> = Retained::from_raw(list.cast_mut().cast())?;
                let count: usize = msg_send![&*list, count];
                (0..count).find_map(|at| {
                    let window: *mut AnyObject = msg_send![&*list, objectAtIndex: at];
                    let owner: *mut AnyObject = msg_send![window, objectForKey: kCGWindowOwnerPID];
                    let owner: i32 = msg_send![owner, intValue];
                    let layer: *mut AnyObject = msg_send![window, objectForKey: kCGWindowLayer];
                    let layer: isize = msg_send![layer, integerValue];
                    let bounds: *mut AnyObject = msg_send![window, objectForKey: kCGWindowBounds];
                    let mut frame = CGRect::default();
                    if owner != settings
                        || bounds.is_null()
                        || !CGRectMakeWithDictionaryRepresentation(bounds, &mut frame)
                    {
                        return None;
                    }
                    let frame = Rect::new(
                        frame.origin.x,
                        frame.origin.y,
                        frame.size.width,
                        frame.size.height,
                    );
                    holds_the_lists(layer as i64, frame).then_some(frame)
                })
            }
        })
    }

    fn reveal(&self, path: PathBuf) {
        let show = move || {
            if let Err(error) = alfonso_open_with::reveal(&path) {
                alfonso_core::log_line!("permission card: showing the program failed: {error}");
            }
        };
        if let Err(error) = std::thread::Builder::new()
            .name("permission-reveal".into())
            .spawn(show)
        {
            alfonso_core::log_line!("permission card: showing the program failed: {error}");
        }
    }

    fn icon(&self, path: &Path, side: u32) -> Option<Vec<u8>> {
        icon(path, side)
    }
}

/// The icon Finder shows for the file at `path`, drawn `side` pixels wide and
/// high as straight-alpha sRGB RGBA. Reading it changes nothing.
pub(super) fn icon(path: &Path, side: u32) -> Option<Vec<u8>> {
    let path = NSString::from_str(path.to_str()?);
    let pixels = side as isize;
    let row = side as usize * 4;
    let premultiplied = autoreleasepool(|_| {
        // SAFETY: AppKit's drawing into a bitmap of our own, on the window's
        // thread. The planes are null, so the bitmap allocates `row` bytes for
        // each of its `side` rows and keeps them while it lives, and they are
        // copied before it goes. The context that was current is put back.
        unsafe {
            let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
            let icon: Option<Retained<AnyObject>> = msg_send![&*workspace, iconForFile: &*path];
            let icon = icon?;
            let allocated: Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
            let bitmap: Option<Retained<AnyObject>> = msg_send![
                allocated,
                initWithBitmapDataPlanes: null_mut::<*mut u8>(),
                pixelsWide: pixels,
                pixelsHigh: pixels,
                bitsPerSample: 8isize,
                samplesPerPixel: 4isize,
                hasAlpha: true,
                isPlanar: false,
                colorSpaceName: NSCalibratedRGBColorSpace,
                bytesPerRow: row as isize,
                bitsPerPixel: 32isize
            ];
            let bitmap = bitmap?;
            let srgb: Retained<AnyObject> = msg_send![class!(NSColorSpace), sRGBColorSpace];
            let bitmap: Option<Retained<AnyObject>> =
                msg_send![&*bitmap, bitmapImageRepByRetaggingWithColorSpace: &*srgb];
            let bitmap = bitmap?;
            let context: Option<Retained<AnyObject>> = msg_send![
                class!(NSGraphicsContext),
                graphicsContextWithBitmapImageRep: &*bitmap
            ];
            let context = context?;
            let _: () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
            let _: () = msg_send![class!(NSGraphicsContext), setCurrentContext: &*context];
            let length = f64::from(side);
            let _: () = msg_send![&*icon, drawInRect: rect(length)];
            let _: () = msg_send![&*context, flushGraphics];
            let _: () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
            let bytes: *const u8 = msg_send![&*bitmap, bitmapData];
            (!bytes.is_null())
                .then(|| std::slice::from_raw_parts(bytes, row * side as usize).to_vec())
        }
    })?;
    Some(straight(premultiplied))
}

fn rect(side: f64) -> CGRect {
    let mut rect = CGRect::default();
    rect.size.width = side;
    rect.size.height = side;
    rect
}

/// A bitmap AppKit draws into holds each colour already multiplied by its
/// alpha; Rune takes the colour itself.
fn straight(mut rgba: Vec<u8>) -> Vec<u8> {
    for [r, g, b, alpha] in rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(*alpha);
        for channel in [r, g, b] {
            let whole = (u32::from(*channel) * 255 + alpha / 2).checked_div(alpha);
            // Where nothing is drawn the colour is not seen.
            *channel = whole.map_or(0, |whole| whole.min(255) as u8);
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Any program's file has an icon, and it is a picture, not an empty
    /// square.
    #[test]
    fn a_programs_file_has_the_systems_icon() {
        let side = 60;
        let rgba = icon(Path::new("/bin/ls"), side).expect("the system gives an icon");
        assert_eq!(rgba.len(), (side * side * 4) as usize);
        let alpha = |x: u32, y: u32| rgba[((y * side + x) * 4 + 3) as usize];
        assert_eq!(alpha(side / 2, side / 2), 255, "its middle is empty");
        assert_eq!(alpha(0, 0), 0, "its corner is filled");
    }

    /// Asks for the place of a window that is most likely not there. What it
    /// proves is that the question itself is well formed.
    #[test]
    fn the_window_list_can_be_asked_from_another_thread() {
        let frame = std::thread::spawn(|| Mac.settings_window())
            .join()
            .expect("the question answered");
        assert!(frame.is_none_or(|frame| frame.width >= 500.));
    }

    #[test]
    fn a_colour_is_told_apart_from_its_alpha() {
        assert_eq!(
            straight(vec![64, 0, 128, 128, 9, 9, 9, 0]),
            [128, 0, 255, 128, 0, 0, 0, 0]
        );
    }
}
