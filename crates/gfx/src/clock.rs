//! A clock that only goes forward. A browser has its own.

#[cfg(not(target_family = "wasm"))]
pub use std::time::Instant;

#[cfg(target_family = "wasm")]
pub use browser::Instant;

#[cfg(target_family = "wasm")]
mod browser {
    use std::time::Duration;

    #[link(wasm_import_module = "page")]
    unsafe extern "C" {
        /// Milliseconds since the page was opened.
        safe fn ticks() -> f64;
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Instant(f64);

    impl Instant {
        pub fn now() -> Instant {
            Instant(ticks())
        }
        pub fn elapsed(&self) -> Duration {
            Duration::try_from_secs_f64((ticks() - self.0) / 1000.0).unwrap_or_default()
        }
    }
}
