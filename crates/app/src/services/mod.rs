//! Everything of the app that is neither window nor drawing: the server, files, notifications and made-up data.

pub mod app_settings;
pub mod connect;
pub mod demo_data;
pub mod hub_server;
pub use classroom_core::links;
pub mod local_doc;
pub mod net;
pub mod notifier;
pub mod persistence;

#[cfg(test)]
mod tests;

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Nothing that panics runs under a lock, but neither the server nor the window must stop because of that anyway.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
