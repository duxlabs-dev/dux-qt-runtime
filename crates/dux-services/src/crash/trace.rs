//! Turns the saved stack of a process into the calls that led to its crash.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs::File;
use std::ops::Range;
use std::os::unix::fs::MetadataExt;

use addr2line::Loader;
use object::{Object, ObjectSection, ObjectSegment, ReadCache};

use super::snapshot::Snapshot;

/// A stack that ran out has many more, all of the same few functions.
const FRAMES: usize = 256;

/// A line of /proc/self/maps.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mapping<'a> {
    memory: Range<u64>,
    executable: bool,
    offset: u64,
    inode: u64,
    path: &'a str,
}

fn mapping(line: &str) -> Option<Mapping<'_>> {
    let mut rest = line;
    let mut field = || {
        let (field, more) = rest.split_once(' ')?;
        rest = more.trim_start();
        Some(field)
    };
    let hex = |text| u64::from_str_radix(text, 16).ok();
    let (start, end) = field()?.split_once('-')?;
    let memory = hex(start)?..hex(end)?;
    let executable = field()?.contains('x');
    let offset = hex(field()?)?;
    field()?;
    let inode = field()?.parse().ok()?;
    Some(Mapping { memory, executable, offset, inode, path: rest })
}

/// A program or library as it was loaded.
struct Module<'a> {
    path: &'a str,
    memory: Range<u64>,
    /// What to add to an address in the file for the one in memory.
    bias: u64,
    /// Nothing if the file was replaced since, or can't be read.
    image: Option<Image>,
    symbols: Option<Loader>,
}

struct Image {
    text: Option<Range<u64>>,
    header: Section,
    frames: Section,
}

type Section = Option<(Range<u64>, Vec<u8>)>;

impl<'a> Module<'a> {
    fn load(mappings: &[Mapping<'a>]) -> Option<Self> {
        let first = mappings.first()?;
        let start = mappings.iter().map(|m| m.memory.start).min()?;
        let end = mappings.iter().map(|m| m.memory.end).max()?;
        let mut module = Self { path: first.path, memory: start..end, bias: start, image: None, symbols: None };
        let opened = File::open(first.path).ok().filter(|f| f.metadata().is_ok_and(|m| m.ino() == first.inode));
        if let Some((image, bias)) = opened.and_then(|file| Image::read(file, mappings)) {
            module.bias = bias;
            module.image = Some(image);
            module.symbols = Loader::new(first.path).ok();
        }
        Some(module)
    }
}

impl Image {
    /// The image, and the bias it was loaded with.
    fn read(file: File, mappings: &[Mapping<'_>]) -> Option<(Self, u64)> {
        let cache = ReadCache::new(file);
        let object = object::File::parse(&cache).ok()?;
        let bias = object.segments().find_map(|segment| {
            let (offset, size) = segment.file_range();
            let mapping = mappings.iter().find(|m| (offset..offset + size.max(1)).contains(&m.offset))?;
            Some(mapping.memory.start.wrapping_sub(mapping.offset - offset).wrapping_sub(segment.address()))
        })?;
        let range = |s: &object::Section<'_, '_, _>| s.address()..s.address() + s.size();
        let section = |name| {
            let section = object.section_by_name(name)?;
            Some((range(&section), section.data().ok()?.to_vec()))
        };
        let image = Self {
            text: object.section_by_name(".text").map(|s| range(&s)),
            header: section(".eh_frame_hdr"),
            frames: section(".eh_frame"),
        };
        Some((image, bias))
    }
}

/// One line for each call, the innermost first.
pub(super) fn stacktrace(snapshot: &Snapshot, stack: &[u8], maps: &str) -> String {
    let mappings: Vec<Mapping<'_>> = maps.lines().filter_map(mapping).collect();
    let mut files: BTreeMap<&str, Vec<Mapping<'_>>> = BTreeMap::new();
    for mapping in mappings.iter().filter(|m| m.path.starts_with('/')) {
        files.entry(mapping.path).or_default().push(mapping.clone());
    }
    files.retain(|_, mappings| mappings.iter().any(|m| m.executable));
    let mut modules: Vec<Module<'_>> = files.values().filter_map(|mappings| Module::load(mappings)).collect();

    let frames = unwind::frames(snapshot, stack, &mappings, &mut modules);
    let mut out = String::new();
    for (index, frame) in frames.iter().enumerate() {
        describe(&mut out, index, *frame, &modules);
    }
    if frames.len() == FRAMES {
        out.push_str("(more calls left out)\n");
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    address: u64,
    /// The address is of the instruction after the call.
    returned: bool,
}

fn describe(out: &mut String, index: usize, frame: Frame, modules: &[Module<'_>]) {
    let Frame { address, returned } = frame;
    _ = write!(out, "#{index:<3} 0x{address:016x}");
    let Some(module) = modules.iter().find(|m| m.memory.contains(&address)) else {
        out.push('\n');
        return;
    };
    let own = address.wrapping_sub(module.bias);
    let probe = own - u64::from(returned && own > 0);

    // The function itself comes last, after those that were inlined into each other there.
    let mut calls = Vec::new();
    let mut found = module.symbols.as_ref().and_then(|s| s.find_frames(probe).ok());
    while let Some(Ok(Some(call))) = found.as_mut().map(|found| found.next()) {
        calls.push((call.function.and_then(|name| Some(name.demangle().ok()?.into_owned())), call.location));
    }
    if calls.is_empty() {
        calls.push((None, None));
    }
    // Without all debug information, the symbol has the better name.
    let symbol = module.symbols.as_ref().and_then(|s| s.find_symbol(probe));
    let symbol = symbol.map(|name| addr2line::demangle_auto(name.into(), None).into_owned());
    let last = calls.len() - 1;
    for (i, (name, location)) in calls.into_iter().enumerate() {
        if i > 0 {
            _ = write!(out, "#{index:<3} {:18}", "(inlined by)");
        }
        let name = symbol.clone().filter(|_| i == last).or(name);
        if let Some(name) = name {
            _ = write!(out, " in {name}");
        }
        match location.and_then(|l| Some((l.file?, l.line, l.column))) {
            Some((file, line, column)) => {
                _ = write!(out, " at {file}");
                for number in [line, column].into_iter().flatten() {
                    _ = write!(out, ":{number}");
                }
            }
            None => _ = write!(out, " at {}+0x{own:x}", module.path),
        }
        out.push('\n');
    }
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
mod unwind {
    use framehop::{CacheNative, ExplicitModuleSectionInfo, FrameAddress, UnwinderNative};

    use super::{FRAMES, Frame, Mapping, Module};
    use crate::crash::snapshot::Snapshot;

    pub fn frames(
        snapshot: &Snapshot,
        stack: &[u8],
        mappings: &[Mapping<'_>],
        modules: &mut [Module<'_>],
    ) -> Vec<Frame> {
        let mut read = |address: u64| {
            let at = usize::try_from(address.checked_sub(snapshot.stack_start).ok_or(())?).map_err(drop)?;
            let bytes = stack.get(at..).and_then(|rest| rest.first_chunk()).ok_or(())?;
            Ok(u64::from_ne_bytes(*bytes))
        };

        let mut unwinder: UnwinderNative<Vec<u8>> = UnwinderNative::new();
        for module in modules {
            let Some(image) = module.image.take() else { continue };
            let (eh_frame_hdr_svma, eh_frame_hdr) = image.header.unzip();
            let (eh_frame_svma, eh_frame) = image.frames.unzip();
            let sections = ExplicitModuleSectionInfo {
                text_svma: image.text,
                eh_frame_hdr_svma,
                eh_frame_hdr,
                eh_frame_svma,
                eh_frame,
                ..Default::default()
            };
            let name = module.path.to_owned();
            unwinder.add_module(framehop::Module::new(name, module.memory.clone(), module.bias, sections));
        }

        let mut registers = snapshot.registers;
        let mut found = Vec::new();
        let executable = |address: u64| mappings.iter().any(|m| m.executable && m.memory.contains(&address));
        let called = !executable(registers.pc);
        if called {
            // A call to where there is no code, and only its caller can be unwound.
            found.push(Frame { address: registers.pc, returned: false });
            if cfg!(target_arch = "x86_64") {
                let Ok(caller) = read(registers.sp) else { return found };
                registers.pc = caller;
                registers.sp += 8;
            } else {
                registers.pc = registers.lr;
            }
        }
        let end = mappings.iter().map(|m| m.memory.end).filter(|end| *end < 1 << 63).max().unwrap_or(u64::MAX);
        let mut cache = CacheNative::<_>::new();
        let mut frames = unwinder.iter_frames(registers.pc, native(&registers, end), &mut cache, &mut read);
        while let (true, Ok(Some(frame))) = (found.len() < FRAMES, frames.next()) {
            let returned = called || matches!(frame, FrameAddress::ReturnAddress(_));
            found.push(Frame { address: frame.address(), returned });
        }
        found
    }

    #[cfg(target_arch = "x86_64")]
    fn native(r: &crate::crash::snapshot::Registers, _end: u64) -> framehop::UnwindRegsNative {
        framehop::UnwindRegsNative::new(r.pc, r.sp, r.fp)
    }

    /// Return addresses may be signed in the bits that no address has.
    #[cfg(target_arch = "aarch64")]
    fn native(r: &crate::crash::snapshot::Registers, end: u64) -> framehop::UnwindRegsNative {
        let mask = framehop::aarch64::PtrAuthMask::from_max_known_address(end);
        framehop::UnwindRegsNative::new_with_ptr_auth_mask(mask, r.lr, r.sp, r.fp)
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
mod unwind {
    use super::{Frame, Mapping, Module};
    use crate::crash::snapshot::Snapshot;

    pub fn frames(_: &Snapshot, _: &[u8], _: &[Mapping<'_>], _: &mut [Module<'_>]) -> Vec<Frame> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_mappings() {
        let line = "aaaab0f60000-aaaab1190000 r-xp 00010000 103:02 4853142                    /usr/bin/with space";
        let found = mapping(line).unwrap();
        assert_eq!(found.memory, 0xaaaab0f60000..0xaaaab1190000);
        assert_eq!((found.executable, found.offset, found.inode), (true, 0x10000, 4853142));
        assert_eq!(found.path, "/usr/bin/with space");
        assert_eq!(mapping("ffff0000-ffff1000 rw-p 00000000 00:00 0 ").unwrap().path, "");
        assert_eq!(mapping("nonsense"), None);
    }
}
