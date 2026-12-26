//! Makes a crash of a panic that nobody catches, as an uncaught exception is one in C++.

use std::backtrace::Backtrace;
use std::panic;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::ThreadId;

use crate::log;
use crate::log::{DEFAULT, Logger};

struct Panic {
    message: String,
    backtrace: Backtrace,
}

/// Ends the process with a crash when a panic unwinds past it. Keep it in the outermost function of the main thread.
#[must_use]
pub struct PanicGuard {
    logger: Logger,
    last: Arc<Mutex<Option<Panic>>>,
}

impl PanicGuard {
    pub(super) fn new(logger: &Logger) -> Self {
        let last: Arc<Mutex<Option<Panic>>> = Arc::default();
        let (seen, thread): (_, ThreadId) = (last.clone(), std::thread::current().id());
        let previous = panic::take_hook();
        let log = logger.clone();
        // The message goes to the log only once it is clear that nobody catches the panic, and no lock is held.
        panic::set_hook(Box::new(move |info| {
            if std::thread::current().id() == thread {
                let panic = Panic { message: info.to_string(), backtrace: Backtrace::force_capture() };
                *seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(panic);
                previous(info);
            } else {
                // Its thread goes on without what failed, and nobody else would say why that stands still.
                log!(log, DEFAULT, Debug, "Backtrace of the failure:\n{}", Backtrace::force_capture());
                log!(
                    log,
                    DEFAULT,
                    Critical,
                    "Something of the runtime failed and has stopped, the rest goes on: {info}"
                );
            }
        }));
        Self { logger: logger.clone(), last }
    }
}

impl Drop for PanicGuard {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(Panic { message, backtrace }) = last {
            // By now the stack is of the unwinding, so the report has the useful one here.
            log!(self.logger, DEFAULT, Debug, "Backtrace of the panic:\n{backtrace}");
            log!(self.logger, DEFAULT, Fatal, "{message}");
        }
        std::process::abort();
    }
}
