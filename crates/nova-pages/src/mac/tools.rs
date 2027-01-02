//! What `hand.rs` and `look.rs` ask of a browser in the words of DevTools, done here with what the system's engine has:
//! `tools.js` in Nova's own corner reads the page, and presses and keys go in as events of the system, so a page cannot
//! tell them from the person's.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{msg_send, sel};
use objc2_app_kit::{
    NSBitmapImageFileType, NSEvent, NSEventModifierFlags, NSEventType, NSScreen, NSTrackingAreaOptions,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGEvent, CGScrollEventUnit};
use objc2_foundation::{NSError, NSNotFound, NSNumber, NSProcessInfo, NSRange, NSString, NSTimer};
use objc2_web_kit::{WKFrameInfo, WKScriptMessage, WKSnapshotConfiguration};
use serde_json::{Value, json};

use super::both::Page;
use super::view::Sheet;
use super::{keys, later};
use crate::{May, News};

pub type Reply = Box<dyn FnOnce(Result<Value, String>)>;

/// A key counts as felt after this, when the page did not say so: it can have gone somewhere else with it.
const FELT: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Tools {
    /// The documents in the page's frames, by the number they gave themselves.
    pub docs: RefCell<HashMap<i64, Retained<WKFrameInfo>>>,
    /// The element that holds a frame, by the number of its document.
    owners: RefCell<HashMap<String, Value>>,
    /// An event that goes in now is the agent's.
    pub acts: Cell<bool>,
    /// Waits until the page has felt the last key.
    felt: RefCell<Option<Reply>>,
    /// What waits for something that the page promised.
    waits: RefCell<Vec<Weak<Cell<Option<Reply>>>>>,
    /// What the next question for files gets.
    pub files: RefCell<Option<Vec<String>>>,
}

impl Page {
    pub fn corner_says(self: &Rc<Self>, what: &WKScriptMessage) {
        // SAFETY: the engine passes a live object.
        let (body, frame) = unsafe { (what.body(), what.frameInfo()) };
        let words = body.downcast_ref::<NSString>().map(|words| words.to_string()).unwrap_or_default();
        let said: Value = serde_json::from_str(&words).unwrap_or_default();
        if let Some(doc) = said["doc"].as_i64() {
            self.hand.docs.borrow_mut().insert(doc, frame);
        } else if let (Some(ask), Some(of)) = (said["inside"].as_i64(), said["of"].as_i64()) {
            // What a frame has in it, for the document around it that asked. One that did not ask lets it lie.
            self.tool(of, &format!("novaTool.told({ask}, {})", said["frame"]), |_| {});
        } else if said["felt"] == true {
            self.felt();
        } else if said["ready"] == true {
            self.has_words();
        } else if said["log"].is_object() {
            self.shared.board().log.hears_of(&said["log"]);
        } else if let Some(what) = said["refused"].as_str() {
            self.shared.board().log.asks(if what == "see" { "for the camera" } else { "for the microphone" }, "no");
            self.tell(News::Refused(if what == "see" { May::See } else { May::Hear }));
        } else if said["icons"] == true {
            self.look_for_icon();
        } else if said.is_object() {
            // Only the page itself: what a frame in it asks for is another site's.
            // SAFETY: a live object.
            if unsafe { frame.isMainFrame() } {
                self.signs(&said);
            }
        } else {
            self.hears_of_words(&words);
        }
    }

    fn felt(&self) {
        if let Some(done) = self.hand.felt.take() {
            done(Ok(json!({})));
        }
    }

    /// Asks one document, and waits for what it promises. `doc` 0 is the page itself, whichever is there.
    fn tool(self: &Rc<Self>, doc: i64, ask: &str, done: impl FnOnce(Result<Value, String>) + 'static) {
        let (Some(view), Some(inner)) = (self.roused(), self.up.upgrade()) else {
            return done(Err("This page isn't open.".into()));
        };
        let frame = self.hand.docs.borrow().get(&doc).cloned();
        if doc != 0 && frame.is_none() {
            return done(Err("The page has changed since then.".into()));
        }
        let ask = NSString::from_str(&format!(
            "if ({doc} && novaTool.doc !== {doc}) return '{{\"no\":\"The page has changed since then.\"}}';
             try {{ return JSON.stringify({{ ok: (await ({ask})) ?? null }}) }}
             catch (e) {{ return JSON.stringify({{ no: String(e?.message ?? e) }}) }}"
        ));
        let done = Rc::new(Cell::new(Some(Box::new(done) as Reply)));
        let mut waits = self.hand.waits.borrow_mut();
        waits.retain(|it| it.strong_count() > 0);
        waits.push(Rc::downgrade(&done));
        drop(waits);
        let answer = RcBlock::new(move |found: *mut AnyObject, _: *mut NSError| {
            let Some(done) = done.take() else { return };
            // SAFETY: the engine hands over a live object or nothing.
            let found = unsafe { found.as_ref() }.and_then(|f| f.downcast_ref::<NSString>()).map(|f| f.to_string());
            let mut found: Value = found.and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default();
            let found = match (found.get_mut("ok").map(Value::take), found["no"].as_str()) {
                (Some(ok), _) => Ok(ok),
                (None, Some(no)) => Err(no.into()),
                (None, None) => Err("The page went away.".into()),
            };
            super::safely(|| done(found));
        });
        // SAFETY: a live view on its own thread; the answer comes there too.
        unsafe {
            view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &ask,
                None,
                frame.as_deref(),
                &inner.world,
                Some(&answer),
            );
        }
    }

    /// Another document stands there. The engine says nothing of what the one before had promised until it sweeps up, which
    /// can take longer than an agent's whole program.
    pub fn promised_nothing(&self) {
        for done in self.hand.waits.take().iter().filter_map(Weak::upgrade).filter_map(|it| it.take()) {
            super::safely(|| done(Err("The page went away.".into())));
        }
    }

    /// One call as DevTools has it. `done` is called once.
    pub fn call(self: &Rc<Self>, _: &str, method: &str, params: &Value, done: Reply) {
        let number = |name: &str| params[name].as_i64().unwrap_or_default();
        let node = number("backendNodeId");
        let of = |name: &str| params[name].as_str().and_then(|id| id.split(':').next()?.parse().ok()).unwrap_or(0);
        // What the page throws at one of ours is an answer too.
        let thrown = |done: Reply| {
            move |found: Result<Value, String>| {
                done(found.or_else(|why| Ok(json!({ "exceptionDetails": { "exception": { "description": why } } }))));
            }
        };
        match method {
            "Page.getFrameTree" => {
                let page = Rc::downgrade(self);
                self.tool(0, "novaTool.tree()", move |mut found| {
                    if let (Ok(tree), Some(page)) = (&mut found, page.upgrade()) {
                        let mut owners = page.hand.owners.borrow_mut();
                        owners.clear();
                        note_owners(&tree["frameTree"], &mut owners);
                        // Each document says that it is there, also one in a part that the site closed.
                        let own = tree["frameTree"]["frame"]["id"].as_str().unwrap_or_default();
                        let knows = |doc: &i64| doc.to_string() == own || owners.contains_key(&doc.to_string());
                        let unseen = !page.hand.docs.borrow().keys().all(knows);
                        tree["unseen"] = json!(unseen);
                    }
                    done(found);
                });
            }
            "Page.createIsolatedWorld" => {
                let doc: i64 = of("frameId");
                done(Ok(json!({ "executionContextId": doc })));
            }
            "DOM.getFrameOwner" => {
                let owner = self.hand.owners.borrow().get(params["frameId"].as_str().unwrap_or_default()).cloned();
                done(owner.map(|o| json!({ "backendNodeId": o })).ok_or_else(|| "It is gone.".into()));
            }
            "Page.getLayoutMetrics" => self.tool(0, "novaTool.metrics()", done),
            "DOMSnapshot.captureSnapshot" => self.layouts(done),
            "Accessibility.getFullAXTree" => self.tool(of("frameId"), "novaTool.reading()", done),
            "Accessibility.getPartialAXTree" => {
                self.tool(of("objectId"), &format!("novaTool.one(novaTool.held({}))", params["objectId"]), done);
            }
            "DOM.resolveNode" => {
                self.tool(node >> 20, &format!("novaTool.resolve({node})"), done);
            }
            "Runtime.evaluate" => {
                let whole = params["returnByValue"] == true;
                let ask =
                    format!("novaTool.give(await ({}), {whole})", params["expression"].as_str().unwrap_or("null"));
                self.tool(number("contextId"), &ask, thrown(done));
            }
            "Runtime.callFunctionOn" => {
                let whole = params["returnByValue"] == true;
                let args: Vec<_> =
                    params["arguments"].as_array().into_iter().flatten().map(|a| a["value"].to_string()).collect();
                let ask = format!(
                    "novaTool.give(await ({}).call(novaTool.held({}), {}), {whole})",
                    params["functionDeclaration"].as_str().unwrap_or("() => null"),
                    params["objectId"],
                    args.join(", "),
                );
                self.tool(of("objectId"), &ask, thrown(done));
            }
            "Runtime.releaseObjectGroup" => {
                self.all("novaTool.letGo()");
                done(Ok(json!({})));
            }
            "Input.dispatchMouseEvent" => self.mouse(params, done),
            "Input.dispatchKeyEvent" => self.key_event(params, done),
            "Input.insertText" => {
                self.with_hand(|view| {
                    let (words, here) =
                        (NSString::from_str(params["text"].as_str().unwrap_or_default()), NSNotFound as usize);
                    // SAFETY: the way an input method writes into a view.
                    unsafe {
                        let _: () = msg_send![view, insertText: &*words, replacementRange: NSRange::new(here, 0)];
                    }
                });
                self.tool(0, "null", |_| done(Ok(json!({}))));
            }
            "DOM.setFileInputFiles" => {
                let files = params["files"].as_array().into_iter().flatten().filter_map(Value::as_str);
                *self.hand.files.borrow_mut() = Some(files.map(Into::into).collect());
                let ask = format!("void novaTool.held({}).click()", params["objectId"]);
                self.tool(of("objectId"), &ask, done);
            }
            "Page.captureScreenshot" => self.capture(params, done),
            _ => done(Err(format!("There is no {method} on a Mac."))),
        }
    }

    /// The layout of every document in one answer, as one program would give it.
    fn layouts(self: &Rc<Self>, done: Reply) {
        let mut docs: Vec<i64> = self.hand.docs.borrow().keys().copied().collect();
        docs.sort_unstable();
        let (left, all) = (Rc::new(Cell::new(docs.len())), Rc::new(RefCell::new((vec![], vec![]))));
        let done = Rc::new(Cell::new(Some(done)));
        if docs.is_empty() {
            return done.take().into_iter().for_each(|done| done(Err("The page is not there yet.".into())));
        }
        for doc in docs {
            let (left, all, done) = (left.clone(), all.clone(), done.clone());
            self.tool(doc, "novaTool.layout()", move |found| {
                if let Ok(mut found) = found {
                    let (strings, documents): &mut (Vec<Value>, Vec<Value>) = &mut all.borrow_mut();
                    let first = strings.len();
                    if let Value::Array(more) = found["strings"].take() {
                        strings.extend(more);
                    }
                    let mut document = found["documents"][0].take();
                    moved(&mut document["frameId"], first);
                    moved(&mut document["nodes"]["attributes"], first);
                    moved(&mut document["layout"]["styles"], first);
                    documents.push(document);
                }
                left.set(left.get() - 1);
                if left.get() == 0
                    && let Some(done) = done.take()
                {
                    let (strings, documents) = all.take();
                    done(Ok(json!({ "strings": strings, "documents": documents })));
                }
            });
        }
    }

    /// Tells every document something, and waits for nothing.
    fn all(self: &Rc<Self>, what: &str) {
        let docs: Vec<i64> = self.hand.docs.borrow().keys().copied().collect();
        docs.into_iter().for_each(|doc| self.tool(doc, &format!("void {what}"), |_| {}));
    }

    fn with_hand(self: &Rc<Self>, act: impl FnOnce(&Sheet)) {
        if let Some(view) = self.roused() {
            self.hand.acts.set(true);
            act(&view);
            self.hand.acts.set(false);
        }
    }

    /// A press of the person's, and none of an agent's.
    pub fn feels(self: &Rc<Self>, (x, y): (f32, f32)) {
        let Some(view) = self.roused() else { return };
        let y = if view.isFlipped() { f64::from(y) } else { view.bounds().size.height - f64::from(y) };
        let at = view.convertPoint_toView(CGPoint { x: x.into(), y }, None);
        let window = view.window().map_or(0, |w| w.windowNumber());
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, at, NSEventModifierFlags::empty(), now(), window, None, 0, 1, 1.0,
            )
        };
        if let Some((down, up)) = event(NSEventType::LeftMouseDown).zip(event(NSEventType::LeftMouseUp)) {
            view.mouseDown(&down);
            view.mouseUp(&up);
        }
    }

    fn mouse(self: &Rc<Self>, params: &Value, done: Reply) {
        let number = |name: &str| params[name].as_f64().unwrap_or_default();
        let right = params["button"] == "right";
        if right && params["type"] == "mousePressed" {
            self.all("novaTool.quiet()");
        }
        self.with_hand(|view| {
            // SAFETY: a live view.
            let grow = unsafe { view.pageZoom() * view.magnification() };
            let (x, y) = (number("x") * grow, number("y") * grow);
            let y = if view.isFlipped() { y } else { view.bounds().size.height - y };
            let at = view.convertPoint_toView(CGPoint { x, y }, None);
            if params["type"] == "mouseWheel" {
                return wheel(view, at, -number("deltaX"), -number("deltaY"));
            }
            use NSEventType as T;
            let kind = match (params["type"].as_str(), params["button"].as_str()) {
                (Some("mousePressed"), Some("right")) => T::RightMouseDown,
                (Some("mouseReleased"), Some("right")) => T::RightMouseUp,
                (Some("mousePressed"), Some("middle")) => T::OtherMouseDown,
                (Some("mouseReleased"), Some("middle")) => T::OtherMouseUp,
                (Some("mousePressed"), _) => T::LeftMouseDown,
                (Some("mouseReleased"), _) => T::LeftMouseUp,
                (_, Some("left")) => T::LeftMouseDragged,
                _ => T::MouseMoved,
            };
            let (window, times) = (view.window().map_or(0, |w| w.windowNumber()), number("clickCount") as isize);
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, at, NSEventModifierFlags::empty(), now(), window, None, 0, times, 1.0,
            );
            let Some(event) = event else { return };
            match kind {
                T::RightMouseDown => view.rightMouseDown(&event),
                T::RightMouseUp => view.rightMouseUp(&event),
                T::OtherMouseDown => view.otherMouseDown(&event),
                T::OtherMouseUp => view.otherMouseUp(&event),
                T::LeftMouseDown => view.mouseDown(&event),
                T::LeftMouseUp => view.mouseUp(&event),
                T::LeftMouseDragged => view.mouseDragged(&event),
                // In a window that is not in front the engine lets a page feel only a pointer that holds a button.
                _ if view.window().is_some_and(|w| !w.isKeyWindow()) => {
                    let held = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                        T::LeftMouseDragged, at, NSEventModifierFlags::empty(), now(), window, None, 0, 0, 0.0,
                    );
                    held.iter().for_each(|event| view.mouseDragged(event));
                }
                _ => moves(view, &event),
            }
        });
        let Some(view) = self.roused() else { return done(Err("This page isn't open.".into())) };
        // The engine passes them on one by one; what the page is asked after that comes after them.
        let (page, done) = (Rc::downgrade(self), Cell::new(Some(done)));
        let after = RcBlock::new(move || {
            let Some(done) = done.take() else { return };
            match page.upgrade() {
                Some(page) => _ = super::safely(|| page.tool(0, "null", |_| done(Ok(json!({}))))),
                None => done(Err("The page is gone.".into())),
            }
        });
        if view.respondsToSelector(sel!(_doAfterProcessingAllPendingMouseEvents:)) {
            // SAFETY: the view knows it, and it wants one block.
            unsafe {
                let _: () = msg_send![&*view, _doAfterProcessingAllPendingMouseEvents: &*after];
            }
        } else {
            let rings = RcBlock::new(move |_: NonNull<NSTimer>| after.call(()));
            later(Duration::from_millis(50), &rings);
        }
    }

    fn key_event(self: &Rc<Self>, params: &Value, done: Reply) {
        let held = params["modifiers"].as_u64().unwrap_or_default();
        let mut flags = NSEventModifierFlags::empty();
        for (bit, flag) in [
            (1, NSEventModifierFlags::Option),
            (2, NSEventModifierFlags::Control),
            (4, NSEventModifierFlags::Command),
            (8, NSEventModifierFlags::Shift),
        ] {
            if held & bit != 0 {
                flags |= flag;
            }
        }
        let mut code = params["windowsVirtualKeyCode"].as_u64().unwrap_or_default() as u32;
        // The end of all there is, as a Mac has it.
        if held == 2 && matches!(code, 0x23 | 0x24) {
            code = if code == 0x23 { 0x28 } else { 0x26 };
            flags = NSEventModifierFlags::Command;
        }
        let letter = params["key"].as_str().and_then(|key| key.chars().next()).unwrap_or_default();
        let (place, writes) = keys::place(code).unwrap_or_else(|| (keys::letter_place(letter), letter));
        let up = params["type"] == "keyUp";
        let done = Cell::new(Some(done));
        if up {
            self.felt();
            *self.hand.felt.borrow_mut() = done.take();
            let page = Rc::downgrade(self);
            let rings = RcBlock::new(move |_: NonNull<NSTimer>| page.upgrade().iter().for_each(|page| page.felt()));
            later(FELT, &rings);
        }
        self.with_hand(|view| {
            let plain = NSString::from_str(&writes.to_string());
            // With Ctrl a letter is a sign that writes nothing.
            let control = flags.contains(NSEventModifierFlags::Control) && writes.is_ascii_alphabetic();
            let signs = if control { char::from(writes.to_ascii_uppercase() as u8 - 64) } else { writes };
            let kind = if up { NSEventType::KeyUp } else { NSEventType::KeyDown };
            // By this number `no_echo` knows it again.
            let window = self.up.upgrade().map_or(0, |inner| inner.own.windowNumber());
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind, CGPoint::ZERO, flags, now(), window, None, &NSString::from_str(&signs.to_string()), &plain, false, place,
            );
            let Some(event) = event else { return };
            if up { view.keyUp(&event) } else { view.keyDown(&event) }
            if params["commands"][0] == "selectAll" {
                // SAFETY: what the menu of the system says to a view.
                unsafe {
                    let _: () = msg_send![view, selectAll: std::ptr::null::<AnyObject>()];
                }
            }
        });
        if let Some(done) = done.take() {
            done(Ok(json!({})));
        }
    }

    fn capture(self: &Rc<Self>, params: &Value, done: Reply) {
        let (page, clip) = (Rc::downgrade(self), params["clip"].clone());
        let kind = if params["format"] == "jpeg" { NSBitmapImageFileType::JPEG } else { NSBitmapImageFileType::PNG };
        self.tool(0, "[scrollX, scrollY]", move |down| {
            let (Some(page), Ok(down)) = (page.upgrade(), down) else { return done(Err("The page is gone.".into())) };
            let Some((view, inner)) = page.roused().zip(page.up.upgrade()) else {
                return done(Err("The page is gone.".into()));
            };
            // SAFETY: made on the main thread; a live view.
            let how = unsafe { WKSnapshotConfiguration::new(inner.main) };
            if clip.is_object() {
                let n = |v: &Value| v.as_f64().unwrap_or_default();
                // SAFETY: as above.
                unsafe {
                    let grow = view.pageZoom() * view.magnification();
                    let (x, y) = (n(&clip["x"]) - n(&down[0]), n(&clip["y"]) - n(&down[1]));
                    let size = CGSize { width: n(&clip["width"]) * grow, height: n(&clip["height"]) * grow };
                    how.setRect(CGRect { origin: CGPoint { x: x * grow, y: y * grow }, size });
                    if n(&clip["scale"]) < 1.0 {
                        how.setSnapshotWidth(Some(&NSNumber::new_f64(size.width * n(&clip["scale"]))));
                    }
                }
            }
            page.shot(kind, Some(&how), move |png| {
                use base64::Engine;
                let png = png.map(|png| base64::engine::general_purpose::STANDARD.encode(png));
                done(png.map(|png| json!({ "data": png })).ok_or_else(|| "There is no picture of it.".into()));
            });
        });
    }
}

fn note_owners(tree: &Value, into: &mut HashMap<String, Value>) {
    for child in tree["childFrames"].as_array().into_iter().flatten() {
        if let Some(id) = child["frame"]["id"].as_str() {
            into.insert(id.into(), child["owner"].clone());
        }
        note_owners(child, into);
    }
}

/// Every number in it is a place in a list that now begins later.
fn moved(at: &mut Value, by: usize) {
    match at {
        Value::Array(all) => all.iter_mut().for_each(|one| moved(one, by)),
        Value::Number(n) => *at = json!(n.as_u64().unwrap_or_default() + by as u64),
        _ => {}
    }
}

/// The engine hears a pointer that only moves through the one who watches the view for it, and not from the view.
fn moves(view: &Sheet, event: &NSEvent) {
    let areas = view.trackingAreas();
    let watches = areas.iter().filter(|area| area.options().contains(NSTrackingAreaOptions::MouseMoved));
    let who = watches.filter_map(|area| area.owner()).find(|who| {
        // SAFETY: every object of the system's answers this.
        unsafe { msg_send![&**who, respondsToSelector: sel!(mouseMoved:)] }
    });
    match who {
        // SAFETY: it knows this, and wants the event.
        Some(who) => unsafe { msg_send![&*who, mouseMoved: event] },
        None => view.mouseMoved(event),
    }
}

/// `at` counts in the window of the view.
fn wheel(view: &Sheet, at: CGPoint, across: f64, down: f64) {
    let event = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 2, down as i32, across as i32, 0);
    let Some(event) = event else { return };
    // It belongs to no window, so the view takes its place on the screen for the one in the window. The system counts
    // that from the top of the first screen.
    let Some(inner) = view.page().and_then(|page| page.up.upgrade()) else { return };
    let high = NSScreen::screens(inner.main).firstObject().map_or(0.0, |screen| screen.frame().size.height);
    CGEvent::set_location(Some(&event), CGPoint { x: at.x, y: high - at.y });
    if let Some(event) = NSEvent::eventWithCGEvent(&event) {
        view.scrollWheel(&event);
    }
}

fn now() -> f64 {
    NSProcessInfo::processInfo().systemUptime()
}
