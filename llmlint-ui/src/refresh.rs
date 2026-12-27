//! Asking discovery plugins for what is new behind an answer: one refresh at a time,
//! and not again until a while after the last one ended.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const REST: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct Refresher(Mutex<Stage>);

#[derive(Default)]
enum Stage {
    #[default]
    Never,
    Running,
    Ended(Instant),
}

impl Refresher {
    fn stage(&self) -> MutexGuard<'_, Stage> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `refresh` behind the caller, unless one is running or has only just ended.
    pub fn nudge(self: &Arc<Self>, refresh: impl FnOnce() + Send + 'static) {
        let mut stage = self.stage();
        match *stage {
            Stage::Running => return,
            Stage::Ended(at) if at.elapsed() < REST => return,
            _ => *stage = Stage::Running,
        }
        drop(stage);
        /// Ends the stage however the refresh does.
        struct Ending(Arc<Refresher>);
        impl Drop for Ending {
            fn drop(&mut self) {
                *self.0.stage() = Stage::Ended(Instant::now());
            }
        }
        let ending = Ending(Arc::clone(self));
        thread::spawn(move || {
            let _ending = ending;
            refresh();
        });
    }
}
