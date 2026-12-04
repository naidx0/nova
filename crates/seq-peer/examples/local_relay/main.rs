//! A relay on this machine for a real-app proof of two profiles linking with no outside network (verify-nova's paired
//! run): an iroh relay on 127.0.0.1 with a certificate signed by a root made for this run.
//!
//! ```text
//! cargo run -p seq-peer --features iroh --example local_relay -- --ca-out <file> --url-file <file>
//! ```
//! Writes the root (DER) to `--ca-out` and `https://127.0.0.1:<port>` to `--url-file`, then prints
//! `listening <url>`. It stops when its standard input closes, so a run that dies leaves no relay behind.
mod relay;

use std::io::Read;

fn main() {
    if let Err(e) = run() {
        eprintln!("local_relay: {e}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .ok_or_else(|| {
                format!("usage: local_relay --ca-out <file> --url-file <file> ({name} missing)")
            })
    };
    let (ca_out, url_file) = (arg("--ca-out")?, arg("--url-file")?);
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let r = rt.block_on(relay::start())?;
    write_private(ca_out, &r.ca_der)?;
    std::fs::write(url_file, &r.url).map_err(|e| format!("{url_file}: {e}"))?;
    println!("listening {}", r.url);
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    Ok(())
}

fn write_private(path: &str, bytes: &[u8]) -> Result<(), String> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    std::io::Write::write_all(
        &mut o.open(path).map_err(|e| format!("{path}: {e}"))?,
        bytes,
    )
    .map_err(|e| format!("{path}: {e}"))
}
