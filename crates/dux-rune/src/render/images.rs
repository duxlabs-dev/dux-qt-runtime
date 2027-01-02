//! Textures: decoded pixels, and display lists drawn ahead of the frame.

#[cfg(target_os = "linux")]
mod clients;

use std::collections::{BTreeSet, HashMap};
use std::rc::{Rc, Weak};

use dux_scene::{Buffer, DisplayList, Picture, Pixels, Sampling, TextureDef, TextureId, TextureSource, Wrap};
use rune_gpu as gpu;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use rune_media_surface::{
    NativeSurface,
    native_surface::{ImportedSurface, SurfaceImporter},
};

#[cfg(target_os = "linux")]
pub(crate) use clients::{ClientNews, ClientPicture, ClientPixels, Like};

use super::damage::{Held, Marks, Region, mix};
use super::planes::Planes;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::planes::planes;
use super::quad::QuadPipeline;
use crate::gpu::{FORMAT, Gpu};

/// Paints a texture may go unused before it is freed.
pub(super) const KEEP: u64 = 240;
/// The same for one that no list defines any more. The next of its size can have it, which is likely to look like it.
const SPARE: u64 = 4;
/// Paints after which a picture is likely to have been uploaded in every way it is needed.
const SETTLED: u64 = 3;

pub(crate) struct Image {
    /// Unique per texture, to tell binds apart.
    uid: u64,
    /// Counts what was drawn or written into it.
    version: u64,
    pub texture: gpu::Texture,
    view: gpu::TextureView,
    pub size: (u32, u32),
    levels: u32,
    binds: Vec<(Sampling, gpu::BindGroup)>,
    used: u64,
    /// Made here, so that it may be written again.
    owned: bool,
    /// Its pixels are nowhere else.
    only: bool,
    /// The paint that made it.
    made: u64,
    /// The colour of a video, whose brightness is in `texture`.
    chroma: Option<(gpu::TextureView, Planes)>,
}

/// A video in RGB, for what can't read its planes.
struct Whole {
    image: Image,
    /// The picture that is in it.
    of: u64,
    drawn: u64,
}

/// Whose pixels a texture has.
pub(super) enum Source {
    Pixels(Weak<Pixels>),
    Picture(Weak<dyn Picture>),
}

impl Source {
    fn let_go(&self) -> bool {
        matches!(self, Self::Picture(p) if p.upgrade().is_some_and(|p| p.uploaded()))
    }

    fn is_alive(&self) -> bool {
        match self {
            Self::Pixels(p) => p.strong_count() > 0,
            Self::Picture(p) => p.strong_count() > 0,
        }
    }
}

/// What was asked for while a texture was drawn.
#[derive(Default)]
struct Within {
    /// The external textures, and how they were.
    asked: Vec<(u64, Option<(u64, u64)>)>,
    /// Those of other processes of which something is left to see.
    shows: Vec<u64>,
    /// Neither says anything of the texture any more: it stays as it is.
    frozen: bool,
    /// What defines it, if that is to stay as it is.
    stays: Option<Weak<DisplayList>>,
}

/// What a texture's size goes by: the bits of the paint's scale, or 0 with a size of its own. Windows on several screens
/// and pictures of what is in them would otherwise take one from each other, and draw it anew each time.
type Density = u64;

struct Drawn {
    image: Image,
    revision: u64,
    expired: bool,
    mipmap: bool,
    /// The paint that last drew into it.
    drawn: u64,
    /// Of its first level.
    held: Option<Held>,
    /// What defines it, if that is done just once.
    of: Option<Weak<DisplayList>>,
    /// Counts up with each use as a target.
    order: u64,
    within: Within,
}

impl Drawn {
    fn is_spare(&self) -> bool {
        self.of.as_ref().is_some_and(|l| l.strong_count() == 0)
    }

    /// Whether it shows what nothing could draw again, as its external textures went on without it.
    fn is_all_there_is(&self) -> bool {
        !self.expired
            && !self.within.asked.is_empty()
            && self.within.stays.as_ref().is_some_and(|l| l.strong_count() > 0)
    }
}

/// The targets that no list defines any more when a paint first looks for one, by what has to be the same: density, size
/// and mipmaps. Of each, the one drawn first is the last.
#[derive(Default)]
struct Spares {
    clock: u64,
    all: HashMap<(Density, (u32, u32), bool), Vec<(TextureId, Density)>>,
}

/// A bind group, with a key that is equal for equal ones.
#[derive(Clone)]
pub(crate) struct Bind {
    pub key: (u64, Sampling),
    /// Equal for equal pixels to read.
    pub look: u64,
    pub group: gpu::BindGroup,
    pub size: (u32, u32),
    pub planes: Option<Planes>,
}

/// A texture as a shader or an effect binds it.
#[derive(Clone)]
pub(crate) struct View {
    /// Equal for equal views.
    pub key: (u64, usize),
    version: u64,
    pub view: gpu::TextureView,
    pub sampler: gpu::Sampler,
    pub size: (u32, u32),
}

impl View {
    /// Equal for equal pixels to read.
    pub fn look(&self) -> u64 {
        look(self.key, self.version)
    }
}

fn look((uid, sampler): (u64, usize), version: u64) -> u64 {
    mix(mix(uid, version), sampler as u64)
}

/// A frame the platform owns, for [`TextureSource::External`].
#[derive(Clone)]
pub enum ExternalFrame {
    Pixels(Rc<Pixels>),
    /// Of the painter's own device, 2D and with colours to filter.
    Texture(gpu::Texture),
    /// Buffers of another process or a decoder, drawn where they are. What is pushed into it later needs no new frame here.
    /// It is emptied once no texture has it any more.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Surface(NativeSurface),
}

/// The frames of an [`ExternalFrame::Surface`].
#[cfg(any(target_os = "linux", target_os = "macos"))]
struct Shared {
    surface: NativeSurface,
    /// Its buffer isn't written again as long as this is here.
    now: Option<ImportedSurface>,
}

/// The blurred copies of a texture, each half the size of the one before.
struct Pyramid {
    source: u64,
    sizes: Vec<(u32, u32)>,
    version: u64,
    views: Vec<gpu::TextureView>,
    drawn: u64,
    used: u64,
}

struct Scratch {
    size: (u32, u32),
    view: gpu::TextureView,
    bind: Bind,
    used: u64,
}

pub(crate) struct Images {
    /// By address. The `Weak` keeps the address from being used again.
    pub(super) pixels: HashMap<*const (), (Source, Image)>,
    /// Those whose pixels were gone when the paint began. What a canvas draws next is of the same size.
    left: Vec<Image>,
    drawn: HashMap<(TextureId, Density), Drawn>,
    spares: Spares,
    /// Of the paint.
    scale: f64,
    external: HashMap<u64, Image>,
    whole: HashMap<u64, Whole>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    shared: HashMap<u64, Shared>,
    /// While anything is shared, and then until the GPU is done with it: without this nobody would hear of that.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    importer: Option<SurfaceImporter>,
    #[cfg(target_os = "linux")]
    clients: clients::Clients,
    /// The external textures the paint asked for, there or not.
    pub external_used: BTreeSet<u64>,
    /// Those that what is drawn now goes by.
    asked: Vec<u64>,
    /// Those of other processes that are in what was bound since this was taken.
    pub sees: Vec<u64>,
    /// Those of other processes of which the paint leaves something to see.
    pub shown: Vec<u64>,
    pyramids: Vec<Pyramid>,
    scratch: Vec<Scratch>,
    samplers: Vec<(Sampling, gpu::Sampler)>,
    pub blank: gpu::BindGroup,
    blank_view: gpu::TextureView,
    next_uid: u64,
    targets: u64,
    clock: u64,
    #[cfg(test)]
    pub targets_made: usize,
}

impl Images {
    pub fn new(g: &Gpu, pipeline: &QuadPipeline) -> Self {
        let texture = make_texture(g, (1, 1), 1, FORMAT, false);
        let view = texture.create_view(&Default::default());
        let sampler = make_sampler(g, Sampling::default());
        let blank = pipeline.image_bind(g, [&view; 2], &sampler);
        Self {
            pixels: HashMap::new(),
            left: Vec::new(),
            drawn: HashMap::new(),
            spares: Spares::default(),
            scale: 1.0,
            external: HashMap::new(),
            whole: HashMap::new(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            shared: HashMap::new(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            importer: None,
            #[cfg(target_os = "linux")]
            clients: Default::default(),
            external_used: BTreeSet::new(),
            asked: Vec::new(),
            sees: Vec::new(),
            shown: Vec::new(),
            pyramids: Vec::new(),
            scratch: Vec::new(),
            samplers: vec![(Sampling::default(), sampler)],
            blank,
            blank_view: view,
            next_uid: 1,
            targets: 0,
            clock: 0,
            #[cfg(test)]
            targets_made: 0,
        }
    }

    /// Once a paint: frees what nothing refers to.
    pub fn tick(&mut self, scale: f64) {
        self.clock += 1;
        self.scale = scale;
        let clock = self.clock;
        for (of, i) in self.pixels.values_mut().filter(|(_, i)| i.made + SETTLED == clock) {
            i.only = of.let_go();
        }
        let is_left = |of: &Source, i: &Image| {
            matches!(of, Source::Pixels(_)) && !of.is_alive() && i.levels == 1 && i.used + 1 == clock
        };
        self.left = self.pixels.extract_if(|_, (of, i)| is_left(of, i)).map(|(_, (_, i))| i).collect();
        self.pixels.retain(|_, (of, i)| of.is_alive() && (i.only || i.used + KEEP > clock));
        self.drawn.retain(|_, d| d.image.used + if d.is_spare() { SPARE } else { KEEP } > clock || d.is_all_there_is());
        self.whole.retain(|_, w| w.image.used + KEEP > clock);
        self.pyramids.retain(|p| p.used + KEEP > clock);
        self.scratch.retain(|s| s.used + KEEP > clock);
        self.external_used.clear();
    }

    /// Before each attempt at a paint.
    pub fn begin(&mut self) {
        self.asked.clear();
        self.sees.clear();
        self.shown.clear();
    }

    #[cfg(test)]
    pub fn drawn(&self) -> usize {
        self.drawn.len()
    }

    /// Keeps only what the last paint used. Another window may have to upload its own again.
    pub fn rest(&mut self) {
        let clock = self.clock;
        for (of, i) in self.pixels.values_mut().filter(|(_, i)| !i.only) {
            i.only = of.let_go();
        }
        self.pixels.retain(|_, (of, i)| i.used == clock || (i.only && of.is_alive()));
        self.drawn.retain(|_, d| d.image.used == clock && d.held.is_some() || d.is_all_there_is());
        self.whole.retain(|_, w| w.image.used == clock);
        self.pyramids.retain(|p| p.used == clock);
        self.scratch.clear();
        self.left.clear();
    }

    fn image(&mut self, texture: gpu::Texture, size: (u32, u32), levels: u32) -> Image {
        self.next_uid += 1;
        let view = texture.create_view(&Default::default());
        Image {
            uid: self.next_uid,
            version: 0,
            texture,
            view,
            size,
            levels,
            binds: Vec::new(),
            used: self.clock,
            owned: true,
            only: false,
            made: self.clock,
            chroma: None,
        }
    }

    fn picture(&mut self, g: &Gpu, p: &Rc<dyn Picture>, sampling: Sampling) -> Result<&mut Image, String> {
        let key = Rc::as_ptr(p).cast();
        if self.lacks(key, sampling) {
            let image = match p.snapshot().and_then(|s| super::snapshot::texture(s, g, sampling)) {
                Some(texture) => self.image(texture, p.size(), 1),
                None => {
                    let px = p.pixels().ok_or("an image can't be decoded again")?;
                    self.upload(g, &px, sampling)?
                }
            };
            self.pixels.insert(key, (Source::Picture(Rc::downgrade(p)), image));
        }
        Ok(&mut self.pixels.get_mut(&key).expect("inserted above").1)
    }

    fn pixels(&mut self, g: &Gpu, px: &Rc<Pixels>, sampling: Sampling) -> Result<&mut Image, String> {
        let key = Rc::as_ptr(px).cast();
        if self.lacks(key, sampling) {
            let size = (px.width, px.height);
            let left = self.left.iter().position(|i| i.size == size && !sampling.mipmap);
            let image = if let Some(mut i) = left.map(|at| self.left.swap_remove(at)) {
                check(g, px)?;
                // A held frame may draw the picture that was there.
                g.send();
                write_level(g, &i.texture, 0, size, &px.rgba);
                i.version += 1;
                (i.made, i.only) = (self.clock, false);
                i
            } else {
                self.upload(g, px, sampling)?
            };
            self.pixels.insert(key, (Source::Pixels(Rc::downgrade(px)), image));
        }
        Ok(&mut self.pixels.get_mut(&key).expect("inserted above").1)
    }

    fn lacks(&self, key: *const (), sampling: Sampling) -> bool {
        // Without mipmaps at first, an image gets them once something asks.
        self.pixels.get(&key).is_none_or(|(_, i)| sampling.mipmap && i.levels < level_count(i.size))
    }

    fn upload(&mut self, g: &Gpu, px: &Pixels, sampling: Sampling) -> Result<Image, String> {
        check(g, px)?;
        let (w, h) = (px.width, px.height);
        let levels = if sampling.mipmap { level_count((w, h)) } else { 1 };
        let texture = make_texture(g, (w, h), levels, gpu::TextureFormat::Rgba8Unorm, false);
        write_level(g, &texture, 0, (w, h), &px.rgba);
        let mut last = None;
        for level in 1..levels {
            let from = last.as_ref().map_or((&px.rgba[..], (w, h)), |(d, s): &(Buffer, _)| (&d[..], *s));
            let next = halve(from.0, from.1);
            write_level(g, &texture, level, next.1, &next.0);
            last = Some(next);
        }
        Ok(self.image(texture, (w, h), levels))
    }

    /// `None` for an empty texture, or one whose definition came without the frame.
    fn find(&mut self, g: &Gpu, source: &TextureSource, sampling: Sampling) -> Result<Option<&mut Image>, String> {
        let clock = self.clock;
        let image = match source {
            TextureSource::Pixels(p) if p.width == 0 || p.height == 0 => return Ok(None),
            TextureSource::Pixels(p) => Some(self.pixels(g, p, sampling)?),
            TextureSource::Picture(p) => Some(self.picture(g, p, sampling)?),
            TextureSource::Texture(id) => {
                let of = [self.scale.to_bits(), 0].map(|density| (*id, density));
                let key = of.into_iter().find(|k| self.drawn.contains_key(k));
                key.and_then(|k| self.drawn.get_mut(&k)).map(|d| {
                    if !d.within.frozen {
                        self.sees.extend(&d.within.shows);
                        for (id, _) in &d.within.asked {
                            note(&mut self.asked, *id);
                        }
                    }
                    &mut d.image
                })
            }
            TextureSource::External(id) => {
                note(&mut self.asked, *id);
                self.take_up(g, *id)?;
                #[cfg(target_os = "linux")]
                if self.clients.knows(*id) {
                    if !self.external.contains_key(id) {
                        return Ok(None);
                    }
                    self.sees.push(*id);
                }
                Some(self.external.get_mut(id).ok_or_else(|| format!("no external texture {id}"))?)
            }
        };
        Ok(image.map(|i| {
            i.used = clock;
            i
        }))
    }

    /// Has the newest frame of an external texture drawn from here on. The first time in a paint counts.
    fn take_up(&mut self, g: &Gpu, id: u64) -> Result<(), String> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self.external_used.insert(id) {
            #[cfg(target_os = "linux")]
            self.take_client(g, id);
            self.import(g, id).inspect_err(|_| _ = self.external.remove(&id))?;
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let _ = (g, self.external_used.insert(id));
        Ok(())
    }

    /// Equal for an external texture that looks the same.
    fn external_look(&self, id: u64) -> Option<(u64, u64)> {
        self.external.get(&id).map(|i| (i.uid, i.version))
    }

    /// For `quad.wgsl`.
    pub fn bind(
        &mut self,
        g: &Gpu,
        pipeline: &QuadPipeline,
        source: &TextureSource,
        sampling: Sampling,
    ) -> Result<Option<Bind>, String> {
        let at = self.sampler(g, sampling);
        let sampler = self.samplers[at].1.clone();
        let blank = self.blank_view.clone();
        Ok(self.find(g, source, sampling)?.map(|i| {
            let look = look((i.uid, at), i.version);
            Bind { look, ..i.bind(g, pipeline, sampling, &sampler, &blank) }
        }))
    }

    /// What to draw where ahead of a [`Images::view`] of a video in planes, unless that is there already.
    pub fn merge(
        &mut self,
        g: &Gpu,
        pipeline: &QuadPipeline,
        source: &TextureSource,
    ) -> Result<Option<(Bind, gpu::TextureView)>, String> {
        let TextureSource::External(id) = source else { return Ok(None) };
        let Some(bind) = self.bind(g, pipeline, source, Sampling::default())? else { return Ok(None) };
        let (of, drawn) = (bind.look, self.clock);
        if bind.planes.is_none() || self.whole.get(id).is_some_and(|w| w.of == of) {
            return Ok(None);
        }
        if self.whole.get(id).is_none_or(|w| w.image.size != bind.size) {
            let image = self.image(make_texture(g, bind.size, 1, FORMAT, true), bind.size, 1);
            self.whole.insert(*id, Whole { image, of, drawn });
        }
        let w = self.whole.get_mut(id).expect("inserted above");
        (w.of, w.drawn) = (of, drawn);
        w.image.version += 1;
        Ok(Some((bind, w.image.view.clone())))
    }

    /// Of a video in planes only after [`Images::merge`].
    pub fn view(&mut self, g: &Gpu, source: &TextureSource, sampling: Sampling) -> Result<Option<View>, String> {
        let at = self.sampler(g, sampling);
        let sampler = self.samplers[at].1.clone();
        let clock = self.clock;
        let Some(mut i) = self.find(g, source, sampling)? else { return Ok(None) };
        if i.chroma.is_some()
            && let TextureSource::External(id) = source
        {
            i = self.whole.get_mut(id).map(|w| &mut w.image).ok_or("a video in planes that weren't merged")?;
            i.used = clock;
        }
        Ok(Some(View { key: (i.uid, at), version: i.version, view: i.view.clone(), sampler, size: i.size }))
    }

    /// For what samples `view` by itself.
    pub fn bind_view(&self, g: &Gpu, pipeline: &QuadPipeline, view: &gpu::TextureView) -> gpu::BindGroup {
        pipeline.image_bind(g, [view, &self.blank_view], &self.samplers[0].1)
    }

    /// One transparent texel.
    pub fn blank_view(&self) -> View {
        View {
            key: (0, 0),
            version: 0,
            view: self.blank_view.clone(),
            sampler: self.samplers[0].1.clone(),
            size: (1, 1),
        }
    }

    /// Has the newest frame of a shared texture drawn, and its buffer kept until the GPU is done with it.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn import(&mut self, g: &Gpu, id: u64) -> Result<(), String> {
        let Some(shared) = self.shared.get_mut(&id) else { return Ok(()) };
        let importer = self.importer.get_or_insert_with(|| SurfaceImporter::new(&g.device));
        let Some(frame) = importer.import(&g.queue, &shared.surface)? else {
            // What was there isn't handed over with the next submission.
            self.external.remove(&id);
            return Ok(());
        };
        let old = shared.now.replace(frame.clone());
        if old.is_none_or(|old| old.frame_id() != frame.frame_id()) || !self.external.contains_key(&id) {
            let t = frame.texture().clone();
            let size = (t.width(), t.height());
            let planes = planes(frame.format(), frame.color())?;
            let chroma = frame.chroma().map(|c| c.create_view(&Default::default())).zip(planes);
            let image = Image { owned: false, chroma, ..self.image(t, size, 1) };
            self.external.insert(id, image);
        }
        Ok(())
    }

    /// Holds a paint to be submitted. One that draws from buffers of others is submitted right away, between what hands
    /// them over to our GPU and back.
    pub fn submit(&mut self, g: &Gpu, encoder: gpu::CommandEncoder) {
        g.wrote.set(false);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(importer) = self.importer.as_ref().filter(|i| i.has_pending_submit()) {
            g.send();
            importer.submit(&g.queue, encoder);
            return;
        }
        g.held.borrow_mut().push(encoder.finish());
        // One whose first frame was refused.
        #[cfg(target_os = "linux")]
        self.retire_importer(g);
    }

    /// Lets go of what an external texture draws. Shared memory goes back once the GPU is done with it.
    fn forget_external(&mut self, g: &Gpu, id: u64) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(Shared { surface, .. }) = self.shared.remove(&id) {
            self.whole.remove(&id);
            self.evict(g, &surface);
            self.retire_importer(g);
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let _ = g;
        self.external.remove(&id);
    }

    /// Has the importer forget a surface that nothing shows any more, which it would do by itself only once others were
    /// drawn a few times. Those keep what the next submission has to hand over for them.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn evict(&mut self, g: &Gpu, surface: &NativeSurface) {
        if self.shared.values().any(|s| s.surface.id() == surface.id()) {
            return;
        }
        // A held frame may draw it, and its owner can write to it after this.
        g.send();
        surface.clear();
        if let Some(importer) = &mut self.importer {
            _ = importer.import(&g.queue, surface);
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub fn hands_over(&self) -> bool {
        self.importer.as_ref().is_some_and(SurfaceImporter::has_pending_submit)
    }

    /// Between two paints, has the importer forget memory whose owner is gone. What is shown is imported again.
    #[cfg(target_os = "linux")]
    pub fn forget_gone(&mut self, g: &Gpu) {
        if let Some(importer) = self.importer.as_mut().filter(|i| !i.has_pending_submit()) {
            g.send();
            importer.clear();
        }
    }

    /// With nothing shared any more, has the importer go once the GPU has read the last frame: the memory of some of
    /// them is only there for it.
    #[cfg(target_os = "linux")]
    fn retire_importer(&mut self, g: &Gpu) {
        if self.shared.is_empty() {
            self.end_importer(g);
        }
    }

    /// Nobody waits for its threads, nor for the GPU.
    #[cfg(target_os = "linux")]
    pub fn end_importer(&mut self, g: &Gpu) {
        if let Some(importer) = self.importer.take() {
            g.send();
            crate::gpu::drop_when_done(&g.device, importer);
        }
    }

    /// With nothing shared any more, has the importer end its threads once the GPU has read the last frame.
    #[cfg(target_os = "macos")]
    fn retire_importer(&mut self, _: &Gpu) {
        if self.shared.is_empty()
            && let Some(importer) = &mut self.importer
        {
            importer.trim_unused();
        }
    }

    /// Whether something has to be submitted even if nothing is drawn.
    pub fn owes(&self, g: &Gpu) -> bool {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self.importer.as_ref().is_some_and(|i| i.has_pending_submit()) {
            return true;
        }
        g.wrote.get()
    }

    /// Sets or removes what [`TextureSource::External`] draws.
    pub fn set_external(&mut self, g: &Gpu, id: u64, frame: Option<ExternalFrame>) -> Result<(), String> {
        g.send();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self.shared.contains_key(&id) && !matches!(frame, Some(ExternalFrame::Surface(_))) {
            self.forget_external(g, id);
        }
        let image = match frame {
            None => {
                self.forget_external(g, id);
                return Ok(());
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Some(ExternalFrame::Surface(surface)) => {
                let old = self.shared.insert(id, Shared { surface, now: None });
                self.external.remove(&id);
                self.whole.remove(&id);
                if let Some(old) = old {
                    self.evict(g, &old.surface);
                }
                return Ok(());
            }
            Some(ExternalFrame::Pixels(p)) => {
                check(g, &p)?;
                let size = (p.width, p.height);
                if size.0 == 0 || size.1 == 0 {
                    return Err(format!("external texture {id} is empty"));
                }
                // A video's next frame goes where the last one was.
                if let Some(i) = self.external.get_mut(&id)
                    && i.size == size
                    && i.levels == 1
                    && i.owned
                {
                    write_level(g, &i.texture, 0, size, &p.rgba);
                    i.version += 1;
                    return Ok(());
                }
                let texture = make_texture(g, size, 1, gpu::TextureFormat::Rgba8Unorm, false);
                write_level(g, &texture, 0, size, &p.rgba);
                self.image(texture, size, 1)
            }
            Some(ExternalFrame::Texture(t)) => {
                let (size, levels) = ((t.width(), t.height()), t.mip_level_count());
                Image { owned: false, ..self.image(t, size, levels) }
            }
        };
        self.external.insert(id, image);
        Ok(())
    }

    /// Has [`TextureSource::External`] draw a video from brightness and colour, which were written just now.
    #[cfg(any(target_os = "linux", test))]
    pub fn set_planes(&mut self, id: u64, [luma, chroma]: [&gpu::Texture; 2], planes: Planes) {
        if let Some(i) = self.external.get_mut(&id)
            && i.texture == *luma
            && let Some((_, as_before)) = &mut i.chroma
        {
            *as_before = planes;
            i.version += 1;
            return;
        }
        let (chroma, size) = (chroma.create_view(&Default::default()), (luma.width(), luma.height()));
        let image = Image { owned: false, chroma: Some((chroma, planes)), ..self.image(luma.clone(), size, 1) };
        self.external.insert(id, image);
    }

    /// Textures of `sizes` for the blurred copies of `source`, and whether they hold them already.
    pub fn pyramid(&mut self, g: &Gpu, source: &View, sizes: &[(u32, u32)]) -> (Vec<gpu::TextureView>, bool) {
        let clock = self.clock;
        let uid = source.key.0;
        if let Some(p) = self.pyramids.iter_mut().find(|p| p.source == uid && p.sizes == sizes) {
            let fresh = p.version == source.version;
            if !fresh {
                p.drawn = clock;
            }
            (p.version, p.used) = (source.version, clock);
            return (p.views.clone(), fresh);
        }
        let make = |size: &(u32, u32)| make_texture(g, *size, 1, FORMAT, true).create_view(&Default::default());
        let views: Vec<_> = sizes.iter().map(make).collect();
        self.pyramids.push(Pyramid {
            source: uid,
            sizes: sizes.to_vec(),
            version: source.version,
            views: views.clone(),
            drawn: clock,
            used: clock,
        });
        (views, false)
    }

    /// A texture of at least `size` for this paint alone, with its real size.
    pub fn scratch(
        &mut self,
        g: &Gpu,
        pipeline: &QuadPipeline,
        size: (u32, u32),
    ) -> (gpu::TextureView, Bind, (u32, u32)) {
        // In steps, for what grows by a pixel a frame.
        let max = g.max_texture();
        let step = |v: u32| v.next_multiple_of(64).min(max);
        let size = (step(size.0), step(size.1));
        let clock = self.clock;
        let at = self.scratch.iter().position(|s| s.size == size && s.used != clock).unwrap_or_else(|| {
            let view = make_texture(g, size, 1, FORMAT, true).create_view(&Default::default());
            let bind = self.level_bind(g, pipeline, &view);
            self.scratch.push(Scratch { size, view, bind, used: 0 });
            self.scratch.len() - 1
        });
        let s = &mut self.scratch[at];
        s.used = clock;
        (s.view.clone(), s.bind.clone(), size)
    }

    /// Has all textures that lists are drawn into drawn again.
    pub fn forget_drawn(&mut self) {
        self.drawn.clear();
        self.pyramids.clear();
    }

    /// The key of a texture as this paint defines it. `own` is one with a size of its own.
    pub fn defined(&mut self, id: TextureId, own: bool) -> (TextureId, Density) {
        let (now, before) = if own { (0, self.scale.to_bits()) } else { (self.scale.to_bits(), 0) };
        self.drawn.remove(&(id, before));
        (id, now)
    }

    /// Whether the texture holds this content already. External textures in it can have gone on without the list.
    pub fn fresh(&mut self, g: &Gpu, id: (TextureId, Density), size: (u32, u32), def: &TextureDef) -> bool {
        let clock = self.clock;
        let Some(d) = self.drawn.get_mut(&id) else { return false };
        d.image.used = clock;
        if d.expired || d.image.size != size || d.revision != contents(def) || d.mipmap != def.mipmap {
            return false;
        }
        d.within.stays = stays(def);
        d.within.frozen = d.within.stays.is_some();
        if d.within.frozen || d.within.asked.is_empty() {
            return true;
        }
        let asked = std::mem::take(&mut d.within.asked);
        let fresh = asked.iter().all(|(e, look)| self.take_up(g, *e).is_ok() && self.external_look(*e) == *look);
        if let Some(d) = self.drawn.get_mut(&id) {
            d.within.asked = asked;
        }
        fresh
    }

    /// Whether there is a texture that stays as it is, with what nothing could draw again. Windows of other scales have the
    /// same, which is the last that was drawn.
    pub fn stays(&mut self, def: &TextureDef) -> bool {
        let Some(list) = stays(def) else { return false };
        let has = |d: &Drawn| !d.expired && !d.within.asked.is_empty() && d.revision == contents(def);
        let key = (def.id, if def.size.is_some() { 0 } else { self.scale.to_bits() });
        if !self.drawn.get(&key).is_some_and(|d| has(d) && d.within.frozen) {
            let all = self.drawn.iter().filter(|((id, _), d)| *id == def.id && has(d));
            let last = all.max_by_key(|(_, d)| (d.drawn, d.order)).map(|(key, _)| *key);
            let Some(d) = last.and_then(|last| self.drawn.remove(&last)) else { return false };
            self.drawn.retain(|(id, _), _| *id != def.id);
            self.drawn.insert(key, d);
        }
        let Some(d) = self.drawn.get_mut(&key) else { return false };
        d.image.used = self.clock;
        (d.within.frozen, d.within.stays) = (true, Some(list));
        true
    }

    /// The external textures that were asked for since the last call, or `before` again.
    pub fn take_asked(&mut self, before: Vec<u64>) -> Vec<u64> {
        std::mem::replace(&mut self.asked, before)
    }

    /// What was asked for while a texture was drawn, and what of it is left to see.
    pub fn note_within(&mut self, id: (TextureId, Density), def: &TextureDef, asked: Vec<u64>, shows: Vec<u64>) {
        let asked = asked.into_iter().map(|e| (e, self.external_look(e))).collect();
        if let Some(d) = self.drawn.get_mut(&id) {
            d.within = Within { asked, shows, frozen: false, stays: stays(def) };
        }
    }

    /// The passes of this paint won't be submitted: what they drew must be drawn again.
    pub fn spoil(&mut self) {
        let clock = self.clock;
        for d in self.drawn.values_mut().filter(|d| d.drawn == clock) {
            d.expired = true;
            d.held = None;
        }
        self.whole.retain(|_, w| w.drawn != clock);
        self.pyramids.retain(|p| p.drawn != clock);
        self.scratch.iter_mut().for_each(|s| s.used = s.used.min(clock - 1));
    }

    /// The next paint has to draw the texture again, though its content stays.
    pub fn expire(&mut self, id: (TextureId, Density)) {
        if let Some(d) = self.drawn.get_mut(&id) {
            d.expired = true;
        }
    }

    pub fn forget(&mut self, id: (TextureId, Density)) {
        self.drawn.remove(&id);
    }

    /// A texture to draw into: the views of its levels, the largest first, and where the first one differs from what
    /// `marks` stand for. `None` where nothing does.
    pub fn target(
        &mut self,
        g: &Gpu,
        id: (TextureId, Density),
        size: (u32, u32),
        def: &TextureDef,
        marks: &mut Marks,
    ) -> Option<(Vec<gpu::TextureView>, Region)> {
        let (revision, mipmap) = (contents(def), def.mipmap);
        let of = (revision == TextureDef::ONCE).then(|| Rc::downgrade(&def.list));
        self.targets += 1;
        let order = self.targets;
        if of.is_some() && !self.drawn.contains_key(&id) {
            // The one that was drawn first: a list like the last one asks for them in the same order.
            if self.spares.clock != self.clock {
                let mut spares: Vec<_> = self.drawn.iter().filter(|(_, d)| d.is_spare()).collect();
                spares.sort_unstable_by_key(|(_, d)| std::cmp::Reverse(d.order));
                self.spares = Spares { clock: self.clock, all: HashMap::new() };
                for (key, d) in spares {
                    self.spares.all.entry((key.1, d.image.size, d.mipmap)).or_default().push(*key);
                }
            }
            let spares = self.spares.all.get_mut(&(id.1, size, mipmap));
            // Some may have gone since.
            let spare = spares.and_then(|all| {
                std::iter::from_fn(|| all.pop()).find(|key| self.drawn.get(key).is_some_and(Drawn::is_spare))
            });
            if let Some(mut d) = spare.and_then(|key| self.drawn.remove(&key)) {
                d.image.used = self.clock;
                self.drawn.insert(id, d);
            }
        }
        let mut region = Region::whole(size);
        if let Some(d) = self.drawn.get_mut(&id)
            && d.image.size == size
            && d.mipmap == mipmap
        {
            (d.revision, d.expired) = (revision, false);
            (d.of, d.order) = (of, order);
            let valid = d.held.is_some();
            let changed = d.held.get_or_insert_default().update(marks);
            if valid {
                region = changed.fit(size);
            }
            if region.is_empty() {
                return None;
            }
            d.drawn = self.clock;
            d.image.version += 1;
        } else {
            let levels = if mipmap { level_count(size) } else { 1 };
            let texture = make_texture(g, size, levels, FORMAT, true);
            let image = self.image(texture, size, levels);
            #[cfg(test)]
            {
                self.targets_made += 1;
            }
            let mut held = Held::default();
            held.update(marks);
            let (drawn, held, within) = (self.clock, Some(held), Within::default());
            self.drawn.insert(id, Drawn { image, revision, expired: false, mipmap, drawn, held, of, order, within });
        }
        let image = &self.drawn[&id].image;
        let view = |level| {
            image.texture.create_view(&gpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        // The one that is there is of the only level.
        let views = if image.levels == 1 { vec![image.view.clone()] } else { (0..image.levels).map(view).collect() };
        Some((views, region))
    }

    /// A bind of one level, to draw the next from.
    pub fn level_bind(&mut self, g: &Gpu, pipeline: &QuadPipeline, view: &gpu::TextureView) -> Bind {
        let sampler = &self.samplers[0].1;
        self.next_uid += 1;
        Bind {
            key: (self.next_uid, Sampling::default()),
            look: 0,
            group: pipeline.image_bind(g, [view, &self.blank_view], sampler),
            size: (view.texture().width(), view.texture().height()),
            planes: None,
        }
    }

    /// Its index. 0 is the default one.
    fn sampler(&mut self, g: &Gpu, sampling: Sampling) -> usize {
        self.samplers.iter().position(|(k, _)| *k == sampling).unwrap_or_else(|| {
            self.samplers.push((sampling, make_sampler(g, sampling)));
            self.samplers.len() - 1
        })
    }
}

fn note(all: &mut Vec<u64>, id: u64) {
    if !all.contains(&id) {
        all.push(id);
    }
}

/// The list of a texture that is to stay as it is.
fn stays(def: &TextureDef) -> Option<Weak<DisplayList>> {
    (def.revision & TextureDef::FROZEN != 0).then(|| Rc::downgrade(&def.list))
}

/// Its revision, but for whether it goes along with what is in it.
fn contents(def: &TextureDef) -> u64 {
    def.revision & !TextureDef::FROZEN
}

fn check(g: &Gpu, px: &Pixels) -> Result<(), String> {
    let (w, h, max) = (px.width, px.height, g.max_texture());
    if w > max || h > max {
        return Err(format!("an image of {w}x{h} is over this GPU's {max} pixels"));
    }
    if px.rgba.len() != w as usize * h as usize * 4 {
        return Err(format!("an image of {w}x{h} has {} bytes", px.rgba.len()));
    }
    Ok(())
}

impl Image {
    fn bind(
        &mut self,
        g: &Gpu,
        pipeline: &QuadPipeline,
        sampling: Sampling,
        sampler: &gpu::Sampler,
        blank: &gpu::TextureView,
    ) -> Bind {
        let key = (self.uid, sampling);
        let planes = self.chroma.as_ref().map(|c| c.1);
        if let Some((_, group)) = self.binds.iter().find(|(k, _)| *k == sampling) {
            return Bind { key, look: 0, group: group.clone(), size: self.size, planes };
        }
        let chroma = self.chroma.as_ref().map_or(blank, |c| &c.0);
        let group = pipeline.image_bind(g, [&self.view, chroma], sampler);
        self.binds.push((sampling, group.clone()));
        Bind { key, look: 0, group, size: self.size, planes }
    }
}

pub(crate) fn level_count((w, h): (u32, u32)) -> u32 {
    w.max(h).max(1).ilog2() + 1
}

fn make_texture(
    g: &Gpu,
    (width, height): (u32, u32),
    levels: u32,
    format: gpu::TextureFormat,
    target: bool,
) -> gpu::Texture {
    let mut usage = gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST;
    if target {
        usage |= gpu::TextureUsages::RENDER_ATTACHMENT;
    }
    g.device.create_texture(&gpu::TextureDescriptor {
        label: Some("dux image"),
        size: gpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn make_sampler(g: &Gpu, s: Sampling) -> gpu::Sampler {
    let wrap = |w| match w {
        Wrap::Clamp => gpu::AddressMode::ClampToEdge,
        Wrap::Repeat => gpu::AddressMode::Repeat,
        Wrap::Mirror => gpu::AddressMode::MirrorRepeat,
    };
    let filter = if s.smooth { gpu::FilterMode::Linear } else { gpu::FilterMode::Nearest };
    g.device.create_sampler(&gpu::SamplerDescriptor {
        label: Some("dux image"),
        address_mode_u: wrap(s.wrap_x),
        address_mode_v: wrap(s.wrap_y),
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: if s.mipmap && s.smooth {
            gpu::MipmapFilterMode::Linear
        } else {
            gpu::MipmapFilterMode::Nearest
        },
        lod_max_clamp: if s.mipmap { 32.0 } else { 0.0 },
        ..Default::default()
    })
}

fn write_level(g: &Gpu, texture: &gpu::Texture, level: u32, (w, h): (u32, u32), data: &[u8]) {
    write_region(g, texture, level, (0, 0), (w, h), 4, data);
}

pub(crate) fn write_region(
    g: &Gpu,
    texture: &gpu::Texture,
    level: u32,
    (x, y): (u32, u32),
    (w, h): (u32, u32),
    bytes: u32,
    data: &[u8],
) {
    write_rows(g, texture, level, (x, y), (w, h), w * bytes, data);
}

/// As [`write_region`], from rows that begin `apart` bytes after another.
pub(crate) fn write_rows(
    g: &Gpu,
    texture: &gpu::Texture,
    level: u32,
    (x, y): (u32, u32),
    (w, h): (u32, u32),
    apart: u32,
    data: &[u8],
) {
    if w == 0 || h == 0 {
        return;
    }
    g.wrote.set(true);
    g.queue.write_texture(
        gpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: gpu::Origin3d { x, y, z: 0 },
            aspect: gpu::TextureAspect::All,
        },
        data,
        gpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(apart), rows_per_image: Some(h) },
        gpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}

/// The next mipmap level: each texel is the mean of the up to four it covers.
fn halve(data: &[u8], (w, h): (u32, u32)) -> (Buffer, (u32, u32)) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Buffer::zeroed(nw as usize * nh as usize * 4);
    let mut to = 0;
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = (x * 2, y * 2);
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            for c in 0..4 {
                let at = |x: u32, y: u32| u32::from(data[(y as usize * w as usize + x as usize) * 4 + c]);
                out[to] = ((at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1) + 2) / 4) as u8;
                to += 1;
            }
        }
    }
    (out, (nw, nh))
}
