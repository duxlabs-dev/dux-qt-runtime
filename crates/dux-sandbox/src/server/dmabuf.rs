//! Pictures in the GPU's memory, which are shown once the GPU has drawn them.

use std::collections::BTreeMap;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use rune_wayland::__bindings::all::{zwp_linux_buffer_params_v1, zwp_linux_dmabuf_feedback_v1, zwp_linux_dmabuf_v1};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{SeekFrom, seek};

use super::objects::{Entry, Object};
use super::shm::{ARGB, Buffer, Contents, XRGB, is_size_allowed};
use super::surface::{Picture, Waiting};
use super::{Call, Done, Fault, Server, fence, fresh, sealed};
use crate::reactor::{self, Interest, Listener, Watched};
use crate::window::{Gpu, GpuBuffer, GpuFrame, Key, Lease, Plane};

/// Those with one plane of pixels, 8 bits for each color.
const FORMATS: [u32; 4] = [ARGB, XRGB, u32::from_le_bytes(*b"AB24"), u32::from_le_bytes(*b"XB24")];
/// What a driver lays out itself without saying how. The shell's renderer doesn't take it.
const IMPLICIT: u64 = 0x00ff_ffff_ffff_ffff;
/// An accepted format has one plane of pixels. A driver's modifier can add planes of its own, for how they are
/// compressed.
const PLANES: usize = 4;
/// Formats that are told in one message, which has to stay short enough.
const TOLD: usize = 1024;
const TABLE: usize = 4096;
/// Commits of a surface that wait for the GPU.
pub const WAITING: usize = 3;

/// What workers may draw with.
pub struct Formats {
    list: Vec<(u32, u64)>,
    table: Rc<OwnedFd>,
    size: u32,
    device: u64,
}

impl Formats {
    pub fn new(gpu: &Gpu) -> Option<Self> {
        let accepted = |(format, modifier): &&(u32, u64)| FORMATS.contains(format) && *modifier != IMPLICIT;
        let list: Vec<_> = gpu.formats.iter().filter(accepted).copied().take(TABLE).collect();
        let entry = |(format, modifier): &(u32, u64)| {
            [format.to_ne_bytes(), [0; 4]].into_iter().flatten().chain(modifier.to_ne_bytes()).collect::<Vec<u8>>()
        };
        let bytes: Vec<u8> = list.iter().flat_map(entry).collect();
        if bytes.is_empty() {
            return None;
        }
        let table = Rc::new(sealed("formats", &bytes)?);
        Some(Self { list, table, size: bytes.len() as u32, device: gpu.device })
    }
}

/// A buffer that isn't made yet.
#[derive(Default)]
pub struct Params {
    planes: [Option<(Plane, Lease)>; PLANES],
    modifier: Option<u64>,
    used: bool,
}

/// The uses of buffers that are over, told by whichever thread had the last.
pub struct Uses {
    pub listener: Listener,
    ended: Arc<Mutex<Vec<Key>>>,
    /// How many uses each buffer has.
    count: BTreeMap<Key, usize>,
}

impl Uses {
    pub fn new(listener: Listener) -> Self {
        Self { listener, ended: Arc::default(), count: BTreeMap::new() }
    }

    fn begin(&mut self, buffer: Key) -> Lease {
        *self.count.entry(buffer).or_default() += 1;
        let (ended, teller) = (self.ended.clone(), self.listener.teller());
        Lease::new(move || {
            ended.lock().unwrap_or_else(PoisonError::into_inner).push(buffer);
            teller.tell();
        })
    }

    pub fn is_used(&self, buffer: Key) -> bool {
        self.count.contains_key(&buffer)
    }

    /// Buffers that have none any more.
    fn over(&mut self) -> Vec<Key> {
        self.listener.heard();
        let mut ended = std::mem::take(&mut *self.ended.lock().unwrap_or_else(PoisonError::into_inner));
        ended.retain(|buffer| {
            let count = self.count.get_mut(buffer).map_or(0, |count| {
                *count -= 1;
                *count
            });
            count == 0 && self.count.remove(buffer).is_some()
        });
        ended
    }
}

/// GPU work that a commit waits for.
pub struct Fence {
    pub file: Watched<OwnedFd>,
    _counted: Lease,
}

fn is_done(fence: &OwnedFd) -> bool {
    let mut files = [PollFd::new(fence, PollFlags::IN)];
    poll(&mut files, Some(&Timespec::default())).is_ok_and(|ready| ready > 0)
}

impl Server {
    /// Files that buffers in the GPU's memory hold open, also those that only the user interface has any more.
    pub(super) fn gpu_files(&mut self) -> usize {
        self.gpu_buffers.retain(|buffer| buffer.strong_count() > 0);
        self.gpu_buffers.iter().filter_map(Weak::upgrade).map(|buffer| buffer.planes.len()).sum()
    }

    pub(super) fn dmabuf_bound(&mut self, id: u32, version: u32) {
        // From version 4 on the formats come with the feedback. Before 3 there were no modifiers, and nothing is offered.
        let Some(formats) = self.formats.as_ref().filter(|_| version == 3) else { return };
        for (format, modifier) in &formats.list {
            let event = self.out.event(id, zwp_linux_dmabuf_v1::EVT_MODIFIER_OPCODE);
            event.uint(*format).uint((modifier >> 32) as u32).uint(*modifier as u32).done();
        }
    }

    pub(super) fn dmabuf(&mut self, call: &mut Call) -> Done {
        match call.opcode {
            zwp_linux_dmabuf_v1::REQ_CREATE_PARAMS_OPCODE => {
                let key = Key(fresh());
                self.create(call.uint()?, Object::Params(key), call.version)?;
                self.params.insert(key, Params::default());
            }
            zwp_linux_dmabuf_v1::REQ_GET_DEFAULT_FEEDBACK_OPCODE
            | zwp_linux_dmabuf_v1::REQ_GET_SURFACE_FEEDBACK_OPCODE => {
                let id = call.uint()?;
                self.create(id, Object::Feedback, call.version)?;
                self.send_feedback(id);
            }
            _ => {}
        }
        Ok(())
    }

    fn send_feedback(&mut self, id: u32) {
        use zwp_linux_dmabuf_feedback_v1 as feedback;

        let Some(formats) = &self.formats else { return };
        let device = formats.device.to_ne_bytes();
        let event = self.out.event(id, feedback::EVT_FORMAT_TABLE_OPCODE);
        event.file(formats.table.clone()).uint(formats.size).done();
        self.out.event(id, feedback::EVT_MAIN_DEVICE_OPCODE).array(&device).done();
        let places: Vec<u16> = (0..).take(formats.list.len()).collect();
        for places in places.chunks(TOLD) {
            self.out.event(id, feedback::EVT_TRANCHE_TARGET_DEVICE_OPCODE).array(&device).done();
            self.out.event(id, feedback::EVT_TRANCHE_FLAGS_OPCODE).uint(0).done();
            let places: Vec<u8> = places.iter().flat_map(|place| place.to_ne_bytes()).collect();
            self.out.event(id, feedback::EVT_TRANCHE_FORMATS_OPCODE).array(&places).done();
            self.out.event(id, feedback::EVT_TRANCHE_DONE_OPCODE).done();
        }
        self.out.event(id, feedback::EVT_DONE_OPCODE).done();
    }

    pub(super) fn params(&mut self, key: Key, call: &mut Call) -> Done {
        use zwp_linux_buffer_params_v1::Error;

        let Some(params) = self.params.get_mut(&key) else { return Ok(()) };
        match call.opcode {
            zwp_linux_buffer_params_v1::REQ_DESTROY_OPCODE => {
                self.params.remove(&key);
            }
            zwp_linux_buffer_params_v1::REQ_ADD_OPCODE => {
                let (file, index, offset, stride) = (call.file()?, call.uint()?, call.uint()?, call.uint()?);
                let modifier = u64::from(call.uint()?) << 32 | u64::from(call.uint()?);
                if params.used {
                    return call.wrong(Error::AlreadyUsed, "the params were already used");
                }
                let Some(place) = params.planes.get(index as usize) else {
                    return call.wrong(Error::PlaneIdx, "no such plane");
                };
                if place.is_some() {
                    return call.wrong(Error::PlaneSet, "the plane was already added");
                }
                if params.modifier.replace(modifier).is_some_and(|other| other != modifier) {
                    return call.wrong(Error::InvalidFormat, "planes differ in modifier");
                }
                let counted = self.take_file()?;
                let place = self.params.get_mut(&key).and_then(|params| params.planes.get_mut(index as usize));
                if let Some(place) = place {
                    *place = Some((Plane { file, offset, stride }, counted));
                }
            }
            zwp_linux_buffer_params_v1::REQ_CREATE_OPCODE => {
                let contents = self.build(key, call)?;
                if self.objects.is_full() {
                    return Err(Fault::Limit("too many protocol objects"));
                }
                let buffer = Key(fresh());
                let id = self.objects.add(Entry { object: Object::Buffer(buffer), version: 1 });
                self.buffers.insert(buffer, Buffer { id, contents });
                self.out.event(call.id, zwp_linux_buffer_params_v1::EVT_CREATED_OPCODE).uint(id).done();
            }
            zwp_linux_buffer_params_v1::REQ_CREATE_IMMED_OPCODE => {
                let (id, buffer) = (call.uint()?, Key(fresh()));
                let contents = self.build(key, call)?;
                self.create(id, Object::Buffer(buffer), 1)?;
                self.buffers.insert(buffer, Buffer { id, contents });
            }
            _ => {}
        }
        Ok(())
    }

    /// Checks what the worker says of its memory, as the renderer takes it for granted.
    fn build(&mut self, key: Key, call: &mut Call) -> Done<Contents> {
        use zwp_linux_buffer_params_v1::Error;

        let (width, height, format, flags) = (call.int()?, call.int()?, call.uint()?, call.uint()?);
        let params = self.params.get_mut(&key).filter(|params| !params.used);
        let Some(params) = params else { return call.wrong(Error::AlreadyUsed, "the params were already used") };
        params.used = true;
        let planes: Vec<_> = params.planes.iter_mut().map(Option::take).collect();
        let count = planes.iter().rposition(Option::is_some).map_or(0, |last| last + 1);
        let planes: Option<Vec<_>> = planes.into_iter().take(count).collect();
        let Some((planes, modifier)) = planes.zip(params.modifier) else {
            return call.wrong(Error::Incomplete, "a plane is missing");
        };
        if !is_size_allowed(width.into(), height.into()) {
            return call.wrong(Error::InvalidDimensions, "buffer size out of range");
        }
        if flags != 0 || !self.formats.as_ref().is_some_and(|formats| formats.list.contains(&(format, modifier))) {
            return call.wrong(Error::InvalidFormat, "format or flags not accepted");
        }
        let (width, height) = (width as u32, height as u32);
        for (at, (plane, _)) in planes.iter().enumerate() {
            // Its size is that of the memory: it can't change, and no other file gets as far.
            let size = if fence::is_dmabuf(&plane.file) { seek(&plane.file, SeekFrom::End(0)).unwrap_or(0) } else { 0 };
            let end = u64::from(plane.offset) + u64::from(plane.stride) * u64::from(height);
            let fits = match at {
                0 => u64::from(plane.stride) >= u64::from(width) * 4 && end <= size,
                // What a driver keeps in its own planes is its own to lay out, within their buffers.
                _ => u64::from(plane.offset) < size,
            };
            if !fits {
                return call.wrong(Error::OutOfBounds, "a plane does not fit its buffer");
            }
            // Without this nothing would tell when the GPU is done with it.
            if fence::export(&plane.file).is_err() {
                return call.wrong(Error::InvalidWlBuffer, "a plane whose work can't be waited for");
            }
        }
        let planes = planes.into_iter().map(|(plane, _)| plane).collect();
        let buffer = Arc::new(GpuBuffer { size: (width, height), format, modifier, planes });
        self.gpu_buffers.push(Arc::downgrade(&buffer));
        Ok(Contents::Gpu(buffer))
    }

    /// The picture of a commit, and what it has to wait for.
    pub(super) fn use_gpu_buffer(&mut self, key: Key, buffer: &Arc<GpuBuffer>) -> Done<(Picture, Vec<Fence>)> {
        let mut fences = Vec::new();
        for plane in &buffer.planes {
            let Ok(fence) = fence::export(&plane.file) else {
                return Err(Fault::Limit("the work on a buffer can't be waited for"));
            };
            if is_done(&fence) {
                continue;
            }
            let counted = self.take_file()?;
            let Ok(file) = self.scope.watch(fence, Interest::READ) else {
                return Err(Fault::Limit("the work on a buffer can't be waited for"));
            };
            fences.push(Fence { file, _counted: counted });
        }
        let frame = GpuFrame { buffer: buffer.clone(), lease: self.uses.begin(key) };
        Ok((Picture::gpu(Arc::new(frame)), fences))
    }

    /// The GPU is done with something a commit waits for.
    pub(super) fn drawn(&mut self, key: reactor::Key) -> Done {
        for (surface, target) in &mut self.surfaces {
            let has = |waiting: &Waiting| waiting.fences.iter().any(|fence| fence.file.key() == key);
            let Some(at) = target.waiting.iter().position(has) else { continue };
            let Some(waiting) = target.waiting.get_mut(at) else { continue };
            waiting.fences.retain(|fence| fence.file.key() != key);
            if !waiting.fences.is_empty() {
                return Ok(());
            }
            // Those before it have nothing to show any more.
            let newest = target.waiting.drain(..=at).next_back();
            if let Some(newest) = newest {
                target.finish(newest);
            }
            let surface = *surface;
            return self.show(surface);
        }
        Ok(())
    }

    pub(super) fn uses_ended(&mut self) {
        for buffer in self.uses.over() {
            self.release(buffer);
        }
    }
}
