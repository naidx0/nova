//! The command line by itself. In the program that people get it is a part of `nova`.

fn main() -> std::process::ExitCode {
    nova_call::program(std::env::args().skip(1), None)
}
