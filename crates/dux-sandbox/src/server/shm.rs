//! Pictures in memory that a worker shares, and the shell's copies of them.

use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use rune_wayland::__bindings::all::{wl_buffer, wl_shm, wl_shm_pool};
use rustix::fs::fcntl_get_seals;
use rustix::io::{Errno, pread};
use rustix::process::{Resource, getrlimit};

use super::objects::Object;
use super::region::{around, within};
use super::{Call, Done, Fault, Server, fresh, limits};
use crate::window::{Area, GpuBuffer, Key, Lease, Pixels};

/// As DRM has them: the formats of Wayland's shared memory have other numbers for these two.
pub const ARGB: u32 = u32::from_le_bytes(*b"AR24");
pub const XRGB: u32 = u32::from_le_bytes(*b"XR24");
/// Copies besides the newest: the shell may show one while it has another yet to take.
const SPARES: usize = 2;
const PIXEL: i64 = 4;

/// How much there is of something, until each who has some lets it go.
#[derive(Clone, Default)]
pub struct Held(Arc<AtomicI64>);

impl Held {
    pub fn count(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Only this thread takes some, so that there is never more than `most`.
    pub fn take(&self, some: i64, most: i64) -> Option<Lease> {
        if self.count() + some > most {
            return None;
        }
        self.0.fetch_add(some, Ordering::Relaxed);
        let held = self.0.clone();
        Some(Lease::new(move || {
            held.fetch_sub(some, Ordering::Relaxed);
        }))
    }
}

/// A worker's file, open until nothing is read from it any more.
struct File {
    file: OwnedFd,
    _counted: Lease,
}

pub struct Pool {
    file: Rc<File>,
    size: i32,
}

pub struct Buffer {
    pub id: u32,
    pub contents: Contents,
}

#[derive(Clone)]
pub enum Contents {
    Shared(Shared),
    Gpu(Arc<GpuBuffer>),
}

impl Contents {
    pub fn size(&self) -> (i32, i32) {
        match self {
            Self::Shared(shared) => shared.size,
            Self::Gpu(buffer) => (buffer.size.0 as i32, buffer.size.1 as i32),
        }
    }
}

#[derive(Clone)]
pub struct Shared {
    file: Rc<File>,
    offset: i64,
    stride: i64,
    pub size: (i32, i32),
    format: u32,
}

/// The shell's copies of what one surface showed. The last is the newest.
#[derive(Default)]
pub struct Copies {
    pub size: (i32, i32),
    pub format: u32,
    list: Vec<Copy>,
}

struct Copy {
    pixels: Arc<Pixels>,
    /// What has changed since it was the newest.
    behind: Option<Area>,
}

/// What a commit changes in the copies.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Nothing,
    /// The area that is to be read, and the one that is another than before. `None` for all.
    Some(Area, Option<Area>),
}

impl Copies {
    pub fn newest(&self) -> Option<Arc<Pixels>> {
        Some(self.list.last()?.pixels.clone())
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn drop_spares(&mut self) {
        self.list.drain(..self.list.len().saturating_sub(1));
    }

    /// Makes one that nobody else has the newest, to be written. `damage` is what the worker changed, `None` for all.
    /// `None` if there is no room.
    fn prepare(&mut self, shared: &Shared, damage: Option<Option<Area>>, held: &Held) -> Option<Change> {
        let size = shared.size;
        if (self.size, self.format) != (size, shared.format) {
            self.list.clear();
            (self.size, self.format) = (size, shared.format);
        }
        let all = Area { x: 0, y: 0, width: size.0, height: size.1 };
        let damage = damage.filter(|_| !self.list.is_empty());
        let Some(changed) = damage.map_or(Some(all), |area| within(area?, size)) else { return Some(Change::Nothing) };
        for copy in &mut self.list {
            copy.behind = Some(copy.behind.map_or(changed, |area| around(area, changed)));
        }
        let free = self.list.iter_mut().rposition(|copy| Arc::get_mut(&mut copy.pixels).is_some());
        let copy = match free {
            Some(at) => self.list.remove(at),
            None => {
                let length = i64::from(size.0) * i64::from(size.1) * PIXEL;
                let charge = held.take(length, limits::SESSION_BYTES)?;
                let length = usize::try_from(length).ok()?;
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(length).ok()?;
                bytes.resize(length, 0);
                if self.list.len() > SPARES {
                    self.list.remove(0);
                }
                Copy { pixels: Arc::new(Pixels { bytes, charge }), behind: Some(all) }
            }
        };
        let area = copy.behind.unwrap_or(changed);
        self.list.push(Copy { behind: None, ..copy });
        Some(Change::Some(area, damage.and(Some(changed))))
    }

    /// Reads an area of the worker's into the newest. False if it isn't there.
    fn read(&mut self, shared: &Shared, area: Area) -> bool {
        let Some(pixels) = self.list.last_mut().and_then(|copy| Arc::get_mut(&mut copy.pixels)) else { return false };
        let at = |value: i32| i64::from(value);
        let line = at(shared.size.0) * PIXEL;
        let (from, length) = (at(area.x) * PIXEL, at(area.width) * PIXEL);
        let whole = length == line && line == shared.stride;
        // Rows without a gap are read at once.
        let (rows, length) = if whole { (1, length * at(area.height)) } else { (at(area.height), length) };
        let opaque = shared.format == XRGB;
        for row in 0..rows {
            let row = at(area.y) + row;
            let start = usize::try_from(row * line + from).unwrap_or(usize::MAX);
            let end = start.saturating_add(usize::try_from(length).unwrap_or(usize::MAX));
            let Some(bytes) = pixels.bytes.get_mut(start..end) else { return false };
            if !read_all(&shared.file.file, bytes, shared.offset + row * shared.stride + from) {
                return false;
            }
            // A format without alpha says nothing of the byte where it would be, and a renderer leaves anything there.
            if opaque {
                for pixel in bytes.as_chunks_mut::<4>().0 {
                    *pixel = (u32::from_le_bytes(*pixel) | 0xff00_0000).to_le_bytes();
                }
            }
        }
        true
    }
}

fn read_all(file: &OwnedFd, mut bytes: &mut [u8], offset: i64) -> bool {
    let Ok(mut offset) = u64::try_from(offset) else { return false };
    while !bytes.is_empty() {
        match pread(file, &mut *bytes, offset) {
            Ok(0) => return false,
            Ok(count) => {
                bytes = bytes.get_mut(count..).unwrap_or_default();
                offset += count as u64;
            }
            Err(Errno::INTR) => {}
            Err(_) => return false,
        }
    }
    true
}

/// Whether the shell can still open a fair number of files.
fn files_left() -> bool {
    // The lowest number that is free, so all below it are taken.
    let Ok(next) = rustix::event::eventfd(0, rustix::event::EventfdFlags::CLOEXEC) else { return false };
    let next = std::os::fd::AsRawFd::as_raw_fd(&next) as u64;
    getrlimit(Resource::Nofile).current.is_none_or(|most| next < most - most / 4)
}

impl Server {
    /// Before another file of a buffer is kept open.
    pub(super) fn take_file(&mut self) -> Done<Lease> {
        let gpu = self.gpu_files() as i64;
        let few = self.files.count() + gpu < limits::FEW_BUFFER_FILES as i64;
        let Some(lease) = self.files.take(1, limits::BUFFER_FILES as i64 - gpu) else {
            return Err(Fault::Limit("too many buffers"));
        };
        if !few && !files_left() {
            return Err(Fault::Limit("too many buffers for the files the shell has left"));
        }
        Ok(lease)
    }

    pub(super) fn shm_bound(&mut self, id: u32) {
        for format in [wl_shm::Format::Argb8888, wl_shm::Format::Xrgb8888] {
            self.out.event(id, wl_shm::EVT_FORMAT_OPCODE).uint(format.into()).done();
        }
    }

    pub(super) fn shm(&mut self, call: &mut Call) -> Done {
        if call.opcode != wl_shm::REQ_CREATE_POOL_OPCODE {
            return Ok(());
        }
        let (id, file, size) = (call.uint()?, call.file()?, call.int()?);
        // Only a file in memory has seals to ask for. Reading any other could make the shell wait.
        if size <= 0 || fcntl_get_seals(&file).is_err() {
            return call.wrong(wl_shm::Error::InvalidFd, "not a pool the shell can read");
        }
        let key = Key(fresh());
        self.create(id, Object::Pool(key), call.version)?;
        let file = Rc::new(File { file, _counted: self.take_file()? });
        self.pools.insert(key, Pool { file, size });
        Ok(())
    }

    pub(super) fn pool(&mut self, key: Key, call: &mut Call) -> Done {
        let Some(pool) = self.pools.get_mut(&key) else { return Ok(()) };
        match call.opcode {
            wl_shm_pool::REQ_RESIZE_OPCODE => {
                let size = call.int()?;
                if size < pool.size {
                    return call.wrong(wl_shm::Error::InvalidFd, "a pool cannot shrink");
                }
                pool.size = size;
            }
            wl_shm_pool::REQ_CREATE_BUFFER_OPCODE => {
                let (id, offset) = (call.uint()?, call.int()?);
                let (width, height, stride, format) = (call.int()?, call.int()?, call.int()?, call.uint()?);
                let format = if format == u32::from(wl_shm::Format::Argb8888) {
                    ARGB
                } else if format == u32::from(wl_shm::Format::Xrgb8888) {
                    XRGB
                } else {
                    return call.wrong(wl_shm::Error::InvalidFormat, "unsupported buffer format");
                };
                let (from, line) = (i64::from(offset), i64::from(stride));
                let fits = offset >= 0
                    && width > 0
                    && height > 0
                    && line >= i64::from(width) * PIXEL
                    && from + line * i64::from(height) <= i64::from(pool.size);
                if !fits {
                    return call.wrong(wl_shm::Error::InvalidStride, "the buffer does not fit its pool");
                }
                if !is_size_allowed(width.into(), height.into()) {
                    return Err(Fault::Limit("buffer size out of range"));
                }
                let size = (width, height);
                let contents =
                    Contents::Shared(Shared { file: pool.file.clone(), offset: from, stride: line, size, format });
                let key = Key(fresh());
                self.create(id, Object::Buffer(key), 1)?;
                self.buffers.insert(key, Buffer { id, contents });
            }
            _ => {
                self.pools.remove(&key);
            }
        }
        Ok(())
    }

    pub(super) fn buffer_gone(&mut self, key: Key) {
        self.buffers.remove(&key);
    }

    /// The worker can have it back.
    pub(super) fn release(&mut self, key: Key) {
        if let Some(buffer) = self.buffers.get(&key) {
            self.out.event(buffer.id, wl_buffer::EVT_RELEASE_OPCODE).done();
        }
    }

    /// Takes over what the worker drew for a surface. `damage` is what of it changed, `None` for all.
    pub(super) fn copy(&mut self, key: Key, shared: &Shared, damage: Option<Option<Area>>) -> Done<Change> {
        for again in [false, true] {
            let Some(surface) = self.surfaces.get_mut(&key) else { break };
            let Some(change) = surface.copies.prepare(shared, damage, &self.memory) else {
                if again {
                    break;
                }
                self.drop_spares();
                continue;
            };
            let Change::Some(area, _) = change else { return Ok(change) };
            let (width, height) = (i64::from(area.width), i64::from(area.height));
            let bytes = width * height * PIXEL;
            self.copied += bytes;
            // Once for each frame shown a copy comes with the commit.
            if !std::mem::take(&mut surface.seen) {
                let cost = bytes / limits::COPIED_BYTES_PER_COMMIT + height / i64::from(limits::COPIED_ROWS_PER_COMMIT);
                self.count(u32::try_from(cost).unwrap_or(u32::MAX))?;
            }
            let read = self.surfaces.get_mut(&key).is_some_and(|surface| surface.copies.read(shared, area));
            if !read {
                return Err(Fault::Limit("the memory of a buffer is not all there"));
            }
            self.keep_spares_for_now();
            return Ok(change);
        }
        Err(Fault::Limit("surface contents over the memory limit"))
    }
}

pub fn is_size_allowed(width: i64, height: i64) -> bool {
    let axis = 1..=i64::from(limits::BUFFER_AXIS);
    axis.contains(&width) && axis.contains(&height) && width * height <= limits::BUFFER_PIXELS
}
