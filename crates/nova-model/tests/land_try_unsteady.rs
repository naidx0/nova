//! Only for the trial of `tools/cloud/land.py`: never in a base that people build on.

#[test]
fn land_try_is_red_at_its_first_try() {
    assert_ne!(std::env::var("NEXTEST_ATTEMPT").as_deref(), Ok("1"));
}
