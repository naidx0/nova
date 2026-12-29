//! What an area remembers for itself, by its type: what is ticked, what is folded, what is being named. So nobody adds a
//! field to `Nova` for it.

use std::any::{Any, TypeId};
use std::cell::OnceCell;
use std::hash::{Hash, Hasher};

/// Chains that only get longer, so that looking at something for the first time needs no `&mut`. There are many, because every
/// picture looks at dozens of things and all of them in one chain took a sixteenth of the work while an agent writes.
pub struct Own([Chain; 64]);

impl Default for Own {
    fn default() -> Self {
        Self([const { OnceCell::new() }; 64])
    }
}

type Chain = OnceCell<Box<Link>>;

struct Link {
    it: Box<dyn Any>,
    next: Chain,
}

/// A number of a type is already as good as a hash.
#[derive(Default)]
struct Number(u64);

impl Hasher for Number {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|it| self.0 = self.0.rotate_left(8) ^ u64::from(*it));
    }
    fn write_u64(&mut self, it: u64) {
        self.0 = it;
    }
}

fn which<T: 'static>() -> usize {
    let mut number = Number::default();
    TypeId::of::<T>().hash(&mut number);
    (number.finish() % 64) as usize
}

impl Own {
    pub fn see<T: Default + 'static>(&self) -> &T {
        let mut at = &self.0[which::<T>()];
        loop {
            let link = at.get_or_init(|| Box::new(Link { it: Box::<T>::default(), next: Chain::new() }));
            if let Some(it) = link.it.downcast_ref() {
                return it;
            }
            at = &link.next;
        }
    }

    pub fn my<T: Default + 'static>(&mut self) -> &mut T {
        self.see::<T>();
        let mut at = &mut self.0[which::<T>()];
        loop {
            // `see` just made sure that it is there.
            let link = at.get_mut().expect("it is in the chain");
            if link.it.is::<T>() {
                return link.it.downcast_mut().expect("it was just asked");
            }
            at = &mut link.next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Own;

    #[derive(Default)]
    struct Nth<const N: usize>(usize);

    macro_rules! each {
        ($own:ident, $($n:literal)*) => {
            $($own.my::<Nth<$n>>().0 = $n;)*
            $(assert_eq!($own.see::<Nth<$n>>().0, $n);)*
        };
    }

    /// More than there are chains, so that some share one.
    #[test]
    fn many_types_keep_apart() {
        let mut own = Own::default();
        each!(own, 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36
            37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56 57 58 59 60 61 62 63 64 65 66 67 68 69 70);
    }

    #[test]
    fn each_type_has_a_place_of_its_own() {
        let mut own = Own::default();
        assert_eq!((*own.see::<u8>(), own.see::<String>().as_str()), (0, ""));
        *own.my::<u8>() = 7;
        own.my::<String>().push_str("words");
        *own.my::<u16>() = 9;
        assert_eq!((*own.see::<u8>(), own.see::<String>().as_str(), *own.see::<u16>()), (7, "words", 9));
    }
}
