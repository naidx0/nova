//! `sign < list > latest.txt` signs a list with the key in `NOVA_SIGN`; `sign public` says its public half, which goes
//! into `nova-setup/src/update.rs`. The key itself is 32 bytes of chance in hex, and is never written anywhere by this program.

use nova_setup::{bytes, public, signed};
use std::{
    io::{Read, Write},
    process::ExitCode,
};

fn main() -> ExitCode {
    let Some(key) = std::env::var("NOVA_SIGN").ok().and_then(|hex| bytes(&hex)) else {
        eprintln!("NOVA_SIGN must hold the key: 64 letters of hex.");
        return ExitCode::FAILURE;
    };
    if std::env::args().nth(1).is_some_and(|a| a == "public") {
        println!("{}", public(&key).map(|b| format!("{b:02x}")).concat());
        return ExitCode::SUCCESS;
    }
    let mut list = vec![];
    let done = std::io::stdin().read_to_end(&mut list).and_then(|_| std::io::stdout().write_all(&signed(&list, &key)));
    if let Err(why) = done {
        eprintln!("{why}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
