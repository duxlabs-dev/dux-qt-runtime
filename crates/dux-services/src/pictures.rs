//! Pictures that applications send, made ready to be shown at a size.
//!
//! The rules follow src/core/imageprovider.cpp of dux-qt-runtime (LGPL-3.0-only).

use crate::quantizer::Image;

/// RGBA pixels, row by row, whose colours are multiplied by their alpha.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl From<&Image> for Picture {
    fn from(image: &Image) -> Self {
        let multiply = |value: u8, alpha: u8| ((u16::from(value) * u16::from(alpha) + 127) / 255) as u8;
        let rgba = image.pixels.iter().flat_map(|&[r, g, b, a]| [multiply(r, a), multiply(g, a), multiply(b, a), a]);
        Self { width: image.width, height: image.height, rgba: rgba.collect() }
    }
}

impl Picture {
    /// Smaller where it doesn't fit, with its proportions, and never larger. Zero is no limit.
    pub fn fit(self, width: u32, height: u32) -> Self {
        let ratio = |limit: u32, size: u32| if limit == 0 { 1.0 } else { f64::from(limit) / f64::from(size.max(1)) };
        let ratio = ratio(width, self.width).min(ratio(height, self.height));
        if ratio >= 1.0 {
            return self;
        }
        let size = |size: u32| ((f64::from(size) * ratio).round() as u32).max(1);
        self.scaled(size(self.width), size(self.height))
    }

    /// Stretched to a size: averaged where it gets smaller, interpolated where it gets larger.
    pub fn scaled(&self, width: u32, height: u32) -> Self {
        if (width, height) == (self.width, self.height) {
            return self.clone();
        }
        if self.rgba.is_empty() || width == 0 || height == 0 {
            return Self::default();
        }
        let (from, to) = (self.width as usize, width as usize);
        let columns: Vec<_> = (0..to).map(|at| weights(at, from, to)).collect();
        let mut narrowed = Vec::with_capacity(to * self.height as usize);
        for row in self.rgba.chunks_exact(from * 4) {
            narrowed.extend(columns.iter().map(|(first, weights)| {
                mix(weights, |at| std::array::from_fn(|channel| f32::from(row[(first + at) * 4 + channel])))
            }));
        }
        let mut rgba = Vec::with_capacity(to * height as usize * 4);
        for (first, weights) in (0..height as usize).map(|at| weights(at, self.height as usize, height as usize)) {
            for column in 0..to {
                let pixel = mix(&weights, |at| narrowed[(first + at) * to + column]);
                rgba.extend(pixel.map(|value| value.round() as u8));
            }
        }
        Self { width, height, rgba }
    }

    /// Draws another over all of this one.
    pub fn draw(&mut self, over: &Self) {
        let over = over.scaled(self.width, self.height);
        for (below, above) in self.rgba.as_chunks_mut::<4>().0.iter_mut().zip(over.rgba.as_chunks::<4>().0) {
            let rest = 255 - u16::from(above[3]);
            for (below, above) in below.iter_mut().zip(above) {
                *below = above.saturating_add(((u16::from(*below) * rest + 127) / 255) as u8);
            }
        }
    }
}

/// The pixels of a line that make up one of the scaled line, from the first on, and how much each counts.
fn weights(at: usize, from: usize, to: usize) -> (usize, Vec<f32>) {
    let step = from as f32 / to as f32;
    if step > 1.0 {
        let (start, end) = (at as f32 * step, ((at + 1) as f32 * step).min(from as f32));
        let first = (start as usize).min(from - 1);
        let covered = |pixel: usize| end.min((pixel + 1) as f32) - start.max(pixel as f32);
        let shares = (first..from).map(covered).take_while(|share| *share > 0.0);
        return (first, shares.map(|share| share / (end - start)).collect());
    }
    let center = ((at as f32 + 0.5) * step - 0.5).clamp(0.0, (from - 1) as f32);
    let (first, share) = (center as usize, center.fract());
    if first + 1 < from { (first, vec![1.0 - share, share]) } else { (first, vec![1.0]) }
}

fn mix(weights: &[f32], pixel: impl Fn(usize) -> [f32; 4]) -> [f32; 4] {
    weights.iter().enumerate().fold([0.0; 4], |sum, (at, weight)| {
        let pixel = pixel(at);
        std::array::from_fn(|channel| sum[channel] + pixel[channel] * weight)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(width: u32, height: u32, values: &[u8]) -> Picture {
        Picture { width, height, rgba: values.iter().flat_map(|value| [*value, *value, *value, 255]).collect() }
    }

    #[test]
    fn colours_are_multiplied() {
        let image = Image { width: 2, height: 1, pixels: vec![[255, 128, 0, 128], [9, 9, 9, 0]] };
        assert_eq!(Picture::from(&image).rgba, [128, 64, 0, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn scales() {
        let picture = gray(4, 2, &[0, 100, 200, 200, 100, 200, 0, 0]);
        assert_eq!(picture.scaled(2, 1), gray(2, 1, &[100, 100]));
        assert_eq!(gray(3, 1, &[0, 90, 180]).scaled(2, 1), gray(2, 1, &[30, 150]));
        assert_eq!(gray(2, 1, &[0, 200]).scaled(4, 2), gray(4, 2, &[0, 50, 150, 200, 0, 50, 150, 200]));
        for size in [1, 3, 7, 61, 100, 255] {
            assert_eq!(gray(100, 1, &[77; 100]).scaled(size, 3), gray(size, 3, &vec![77; size as usize * 3]));
        }
        assert_eq!(Picture::default().scaled(5, 5), Picture::default());
    }

    #[test]
    fn fits_without_growing() {
        let size = |width, height| {
            let picture = gray(8, 4, &[0; 32]).fit(width, height);
            (picture.width, picture.height)
        };
        assert_eq!(
            [size(0, 0), size(100, 100), size(4, 4), size(0, 2), size(100, 1)],
            [(8, 4), (8, 4), (4, 2), (4, 2), (2, 1)]
        );
    }

    #[test]
    fn draws_over() {
        let mut picture = gray(2, 1, &[200, 200]);
        let over = Picture { width: 2, height: 1, rgba: vec![50, 0, 0, 128, 0, 0, 0, 0] };
        picture.draw(&over);
        assert_eq!(picture.rgba, [150, 100, 100, 255, 200, 200, 200, 255]);
    }
}
