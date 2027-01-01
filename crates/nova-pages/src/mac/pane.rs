//! The live page sits below the window's picture. A transparent view above it hands only
//! uncovered presses through. AppKit still chooses the exact control and delivers the event.
use super::{Page, PageId, Pages, Place};
use crate::Glass;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions, NSColor,
    NSDragOperation, NSEvent, NSEventModifierFlags, NSEventType, NSTrackingArea, NSTrackingAreaOptions, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSProcessInfo;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

type Takes = Box<dyn Fn(f64, f64) -> bool>;

// AppKit can send a move to WebKit's tracking observer without first asking hitTest:.
pub struct Tracking {
    pub page: Weak<Page>,
    areas: RefCell<Vec<Area>>,
    /// Where its menu was opened.
    pub at: Cell<CGPoint>,
    /// What the engine does for the line of the menu that opens a tab.
    pub opens: RefCell<Option<(Retained<AnyObject>, Sel)>>,
}

type Area = (Retained<NSTrackingArea>, Retained<Pointer>);

pub(super) struct Observer {
    page: Weak<Page>,
    area: Retained<NSTrackingArea>,
    last: Cell<Option<CGPoint>>,
}

impl Tracking {
    pub fn new(page: &Rc<Page>) -> Self {
        Self { page: Rc::downgrade(page), areas: RefCell::default(), at: Cell::default(), opens: RefCell::default() }
    }

    pub fn add(&self, area: &NSTrackingArea, main: MainThreadMarker) -> Option<Retained<NSTrackingArea>> {
        if !area.options().contains(NSTrackingAreaOptions::MouseMoved) {
            return None;
        }
        let observer = Pointer::alloc(main).set_ivars(Observer {
            page: self.page.clone(),
            area: area.retain(),
            last: Cell::default(),
        });
        // SAFETY: the new observer implements the tracking messages and lives as long as the area.
        let (owner, placed) = unsafe {
            let owner: Retained<Pointer> = msg_send![super(observer), init];
            let placed = NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                area.rect(),
                area.options(),
                Some(&owner),
                area.userInfo().as_deref(),
            );
            (owner, placed)
        };
        self.areas.borrow_mut().push((placed.clone(), owner));
        Some(placed)
    }

    pub fn remove(&self, area: &NSTrackingArea) -> Option<Area> {
        let mut areas = self.areas.borrow_mut();
        let at = areas.iter().position(|(placed, owner)| **placed == *area || *owner.ivars().area == *area)?;
        Some(areas.swap_remove(at))
    }

    fn covered(&self, touch: &Touch) -> Vec<Retained<Pointer>> {
        // End the borrow before calling back into WebKit. It can replace an area.
        self.areas
            .borrow()
            .iter()
            .filter(|(_, owner)| owner.ivars().last.get().is_some_and(|at| !touch.takes(at)))
            .map(|(_, owner)| owner.clone())
            .collect()
    }
}

define_class!(
    // SAFETY: this object handles only AppKit tracking messages on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NovaPagePointer"]
    #[ivars = Observer]
    pub(super) struct Pointer;

    impl Pointer {
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, event: &NSEvent) {
            if let Some(owner) = self.target(event,sel!(mouseMoved:)) {
                // SAFETY: target checks this selector on the original tracking owner.
                unsafe { msg_send![&*owner, mouseMoved: event] }
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn entered(&self, event: &NSEvent) {
            if let Some(owner) = self.target(event,sel!(mouseEntered:)) {
                // SAFETY: as above.
                unsafe { msg_send![&*owner, mouseEntered: event] }
            }
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, event: &NSEvent) {
            if let Some(owner) = self.target(event,sel!(mouseExited:)) {
                // SAFETY: as above.
                unsafe { msg_send![&*owner, mouseExited: event] }
            }
        }

        #[unsafe(method(cursorUpdate:))]
        fn cursor(&self, event: &NSEvent) {
            if let Some(owner) = self.target(event,sel!(cursorUpdate:)) {
                // SAFETY: as above.
                unsafe { msg_send![&*owner, cursorUpdate: event] }
            }
        }
    }
);

impl Pointer {
    fn leave(&self, window: isize) {
        if self.ivars().last.take().is_none() {
            return;
        }
        // SAFETY: the pointer left the exposed area. There is no additional tracking data.
        let event = unsafe {
            NSEvent::enterExitEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_trackingNumber_userData(
                NSEventType::MouseExited, CGPoint { x: -1., y: -1. }, NSEventModifierFlags::empty(),
                NSProcessInfo::processInfo().systemUptime(), window, None, 0, 0, std::ptr::null_mut()
            )
        };
        if let Some(event) = event {
            // SAFETY: our own tracking method takes this event.
            let _: () = unsafe { msg_send![self, mouseExited: &*event] };
        }
    }

    fn target(&self, event: &NSEvent, message: Sel) -> Option<Retained<AnyObject>> {
        let Observer { page, area, last } = self.ivars();
        let page = page.upgrade()?;
        let inner = page.up.upgrade()?;
        if message == sel!(mouseExited:) {
            last.set(None);
        } else if !page.hand.acts.get()
            && event.windowNumber() == inner.window.windowNumber()
            && let Some(pane) = inner.panes.try_borrow().ok()?.get(&page.id)
        {
            let root = inner.window.contentView()?;
            let at = root.convertPoint_fromView(event.locationInWindow(), None);
            if !pane.0.takes(at) {
                self.leave(event.windowNumber());
                return None;
            }
            last.set(Some(at));
        }
        let owner = area.owner()?;
        // SAFETY: every Objective-C object can say which messages it accepts.
        let accepts: bool = unsafe { msg_send![&*owner, respondsToSelector: message] };
        accepts.then_some(owner)
    }
}

/// The same opaque ground before the first drawing, between pages and at a rounding edge.
pub(super) fn wall(view: &NSView) {
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        let level = f64::from(crate::ground()) / 255.0;
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(level, level, level, 1.0);
        // SAFETY: the view owns this layer, and the colour lives through the call.
        let _: () = unsafe { msg_send![&*layer, setBackgroundColor: &*color.CGColor()] };
    }
}

struct Hit {
    room: Retained<Touch>,
    takes: RefCell<Takes>,
    page: Weak<Page>,
    /// What the window itself does with a thing that is dragged over what lies above the page.
    canvas: Retained<NSView>,
    /// Which of the two a dragged thing is over now.
    over: RefCell<Option<Retained<NSView>>>,
}

define_class!(
    // SAFETY: a view may be subclassed and is made and used on the main thread.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NovaPageHit"]
    #[ivars = Option<Hit>]
    struct Touch;

    impl Touch {
        // SAFETY: NSView's hitTest: takes a point in the superview's coordinates.
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, point: CGPoint) -> Option<Retained<NSView>> {
            self.target(point)
        }

        // A file that is dragged comes to the topmost view that takes such things, and that is this one.
        #[unsafe(method(draggingEntered:))]
        fn comes(&self, it: &AnyObject) -> NSDragOperation {
            self.drags(it)
        }

        #[unsafe(method(draggingUpdated:))]
        fn moves(&self, it: &AnyObject) -> NSDragOperation {
            self.drags(it)
        }

        #[unsafe(method(draggingExited:))]
        fn leaves(&self, it: Option<&AnyObject>) {
            if let Some(was) = self.ivars().as_ref().and_then(|hit| hit.over.take()) {
                gone(&was, it);
            }
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn may_fall(&self, it: &AnyObject) -> bool {
            self.over().is_some_and(|to| {
                !does(&to, sel!(prepareForDragOperation:))
                    // SAFETY: it knows this message, and the system wrote what goes along.
                    || unsafe { msg_send![&*to, prepareForDragOperation: it] }
            })
        }

        #[unsafe(method(performDragOperation:))]
        fn falls(&self, it: &AnyObject) -> bool {
            self.over().filter(|to| does(to, sel!(performDragOperation:))).is_some_and(|to| {
                // SAFETY: as above.
                unsafe { msg_send![&*to, performDragOperation: it] }
            })
        }

        #[unsafe(method(concludeDragOperation:))]
        fn fell(&self, it: Option<&AnyObject>) {
            let to = self.ivars().as_ref().and_then(|hit| hit.over.take());
            if let Some(to) = to.filter(|to| does(to, sel!(concludeDragOperation:))) {
                // SAFETY: as above.
                unsafe { msg_send![&*to, concludeDragOperation: it] }
            }
        }
    }
);

fn does(view: &NSView, what: Sel) -> bool {
    // SAFETY: every Objective-C object can say which messages it accepts.
    unsafe { msg_send![view, respondsToSelector: what] }
}

fn gone(from: &NSView, it: Option<&AnyObject>) {
    if does(from, sel!(draggingExited:)) {
        // SAFETY: it knows this message, and the system wrote what goes along.
        unsafe { msg_send![from, draggingExited: it] }
    }
}

impl Touch {
    fn over(&self) -> Option<Retained<NSView>> {
        self.ivars().as_ref()?.over.borrow().clone()
    }

    /// The page has it where the page shows, and the window where something of the window lies above.
    fn drags(&self, it: &AnyObject) -> NSDragOperation {
        let none = NSDragOperation::None;
        let (Some(hit), Some(window)) = (self.ivars(), self.window()) else { return none };
        let Some(root) = window.contentView() else { return none };
        // SAFETY: what is dragged says where it is, in its window.
        let at: CGPoint = unsafe { msg_send![it, draggingLocation] };
        let page = hit.page.upgrade().and_then(|page| page.view());
        let to: Retained<NSView> = match page.filter(|_| self.takes(root.convertPoint_fromView(at, None))) {
            Some(view) => view.seat().retain(),
            None => hit.canvas.clone(),
        };
        let was = hit.over.replace(Some(to.clone()));
        let same = was.as_ref().is_some_and(|was| **was == *to);
        if let Some(was) = was.filter(|_| !same) {
            gone(&was, Some(it));
        }
        let what = if same { sel!(draggingUpdated:) } else { sel!(draggingEntered:) };
        if !does(&to, what) {
            return none;
        }
        // SAFETY: it knows this message, and the system wrote what goes along.
        unsafe { if same { msg_send![&*to, draggingUpdated: it] } else { msg_send![&*to, draggingEntered: it] } }
    }

    fn takes(&self, point: CGPoint) -> bool {
        let Some(hit) = self.ivars() else { return false };
        let Some(window) = self.window() else { return false };
        let scale = window.backingScaleFactor();
        // SAFETY: the view is attached to its window on this thread.
        let Some(root) = (unsafe { self.superview() }) else { return false };
        let y = if root.isFlipped() { point.y } else { root.bounds().size.height - point.y };
        (hit.takes.borrow())(point.x * scale, y * scale)
    }

    fn target(&self, point: CGPoint) -> Option<Retained<NSView>> {
        // An unhandled event can reach the sibling below. Only the top view may start a hit.
        if !self.takes(point) {
            return None;
        }
        let room = &*self.ivars().as_ref()?.room;
        // SAFETY: both views share a parent. Ask NSView to find the control in the lower one.
        unsafe { msg_send![super(room), hitTest: point] }
    }
}

pub(super) struct Pane(Retained<Touch>);

impl Drop for Pane {
    fn drop(&mut self) {
        self.0.removeFromSuperview();
        if let Some(hit) = self.0.ivars() {
            hit.room.removeFromSuperview();
        }
    }
}

/// Where that is for the system, which may count from below.
fn within(root: &NSView, [x, top, width, height]: [f64; 4]) -> CGRect {
    let y = if root.isFlipped() { top } else { root.bounds().size.height - top - height };
    CGRect { origin: CGPoint { x, y }, size: CGSize { width, height } }
}

impl Pages {
    /// Before the kit cuts its first hole. Its drawing view is last, above the hidden material.
    pub fn prepare_under(&self) {
        if self.0.canvas.get().is_none()
            && let Some(root) = self.0.window.contentView()
            && let Some(canvas) = root.subviews().lastObject()
        {
            wall(&root);
            _ = self.0.canvas.set(canvas);
        }
    }

    /// The window has another ground.
    pub(super) fn grounds(&self) {
        if self.0.canvas.get().is_some()
            && let Some(root) = self.0.window.contentView()
        {
            wall(&root);
        }
        self.0.panes.borrow().values().filter_map(|it| it.0.ivars().as_ref()).for_each(|hit| wall(&hit.room));
    }

    /// All the glass that lies over pages now, from below to above. With `place_under`, in the transaction of the picture.
    pub fn glass(&self, all: &[Glass]) {
        let inner = &self.0;
        let (Some(root), Some(canvas)) = (inner.window.contentView(), inner.canvas.get()) else { return };
        let mut views = inner.glass.borrow_mut();
        let kept = views.len().min(all.len());
        views.drain(kept..).for_each(|gone| gone.removeFromSuperview());
        for _ in kept..all.len() {
            let view = NSVisualEffectView::new(inner.main);
            view.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
            // The one that takes least of the colour. Nova is dark whatever the system is.
            view.setMaterial(NSVisualEffectMaterial::HUDWindow);
            dark(&view);
            view.setState(NSVisualEffectState::Active);
            view.setWantsLayer(true);
            root.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(canvas));
            views.push(view);
        }
        let scale = inner.window.backingScaleFactor();
        for (view, glass) in views.iter().zip(all) {
            view.setFrame(within(&root, glass.room.map(|n| n / scale)));
            view.setAlphaValue(glass.there);
            if let Some(layer) = view.layer() {
                // SAFETY: the view owns this layer, and both messages take plain values.
                let _: () = unsafe { msg_send![&*layer, setCornerRadius: glass.corner / scale] };
                // SAFETY: as above.
                let _: () = unsafe { msg_send![&*layer, setMasksToBounds: true] };
            }
            // Else its blur gets the new size one picture later.
            view.layoutSubtreeIfNeeded();
            view.displayIfNeeded();
        }
    }

    /// Frame and pointer coordinates in physical pixels from the top left of the window.
    pub fn place_under(&self, id: PageId, room: [i32; 4], takes: impl Fn(f64, f64) -> bool + 'static) {
        let inner = &self.0;
        let Some(page) = inner.page(id) else { return };
        let Some(root) = inner.window.contentView() else { return };
        self.prepare_under();
        let Some(canvas) = inner.canvas.get() else { return };
        let scale = inner.window.backingScaleFactor();
        let frame = within(&root, room.map(|n| f64::from(n) / scale));
        let (visual, covered) = {
            let mut panes = inner.panes.borrow_mut();
            let pane = panes.entry(id).or_insert_with(|| {
                let make = |hit| {
                    let view = Touch::alloc(inner.main).set_ivars(hit);
                    // SAFETY: a new NSView on the main thread.
                    let touch: Retained<Touch> = unsafe { msg_send![super(view), initWithFrame: frame] };
                    touch.setAutoresizingMask(if root.isFlipped() {
                        NSAutoresizingMaskOptions::ViewMaxYMargin
                    } else {
                        NSAutoresizingMaskOptions::ViewMinYMargin
                    });
                    touch
                };
                let under = make(None);
                wall(&under);
                let glass = inner.glass.borrow();
                let above = glass.first().map_or(&**canvas, |it| it);
                root.addSubview_positioned_relativeTo(&under, NSWindowOrderingMode::Below, Some(above));
                let hit = Hit {
                    room: under,
                    takes: RefCell::new(Box::new(|_, _| false)),
                    page: Rc::downgrade(&page),
                    canvas: canvas.clone(),
                    over: RefCell::default(),
                };
                let touch = make(Some(hit));
                root.addSubview(&touch);
                Pane(touch)
            });
            let Some(hit) = pane.0.ivars() else { return };
            let its = Rc::downgrade(&page);
            let shows = move || its.upgrade().is_none_or(|page| !page.is_behind_its_picture());
            *hit.takes.borrow_mut() = Box::new(move |x, y| shows() && takes(x, y));
            pane.0.setFrame(frame);
            // The engine says what it takes once its view is there.
            if let Some(view) = page.view().filter(|_| pane.0.registeredDraggedTypes().is_empty()) {
                let both = view
                    .seat()
                    .registeredDraggedTypes()
                    .arrayByAddingObjectsFromArray(&canvas.registeredDraggedTypes());
                pane.0.registerForDraggedTypes(&both);
            }
            hit.room.setFrame(frame);
            let covered = page.view().map(|v| v.tracking().covered(&pane.0)).unwrap_or_default();
            (Retained::as_ptr(&hit.room).cast_mut().cast(), covered)
        };
        self.place(id, Some(Place { visual, device: std::ptr::null_mut(), room, scale, small: false }));
        // A menu can cover a link without another move.
        for owner in covered {
            owner.leave(inner.window.windowNumber());
        }
    }
}

pub fn dark(view: &NSVisualEffectView) {
    // SAFETY: a name that AppKit gives.
    view.setAppearance(NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }).as_deref());
}
