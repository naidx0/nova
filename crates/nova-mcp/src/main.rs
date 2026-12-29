//! The tools by themselves. `nova mcp` in the app is the same.

fn main() -> std::process::ExitCode {
    nova_mcp::program(std::env::args().skip(1))
}
