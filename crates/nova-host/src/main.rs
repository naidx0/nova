//! The host by itself, the tools for its agents, and what other programs say to it. `nova host`, `nova mcp` and `nova new` in
//! the app are the same.

fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    match args.peek().map(String::as_str) {
        Some("mcp") => nova_mcp::program(args.skip(1)),
        Some(word) if nova_call::is_call(word) => nova_call::program(args, None),
        _ => nova_host::program(args),
    }
}
