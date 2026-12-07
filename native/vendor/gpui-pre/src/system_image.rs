//! GIF and WebP through macOS ImageIO instead of the `image` crate's decoders (Nova patch, native/vendor/README.md):
//! the system already ships both, so the app does not carry its own copies (about 0.28 MB).

use image::{Delay, Frame, RgbaImage};
use smallvec::SmallVec;
use std::ffi::c_void;

type CFTypeRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(alloc: CFTypeRef, bytes: *const u8, len: isize) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, out: *mut c_void) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: CFTypeRef;
    fn CGColorSpaceCreateWithName(name: CFTypeRef) -> CFTypeRef;
    fn CGColorSpaceRelease(space: CFTypeRef);
    fn CGImageGetWidth(image: CFTypeRef) -> usize;
    fn CGImageGetHeight(image: CFTypeRef) -> usize;
    fn CGImageRelease(image: CFTypeRef);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: CFTypeRef,
        bitmap_info: u32,
    ) -> CFTypeRef;
    fn CGContextDrawImage(ctx: CFTypeRef, rect: CGRect, image: CFTypeRef);
    fn CGContextRelease(ctx: CFTypeRef);
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImagePropertyGIFDictionary: CFTypeRef;
    static kCGImagePropertyGIFDelayTime: CFTypeRef;
    static kCGImagePropertyGIFUnclampedDelayTime: CFTypeRef;
    static kCGImagePropertyWebPDictionary: CFTypeRef;
    static kCGImagePropertyWebPDelayTime: CFTypeRef;
    static kCGImagePropertyWebPUnclampedDelayTime: CFTypeRef;
    fn CGImageSourceCreateWithData(data: CFTypeRef, options: CFTypeRef) -> CFTypeRef;
    fn CGImageSourceGetCount(source: CFTypeRef) -> usize;
    fn CGImageSourceCreateImageAtIndex(source: CFTypeRef, index: usize, options: CFTypeRef) -> CFTypeRef;
    fn CGImageSourceCopyPropertiesAtIndex(source: CFTypeRef, index: usize, options: CFTypeRef) -> CFTypeRef;
}

const K_CF_NUMBER_DOUBLE: isize = 13;
/// RGBA bytes in memory order: kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big.
const RGBA_PREMULTIPLIED: u32 = 1 | (4 << 12);
/// Larger pictures are refused rather than allocated (256 MB of RGBA).
const MAX_PIXELS: usize = 64 * 1024 * 1024;

/// Releases a Core Foundation object when it goes out of scope.
struct Owned(CFTypeRef, unsafe extern "C" fn(CFTypeRef));

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: self.0 came from a Create or Copy call and is released once, by its matching function.
        unsafe { (self.1)(self.0) }
    }
}

fn owned(cf: CFTypeRef, release: unsafe extern "C" fn(CFTypeRef)) -> Option<Owned> {
    (!cf.is_null()).then(|| Owned(cf, release))
}

/// Every frame of a picture ImageIO can read, as straight-alpha sRGB RGBA, each with its delay (a still picture is one
/// frame). `None` when the bytes are not a picture or a frame cannot be drawn.
pub fn decode_with_system(bytes: &[u8]) -> Option<SmallVec<[Frame; 1]>> {
    // SAFETY: every pointer passed to these functions is either one they returned (checked non-null and released by
    // `Owned`) or a framework constant; the bitmap context draws into `buf`, which outlives it and is exactly
    // `height * width * 4` bytes, the context's `bytes_per_row * height`.
    unsafe {
        let data = owned(CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize), CFRelease)?;
        let source = owned(CGImageSourceCreateWithData(data.0, std::ptr::null()), CFRelease)?;
        let count = CGImageSourceGetCount(source.0);
        let space = owned(CGColorSpaceCreateWithName(kCGColorSpaceSRGB), CGColorSpaceRelease)?;
        let mut frames = SmallVec::new();
        for index in 0..count {
            let Some(image) = owned(CGImageSourceCreateImageAtIndex(source.0, index, std::ptr::null()), CGImageRelease)
            else {
                continue;
            };
            let (width, height) = (CGImageGetWidth(image.0), CGImageGetHeight(image.0));
            if width == 0 || height == 0 || width.checked_mul(height)? > MAX_PIXELS {
                return None;
            }
            let mut buf = vec![0u8; width * height * 4];
            let ctx = owned(
                CGBitmapContextCreate(buf.as_mut_ptr().cast(), width, height, 8, width * 4, space.0, RGBA_PREMULTIPLIED),
                CGContextRelease,
            )?;
            CGContextDrawImage(ctx.0, CGRect { x: 0., y: 0., w: width as f64, h: height as f64 }, image.0);
            drop(ctx);
            unpremultiply(&mut buf);
            let rgba = RgbaImage::from_raw(width as u32, height as u32, buf)?;
            frames.push(Frame::from_parts(rgba, 0, 0, frame_delay(source.0, index)));
        }
        (!frames.is_empty()).then_some(frames)
    }
}

/// A frame's delay from its GIF or WebP properties (the unclamped time when given), zero for a still picture.
unsafe fn frame_delay(source: CFTypeRef, index: usize) -> Delay {
    let none = Delay::from_numer_denom_ms(0, 1);
    // SAFETY: as in `decode_with_system`; the dictionary values are borrowed from `props`, which outlives them.
    unsafe {
        let Some(props) = owned(CGImageSourceCopyPropertiesAtIndex(source, index, std::ptr::null()), CFRelease) else {
            return none;
        };
        for (dict, unclamped, clamped) in [
            (kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime),
            (kCGImagePropertyWebPDictionary, kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime),
        ] {
            let d = CFDictionaryGetValue(props.0, dict);
            if d.is_null() {
                continue;
            }
            for key in [unclamped, clamped] {
                let n = CFDictionaryGetValue(d, key);
                let mut secs = 0f64;
                if !n.is_null() && CFNumberGetValue(n, K_CF_NUMBER_DOUBLE, (&mut secs as *mut f64).cast()) && secs > 0. {
                    return Delay::from_numer_denom_ms((secs * 1000.).round() as u32, 1);
                }
            }
        }
        none
    }
}

/// Core Graphics draws premultiplied; GPUI and the `image` crate hold straight alpha.
fn unpremultiply(buf: &mut [u8]) {
    for p in buf.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}
