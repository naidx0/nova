use super::desktop::read;
#[test]
fn desktop_proof_builds_the_engine_and_the_client() {
    let script = read("scripts/desktop-check.mjs");
    for step in ["seq-bridge", "sequence-daemon", "build", "test", "capture"] {
        assert!(script.contains(step), "{step}");
    }
    assert!(read("scripts/verify.mjs").contains("desktop-check.mjs"));
}
