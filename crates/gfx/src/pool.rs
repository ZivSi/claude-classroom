//! A few threads that help to paint. They sleep when there is nothing to do.

use crate::paint::Painter;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

type Work<'a> = dyn Fn(&mut Painter) + Sync + 'a;

#[derive(Default)]
struct State {
    /// Counts the pieces of work, so that nobody does the same one twice.
    round: u64,
    work: Option<Pointer>,
    /// How many are at it.
    busy: usize,
    quit: bool,
}
#[derive(Clone, Copy)]
struct Pointer(*const Work<'static>);
// SAFETY: `run` does not return before nobody uses it any more, and the work itself is Sync.
unsafe impl Send for Pointer {}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    start: Condvar,
    done: Condvar,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) struct Pool {
    shared: Arc<Shared>,
}

/// Counts one off, also when the work panics.
struct Done<'a>(&'a Shared);
impl Drop for Done<'_> {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.busy -= 1;
        if state.busy == 0 {
            self.0.done.notify_all();
        }
    }
}

impl Pool {
    pub fn new(helpers: usize) -> Self {
        let shared = Arc::new(Shared::default());
        let start = |_: &usize| {
            let shared = shared.clone();
            std::thread::Builder::new().name("paint".into()).stack_size(128 << 10).spawn(move || help(&shared)).is_ok()
        };
        // With fewer threads than wanted it is only slower.
        let _ = (0..helpers).take_while(start).count();
        Pool { shared }
    }

    /// Everybody does the work at the same time, and it has to share itself out.
    pub fn run(&self, work: &Work<'_>, painter: &mut Painter) {
        struct Wait<'a>(&'a Shared);
        impl Drop for Wait<'_> {
            fn drop(&mut self) {
                let mut state = self.0.lock();
                // Whoever is not awake yet is not needed any more.
                state.work = None;
                while state.busy > 0 {
                    state = self.0.done.wait(state).unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
        // SAFETY: only the lifetime changes. `Wait` holds on until nobody uses it.
        let pointer = Pointer(unsafe { std::mem::transmute::<*const Work<'_>, *const Work<'static>>(work) });
        let mut state = self.shared.lock();
        state.round += 1;
        state.work = Some(pointer);
        drop(state);
        let _wait = Wait(&self.shared);
        self.shared.start.notify_all();
        work(painter);
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.start.notify_all();
    }
}

fn help(shared: &Shared) {
    let mut painter = Painter::new();
    let mut seen = 0;
    loop {
        let mut state = shared.lock();
        while !state.quit && state.round == seen {
            state = shared.start.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        if state.quit {
            return;
        }
        seen = state.round;
        if let Some(work) = state.work {
            state.busy += 1;
            drop(state);
            let _done = Done(shared);
            // SAFETY: see `Pointer`
            unsafe { (*work.0)(&mut painter) };
        }
    }
}
