//! What a window draws into. To make it the driver asks the compositor several times and waits for each answer, so that
//! happens on a thread: with a compositor that is slow or hangs, the rest of the program goes on.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rune_gpu as gpu;
use rune_wayland::Connection;
use rune_wayland::protocol::wl_surface::WlSurface;

use super::super::ffi::Target;
use super::super::leaving;
use super::super::wake::Wake;
use super::FORMAT;

#[derive(Default)]
pub(crate) enum Canvas {
    #[default]
    None,
    Making(Receiver<Result<Ready, String>>),
    Ready(Ready),
}

pub(crate) struct Ready {
    pub target: Target,
    modes: Modes,
    size: Option<(u32, u32)>,
    /// `Offscreen::times_lost` when it was made.
    made: u64,
    /// The driver asks for another.
    worn: bool,
}

/// The same for all windows of a connection, on one GPU.
#[derive(Clone, Copy)]
pub(crate) struct Modes {
    present: gpu::PresentMode,
    clear: bool,
}

/// What it takes to make one.
pub(crate) struct Kit {
    pub instance: gpu::Instance,
    pub adapter: gpu::Adapter,
    pub device: gpu::Device,
    pub conn: Connection,
    pub surface: WlSurface,
    pub transparent: bool,
    pub modes: Arc<OnceLock<Modes>>,
    pub made: u64,
    pub wake: Arc<Wake>,
}

impl Kit {
    /// Without a `size` it is made as far as that goes.
    fn make(&self, old: Option<Ready>, size: Option<(u32, u32)>) -> Result<Ready, String> {
        // A Wayland surface takes another only once the one of a lost GPU is gone.
        let ready = match old.filter(|r| r.made == self.made) {
            Some(ready) => ready,
            None => self.start()?,
        };
        if let Some((width, height)) = size {
            ready.target.configure(&self.device, &configuration(ready.modes, self.transparent, width, height));
            // Or the images of the old size stay until some later frame.
            _ = self.device.poll(gpu::PollType::Poll);
        }
        Ok(Ready { size, worn: false, ..ready })
    }

    fn start(&self) -> Result<Ready, String> {
        let target = Target::new(&self.instance, &self.conn, &self.surface)?;
        let modes = *self.modes.get_or_init(|| Modes::of(&target, &self.adapter));
        Ok(Ready { target, modes, size: None, made: self.made, worn: false })
    }
}

impl Modes {
    fn of(target: &Target, adapter: &gpu::Adapter) -> Self {
        use gpu::{CompositeAlphaMode as A, PresentMode as P};
        let caps = target.get_capabilities(adapter);
        // The frame callbacks pace the window. Fifo would block on them where the driver has no fifo-v1.
        let present = if caps.present_modes.contains(&P::Mailbox) { P::Mailbox } else { P::Fifo };
        Self { present, clear: caps.alpha_modes.contains(&A::PreMultiplied) }
    }
}

impl Canvas {
    pub fn is_making(&self) -> bool {
        matches!(self, Self::Making(_))
    }

    /// Whether another role can go on with it. Fifo may wait for a frame callback that a hidden surface never gets.
    pub fn outlives_a_role(&self) -> bool {
        matches!(self, Self::Ready(r) if r.modes.present == gpu::PresentMode::Mailbox)
    }

    /// The one to draw a frame of this size into, once it is made.
    pub fn fit(&self, made: u64, size: (u32, u32)) -> Option<&Ready> {
        match self {
            Self::Ready(r) if r.made == made && r.size == Some(size) && !r.worn => Some(r),
            _ => None,
        }
    }

    /// Begins to make one, unless that goes on already. [`Self::take_up`] has it once the loop was woken.
    pub fn begin(&mut self, kit: Kit, size: Option<(u32, u32)>) {
        let old = match std::mem::take(self) {
            Self::Ready(r) => Some(r),
            Self::None => None,
            making @ Self::Making(_) => {
                *self = making;
                return;
            }
        };
        let (tell, told) = channel();
        leaving::start(move || {
            // Whoever asked may be gone, and waits for it to be gone as well.
            _ = tell.send(kit.make(old, size));
            kit.wake.wake();
        });
        *self = Self::Making(told);
    }

    /// Takes up what was made, if the worker has finished.
    pub fn take_up(&mut self) -> Option<Result<(), String>> {
        let Self::Making(told) = self else { return None };
        let made = match told.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("no thread to make a window's surface".into()),
            Ok(made) => made,
        };
        *self = Self::None;
        Some(made.map(|ready| {
            *self = Self::Ready(ready);
        }))
    }

    /// Whether the last frame never went to the compositor.
    pub fn lacks_last(&self) -> bool {
        matches!(self, Self::Ready(r) if r.target.take_present_uncommitted())
    }

    /// Has the next frame ask for another.
    pub fn wear(&mut self) {
        if let Self::Ready(r) = self {
            r.worn = true;
        }
    }

    /// Returns when nothing of the driver uses the surface any more.
    pub fn end(self) {
        if let Self::Making(told) = self {
            drop(told.recv());
        }
    }
}

impl Ready {
    /// An image to draw into. A compositor may keep all of them, and is waited for no longer than `patience`.
    pub fn image(&self, patience: Duration) -> gpu::CurrentSurfaceTexture {
        self.target.set_next_acquire_timeout(Some(patience));
        self.target.get_current_texture()
    }
}

fn configuration(modes: Modes, transparent: bool, width: u32, height: u32) -> gpu::SurfaceConfiguration {
    use gpu::CompositeAlphaMode as A;
    gpu::SurfaceConfiguration {
        usage: gpu::TextureUsages::RENDER_ATTACHMENT,
        format: FORMAT,
        color_space: Default::default(),
        width,
        height,
        present_mode: modes.present,
        desired_maximum_frame_latency: 2,
        alpha_mode: if transparent && modes.clear { A::PreMultiplied } else { A::Opaque },
        view_formats: Vec::new(),
    }
}
