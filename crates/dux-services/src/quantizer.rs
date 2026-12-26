//! The prevalent colours of an image, by splitting its pixels in halves along the widest channel.
//!
//! Ported from src/core/colorquantizer.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::path::PathBuf;

use crate::qt::color::Color;

/// More than any screen has. A rectangle can be far larger than its image.
const MAX_PIXELS: u64 = 1 << 28;

/// RGBA pixels, row by row, whose colours aren't multiplied by their alpha.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u8; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub source: PathBuf,
    /// How often the pixels are split, for up to 2ⁿ colours.
    pub depth: f64,
    /// The part of the image to look at. An empty one is all of it.
    pub image_rect: Option<Rect>,
    /// The size a larger image is brought down to first. Zero leaves it.
    pub rescale_size: u32,
}

/// The colours of a decoded image. Nothing if there are no pixels to look at.
pub fn quantize(mut image: Image, request: &Request) -> Option<Vec<Color>> {
    if image.pixels.len() as u64 != u64::from(image.width) * u64::from(image.height) {
        return None;
    }
    if let Some(rect) = request.image_rect.filter(|r| r.width > 0 && r.height > 0) {
        image = crop(&image, rect)?;
    }
    if request.rescale_size > 0 && image.width.max(image.height) > request.rescale_size {
        image = scale_down(&image, request.rescale_size);
    }
    if image.pixels.is_empty() {
        return None;
    }
    let mut pixels: Vec<_> = image.pixels.iter().filter(|p| p[3] != 0).map(|[r, g, b, _]| [*r, *g, *b]).collect();
    let mut colors = Vec::new();
    split(&mut pixels, 0.0, request.depth, &mut colors);
    Some(colors)
}

/// What reaches out of the image is transparent.
fn crop(image: &Image, rect: Rect) -> Option<Image> {
    let (width, height) = (rect.width as u32, rect.height as u32);
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let pixel = |x: i64, y: i64| {
        let inside = (0..i64::from(image.width)).contains(&x) && (0..i64::from(image.height)).contains(&y);
        if inside { image.pixels[y as usize * image.width as usize + x as usize] } else { [0; 4] }
    };
    let (left, top) = (i64::from(rect.x), i64::from(rect.y));
    let rows = top..top + i64::from(height);
    let pixels = rows.flat_map(|y| (left..left + i64::from(width)).map(move |x| (x, y))).map(|(x, y)| pixel(x, y));
    Some(Image { width, height, pixels: pixels.collect() })
}

/// Fits the image into a square, keeping its aspect ratio. Every pixel is the average of the area it covers.
fn scale_down(image: &Image, size: u32) -> Image {
    let (from_width, from_height) = (u64::from(image.width), u64::from(image.height));
    let size = u64::from(size);
    let fitted = size * from_width / from_height;
    let (width, height) = if fitted <= size { (fitted, size) } else { (size, size * from_height / from_width) };
    let (width, height) = (width.max(1) as usize, height.max(1) as usize);

    let columns = coverage(image.width as usize, width);
    let mut sums = vec![[0f32; 4]; width * height];
    for (y, row_shares) in coverage(image.height as usize, height).iter().enumerate() {
        let source = &image.pixels[y * image.width as usize..][..image.width as usize];
        let mut row = vec![[0f32; 4]; width];
        for (pixel, shares) in source.iter().zip(&columns) {
            let [r, g, b, a] = pixel.map(f32::from);
            // Transparent pixels must not add their colour.
            let premultiplied = [r * a, g * a, b * a, a];
            for (x, share) in shares {
                for (sum, value) in row[*x].iter_mut().zip(premultiplied) {
                    *sum += value * share;
                }
            }
        }
        for (target, share) in row_shares {
            for (sums, row) in sums[target * width..][..width].iter_mut().zip(&row) {
                for (sum, value) in sums.iter_mut().zip(row) {
                    *sum += value * share;
                }
            }
        }
    }
    let pixels = sums.iter().map(|&[r, g, b, a]| {
        let alpha = a.round() as u8;
        if alpha == 0 { [0; 4] } else { [r / a, g / a, b / a, a].map(|v| v.round() as u8) }
    });
    Image { width: width as u32, height: height as u32, pixels: pixels.collect() }
}

/// For each source position, the targets it falls on and its share in each.
fn coverage(from: usize, to: usize) -> Vec<Vec<(usize, f32)>> {
    let step = to as f64 / from as f64;
    let shares = |i: usize| {
        let (start, end) = (i as f64 * step, (i + 1) as f64 * step);
        let targets = start as usize..=(end as usize).min(to - 1);
        let share = move |t: usize| (end.min((t + 1) as f64) - start.max(t as f64)) as f32;
        targets.map(move |t| (t, share(t))).filter(|(_, share)| *share > 0.0).collect()
    };
    (0..from).map(shares).collect()
}

fn split(pixels: &mut [[u8; 3]], depth: f64, max_depth: f64, colors: &mut Vec<Color>) {
    if pixels.is_empty() {
        return;
    }
    // A single pixel stays the same however often it is split.
    if depth >= max_depth || pixels.len() == 1 {
        let average = |channel: usize| {
            let total: u64 = pixels.iter().map(|p| u64::from(p[channel])).sum();
            (total as f64 / pixels.len() as f64).round() as u8
        };
        colors.push(Color::rgb(average(0), average(1), average(2)));
        return;
    }
    let range = |channel: usize| {
        let values = pixels.iter().map(|p| p[channel]);
        values.clone().max().unwrap_or(0) - values.min().unwrap_or(0)
    };
    let ranges = [range(0), range(1), range(2)];
    // Red before green before blue if they are as wide.
    let widest = (0..3).rev().max_by_key(|c| ranges[*c]).unwrap_or(0);
    pixels.sort_by_key(|p| p[widest]);
    let (left, right) = pixels.split_at_mut(pixels.len() / 2);
    split(left, depth + 1.0, max_depth, colors);
    split(right, depth + 1.0, max_depth, colors);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, pixels: &[[u8; 4]]) -> Image {
        Image { width, height: pixels.len() as u32 / width, pixels: pixels.to_vec() }
    }

    fn colors(image: &Image, request: &Request) -> Option<Vec<[u8; 3]>> {
        let colors = quantize(image.clone(), request)?;
        Some(colors.iter().map(|c| [c.r, c.g, c.b]).collect())
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const CLEAR: [u8; 4] = [9, 9, 9, 0];

    #[test]
    fn splits_along_the_widest_channel() {
        let source = image(3, &[RED, [250, 0, 0, 255], BLUE, [0, 0, 251, 1], CLEAR, CLEAR]);
        let depth = |depth| colors(&source, &Request { depth, ..Default::default() }).unwrap();
        assert_eq!(depth(0.0), [[126, 0, 127]]);
        assert_eq!(depth(1.0), [[0, 0, 253], [253, 0, 0]]);
        // Between two whole depths, the next one is reached.
        assert_eq!(depth(0.5), depth(1.0));
        assert_eq!(depth(2.0).len(), 4);
        assert_eq!(depth(1e300).len(), 4);
        assert_eq!(depth(f64::NAN).len(), 4);
    }

    #[test]
    fn crops_first() {
        let source = image(2, &[RED, BLUE, RED, BLUE]);
        let rect = |x, y, width, height| {
            let image_rect = Some(Rect { x, y, width, height });
            colors(&source, &Request { image_rect, ..Default::default() })
        };
        assert_eq!(rect(1, 0, 1, 2), Some(vec![[0, 0, 255]]));
        assert_eq!(rect(-5, -5, 6, 6), Some(vec![[255, 0, 0]]));
        assert_eq!(rect(50, 0, 1, 1), Some(vec![]));
        assert_eq!(rect(0, 0, 0, 0), Some(vec![[128, 0, 128]]));
        assert_eq!(rect(0, 0, i32::MAX, i32::MAX), None);
        assert_eq!(colors(&Image::default(), &Request::default()), None);
    }

    #[test]
    fn scales_by_area() {
        let source = image(4, &[RED, RED, BLUE, CLEAR, RED, RED, BLUE, CLEAR]);
        let half = scale_down(&source, 2);
        assert_eq!((half.width, half.height), (2, 1));
        assert_eq!(half.pixels, [RED, [0, 0, 255, 128]]);
        let third = scale_down(&source, 3);
        assert_eq!((third.width, third.height), (3, 1));
        assert_eq!(third.pixels[0], RED);
        let thin = scale_down(&image(1, &[RED; 100]), 10);
        assert_eq!((thin.width, thin.height, thin.pixels[9]), (1, 10, RED));
    }
}
