//! The app's main thread on Windows has the stack the other desktops give theirs (8 MiB). The linker's default there
//! is 1 MiB, which one deep turn of the UI (linking a computer from Settings) overflowed: the app closed on the click.
#![cfg(windows)]

/// The built app's PE header reserves at least 8 MiB for the main thread's stack.
#[test]
fn the_app_reserves_eight_mebibytes_for_its_main_stack() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_sequence")).expect("the built app");
    let u32_at = |o: usize| u32::from_le_bytes(exe[o..o + 4].try_into().unwrap()) as usize;
    let pe = u32_at(0x3c);
    assert_eq!(&exe[pe..pe + 4], b"PE\0\0", "a PE image");
    let optional = pe + 24;
    assert_eq!(u16::from_le_bytes([exe[optional], exe[optional + 1]]), 0x20b, "PE32+");
    let reserve = u64::from_le_bytes(exe[optional + 72..optional + 80].try_into().unwrap());
    assert!(reserve >= 8 << 20, "the main thread's stack reserve is {reserve} bytes");
}
