//! Cancellation and progress reporting for long geometry jobs.
//!
//! Every operator signature takes a [`Progress`] so that a boolean on a dense
//! scan can be aborted from the UI without leaking a worker thread. The UI never
//! blocks: it holds a [`CancelToken`] clone and flips it.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{GbError, Result};

/// A shared cancellation flag.
///
/// Cloning shares the same state; there is no per-clone cancellation. That is
/// deliberate: a single job is cancelled as a unit.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A token that is not yet cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests cancellation. Idempotent and safe to call from any thread.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Returns [`GbError::Cancelled`] if cancellation was requested.
    ///
    /// Operators call this between chunks of work, never inside a tight inner
    /// loop, so the check stays free relative to the work it guards.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(GbError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Receives progress from a running operator.
///
/// Implementations must be cheap and must never block; the UI adapter posts to
/// the event loop instead of waiting for a repaint.
pub trait ProgressSink: Send + Sync {
    /// `fraction` is in `0.0..=1.0`; `message` is short and human readable.
    fn report(&self, fraction: f32, message: &str);
}

/// A sink that discards everything, for tests and headless batch work.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoProgress;

impl ProgressSink for NoProgress {
    fn report(&self, _fraction: f32, _message: &str) {}
}

/// Cancellation plus progress, passed by reference to operators.
#[derive(Clone)]
pub struct Progress {
    cancel: CancelToken,
    sink: Arc<dyn ProgressSink>,
}

impl Progress {
    /// Progress that reports nowhere and is never cancelled.
    pub fn silent() -> Self {
        Self {
            cancel: CancelToken::new(),
            sink: Arc::new(NoProgress),
        }
    }

    /// Progress wired to a caller-supplied token and sink.
    pub fn new(cancel: CancelToken, sink: Arc<dyn ProgressSink>) -> Self {
        Self { cancel, sink }
    }

    /// The cancellation flag, for handing to a blocking third-party call that
    /// polls it.
    pub fn cancel_token(&self) -> &CancelToken {
        &self.cancel
    }

    /// Reports progress, clamping the fraction into `0.0..=1.0`.
    pub fn report(&self, fraction: f32, message: &str) {
        self.sink.report(fraction.clamp(0.0, 1.0), message);
    }

    /// Returns [`GbError::Cancelled`] if cancellation was requested.
    pub fn check(&self) -> Result<()> {
        self.cancel.check()
    }
}

impl Default for Progress {
    fn default() -> Self {
        Self::silent()
    }
}

impl fmt::Debug for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Progress")
            .field("cancelled", &self.cancel.is_cancelled())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn cancellation_is_shared_between_clones() {
        let token = CancelToken::new();
        let worker_side = token.clone();
        assert!(!worker_side.is_cancelled());

        token.cancel();

        assert!(worker_side.is_cancelled());
        assert!(matches!(worker_side.check(), Err(GbError::Cancelled)));
    }

    #[test]
    fn silent_progress_never_reports() {
        let progress = Progress::silent();
        progress.report(0.5, "half way");
        assert!(progress.check().is_ok());
    }

    #[test]
    fn fractions_are_clamped() {
        #[derive(Default)]
        struct Recorder(Mutex<Vec<f32>>);

        impl ProgressSink for Recorder {
            fn report(&self, fraction: f32, _message: &str) {
                self.0.lock().unwrap().push(fraction);
            }
        }

        let recorder = Arc::new(Recorder::default());
        let progress = Progress::new(CancelToken::new(), recorder.clone());
        progress.report(-1.0, "before start");
        progress.report(2.0, "past end");

        let seen = recorder.0.lock().unwrap().clone();
        assert_eq!(seen, vec![0.0, 1.0]);
    }
}
