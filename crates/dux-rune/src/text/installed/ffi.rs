//! What Rune doesn't ask fontconfig for: one reading of fonts.conf instead of two, and the fonts of single characters.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, OsStr, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::OnceLock;

use libloading::Library;

/// Rune loads a config of its own, which it hands to every call that takes one. `FcDefaultSubstitute` takes none, and
/// since fontconfig 2.16 it loads the current one for it, though all it wants of it is the environment's language and
/// the program's name. So the current one is made an empty one, before anything asks for it.
pub fn spare_the_current_config() {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        // SAFETY: the library Rune loads as well, whose initializers have no requirements.
        let library = unsafe { Library::new("libfontconfig.so.1") }.ok()?;
        // SAFETY: its signature in fontconfig.h.
        let create = unsafe { library.get::<unsafe extern "C" fn() -> *mut c_void>(b"FcConfigCreate\0") }.ok()?;
        // SAFETY: the same.
        let set = unsafe { library.get::<unsafe extern "C" fn(*mut c_void) -> c_int>(b"FcConfigSetCurrent\0") }.ok()?;
        // SAFETY: it takes nothing.
        let config = unsafe { create() };
        // SAFETY: the config is a new one, or null, which is allowed. It isn't freed: whether the library took a
        // reference depends on its version.
        unsafe { set(config) };
        Some(library)
    });
}

/// `FcFontSet` of fontconfig.h.
#[repr(C)]
struct FontSet {
    count: c_int,
    _allocated: c_int,
    fonts: *mut *mut c_void,
}

type Ptr = *mut c_void;
type Unary = unsafe extern "C" fn(Ptr);

// Loading fonts.conf and walking the font caches for every new icon stalls the first layout.
pub(super) struct Config {
    library: Library,
    handle: std::ptr::NonNull<c_void>,
    destroy: Unary,
}

impl Config {
    pub(super) fn load() -> Option<Self> {
        spare_the_current_config();
        // SAFETY: the same system library Rune uses. Its initializers have no requirements.
        let library = unsafe { Library::new("libfontconfig.so.1") }.ok()?;
        // SAFETY: signatures from fontconfig.h. The library outlives both calls.
        let load = unsafe { library.get::<unsafe extern "C" fn() -> Ptr>(b"FcInitLoadConfigAndFonts\0") }.ok()?;
        // SAFETY: as above.
        let destroy = *unsafe { library.get::<Unary>(b"FcConfigDestroy\0") }.ok()?;
        // SAFETY: takes no arguments and returns an owned config or null.
        let handle = std::ptr::NonNull::new(unsafe { load() })?;
        Some(Self { library, handle, destroy })
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        // SAFETY: this thread owns the config and the library remains loaded until after drop.
        unsafe { (self.destroy)(self.handle.as_ptr()) };
    }
}

#[expect(clippy::multiple_unsafe_ops_per_block, reason = "the library's handles are made, checked and freed together")]
pub(super) fn find(config: &Config, family: &str, chars: &[char]) -> Option<Vec<Option<(PathBuf, u32)>>> {
    let family = CString::new(family).ok()?;
    let lib = &config.library;
    // SAFETY: all of them have their signatures in fontconfig.h, whose FcChar8 is a byte and FcChar32 a u32.
    let (create, add, substitute, defaults, sort) = unsafe {
        (
            lib.get::<unsafe extern "C" fn() -> Ptr>(b"FcPatternCreate\0").ok()?,
            lib.get::<unsafe extern "C" fn(Ptr, *const c_char, *const c_char) -> c_int>(b"FcPatternAddString\0")
                .ok()?,
            lib.get::<unsafe extern "C" fn(Ptr, Ptr, c_int) -> c_int>(b"FcConfigSubstitute\0").ok()?,
            lib.get::<Unary>(b"FcDefaultSubstitute\0").ok()?,
            lib.get::<unsafe extern "C" fn(Ptr, Ptr, c_int, *mut Ptr, *mut c_int) -> *mut FontSet>(b"FcFontSort\0")
                .ok()?,
        )
    };
    // SAFETY: the same.
    let (charset, has, string, integer) = unsafe {
        (
            lib.get::<unsafe extern "C" fn(Ptr, *const c_char, c_int, *mut Ptr) -> c_int>(b"FcPatternGetCharSet\0")
                .ok()?,
            lib.get::<unsafe extern "C" fn(Ptr, u32) -> c_int>(b"FcCharSetHasChar\0").ok()?,
            lib.get::<unsafe extern "C" fn(Ptr, *const c_char, c_int, *mut *const c_char) -> c_int>(
                b"FcPatternGetString\0",
            )
            .ok()?,
            lib.get::<unsafe extern "C" fn(Ptr, *const c_char, c_int, *mut c_int) -> c_int>(b"FcPatternGetInteger\0")
                .ok()?,
        )
    };
    // SAFETY: the same.
    let (drop_set, drop_pattern) = unsafe {
        (
            lib.get::<unsafe extern "C" fn(*mut FontSet)>(b"FcFontSetDestroy\0").ok()?,
            lib.get::<Unary>(b"FcPatternDestroy\0").ok()?,
        )
    };

    let mut out = vec![None; chars.len()];
    // SAFETY: the borrowed config outlives the pattern and set, both checked and destroyed here.
    // Charsets and strings belong to the set's patterns. `count` is the length of `fonts`.
    unsafe {
        let config = config.handle.as_ptr();
        let pattern = create();
        if !pattern.is_null() {
            add(pattern, c"family".as_ptr(), family.as_ptr());
            substitute(config, pattern, 0);
            defaults(pattern);
            let mut result = 0;
            let set = sort(config, pattern, 0, null_mut(), &mut result);
            if !set.is_null() {
                for i in 0..usize::try_from((*set).count).unwrap_or(0) {
                    if out.iter().all(Option::is_some) {
                        break;
                    }
                    let font = *(*set).fonts.add(i);
                    let (mut chars_of, mut file, mut index) = (null_mut(), std::ptr::null(), 0);
                    if charset(font, c"charset".as_ptr(), 0, &mut chars_of) != 0
                        || string(font, c"file".as_ptr(), 0, &mut file) != 0
                    {
                        continue;
                    }
                    integer(font, c"index".as_ptr(), 0, &mut index);
                    for (at, &ch) in out.iter_mut().zip(chars).filter(|(at, _)| at.is_none()) {
                        if has(chars_of, ch as u32) != 0 {
                            let path = PathBuf::from(OsStr::from_bytes(CStr::from_ptr(file).to_bytes()));
                            // The upper half numbers a named instance.
                            *at = Some((path, index as u32 & 0xffff));
                        }
                    }
                }
                drop_set(set);
            }
            drop_pattern(pattern);
        }
    }
    Some(out)
}
