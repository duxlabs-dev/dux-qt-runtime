//! What fontconfig makes of no family and of `monospace`, which Qt leaves to it.

#[cfg(target_os = "linux")]
mod ffi;

/// Begins to read what is installed and its settings on other threads. Text that needs them before they are there waits.
#[cfg(target_os = "linux")]
pub fn warm_up() {
    // Without a thread they are read when they are needed.
    let begin = |read: fn()| _ = std::thread::Builder::new().name("fonts".into()).spawn(read);
    begin(preferences::warm_up);
    begin(|| _ = default_family());
}

#[cfg(not(target_os = "linux"))]
pub fn warm_up() {}

#[cfg(target_os = "linux")]
pub fn default_family() -> Option<&'static str> {
    use rune_font::FontRef;
    use rune_text::fonts::system_fonts::{blobs, fontconfig};
    use std::sync::OnceLock;

    static NAME: OnceLock<Option<String>> = OnceLock::new();
    let find = || {
        ffi::spare_the_current_config();
        let files = fontconfig::fallback_family_files(&['a'], None);
        let blob = blobs::load_blob(files.first()?)?;
        let names = FontRef::from_index(blob.data(), 0).ok()?.name().ok()?;
        [16, 1].into_iter().find_map(|i| names.get(i).map(|n| n.to_string()).filter(|n| !n.is_empty()))
    };
    NAME.get_or_init(find).as_deref()
}

#[cfg(target_os = "linux")]
pub fn monospace() -> Option<String> {
    ffi::spare_the_current_config();
    rune_text::fonts::system_fonts::fontconfig::monospace().map(|m| m.0)
}

/// The font of each of `chars` for a text in `family`, and its index in the file.
#[cfg(target_os = "linux")]
pub fn fonts_of(family: &str, chars: &[char]) -> Vec<Option<(rune_text::FontBlob, u32)>> {
    let load = |(path, index): (std::path::PathBuf, u32)| {
        let blob = rune_text::fonts::system_fonts::blobs::load_blob(&path)?;
        Some((blob, index))
    };
    ffi::fonts_of(family, chars).into_iter().map(|found| found.and_then(load)).collect()
}

/// Rune asks the other platforms for single characters itself.
#[cfg(not(target_os = "linux"))]
pub fn fonts_of(_: &str, chars: &[char]) -> Vec<Option<(rune_text::FontBlob, u32)>> {
    vec![None; chars.len()]
}

#[cfg(not(target_os = "linux"))]
pub fn default_family() -> Option<&'static str> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn monospace() -> Option<String> {
    None
}

#[cfg(target_os = "linux")]
pub mod preferences;
