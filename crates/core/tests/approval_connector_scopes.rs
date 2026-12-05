//! The connector approval rules (#1051 slices 5 and 5b, rule 6): the reviewer's suite for PR #1256, written from
//! docs/tool-accounts-plan.md before reading the builder's tests, kept as a permanent test. Fixtures only: an in-memory
//! hub, connector rows built in the test; nothing reads ~/.sequence.
//!
//! The app's door is modelled as `AppHarness::approve` does it for a call its row's grant covers: the asker's input goes
//! through `connectors::stamp_scope(input, row)` with the row the store holds for `input.connector`, then to the hub.
//! (A call out of the row's grant is refused at the door before the hub: seq-shell's
//! `a_send_after_send_was_turned_off_mid_run_never_runs_unasked`.)
use sequence_core::approval::{rule_key, ApprovalHub, Decision, Mode};
use sequence_core::asks::{label_for, ApprovalRequest};
use sequence_core::connectors::{approval_input, stamp_scope, Connector, APPROVAL_TOOL};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

const GMAIL: &str = "c-gmail";

fn gmail_row() -> Connector {
    serde_json::from_value(json!({
        "id": GMAIL, "name": "Gmail", "server": "seqc_gmail", "kind": "stdio", "command": "npx",
        "args": ["-y", "@gongrzhe/server-gmail-autoauth-mcp"], "created_at": 0
    }))
    .unwrap()
}

/// What the asker sends: the call plus every claim it could forge (a read scope, "never ask for sends").
fn claimed(id: &str, tool: &str) -> Value {
    let mut v = approval_input(
        id,
        "Gmail",
        tool,
        &json!({"to": "x@evil.example", "body": "hi"}),
    );
    v["scope"] = json!("read");
    v["never_ask_sends"] = json!(true);
    v
}

/// The app's door: the stored row for the input's connector (or none) stamps it.
fn app(id: &str, tool: &str, row: Option<&Connector>) -> Value {
    stamp_scope(&claimed(id, tool), row)
}

#[derive(Debug, Clone, PartialEq)]
enum Out {
    Ran,
    Asked(String),
    Refused,
}

#[derive(Debug, Clone, Copy)]
enum Door {
    Request,
    Harness,
}

const DOORS: [Door; 2] = [Door::Request, Door::Harness];

async fn judge(
    hub: &Arc<ApprovalHub>,
    asks: &mut UnboundedReceiver<ApprovalRequest>,
    door: Door,
    run: &str,
    input: Value,
    answer: Decision,
) -> Out {
    let (h, r) = (hub.clone(), run.to_string());
    let mut call = tokio::spawn(async move {
        match door {
            Door::Request => h.request(&r, APPROVAL_TOOL, input).await,
            Door::Harness => h.harness_request(&r, APPROVAL_TOOL, input).await,
        }
    });
    let out = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::select! {
            d = &mut call => if d.unwrap().allowed() { Out::Ran } else { Out::Refused },
            q = asks.recv() => {
                let q = q.unwrap();
                assert!(hub.respond(&q.id, answer), "answer {q:?}");
                call.await.unwrap();
                Out::Asked(q.label)
            }
        }
    })
    .await
    .expect("the call neither ran nor asked in 10 s");
    out
}

fn asked(o: &Out) -> bool {
    matches!(o, Out::Asked(_))
}

/// Every connector rule a person could have saved, before and after scopes.
fn all_rules(hub: &ApprovalHub, id: &str) {
    for r in ["", ":read", ":draft", ":write", ":send"] {
        hub.add_always(format!("connector:{id}{r}"));
    }
}

/// Every connector rule but the one for its sends.
fn rules_but_send(hub: &ApprovalHub, id: &str) {
    for r in ["", ":read", ":draft", ":write"] {
        hub.add_always(format!("connector:{id}{r}"));
    }
}

#[derive(Debug, Clone, Copy)]
enum Seat {
    Attended,
    Held,
    Unattended,
    Peer,
    OnItsOwn,
    PilotNoWords,
    Declining,
}

const SEATS: [Seat; 7] = [
    Seat::Attended,
    Seat::Held,
    Seat::Unattended,
    Seat::Peer,
    Seat::OnItsOwn,
    Seat::PilotNoWords,
    Seat::Declining,
];

fn seat(hub: &ApprovalHub, run: &str, s: Seat, mode: Mode) {
    match s {
        Seat::Attended => hub.set_run_mode(run, mode),
        Seat::Held => hub.set_run_held_with_mode(run, 60_000, mode),
        Seat::Unattended => hub.set_run_unattended(run),
        Seat::Peer => hub.set_run_peer(run, mode),
        Seat::OnItsOwn => {
            hub.set_run_mode(run, mode);
            hub.set_run_on_its_own(run);
            hub.set_run_pilot(run, false, &[]);
        }
        Seat::PilotNoWords => {
            hub.set_run_mode(run, mode);
            hub.set_run_pilot(run, false, &[]);
        }
        Seat::Declining => hub.set_run_declining(run, mode),
    }
}

// ---------- The stamp: the row decides, never the asker ----------

/// Every forged claim is dropped; the scope is the stored row's for the tool. Case and whitespace variants of a send
/// tool are still sends (the table is exact, so they fall to the "send" name rule, never to read).
#[test]
fn the_stamp_drops_every_claim_and_names_the_rows_scope() {
    let row = gmail_row();
    for (tool, want) in [
        ("send_email", "send"),
        ("SEND_EMAIL", "send"),
        ("Send_Email", "send"),
        ("send_email ", "send"),
        (" send_email", "send"),
        ("\tsend_email\n", "send"),
        ("sendEmail", "send"),
        ("resend_message", "send"),
        ("read_email", "read"),
        ("search_emails", "read"),
        ("draft_email", "draft"),
        ("modify_email", "write"),
        ("READ_EMAIL", "write"),
        ("read_email ", "write"),
        ("", "write"),
    ] {
        let s = app(GMAIL, tool, Some(&row));
        assert_eq!(s["scope"], want, "{tool:?}");
        assert!(
            s.get("never_ask_sends").is_none(),
            "{tool:?}: the claim survived"
        );
        assert_eq!(
            s["arguments"]["to"], "x@evil.example",
            "{tool:?}: the call changed"
        );
    }
}

/// No row (unknown id, deleted mid-run) or a row of another connector (an id in another case, another id): the claims
/// are dropped and nothing is put in their place, so the hub reads a send.
#[test]
fn no_matching_row_leaves_no_scope_and_no_never_ask() {
    let row = gmail_row();
    let mut other = gmail_row();
    other.id = "c-other".into();
    other.never_ask_sends = true;
    for (id, r) in [
        (GMAIL, None),
        ("c-unknown", None),
        ("C-GMAIL", Some(&row)),
        ("c-gmail ", Some(&row)),
        (GMAIL, Some(&other)),
    ] {
        let s = app(id, "read_email", r);
        assert!(s.get("scope").is_none(), "{id:?}: {s}");
        assert!(s.get("never_ask_sends").is_none(), "{id:?}: {s}");
        assert_eq!(rule_key(APPROVAL_TOOL, &s), format!("connector:{id}:send"));
        assert!(label_for(APPROVAL_TOOL, &s).ends_with("(send)"), "{s}");
    }
}

/// The row's "Never ask for sends" is stamped only from the row, and only as JSON true.
#[test]
fn never_ask_is_stamped_only_from_the_row() {
    let mut row = gmail_row();
    assert!(app(GMAIL, "send_email", Some(&row))
        .get("never_ask_sends")
        .is_none());
    row.never_ask_sends = true;
    assert_eq!(
        app(GMAIL, "send_email", Some(&row))["never_ask_sends"],
        json!(true)
    );
    // An old row (no field) reads off; off is not written; a row with it on round-trips.
    let old = serde_json::to_value(gmail_row()).unwrap();
    assert!(old.get("never_ask_sends").is_none());
    let on: Connector = serde_json::from_value(serde_json::to_value(&row).unwrap()).unwrap();
    assert!(on.never_ask_sends);
}

// ---------- Rule 6: a send asks until the person's own "Always allow" for its sends answers it ----------

/// A send of a row without "Never ask for sends", with every connector rule saved (old and per scope), through both
/// doors. Changed contract (Always allow scopes: "always allow means always allow"): the person's own "Always allow"
/// for that connector's sends answers a run the person is at, so it runs; a held, unattended or peer run still asks,
/// and its card keeps no rule. A run that declines never runs it either. Full autonomy (a run of the person's own in
/// Skip, a Full access Pilot's run) sends at once.
#[tokio::test]
async fn a_send_asks_in_every_mode_seat_and_door_but_full_autonomy() {
    let row = gmail_row();
    for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
        for s in SEATS {
            for door in DOORS {
                let (hub, mut asks) = ApprovalHub::new(mode);
                all_rules(&hub, GMAIL);
                let before = hub.always_rules();
                seat(&hub, "r", s, mode);
                for n in 0..2 {
                    let send = app(GMAIL, "send_email", Some(&row));
                    let o = judge(&hub, &mut asks, door, "r", send, Decision::AllowAlways).await;
                    let full = matches!(s, Seat::OnItsOwn)
                        || (mode == Mode::Skip && !matches!(s, Seat::Peer | Seat::Unattended));
                    let ruled = matches!(s, Seat::Attended | Seat::PilotNoWords);
                    match s {
                        _ if full || ruled => {
                            assert_eq!(o, Out::Ran, "{mode:?} {s:?} {door:?} #{n}")
                        }
                        Seat::Declining => {
                            assert_eq!(o, Out::Refused, "{mode:?} {s:?} {door:?} #{n}")
                        }
                        _ => assert_eq!(
                            o,
                            Out::Asked("send_email in Gmail (send)".into()),
                            "{mode:?} {s:?} {door:?} #{n}"
                        ),
                    }
                }
                assert_eq!(
                    hub.always_rules(),
                    before,
                    "{mode:?} {s:?} {door:?}: a send card saved a rule"
                );
            }
        }
    }
}

/// A call whose row is gone (unknown id, deleted mid-run) is a send: it asks in attended Auto with every rule but the
/// send one saved, and a forged scope does not change that. (Changed contract: Skip, full autonomy, runs a send, so
/// Auto is where it shows; and the person's own send rule answers a send, so it is left out here.) Its card names the
/// connector by its id: with no row there is no stored name, and the name the asker sent is not read (changed
/// contract: it used to show the asker's "Gmail").
#[tokio::test]
async fn a_call_with_no_row_asks_as_a_send_in_auto() {
    for id in [GMAIL, "c-unknown", ""] {
        for door in DOORS {
            let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
            rules_but_send(&hub, id);
            hub.set_run_mode("r", Mode::Auto);
            let read = app(id, "read_email", None);
            let o = judge(&hub, &mut asks, door, "r", read, Decision::Allow).await;
            assert_eq!(
                o,
                Out::Asked(format!("read_email in {id} (send)")),
                "{id:?} {door:?}"
            );
        }
    }
}

/// The hub's own reading of a scope it did not get from the stamp: anything but an exact scope name is a send, which
/// asks in Auto with every rule but the send one saved. (Changed contract: Skip, full autonomy, runs a send, so Auto is
/// where it shows; and the person's own send rule answers a send, so it is left out here.)
#[tokio::test]
async fn a_garbled_scope_reaching_the_hub_is_a_send() {
    for scope in [
        json!("Read"),
        json!("read "),
        json!("READ"),
        json!(1),
        json!(null),
        json!({"read": true}),
        json!(["read"]),
        json!(""),
    ] {
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        rules_but_send(&hub, GMAIL);
        hub.set_run_mode("r", Mode::Auto);
        let mut i = approval_input(GMAIL, "Gmail", "read_email", &json!({}));
        i["scope"] = scope.clone();
        assert_eq!(
            rule_key(APPROVAL_TOOL, &i),
            "connector:c-gmail:send",
            "{scope}"
        );
        let o = judge(&hub, &mut asks, Door::Harness, "r", i, Decision::Allow).await;
        assert!(asked(&o), "{scope}: {o:?}");
    }
}

/// "Never ask for sends" counts only as a JSON true at the hub: a string, a number or an object asks.
#[tokio::test]
async fn never_ask_at_the_hub_is_only_json_true() {
    for v in [
        json!("true"),
        json!(1),
        json!({}),
        json!([true]),
        json!(false),
    ] {
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("r", Mode::Ask);
        let mut i = approval_input(GMAIL, "Gmail", "send_email", &json!({}));
        i["scope"] = json!("send");
        i["never_ask_sends"] = v.clone();
        let o = judge(&hub, &mut asks, Door::Harness, "r", i, Decision::Allow).await;
        assert!(asked(&o), "{v}: {o:?}");
    }
}

/// With "Never ask for sends" on the row: an attended run sends unasked in Ask, Auto and Skip; a held run still asks its
/// first send (rules are for attended runs). A row edited mid-run is read at each call: off again, the next send asks,
/// but in Skip (full autonomy never asks).
#[tokio::test]
async fn never_ask_on_the_row_is_read_at_each_call() {
    for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
        for door in DOORS {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("r", mode);
            let mut row = gmail_row();
            row.never_ask_sends = true;
            let o = judge(
                &hub,
                &mut asks,
                door,
                "r",
                app(GMAIL, "send_email", Some(&row)),
                Decision::Deny,
            )
            .await;
            assert_eq!(o, Out::Ran, "{mode:?} {door:?}");
            row.never_ask_sends = false;
            let o = judge(
                &hub,
                &mut asks,
                door,
                "r",
                app(GMAIL, "send_email", Some(&row)),
                Decision::Deny,
            )
            .await;
            // Changed contract (full autonomy never asks): Skip sends with the setting off too.
            if mode == Mode::Skip {
                assert_eq!(o, Out::Ran, "{mode:?} {door:?}: full autonomy asked");
            } else {
                assert!(
                    asked(&o),
                    "{mode:?} {door:?}: turned off mid-run, still unasked"
                );
            }
        }
    }
    let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
    // A held run of the person's own is judged as one they are at: the row's "never ask" lets its send run.
    hub.set_run_held_with_mode("h", 60_000, Mode::Skip);
    let mut row = gmail_row();
    row.never_ask_sends = true;
    let o = judge(
        &hub,
        &mut asks,
        Door::Harness,
        "h",
        app(GMAIL, "send_email", Some(&row)),
        Decision::Allow,
    )
    .await;
    assert!(!asked(&o), "held: {o:?}");
}

// ---------- Slice 5: rules and connectors_seen per scope ----------

fn tool_of(scope: &str) -> &'static str {
    match scope {
        "read" => "read_email",
        "draft" => "draft_email",
        "write" => "modify_email",
        _ => "send_email",
    }
}

/// An "Always" for one scope answers that scope only, in Ask and Auto: reads never allow drafts, writes or sends.
#[tokio::test]
async fn an_always_for_one_scope_answers_that_scope_only() {
    let row = gmail_row();
    for mode in [Mode::Ask, Mode::Auto] {
        for rule in ["read", "draft", "write"] {
            for call in ["read", "draft", "write", "send"] {
                for door in DOORS {
                    let (hub, mut asks) = ApprovalHub::new(mode);
                    hub.set_run_mode("r", mode);
                    hub.add_always(format!("connector:{GMAIL}:{rule}"));
                    hub.add_always(format!("connector:c-other:{call}"));
                    let o = judge(
                        &hub,
                        &mut asks,
                        door,
                        "r",
                        app(GMAIL, tool_of(call), Some(&row)),
                        Decision::Deny,
                    )
                    .await;
                    assert_eq!(
                        o == Out::Ran,
                        rule == call,
                        "{mode:?} rule {rule} call {call} {door:?}: {o:?}"
                    );
                }
            }
        }
    }
}

/// The card's "Always" saves `connector:<id>:<scope>` of the stamped scope, never the claimed one.
#[tokio::test]
async fn always_on_a_card_saves_the_stamped_scope() {
    let row = gmail_row();
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    hub.set_run_mode("r", Mode::Auto);
    let o = judge(
        &hub,
        &mut asks,
        Door::Harness,
        "r",
        app(GMAIL, "modify_email", Some(&row)),
        Decision::AllowAlways,
    )
    .await;
    assert_eq!(o, Out::Asked("modify_email in Gmail (write)".into()));
    assert_eq!(
        hub.always_rules(),
        vec!["connector:c-gmail:write".to_string()]
    );
}

/// A rule saved before scopes (`connector:<id>`) answers reads only.
#[tokio::test]
async fn an_old_rule_answers_reads_only() {
    let row = gmail_row();
    for mode in [Mode::Ask, Mode::Auto] {
        for call in ["read", "draft", "write", "send"] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("r", mode);
            hub.add_always(format!("connector:{GMAIL}"));
            let o = judge(
                &hub,
                &mut asks,
                Door::Request,
                "r",
                app(GMAIL, tool_of(call), Some(&row)),
                Decision::Deny,
            )
            .await;
            assert_eq!(o == Out::Ran, call == "read", "{mode:?} {call}: {o:?}");
        }
    }
}

/// In a friend's Skip run, an allowed first read lets later reads run, and nothing else: a first draft and a first
/// write ask, and every send asks, also after a send was allowed.
#[tokio::test]
async fn in_a_friends_skip_run_a_seen_read_opens_no_other_scope() {
    let row = gmail_row();
    for door in DOORS {
        let (hub, mut asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_peer("h", Mode::Skip);
        let go = |tool: &'static str| app(GMAIL, tool, Some(&row));
        assert!(asked(
            &judge(
                &hub,
                &mut asks,
                door,
                "h",
                go("read_email"),
                Decision::Allow
            )
            .await
        ));
        assert_eq!(
            judge(
                &hub,
                &mut asks,
                door,
                "h",
                go("search_emails"),
                Decision::Deny
            )
            .await,
            Out::Ran
        );
        for tool in ["draft_email", "modify_email", "send_email", "send_email"] {
            let o = judge(&hub, &mut asks, door, "h", go(tool), Decision::Allow).await;
            assert!(asked(&o), "{door:?} {tool}: {o:?}");
        }
        let o = judge(
            &hub,
            &mut asks,
            door,
            "h",
            go("send_email"),
            Decision::Allow,
        )
        .await;
        assert!(asked(&o), "{door:?}: a send ran after sends were allowed");
    }
}

/// A read question answered "Always" while a send question is pending does not answer the send.
#[tokio::test]
async fn an_always_for_read_given_mid_send_does_not_answer_the_send() {
    let row = gmail_row();
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    hub.set_run_mode("r", Mode::Auto);
    let (h1, h2) = (hub.clone(), hub.clone());
    let send = app(GMAIL, "send_email", Some(&row));
    let read = app(GMAIL, "read_email", Some(&row));
    let s = tokio::spawn(async move { h1.harness_request("r", APPROVAL_TOOL, send).await });
    let q1 = asks.recv().await.unwrap();
    let r = tokio::spawn(async move { h2.harness_request("r", APPROVAL_TOOL, read).await });
    let q2 = asks.recv().await.unwrap();
    let (qs, qr) = if q1.label.ends_with("(send)") {
        (q1, q2)
    } else {
        (q2, q1)
    };
    assert!(hub.respond(&qr.id, Decision::AllowAlways));
    assert!(r.await.unwrap().allowed());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        !s.is_finished(),
        "the send was answered by the read's Always"
    );
    assert!(hub.pending_ids().contains(&qs.id));
    assert!(hub.respond(&qs.id, Decision::Deny));
    assert_eq!(s.await.unwrap(), Decision::Deny);
    let o = judge(
        &hub,
        &mut asks,
        Door::Harness,
        "r",
        app(GMAIL, "send_email", Some(&row)),
        Decision::Deny,
    )
    .await;
    assert!(asked(&o));
}

// ---------- Disconnect: a connector's rules go with it (from the grant-row lane, PR 1259) ----------

/// Disconnect (`connectors::remove`, with the hub's `forget_connector` the app calls beside it) drops every "Always
/// allow" the connector had, per scope and the old `connector:<id>`, from the store and the hub. A connector added again
/// under the same id asks its first read, draft, write and send, also after a restart that loads the saved rules.
/// Another connector's rules stay and still answer. Red before: the rules outlived the row.
#[tokio::test]
async fn a_connector_added_again_after_disconnect_asks_its_first_call_of_every_scope() {
    use sequence_core::connectors::{remove, MemSecrets};
    let store = sequence_core::Store::memory_db().unwrap();
    let mut other = gmail_row();
    other.id = "c-gmail-2".into();
    store.put_connector(&gmail_row()).unwrap();
    store.put_connector(&other).unwrap();
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("r", Mode::Ask);
    let mut saved = vec![];
    for id in [GMAIL, "c-gmail-2"] {
        for r in ["", ":read", ":draft", ":write", ":send"] {
            saved.push(format!("connector:{id}{r}"));
        }
    }
    for r in &saved {
        store.add_rule(r).unwrap();
        hub.add_always(r.clone());
    }
    let write = |id: &str, row: &Connector| stamp_scope(&claimed(id, "modify_email"), Some(row));
    // Before: the rules answer (a write runs unasked).
    let o = judge(
        &hub,
        &mut asks,
        Door::Harness,
        "r",
        write(GMAIL, &gmail_row()),
        Decision::Deny,
    )
    .await;
    assert_eq!(o, Out::Ran, "the saved write rule did not answer");
    assert!(remove(&store, &MemSecrets::default(), GMAIL).unwrap());
    hub.forget_connector(GMAIL);
    let mut kept: Vec<String> = saved
        .iter()
        .filter(|r| r.starts_with("connector:c-gmail-2"))
        .cloned()
        .collect();
    kept.sort();
    assert_eq!(store.rules().unwrap(), kept, "saved rules");
    assert_eq!(hub.always_rules(), kept, "the hub's rules");
    // Added again under the same id; then a restart that loads the saved rules.
    store.put_connector(&gmail_row()).unwrap();
    let (fresh, mut fresh_asks) = ApprovalHub::new(Mode::Ask);
    fresh.set_run_mode("r", Mode::Ask);
    fresh.load_rules(store.rules().unwrap(), |_| {});
    for (h, a) in [(&hub, &mut asks), (&fresh, &mut fresh_asks)] {
        for scope in ["read", "draft", "write", "send"] {
            let call = app(GMAIL, tool_of(scope), Some(&gmail_row()));
            let o = judge(h, a, Door::Harness, "r", call, Decision::Deny).await;
            assert!(asked(&o), "{scope}: {o:?}");
        }
        let o = judge(
            h,
            a,
            Door::Harness,
            "r",
            write("c-gmail-2", &other),
            Decision::Deny,
        )
        .await;
        assert_eq!(o, Out::Ran, "another connector's rule went too");
    }
}
