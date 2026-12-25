//! Photos the `image` crate can't decode (HEIC, HEIF and AVIF, as phones and
//! cameras save them), decoded by the computer's own image reader so they can
//! be sent as PNG or JPEG like any other photo.
//!
//! Each system has its own reader: ImageIO on macOS, the Windows Imaging
//! Component on Windows, and libheif on Linux, loaded only when a photo needs
//! it. A system that can't read the photo says what to install. Reading here
//! rather than bundling a decoder keeps HEVC and AV1 decoding, and their
//! licences, out of the app.

use image::DynamicImage;

/// The photo types only the system's reader decodes, by media type.
pub(super) fn needs_system(mime: &str) -> bool {
    matches!(mime, "image/heic" | "image/heif" | "image/avif")
}

/// Decodes `bytes`, a photo of type `mime`, at most `max_edge` pixels on its
/// longest side where the reader can scale as it decodes, turned upright as
/// its orientation says. The error says why in words for the person.
pub(super) fn decode(bytes: &[u8], mime: &str, max_edge: u32) -> Result<DynamicImage, String> {
    platform::decode(bytes, mime, max_edge)
}

#[cfg(target_os = "macos")]
mod platform {
    use image::DynamicImage;
    use objc2_core_foundation::{
        CFBoolean, CFData, CFDictionary, CFMutableData, CFNumber, CFString, CFType,
    };
    use objc2_image_io::{
        CGImageDestination, CGImageSource, kCGImageSourceCreateThumbnailFromImageAlways,
        kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize,
    };

    const UNREADABLE: &str = "This photo couldn\u{2019}t be read.";

    /// ImageIO reads every type here on every macOS the app runs on. It
    /// scales and turns the photo upright as it reads it, then writes PNG for
    /// the `image` crate to take from there.
    pub(super) fn decode(bytes: &[u8], _mime: &str, max_edge: u32) -> Result<DynamicImage, String> {
        let data = CFData::from_bytes(bytes);
        // SAFETY: no options are passed.
        let source = unsafe { CGImageSource::with_data(&data, None) }.ok_or(UNREADABLE)?;
        let yes = CFBoolean::new(true);
        let edge = CFNumber::new_i64(i64::from(max_edge));
        // SAFETY: ImageIO's option keys are immutable statics it defines.
        let keys: [&CFString; 3] = unsafe {
            [
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceThumbnailMaxPixelSize,
            ]
        };
        let values: [&CFType; 3] = [yes.as_ref(), yes.as_ref(), (*edge).as_ref()];
        let options = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
        // SAFETY: each option holds the type ImageIO documents for its key.
        let image =
            unsafe { source.thumbnail_at_index(0, Some(options.as_ref())) }.ok_or(UNREADABLE)?;
        let out = CFMutableData::new(None, 0).ok_or(UNREADABLE)?;
        let png = CFString::from_static_str("public.png");
        // SAFETY: no options are passed; one image is added before finalizing.
        let written = unsafe {
            let destination =
                CGImageDestination::with_data(&out, &png, 1, None).ok_or(UNREADABLE)?;
            destination.add_image(&image, None);
            destination.finalize()
        };
        if !written {
            return Err(UNREADABLE.into());
        }
        image::load_from_memory(&out.to_vec()).map_err(|_| UNREADABLE.into())
    }
}

#[cfg(windows)]
mod platform {
    use image::{DynamicImage, RgbaImage};
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
        WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };

    /// Why Windows can't read a photo of type `mime`: HEIC and AVIF need
    /// Microsoft's codecs, which not every Windows has.
    fn missing(mime: &str) -> String {
        match mime {
            "image/avif" => "Windows can\u{2019}t read AVIF photos until Microsoft\u{2019}s AV1 \
                             Video Extension is installed from the Microsoft Store."
                .into(),
            _ => "Windows can\u{2019}t read HEIC photos until Microsoft\u{2019}s HEIF Image \
                  Extensions and HEVC Video Extensions are installed from the Microsoft Store."
                .into(),
        }
    }

    /// The Windows Imaging Component reads the photo through whichever codec
    /// the system has for it, then gives its pixels as RGBA.
    pub(super) fn decode(bytes: &[u8], mime: &str, _max_edge: u32) -> Result<DynamicImage, String> {
        // SAFETY: COM is started for this call on this thread and stopped
        // again only when this call started it; every object is released
        // before that.
        unsafe {
            let started = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let read = (|| -> windows::core::Result<RgbaImage> {
                let factory: IWICImagingFactory =
                    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
                let stream = factory.CreateStream()?;
                stream.InitializeFromMemory(bytes)?;
                let decoder = factory.CreateDecoderFromStream(
                    &stream,
                    std::ptr::null(),
                    WICDecodeMetadataCacheOnDemand,
                )?;
                let frame = decoder.GetFrame(0)?;
                let rgba = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &frame)?;
                let (mut width, mut height) = (0, 0);
                rgba.GetSize(&mut width, &mut height)?;
                let mut pixels = vec![0u8; width as usize * height as usize * 4];
                rgba.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
                RgbaImage::from_raw(width, height, pixels)
                    .ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))
            })();
            if started {
                CoUninitialize();
            }
            read.map(DynamicImage::ImageRgba8)
                .map_err(|_| missing(mime))
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::ffi::{c_char, c_int, c_void};

    use image::{DynamicImage, RgbaImage};
    use libloading::{Library, Symbol};

    const MISSING: &str = "Install libheif (libheif1 on Debian and Ubuntu) to attach HEIC and \
                           AVIF photos.";
    const UNREADABLE: &str = "This photo couldn\u{2019}t be read.";
    const NO_HEVC: &str = "Install libheif\u{2019}s HEVC decoder (libheif-plugin-libde265 on \
                           Debian and Ubuntu) to attach HEIC photos.";
    const NO_AV1: &str = "Install libheif\u{2019}s AV1 decoder (libheif-plugin-dav1d on Debian \
                          and Ubuntu) to attach AVIF photos.";

    // libheif's C interface, as its headers declare it.
    #[repr(C)]
    struct HeifError {
        code: c_int,
        subcode: c_int,
        message: *const c_char,
    }
    const COLORSPACE_RGB: c_int = 1;
    const CHROMA_INTERLEAVED_RGBA: c_int = 11;
    const CHANNEL_INTERLEAVED: c_int = 10;

    type ContextAlloc = unsafe extern "C" fn() -> *mut c_void;
    type ContextFree = unsafe extern "C" fn(*mut c_void);
    type ReadFromMemory =
        unsafe extern "C" fn(*mut c_void, *const c_void, usize, *const c_void) -> HeifError;
    type PrimaryHandle = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> HeifError;
    type Decode = unsafe extern "C" fn(
        *const c_void,
        *mut *mut c_void,
        c_int,
        c_int,
        *const c_void,
    ) -> HeifError;
    type Plane = unsafe extern "C" fn(*const c_void, c_int, *mut c_int) -> *const u8;
    type Dimension = unsafe extern "C" fn(*const c_void, c_int) -> c_int;
    type Release = unsafe extern "C" fn(*const c_void);
    type HaveDecoder = unsafe extern "C" fn(c_int) -> c_int;
    // `heif_compression_format`: what a HEIC and an AVIF photo are coded in.
    const COMPRESSION_HEVC: c_int = 1;
    const COMPRESSION_AV1: c_int = 4;

    /// libheif reads the photo, upright as its transforms say, as 8-bit
    /// RGBA. It is loaded when a photo needs it, so the app runs, and
    /// attaches every other photo, without it.
    pub(super) fn decode(bytes: &[u8], mime: &str, _max_edge: u32) -> Result<DynamicImage, String> {
        // SAFETY: loading libheif runs only its own initialisers.
        let library = unsafe { Library::new("libheif.so.1") }.map_err(|_| MISSING.to_string())?;
        // Newer distributions ship libheif's decoders as separate plugin
        // packages, so the library can be present and still read no photo.
        // That case names the package to install; "couldn't be read" is kept
        // for a photo a working decoder refuses.
        let (format, install) = if mime == "image/avif" {
            (COMPRESSION_AV1, NO_AV1)
        } else {
            (COMPRESSION_HEVC, NO_HEVC)
        };
        // SAFETY: the symbol has the type libheif's headers give it, and it
        // only reads the library's own table of decoders. A libheif too old
        // to have it also has its decoders built in.
        let lacks_decoder = unsafe {
            library
                .get::<HaveDecoder>(b"heif_have_decoder_for_format")
                .is_ok_and(|have| have(format) == 0)
        };
        if lacks_decoder {
            return Err(install.to_string());
        }
        // SAFETY: each symbol is looked up with the type libheif's headers
        // give it, and every object is freed on every path below.
        unsafe { read(&library, bytes) }.ok_or_else(|| UNREADABLE.to_string())
    }

    unsafe fn read(library: &Library, bytes: &[u8]) -> Option<DynamicImage> {
        unsafe {
            let alloc: Symbol<ContextAlloc> = library.get(b"heif_context_alloc").ok()?;
            let free: Symbol<ContextFree> = library.get(b"heif_context_free").ok()?;
            let from_memory: Symbol<ReadFromMemory> = library
                .get(b"heif_context_read_from_memory_without_copy")
                .ok()?;
            let primary: Symbol<PrimaryHandle> =
                library.get(b"heif_context_get_primary_image_handle").ok()?;
            let decode: Symbol<Decode> = library.get(b"heif_decode_image").ok()?;
            let plane: Symbol<Plane> = library.get(b"heif_image_get_plane_readonly").ok()?;
            let width: Symbol<Dimension> = library.get(b"heif_image_get_width").ok()?;
            let height: Symbol<Dimension> = library.get(b"heif_image_get_height").ok()?;
            let release_image: Symbol<Release> = library.get(b"heif_image_release").ok()?;
            let release_handle: Symbol<Release> = library.get(b"heif_image_handle_release").ok()?;

            let context = alloc();
            if context.is_null() {
                return None;
            }
            let mut handle = std::ptr::null_mut();
            let mut image = std::ptr::null_mut();
            let pixels = (|| {
                if from_memory(
                    context,
                    bytes.as_ptr().cast(),
                    bytes.len(),
                    std::ptr::null(),
                )
                .code
                    != 0
                    || primary(context, &mut handle).code != 0
                    || decode(
                        handle,
                        &mut image,
                        COLORSPACE_RGB,
                        CHROMA_INTERLEAVED_RGBA,
                        std::ptr::null(),
                    )
                    .code
                        != 0
                {
                    return None;
                }
                let (w, h) = (
                    width(image, CHANNEL_INTERLEAVED),
                    height(image, CHANNEL_INTERLEAVED),
                );
                let mut stride = 0;
                let data = plane(image, CHANNEL_INTERLEAVED, &mut stride);
                if data.is_null() || w <= 0 || h <= 0 || stride < w * 4 {
                    return None;
                }
                let (w, h, stride) = (w as usize, h as usize, stride as usize);
                let mut rgba = Vec::with_capacity(w * h * 4);
                for row in 0..h {
                    let start = data.add(row * stride);
                    rgba.extend_from_slice(std::slice::from_raw_parts(start, w * 4));
                }
                RgbaImage::from_raw(w as u32, h as u32, rgba)
            })();
            if !image.is_null() {
                release_image(image);
            }
            if !handle.is_null() {
                release_handle(handle);
            }
            free(context);
            pixels.map(DynamicImage::ImageRgba8)
        }
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod platform {
    pub(super) fn decode(
        _bytes: &[u8],
        _mime: &str,
        _max_edge: u32,
    ) -> Result<image::DynamicImage, String> {
        Err("This computer can\u{2019}t read this kind of photo.".into())
    }
}
