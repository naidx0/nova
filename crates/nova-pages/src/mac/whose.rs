//! Whose page fills the screen, and how one gets out. The engine takes the page to a window of its own then, where nothing of
//! ours is, so what the kit draws elsewhere (`.page-whose`) stands there as a view of the system.

use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2::{Message, msg_send};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSAutoresizingMaskOptions, NSColor, NSFont, NSTextField, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSString, ns_string};
use objc2_web_kit::WKFullscreenState;

use super::Page;
use super::both::Timer;
use super::pane::dark;
use crate::{LEAVES, SAYS_WHOSE, fills_the_screen};

/// As `.floats`: its height, what is left free at its sides, between its words and above it.
const HIGH: f64 = 44.0;
const SIDE: f64 = 16.0;
const GAP: f64 = 6.0;
const TOP: f64 = 16.0;
/// `--comes` and `--goes`.
const COMES: f64 = 0.09;
const GOES: f64 = 0.06;

impl Page {
    pub fn says_whose(self: &Rc<Self>) {
        let Some((view, inner)) = self.view().zip(self.up.upgrade()) else { return };
        // SAFETY: a live view on its own thread.
        let fills = unsafe { view.fullscreenState() } == WKFullscreenState::InFullscreen;
        if !fills {
            inner.stop_timer(self.id, Timer::Whose);
            self.whose.take().iter().for_each(|it| it.removeFromSuperview());
            return;
        }
        let Some(root) = view.window().and_then(|it| it.contentView()) else { return };
        let words = |text: &str, light: f64| {
            let it = NSTextField::labelWithString(&NSString::from_str(text), inner.main);
            it.setFont(Some(&NSFont::systemFontOfSize(14.0)));
            it.setTextColor(Some(&NSColor::colorWithWhite_alpha(light, 1.0)));
            it.sizeToFit();
            it
        };
        let all = [words(&fills_the_screen(&self.at()), 0.93), words(LEAVES, 0.6)];
        let wide = all.iter().map(|it| it.frame().size.width).sum::<f64>() + 2.0 * SIDE + GAP;
        let room = root.bounds().size;
        let top = if root.isFlipped() { TOP } else { room.height - TOP - HIGH };
        let glass = NSVisualEffectView::new(inner.main);
        glass.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
        glass.setMaterial(NSVisualEffectMaterial::HUDWindow);
        glass.setState(NSVisualEffectState::Active);
        dark(&glass);
        glass.setWantsLayer(true);
        if let Some(layer) = glass.layer() {
            // SAFETY: the view owns this layer, and both messages take plain values.
            let _: () = unsafe { msg_send![&*layer, setCornerRadius: HIGH / 2.0] };
            // SAFETY: as above.
            let _: () = unsafe { msg_send![&*layer, setMasksToBounds: true] };
        }
        glass.setFrame(CGRect::new(CGPoint::new((room.width - wide) / 2.0, top), CGSize::new(wide, HIGH)));
        let below = if root.isFlipped() {
            NSAutoresizingMaskOptions::ViewMaxYMargin
        } else {
            NSAutoresizingMaskOptions::ViewMinYMargin
        };
        glass.setAutoresizingMask(
            below | NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMaxXMargin,
        );
        let mut x = SIDE;
        for it in all {
            let size = it.frame().size;
            it.setFrameOrigin(CGPoint::new(x, (HIGH - size.height) / 2.0));
            glass.addSubview(&it);
            x += size.width + GAP;
        }
        glass.setAlphaValue(0.0);
        root.addSubview(&glass);
        fades(&glass, 1.0, COMES);
        self.whose.replace(Some(glass)).iter().for_each(|was| was.removeFromSuperview());
        inner.timer(self.id, Timer::Whose, SAYS_WHOSE);
    }

    pub fn said_whose(&self) {
        if let Some(it) = self.whose.take() {
            fades(&it, 0.0, GOES);
        }
    }
}

/// As quickly as `--lands` ends. What is gone then is taken away.
fn fades(view: &NSVisualEffectView, to: f64, takes: f64) {
    let (its, gone): (Retained<NSView>, _) = (Retained::into_super(view.retain()), Retained::into_super(view.retain()));
    let does = RcBlock::new(move |how: std::ptr::NonNull<NSAnimationContext>| {
        // SAFETY: the system hands over a live one for as long as this runs.
        let how = unsafe { how.as_ref() };
        how.setDuration(takes);
        if let Some(curve) = AnyClass::get(c"CAMediaTimingFunction") {
            // SAFETY: it takes a name of the system's and gives an object, which the context keeps.
            unsafe {
                let curve: Retained<objc2::runtime::AnyObject> =
                    msg_send![curve, functionWithName: ns_string!("easeOut")];
                let _: () = msg_send![how, setTimingFunction: &*curve];
            }
        }
        its.animator().setAlphaValue(to);
    });
    let ends = RcBlock::new(move || {
        if to == 0.0 {
            gone.removeFromSuperview();
        }
    });
    NSAnimationContext::runAnimationGroup_completionHandler(&does, Some(&ends));
}
