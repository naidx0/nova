//! Pages on a real screen and in real numbers. `show under`, `show screen`, `show front`, `show asleep`: each says what it is for.

#[cfg(windows)]
#[path = "../../tests/pages/asks.rs"]
#[allow(dead_code, reason = "each program uses a part of it")]
mod asks;
#[cfg(windows)]
mod asleep;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
#[path = "../../tests/pages/site.rs"]
#[allow(dead_code, reason = "each program uses a part of it")]
mod site;
#[cfg(windows)]
mod under;
#[cfg(windows)]
#[path = "../../tests/pages/world.rs"]
#[allow(dead_code, reason = "each program uses a part of it")]
mod world;

#[cfg(windows)]
fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("under") => under::main().expect("a window with two layers"),
        Some("screen") => screen::main(),
        Some("front") => screen::front(),
        Some("asleep") => asleep::main(),
        _ => println!("show under | screen | front | asleep"),
    }
}

#[cfg(not(windows))]
fn main() {
    println!("There are pages only on Windows yet.");
}
