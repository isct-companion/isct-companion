//! Locks over plain data that every critical section leaves consistent: a
//! panic elsewhere while one was held must not stop its owner for good.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Recovers the guard of a poisoned lock.
pub trait Guarded<T> {
    fn guard(&self) -> MutexGuard<'_, T>;
    fn with<R>(&self, work: impl FnOnce(&mut T) -> R) -> R {
        work(&mut self.guard())
    }
}

impl<T> Guarded<T> for Mutex<T> {
    fn guard(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
