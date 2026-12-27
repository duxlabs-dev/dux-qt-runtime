//! Font files as pages of the system's cache, which costs no memory of our own and only what is read of them.

#![allow(unsafe_code)]

use std::fs::File;
use std::io;

use memmap2::Mmap;

pub fn map(file: &File) -> io::Result<Mmap> {
    // SAFETY: the bytes must not change while they are mapped. Fonts are installed by writing a new file in place of the
    // old one, which leaves this one as it is. Every program that shows text relies on that.
    unsafe { Mmap::map(file) }
}
