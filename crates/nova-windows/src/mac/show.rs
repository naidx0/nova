//! The second pointer: a small blue one where the agent is at. It lies right over the window it belongs to, takes no press,
//! and never comes to the front. The system moves it, so it glides also while Nova is busy.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Instant;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSColor, NSImage, NSLineJoinStyle, NSPanel, NSScreen,
    NSWindowCollectionBehavior as Spaces, NSWindowOrderingMode, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CALayer, CAMediaTimingFunction, CATransaction};

use super::live;
use crate::line::{Act, Shared};
use crate::motion::{self, spot};
use crate::{LentId, Room, WindowId};

/// Whether the person wants things to move: a setting of the Mac.
pub fn moves() -> bool {
    !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// The sheet of the pointer and its shape, as on Windows.
const SHEET: f64 = 26.0;
const ARROW: [(f64, f64); 4] = [(2.0, 2.0), (20.7, 9.3), (12.3, 12.3), (9.3, 20.7)];
pub const GLIDES: f64 = 0.28;

/// What was shown at each window last: how often its pointer was sent somewhere, where the window was, and since when.
#[derive(Default)]
pub struct Show(BTreeMap<LentId, (u64, Room, Instant)>);

type Pointer = (Retained<NSPanel>, Retained<CALayer>, WindowId);

thread_local! {
    /// They live on the first thread, like all that one sees.
    static ALL: RefCell<BTreeMap<LentId, Pointer>> = RefCell::default();
}

impl Show {
    /// With each beat: the pointers of those that agents have now, and where their windows are.
    pub fn follow<'a>(&mut self, held: impl Iterator<Item = (&'a Shared, Room)>) {
        let mut now = BTreeMap::new();
        for (shared, window) in held {
            let _ = shared.stir.set(Box::new(|| ()));
            let Act { n, room, writes, .. } = shared.board().act.clone();
            let Some(to) = room else { continue };
            let before = self.0.remove(&shared.id).filter(|it| (it.0, it.1) == (n, window));
            if before.is_none() {
                points(shared.id, Some((shared.window, window, to, writes)));
            }
            let since = before.map_or_else(Instant::now, |it| it.2);
            if since.elapsed().as_secs_f64() > GLIDES / 2.0 {
                shared.note(|board| board.there = n);
            }
            now.insert(shared.id, (n, window, since));
        }
        std::mem::replace(&mut self.0, now).into_keys().for_each(|gone| points(gone, None));
    }
}

/// `to`: the window, where that is, the thing in it, and whether it writes there. None when it goes.
fn points(id: LentId, to: Option<(WindowId, Room, Room, bool)>) {
    DispatchQueue::main().exec_async(move || {
        let (Some(here), Some((window, room, thing, writes))) = (MainThreadMarker::new(), to) else {
            let gone = ALL.with_borrow_mut(|all| all.remove(&id));
            return gone.into_iter().for_each(|it| {
                it.0.orderOut(None);
                live::works(it.2, None);
            });
        };
        let high = NSScreen::screens(here).firstObject().map_or(0.0, |it| it.frame().size.height);
        let inside = thing.moved(-room.left, -room.top);
        let (x, y) = spot([inside.left, inside.top, inside.wide(), inside.high()].map(f64::from), writes, 1.0);
        let corner = NSPoint::new(room.left.into(), high - f64::from(room.bottom));
        let place = NSRect::new(corner, NSSize::new(room.wide().into(), room.high().into()));
        live::works(window, Some((x, y)));
        ALL.with_borrow_mut(|all| {
            let new = !all.contains_key(&id);
            let (panel, hand, _) = all.entry(id).or_insert_with(|| made(here, window));
            panel.setFrame_display(place, false);
            glides((!new).then_some(GLIDES), || hand.setPosition(NSPoint::new(x, f64::from(room.high()) - y)));
            panel.orderWindow_relativeTo(NSWindowOrderingMode::Above, window.0 as isize);
        });
    });
}

/// In so many seconds, or at once, as everything in Nova lands: `--lands` in tokens.css.
pub fn glides(seconds: Option<f64>, does: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(seconds.is_none() || !motion::moves());
    CATransaction::setAnimationDuration(seconds.unwrap_or_default());
    let lands = CAMediaTimingFunction::functionWithControlPoints(0.23, 1.0, 0.32, 1.0);
    CATransaction::setAnimationTimingFunction(Some(&lands));
    does();
    CATransaction::commit();
}

fn made(here: MainThreadMarker, window: WindowId) -> Pointer {
    let none = NSRect::default();
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let make = NSPanel::initWithContentRect_styleMask_backing_defer;
    let panel = make(NSPanel::alloc(here), none, style, NSBackingStoreType::Buffered, false);
    // SAFETY: Nova lets it go itself.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setIgnoresMouseEvents(true);
    panel.setHidesOnDeactivate(false);
    panel.setCollectionBehavior(Spaces::MoveToActiveSpace | Spaces::FullScreenAuxiliary);
    let hand = hand();
    if let Some(view) = panel.contentView() {
        view.setWantsLayer(true);
        view.layer().into_iter().for_each(|layer| layer.addSublayer(&hand));
    }
    (panel, hand, window)
}

/// The arrow itself, with its tip where it is at.
pub fn hand() -> Retained<CALayer> {
    let (hand, sheet) = (CALayer::new(), NSSize::new(SHEET, SHEET));
    let draws = RcBlock::new(|_: NSRect| {
        let shape = NSBezierPath::new();
        ARROW.iter().enumerate().for_each(|(n, (x, y))| {
            let at = NSPoint::new(*x, *y);
            if n == 0 { shape.moveToPoint(at) } else { shape.lineToPoint(at) }
        });
        shape.closePath();
        shape.setLineJoinStyle(NSLineJoinStyle::Round);
        // The light edge first, so that it shows on white, on black and on its own blue.
        let blue = NSColor::colorWithSRGBRed_green_blue_alpha(0.145, 0.388, 0.851, 1.0);
        for (line, color) in [(5.0, NSColor::whiteColor()), (1.8, blue)] {
            color.set();
            shape.setLineWidth(line);
            shape.stroke();
            shape.fill();
        }
        Bool::YES
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(sheet, true, &draws);
    // SAFETY: a layer takes an image as what it shows.
    unsafe { hand.setContents(Some(&image)) };
    hand.setBounds(NSRect::new(NSPoint::new(0.0, 0.0), sheet));
    hand.setAnchorPoint(NSPoint::new(ARROW[0].0 / SHEET, 1.0 - ARROW[0].1 / SHEET));
    hand
}
