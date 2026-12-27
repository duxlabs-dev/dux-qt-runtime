//! What the last runs of a config ended up needing after their start, such as the documents of its popups, to have it
//! ready before the next one asks. Only a hint: nothing goes wrong if it is out of date.

use std::path::{Path, PathBuf};
use std::{fs, io};

use dux_engine::link_ahead::Planned;
use dux_services::replace::{self, Replaced};
use xxhash_rust::xxh3::xxh3_64;

const EXTENSION: &str = "hints";
/// Bound both the number of mapped units and the plans kept in them. A
/// single large popup can otherwise use the budget of several small ones.
const MOST: usize = 64;
const PLANS: usize = 480;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Hints {
    /// Objects by the url of their document, the last ones that were needed first.
    planned: Planned,
}

fn header() -> &'static str {
    concat!("hints 2 ", env!("DUX_BUILD"))
}

impl Hints {
    pub fn place(cache: &Path, root: &Path) -> PathBuf {
        cache.join(format!("{:016x}.{EXTENSION}", xxh3_64(root.as_os_str().as_encoded_bytes())))
    }

    pub fn read(place: &Path) -> Self {
        fs::read_to_string(place).ok().and_then(|text| Self::parse(&text)).unwrap_or_default()
    }

    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != header() {
            return None;
        }
        let planned = lines.filter_map(|line| {
            let (objects, url) = line.split_once(' ')?;
            let objects: Vec<u32> = objects.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
            Some((url.to_owned(), objects))
        });
        Some(Self { planned: planned.take(MOST).collect() })
    }

    pub fn into_planned(mut self) -> Planned {
        let mut left = PLANS;
        self.planned.retain_mut(|(_, objects)| {
            objects.truncate(left);
            left -= objects.len();
            !objects.is_empty()
        });
        self.planned
    }

    /// Adds what a run linked when it was needed.
    pub fn add(&mut self, planned: Planned) {
        let mut all: Planned = planned.into_iter().filter(|(url, _)| !url.contains(['\n', '\r'])).collect();
        for (url, objects) in std::mem::take(&mut self.planned) {
            match all.iter_mut().find(|(new, _)| *new == url) {
                Some((_, known)) => {
                    known.extend(objects);
                    known.sort_unstable();
                    known.dedup();
                }
                None => all.push((url, objects)),
            }
        }
        all.truncate(MOST);
        self.planned = all;
    }

    pub fn write(&self, place: &Path) -> io::Result<()> {
        let mut text = header().to_owned() + "\n";
        for (url, objects) in &self.planned {
            let objects: Vec<_> = objects.iter().map(u32::to_string).collect();
            text += &format!("{} {url}\n", objects.join(","));
        }
        replace::write(place, text.as_bytes()).map(Replaced::close_later)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_budget_favours_recent_documents() {
        let mut hints = Hints::default();
        hints.add(vec![("older".into(), vec![0])]);
        hints.add(vec![("large".into(), vec![0; PLANS])]);
        hints.add(vec![("newest".into(), vec![1, 3])]);
        let work = hints.into_planned();
        assert_eq!(work.len(), 2);
        assert_eq!(work[0], ("newest".into(), vec![1, 3]));
        assert_eq!(work[1].1.len(), PLANS - 2);
    }

    #[test]
    fn hints_add_up_over_runs() {
        let dir = tempfile::tempdir().unwrap();
        let place = Hints::place(dir.path(), Path::new("/shell.qml"));
        let mut hints = Hints::read(&place);
        assert_eq!(hints, Hints::default());
        hints.add(vec![("file:///a b.qml".into(), vec![0, 2])]);
        hints.add(vec![("file:///c.qml".into(), vec![0])]);
        hints.add(vec![("file:///a b.qml".into(), vec![1])]);
        hints.write(&place).unwrap();
        assert_eq!(Hints::read(&place), hints);
        assert_eq!(hints.planned, [("file:///a b.qml".into(), vec![0, 1, 2]), ("file:///c.qml".into(), vec![0])]);
        hints.add((0..MOST).map(|i| (format!("file:///{i}.qml"), vec![0])).collect());
        assert!(hints.planned.iter().all(|(url, _)| url != "file:///c.qml"), "the oldest go first");
        fs::write(&place, "hints 0\n0 file:///c.qml\n").unwrap();
        assert_eq!(Hints::read(&place), Hints::default());
    }
}
