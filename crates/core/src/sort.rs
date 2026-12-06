//! One stable sort per element type, not one per comparator.
//!
//! Each closure passed to `slice::sort_by` or `sort_by_key` is its own type, so every call site monomorphises the whole
//! stable sort (quicksort, drift merge, small-sort): 300 B to 1 KB a site, and sort code was half a megabyte of the
//! app (size cap, scripts/check-footprint.mjs). Behind `&dyn Fn` the comparator is one type, so a slice of `T` gets one copy.
//! The order is exactly `sort_by`'s: the same stable algorithm with the same comparisons.
use std::cmp::Ordering;

/// `v.sort_by(cmp)`, with one copy of the sort per `T`.
#[inline(never)]
pub fn by<T>(v: &mut [T], cmp: &dyn Fn(&T, &T) -> Ordering) {
    v.sort_by(cmp)
}

/// `v.sort_by_key(key)`: stable, the key read per comparison as `sort_by_key` does.
pub fn by_key<T, K: Ord>(v: &mut [T], key: impl Fn(&T) -> K) {
    by(v, &|a, b| key(a).cmp(&key(b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unnecessary_sort_by)] // the reference is std's sort_by itself
    fn by_and_by_key_order_exactly_as_the_std_sorts_do_and_stay_stable() {
        // Pairs with repeated keys: a stable sort keeps the second field in input order among equals.
        let input: Vec<(u8, u32)> = (0..200u32).map(|i| (((i * 7919) % 13) as u8, i)).collect();
        let (mut a, mut b) = (input.clone(), input.clone());
        a.sort_by(|x, y| y.0.cmp(&x.0));
        by(&mut b, &|x, y| y.0.cmp(&x.0));
        assert_eq!(a, b);
        let (mut a, mut b) = (input.clone(), input);
        a.sort_by_key(|x| x.0);
        by_key(&mut b, |x| x.0);
        assert_eq!(a, b);
        assert!(
            b.windows(2)
                .all(|w| w[0].0 < w[1].0 || (w[0].0 == w[1].0 && w[0].1 < w[1].1)),
            "stable"
        );
        let mut f = vec![2.5f32, -1.0, 0.0, 9.0];
        by(&mut f, &f32::total_cmp);
        assert_eq!(f, [-1.0, 0.0, 2.5, 9.0]);
    }
}
