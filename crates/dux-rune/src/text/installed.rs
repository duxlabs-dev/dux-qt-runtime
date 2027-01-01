//! What fontconfig makes of no family and of `monospace`, which Qt leaves to it.

#[cfg(target_os = "linux")]
mod ffi;

/// Begins to read what is installed and its settings on other threads. Text that needs them before they are there waits.
#[cfg(target_os = "linux")]
pub fn warm_up() {
    if crate::small::is_small() {
        return;
    }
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

#[derive(Default)]
pub struct Fallback {
    #[cfg(target_os = "linux")]
    config: Option<ffi::Config>,
}

impl Fallback {
    /// The font of each character in family preference order, and its index in the file.
    #[cfg(target_os = "linux")]
    pub fn fonts_of(&mut self, family: &str, chars: &[char]) -> Vec<Option<(rune_text::FontBlob, u32)>> {
        if self.config.is_none() {
            self.config = ffi::Config::load();
        }
        let Some(files) = self.config.as_ref().and_then(|c| ffi::find(c, family, chars)) else {
            return vec![None; chars.len()];
        };
        files
            .into_iter()
            .map(|file| {
                let (path, index) = file?;
                let blob = rune_text::fonts::system_fonts::blobs::load_blob(&path)?;
                Some((blob, index))
            })
            .collect()
    }

    /// Rune asks the other platforms for single characters itself.
    #[cfg(not(target_os = "linux"))]
    pub fn fonts_of(&mut self, _: &str, chars: &[char]) -> Vec<Option<(rune_text::FontBlob, u32)>> {
        vec![None; chars.len()]
    }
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

#[cfg(all(test, target_os = "linux"))]
#[test]
fn fallback_keeps_family_order_and_missing_glyphs_between_lookups() {
    let mut shared = Fallback::default();
    let chars = ['A', '\u{e0b0}', '\u{f013}', '\u{10ffff}'];
    for family in ["sans-serif", "monospace", "serif"] {
        let expected = Fallback::default().fonts_of(family, &chars);
        for (ch, font) in chars.into_iter().zip(expected) {
            let actual = shared.fonts_of(family, &[ch]).pop().unwrap();
            match (actual, font) {
                (Some((a, i)), Some((b, j))) => assert!(i == j && a.data() == b.data(), "{family} {ch:?}"),
                (None, None) => {}
                _ => panic!("coverage changed for {family} {ch:?}"),
            }
        }
    }
}
