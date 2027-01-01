#![cfg_attr(not(any(debug_assertions, feature = "harness")), windows_subsystem = "windows")]
//! `nova-window [--data <folder>] [--pretend]` is Nova's window on StencilKit. `nova-window host <folder>` is the
//! engine, which lives on when the window closes; the window starts one when none answers. `nova-window mcp <folder>`
//! gives an agent of that engine Nova's own tools. `nova-window new --help` says how other programs work with it. `nova-window nova://<id>` shows that thread. `nova-window shaders` compiles what the graphics card runs, once, for
//! setup. How the window is made: `README.md`.

#[cfg(test)]
mod able_tests;
mod alerts;
mod all;
mod areas;
#[cfg(test)]
mod at_once;
#[cfg(windows)]
mod beat;
#[cfg(test)]
mod begins_tests;
mod broke;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code, reason = "only looked at"))]
mod brought;
#[cfg(test)]
mod busy;
#[cfg(test)]
mod calm_tests;
mod canvas;
#[cfg(windows)]
mod card;
mod changes;
mod chart;
mod clock;
mod control;
#[cfg(windows)]
mod copies;
mod count;
mod counted;
#[cfg(test)]
mod crowd;
mod devices;
mod disk;
mod drafts;
mod elastic;
mod engine;
#[cfg(any(test, feature = "harness"))]
mod eyes;
mod files;
mod find;
mod first;
mod float;
mod flow;
mod foot;
mod fresh;
mod gives;
#[cfg(test)]
mod glass_tests;
mod glide;
#[cfg(test)]
mod gone_tests;
mod grip;
#[cfg(all(test, target_os = "macos"))]
mod heap;
mod helpers;
#[cfg(test)]
mod hour;
#[cfg(test)]
mod hour_agents_tests;
mod invites;
#[cfg(test)]
mod keyboard;
mod keys;
mod lately;
mod left;
#[cfg(windows)]
mod letters;
#[cfg(test)]
mod light_tests;
#[cfg(test)]
mod looks_tests;
mod lost;
#[cfg(test)]
mod machines_tests;
mod marks;
#[cfg(test)]
mod menus;
#[cfg(feature = "measure")]
#[global_allocator]
static COUNTS: weighs::trial::Counts = weighs::trial::Counts;
#[cfg(feature = "measure")]
mod meter;
mod moving;
#[cfg(test)]
mod near;
mod news;
mod nova;
mod once;
mod over;
mod own;
mod pace;
mod pages;
mod panes;
mod plans;
#[cfg(test)]
mod plenty;
mod plugs;
mod press;
mod reach;
#[cfg(feature = "harness")]
mod replay;
#[cfg(test)]
mod rest_tests;
mod ribbon;
mod rooms;
mod rove;
#[cfg(feature = "harness")]
mod scene;
#[cfg(test)]
mod seldom;
mod setup;
mod shaders;
mod shown;
mod signs;
#[cfg(test)]
mod six;
#[cfg(all(test, target_os = "linux"))]
mod sleeps_tests;
#[cfg(test)]
mod slides;
#[cfg(test)]
mod small_tests;
mod start;
mod stood;
mod table;
mod talk;
mod terminal;
#[cfg(test)]
mod tests;
mod top;
mod unroll;
mod usage;
mod weighs;
mod windows;

use std::process::ExitCode;

fn main() -> ExitCode {
    // SAFETY: nothing else runs yet.
    unsafe { nova_first::heard() };
    // SAFETY: as above.
    unsafe { lost::heard() };
    weighs::trial::at("main");
    let _ = stencil_ui::gfx::TRIAL.set(weighs::trial::at);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Another program at the door of the engine, or the person in a terminal. No window comes of it.
    if args.first().is_some_and(|it| nova_call::is_call(it)) {
        #[cfg(windows)]
        setup::known::console();
        return nova_call::program(args.into_iter(), start::folder(&[]));
    }
    // One that a program drives has many words of its own.
    if cfg!(not(feature = "harness")) {
        args = match setup::words(args) {
            Ok(args) => args,
            Err(code) => return code,
        };
    }
    let rest = args.iter().skip(1).cloned();
    match args.first().map(String::as_str) {
        Some("host") => {
            #[cfg(target_os = "macos")]
            if let [_, folder] = &args[..] {
                setup::goes_with_the_app(folder.as_ref());
            }
            // A walk over two computers: keys that stay though the agent pretends, and only by a relay when it says so.
            #[cfg(feature = "harness")]
            if let Ok(way) = std::env::var("NOVA_ROAD") {
                let door = move |folder: &std::path::Path, _| nova_road::host_by(folder, way == "relay");
                return nova_host::program_with(rest, door, setup::brings());
            }
            nova_host::program_with(rest, nova_road::host, setup::brings())
        }
        Some(setup::BEHIND) => setup::behind(&args[1..]),
        Some("mcp") => nova_mcp::program(rest),
        Some(nova_windows::MAY_SEE) => ExitCode::from(u8::from(!nova_windows::allowed(nova_windows::Right::See))),
        // Chrome starts it when a tab is lent.
        Some(first) if nova_chrome::is_call(first) => windows::carry(),
        Some(nova_setup::SHADERS) => match start::shaders_made(args.get(1).is_none_or(|a| a != "first")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                eprintln!("{why}");
                ExitCode::FAILURE
            }
        },
        _ => {
            // Somebody waits from here on.
            nova_first::draws();
            nova_desk::words::in_halves(nova_windows::in_halves());
            // One that a program drives has a folder of its own and is asked for by nobody else. The kit starts this program
            // again for what must not run in the window.
            let helps = args.first().is_some_and(|a| stencil_window::cli::child_flag(a));
            #[cfg(windows)]
            if !helps {
                nova_first::lends(std::time::Duration::from_secs(300));
                card::ready();
            }
            if (cfg!(not(feature = "harness")) || pages::asks("one")) && !helps {
                match setup::begin(&args, start::folder(&args)) {
                    Ok(None) => {}
                    Ok(Some(code)) => {
                        // The window that this one started waits for what goes on here.
                        #[cfg(windows)]
                        card::drawn();
                        return code;
                    }
                    Err(why) => {
                        setup::trouble(&why);
                        return ExitCode::FAILURE;
                    }
                }
            }
            // The kit asks for them only before a real window, and compiles them for half a minute before any other. A real one
            // must not wait for them here: people's does not, and what is measured is to be true for them.
            #[cfg(feature = "harness")]
            if args.first().is_some_and(|it| ["shot", "serve", "audit", "film"].contains(&&**it)) {
                start::gpu();
            }
            weighs::trial::at("before a card is held");
            #[cfg(windows)]
            if !helps && !stencil_ui::gfx::tries("nohold") {
                card::hold();
            }
            #[cfg(windows)]
            stencil_platform::set_app_identity(start::desktop_identity());
            start::main()
        }
    }
}
