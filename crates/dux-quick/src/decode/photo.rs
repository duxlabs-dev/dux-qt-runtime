//! Smaller photos and parts of them, straight from the samples of a JPEG. Each colour is resized by itself, from its
//! own number of samples and some lines at a time: the photo is never whole in memory, and only pixels that stay become
//! RGB. At its own size this is what libjpeg makes of it, to the bit.
use super::{Buffer, Jpeg};
use std::{array, ops::Range};
use zune_jpeg::{RawImcuRowStatus::RowReady, zune_core::colorspace::ColorSpace};

/// As many numbers as an instruction takes at once on every processor.
const EIGHT: usize = 8;

/// What each pixel of a line is made of: some samples side by side, and how much of each.
struct Shares {
    first: Vec<usize>,
    count: usize,
    /// So many for each pixel, and 1 << 15 in all.
    of: Vec<u16>,
}
impl Shares {
    fn new(from: u32, ratio: f32, to: Range<u32>) -> Option<Self> {
        let all = super::shares(from, ratio, to);
        let count = all.iter().map(|(_, shares)| shares.len()).max()?;
        let mut of = vec![0; all.len() * count];
        let one = |((left, shares), to): (&(usize, Vec<f32>), &mut [u16])| {
            let first = (*left).min(from as usize - count);
            let to = &mut to[left - first..][..shares.len()];
            let (mut rest, mut most) = (1 << 15, 0);
            for (i, share) in shares.iter().enumerate() {
                to[i] = (share * 32768.).round() as u16;
                rest -= i32::from(to[i]);
                most = if to[i] > to[most] { i } else { most };
            }
            to[most] = to[most].wrapping_add_signed(rest as i16);
            first
        };
        Some(Self { first: all.iter().zip(of.chunks_exact_mut(count)).map(one).collect(), count, of })
    }
    fn of(&self, pixel: usize) -> &[u16] {
        &self.of[pixel * self.count..][..self.count]
    }
}
fn share(v: u16, share: u16) -> u16 {
    ((u32::from(v) * u32::from(share)) >> 16) as u16
}

/// One colour of the photo.
struct Plane {
    width: usize,
    stride: usize,
    samples: Vec<u8>,
    /// So many by so many samples become one before anything else, which is quick. All below is about those.
    by: usize,
    /// The samples of a line that are needed at all.
    columns: Range<usize>,
    across: Shares,
    down: Shares,
    /// What rounds the next eight lines of a pixel, and those of the one beside it.
    half: [[u16; EIGHT]; 2],
    /// How many lines of the photo there were, and how many of the result they were the first, the last and, with
    /// those gone, everything of.
    seen: usize,
    opened: usize,
    done: usize,
    gone: usize,
    /// From the first that isn't gone to the last one opened, as 1/128ths and not resized across.
    lines: Vec<u16>,
    pairs: Vec<u16>,
}
impl Plane {
    /// Some more lines of the photo are in `samples`.
    fn add(&mut self, count: usize, wide: &mut Vec<u16>) {
        let (row, by) = (self.columns.len(), self.by);
        let columns = self.columns.start * by..self.columns.end * by;
        for lines in self.samples[..count * self.stride].chunks_mut(by * self.stride) {
            let y = self.seen;
            self.seen += 1;
            self.opened += self.down.first[self.opened..].iter().take_while(|first| **first == y).count();
            self.lines.resize((self.opened - self.gone) * row, 0);
            if self.done == self.opened {
                continue;
            }
            // Apart from the sums below, as the compiler would otherwise multiply numbers of 32 bits there.
            wide.clear();
            if by == 1 {
                wide.extend(lines[columns.clone()].iter().map(|v| u16::from(*v) << 8));
            } else {
                self.pairs.clear();
                self.pairs.resize(columns.len() / 2, 0);
                let last = lines.len() / self.stride - 1;
                for i in 0..by {
                    let line = &mut lines[last.min(i) * self.stride..][..self.stride];
                    let edge = line[self.width - 1];
                    line[self.width..].fill(edge);
                    for (sum, two) in self.pairs.iter_mut().zip(line[columns.clone()].as_chunks().0) {
                        let two = u16::from_le_bytes(*two);
                        *sum += (two & 255) + (two >> 8);
                    }
                }
                if by == 2 {
                    wide.extend(self.pairs.iter().map(|sum| sum << 6));
                } else {
                    wide.extend(self.pairs.as_chunks().0.iter().map(|[a, b]| (a + b) << 4));
                }
            }
            let sums = self.lines[(self.done - self.gone) * row..].chunks_exact_mut(row);
            for (pixel, sums) in (self.done..).zip(sums) {
                let first = self.down.first[pixel];
                let part = self.down.of(pixel)[y - first];
                sums.iter_mut().zip(&*wide).for_each(|(sum, v)| *sum += share(*v, part));
                self.done += usize::from(first + self.down.count == y + 1);
            }
        }
    }
    /// The next eight lines in full, side by side: what a pixel is made of isn't along a line.
    fn take(&mut self, to: &mut Vec<u16>, columns: &mut Vec<u16>, spare: &mut Vec<u16>) {
        let all = self.columns.len() * EIGHT;
        let taken = all.min((self.done - self.gone) * self.columns.len());
        columns.clear();
        columns.extend(self.lines.drain(..taken));
        columns.resize(all, 0);
        self.gone = self.done.min(self.gone + EIGHT);
        spare.resize(all, 0);
        // Each time, the lines of the second half come between those of the first.
        for _ in 0..3 {
            let (first, second) = columns.split_at(all / 2);
            for (to, (a, b)) in spare.as_chunks_mut().0.iter_mut().zip(first.iter().zip(second)) {
                *to = [*a, *b];
            }
            std::mem::swap(columns, spare);
        }
        let columns = columns.as_chunks::<EIGHT>().0;
        to.resize(self.across.first.len() * EIGHT, 0);
        for (x, (to, first)) in to.as_chunks_mut().0.iter_mut().zip(&self.across.first).enumerate() {
            let mut sums = [0; EIGHT];
            for (column, part) in columns[*first..].iter().zip(self.across.of(x)) {
                sums.iter_mut().zip(column).for_each(|(sum, v)| *sum += share(*v << 1, *part));
            }
            sums.iter_mut().zip(self.half[x % 2]).for_each(|(sum, half)| *sum = (*sum + half) >> 7);
            *to = sums;
        }
    }
}
/// As `zune-jpeg` has it, but in steps that become vectors.
fn rgb(y: u16, cb: u16, cr: u16) -> [u8; 4] {
    let (y, cb, cr) = (y as i16, cb as i16 - 128, cr as i16 - 128);
    // 1/256ths of that much of it.
    let much = |v: i16, of: i16| ((i32::from(v << 8) * i32::from(of)) >> 16) as i16;
    let red = cr + ((much(cr, 26_345) + 128) >> 8);
    let green = (i32::from(cr) * 23_401 + i32::from(cb) * 11_277 + 16_383) >> 15;
    let blue = cb + ((much(cb, 25_297) + 64) >> 7);
    let byte = |v: i16| v.clamp(0, 255) as u8;
    [byte(y + red), byte(y - green as i16), byte(y + blue), 255]
}

/// That part (left, top, width, height) of the photo in this size. None if the file is broken, its colours are rare
/// ones, it gets so much smaller that the share of a sample would be nothing, or libjpeg has another way for it.
pub fn resized(mut decoder: Jpeg<'_>, size: (u32, u32), part: (usize, usize, u32, u32)) -> Option<Buffer> {
    let (w, h) = decoder.dimensions()?;
    let ratio = (w as f32 / size.0 as f32, h as f32 / size.1 as f32);
    let space = decoder.input_colorspace()?;
    let mut decoder = decoder.raw_output();
    decoder.set_input_complete();
    let count = decoder.num_components()?;
    if !matches!((space, count), (ColorSpace::YCbCr | ColorSpace::RGB, 3) | (ColorSpace::Luma, 1))
        || ratio.0.max(ratio.1) > 64.
    {
        return None;
    }
    let (left, top, width, height) = (part.0 as u32, part.1 as u32, part.2, part.3);
    let layout = decoder.layout()?;
    let layout = &layout[..count];
    let most = layout.iter().fold((1, 1), |most, plane| {
        (most.0.max(plane.horizontal_sampling_factor), most.1.max(plane.vertical_sampling_factor))
    });
    // Of those with still fewer samples, and the narrowest ones, libjpeg repeats each.
    let is_smooth = |plane: &zune_jpeg::PlaneInfo| {
        let (across, down) = (plane.horizontal_sampling_factor, plane.vertical_sampling_factor);
        (across == most.0 || across * 2 == most.0 && (w * across).div_ceil(most.0) > 2)
            && (down == most.1 || down * 2 == most.1)
    };
    if ratio == (1., 1.) && !layout.iter().all(is_smooth) {
        return None;
    }
    let plane = |plane: &zune_jpeg::PlaneInfo| {
        let fewer = |ratio: f32, factor: usize, most: usize| ratio * factor as f32 / most as f32;
        let across = fewer(ratio.0, plane.horizontal_sampling_factor, most.0);
        let down = fewer(ratio.1, plane.vertical_sampling_factor, most.1);
        // `add` can do these.
        let by = [4, 2].into_iter().find(|by| across.min(down) >= *by as f32).unwrap_or(1);
        let shares = |from: usize, ratio, to| Shares::new(from.div_ceil(by) as u32, ratio / by as f32, to);
        let mut across = shares(plane.width, across, left..left + width)?;
        let down = shares(plane.height, down, top..top + height)?;
        let first = *across.first.first()?;
        let columns = first..across.first.last()? + across.count;
        across.first.iter_mut().for_each(|at| *at -= first);
        // Where a colour has half the samples, libjpeg rounds a half down in every other pixel.
        let fewer = (plane.horizontal_sampling_factor * 2 == most.0, plane.vertical_sampling_factor * 2 == most.1);
        let less = |x: usize, y: usize| match fewer {
            (true, true) => (x % 2) as u16,
            (true, false) => 1 - (x % 2) as u16,
            (false, true) => 1 - (y % 2) as u16,
            (false, false) => 0,
        };
        Some(Plane {
            width: plane.width,
            stride: plane.stride,
            samples: vec![0; plane.stride * plane.vertical_sampling_factor * 8],
            by,
            columns,
            across,
            down,
            half: array::from_fn(|x| array::from_fn(|y| 64 - less(part.0 + x, part.1 + y))),
            seen: 0,
            opened: 0,
            done: 0,
            gone: 0,
            lines: Vec::new(),
            pairs: Vec::new(),
        })
    };
    let mut planes: Vec<Plane> = layout.iter().map(plane).collect::<Option<_>>()?;
    let strides: Vec<usize> = planes.iter().map(|plane| plane.stride).collect();
    let mut rgba = Buffer::zeroed(width as usize * height as usize * 4);
    let width = width as usize;
    let (mut wide, mut spare, mut colors) = (Vec::new(), Vec::new(), [const { Vec::new() }; 3]);
    let mut pixels = vec![[0; 4]; width * EIGHT];
    for out in rgba.as_chunks_mut::<4>().0.chunks_mut(width * EIGHT) {
        while planes.iter().any(|plane| (plane.done - plane.gone) * width < out.len()) {
            let mut samples: Vec<&mut [u8]> = planes.iter_mut().map(|plane| &mut plane.samples[..]).collect();
            let RowReady { rows_written } = decoder.decode_next_imcu_row(&mut samples, &strides).ok()? else {
                return None;
            };
            for (plane, rows) in planes.iter_mut().zip(rows_written) {
                plane.add(rows, &mut wide);
            }
        }
        for (plane, color) in planes.iter_mut().zip(&mut colors) {
            plane.take(color, &mut wide, &mut spare);
        }
        let [a, b, c] = &colors;
        let all = pixels.iter_mut().zip(a);
        match space {
            ColorSpace::Luma => all.for_each(|(to, v)| *to = [*v as u8, *v as u8, *v as u8, 255]),
            ColorSpace::RGB => {
                all.zip(b.iter().zip(c)).for_each(|((to, a), (b, c))| *to = [*a as u8, *b as u8, *c as u8, 255])
            }
            _ => all.zip(b.iter().zip(c)).for_each(|((to, a), (b, c))| *to = rgb(*a, *b, *c)),
        }
        for (y, row) in out.chunks_exact_mut(width).enumerate() {
            row.iter_mut().zip(pixels.as_chunks::<EIGHT>().0).for_each(|(to, pixels)| *to = pixels[y]);
        }
    }
    Some(rgba)
}
