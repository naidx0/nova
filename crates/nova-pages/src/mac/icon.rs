//! The icon of a page. The engine gives none, so the page is asked where its icons are, and the best one is fetched apart
//! from it, with no cookie of anybody.

use std::cell::RefCell;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, define_class, msg_send};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::*;

use crate::icon::may;

/// Longer than any icon.
const MOST: usize = 1 << 20;
/// Wider than any icon.
const WIDEST: isize = 4096;

define_class!(
    /// Keeps a site outside from sending Nova to an address in the network of this computer.
    // SAFETY: a plain object without fields and without `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "NovaIconRoad"]
    struct Road;

    unsafe impl NSObjectProtocol for Road {}
    unsafe impl NSURLSessionDelegate for Road {}

    unsafe impl NSURLSessionTaskDelegate for Road {
        #[unsafe(method(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:))]
        fn turns(
            &self,
            _: &NSURLSession,
            task: &NSURLSessionTask,
            _: &NSHTTPURLResponse,
            to: &NSURLRequest,
            go: &DynBlock<dyn Fn(*mut NSURLRequest)>,
        ) {
            let address = |it: &NSURLRequest| Some(it.URL()?.absoluteString()?.to_string());
            let from = task.originalRequest().and_then(|it| address(&it)).unwrap_or_default();
            let goes = address(to).is_some_and(|to| may(&from, &to));
            go.call((if goes { std::ptr::from_ref(to).cast_mut() } else { std::ptr::null_mut() },));
        }
    }
);

pub fn from_nobody() -> Retained<NSURLSession> {
    let how = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    how.setHTTPShouldSetCookies(false);
    how.setTimeoutIntervalForRequest(10.0);
    // SAFETY: a plain object, which the session keeps; the answers come on the main thread.
    unsafe {
        let road: Retained<Road> = msg_send![Road::alloc(), init];
        let road = ProtocolObject::from_retained(road);
        NSURLSession::sessionWithConfiguration_delegate_delegateQueue(
            &how,
            Some(&road),
            Some(&NSOperationQueue::mainQueue()),
        )
    }
}

/// Looks for one icon.
pub struct Search {
    /// The address of the page.
    pub page: String,
    /// Where its icons are, the best one first.
    pub all: Vec<String>,
    /// So many dots are needed.
    pub side: u32,
    /// Gets it as PNG.
    pub done: Box<dyn FnOnce(Option<Vec<u8>>)>,
}

/// One after the other until one is large enough, else the largest that was there.
pub fn fetch(by: &Retained<NSURLSession>, it: Search) {
    goes_on(by, it, None);
}

fn goes_on(by: &Retained<NSURLSession>, mut it: Search, best: Option<Icon>) {
    let web =
        |url: &NSURL| url.scheme().is_some_and(|s| ["http", "https", "data"].contains(&&*s.to_string().to_lowercase()));
    let next = loop {
        if it.all.is_empty() {
            return (it.done)(best.map(|it| it.png));
        }
        // A page may name any address, a file of this computer too.
        let address = it.all.remove(0);
        if may(&it.page, &address)
            && let Some(url) = NSURL::URLWithString(&NSString::from_str(&address)).filter(|url| web(url))
        {
            break url;
        }
    };
    let (session, rest) = (by.clone(), RefCell::new(Some((it, best))));
    let answer = RcBlock::new(move |data: *mut NSData, how: *mut NSURLResponse, _: *mut NSError| {
        let Some((it, best)) = rest.take() else { return };
        // SAFETY: the system hands over live objects or nothing.
        let (data, how) = unsafe { (data.as_ref(), how.as_ref()) };
        let there = how
            .and_then(|how| how.downcast_ref::<NSHTTPURLResponse>())
            .is_none_or(|how| (200..300).contains(&how.statusCode()));
        let new = data.filter(|data| there && data.length() <= MOST).and_then(|data| drawn(data, it.side));
        let best = match (new, best) {
            (Some(new), Some(best)) => Some(if new.side > best.side { new } else { best }),
            (new, best) => new.or(best),
        };
        if best.as_ref().is_some_and(|best| best.side >= it.side) {
            return (it.done)(best.map(|it| it.png));
        }
        goes_on(&session, it, best);
    });
    // SAFETY: the answer comes on the main thread, where this was made.
    unsafe { by.dataTaskWithURL_completionHandler(&next, &answer) }.resume();
}

struct Icon {
    side: u32,
    png: Vec<u8>,
}

/// In so many dots, each of them drawn once. A smaller one stays as it is.
fn drawn(data: &NSData, side: u32) -> Option<Icon> {
    let image = NSImage::initWithData(NSImage::alloc(), data)?;
    let dots = painted(&image, side)?;
    Some(Icon { side: u32::try_from(dots.pixelsWide()).ok()?, png: encoded(&dots, NSBitmapImageFileType::PNG)? })
}

/// Four bytes a dot, row by row from the top.
pub fn painted(image: &NSImage, side: u32) -> Option<Retained<NSBitmapImageRep>> {
    let size = image.size();
    if !(size.width > 0.0 && size.height > 0.0) {
        return None;
    }
    // One of lines has no dots of its own.
    let own = |it: Retained<NSImageRep>| it.pixelsWide().max(it.pixelsHigh());
    let all: Vec<_> = image.representations().iter().map(own).collect();
    let lines = all.contains(&0);
    let most = all.into_iter().max().filter(|it| *it <= WIDEST)?;
    let side = if lines { side } else { side.min(u32::try_from(most).ok()?) };
    let n = side as isize;
    // SAFETY: the system makes the room itself, four bytes a dot.
    let dots = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), n, n, 8, 4, true, false, NSDeviceRGBColorSpace, n * 4, 32,
        )
    }?
    .bitmapImageRepByRetaggingWithColorSpace(&NSColorSpace::sRGBColorSpace())?;
    let to = NSGraphicsContext::graphicsContextWithBitmapImageRep(&dots)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&to));
    to.setImageInterpolation(NSImageInterpolation::High);
    let fits = f64::from(side) / size.width.max(size.height);
    let size = CGSize { width: size.width * fits, height: size.height * fits };
    let origin = CGPoint { x: (f64::from(side) - size.width) / 2.0, y: (f64::from(side) - size.height) / 2.0 };
    image.drawInRect_fromRect_operation_fraction(
        CGRect { origin, size },
        CGRect::ZERO,
        NSCompositingOperation::Copy,
        1.0,
    );
    to.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    // The system draws nothing of some that a browser would draw.
    let bytes = dots.bitmapData();
    // SAFETY: the room of the picture, which lives until the end of this.
    let bytes = (!bytes.is_null()).then(|| unsafe { std::slice::from_raw_parts(bytes, (side * side * 4) as usize) })?;
    if bytes.iter().skip(3).step_by(4).all(|it| *it == 0) {
        return None;
    }
    Some(dots)
}

fn encoded(dots: &NSBitmapImageRep, kind: NSBitmapImageFileType) -> Option<Vec<u8>> {
    // SAFETY: no properties, so none of a wrong kind.
    Some(unsafe { dots.representationUsingType_properties(kind, &NSDictionary::new()) }?.to_vec())
}

/// A picture of a page as a file.
pub fn as_file(image: &NSImage, kind: NSBitmapImageFileType) -> Option<Vec<u8>> {
    let mut room = CGRect { origin: CGPoint::ZERO, size: image.size() };
    // SAFETY: the room outlives the call.
    let drawn = unsafe { image.CGImageForProposedRect_context_hints(&mut room, None, None) }?;
    encoded(&NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &drawn), kind)
}
