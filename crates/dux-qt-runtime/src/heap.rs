//! Return free pages from all glibc arenas after a burst of allocations.
//! Ported from src/core/generation.cpp of dux-qt-runtime (LGPL-3.0-only).
#![allow(unsafe_code)]

// SAFETY: glibc locks its arenas itself, and the call only gives back pages that are free in the allocator.
unsafe extern "C" {
    safe fn malloc_trim(pad: usize) -> std::ffi::c_int;
}

pub fn trim() {
    if std::env::var_os("DUX_COUNT_FRAMES").is_some() {
        let line = format!("dux-trim {}\n", std::thread::current().name().unwrap_or("unnamed"));
        let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
    }
    malloc_trim(0);
}

/// Bytes handed out by malloc and not freed yet, those in mappings of their own included.
#[cfg(feature = "census")]
pub fn in_use() -> usize {
    #[repr(C)]
    #[derive(Default)]
    struct Mallinfo2 {
        arena: usize,
        ordblks: usize,
        smblks: usize,
        hblks: usize,
        hblkhd: usize,
        usmblks: usize,
        fsmblks: usize,
        uordblks: usize,
        fordblks: usize,
        keepcost: usize,
    }
    unsafe extern "C" {
        fn mallinfo2() -> Mallinfo2;
    }
    // SAFETY: glibc has it since 2.33, it takes nothing and returns the ten numbers above by value.
    let info = unsafe { mallinfo2() };
    info.uordblks + info.hblkhd
}
