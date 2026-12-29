//! The host by itself, and the tools for its agents. `nova host` and `nova mcp` in the app are the same.

fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    if args.next_if(|a| a == "editor").is_some() {
        nova_host::for_editor(args, None)
    } else if args.next_if(|a| a == "mcp").is_some() {
        nova_mcp::program(args)
    } else {
        nova_host::program(args)
    }
}
