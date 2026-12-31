//! What the last scan found, in the cache. It holds for each root as long as nothing has changed that it depends on, so
//! a start asks for the state of the directories instead of walking them.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::super::theme::catalog::hash;
use super::table::{Extension, File, Table};
use super::walk::{Dependency, Root, State};

/// Goes up with the format.
const VERSION: &str = "icon-index-v2";
/// That of Papirus-Dark has 1 MB.
const LARGEST: u64 = 64 << 20;
/// Kept for themes and lists of directories used before. On NixOS those change with each version of the system.
const MOST_FILES: usize = 8;

/// Whose answer it is. Another build may prefer other files, so it doesn't use those of this one.
#[derive(Hash)]
pub(super) struct Key<'a> {
    pub(super) build: &'a str,
    pub(super) roots: &'a [(&'a str, bool)],
}

impl Key<'_> {
    fn place(&self, cache: &Path) -> PathBuf {
        cache.join("icon-index").join(format!("{:016x}", hash((VERSION, self))))
    }

    /// Covers the key, as two of them may have the same place.
    fn checksum(&self, data: &[u8]) -> u64 {
        hash((VERSION, self, data))
    }
}

/// What still holds of the roots, in their order, and the dependencies that they number.
pub(super) fn read(cache: &Path, key: &Key<'_>) -> (Vec<Option<Root>>, Vec<Dependency>) {
    let roots = key.roots;
    let known = super::super::read(&key.place(cache), LARGEST).ok().and_then(|data| parse(&data, key));
    let Some((found, dependencies)) = known else { return (roots.iter().map(|_| None).collect(), Vec::new()) };
    let holds: Vec<bool> = dependencies.iter().map(Dependency::holds).collect();
    let found = roots.iter().zip(found).map(|((path, _), root)| {
        let same = root.certain
            && root.dependencies.iter().all(|&number| holds[number as usize])
            && Path::new(path).canonicalize().ok() == root.canonical;
        same.then_some(root)
    });
    (found.collect(), dependencies)
}

pub(super) fn write(cache: &Path, key: &Key<'_>, roots: &[Root], dependencies: &[Dependency]) -> io::Result<()> {
    let data = print(key, roots, dependencies).ok_or(io::ErrorKind::InvalidFilename)?;
    let place = key.place(cache);
    let folder = place.parent().unwrap();
    fs::create_dir_all(folder)?;
    crate::replace::write(&place, &data).map(drop)?;
    tidy(folder);
    Ok(())
}

fn tidy(folder: &Path) {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<_> = files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    files.sort_unstable();
    for (_, path) in files.iter().rev().skip(MOST_FILES) {
        _ = fs::remove_file(path);
    }
}

struct Printer(Vec<u8>);

impl Printer {
    fn number(&mut self, number: usize) -> Option<()> {
        self.0.extend(u32::try_from(number).ok()?.to_le_bytes());
        Some(())
    }

    fn text(&mut self, text: &str) -> Option<()> {
        self.number(text.len())?;
        self.0.extend(text.as_bytes());
        Some(())
    }
}

/// Nothing if a path isn't UTF-8.
fn print(key: &Key<'_>, roots: &[Root], dependencies: &[Dependency]) -> Option<Vec<u8>> {
    // Only those still in use, with new numbers.
    let mut numbers = vec![None; dependencies.len()];
    let mut used = Vec::new();
    for &number in roots.iter().flat_map(|root| &root.dependencies) {
        numbers[number as usize].get_or_insert_with(|| {
            used.push(&dependencies[number as usize]);
            used.len() - 1
        });
    }

    // The checksum comes last.
    let mut out = Printer(vec![0; 8]);
    out.number(used.len())?;
    for Dependency { path, state } in used {
        let (kind, state) = match state {
            State::Read(stamp) => (0, stamp),
            State::Entry(state) => (1, state),
        };
        out.0.push(kind);
        out.0.extend(state.to_le_bytes());
        out.text(path.to_str()?)?;
    }
    for root in roots {
        out.0.push(u8::from(root.certain));
        out.0.push(u8::from(root.canonical.is_some()));
        if let Some(path) = &root.canonical {
            out.text(path.to_str()?)?;
        }
        out.number(root.dependencies.len())?;
        for &number in &root.dependencies {
            out.number(numbers[number as usize]?)?;
        }
        let (dirs, names, files) = root.files.parts();
        out.number(dirs.len())?;
        for dir in dirs {
            out.text(dir)?;
        }
        out.text(names)?;
        out.number(files.len())?;
        for &(end, File { dir, extension }) in files {
            out.0.extend(end.to_le_bytes());
            out.0.extend(dir.to_le_bytes());
            out.0.push(extension as u8);
        }
    }
    let checksum = key.checksum(&out.0[8..]);
    out.0[..8].copy_from_slice(&checksum.to_le_bytes());
    Some(out.0)
}

struct Parser<'a>(&'a [u8]);

impl<'a> Parser<'a> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*bytes)
    }

    fn byte(&mut self) -> Option<u8> {
        self.bytes().map(|[byte]| byte)
    }

    fn number(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn text(&mut self) -> Option<&'a str> {
        let length = self.number()?;
        let (text, rest) = self.0.split_at_checked(length as usize)?;
        self.0 = rest;
        std::str::from_utf8(text).ok()
    }

    fn many<T>(&mut self, mut one: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = self.number()?;
        // Each takes a byte at least, whatever a broken file says.
        let mut all = Vec::with_capacity((count as usize).min(self.0.len()));
        for _ in 0..count {
            all.push(one(self)?);
        }
        Some(all)
    }
}

fn parse(data: &[u8], key: &Key<'_>) -> Option<(Vec<Root>, Vec<Dependency>)> {
    let (checksum, data) = data.split_first_chunk()?;
    if u64::from_le_bytes(*checksum) != key.checksum(data) {
        return None;
    }
    let mut data = Parser(data);
    let dependencies = data.many(|data| {
        let kind = data.byte()?;
        let state = u64::from_le_bytes(data.bytes()?);
        let state = if kind == 0 { State::Read(state) } else { State::Entry(state) };
        Some(Dependency { path: data.text()?.into(), state })
    })?;
    let mut found = Vec::new();
    for _ in key.roots {
        found.push(root(&mut data, dependencies.len())?);
    }
    data.0.is_empty().then_some((found, dependencies))
}

fn root(data: &mut Parser<'_>, dependencies: usize) -> Option<Root> {
    let certain = data.byte()? != 0;
    let canonical = if data.byte()? == 0 { None } else { Some(data.text()?.into()) };
    let numbers = data.many(|data| data.number().filter(|&number| (number as usize) < dependencies))?;
    let dirs = data.many(|data| data.text().map(Box::from))?;
    let names = data.text()?.to_owned();
    let files = data.many(|data| {
        let (end, dir) = (data.number()?, data.number()?);
        Some((end, File { dir, extension: *Extension::ALL.get(usize::from(data.byte()?))? }))
    })?;
    Some(Root { canonical, files: Table::from_parts(dirs, names, files)?, dependencies: numbers, certain })
}
