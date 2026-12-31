//! Icons: which file an `image://icon/` URL means, the index of the best file for each name, and the colour of
//! symbolic ones.

mod index;
mod recolor;
mod request;
mod theme;

pub use index::{Event, IconThemeIndex};
pub use recolor::recolor_svg;
pub use request::{IconRequest, URL_PREFIX, icon_url};
pub use theme::{IconLookup, IconPaths, ThemeIcon};

use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use crate::qt::path;

/// The size drawn for a request that names none, in logical pixels.
pub const DEFAULT_SIZE: u32 = 100;

/// A file to draw an icon from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconFile {
    pub path: PathBuf,
    /// The colour for [`recolor_svg`]. Only theme icons take one, not files named by a path.
    pub color: Option<String>,
}

impl IconFile {
    /// What to decode. An SVG that takes the colour has it.
    pub fn read(&self) -> std::io::Result<Vec<u8>> {
        let data = read(&self.path, MOST)?;
        let color = self.color.as_deref().filter(|_| self.path.extension().is_some_and(|e| e == "svg"));
        Ok(color.and_then(|color| recolor_svg(&data, color)).unwrap_or(data))
    }
}

/// As for any `Image`.
const MOST: u64 = 256 << 20;

/// Reads a file of at most so many bytes. A pipe would wait for its writer, and a device may have no end.
fn read(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let check = |file: &fs::Metadata| match file.is_file() && file.len() <= most {
        true => Ok(file.len()),
        false => Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file, or too large")),
    };
    check(&fs::metadata(path)?)?;
    let mut options = fs::File::options();
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt as _;
        // Another file may have taken its place since.
        options.custom_flags((OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32);
    }
    let file = options.read(true).open(path)?;
    let mut data = Vec::with_capacity(check(&file.metadata()?)? as usize + 1);
    file.take(most + 1).read_to_end(&mut data)?;
    if data.len() as u64 > most { Err(io::ErrorKind::FileTooLarge.into()) } else { Ok(data) }
}

/// The files that can answer a request, for a size in logical pixels at a whole scale factor. The first one that
/// decodes is drawn, or [`missing_icon`] if none does.
///
/// Raster files are never drawn larger than they are, and vectors keep their aspect ratio within the size.
pub fn icon_files(lookup: &IconLookup, request: &IconRequest, size: u32, scale: u32) -> Vec<IconFile> {
    let mut files = Vec::new();
    for name in [&request.icon, &request.fallback] {
        if path::is_absolute(name) {
            files.extend(with_extension(Path::new(name)).map(|path| IconFile { path, color: None }));
        } else if let Some(icon) = lookup.icon(name) {
            let color = request.color.clone().filter(|_| lookup.is_valid());
            files.push(IconFile { path: icon.file(size, scale).to_owned(), color });
            // A theme icon that doesn't decode has no replacement.
            return files;
        }
    }
    if let Some(dir) = &request.path {
        let name = request.icon.rsplit('/').next().unwrap_or_default();
        let root = if path::is_absolute(dir) { "" } else { "/" };
        let file = with_extension(Path::new(&format!("{root}{dir}/{name}")));
        files.extend(file.map(|path| IconFile { path, color: None }));
    }
    files
}

/// Tray icons are often named without their extension, which Qt then tries in this order.
fn with_extension(path: &Path) -> Option<PathBuf> {
    const EXTENSIONS: [&str; 15] =
        ["bmp", "cur", "gif", "ico", "jfif", "jpeg", "jpg", "pbm", "pgm", "png", "ppm", "svg", "svgz", "xbm", "xpm"];
    if path.is_file() {
        return Some(path.to_owned());
    }
    let name = path.to_str()?;
    EXTENSIONS.iter().map(|e| PathBuf::from(format!("{name}.{e}"))).find(|p| p.is_file())
}

/// Stands in for an icon that can't be drawn: a chequerboard of black and purple. RGBA bytes, with their width and
/// height, which are even.
pub fn missing_icon(width: u32, height: u32) -> (u32, u32, Vec<u8>) {
    let even = |length: u32| (length + length % 2).max(2);
    let (width, height) = (even(width), even(height));
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x < width / 2) != (y < height / 2)));
    let colors = pixels.flat_map(|purple| if purple { [0xd9, 0x00, 0xd8, 0xff] } else { [0, 0, 0, 0xff] });
    (width, height, colors.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_icons_are_chequered() {
        let (width, height, pixels) = missing_icon(3, 0);
        assert_eq!((width, height, pixels.len()), (4, 2, 32));
        let purple: Vec<bool> = pixels.chunks(4).map(|p| p[0] != 0).collect();
        assert_eq!(purple, [false, false, true, true, true, true, false, false]);
    }
}
