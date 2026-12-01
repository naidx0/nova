//! MEMORY-SYNC S5: a device signs the head of its memory operation chain with its machine key (the `Identity` seq-vault
//! keeps; here a test identity, never the OS store), and a head signed by a key outside the device circle is refused.
use seq_peer::circle::Circle;
use seq_peer::id::{verify, Identity, KeyId};
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::Store;

#[test]
fn a_device_signs_its_chain_head_and_a_head_signed_outside_the_circle_is_refused() {
    let s = Store::memory_db().unwrap();
    assert_eq!(
        s.mem_head().unwrap(),
        None,
        "no head before the first write"
    );
    for text in ["Ann drinks tea", "Deploys on Friday"] {
        s.mem_remember(
            &Who::Person("ann".into()),
            &Place::default(),
            Layer::Person,
            text,
            &MemOpts::default(),
        )
        .unwrap();
    }
    let head = s.mem_head().unwrap().expect("a write makes a head");
    assert_eq!(
        (head.device.clone(), head.seq),
        (s.mem_device().unwrap(), 2)
    );
    assert_eq!(head.hash, s.mem_ops_since(&head.device, 1).unwrap()[0].hash);

    let me = Identity::from_seed(&[7; 32]);
    let stranger = Identity::from_seed(&[9; 32]);
    let circle = Circle::found(&me, "studio-pc", 1);
    let known = |k: &str| KeyId::from_hex(k).is_some_and(|k| circle.is_member(&k));
    let check = |k: &str, msg: &[u8], sig: &[u8; 64]| {
        KeyId::from_hex(k).is_some_and(|k| verify(&k, msg, sig))
    };

    let signed = head.clone().sign(&me.key().to_hex(), |m| me.sign(m));
    assert_eq!(
        signed.verify(known, check),
        Ok(()),
        "control: the circle's own key passes"
    );
    let wire: sequence_core::memlayers::SignedHead =
        serde_json::from_str(&serde_json::to_string(&signed).unwrap()).unwrap();
    assert_eq!(wire.verify(known, check), Ok(()), "it survives the wire");

    let outside = head
        .clone()
        .sign(&stranger.key().to_hex(), |m| stranger.sign(m));
    let e = outside.verify(known, check).unwrap_err();
    assert!(e.contains("outside the circle"), "{e}");

    let mut claimed = outside.clone();
    claimed.key = me.key().to_hex();
    assert!(claimed
        .verify(known, check)
        .unwrap_err()
        .contains("does not match its signature"));

    let mut moved = signed.clone();
    moved.head.seq += 1;
    assert!(moved
        .verify(known, check)
        .unwrap_err()
        .contains("does not match its signature"));
}
