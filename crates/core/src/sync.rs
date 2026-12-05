//! Locks a panic cannot poison. A panic in one run is to end that run only, so a lock it held must not make every later
//! run, or the window, panic when it takes that lock. Every crate whose product code depends on core uses these, and
//! this `Condvar` with them (crates/seq-guards/tests/poison_free_locks.rs).
use std::fmt;
use std::sync::{
    LockResult, MutexGuard, PoisonError, RwLockReadGuard, RwLockWriteGuard, TryLockError,
    TryLockResult, WaitTimeoutResult,
};
use std::time::Duration;

/// `std::sync::Mutex` without poisoning: `lock`, `try_lock` and `into_inner` keep std's result types, so callers read
/// the same, but never return the poisoned case. What a panicking holder left half-written is visible to the next
/// holder: a store's transaction rolls back when the panic unwinds (`rusqlite::Transaction`, [`crate::store::Savepoint`]).
pub struct Mutex<T: ?Sized>(std::sync::Mutex<T>);

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self(std::sync::Mutex::new(value))
    }

    pub fn into_inner(self) -> LockResult<T> {
        Ok(self.0.into_inner().unwrap_or_else(PoisonError::into_inner))
    }
}

impl<T: ?Sized> Mutex<T> {
    pub fn lock(&self) -> LockResult<MutexGuard<'_, T>> {
        Ok(self.0.lock().unwrap_or_else(|p| {
            self.0.clear_poison();
            p.into_inner()
        }))
    }

    pub fn try_lock(&self) -> TryLockResult<MutexGuard<'_, T>> {
        match self.0.try_lock() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::Poisoned(p)) => {
                self.0.clear_poison();
                Ok(p.into_inner())
            }
            Err(TryLockError::WouldBlock) => Err(TryLockError::WouldBlock),
        }
    }

    pub fn get_mut(&mut self) -> LockResult<&mut T> {
        Ok(self.0.get_mut().unwrap_or_else(PoisonError::into_inner))
    }
}

impl<T: Default> Default for Mutex<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> From<T> for Mutex<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for Mutex<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// `std::sync::RwLock` without poisoning, as [`Mutex`].
pub struct RwLock<T: ?Sized>(std::sync::RwLock<T>);

impl<T> RwLock<T> {
    pub const fn new(value: T) -> Self {
        Self(std::sync::RwLock::new(value))
    }
}

impl<T: ?Sized> RwLock<T> {
    pub fn read(&self) -> LockResult<RwLockReadGuard<'_, T>> {
        Ok(self.0.read().unwrap_or_else(|p| {
            self.0.clear_poison();
            p.into_inner()
        }))
    }

    pub fn write(&self) -> LockResult<RwLockWriteGuard<'_, T>> {
        Ok(self.0.write().unwrap_or_else(|p| {
            self.0.clear_poison();
            p.into_inner()
        }))
    }
}

impl<T: Default> Default for RwLock<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for RwLock<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// `std::sync::Condvar` for [`Mutex`]'s guards, without poisoning. std's `wait` re-locks the mutex itself and returns
/// the poisoned case when a holder panicked while the waiter slept; these hand the waiter the lock instead.
#[derive(Debug, Default)]
pub struct Condvar(std::sync::Condvar);

impl Condvar {
    pub const fn new() -> Self {
        Self(std::sync::Condvar::new())
    }

    pub fn wait<'a, T>(&self, guard: MutexGuard<'a, T>) -> LockResult<MutexGuard<'a, T>> {
        Ok(self.0.wait(guard).unwrap_or_else(PoisonError::into_inner))
    }

    pub fn wait_while<'a, T, F: FnMut(&mut T) -> bool>(
        &self,
        guard: MutexGuard<'a, T>,
        condition: F,
    ) -> LockResult<MutexGuard<'a, T>> {
        Ok(self
            .0
            .wait_while(guard, condition)
            .unwrap_or_else(PoisonError::into_inner))
    }

    pub fn wait_timeout<'a, T>(
        &self,
        guard: MutexGuard<'a, T>,
        dur: Duration,
    ) -> LockResult<(MutexGuard<'a, T>, WaitTimeoutResult)> {
        Ok(self
            .0
            .wait_timeout(guard, dur)
            .unwrap_or_else(PoisonError::into_inner))
    }

    pub fn wait_timeout_while<'a, T, F: FnMut(&mut T) -> bool>(
        &self,
        guard: MutexGuard<'a, T>,
        dur: Duration,
        condition: F,
    ) -> LockResult<(MutexGuard<'a, T>, WaitTimeoutResult)> {
        Ok(self
            .0
            .wait_timeout_while(guard, dur, condition)
            .unwrap_or_else(PoisonError::into_inner))
    }

    pub fn notify_one(&self) {
        self.0.notify_one()
    }

    pub fn notify_all(&self) {
        self.0.notify_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    /// A thread that panics holding the lock while another already waits on it: the waiter gets the lock and goes on,
    /// as does every later caller. std's lock hands that waiter a poisoned error, and its `.unwrap()` panics too.
    #[test]
    fn a_waiter_gets_the_lock_a_panicking_holder_left() {
        let lock = Arc::new(Mutex::new(Vec::<u32>::new()));
        let held = Arc::new(Barrier::new(2));
        let (l, h) = (lock.clone(), held.clone());
        let holder = std::thread::spawn(move || {
            let mut v = l.lock().unwrap();
            v.push(1);
            h.wait();
            // Long enough for the waiter to be blocked on the lock before the panic unwinds.
            std::thread::sleep(std::time::Duration::from_millis(100));
            panic!("planted: the holder panics");
        });
        held.wait();
        let waiter = {
            let l = lock.clone();
            std::thread::spawn(move || l.lock().unwrap().push(2))
        };
        assert!(holder.join().is_err());
        waiter.join().expect("the waiter took the lock");
        lock.lock().unwrap().push(3);
        assert_eq!(*lock.lock().unwrap(), [1, 2, 3]);
        assert!(lock.try_lock().is_ok());
        // Control: std's lock in the same story fails the waiter.
        let std_lock = Arc::new(std::sync::Mutex::new(0u32));
        let l = std_lock.clone();
        let _ = std::thread::spawn(move || {
            let _g = l.lock().unwrap();
            panic!("planted: the holder panics");
        })
        .join();
        assert!(std_lock.lock().is_err());
    }

    #[test]
    fn a_read_write_lock_a_panicking_writer_left_still_reads_and_writes() {
        let lock = Arc::new(RwLock::new(1u32));
        let l = lock.clone();
        let _ = std::thread::spawn(move || {
            let mut held = l.write().unwrap();
            *held = 2;
            panic!("planted: the writer panics holding the lock");
        })
        .join();
        assert_eq!(*lock.read().unwrap(), 2);
        *lock.write().unwrap() = 3;
        assert_eq!(*lock.read().unwrap(), 3);
    }

    /// A waiter parked on a condvar wakes after the notifier panicked holding the lock: it gets the lock back. std's
    /// `Condvar::wait` re-locks the poisoned std mutex itself and hands the waiter a poisoned error instead.
    #[test]
    fn a_condvar_waiter_wakes_with_the_lock_a_panicking_notifier_left() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let pair = Arc::new((Mutex::new(false), Condvar::new(), AtomicBool::new(false)));
        let p = pair.clone();
        let waiter = std::thread::spawn(move || {
            let (lock, cv, parked) = &*p;
            let mut ready = lock.lock().unwrap();
            parked.store(true, Ordering::SeqCst);
            while !*ready {
                ready = cv.wait(ready).unwrap();
            }
        });
        let p = pair.clone();
        let notifier = std::thread::spawn(move || {
            let (lock, cv, parked) = &*p;
            while !parked.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            // The waiter holds the lock until `wait` parks it, so this lock is taken only once it waits.
            let mut ready = lock.lock().unwrap();
            *ready = true;
            cv.notify_all();
            panic!("planted: the notifier panics holding the lock");
        });
        assert!(notifier.join().is_err());
        waiter.join().expect("the waiter woke with the lock");
        assert!(*pair.0.lock().unwrap());
    }

    #[test]
    fn a_static_lock_and_its_default_and_inner_value() {
        static COUNT: Mutex<u32> = Mutex::new(0);
        *COUNT.lock().unwrap() += 1;
        assert_eq!(*COUNT.lock().unwrap(), 1);
        let mut m: Mutex<Vec<u8>> = Mutex::default();
        m.get_mut().unwrap().push(7);
        assert_eq!(m.into_inner().unwrap(), [7]);
    }
}
