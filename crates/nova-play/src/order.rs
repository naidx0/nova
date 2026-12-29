//! Shuffled rings. In round d, go from each position i to i+d. If the ring splits,
//! walk every smaller ring too. The zero shift presses each button twice.
use rand::{SeedableRng, rngs::SmallRng, seq::SliceRandom};

pub fn route<T: Copy>(all: &[T], seed: u64, shift: usize) -> Vec<T> {
    let n = all.len();
    assert!(shift < n);
    let mut deck = all.to_vec();
    deck.shuffle(&mut SmallRng::seed_from_u64(seed));
    let mut seen = vec![false; n];
    let mut path = Vec::with_capacity(n + 1);
    for start in 0..n {
        if seen[start] {
            continue;
        }
        let mut at = start;
        while !seen[at] {
            seen[at] = true;
            path.push(deck[at]);
            at = (at + shift) % n;
        }
        path.push(deck[start]);
    }
    path
}
