//! `pricing-refresh <litellm.json> <YYYY-MM-DD> [out]`: regenerate `pricing.json` from a
//! downloaded LiteLLM `model_prices_and_context_window.json`. Offline; never fetches.
use std::process::ExitCode;

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, date, rest @ ..] = a.as_slice() else {
        eprintln!("usage: pricing-refresh <litellm.json> <YYYY-MM-DD> [out.json]");
        return ExitCode::from(2);
    };
    let out = rest
        .first()
        .cloned()
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/src/pricing.json").to_string());
    let run = || -> Result<(), String> {
        let text = std::fs::read_to_string(input).map_err(|e| format!("{input}: {e}"))?;
        let v: serde_json::Value = serde_json::from_value(
            serde_json::from_slice::<serde_json::Value>(text.as_bytes())
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let json = seq_usage::pricing::refresh::generate(&v, date)?;
        std::fs::write(&out, json.as_bytes()).map_err(|e| format!("{out}: {e}"))
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pricing-refresh: {e}");
            ExitCode::FAILURE
        }
    }
}
