//! #846: a secure text field gives no copy of a key back to the allocator. This binary's allocator reads each block
//! as it is freed while the test watches: a block that still holds the fake key is a copy the field let go without
//! zeroing it (an outgrown buffer, the buffer after a clear, the field's own buffer when it drops). Control: a plain
//! field outgrows its buffer with the key in it, and the allocator sees that copy.
//!
//! #883: a paste is the same. The clipboard item the field is handed, the text read out of it and the line made
//! from that are all copies of the key; a secure field zeroes each before it frees it.
//!
//! #969: a copy is a freed block holding the first bytes of the key, not only the whole key. A line that grows as
//! the paste is read into it frees its outgrown buffers, each with a prefix of the key; the field sizes it first.
//!
//! #969: a secure field with a reader of its own (the macOS app's reads the system pasteboard) takes the paste from
//! it and not from the UI library's clipboard, and frees no copy. Control: a reader that copies the bytes into a
//! buffer of its own and frees it as it is, which is what the UI library's macOS reader does, is seen.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;

use gpui::{div, AppContext, ClipboardItem, Context, Entity, EntityInputHandler, Focusable, IntoElement, ParentElement, Render, TestAppContext, Window};
use nova_kit::controls::secure_input::PasteSource;
use nova_kit::controls::TextField;
use nova_kit::typeface::Role;

/// A fake key; never a real one in a test. Long, so a line that is not sized first outgrows several buffers (#969).
const KEY: &str = "sk-FAKE-NOT-A-REAL-KEY-0123456789-abcdefghijklmnopqrstuvwxyz";
/// A freed block that holds even this much of the key's start is a copy: an outgrown buffer holds only a prefix.
const PREFIX: usize = 8;

static WATCHING: AtomicBool = AtomicBool::new(false);
static SEEN: AtomicUsize = AtomicUsize::new(0);
/// One test watches at a time: the allocator is the whole binary's.
static ONE: Mutex<()> = Mutex::new(());

struct Watch;

// SAFETY: every call goes straight to the system allocator; `dealloc` only reads the block before freeing it.
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if WATCHING.load(SeqCst) {
            // SAFETY: the block is ours until the free below; a byte never written reads as noise, never as the key.
            let block = unsafe { std::slice::from_raw_parts(ptr, layout.size()) };
            if block.windows(PREFIX).any(|w| w == &KEY.as_bytes()[..PREFIX]) {
                SEEN.fetch_add(1, SeqCst);
            }
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Watch = Watch;

/// Types the key and a long tail a character at a time (the buffer grows past its first size), deletes inside it,
/// clears it, types the key again and drops the field; returns how many freed blocks held the key.
fn freed_copies(secure: bool, cx: &mut TestAppContext) -> usize {
    let cx = cx.add_empty_window();
    let field = cx.update(|_, cx| {
        cx.new(|cx| {
            let f = TextField::new("Paste the API key", Role::BODY, cx);
            if secure {
                f.secure()
            } else {
                f
            }
        })
    });
    let typing = |text: &str, cx: &mut gpui::VisualTestContext| {
        for c in text.chars() {
            let c = c.to_string();
            cx.update(|window, cx| field.update(cx, |f, cx| f.replace_text_in_range(None, &c, window, cx)));
        }
    };
    SEEN.store(0, SeqCst);
    WATCHING.store(true, SeqCst);
    typing(KEY, cx);
    typing(&"x".repeat(120), cx);
    cx.update(|window, cx| field.update(cx, |f, cx| f.replace_text_in_range(Some(3..5), "", window, cx)));
    field.update(cx, |f, cx| f.set_text("", cx));
    typing(KEY, cx);
    // Compared in place: a copy made here would be a freed key of the test's own.
    assert!(field.read_with(cx, |f, _| f.text() == KEY), "the owner reads the key");
    drop(field);
    cx.update(|_, _| ());
    cx.run_until_parked();
    WATCHING.store(false, SeqCst);
    SEEN.load(SeqCst)
}

#[gpui::test]
fn a_secure_field_zeroes_every_buffer_it_frees(cx: &mut TestAppContext) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    assert!(freed_copies(false, cx) > 0, "control: a plain field frees an outgrown buffer with the key in it");
    assert_eq!(freed_copies(true, cx), 0, "a secure field frees no buffer that holds the key");
}

struct Host(Entity<TextField>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(self.0.clone())
    }
}

/// A reader as the macOS one is: it hands over the key where it already lies and keeps no copy.
fn reads_in_place(sink: &mut dyn FnMut(&[u8])) {
    sink(KEY.as_bytes())
}

/// A reader as the UI library's macOS one is: it copies the key into a buffer of its own and frees it as it is.
fn reads_through_a_copy(sink: &mut dyn FnMut(&[u8])) {
    let copy = KEY.as_bytes().to_vec();
    sink(&copy)
}

/// Pastes the key into a focused field with the paste keystroke, clears the field and drops it; returns how many
/// freed blocks held the key. The clipboard keeps its own copy until the watch is over. With a `source` the field is
/// given that reader, and the clipboard holds another text: the key can only come from the reader.
fn freed_paste_copies(secure: bool, source: Option<PasteSource>, cx: &mut TestAppContext) -> usize {
    cx.update(nova_kit::theme::init);
    let (host, cx) = cx.add_window_view(|_, cx| {
        Host(cx.new(|cx| {
            let f = TextField::new("Paste the API key", Role::BODY, cx);
            let f = if let Some(source) = source { f.paste_source(source) } else { f };
            if secure {
                f.secure()
            } else {
                f
            }
        }))
    });
    let field = host.read_with(cx, |h, _| h.0.clone());
    cx.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
    cx.run_until_parked();
    let paste = cx.update(|_, cx| nova_kit::platform::edit_keys_for(cx)).paste;
    let copied = if source.is_some() { "not-the-key: the UI library's clipboard" } else { KEY };
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.into())));
    SEEN.store(0, SeqCst);
    WATCHING.store(true, SeqCst);
    cx.simulate_keystrokes(paste);
    assert!(field.read_with(cx, |f, _| f.text() == KEY), "the paste landed");
    field.update(cx, |f, cx| f.set_text("", cx));
    host.update(cx, |h, cx| h.0 = cx.new(|cx| TextField::new("", Role::BODY, cx)));
    drop(field);
    cx.run_until_parked();
    WATCHING.store(false, SeqCst);
    SEEN.load(SeqCst)
}

#[gpui::test]
fn a_secure_field_zeroes_every_copy_of_a_paste(cx: &mut TestAppContext) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    assert!(freed_paste_copies(false, None, cx) > 0, "control: a plain field frees the pasted text with the key in it");
    assert_eq!(freed_paste_copies(true, None, cx), 0, "a secure field frees no copy of a pasted key");
}

#[gpui::test]
fn a_secure_field_reads_a_paste_from_its_own_reader_and_frees_no_copy(cx: &mut TestAppContext) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    assert!(freed_paste_copies(true, Some(reads_through_a_copy), cx) > 0, "control: a reader's own unwiped copy is seen");
    assert_eq!(freed_paste_copies(true, Some(reads_in_place), cx), 0, "read in place, a pasted key leaves no freed copy");
}

/// A plain field has no reader of its own: it pastes what the UI library's clipboard holds.
#[gpui::test]
fn a_plain_field_pastes_from_the_clipboard_whatever_reader_it_is_given(cx: &mut TestAppContext) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    cx.update(nova_kit::theme::init);
    let (host, cx) = cx.add_window_view(|_, cx| Host(cx.new(|cx| TextField::new("", Role::BODY, cx).paste_source(reads_in_place))));
    let field = host.read_with(cx, |h, _| h.0.clone());
    cx.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
    cx.run_until_parked();
    let paste = cx.update(|_, cx| nova_kit::platform::edit_keys_for(cx)).paste;
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("from the clipboard".into())));
    cx.simulate_keystrokes(paste);
    assert!(field.read_with(cx, |f, _| f.text() == "from the clipboard"), "the clipboard's text, not the reader's");
}
