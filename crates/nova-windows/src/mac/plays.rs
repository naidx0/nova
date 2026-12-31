//! A small sign that the system plays over the picture of our window. Nova draws nothing while it goes on.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSWindow;
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{
    CGBitmapInfo, CGColor, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{
    CAAnimation, CABasicAnimation, CAFrameRateRange, CAKeyframeAnimation, CALayer, CAMediaTiming,
    CAMediaTimingFunction, CATransaction, kCAAnimationDiscrete, kCAGravityResize,
};

<<<<<<< the-base
use crate::{Room, Still};
||||||| 993d694b1b
use super::show::glides;
use crate::Room;
=======
use crate::Room;
>>>>>>> as-it-was

const PLAYS: &str = "plays";

pub struct Plays {
    into: Retained<NSWindow>,
    clip: Retained<CALayer>,
    sign: Retained<CALayer>,
}

impl Plays {
    /// `into`: the window of ours that it is shown in. None where the system cannot be told how often it may draw.
    pub fn new(into: isize) -> Option<Self> {
        MainThreadMarker::new()?;
        // SAFETY: a window of ours, asked for on this thread a moment ago.
        let into = unsafe { Retained::retain(into as *mut NSWindow) }?;
        if !CAAnimation::animation().respondsToSelector(sel!(setPreferredFrameRateRange:)) {
            return None;
        }
        let root = into.contentView()?;
        root.setWantsLayer(true);
        let [clip, sign] = [CALayer::new(), CALayer::new()];
        clip.setMasksToBounds(true);
        clip.setHidden(true);
        // Over what Nova draws.
        clip.setZPosition(1.0);
        // SAFETY: a word of the system.
        sign.setContentsGravity(unsafe { kCAGravityResize });
        clip.addSublayer(&sign);
        root.layer()?.addSublayer(&clip);
        Some(Self { into, clip, sign })
    }

    /// Each of these says whether the system plays it.
    ///
    /// These one after the other, round and round. `times`: when each of them comes, in seconds, and last when the first one
    /// comes again. `at`: where, in dots of the window. `began`: when
    /// the first one was there, by the clock of the system. `light`: how much of it shows.
    pub fn turns(&self, all: &[Still], times: &[f64], at: Room, began: f64, light: f32) -> bool {
        let images: Vec<_> = all.iter().filter_map(image).collect();
        let whole = times.last().copied().unwrap_or_default();
        if images.is_empty() || images.len() != all.len() || times.len() != all.len() + 1 || whole <= 0.0 {
            return self.hide();
        }
        let turns = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("contents")));
        let times: Vec<_> = times.iter().map(|it| NSNumber::new_f64(it / whole)).collect();
        // SAFETY: pictures for contents, and one time more than there are of them, as this kind wants it.
        unsafe {
            turns.setValues(Some(&NSArray::from_retained_slice(&images)));
            turns.setCalculationMode(kCAAnimationDiscrete);
        }
        turns.setKeyTimes(Some(&NSArray::from_retained_slice(&times)));
        turns.setDuration(whole);
        turns.setRepeatCount(f32::INFINITY);
        self.goes(&turns, began, 30.0);
        self.lies(at, [0.0, 0.0, f64::from(at.wide()), f64::from(at.high())], light, Some(&images[0]), Some(&turns));
        true
    }

    /// One that goes through its place from the left to the right once, slow, fast and slow again. Outside of its time
    /// nothing is seen. It is told of each time by itself, and not how often it comes.
    pub fn passes(&self, still: &Still, at: Room, began: f64, takes: f64, _: f64, light: f32) -> bool {
        let Some(image) = image(still) else { return self.hide() };
        let dots = self.into.backingScaleFactor();
        let (wide, room) = (still.wide as f64, f64::from(at.wide()));
        let goes = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("position.x")));
        let (from, to) = (NSNumber::new_f64(-wide / 2.0 / dots), NSNumber::new_f64((room + wide / 2.0) / dots));
        // SAFETY: numbers for a number.
        unsafe {
            goes.setFromValue(Some(&from));
            goes.setToValue(Some(&to));
        }
        goes.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(0.37, 0.0, 0.63, 1.0)));
        goes.setDuration(takes);
        // It goes 15 points and more from one picture to the next, and with 30 a second it is seen to jump.
        self.goes(&goes, began, 60.0);
        self.lies(at, [-wide, 0.0, wide, still.high as f64], light, Some(&image), Some(&goes));
        true
    }

<<<<<<< the-base
    /// Words in the colour `calm`, with a light that goes over them again and again. `covers`: how much of each dot their letters
    /// cover, by its alpha. `lights`: one row of dots that goes over them. It begins `from` dots beside them and goes `way`
    /// dots to the right in each round.
    #[allow(clippy::too_many_arguments)]
    pub fn shines(
        &self,
        covers: &Still,
        calm: [f64; 4],
        lights: &Still,
        at: Room,
        [from, way]: [f64; 2],
        began: f64,
        takes: f64,
    ) -> bool {
        let (Some(covers), Some(light)) = (image(covers), image(lights)) else { return self.hide() };
        let dots = self.into.backingScaleFactor();
        let (wide, high) = (lights.wide as f64, f64::from(at.high()));
        let goes = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("position.x")));
        let [from_x, to_x] = [from, from + way].map(|it| NSNumber::new_f64((it + wide / 2.0) / dots));
        // SAFETY: numbers for a number.
        unsafe {
            goes.setFromValue(Some(&from_x));
            goes.setToValue(Some(&to_x));
        }
        goes.setDuration(takes);
        goes.setRepeatCount(f32::INFINITY);
        self.goes(&goes, began, 60.0);
        at_once(|| {
            self.lies(at, [from, 0.0, wide, high], 1.0, Some(&light), Some(&goes));
            let letters = CALayer::new();
            letters.setFrame(self.clip.bounds());
            letters.setContentsScale(dots);
            // SAFETY: a word of the system, a picture, and a layer that nothing else has.
            unsafe {
                letters.setContentsGravity(kCAGravityResize);
                letters.setContents(Some(&covers));
                self.clip.setMask(Some(&letters));
            }
            let [r, g, b, a] = calm;
            self.clip.setBackgroundColor(Some(&CGColor::new_srgb(r, g, b, a)));
        });
        true
    }

    /// Nothing of it is seen, for it cannot be played.
    fn hide(&self) -> bool {
        at_once(|| {
||||||| 993d694b1b
    pub fn hide(&self) {
        glides(None, || {
=======
    /// Words in the colour `calm`, with a light that goes over them again and again. `covers`: how much of each dot their letters
    /// cover, by its alpha. `lights`: one row of dots that goes over them. It begins `from` dots beside them and goes `way`
    /// dots to the right in each round.
    #[allow(clippy::too_many_arguments)]
    pub fn shines(
        &self,
        covers: &Still,
        calm: [f64; 4],
        lights: &Still,
        at: Room,
        [from, way]: [f64; 2],
        began: f64,
        takes: f64,
    ) {
        let (Some(covers), Some(light)) = (image(covers), image(lights)) else { return self.hide() };
        let dots = self.into.backingScaleFactor();
        let (wide, high) = (lights.wide as f64, f64::from(at.high()));
        let goes = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("position.x")));
        let [from_x, to_x] = [from, from + way].map(|it| NSNumber::new_f64((it + wide / 2.0) / dots));
        // SAFETY: numbers for a number.
        unsafe {
            goes.setFromValue(Some(&from_x));
            goes.setToValue(Some(&to_x));
        }
        goes.setDuration(takes);
        goes.setRepeatCount(f32::INFINITY);
        self.goes(&goes, began, 60.0);
        at_once(|| {
            self.lies(at, [from, 0.0, wide, high], 1.0, Some(&light), Some(&goes));
            let letters = CALayer::new();
            letters.setFrame(self.clip.bounds());
            letters.setContentsScale(dots);
            // SAFETY: a word of the system, a picture, and a layer that nothing else has.
            unsafe {
                letters.setContentsGravity(kCAGravityResize);
                letters.setContents(Some(&covers));
                self.clip.setMask(Some(&letters));
            }
            let [r, g, b, a] = calm;
            self.clip.setBackgroundColor(Some(&CGColor::new_srgb(r, g, b, a)));
        });
    }

    pub fn hide(&self) {
        at_once(|| {
>>>>>>> as-it-was
            self.clip.setHidden(true);
            self.sign.removeAllAnimations();
        });
        false
    }

    fn goes(&self, it: &CAAnimation, began: f64, most: f32) {
        it.setBeginTime(began);
        it.setRemovedOnCompletion(false);
        it.setPreferredFrameRateRange(CAFrameRateRange::new(most / 2.0, most, most));
    }

    /// `inside`: the sign in there, in dots from the left and from above.
    fn lies(&self, at: Room, inside: [f64; 4], light: f32, image: Option<&AnyObject>, plays: Option<&CAAnimation>) {
        let dots = self.into.backingScaleFactor();
        let [left, top, wide, high] = [at.left, at.top, at.wide(), at.high()].map(|it| f64::from(it) / dots);
        let root = self.into.contentView();
        let from_above = root.as_ref().is_some_and(|it| it.isFlipped());
        let whole = root.map_or(0.0, |it| it.bounds().size.height);
        let y = if from_above { top } else { whole - top - high };
        let [x, from_top, w, h] = inside.map(|it| it / dots);
        at_once(|| {
            self.clip.setFrame(NSRect::new(NSPoint::new(left, y), NSSize::new(wide, high)));
            self.sign.setFrame(NSRect::new(NSPoint::new(x, high - from_top - h), NSSize::new(w, h)));
            self.sign.setContentsScale(dots);
            self.sign.setOpacity(light);
            // SAFETY: a picture.
            unsafe { self.sign.setContents(image) };
            self.sign.removeAllAnimations();
            if let Some(it) = plays {
                self.sign.addAnimation_forKey(it, Some(&NSString::from_str(PLAYS)));
            }
            self.clip.setHidden(false);
        });
    }
}

impl Drop for Plays {
    fn drop(&mut self) {
        at_once(|| self.clip.removeFromSuperlayer());
    }
}

/// What changes in it does not glide. `glides` is not for this: it gives its own course to each animation that is added in it,
/// and a sign ran through its round in a moment and stood still for the rest of it.
fn at_once(does: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    does();
    CATransaction::commit();
}

fn image(it: &Still) -> Option<Retained<AnyObject>> {
    let bytes = CFData::from_bytes(&it.dots);
    let provider = CGDataProvider::with_cf_data(Some(&bytes))?;
    // SAFETY: a name of the system.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let how = CGBitmapInfo(CGImageAlphaInfo::PremultipliedLast.0);
    if it.dots.len() != it.wide * it.high * 4 {
        return None;
    }
    // SAFETY: as many bytes as the numbers say, which was just looked at.
    let image = unsafe {
        CGImage::new(
            it.wide,
            it.high,
            8,
            32,
            it.wide * 4,
            Some(&space),
            how,
            Some(&provider),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }?;
    // SAFETY: a picture is an object like others.
    unsafe { Retained::retain(CFRetained::as_ptr(&image).as_ptr().cast()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Core Animation writes the course of a transaction into what is added in it.
    #[test]
    fn what_is_played_keeps_its_own_course() {
        let (layer, name) = (CALayer::new(), NSString::from_str(PLAYS));
        let turns = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("contents")));
        turns.setDuration(1.0);
        // As `goes` says it, too. Else one on a layer that no window has is gone at once.
        turns.setRemovedOnCompletion(false);
        at_once(|| layer.addAnimation_forKey(&turns, Some(&name)));
        // SAFETY: a name of ours, and what comes is only read.
        let plays = unsafe { layer.animationForKey(&name) }.unwrap();
        assert!(plays.timingFunction().is_none(), "it does not go evenly");
        assert_eq!(plays.duration(), 1.0);
    }
}
