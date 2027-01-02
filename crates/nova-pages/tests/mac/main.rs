//! Pages on a Mac, on real pages from a site on this computer. No window is ever shown.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused, reason = "there is nothing to run elsewhere"))]

#[cfg(target_os = "macos")]
#[path = "../pages/agent.rs"]
mod agent;
#[cfg(target_os = "macos")]
#[path = "../pages/alone.rs"]
mod alone;
#[cfg(target_os = "macos")]
#[path = "../pages/asks.rs"]
mod asks;
#[cfg(target_os = "macos")]
#[path = "../pages/away.rs"]
mod away;
#[cfg(target_os = "macos")]
mod extensions;
#[cfg(target_os = "macos")]
#[path = "../pages/far.rs"]
mod far;
#[cfg(target_os = "macos")]
#[path = "../pages/files.rs"]
mod files;
#[cfg(target_os = "macos")]
mod flows;
#[cfg(target_os = "macos")]
#[path = "../pages/hangs.rs"]
mod hangs;
#[cfg(target_os = "macos")]
#[path = "../pages/keys.rs"]
mod keys;
#[cfg(target_os = "macos")]
mod left;
#[cfg(target_os = "macos")]
mod speed;
#[cfg(target_os = "macos")]
use flows::world;
#[cfg(target_os = "macos")]
#[path = "../pages/loads.rs"]
mod loads;
#[cfg(target_os = "macos")]
#[path = "../pages/makes.rs"]
mod makes;
#[cfg(target_os = "macos")]
#[path = "../pages/shut.rs"]
mod shut;
#[cfg(target_os = "macos")]
#[path = "../pages/signs.rs"]
mod signs;
#[cfg(target_os = "macos")]
#[path = "../pages/site.rs"]
mod site;
#[cfg(target_os = "macos")]
#[path = "../pages/whose.rs"]
mod whose;
#[cfg(target_os = "macos")]
mod world;

#[cfg(not(target_os = "macos"))]
fn main() {}

/// What cargo and nextest ask of a test program: a list, one test by its name, or all that fit some letters.
#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let all = [
        extensions::ALL,
        flows::ALL,
        agent::ALL,
        alone::ALL,
        away::ALL,
        whose::ALL,
        makes::ALL,
        far::ALL,
        files::ALL,
        signs::ALL,
        shut::ALL,
        loads::ALL,
        hangs::ALL,
        left::ALL,
    ]
    .concat();
    // What only measures runs when it is asked for.
    let tests = if has("--ignored") { speed::ALL } else { &all };
    if has("--list") {
        if !has("--ignored") {
            speed::ALL.iter().for_each(|(name, _)| println!("{name}: test"));
        }
        tests.iter().for_each(|(name, _)| println!("{name}: test"));
        return 0.into();
    }
    let words: Vec<_> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let fits = |name: &str| {
        words.is_empty() || words.iter().any(|w| if has("--exact") { name == *w } else { name.contains(w.as_str()) })
    };
    // The engine keeps its things in the person's Library under this name.
    objc2_foundation::NSProcessInfo::processInfo().setProcessName(objc2_foundation::ns_string!("nova-pages-test"));
    world::sweep();
    let mut red = 0;
    for (name, test) in tests.iter().filter(|(name, _)| fits(name)) {
        // Each leaves its objects behind when it ends, as a turn of the system's own loop would.
        let good = objc2::rc::autoreleasepool(|_| std::panic::catch_unwind(test).is_ok());
        println!("test {name} ... {}", if good { "ok" } else { "FAILED" });
        red += u8::from(!good);
    }
    red.into()
}
