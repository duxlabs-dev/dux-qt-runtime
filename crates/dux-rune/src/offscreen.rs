//! Drawing without a window or an event loop.

use std::cell::{Cell, RefCell};
use std::panic::resume_unwind;
use std::rc::Rc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dux_scene::{Frame, Pixels, ShaderMaker, TextEngine};

use crate::gpu::{Card, Gpu, PATIENCE, finish};
use crate::render::{Ahead, ExternalFrame, Painter, Picture, Warm};
use crate::text::RuneText;

/// How long to go without a GPU before asking again. Each window asks, and each time takes a while.
const PAUSE: Duration = Duration::from_millis(500);

/// The GPU, made on first use, and what draws on it. Everything in the process shares one.
#[derive(Default)]
pub struct Offscreen {
    text: Rc<RuneText>,
    painter: RefCell<Option<Painter>>,
    warming: Cell<Option<JoinHandle<Result<Warm, String>>>>,
    ahead: Arc<Ahead>,
    /// How many GPUs were lost.
    lost: Cell<u64>,
    /// The lost one, until there is another.
    former: RefCell<Option<Rc<Gpu>>>,
    /// Of one that was let go.
    card: RefCell<Option<Card>>,
    /// When there was none to be had, and why.
    missing: RefCell<Option<(Instant, String)>>,
    /// Goes after the GPU.
    #[cfg(test)]
    turn: Cell<Option<crate::gpu::Turn>>,
}

impl Drop for Offscreen {
    fn drop(&mut self) {
        self.cool_down();
    }
}

impl Offscreen {
    /// Begins to make ready on another thread what the first frame needs.
    pub fn warm_up(&self) {
        // Without a thread it is made when it is needed.
        self.warming.set(thread::Builder::new().name("warm-up".into()).spawn(|| Warm::new(true)).ok());
    }

    /// Waits for what [`Self::warm_up`] began, and for what is let go of. The process must not end within it: a graphics
    /// driver that is being loaded or in use doesn't survive that.
    pub fn cool_down(&self) {
        if let Some(t) = self.warming.take() {
            _ = t.join();
        }
        if let Ok(Some(p)) = self.painter.try_borrow_mut().as_deref_mut() {
            p.cool_down();
        }
        #[cfg(target_os = "linux")]
        crate::gpu::wait_for_leaving();
    }

    /// Lets go of what isn't on show. To call once nothing moves any more: what is needed again is made again.
    #[doc(hidden)]
    pub fn rest(&self) {
        if let Some(p) = &mut *self.painter.borrow_mut() {
            p.drop_grabs();
            p.rest();
        }
    }

    /// [`Self::rest`] for as long as the next grab must not wait for memory.
    #[cfg(target_os = "linux")]
    pub fn rest_ready_to_grab(&self) {
        if let Some(p) = &mut *self.painter.borrow_mut() {
            p.rest();
        }
    }

    pub fn text(&self) -> Rc<dyn TextEngine> {
        self.text.clone()
    }

    /// Makes shaders on any thread once there is a GPU, for the frames drawn here.
    pub fn shaders(&self) -> Arc<dyn ShaderMaker> {
        self.ahead.clone()
    }

    pub fn render(&self, frame: &Frame, scale: f64) -> Result<Pixels, String> {
        self.with(|p| p.render(frame, scale))?
    }

    pub(crate) fn snapshot(&self, frame: &Frame, scale: f64) -> Result<Arc<dyn dux_scene::Snapshot>, String> {
        self.with(|p| p.snapshot(frame, scale))?
    }

    /// Draws without reading back, to measure.
    #[doc(hidden)]
    pub fn measure(&self, frame: &Frame, scale: f64) -> Result<crate::render::Cost, String> {
        self.with(|p| p.measure(frame, scale))?
    }

    /// Draws the next frame of a window that isn't there, only what of it changed, and waits for that.
    #[doc(hidden)]
    pub fn show(&self, on: &mut Option<Picture>, frame: &Frame, scale: f64) -> Result<(), String> {
        let problems = self.with(|p| {
            let (problems, _) = p.show(on, frame, scale);
            finish(&p.gpu.device, PATIENCE).map(|()| problems)
        })??;
        if problems.is_empty() { Ok(()) } else { Err(problems.join("; ")) }
    }

    pub(crate) fn with_text(text: Rc<RuneText>) -> Self {
        Self {
            text,
            painter: RefCell::default(),
            warming: Cell::default(),
            ahead: Arc::default(),
            lost: Cell::default(),
            former: RefCell::default(),
            card: RefCell::default(),
            missing: RefCell::default(),
            #[cfg(test)]
            turn: Cell::default(),
        }
    }

    /// Sets, replaces or removes what `TextureSource::External(id)` draws.
    pub fn set_external(&self, id: u64, frame: Option<ExternalFrame>) -> Result<(), String> {
        self.with(|p| p.set_external(id, frame))?
    }

    /// Whether the system looks dark, where Qt has CoreText draw heavier text.
    pub fn set_dark(&self, dark: bool) {
        self.text.set_dark(dark);
    }

    pub fn graphics_api(&self) -> dux_scene::GraphicsApi {
        use dux_scene::GraphicsApi;
        use rune_core::Backend;
        self.with(|p| match p.gpu.adapter.get_info().backend {
            Backend::Gl => GraphicsApi::OpenGl,
            Backend::Vulkan => GraphicsApi::Vulkan,
            Backend::Metal => GraphicsApi::Metal,
            Backend::Dx12 => GraphicsApi::Direct3D12,
            Backend::Noop => GraphicsApi::Null,
            Backend::BrowserWebGpu => GraphicsApi::Unknown,
        })
        .unwrap_or_default()
    }

    pub fn info(&self) -> String {
        self.card().unwrap_or_else(|e| e)
    }

    /// The graphics card and its driver, or why there is none to draw with.
    pub fn card(&self) -> Result<String, String> {
        self.with(|p| p.gpu.info())
    }

    /// Goes up when all that was made on the GPU is of no use any more.
    #[cfg_attr(not(any(target_os = "linux", windows, test)), expect(dead_code))]
    pub(crate) fn times_lost(&self) -> u64 {
        self.lost.get()
    }

    /// Submits the windows drawn since, without waiting for a GPU that none of them needed.
    #[cfg(target_os = "linux")]
    pub(crate) fn send(&self) {
        if let Some(p) = self.painter.borrow_mut().as_mut() {
            p.send()
        }
    }

    /// Starts over if the GPU turns out to be lost, and says so.
    #[cfg_attr(not(any(target_os = "linux", windows)), expect(dead_code))]
    pub(crate) fn notice_loss(&self) -> bool {
        let lost = self.painter.borrow().as_ref().is_some_and(|p| p.gpu.lost().is_some());
        if lost {
            _ = self.with(|_| ());
        }
        lost
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn has_gpu(&self) -> bool {
        self.painter.borrow().is_some()
    }

    /// Whether the GPU has pictures that can't be made again without it.
    #[cfg(target_os = "linux")]
    pub(crate) fn has_pictures_to_lose(&self) -> bool {
        self.painter.borrow().as_ref().is_some_and(|p| p.has_pictures_to_lose())
    }

    /// Lets go of the GPU and of all that was made on it, which counts as lost. The next that draws has another.
    #[cfg(target_os = "linux")]
    pub(crate) fn let_go(&self) {
        let Some(painter) = self.painter.take() else { return };
        *self.card.borrow_mut() = Some(painter.gpu.card());
        drop(painter);
        self.ahead.clear();
        self.text.start_over();
        self.lost.set(self.lost.get() + 1);
    }

    /// As if the driver was reset.
    #[doc(hidden)]
    pub fn lose_gpu(&self) {
        _ = self.with(|p| {
            p.gpu.device.destroy();
            _ = p.gpu.device.poll(rune_gpu::PollType::Poll);
        });
    }

    /// As if the card was gone for a while.
    #[doc(hidden)]
    pub fn miss_gpu(&self) {
        self.lose_gpu();
        *self.missing.borrow_mut() = Some((Instant::now(), "no GPU device: as told".into()));
    }

    pub(crate) fn with<R>(&self, f: impl FnOnce(&mut Painter) -> R) -> Result<R, String> {
        let mut slot = self.painter.borrow_mut();
        if let Some((why, old)) = slot.as_ref().and_then(|p| Some((p.gpu.lost()?, &p.gpu))) {
            eprintln!("dux-rune: the GPU was lost ({why}). Drawing starts over.");
            *self.former.borrow_mut() = Some(old.clone());
            *slot = None;
            self.text.start_over();
            self.lost.set(self.lost.get() + 1);
        }
        if slot.is_none() {
            if let Some((_, why)) = self.missing.borrow().as_ref().filter(|(since, _)| since.elapsed() < PAUSE) {
                return Err(why.clone());
            }
            #[cfg(test)]
            self.turn.set(crate::gpu::turn());
            let again = self.former.borrow().as_ref().and_then(|old| old.again().ok());
            let again = again.or_else(|| self.card.take()?.open().ok());
            let warm = match (again, self.warming.take()) {
                (Some(gpu), _) => Warm::on(gpu, false),
                (None, Some(begun)) => begun.join().unwrap_or_else(|e| resume_unwind(e)),
                (None, None) => Warm::new(false),
            };
            *self.missing.borrow_mut() = warm.as_ref().err().map(|why| (Instant::now(), why.clone()));
            let painter = Painter::new(warm?, self.text.clone());
            self.ahead.set(painter.programs());
            *slot = Some(painter);
            *self.former.borrow_mut() = None;
        }
        Ok(f(slot.as_mut().expect("made above")))
    }
}
