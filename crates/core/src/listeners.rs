use std::sync::{Arc, PoisonError, RwLock};

/// Those who want to know about changes. They are called without any lock, because they may ask for more.
pub(crate) struct Listeners<T: ?Sized>(RwLock<Vec<Arc<T>>>);

impl<T: ?Sized> Default for Listeners<T> {
    fn default() -> Self {
        Listeners(RwLock::default())
    }
}

impl<T: ?Sized> Listeners<T> {
    pub fn add(&self, listener: Box<T>) {
        self.0.write().unwrap_or_else(PoisonError::into_inner).push(listener.into());
    }

    pub fn all(&self) -> Vec<Arc<T>> {
        self.0.read().unwrap_or_else(PoisonError::into_inner).clone()
    }
}
