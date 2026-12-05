//! Review wave 5 (Rust): failing tests that lock findings in the wave 4 diff (304d221..ux-w4).
use seq_usage::*;

#[test]
fn a_cheaper_or_dearer_sibling_never_borrows_its_familys_price() {
    // OpenAI publishes gpt-5-mini ($0.25 in), gpt-5-nano ($0.05 in) and gpt-5-pro ($15 in) as their own models with
    // their own prices; none of them is in pricing.json. `variant_of` treats "-<word>" as a variant of `gpt-5`, so all
    // three are priced at gpt-5's $1.25: 5x and 25x too high, and 12x too low for pro. A model the snapshot does not
    // know must stay unpriced (AGENTS.md "Fail closed"), not take a sibling's price.
    let family = pricing::price("gpt-5").expect("gpt-5 is priced").input;
    for sibling in ["gpt-5-mini", "gpt-5-nano", "gpt-5-pro"] {
        let got = pricing::price(sibling).map(|p| p.input);
        assert!(
            got.is_none() || got != Some(family),
            "{sibling} is priced as gpt-5 (input {family} per Mtok) instead of unpriced"
        );
    }
    // Positive control: an exact key still resolves.
    assert!(pricing::price("gpt-5-codex").is_some());
}
