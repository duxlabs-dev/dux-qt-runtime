//! The one GPU device of the process.

use std::cell::{Cell, RefCell};
#[cfg(target_os = "linux")]
use std::sync::Condvar;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use rune_core::task::block_on;
use rune_gpu as gpu;
use rune_gpu::health::{ErrorLog, Note};

/// Every target has this format, so that one set of pipelines serves windows, textures and grabs.
pub(crate) const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Bgra8Unorm;

pub(crate) struct Gpu {
    /// Makes the surfaces of windows.
    pub instance: gpu::Instance,
    pub adapter: gpu::Adapter,
    pub device: gpu::Device,
    pub queue: gpu::Queue,
    /// Pixels were written to the queue since the last frame was submitted. They wait there, in memory of their own.
    pub wrote: Cell<bool>,
    /// The commands of windows that are drawn in the same turn. The driver takes as long for each submission as we do
    /// for a small window. Writes to the queue come before them, so [`Gpu::send`] has to precede one to what they use.
    pub held: RefCell<Vec<gpu::CommandBuffer>>,
    /// Why nothing on it works any more: its driver was reset or updated, or the card is gone.
    lost: Arc<OnceLock<String>>,
}

/// What a GPU was opened on. Takes none of its memory.
pub(crate) struct Card(gpu::Instance, gpu::Adapter);

impl Card {
    pub fn open(self) -> Result<Gpu, String> {
        Gpu::on(self.0, self.1)
    }
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        rune_wgsl_gpu::install();
        let (instance, adapter) = open()?;
        // Rune has it where it is built without the system's own, and windows would stay empty without a word.
        #[cfg(not(feature = "null-gpu"))]
        if adapter.get_info().backend == rune_core::Backend::Noop {
            return Err("no GPU: this build has none of the system's graphics APIs".into());
        }
        Self::on(instance, adapter)
    }

    /// Another device in place of one that was lost. With a second instance NVIDIA's driver crashes where a window still
    /// has a surface of the first.
    pub fn again(&self) -> Result<Self, String> {
        self.card().open()
    }

    pub fn card(&self) -> Card {
        Card(self.instance.clone(), self.adapter.clone())
    }

    fn on(instance: gpu::Instance, adapter: gpu::Adapter) -> Result<Self, String> {
        // Of what this GPU has, only frames of other processes have to be asked for.
        let required_features = adapter.features() & gpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF;
        #[cfg_attr(not(target_os = "linux"), expect(unused_mut))]
        let mut wanted = gpu::DeviceDescriptor { required_features, ..Default::default() };
        // What little a plugin draws leaves most of a block of the usual size empty, and there are four of them.
        #[cfg(target_os = "linux")]
        if crate::small::is_small() {
            wanted.memory_hints = gpu::MemoryHints::MemoryUsage;
        }
        let (device, queue) = block_on(adapter.request_device(&wanted)).map_err(|e| format!("no GPU device: {e}"))?;
        let lost = Arc::new(OnceLock::new());
        let why = lost.clone();
        device.set_device_lost_callback(move |reason, message| _ = why.set(format!("{reason:?}: {message}")));
        let log = Mutex::new(ErrorLog::default());
        device.on_uncaptured_error(Arc::new(move |e: gpu::Error| {
            let e = e.to_string();
            let note = log.lock().unwrap_or_else(PoisonError::into_inner).note(&e);
            match note {
                Note::First | Note::New => eprintln!("dux-rune: the GPU refuses: {e}"),
                Note::Mute => eprintln!("dux-rune: the GPU refuses: {e}. Its further errors aren't told."),
                Note::Quiet => {}
            }
        }));
        Ok(Self { instance, adapter, device, queue, lost, wrote: Cell::new(false), held: RefCell::default() })
    }

    /// Submits what is held.
    pub fn send(&self) {
        let held = self.held.take();
        if !held.is_empty() {
            self.queue.submit(held);
        }
    }

    /// Why it was lost, if it was.
    pub fn lost(&self) -> Option<&str> {
        self.lost.get().map(String::as_str)
    }

    pub fn info(&self) -> String {
        let i = self.adapter.get_info();
        format!("Rune on {:?}: {} ({})", i.backend, i.name, i.driver_info)
    }

    pub fn max_texture(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }
}

/// For the GPU to draw what nobody waits for at a window. It may be busy for others.
pub(crate) const PATIENCE: Duration = Duration::from_secs(60);

/// Waits until the GPU has done all it was given. A driver may never say so, and holds nobody up for ever then.
pub(crate) fn finish(device: &gpu::Device, within: Duration) -> Result<(), String> {
    let all = gpu::PollType::Wait { submission_index: None, timeout: Some(within) };
    device.poll(all).map(drop).map_err(|e| format!("the GPU doesn't finish: {e}"))
}

/// What waits for a GPU, and whether there is a thread that waits for it.
#[cfg(target_os = "linux")]
struct Leaving {
    all: Vec<(gpu::Device, Box<dyn Send>)>,
    runs: bool,
}
#[cfg(target_os = "linux")]
static LEAVING: Mutex<Leaving> = Mutex::new(Leaving { all: Vec::new(), runs: false });
/// That thread ends.
#[cfg(target_os = "linux")]
static ALL_LEFT: Condvar = Condvar::new();

#[cfg(target_os = "linux")]
impl Leaving {
    fn lock() -> std::sync::MutexGuard<'static, Self> {
        LEAVING.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Without a thread all waits for the next that is to leave, or for [`wait_for_leaving`].
    fn run(&mut self) {
        if !self.runs && !self.all.is_empty() {
            self.runs = std::thread::Builder::new().name("gpu-done".into()).spawn(Self::let_go).is_ok();
        }
    }

    fn let_go() {
        loop {
            let mut leaving = Self::lock();
            let now = std::mem::take(&mut leaving.all);
            leaving.runs = !now.is_empty();
            drop(leaving);
            if now.is_empty() {
                return ALL_LEFT.notify_all();
            }
            for (device, what) in now {
                // However long it takes: until then it may read from that.
                _ = device.poll(gpu::PollType::Wait { submission_index: None, timeout: None });
                drop(what);
            }
        }
    }
}

/// Drops `what` once the GPU is done with all it was given so far, or is lost. One thread does that for all, for as long
/// as there are any.
#[cfg(target_os = "linux")]
pub(crate) fn drop_when_done(device: &gpu::Device, what: impl Send + 'static) {
    let mut leaving = Leaving::lock();
    leaving.all.push((device.clone(), Box::new(what)));
    leaving.run();
}

/// Waits for all that [`drop_when_done`] was given. Only for where the process ends.
#[cfg(target_os = "linux")]
pub(crate) fn wait_for_leaving() {
    let mut leaving = Leaving::lock();
    leaving.run();
    let waits = |leaving: &mut Leaving| leaving.runs;
    let (leaving, _) =
        ALL_LEFT.wait_timeout_while(leaving, Duration::from_secs(2), waits).unwrap_or_else(PoisonError::into_inner);
    if leaving.runs || !leaving.all.is_empty() {
        eprintln!("dux-rune: the GPU doesn't finish, and the process ends without it");
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn nothing_goes_while_the_gpu_may_read_it() {
        struct Goes(gpu::Device, std::sync::mpsc::Sender<bool>);
        impl Drop for Goes {
            fn drop(&mut self) {
                let all = self.0.poll(gpu::PollType::Poll);
                _ = self.1.send(all.is_ok_and(|s| s.is_queue_empty()));
            }
        }
        let _turn = turn();
        let g = Gpu::new().unwrap();
        let usage = gpu::BufferUsages::COPY_SRC | gpu::BufferUsages::COPY_DST;
        let size = 16 << 20;
        let make =
            || g.device.create_buffer(&gpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        let (a, b) = (make(), make());
        let (tell, told) = std::sync::mpsc::channel();
        for _ in 0..3 {
            let mut work = g.device.create_command_encoder(&Default::default());
            for _ in 0..100 {
                work.copy_buffer_to_buffer(&a, 0, &b, 0, size);
                work.copy_buffer_to_buffer(&b, 0, &a, 0, size);
            }
            g.queue.submit([work.finish()]);
            drop_when_done(&g.device, Goes(g.device.clone(), tell.clone()));
        }
        drop(tell);
        assert_eq!(told.iter().last(), Some(true));
    }
}

#[cfg(test)]
pub(crate) type Turn = std::rc::Rc<std::sync::MutexGuard<'static, ()>>;

/// Lets one thread at a time have devices where NVIDIA's driver is. While others make and drop theirs, one of its own
/// threads can stay in its clean-up for good with the driver's lock, and all that drop a device wait for it.
#[cfg(test)]
pub(crate) fn turn() -> Option<Turn> {
    use std::cell::RefCell;
    use std::rc::{Rc, Weak};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    static ONE: Mutex<()> = Mutex::new(());
    thread_local!(static MINE: RefCell<Weak<MutexGuard<'static, ()>>> = RefCell::default());
    if !std::path::Path::new("/proc/driver/nvidia").exists() {
        return None;
    }
    Some(MINE.with_borrow_mut(|mine| {
        mine.upgrade().unwrap_or_else(|| {
            let turn = Rc::new(ONE.lock().unwrap_or_else(PoisonError::into_inner));
            *mine = Rc::downgrade(&turn);
            turn
        })
    }))
}

#[cfg(not(any(target_os = "linux", feature = "null-gpu")))]
fn descriptor() -> gpu::InstanceDescriptor {
    gpu::InstanceDescriptor::new_without_display_handle()
}

#[cfg(feature = "null-gpu")]
fn descriptor() -> gpu::InstanceDescriptor {
    let mut d = gpu::InstanceDescriptor::new_without_display_handle();
    d.backends = gpu::Backends::NOOP;
    d.backend_options.noop.enable = true;
    d
}

#[cfg(all(target_os = "linux", not(feature = "null-gpu")))]
use crate::driver::open;

#[cfg(any(not(target_os = "linux"), feature = "null-gpu"))]
fn open() -> Result<(gpu::Instance, gpu::Adapter), String> {
    let instance = gpu::Instance::new(descriptor());
    let adapter = block_on(instance.request_adapter(&gpu::RequestAdapterOptions::default()))
        .map_err(|e| format!("no GPU adapter: {e}"))?;
    Ok((instance, adapter))
}

/// Hands a window's image over to the screen with what is drawn into it. Presenting would submit that by itself.
#[cfg(not(target_os = "macos"))]
pub(crate) fn hand_over(encoder: &mut gpu::CommandEncoder, target: &gpu::SurfaceTexture) {
    let (texture, state) = (&target.texture, gpu::TextureUses::PRESENT);
    let change = gpu::TextureTransition { texture, selector: None, state };
    encoder.transition_resources(std::iter::empty(), std::iter::once(change));
}

/// A window's image that held commands may draw into. They are submitted before it is shown or given up: Rune rejects
/// all that is submitted together with a draw into an image that is gone.
#[cfg(target_os = "linux")]
pub(crate) struct Drawn(Option<gpu::SurfaceTexture>, std::rc::Rc<Gpu>);

#[cfg(target_os = "linux")]
impl Drawn {
    pub fn new(image: gpu::SurfaceTexture, by: std::rc::Rc<Gpu>) -> Self {
        Self(Some(image), by)
    }

    pub fn present(mut self) {
        if let Some(image) = self.take() {
            image.present();
        }
    }

    /// For another thread to give up.
    pub fn take(&mut self) -> Option<gpu::SurfaceTexture> {
        self.1.send();
        self.0.take()
    }
}

#[cfg(target_os = "linux")]
impl Drop for Drawn {
    fn drop(&mut self) {
        drop(self.take());
    }
}

/// The number of a window's image, and whether it holds what was drawn into it.
#[cfg(target_os = "linux")]
pub fn image_of(target: &gpu::SurfaceTexture) -> Option<(usize, bool)> {
    #[cfg(not(feature = "null-gpu"))]
    return target.swapchain_image_info().map(|(i, holds)| (usize::from(i), holds));
    #[cfg(feature = "null-gpu")]
    {
        let _ = target;
        None
    }
}

/// A window's image to draw into. Its view stays for the next time it is that image's turn.
#[cfg(target_os = "linux")]
pub fn view_of(target: &gpu::SurfaceTexture) -> gpu::TextureView {
    #[cfg(not(feature = "null-gpu"))]
    return target.cached_view(None);
    #[cfg(feature = "null-gpu")]
    target.texture.create_view(&Default::default())
}
