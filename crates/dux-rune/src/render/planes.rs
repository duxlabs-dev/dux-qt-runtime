//! Pictures of a video as decoders leave them: brightness in one texture, colour at half its size in another.

use dux_scene::Hdr;
#[cfg(any(test, target_os = "linux", target_os = "macos"))]
use dux_scene::YuvMatrix;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use rune_media_surface::native_surface::{ColorInfo, Format, Matrix, Transfer};

/// How many bits a channel has. Of ten, they are the upper ones of 16.
#[cfg_attr(not(any(test, target_os = "linux", target_os = "macos")), expect(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Depth {
    Eight,
    Ten,
}

#[cfg(any(target_os = "linux", test))]
impl Depth {
    /// Of the textures for brightness and colour.
    pub fn formats(self) -> [rune_gpu::TextureFormat; 2] {
        use rune_gpu::TextureFormat as F;
        match self {
            Self::Eight => [F::R8Unorm, F::Rg8Unorm],
            Self::Ten => [F::R16Unorm, F::Rg16Unorm],
        }
    }
}

/// How `quad.wgsl` gets RGB out of the two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Planes {
    /// Where black is, and what brings white to 1.
    pub luma: [f32; 2],
    /// What V adds to red, U to green, V to green and U to blue.
    pub chroma: [f32; 4],
    /// Tells where no colour is.
    pub depth: Depth,
    /// For `hdr.wgsl`, where it isn't `None`.
    pub hdr: Option<Hdr>,
}

/// The colours stay in the video's own transfer and gamut, as they do in Qt, unless [`Planes::hdr`] is set.
#[cfg(any(test, target_os = "linux", target_os = "macos"))]
pub(crate) fn planes_of(depth: Depth, full_range: bool, matrix: YuvMatrix) -> Planes {
    // A step of the 256 that the standards count in, and the most a channel can be.
    let (step, most) = match depth {
        Depth::Eight => (1.0, 255.0),
        Depth::Ten => (256.0, 65535.0),
    };
    let ends = if depth == Depth::Ten { 65472.0 } else { 255.0 };
    let (luma, reach) = if full_range {
        ([0.0, most / ends], most / ends)
    } else {
        ([16.0 * step / most, most / (219.0 * step)], most / (224.0 * step))
    };
    let (r, b) = match matrix {
        YuvMatrix::Bt601 => (0.299, 0.114),
        YuvMatrix::Bt709 => (0.2126, 0.0722),
        YuvMatrix::Bt2020 => (0.2627, 0.0593),
    };
    let (g, red, blue) = (1.0 - r - b, 2.0 * (1.0 - r), 2.0 * (1.0 - b));
    Planes { luma, chroma: [red, -b * blue / g, -r * red / g, blue].map(|v: f32| v * reach), depth, hdr: None }
}

/// `None` for a picture in one texture, which needs nothing.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn planes(format: Format, color: ColorInfo) -> Result<Option<Planes>, String> {
    let full_range = match format {
        Format::Bgra | Format::Rgbx | Format::Bgrx => return Ok(None),
        Format::Nv12Video => false,
        Format::Nv12Full => true,
        other => return Err(format!("pictures in {other:?} aren't drawn")),
    };
    if matches!(color.transfer, Transfer::Pq | Transfer::Hlg) {
        return Err("pictures in HDR aren't drawn".into());
    }
    let matrix = match color.matrix {
        Matrix::Bt601 => YuvMatrix::Bt601,
        Matrix::Bt709 => YuvMatrix::Bt709,
        Matrix::Bt2020 => YuvMatrix::Bt2020,
    };
    Ok(Some(planes_of(Depth::Eight, full_range, matrix)))
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[test]
fn white_red_and_blue_come_out_as_they_went_in() {
    let color = |matrix| ColorInfo { matrix, ..Default::default() };
    // Y, U and V of 8 bits as the standards have them.
    for (format, matrix, yuv, want) in [
        (Format::Nv12Video, Matrix::Bt709, [235, 128, 128], [255, 255, 255]),
        (Format::Nv12Video, Matrix::Bt709, [63, 102, 240], [255, 0, 0]),
        (Format::Nv12Video, Matrix::Bt601, [81, 90, 240], [255, 0, 0]),
        (Format::Nv12Video, Matrix::Bt709, [32, 240, 118], [0, 0, 255]),
        (Format::Nv12Full, Matrix::Bt601, [150, 44, 21], [0, 255, 0]),
    ] {
        let p = planes(format, color(matrix)).unwrap().unwrap();
        let [y, u, v] = yuv.map(|v: u8| f32::from(v) / 255.0);
        let (y, u, v) = ((y - p.luma[0]) * p.luma[1], u - 128.0 / 255.0, v - 128.0 / 255.0);
        let c = p.chroma;
        let rgb = [y + c[0] * v, y + c[1] * u + c[2] * v, y + c[3] * u];
        for (got, want) in rgb.into_iter().zip(want) {
            assert!((got * 255.0 - want as f32).abs() < 2.5, "{format:?} {matrix:?}: {rgb:?}");
        }
    }
    assert_eq!(planes(Format::Bgra, color(Matrix::Bt709)), Ok(None));
    let hdr = ColorInfo { transfer: Transfer::Pq, ..Default::default() };
    assert!(planes(Format::Nv12Video, hdr).is_err() && planes(Format::P010Video, Default::default()).is_err());
}
