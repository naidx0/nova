//! The walk every model test runs: breadth first over every sequence of a machine's events up to a bound.
use std::collections::HashSet;
use std::fmt::Debug;
use std::hash::Hash;

/// Breadth first over every sequence of events from `start`, at most `depth` long, each state once. `Ok` the number of
/// states reached; `Err` the sentence broken after the shortest sequence that breaks one.
pub(crate) fn explore<S: Clone + Eq + Hash, E: Debug>(
    start: S,
    depth: usize,
    events: impl Fn(&S) -> Vec<E>,
    next: impl Fn(&S, &E) -> Result<S, String>,
) -> Result<usize, String> {
    let mut nodes: Vec<(S, Option<(usize, E)>)> = vec![(start.clone(), None)];
    let mut seen = HashSet::from([start]);
    let mut layer = vec![0];
    for _ in 0..depth {
        let mut below = Vec::new();
        for i in layer {
            for e in events(&nodes[i].0) {
                match next(&nodes[i].0, &e) {
                    Ok(s) if seen.insert(s.clone()) => {
                        below.push(nodes.len());
                        nodes.push((s, Some((i, e))));
                    }
                    Ok(_) => {}
                    Err(why) => {
                        let (mut path, mut at) = (vec![format!("{e:?}")], i);
                        while let Some((up, e)) = &nodes[at].1 {
                            path.push(format!("{e:?}"));
                            at = *up;
                        }
                        path.reverse();
                        return Err(format!("{why}, after {}", path.join(", ")));
                    }
                }
            }
        }
        layer = below;
    }
    Ok(nodes.len())
}
