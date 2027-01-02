//! For a process that draws windows for another one, as the worker of a sandboxed plugin does. There can be many, each with
//! little in its windows, so memory matters more than how soon the first frame comes.

use std::sync::OnceLock;

static GPU: OnceLock<Option<u64>> = OnceLock::new();

/// Keeps this process small: nothing is made ahead on other threads, and the session isn't asked for its settings or
/// whether it wants accessibility trees. It draws with the GPU whose render node has the device number `gpu`, or without one
/// on the processor, and loads no other driver: where that can't be, nothing is drawn and the error says why. Call it
/// once, before there is a platform or text.
///
/// Windows that are still give their images back, and the GPU goes as well once all of them were for a while. To draw again
/// takes a little longer then.
///
/// The driver is found by `/sys/dev/char/MAJOR:MINOR/device` and the manifests of Vulkan's drivers. The one for the
/// processor, lavapipe, has a thread for each core unless the environment has `LP_NUM_THREADS`.
pub fn stay_small(gpu: Option<u64>) {
    _ = GPU.set(gpu);
}

pub(crate) fn is_small() -> bool {
    GPU.get().is_some()
}

/// Whether it draws with a GPU, and is to take little of its memory.
pub(crate) fn has_gpu() -> bool {
    matches!(GPU.get(), Some(Some(_)))
}

/// The render node to draw with, if that was decided.
#[cfg(not(feature = "null-gpu"))]
pub(crate) fn gpu() -> Option<Option<u64>> {
    GPU.get().copied()
}
