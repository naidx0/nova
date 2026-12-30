//! What Chrome starts in the tests: the same few lines as in Nova, for the folder of the test.

fn main() -> std::process::ExitCode {
    let first = std::env::args().nth(1).unwrap_or_default();
    assert!(nova_chrome::is_call(&first), "{first}");
    nova_chrome::program(std::env::var_os("NOVA_CHROME").expect("a folder").as_ref())
}
