//! Surfaces, and what a commit of one leaves it with.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use rune_wayland::__bindings::all::{
    wl_compositor, wl_output, wl_region, wl_surface, wp_fractional_scale_manager_v1, wp_fractional_scale_v1,
    wp_viewport, wp_viewporter,
};

use super::dmabuf::{Fence, WAITING};
use super::objects::Object;
use super::region::{Region, around, near};
use super::shm::{Change, Contents, Copies};
use super::xdg::Role;
use super::{Call, Deadline, Done, Fault, Server, fresh, limits, time};
use crate::window::{Area, Content, Frame, GpuFrame, Key, Memory, WindowEvent};

/// Copies nobody shows any more are for the next frame, which soon comes of a worker that animates.
const SPARES_LAST: Duration = Duration::from_secs(1);

pub struct Surface {
    pub id: u32,
    version: u32,
    /// The user interface knows it.
    pub told: bool,
    /// What it was last told of it has a picture.
    pub shows: bool,
    pub role: Option<Role>,
    /// The output it is on.
    pub output: Option<u32>,
    /// Its window is mapped, so it is on an output if there is one.
    pub is_out: bool,
    /// The screen the shell has it on, which the worker can hear of later.
    pub screen: Option<String>,
    viewport: bool,
    fractional: Option<u32>,
    /// In 120ths, as it is sent.
    preferred: u32,

    pending: Pending,
    /// The number of the last commit.
    commit: u64,
    /// The last commit left it with a buffer.
    pub attached: bool,
    buffer_size: (i32, i32),
    scale: i32,
    destination: Option<(i32, i32)>,
    input: Option<Arc<[Area]>>,
    /// That wait to be answered, by the commit they came with.
    callbacks: VecDeque<(u64, u32)>,

    pub waiting: VecDeque<Waiting>,
    /// What there is to show, which can be older than the last commit.
    state: State,
    picture: Option<Picture>,
    pub copies: Copies,
    /// The shell showed a frame since it last copied contents.
    pub seen: bool,
}

/// What changes with the next commit.
struct Pending {
    /// `Some(None)` takes the one there is away.
    buffer: Option<Option<Key>>,
    /// In pixels of the buffer, unless it is all.
    damage: Option<Area>,
    damage_all: bool,
    callbacks: Vec<u32>,
    input: Option<Option<Arc<[Area]>>>,
    scale: i32,
    destination: Option<Option<(i32, i32)>>,
}

impl Default for Pending {
    fn default() -> Self {
        Self {
            buffer: None,
            damage: None,
            damage_all: false,
            callbacks: Vec::new(),
            input: None,
            scale: 1,
            destination: None,
        }
    }
}

/// What belongs to one commit, besides its picture.
#[derive(Clone, Default)]
struct State {
    commit: u64,
    size: (i32, i32),
    input: Option<Arc<[Area]>>,
}

pub struct Picture {
    serial: u64,
    memory: PictureMemory,
}

enum PictureMemory {
    /// The newest of the copies, with what changed since the last time it was told. `None` for all.
    Copied(Option<Option<Area>>),
    Gpu(Arc<GpuFrame>),
}

impl Picture {
    pub fn gpu(frame: Arc<GpuFrame>) -> Self {
        Self { serial: fresh(), memory: PictureMemory::Gpu(frame) }
    }
}

/// A commit whose picture the GPU still draws.
pub struct Waiting {
    state: State,
    picture: Picture,
    pub fences: Vec<Fence>,
}

impl Surface {
    pub fn has_picture(&self) -> bool {
        self.picture.is_some()
    }

    /// Shows a commit of the GPU from now on.
    pub fn finish(&mut self, waiting: Waiting) {
        self.copies.clear();
        self.state = waiting.state;
        self.picture = Some(waiting.picture);
    }
}

/// In 120ths, as a fractional scale travels.
pub fn preferred(scale: f64) -> u32 {
    let scale = if scale.is_finite() { scale.clamp(0.5, 8.0) } else { 1.0 };
    (scale * 120.0).round() as u32
}

impl Server {
    pub(super) fn compositor(&mut self, call: &mut Call) -> Done {
        match call.opcode {
            wl_compositor::REQ_CREATE_SURFACE_OPCODE => {
                if self.surfaces.len() >= limits::SURFACES {
                    return Err(Fault::Limit("too many surfaces"));
                }
                let (key, id) = (Key(fresh()), call.uint()?);
                self.create(id, Object::Surface(key), call.version)?;
                let surface = Surface {
                    id,
                    version: call.version,
                    told: false,
                    shows: false,
                    role: None,
                    output: None,
                    is_out: false,
                    screen: None,
                    viewport: false,
                    fractional: None,
                    preferred: self.scale,
                    pending: Pending::default(),
                    commit: 0,
                    attached: false,
                    buffer_size: (0, 0),
                    scale: 1,
                    destination: None,
                    input: None,
                    callbacks: VecDeque::new(),
                    waiting: VecDeque::new(),
                    state: State::default(),
                    picture: None,
                    copies: Copies::default(),
                    seen: false,
                };
                self.surfaces.insert(key, surface);
                self.send_scale(key);
            }
            wl_compositor::REQ_CREATE_REGION_OPCODE => {
                if self.regions.len() >= limits::REGIONS {
                    return Err(Fault::Limit("too many regions"));
                }
                let key = Key(fresh());
                self.create(call.uint()?, Object::Region(key), call.version)?;
                self.regions.insert(key, Region::default());
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn region(&mut self, key: Key, call: &mut Call) -> Done {
        if call.opcode == wl_region::REQ_DESTROY_OPCODE {
            self.regions.remove(&key);
            return Ok(());
        }
        let area = near(call.int()?, call.int()?, call.int()?, call.int()?);
        let Some((region, area)) = self.regions.get_mut(&key).zip(area) else { return Ok(()) };
        if call.opcode == wl_region::REQ_ADD_OPCODE {
            region.add(area)
        } else {
            region.subtract(area)
        }
        if region.is_too_complex() {
            return Err(Fault::Limit("region too complex"));
        }
        Ok(())
    }

    pub(super) fn surface(&mut self, key: Key, call: &mut Call) -> Done {
        let Some(surface) = self.surfaces.get_mut(&key) else { return Ok(()) };
        let pending = &mut surface.pending;
        match call.opcode {
            wl_surface::REQ_DESTROY_OPCODE => self.surface_gone(key),
            wl_surface::REQ_ATTACH_OPCODE => {
                pending.buffer = Some(match call.object(&self.objects)? {
                    Some(Object::Buffer(buffer)) => Some(buffer),
                    _ => None,
                });
            }
            wl_surface::REQ_DAMAGE_OPCODE => {
                let (_, _, width, height) = (call.int()?, call.int()?, call.int()?, call.int()?);
                pending.damage_all |= width > 0 && height > 0;
            }
            wl_surface::REQ_DAMAGE_BUFFER_OPCODE => {
                if let Some(area) = near(call.int()?, call.int()?, call.int()?, call.int()?) {
                    pending.damage = Some(pending.damage.map_or(area, |damage| around(damage, area)));
                }
            }
            wl_surface::REQ_FRAME_OPCODE => {
                if pending.callbacks.len() >= limits::FRAME_CALLBACKS {
                    return Err(Fault::Limit("too many frame callbacks"));
                }
                let id = call.uint()?;
                pending.callbacks.push(id);
                self.create(id, Object::Callback, 1)?;
            }
            wl_surface::REQ_SET_INPUT_REGION_OPCODE => {
                pending.input = Some(match call.object(&self.objects)? {
                    Some(Object::Region(region)) => self.regions.get(&region).map(|region| region.areas().into()),
                    _ => None,
                });
            }
            wl_surface::REQ_COMMIT_OPCODE => self.commit(key)?,
            wl_surface::REQ_SET_BUFFER_TRANSFORM_OPCODE => {
                if call.int()? != u32::from(wl_output::Transform::Normal) as i32 {
                    return call.wrong(wl_surface::Error::InvalidTransform, "buffer transforms are not supported");
                }
            }
            wl_surface::REQ_SET_BUFFER_SCALE_OPCODE => {
                let scale = call.int()?;
                if !(1..=8).contains(&scale) {
                    return call.wrong(wl_surface::Error::InvalidScale, "invalid buffer scale");
                }
                pending.scale = scale;
            }
            _ => {}
        }
        Ok(())
    }

    fn surface_gone(&mut self, key: Key) {
        if let Some(surface) = self.surfaces.get_mut(&key) {
            // All of it goes with the surface.
            surface.shows = false;
            if let Some(role) = surface.role {
                self.window_gone(role);
            }
        }
        // While it still has its number: a key that is down would repeat for ever in a worker that hears nothing.
        if self.seat.pointer == Some(key) {
            self.pointer_left();
        }
        if self.seat.focus == Some(key) {
            self.keyboard_left();
        }
        let Some(surface) = self.surfaces.remove(&key) else { return };
        for id in surface.callbacks.iter().map(|(_, id)| *id).chain(surface.pending.callbacks) {
            self.forget(id);
        }
        if surface.told {
            self.say(WindowEvent::SurfaceGone { surface: key });
        }
    }

    fn commit(&mut self, key: Key) -> Done {
        self.count_frame()?;
        let attached = self.surfaces.get(&key).and_then(|surface| surface.pending.buffer).flatten();
        self.before_commit(key, attached.is_some_and(|buffer| self.buffers.contains_key(&buffer)))?;
        let live = self.is_live(key);
        let Some(surface) = self.surfaces.get_mut(&key) else { return Ok(()) };
        let scale = surface.pending.scale;
        let pending = std::mem::replace(&mut surface.pending, Pending { scale, ..Pending::default() });
        surface.commit += 1;
        let commit = surface.commit;
        let requested = !pending.callbacks.is_empty();
        surface.callbacks.extend(pending.callbacks.into_iter().map(|id| (commit, id)));

        let mut changed = std::mem::replace(&mut surface.scale, scale) != scale;
        if let Some(destination) = pending.destination {
            changed |= std::mem::replace(&mut surface.destination, destination) != destination;
        }
        if let Some(input) = pending.input {
            changed |= surface.input != input;
            surface.input = input;
        }
        let mut drawing = None;
        if let Some(buffer) = pending.buffer {
            changed = true;
            // One that was destroyed since is none.
            let buffer = buffer.and_then(|buffer| Some((buffer, self.buffers.get(&buffer)?.contents.clone())));
            surface.attached = buffer.is_some();
            surface.buffer_size = buffer.as_ref().map_or((0, 0), |(_, contents)| contents.size());
            match buffer {
                Some((buffer, Contents::Shared(shared))) => {
                    if live {
                        // What changed since a picture that wasn't shown says nothing of the one that was.
                        let known = surface.waiting.is_empty() && !pending.damage_all;
                        let damage = known.then_some(pending.damage);
                        let change = self.copy(key, &shared, damage)?;
                        self.picture_changed(key, change);
                    }
                    // The copy is the shell's, so the worker can have its buffer back right away.
                    self.release(buffer);
                }
                Some((buffer, Contents::Gpu(contents))) if live => {
                    drawing = Some(self.use_gpu_buffer(buffer, &contents)?);
                }
                Some((buffer, Contents::Gpu(_))) if !self.uses.is_used(buffer) => self.release(buffer),
                Some(_) => {}
                None => self.clear(key),
            }
        }

        self.answer_old_frames(key);
        let Some(surface) = self.surfaces.get_mut(&key) else { return Ok(()) };
        let (width, height) = surface.buffer_size;
        let own = ((width + scale - 1) / scale, (height + scale - 1) / scale);
        let size = if surface.attached { surface.destination.unwrap_or(own) } else { (0, 0) };
        let state = State { commit, size, input: surface.input.clone() };
        match (drawing, surface.waiting.back_mut()) {
            (Some((picture, fences)), _) => {
                let drawn = fences.is_empty();
                let waiting = Waiting { state, picture, fences };
                if drawn {
                    surface.waiting.clear();
                    surface.finish(waiting);
                } else {
                    surface.waiting.push_back(waiting);
                    if surface.waiting.len() > WAITING {
                        // Not the oldest, which is done first.
                        surface.waiting.remove(WAITING - 1);
                    }
                    return self.after_commit(key);
                }
            }
            // It is shown with the picture it is for.
            (None, Some(last)) => {
                last.state = state;
                return self.after_commit(key);
            }
            (None, None) => surface.state = state,
        }
        self.after_commit(key)?;
        if changed || requested { self.show(key) } else { Ok(()) }
    }

    /// Nothing of a surface is to be shown.
    pub(super) fn clear(&mut self, key: Key) {
        if let Some(surface) = self.surfaces.get_mut(&key) {
            surface.picture = None;
            surface.copies.clear();
            surface.waiting.clear();
        }
    }

    /// Nothing of a surface is to be shown, and the user interface lets go of what it has of it.
    pub(super) fn empty(&mut self, key: Key) {
        self.clear(key);
        if let Some(surface) = self.surfaces.get_mut(&key).filter(|surface| surface.shows) {
            surface.state.size = (0, 0);
            self.tell_content(key);
        }
        self.leave(key);
    }

    fn picture_changed(&mut self, key: Key, change: Change) {
        let Some(surface) = self.surfaces.get_mut(&key) else { return };
        // They are older than this one.
        surface.waiting.clear();
        if let Change::Some(_, damage) = change {
            // Of one that wasn't told yet all is new.
            let damage = match surface.picture.take().map(|picture| picture.memory) {
                Some(PictureMemory::Copied(Some(before))) => {
                    damage.map(|area| Some(before.map_or(area, |before| around(before, area))))
                }
                _ => None,
            };
            surface.picture = Some(Picture { serial: fresh(), memory: PictureMemory::Copied(damage) });
        }
    }

    pub(super) fn tell_content(&mut self, key: Key) {
        let Some(surface) = self.surfaces.get_mut(&key) else { return };
        let frame = surface.picture.as_mut().and_then(|Picture { serial, memory }| {
            let (size, format, memory) = match memory {
                PictureMemory::Copied(damage) => {
                    let (size, bytes) = (surface.copies.size, surface.copies.newest()?);
                    // Nothing of what was told once comes again.
                    let damage = damage.replace(None).map(|area| area.into_iter().collect());
                    ((size.0 as u32, size.1 as u32), surface.copies.format, Memory::Pixels { bytes, damage })
                }
                PictureMemory::Gpu(frame) => (frame.buffer.size, frame.buffer.format, Memory::Gpu(frame.clone())),
            };
            Some(Frame { serial: *serial, size, format, memory })
        });
        surface.shows = frame.is_some();
        let State { commit, size, input } = surface.state.clone();
        let (width, height) = frame.as_ref().map_or((0, 0), |frame| frame.size);
        let asked = surface.callbacks.front().is_some_and(|(with, _)| *with <= commit);
        let copied = surface.copies.newest().is_some();
        let content = Content {
            commit,
            size,
            source: [0.0, 0.0, width.into(), height.into()],
            input,
            wants_presented: asked || (copied && !surface.seen),
            frame,
        };
        self.say(WindowEvent::Content { surface: key, content });
    }

    pub(super) fn frames_done(&mut self, key: Key, commit: u64) {
        let Some(surface) = self.surfaces.get_mut(&key) else { return };
        surface.seen = true;
        let time = time();
        let count = surface.callbacks.partition_point(|(with, _)| *with <= commit);
        for (_, id) in surface.callbacks.drain(..count).collect::<Vec<_>>() {
            self.call_back(id, time);
        }
    }

    /// A surface that isn't showing gets new sizes too, and is drawn for each. The oldest don't wait for it to show.
    fn answer_old_frames(&mut self, key: Key) {
        let Some(surface) = self.surfaces.get_mut(&key) else { return };
        let over = surface.callbacks.len().saturating_sub(limits::FRAME_CALLBACKS);
        for (_, id) in surface.callbacks.drain(..over).collect::<Vec<_>>() {
            self.call_back(id, time());
        }
    }

    pub(super) fn keep_spares_for_now(&mut self) {
        self.set_deadline(Deadline::Spares, Some(SPARES_LAST));
    }

    pub(super) fn drop_spares(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.copies.drop_spares();
        }
    }

    pub(super) fn viewporter(&mut self, call: &mut Call) -> Done {
        if call.opcode != wp_viewporter::REQ_GET_VIEWPORT_OPCODE {
            return Ok(());
        }
        let (id, key) = (call.uint()?, call.surface(&self.objects)?);
        let Some(surface) = self.surfaces.get_mut(&key) else { return Ok(()) };
        if std::mem::replace(&mut surface.viewport, true) {
            return call.wrong(wp_viewporter::Error::ViewportExists, "the surface already has a viewport");
        }
        self.create(id, Object::Viewport(key), call.version)
    }

    pub(super) fn viewport(&mut self, key: Key, call: &mut Call) -> Done {
        let surface = self.surfaces.get_mut(&key);
        match call.opcode {
            wp_viewport::REQ_SET_SOURCE_OPCODE => {
                // Only to take it back: what is cut off here the worker needn't draw.
                let unset = -256;
                for _ in 0..4 {
                    if call.int()? != unset {
                        return call.wrong(wp_viewport::Error::BadValue, "source rectangles are not supported");
                    }
                }
            }
            wp_viewport::REQ_SET_DESTINATION_OPCODE => {
                let Some(surface) = surface else {
                    return call.wrong(wp_viewport::Error::NoSurface, "the surface is gone");
                };
                let size = (call.int()?, call.int()?);
                let axis = 1..=limits::BUFFER_AXIS;
                surface.pending.destination = Some(if size == (-1, -1) {
                    None
                } else if axis.contains(&size.0) && axis.contains(&size.1) {
                    Some(size)
                } else {
                    return call.wrong(wp_viewport::Error::BadValue, "invalid destination size");
                });
            }
            _ => {
                if let Some(surface) = surface {
                    surface.viewport = false;
                    surface.pending.destination = Some(None);
                }
            }
        }
        Ok(())
    }

    pub(super) fn scales(&mut self, call: &mut Call) -> Done {
        if call.opcode != wp_fractional_scale_manager_v1::REQ_GET_FRACTIONAL_SCALE_OPCODE {
            return Ok(());
        }
        let (id, key) = (call.uint()?, call.surface(&self.objects)?);
        self.create(id, Object::Scale(key), call.version)?;
        let Some(surface) = self.surfaces.get_mut(&key) else { return Ok(()) };
        if surface.fractional.replace(id).is_some() {
            let code = wp_fractional_scale_manager_v1::Error::FractionalScaleExists;
            return call.wrong(code, "the surface already has a fractional scale object");
        }
        self.send_scale(key);
        Ok(())
    }

    pub(super) fn scale_gone(&mut self, key: Key) {
        if let Some(surface) = self.surfaces.get_mut(&key) {
            surface.fractional = None;
        }
    }

    pub(super) fn set_scale(&mut self, key: Key, scale: f64) {
        let scale = preferred(scale);
        if let Some(surface) = self.surfaces.get_mut(&key)
            && surface.preferred != scale
        {
            surface.preferred = scale;
            self.send_scale(key);
        }
    }

    fn send_scale(&mut self, key: Key) {
        let Some(surface) = self.surfaces.get(&key) else { return };
        if let Some(id) = surface.fractional {
            let event = self.out.event(id, wp_fractional_scale_v1::EVT_PREFERRED_SCALE_OPCODE);
            event.uint(surface.preferred).done();
        }
        if surface.version >= wl_surface::EVT_PREFERRED_BUFFER_SCALE_SINCE {
            let event = self.out.event(surface.id, wl_surface::EVT_PREFERRED_BUFFER_SCALE_OPCODE);
            event.uint(surface.preferred.div_ceil(120)).done();
        }
    }
}
