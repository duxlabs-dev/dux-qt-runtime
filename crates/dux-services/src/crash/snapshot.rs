//! What a crashed process leaves behind for the reporter.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;

use rustix::fs::{Mode, OFlags};

/// As much of the stack as is saved. The calls that led to a crash are at its end.
const STACK: u64 = 1024 * 1024;
/// How far above the stack pointer the stack may begin. Below that it has run out.
const GUARD: u64 = 128 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Registers {
    pub pc: u64,
    pub sp: u64,
    /// The frame pointer.
    pub fp: u64,
    /// The link register, where there is one.
    pub lr: u64,
}

/// In the file, the saved part of the stack and /proc/self/maps follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub signal: u64,
    /// The address a fault is about. Nothing if the signal was sent.
    pub address: Option<u64>,
    pub registers: Registers,
    pub stack_start: u64,
    pub stack_size: u64,
    /// The process that dumps core.
    pub core: i64,
    pub reporter: i64,
}

const FIELDS: usize = 11;
const SIZE: usize = FIELDS * 8;

impl Snapshot {
    /// Writes all but the memory. For use in the signal handler.
    pub fn save(&self, file: &File, at: u64) {
        let Self { signal, address, registers: r, stack_start, stack_size, core, reporter } = *self;
        let (core, reporter) = (core as u64, reporter as u64);
        let fields: [u64; FIELDS] = [
            signal,
            address.is_some().into(),
            address.unwrap_or(0),
            r.pc,
            r.sp,
            r.fp,
            r.lr,
            stack_start,
            stack_size,
            core,
            reporter,
        ];
        let mut data = [0; SIZE];
        for (bytes, field) in data.as_chunks_mut().0.iter_mut().zip(fields) {
            *bytes = field.to_ne_bytes();
        }
        _ = file.write_all_at(&data, at);
    }

    /// Writes the stack of this thread and what is mapped where, and then the rest. For use in the signal handler.
    pub fn save_memory(&mut self, file: &File, at: u64) {
        let open = |path| rustix::fs::open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty());
        let memory = at + SIZE as u64;
        let mut buffer = [0; 1024];
        // Reading memory as a file gives an error where there is none.
        if let Ok(own) = open(c"/proc/self/mem").map(File::from) {
            let sp = self.registers.sp;
            self.stack_start = sp;
            while self.stack_size < STACK {
                match own.read_at(&mut buffer, self.stack_start.saturating_add(self.stack_size)) {
                    Ok(length @ 1..) => {
                        _ = file.write_all_at(&buffer[..length], memory + self.stack_size);
                        self.stack_size += length as u64;
                    }
                    _ if self.stack_size == 0 && self.stack_start.wrapping_sub(sp) < GUARD => {
                        self.stack_start = (self.stack_start | 0xfff).wrapping_add(1);
                    }
                    _ => break,
                }
            }
        }
        if let Ok(maps) = open(c"/proc/self/maps") {
            let mut end = memory + self.stack_size;
            while let Ok(length @ 1..) = rustix::io::read(&maps, &mut buffer) {
                _ = file.write_all_at(&buffer[..length], end);
                end += length as u64;
            }
        }
        self.save(file, at);
    }

    /// The snapshot, the stack and the maps.
    pub fn read(data: &[u8]) -> io::Result<(Self, &[u8], &str)> {
        let cut = || io::Error::from(io::ErrorKind::UnexpectedEof);
        let (header, memory) = data.split_at_checked(SIZE).ok_or_else(cut)?;
        let mut fields = [0; FIELDS];
        for (field, bytes) in fields.iter_mut().zip(header.as_chunks().0) {
            *field = u64::from_ne_bytes(*bytes);
        }
        let [signal, fault, address, pc, sp, fp, lr, stack_start, stack_size, core, reporter] = fields;
        let address = (fault != 0).then_some(address);
        let registers = Registers { pc, sp, fp, lr };
        let (core, reporter) = (core as i64, reporter as i64);
        let snapshot = Self { signal, address, registers, stack_start, stack_size, core, reporter };
        let (stack, maps) = memory.split_at_checked(stack_size as usize).ok_or_else(cut)?;
        // A name that isn't UTF-8 only costs what comes after it.
        let valid = maps.utf8_chunks().next().map_or("", |chunk| chunk.valid());
        Ok((snapshot, stack, valid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_reads_back() {
        let file = File::from(rustix::fs::memfd_create(c"test", rustix::fs::MemfdFlags::CLOEXEC).unwrap());
        let local = *b"on the stack of this very thread";
        let sp = std::hint::black_box(&local).as_ptr() as u64;
        let registers = Registers { pc: 1, sp, fp: 3, lr: 4 };
        let mut saved = Snapshot { signal: 11, address: Some(u64::MAX), registers, core: -1, ..Default::default() };
        saved.save_memory(&file, 5);
        let mut data = vec![0; file.metadata().unwrap().len() as usize];
        file.read_exact_at(&mut data, 0).unwrap();
        let (read, stack, maps) = Snapshot::read(&data[5..]).unwrap();
        assert_eq!(read, saved);
        assert!(stack.starts_with(&local) && stack.len() as u64 == read.stack_size);
        assert!(maps.contains("[stack]") && maps.ends_with('\n'), "{maps}");
        assert!((0..SIZE).all(|length| Snapshot::read(&data[5..][..length]).is_err()));
    }

    #[test]
    fn the_stack_may_begin_above_its_pointer() {
        let file = File::from(rustix::fs::memfd_create(c"test", rustix::fs::MemfdFlags::CLOEXEC).unwrap());
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        let line = maps.lines().find(|line| line.ends_with("[stack]")).unwrap();
        let start = u64::from_str_radix(line.split('-').next().unwrap(), 16).unwrap();
        let mut saved = Snapshot::default();
        saved.registers.sp = start - 100;
        saved.save_memory(&file, 0);
        // Another thread may have made it grow since.
        assert!(saved.stack_size > 0 && saved.stack_start <= start, "{saved:x?}");
    }
}
