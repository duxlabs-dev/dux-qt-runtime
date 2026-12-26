//! Work with the surfaces of windows that the driver has to ask the compositor for, on threads of its own: the program
//! doesn't wait with it. Letting go of one is such work too.

use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rune_gpu as gpu;
use rune_wayland::{Proxy, protocol::wl_surface::WlSurface};

use super::window::Canvas;

static RUNNING: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Without a thread `work` is dropped here.
pub fn start(work: impl FnOnce() + Send + 'static) {
    let Ok(thread) = thread::Builder::new().name("surface".into()).spawn(work) else { return };
    let mut all = RUNNING.lock().unwrap();
    all.retain(|t| !t.is_finished());
    all.push(thread);
}

struct Leaving {
    image: Option<gpu::SurfaceTexture>,
    canvas: Canvas,
    surface: WlSurface,
}

impl Drop for Leaving {
    fn drop(&mut self) {
        // The swapchain uses the surface to the end.
        self.image = None;
        std::mem::take(&mut self.canvas).end();
        self.surface.destroy();
        if let Some(b) = self.surface.backend().upgrade() {
            _ = b.flush();
        }
    }
}

pub fn let_go(image: Option<gpu::SurfaceTexture>, canvas: Canvas, surface: WlSurface) {
    if image.is_none() && matches!(canvas, Canvas::None) {
        return surface.destroy();
    }
    let leaving = Leaving { image, canvas, surface };
    start(move || drop(leaving));
}

/// The process must not end while the driver is at work, unless the compositor hangs.
pub fn wait(patience: Duration) {
    let until = Instant::now() + patience;
    let all = std::mem::take(&mut *RUNNING.lock().unwrap());
    while Instant::now() < until && all.iter().any(|t| !t.is_finished()) {
        thread::sleep(Duration::from_millis(1));
    }
}
