//! A stored permission never overrules a stricter service or a narrower sign-in.
#![allow(clippy::unwrap_used)]

use nova_model::{Server, servers::May};
use serde_json::json;

fn connected(address: &str) -> Server {
    serde_json::from_value(json!({
        "id": uuid::Uuid::now_v7(), "rev": 1, "name": "any", "reach": {"address": address},
        "on": true, "works": "yes", "made": 0, "writes": true,
        "tools": [{"name":"look", "about":"", "reads":true}, {"name":"change", "about":""}]
    }))
    .unwrap()
}

#[test]
fn what_agents_can_do_is_counted_against_the_actual_grant() {
    let mut it = connected("https://mcp.linear.app/mcp");
    assert_eq!(it.usable(), 2);
    assert!(it.takes() && !it.only_reads());
    it.apart = true;
    assert_eq!(it.usable(), 1);
    assert!(it.only_reads() && !it.takes());
}

#[test]
fn payment_services_never_get_a_blanket_grant_to_spend() {
    for url in ["https://mcp.stripe.com/", "https://mcp.paypal.com/mcp", "https://mcp.squareup.com/mcp"] {
        let it = connected(url);
        assert_eq!(it.may(), May::Reads, "{url}");
        assert_eq!(it.usable(), 1);
        assert!(it.only_reads() && !it.takes());
    }
    assert_eq!(connected("https://mcp.stripe.com.example.org").may(), May::Agents);
}

#[test]
fn alternate_spellings_of_a_payment_host_keep_its_limit() {
    for url in [
        "https://MCP.Stripe.com:443/",
        "https://mcp.stripe.com./mcp?scope=customers",
        "https://mcp.paypal.com:443/mcp/",
        "https://mcp.squareup.com/shop/mcp",
    ] {
        let it = connected(url);
        assert!(it.only_reads() && !it.takes(), "{url}");
    }
    for url in ["https://mcp.stripe.com.other.invalid", "https://other.invalid/mcp.stripe.com"] {
        assert!(!connected(url).only_reads(), "{url}");
    }
}
