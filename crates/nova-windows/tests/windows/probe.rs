//! By hand on a hidden desktop. NOVA_TIMES sets the sample size and NOVA_LOAD adds up to six busy threads.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface, Ref, implement};

use crate::world::{Specimen, World, hidden, ms, now, until};

fn trials() -> usize {
    let number = |name, default| std::env::var(name).map_or(default, |n| n.parse::<usize>().unwrap());
    // The hidden test process ends with the last trial.
    for _ in 0..number("NOVA_LOAD", 0).min(6) {
        std::thread::spawn(|| {
            let mut x = 0u64;
            loop {
                x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7));
            }
        });
    }
    number("NOVA_TIMES", 10)
}

fn heard(it: &Specimen) -> bool {
    let start = Instant::now();
    while it.did().is_empty() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let n = it.did().iter().filter(|l| *l == "busy").count();
    assert!(n < 2, "twice");
    n == 1
}

#[test]
#[ignore = "by hand"]
fn lost() {
    if !hidden("probe::lost") {
        return;
    }
    let times = trials();
    let (mut got, mut told) = (0, 0);
    for _ in 0..times {
        let it = Specimen::new("page", &[]);
        let w = World::new();
        let id = w.windows.lend(it.id()).unwrap();
        let from = now();
        let said = w.run(id, "press('Get busy')");
        let took = ms(now() - from);
        let busy = heard(&it);
        got += usize::from(busy);
        told += usize::from(!said.text.is_empty());
        println!("{} after {took:.0} ms {:?} {}", if busy { "heard" } else { "LOST" }, said.end, said.text);
    }
    let lost = times - got;
    println!("SUM {got} heard, {lost} lost, {told} told");
    assert_eq!((lost, told), (0, 0));
}

#[test]
#[ignore = "by hand"]
fn responding() {
    if !hidden("probe::responding") {
        return;
    }
    let it = Specimen::new("page", &[]);
    let w = World::new();
    let id = w.windows.lend(it.id()).unwrap();
    let start = now();
    w.look(id);
    println!("look {:.1}", ms(now() - start));
    std::thread::sleep(Duration::from_secs(1));
    for i in 1..=20 {
        let from = now();
        let said = w.run(id, "press('Save')");
        println!("press {i} {:.1} {:?} {}", ms(now() - from), said.end, said.text);
        assert_eq!(said.end, nova_windows::End::Done);
        assert!(said.text.is_empty());
    }
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(it.did(), vec!["save"; 20]);
}

#[implement(IUIAutomationEventHandler)]
struct Hears(Arc<Mutex<Vec<(i64, UIA_EVENT_ID)>>>);

impl IUIAutomationEventHandler_Impl for Hears_Impl {
    fn HandleAutomationEvent(&self, _: Ref<IUIAutomationElement>, id: UIA_EVENT_ID) -> windows::core::Result<()> {
        self.0.lock().unwrap().push((now(), id));
        Ok(())
    }
}

/// Compare a direct Invoke as soon as the button exists with one when the page reports its language.
#[test]
#[ignore = "by hand: set NOVA_V=cult to wait for the page language"]
fn line_of_time() {
    if !hidden("probe::line_of_time") {
        return;
    }
    let wait = std::env::var("NOVA_V").as_deref() == Ok("cult");
    let times = trials();
    let (mut got, mut rang) = (0, 0);
    // SAFETY: COM on this thread. Listen only to our own specimen and invoke its one button once.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap();
        uia.cast::<IUIAutomation2>().unwrap().SetAutoSetFocus(false).unwrap();
        let name = uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(BSTR::from("Get busy"))).unwrap();
        let kind = VARIANT::from(UIA_DocumentControlTypeId.0);
        let page = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind).unwrap();
        for _ in 0..times {
            let it = Specimen::new("page", &[]);
            let all = Arc::new(Mutex::new(vec![]));
            let hears: IUIAutomationEventHandler = Hears(all.clone()).into();
            let from = now();
            let root = uia.ElementFromHandle(it.hwnd).unwrap();
            for event in [UIA_Invoke_InvokedEventId, UIA_AsyncContentLoadedEventId] {
                uia.AddAutomationEventHandler(event, &root, TreeScope_Subtree, None, &hears).unwrap();
            }
            let button = until("the button", || root.FindFirst(TreeScope_Subtree, &name).ok());
            let doc = root.FindFirst(TreeScope_Subtree, &page).unwrap();
            let p: IUIAutomationInvokePattern = button.GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            let first = doc.CurrentCulture().unwrap();
            if wait {
                until("the language", || (doc.CurrentCulture().unwrap() != 127).then_some(()));
            }
            let culture = doc.CurrentCulture().unwrap();
            let at = ms(now() - from);
            p.Invoke().unwrap();
            let busy = heard(&it);
            let until = Instant::now() + Duration::from_secs(3);
            while busy
                && !all.lock().unwrap().iter().any(|e| e.1 == UIA_Invoke_InvokedEventId)
                && Instant::now() < until
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            uia.RemoveAllEventHandlers().unwrap();
            let events = all.lock().unwrap();
            let time = |id| events.iter().find(|e| e.1 == id).map(|e| ms(e.0 - from).round() as i64);
            let loaded = time(UIA_AsyncContentLoadedEventId);
            let clicked = time(UIA_Invoke_InvokedEventId);
            println!(
                "culture {first} to {culture}, Invoke Ok at {at:.0}, loaded {loaded:?}, clicked {clicked:?}, heard {busy}"
            );
            got += usize::from(busy);
            rang += usize::from(clicked.is_some());
            assert_eq!(busy, clicked.is_some());
        }
        drop((page, name, uia));
        CoUninitialize();
    }
    println!("SUM {got} heard, {} lost, {rang} with event", times - got);
}
