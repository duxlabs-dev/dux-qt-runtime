//! Pictures of a video that no GPU decoded. Their planes are copied once, on the decoder's thread, to memory that the
//! GPU reads its textures from. Nothing is allocated for a picture of the size of the last.

use std::any::Any;
use std::slice::ChunksMut;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use dux_scene::{Planar, PlanarFormat, PlanarPlane, VideoMemory};
use rune_gpu as gpu;

use super::planes::{Depth, Planes, planes_of};

/// So many buffers wait for the next pictures: one that is filled, one that is shown, one that the GPU reads.
const SPARE: usize = 3;

/// The buffers for the pictures of one video.
pub(crate) struct Memory {
    /// Whether textures can have two bytes a channel.
    deep: bool,
    /// Of a texture's side, in pixels.
    most: u32,
    pool: Arc<Pool>,
}

#[derive(Default)]
struct Pool(Mutex<Spares>);

#[derive(Default)]
struct Spares {
    /// `None` between two GPUs: pictures are in the processor's memory then, and the next that is shown brings the new one.
    device: Option<gpu::Device>,
    /// Mapped, and of the size of the latest picture.
    free: Vec<gpu::Buffer>,
    /// How many GPUs it has let go of.
    gone: u32,
}

impl Pool {
    fn lock(&self) -> MutexGuard<'_, Spares> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes back a buffer that was made after so many GPUs were `gone`.
    fn give_back(&self, buffer: gpu::Buffer, gone: u32) {
        let mut spares = self.lock();
        if spares.gone == gone && spares.free.len() < SPARE {
            spares.free.push(buffer);
        }
    }
}

/// Of a [`Memory`], which can be gone by the time its last picture is shown.
#[derive(Default)]
pub(crate) struct Mark(Weak<Pool>);

impl Mark {
    pub fn is_on(&self, picture: &Filled) -> bool {
        std::ptr::eq(self.0.as_ptr(), Arc::as_ptr(&picture.pool))
    }
}

/// Where the planes of a picture are in a buffer, as the GPU wants them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    size: (u32, u32),
    depth: Depth,
    /// Bytes from one row to the next, of both planes: one has half as many pixels of twice the bytes.
    stride: u32,
}

impl Layout {
    fn new(size: (u32, u32), depth: Depth) -> Self {
        let bytes = size.0.next_multiple_of(2) * if depth == Depth::Ten { 2 } else { 1 };
        Self { size, depth, stride: bytes.next_multiple_of(gpu::COPY_BYTES_PER_ROW_ALIGNMENT) }
    }

    fn half(&self) -> (u32, u32) {
        (self.size.0.div_ceil(2), self.size.1.div_ceil(2))
    }

    fn colour_at(&self) -> usize {
        self.stride as usize * self.size.1 as usize
    }

    fn len(&self) -> usize {
        self.colour_at() + self.stride as usize * self.half().1 as usize
    }
}

/// A picture on its way to the screen.
pub(crate) struct Filled {
    bytes: Bytes,
    layout: Layout,
    planes: Planes,
    pool: Arc<Pool>,
}

enum Bytes {
    /// Mapped, and made after so many GPUs were gone.
    Buffer(gpu::Buffer, u32),
    /// Of one that came while there was no GPU.
    Own(Vec<u8>),
    /// It is with the GPU, or that had no room for it.
    Nothing,
}

impl Drop for Filled {
    /// It was never shown, and its buffer is still mapped.
    fn drop(&mut self) {
        if let Bytes::Buffer(buffer, gone) = std::mem::replace(&mut self.bytes, Bytes::Nothing) {
            self.pool.give_back(buffer, gone);
        }
    }
}

impl Memory {
    pub fn new(device: &gpu::Device) -> Self {
        let deep = device.features().contains(gpu::Features::TEXTURE_FORMAT_16BIT_NORM);
        let pool = Pool(Mutex::new(Spares { device: Some(device.clone()), ..Default::default() }));
        Self { deep, most: device.limits().max_texture_dimension_2d, pool: Arc::new(pool) }
    }

    /// What tells its pictures from others'.
    pub fn mark(&self) -> Mark {
        Mark(Arc::downgrade(&self.pool))
    }

    /// Lets go of what waits for the next pictures.
    pub fn rest(&self) {
        let free = std::mem::take(&mut self.pool.lock().free);
        drop(free);
    }

    /// Lets go of the GPU as well, until a picture is shown with the next.
    pub fn let_go(&self) {
        let mut spares = self.pool.lock();
        let gone = spares.gone + 1;
        let old = std::mem::replace(&mut *spares, Spares { gone, ..Default::default() });
        drop(spares);
        drop(old);
    }

    pub fn has_gpu(&self) -> bool {
        self.pool.lock().device.is_some()
    }

    /// With how many GPUs were gone before. `None` without a GPU.
    fn buffer(&self, len: u64) -> Option<(gpu::Buffer, u32)> {
        let mut spares = self.pool.lock();
        spares.free.retain(|b| b.size() == len);
        let buffer = spares.free.pop();
        let device = spares.device.as_ref()?;
        let buffer = buffer.unwrap_or_else(|| {
            device.create_buffer(&gpu::BufferDescriptor {
                label: Some("video"),
                size: len,
                usage: gpu::BufferUsages::MAP_WRITE | gpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            })
        });
        Some((buffer, spares.gone))
    }

    pub fn take(&self, p: &Planar) -> Result<Filled, String> {
        let (w, h) = p.size;
        if w == 0 || h == 0 || w.max(h) > self.most {
            return Err(format!("no pictures of {w} by {h}"));
        }
        let ten = matches!(p.format, PlanarFormat::I010 | PlanarFormat::P010);
        let depth = if ten && self.deep { Depth::Ten } else { Depth::Eight };
        let layout = Layout::new(p.size, depth);
        let rows = Rows::new(p)?;
        let bytes = if let Some((buffer, gone)) = self.buffer(layout.len() as u64) {
            // A GPU that is gone has none. Only the thread that shows pictures can tell, and knows of the next: it
            // refuses this one, and is asked for the memory of that.
            let is_there = buffer.get_mapped_range_mut(..).map(|mut to| rows.copy(&layout, &mut to)).is_ok();
            if is_there { Bytes::Buffer(buffer, gone) } else { Bytes::Nothing }
        } else {
            let mut own = vec![0; layout.len()];
            rows.copy(&layout, &mut own);
            Bytes::Own(own)
        };
        let planes = Planes { hdr: p.hdr, ..planes_of(depth, p.full_range, p.matrix) };
        Ok(Filled { bytes, layout, planes, pool: self.pool.clone() })
    }
}

impl VideoMemory for Memory {
    fn fill(&self, picture: &Planar) -> Option<Box<dyn Any + Send>> {
        self.take(picture).ok().map(|p| Box::new(p) as _)
    }
}

/// The rows of a picture, of which there are as many as it has.
struct Rows<'a> {
    format: PlanarFormat,
    planes: [PlanarPlane<'a>; 3],
    /// Bytes in a row of each.
    wide: [usize; 3],
}

impl<'a> Rows<'a> {
    fn new(p: &Planar<'a>) -> Result<Self, String> {
        let (w, h) = (p.size.0 as usize, p.size.1 as usize);
        let (half, low) = (w.div_ceil(2), h.div_ceil(2));
        let wide = match p.format {
            PlanarFormat::I420 => [w, half, half],
            PlanarFormat::Nv12 => [w, half * 2, 0],
            PlanarFormat::I010 => [w * 2, half * 2, half * 2],
            PlanarFormat::P010 => [w * 2, half * 4, 0],
        };
        for ((plane, wide), rows) in p.planes.iter().zip(wide).zip([h, low, low]) {
            let stride = plane.stride as usize;
            if wide > 0 && (stride < wide || plane.bytes.len() < stride * (rows - 1) + wide) {
                return Err(format!("a plane of {:?} is too short", p.format));
            }
        }
        Ok(Self { format: p.format, planes: p.planes, wide })
    }

    fn of(&self, plane: usize) -> impl Iterator<Item = &'a [u8]> {
        let (p, wide) = (self.planes[plane], self.wide[plane]);
        p.bytes.chunks(p.stride as usize).map(move |row| &row[..wide])
    }

    /// To two planes, U and V in turns in the second.
    fn copy(&self, l: &Layout, to: &mut [u8]) {
        let (luma, colour) = to.split_at_mut(l.colour_at());
        let (luma, colour) = (luma.chunks_mut(l.stride as usize), colour.chunks_mut(l.stride as usize));
        let deep = l.depth == Depth::Ten;
        let as_it_is = |luma: ChunksMut<u8>, colour: ChunksMut<u8>| {
            luma.zip(self.of(0)).for_each(|(to, y)| to[..y.len()].copy_from_slice(y));
            colour.zip(self.of(1)).for_each(|(to, uv)| to[..uv.len()].copy_from_slice(uv));
        };
        match self.format {
            PlanarFormat::I420 => {
                luma.zip(self.of(0)).for_each(|(to, y)| to[..y.len()].copy_from_slice(y));
                for ((to, u), v) in colour.zip(self.of(1)).zip(self.of(2)) {
                    let pairs = u.iter().zip(v);
                    to.as_chunks_mut().0.iter_mut().zip(pairs).for_each(|(to, (u, v))| *to = [*u, *v]);
                }
            }
            PlanarFormat::Nv12 => as_it_is(luma, colour),
            PlanarFormat::P010 if deep => as_it_is(luma, colour),
            PlanarFormat::I010 if deep => {
                let up = |v: &[u8; 2]| u16::from_le_bytes(*v) << 6;
                luma.zip(self.of(0)).for_each(|(to, y)| words(to, y, |v| up(v).to_le_bytes()));
                for ((to, u), v) in colour.zip(self.of(1)).zip(self.of(2)) {
                    let pairs = u.as_chunks().0.iter().zip(v.as_chunks().0);
                    for (to, (u, v)) in to.as_chunks_mut().0.iter_mut().zip(pairs) {
                        let ([a, b], [c, d]) = (up(u).to_le_bytes(), up(v).to_le_bytes());
                        *to = [a, b, c, d];
                    }
                }
            }
            PlanarFormat::I010 => {
                let down = |v: &[u8; 2]| (u16::from_le_bytes(*v) >> 2) as u8;
                luma.zip(self.of(0)).for_each(|(to, y)| words(to, y, |v| [down(v)]));
                for ((to, u), v) in colour.zip(self.of(1)).zip(self.of(2)) {
                    let pairs = u.as_chunks().0.iter().zip(v.as_chunks().0);
                    to.as_chunks_mut().0.iter_mut().zip(pairs).for_each(|(to, (u, v))| *to = [down(u), down(v)]);
                }
            }
            PlanarFormat::P010 => {
                let down = |v: &[u8; 2]| [(u16::from_le_bytes(*v) >> 8) as u8];
                luma.zip(self.of(0)).for_each(|(to, y)| words(to, y, down));
                colour.zip(self.of(1)).for_each(|(to, uv)| words(to, uv, down));
            }
        }
    }
}

/// Each two bytes of `from` made into `N`.
fn words<const N: usize>(to: &mut [u8], from: &[u8], f: impl Fn(&[u8; 2]) -> [u8; N]) {
    to.as_chunks_mut().0.iter_mut().zip(from.as_chunks().0).for_each(|(to, v)| *to = f(v));
}

/// The textures that pictures of one size take turns in.
#[derive(Default)]
pub(crate) struct Shown(Option<(Layout, [gpu::Texture; 2])>);

impl Shown {
    /// Has the GPU copy the picture, and the next ones come to its memory. Gives what to draw, and what makes RGB of it.
    pub fn put(
        &mut self,
        (device, queue): (&gpu::Device, &gpu::Queue),
        mut picture: Filled,
    ) -> Result<([gpu::Texture; 2], Planes), String> {
        const NO_ROOM: &str = "the GPU has no memory for a picture";
        let l = picture.layout;
        let bytes = std::mem::replace(&mut picture.bytes, Bytes::Nothing);
        let gone = {
            let mut spares = picture.pool.lock();
            spares.device.get_or_insert_with(|| device.clone());
            spares.gone
        };
        let (mut read, mut own) = (None, Vec::new());
        match bytes {
            Bytes::Buffer(buffer, of) if of == gone => read = Some(buffer),
            // From before the last GPU was let go of.
            Bytes::Buffer(buffer, _) => own = buffer.get_mapped_range(..).map_err(|_| NO_ROOM)?.to_vec(),
            Bytes::Own(bytes) => own = bytes,
            Bytes::Nothing => return Err(NO_ROOM.into()),
        }
        let formats = l.depth.formats();
        let sizes = [l.size, l.half()];
        let textures = match self.0.take() {
            Some((of, textures)) if of == l => textures,
            _ => [0, 1].map(|i| texture(device, sizes[i], formats[i])),
        };
        let parts = [0, l.colour_at() as u64].into_iter().enumerate().map(|(i, offset)| {
            let rows_per_image = Some(sizes[i].1);
            let layout = gpu::TexelCopyBufferLayout { offset, bytes_per_row: Some(l.stride), rows_per_image };
            (textures[i].as_image_copy(), layout, extent(sizes[i]))
        });
        if let Some(buffer) = read {
            buffer.unmap();
            let mut encoder = device.create_command_encoder(&Default::default());
            for (to, layout, size) in parts {
                encoder.copy_buffer_to_texture(gpu::TexelCopyBufferInfo { buffer: &buffer, layout }, to, size);
            }
            queue.submit([encoder.finish()]);
            // Once the GPU has read it.
            let (pool, again) = (picture.pool.clone(), buffer.clone());
            buffer.map_async(gpu::MapMode::Write, .., move |mapped| {
                if mapped.is_ok() {
                    pool.give_back(again, gone);
                }
            });
        } else {
            parts.for_each(|(to, layout, size)| queue.write_texture(to, &own, layout, size));
        }
        self.0 = Some((l, textures.clone()));
        Ok((textures, picture.planes))
    }
}

pub(crate) fn extent((width, height): (u32, u32)) -> gpu::Extent3d {
    gpu::Extent3d { width, height, depth_or_array_layers: 1 }
}

/// For a plane of a video.
pub(crate) fn texture(device: &gpu::Device, size: (u32, u32), format: gpu::TextureFormat) -> gpu::Texture {
    device.create_texture(&gpu::TextureDescriptor {
        label: Some("video"),
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format,
        usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::Offscreen;
    use crate::gpu::{PATIENCE, finish};
    use dux_scene::*;

    const SIZE: (u32, u32) = (93, 63);
    const COLOURS: [[f64; 3]; 6] =
        [[1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.1, 0.8, 0.3], [0.2, 0.3, 1.0], [0.5, 0.5, 0.5]];

    /// The colour of a pixel, in squares of 16.
    fn colour(x: usize, y: usize, n: usize) -> [f64; 3] {
        COLOURS[(x / 16 + y / 16 * 5 + n) % COLOURS.len()]
    }

    /// Y, U and V as a decoder gives them, with more between two rows than there has to be, as numbers of `bits`.
    fn planes(bits: i32, full: bool, [r, b]: [f64; 2], n: usize) -> [Vec<Vec<u16>>; 3] {
        let (step, most) = (f64::from(1 << (bits - 8)), f64::from((1 << bits) - 1));
        let yuv = |c: [f64; 3]| {
            let y = r * c[0] + (1.0 - r - b) * c[1] + b * c[2];
            [y, (c[2] - y) / (2.0 * (1.0 - b)), (c[0] - y) / (2.0 * (1.0 - r))]
        };
        let luma = |v: f64| if full { v * most } else { (16.0 + 219.0 * v) * step };
        let chroma = |v: f64| 128.0 * step + v * if full { most } else { 224.0 * step };
        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
        let whole = |v: f64| v.round().clamp(0.0, most) as u16;
        let plane = |of: usize, by: usize| {
            let at = |x, y| yuv(colour(x * by, y * by, n))[of];
            let value = |x, y| whole(if of == 0 { luma(at(x, y)) } else { chroma(at(x, y)) });
            (0..h.div_ceil(by)).map(|y| (0..w.div_ceil(by)).map(|x| value(x, y)).collect()).collect()
        };
        [plane(0, 1), plane(1, 2), plane(2, 2)]
    }

    /// Its bytes and stride. The last row ends with the picture.
    fn bytes(rows: Vec<Vec<u8>>) -> (Vec<u8>, u32) {
        let (wide, stride) = (rows[0].len(), rows[0].len() + 38);
        let mut all = rows.into_iter().flat_map(|r| [r, vec![0xee; 38]].concat()).collect::<Vec<_>>();
        all.truncate(all.len() - stride + wide);
        (all, stride as u32)
    }

    fn packed(format: PlanarFormat, [y, u, v]: [Vec<Vec<u16>>; 3]) -> Vec<(Vec<u8>, u32)> {
        let turns = |f: &dyn Fn(u16) -> Vec<u8>| {
            let rows = u.iter().zip(&v).map(|(u, v)| u.iter().zip(v).flat_map(|(u, v)| [f(*u), f(*v)].concat()));
            bytes(rows.map(Iterator::collect).collect())
        };
        let alone = |rows: &[Vec<u16>], f: &dyn Fn(u16) -> Vec<u8>| {
            bytes(rows.iter().map(|r| r.iter().flat_map(|v| f(*v)).collect()).collect())
        };
        let (eight, low) = (|v: u16| vec![v as u8], |v: u16| v.to_le_bytes().to_vec());
        let high = |v: u16| (v << 6).to_le_bytes().to_vec();
        match format {
            PlanarFormat::I420 => vec![alone(&y, &eight), alone(&u, &eight), alone(&v, &eight)],
            PlanarFormat::Nv12 => vec![alone(&y, &eight), turns(&eight)],
            PlanarFormat::I010 => vec![alone(&y, &low), alone(&u, &low), alone(&v, &low)],
            PlanarFormat::P010 => vec![alone(&y, &high), turns(&high)],
        }
    }

    /// The video that is there, alone.
    fn frame(size: (u32, u32)) -> Frame {
        let whole = Rect::new(0.0, 0.0, size.0.into(), size.1.into());
        let image = Cmd::from(ImageCmd {
            source: TextureSource::External(7),
            src: whole,
            dst: whole,
            radii: [0.0; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        });
        let list = Rc::new(DisplayList { cmds: vec![image] });
        Frame { list, size: Size::new(whole.w, whole.h), clear: Color::BLACK }
    }

    fn draw(off: &Offscreen) -> Buffer {
        off.render(&frame(SIZE), 1.0).unwrap().rgba
    }

    #[test]
    fn pictures_from_ordinary_memory_are_drawn_in_their_colours() {
        let off = Offscreen::default();
        let (device, queue) = off.with(|p| (p.gpu.device.clone(), p.gpu.queue.clone())).unwrap();
        let of = [
            (YuvMatrix::Bt601, [0.299, 0.114]),
            (YuvMatrix::Bt709, [0.2126, 0.0722]),
            (YuvMatrix::Bt2020, [0.2627, 0.0593]),
        ];
        let mut n = 0;
        for deep in [true, false] {
            let mut memory = Memory::new(&device);
            memory.deep &= deep;
            let mut shown = Shown::default();
            for format in [PlanarFormat::I420, PlanarFormat::Nv12, PlanarFormat::I010, PlanarFormat::P010] {
                for (full_range, (matrix, weights)) in [(false, of[0]), (true, of[1]), (false, of[2])] {
                    n += 1;
                    let bits = if matches!(format, PlanarFormat::I010 | PlanarFormat::P010) { 10 } else { 8 };
                    let made = packed(format, planes(bits, full_range, weights, n));
                    let mut parts = [PlanarPlane::default(); 3];
                    for (to, (bytes, stride)) in parts.iter_mut().zip(&made) {
                        *to = PlanarPlane { bytes, stride: *stride };
                    }
                    let picture = Planar { size: SIZE, format, planes: parts, matrix, full_range, hdr: None };
                    // Some come while there is no GPU, and some as it goes.
                    let has_none = || {
                        memory.let_go();
                        assert!(!memory.has_gpu());
                    };
                    if n % 4 == 1 {
                        has_none();
                    }
                    let filled = memory.take(&picture).unwrap();
                    if n % 4 == 2 {
                        has_none();
                    }
                    let (textures, colours) = shown.put((&device, &queue), filled).unwrap();
                    off.with(|p| p.set_planes(7, textures.each_ref(), colours)).unwrap();
                    let got = draw(&off);
                    // Where no other colour is near.
                    for (x, y) in (0..SIZE.0 as usize).flat_map(|x| (0..SIZE.1 as usize).map(move |y| (x, y))) {
                        if [x, y].iter().any(|v| !(3..13).contains(&(v % 16))) {
                            continue;
                        }
                        let at = (y * SIZE.0 as usize + x) * 4;
                        let want = colour(x, y, n).map(|c| c * 255.0);
                        let close = got[at..].iter().zip(want).all(|(got, want)| (f64::from(*got) - want).abs() < 2.6);
                        let got = &got[at..at + 3];
                        assert!(close, "{format:?} {matrix:?} {full_range} {deep}, {x} {y}: {got:?} for {want:?}");
                    }
                }
            }
        }
    }

    /// What the standards that `hdr.wgsl` names come to, worked out apart from it in double precision, with 203 cd/m² for
    /// white and the shoulder on the brightest channel.
    #[test]
    fn videos_in_hdr_keep_their_tones() {
        use HdrCurve::{Hlg, Pq};
        use Primaries::{Bt709, Bt2020, P3};
        let off = Offscreen::default();
        let (device, queue) = off.with(|p| (p.gpu.device.clone(), p.gpu.queue.clone())).unwrap();
        let (memory, mut shown) = (Memory::new(&device), Shown::default());
        // The numbers are the same in eight bits, for a GPU that has no planes of ten.
        for (curve, primaries, peak, yuv, want) in [
            // Greys of about 203, 100 and 600 cd/m² where 203 is the most there is.
            (Pq, Bt2020, Some(203.0), [572, 512, 512], [254.2, 254.2, 254.2]),
            (Pq, Bt2020, Some(203.0), [508, 512, 512], [185.2, 185.2, 185.2]),
            (Pq, Bt2020, Some(203.0), [672, 512, 512], [255.0, 255.0, 255.0]),
            // Of 50, 203 and 1000.
            (Pq, Bt2020, None, [448, 512, 512], [134.8, 134.8, 134.8]),
            (Pq, Bt2020, None, [572, 512, 512], [228.6, 228.6, 228.6]),
            (Pq, Bt2020, None, [724, 512, 512], [255.0, 255.0, 255.0]),
            (Pq, Bt2020, Some(4000.0), [572, 512, 512], [207.6, 207.6, 207.6]),
            (Pq, Bt2020, Some(4000.0), [724, 512, 512], [250.0, 250.0, 250.0]),
            (Pq, Bt2020, None, [540, 464, 580], [255.0, 106.7, 85.8]),
            (Pq, Bt2020, None, [528, 376, 408], [0.0, 255.0, 0.0]),
            (Pq, Bt2020, None, [500, 540, 528], [202.5, 150.9, 222.6]),
            (Pq, P3, None, [480, 516, 600], [255.0, 83.5, 132.7]),
            (Pq, Bt709, None, [460, 616, 476], [70.3, 97.7, 252.1]),
            (Pq, Bt2020, None, [64, 512, 512], [0.0, 0.0, 0.0]),
            // Three quarters are 203 cd/m² too.
            (Hlg, Bt2020, None, [720, 512, 512], [228.7, 228.7, 228.7]),
            (Hlg, Bt2020, None, [940, 512, 512], [255.0, 255.0, 255.0]),
            (Hlg, Bt2020, None, [416, 512, 512], [107.3, 107.3, 107.3]),
            (Hlg, Bt2020, None, [560, 384, 656], [255.0, 97.1, 59.2]),
            (Hlg, Bt2020, None, [572, 664, 280], [0.0, 164.8, 255.0]),
            (Hlg, Bt2020, None, [600, 480, 540], [208.6, 169.3, 151.4]),
        ] {
            let bytes = yuv.map(|v: u16| v.to_le_bytes().repeat((SIZE.0 * SIZE.1) as usize));
            let strides = [SIZE.0 * 2, SIZE.0.div_ceil(2) * 2, SIZE.0.div_ceil(2) * 2];
            let picture = Planar {
                size: SIZE,
                format: PlanarFormat::I010,
                planes: [0, 1, 2].map(|i| PlanarPlane { bytes: &bytes[i], stride: strides[i] }),
                matrix: YuvMatrix::Bt2020,
                full_range: false,
                hdr: Some(Hdr { curve, primaries, peak }),
            };
            let (textures, colours) = shown.put((&device, &queue), memory.take(&picture).unwrap()).unwrap();
            off.with(|p| p.set_planes(7, textures.each_ref(), colours)).unwrap();
            let got = draw(&off);
            let close = got[..3].iter().zip(want).all(|(got, want): (_, f64)| (f64::from(*got) - want).abs() < 1.6);
            assert!(close, "{curve:?} {primaries:?} {peak:?} {yuv:?}: {:?} for {want:?}", &got[..3]);
        }
    }

    #[test]
    fn the_same_memory_takes_every_picture() {
        let off = Offscreen::default();
        let (device, queue) = off.with(|p| (p.gpu.device.clone(), p.gpu.queue.clone())).unwrap();
        let (memory, mut shown) = (Memory::new(&device), Shown::default());
        let made = packed(PlanarFormat::Nv12, planes(8, false, [0.299, 0.114], 0));
        let [y, uv] = [0, 1].map(|i| PlanarPlane { bytes: &made[i].0, stride: made[i].1 });
        let picture = Planar {
            size: SIZE,
            format: PlanarFormat::Nv12,
            planes: [y, uv, PlanarPlane::default()],
            matrix: YuvMatrix::Bt601,
            full_range: false,
            hdr: None,
        };
        for _ in 0..5 {
            shown.put((&device, &queue), memory.take(&picture).unwrap()).unwrap();
            finish(&device, PATIENCE).unwrap();
            assert_eq!(memory.pool.lock().free.len(), 1);
        }
        // One that is never shown, too.
        drop(memory.take(&picture).unwrap());
        assert_eq!(memory.pool.lock().free.len(), 1);
        // One of a GPU that is gone isn't for the next.
        let old = memory.take(&picture).unwrap();
        memory.let_go();
        drop(old);
        assert!(memory.pool.lock().free.is_empty());
        for _ in 0..2 {
            shown.put((&device, &queue), memory.take(&picture).unwrap()).unwrap();
            finish(&device, PATIENCE).unwrap();
        }
        assert_eq!(memory.pool.lock().free.len(), 1);
        memory.rest();
        assert!(memory.pool.lock().free.is_empty());

        let short = PlanarPlane { bytes: &made[1].0[1..], ..uv };
        assert!(memory.take(&Planar { planes: [y, short, uv], ..picture }).is_err());
        assert!(memory.take(&Planar { planes: [y, PlanarPlane { stride: 93, ..uv }, uv], ..picture }).is_err());
        assert!(memory.take(&Planar { size: (0, 4), ..picture }).is_err());
    }

    #[test]
    fn a_picture_for_a_lost_gpu_is_refused_when_it_is_shown() {
        let off = Offscreen::default();
        let (device, queue) = off.with(|p| (p.gpu.device.clone(), p.gpu.queue.clone())).unwrap();
        let (memory, bytes) = (Memory::new(&device), [90; 64]);
        let plane = PlanarPlane { bytes: &bytes, stride: 8 };
        let planes = [plane, plane, PlanarPlane::default()];
        let format = PlanarFormat::Nv12;
        let picture = Planar { size: (8, 8), format, planes, matrix: YuvMatrix::Bt709, full_range: false, hdr: None };
        let before = memory.take(&picture).unwrap();
        off.lose_gpu();
        for picture in [memory.take(&picture).unwrap(), before] {
            assert!(memory.mark().is_on(&picture));
            _ = Shown::default().put((&device, &queue), picture);
        }
        // The next GPU has nothing to do with them.
        let next = off.with(|p| Memory::new(&p.gpu.device)).unwrap();
        assert!(!next.mark().is_on(&memory.take(&picture).unwrap()));
        assert!(matches!(next.take(&picture).unwrap().bytes, Bytes::Buffer(..)));
        // One for which there was no memory.
        let mut empty = next.take(&picture).unwrap();
        empty.bytes = Bytes::Nothing;
        assert!(next.mark().is_on(&empty) && Shown::default().put((&device, &queue), empty).is_err());
    }

    /// `cargo test --release -p dux-rune --lib what_4k_costs -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn what_4k_costs() {
        let off = Offscreen::default();
        let (device, queue) = off.with(|p| (p.gpu.device.clone(), p.gpu.queue.clone())).unwrap();
        println!("{}, 10 bits: {}", off.info(), Memory::new(&device).deep);
        let size = (3840, 2160);
        let bytes = vec![90; 3840 * 2160 * 2];
        let mut on = None;
        for (format, strides) in [
            (PlanarFormat::I420, [3840, 1920, 1920]),
            (PlanarFormat::Nv12, [3840, 3840, 0]),
            (PlanarFormat::I010, [7680, 3840, 3840]),
            (PlanarFormat::P010, [7680, 7680, 0]),
        ] {
            let (memory, mut shown) = (Memory::new(&device), Shown::default());
            let planes = strides.map(|stride| PlanarPlane { bytes: &bytes, stride });
            let picture = Planar { size, format, planes, matrix: YuvMatrix::Bt709, full_range: false, hdr: None };
            let (mut fill, mut show) = (Vec::new(), Vec::new());
            for _ in 0..60 {
                let start = std::time::Instant::now();
                let filled = memory.take(&picture).unwrap();
                fill.push(start.elapsed());
                let start = std::time::Instant::now();
                shown.put((&device, &queue), filled).unwrap();
                show.push(start.elapsed());
                finish(&device, PATIENCE).unwrap();
            }
            fill.sort();
            show.sort();
            println!("{format:?}: {:.2?} on the decoder's thread, {:.2?} on the window's", fill[30], show[30]);
        }
        let hdr = Hdr { curve: HdrCurve::Pq, primaries: Primaries::Bt2020, peak: None };
        let hlg = Hdr { curve: HdrCurve::Hlg, ..hdr };
        for hdr in [None, Some(hdr), Some(hlg)] {
            let (memory, mut shown) = (Memory::new(&device), Shown::default());
            let planes = [7680, 7680, 0].map(|stride| PlanarPlane { bytes: &bytes, stride });
            let format = PlanarFormat::P010;
            let picture = Planar { size, format, planes, matrix: YuvMatrix::Bt2020, full_range: false, hdr };
            let mut drawn = Vec::new();
            for _ in 0..60 {
                let (textures, colours) = shown.put((&device, &queue), memory.take(&picture).unwrap()).unwrap();
                off.with(|p| p.set_planes(7, textures.each_ref(), colours)).unwrap();
                finish(&device, PATIENCE).unwrap();
                let start = std::time::Instant::now();
                off.show(&mut on, &frame(size), 1.0).unwrap();
                drawn.push(start.elapsed());
            }
            let first = drawn[0];
            drawn.sort();
            println!("{:?}: drawn in {first:.2?} at first, then in {:.2?}", hdr.map(|h| h.curve), drawn[30]);
        }
    }
}
