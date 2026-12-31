//! The best file for each icon name in little memory: the names in order in one text, and the number of the directory
//! that holds each file.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Extension {
    Png,
    Svg,
    Svgz,
    Xpm,
}

impl Extension {
    pub(super) const ALL: [Self; 4] = [Self::Png, Self::Svg, Self::Svgz, Self::Xpm];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
            Self::Svgz => "svgz",
            Self::Xpm => "xpm",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct File {
    pub(super) dir: u32,
    pub(super) extension: Extension,
}

/// Two are equal if they name the same files.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Table {
    /// With a slash at the end, by their first use.
    dirs: Vec<Box<str>>,
    names: String,
    /// Where each name ends, and its file.
    files: Vec<(u32, File)>,
}

impl Table {
    /// From files in the order of their names, with the directory of each as its number among the `K` and as a path.
    pub(super) fn new<'a, K: std::hash::Hash + Eq>(
        files: impl Iterator<Item = (&'a str, K, &'a str, Extension)>,
    ) -> Self {
        let mut table = Self::default();
        let mut numbers = HashMap::new();
        for (name, key, path, extension) in files {
            let dir = match numbers.entry(key) {
                Entry::Occupied(number) => *number.get(),
                Entry::Vacant(place) => {
                    table.dirs.push(path.into());
                    *place.insert(table.dirs.len() as u32 - 1)
                }
            };
            table.names.push_str(name);
            table.files.push((table.names.len() as u32, File { dir, extension }));
        }
        table.dirs.shrink_to_fit();
        table.names.shrink_to_fit();
        table.files.shrink_to_fit();
        table
    }

    /// Nothing unless they fit together.
    pub(super) fn from_parts(dirs: Vec<Box<str>>, names: String, files: Vec<(u32, File)>) -> Option<Self> {
        let mut start = 0;
        for &(end, file) in &files {
            names.get(start..end as usize)?;
            dirs.get(file.dir as usize)?;
            start = end as usize;
        }
        let table = Self { dirs, names, files };
        (0..table.len()).is_sorted_by(|&a, &b| table.name(a) < table.name(b)).then_some(table)
    }

    pub(super) fn parts(&self) -> (&[Box<str>], &str, &[(u32, File)]) {
        (&self.dirs, &self.names, &self.files)
    }

    pub(super) fn len(&self) -> usize {
        self.files.len()
    }

    pub(super) fn name(&self, at: usize) -> &str {
        let start = at.checked_sub(1).map_or(0, |before| self.files[before].0);
        &self.names[start as usize..self.files[at].0 as usize]
    }

    pub(super) fn file(&self, at: usize) -> (&str, File) {
        let file = self.files[at].1;
        (&self.dirs[file.dir as usize], file)
    }

    pub(super) fn path(&self, name: &str) -> Option<String> {
        let (mut low, mut high) = (0, self.len());
        while low < high {
            let middle = low.midpoint(high);
            if self.name(middle) < name { low = middle + 1 } else { high = middle }
        }
        if low == self.len() || self.name(low) != name {
            return None;
        }
        let (dir, file) = self.file(low);
        Some([dir, name, ".", file.extension.name()].concat())
    }
}
