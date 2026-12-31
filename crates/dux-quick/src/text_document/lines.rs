//! Per-paragraph formatting independent of the text and undo history.
//! Ported from dux-qt-runtime's textdecorations.cpp (LGPL-3.0-only).
use super::{Document, publish, read};
use crate::edit::Pending;
use dux_engine::Obj;
use dux_engine::WeakObj;
use dux_scene::{
    Cap, Cmd, Color, DisplayList, Join, Paint, Path, PathCmd, PathEl, Point, Stroke, TextRequest, TextSpan,
};
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

#[derive(Default, Clone, Copy, PartialEq)]
pub struct Style {
    pub color: Option<Color>,
    pub background: Option<Color>,
    pub spelling: Option<Color>,
    pub bold: bool,
    pub italic: bool,
}

#[derive(PartialEq)]
pub struct Run {
    pub range: Range<usize>,
    pub style: Style,
}

/// A single edit in UTF-16 units, even when undo reverses several keystrokes.
#[derive(Clone, Copy)]
pub struct Delta {
    pub position: usize,
    pub removed: usize,
    pub added: usize,
}

type Listener = fn(&Obj, Option<Delta>);

#[derive(Default)]
pub struct Lines {
    starts: Vec<usize>,
    bytes: usize,
    units: usize,
    styles: BTreeMap<usize, Vec<Run>>,
    dirty: Option<Range<usize>>,
    /// Who formats the lines by their text alone, if somebody does, and which ones it has to look at again. A line
    /// outside keeps its runs even when the text is set anew.
    stale: Option<(WeakObj, Range<usize>)>,
    listeners: Vec<(WeakObj, Listener)>,
}

fn starts(text: &str, at: usize) -> impl Iterator<Item = usize> + '_ {
    text.match_indices('\n').map(move |(i, _)| at + i + 1)
}

pub fn observe(d: &Obj, owner: &Obj, notify: Listener) {
    let (Some(doc), Some(o)) = (d.state::<Document>(), d.parent()) else { return };
    let mut lines = doc.lines.borrow_mut();
    if lines.starts.is_empty() {
        read(&o, |e| {
            e.pending.take();
            lines.bytes = e.text().len();
            lines.units = e.to_utf16(lines.bytes);
            lines.starts.push(0);
            lines.starts.extend(starts(e.text(), 0));
        });
    }
    lines.listeners.retain(|(w, _)| w.upgrade().is_some_and(|old| old != *owner));
    lines.listeners.push((owner.downgrade(), notify));
}

pub fn unobserve(d: &Obj, owner: &Obj) {
    if let Some(doc) = d.state::<Document>() {
        let mut lines = doc.lines.borrow_mut();
        lines.listeners.retain(|(w, _)| w.upgrade().is_some_and(|old| old != *owner));
        lines.stale.take_if(|(w, _)| w.upgrade().is_none_or(|old| old == *owner));
    }
}

/// The lines to format again since the owner's last call, and how many there are. For who formats them by their text
/// alone: from the first call on the others keep their runs, whichever way the text changes.
pub fn take_stale(d: &Obj, owner: &Obj) -> Option<(Range<usize>, usize)> {
    let mut l = d.state::<Document>()?.lines.borrow_mut();
    let count = l.starts.len();
    let old = l.stale.replace((owner.downgrade(), 0..0));
    let own = old.filter(|(w, _)| w.upgrade().is_some_and(|old| old == *owner));
    Some((own.map_or(0..count, |(_, range)| range), count))
}

pub(crate) fn prepare(d: &Obj, o: &Obj) -> Option<Delta> {
    let mut l = d.state::<Document>()?.lines.borrow_mut();
    if l.starts.is_empty() {
        return None;
    }
    read(o, |e| {
        let Pending { same, anew } = e.pending.take()?;
        let [head, tail] = if anew { [0; 2] } else { same };
        let text = e.text();
        let position = e.to_utf16(head);
        let added = e.to_utf16(text.len() - tail) - position;
        let units = e.to_utf16(text.len());
        let removed = l.units + added - units;
        let [head, tail] = if l.stale.is_some() { same } else { [head, tail] };
        // What two texts have in common can end within a letter.
        let head = text.floor_char_boundary(head);
        let tail = text.len() - text.ceil_char_boundary(text.len() - tail);
        let first = l.starts.partition_point(|p| *p <= head) - 1;
        let after = l.starts.partition_point(|p| *p <= l.bytes - tail);
        // Rows may be kept that show what goes now.
        let is_plain = anew && l.stale.is_none() && !l.styles.is_empty();
        let rest = l.styles.split_off(&after);
        drop(l.styles.split_off(&first));
        let old = l.bytes;
        for p in &mut l.starts[after..] {
            *p = text.len() - (old - *p)
        }
        let rest_len = l.starts.len() - after;
        l.starts.splice(first + 1..after, starts(&text[head..text.len() - tail], head));
        let next = l.starts.len() - rest_len;
        l.styles.extend(rest.into_iter().map(|(n, v)| (next + (n - after), v)));
        if let Some((_, old)) = &mut l.stale {
            let start = if old.start == old.end { first } else { old.start.min(first) };
            // Those behind the edit move with their lines.
            *old = start..next + old.end.saturating_sub(after);
        }
        if let Some(range) = &mut l.dirty {
            // What the edit replaced is laid out anew in any case.
            let moved = |at, or| match at {
                at if at <= head => at,
                at if at > old - tail => text.len() - (old - at),
                _ => or,
            };
            *range = moved(range.start, head)..moved(range.end, text.len() - tail);
        }
        if is_plain {
            l.dirty = Some(0..text.len());
        }
        l.bytes = text.len();
        l.units = units;
        Some(Delta { position, removed, added })
    })
}

pub(crate) fn notify(d: &Obj, delta: Option<Delta>) {
    let Some(doc) = d.state::<Document>() else { return };
    let listeners = doc.lines.borrow().listeners.clone();
    for (w, f) in listeners {
        if let Some(o) = w.upgrade() {
            f(&o, delta)
        }
    }
}

fn invalidate(o: &Obj, l: &mut Lines, range: Range<usize>) {
    if let Some(old) = &mut l.dirty {
        old.start = old.start.min(range.start);
        old.end = old.end.max(range.end);
    } else {
        l.dirty = Some(range);
        let w = o.downgrade();
        o.engine().later(move || {
            if let Some(o) = w.upgrade() {
                publish(&o, false)
            }
        });
    }
}

pub fn set_line(d: &Obj, line: usize, format: impl FnOnce(&str) -> Vec<Run>) -> bool {
    let (Some(doc), Some(o)) = (d.state::<Document>(), d.parent()) else { return false };
    let mut l = doc.lines.borrow_mut();
    let Some(&start) = l.starts.get(line) else { return false };
    let end = l.starts.get(line + 1).map_or(l.bytes, |n| n - 1);
    let runs = read(&o, |e| format(&e.text()[start..end]));
    if l.runs(line) == runs {
        return false;
    }
    if let Some((_, old)) = &mut l.stale {
        *old = if old.start == old.end { line..line + 1 } else { old.start.min(line)..old.end.max(line + 1) };
    }
    if runs.is_empty() {
        l.styles.remove(&line);
    } else {
        l.styles.insert(line, runs);
    }
    invalidate(&o, &mut l, start..end);
    true
}

pub fn clear(d: &Obj) {
    let (Some(doc), Some(o)) = (d.state::<Document>(), d.parent()) else { return };
    let mut l = doc.lines.borrow_mut();
    // Whoever formats them by their text gets all of them when it asks again.
    l.stale = None;
    if !l.styles.is_empty() {
        l.styles.clear();
        let end = l.bytes;
        invalidate(&o, &mut l, 0..end);
    }
}

pub fn with_runs<T>(d: &Obj, f: impl FnOnce(&Lines) -> T) -> Option<T> {
    Some(f(&d.state::<Document>()?.lines.borrow()))
}

impl Lines {
    pub fn runs(&self, line: usize) -> &[Run] {
        self.styles.get(&line).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn keep(&mut self, mut kept: [usize; 2]) -> [usize; 2] {
        if let Some(range) = self.dirty.take() {
            kept[0] = kept[0].min(range.start);
            kept[1] = kept[1].min(self.bytes - range.end);
        }
        kept
    }

    pub(crate) fn apply(&self, line: usize, r: &mut TextRequest) {
        for run in self.runs(line) {
            let s = run.style;
            if s.color.is_none() && s.background.is_none() && !s.bold && !s.italic {
                continue;
            }
            let mut font = r.font.clone();
            if s.bold {
                font.weight = 700;
            }
            font.italic |= s.italic;
            r.spans.push(TextSpan {
                range: run.range.clone(),
                font,
                color: s.color,
                background: s.background,
                link: None,
                rise: 0.,
                object: None,
            });
        }
    }

    pub(crate) fn spell(&self, page: &crate::field_view::Page, from: Point, list: &mut DisplayList) {
        for (n, runs) in &self.styles {
            let Some(row) = page.rows.get(*n) else { continue };
            for run in runs {
                let Some(color) = run.style.spelling else { continue };
                for rect in row.layout.range_rects(run.range.clone()) {
                    let x = from.x + row.at.x + rect.x;
                    let y = from.y + row.at.y + rect.bottom() - 1.5;
                    let mut path = vec![PathEl::Move(Point::new(x, y))];
                    // Bound the tessellation cost for very wide unwrapped lines.
                    let count = (rect.w / 2.).ceil().clamp(1., 8192.) as usize;
                    let step = rect.w / count as f64;
                    for i in 0..count {
                        let left = x + i as f64 * step;
                        let dy = if i % 2 == 0 { 1.5 } else { -1.5 };
                        path.push(PathEl::Quad(Point::new(left + step / 2., y + dy), Point::new(left + step, y)));
                    }
                    let stroke = Stroke {
                        width: 1.,
                        cap: Cap::Flat,
                        join: Join::Round,
                        miter_limit: 1.,
                        dash: vec![],
                        dash_offset: 0.,
                    };
                    list.cmds.push(Cmd::from(PathCmd {
                        path: Rc::new(Path(path)),
                        stroke: Some((Paint::Solid(color), stroke)),
                        fill: None,
                        antialias: true,
                    }));
                }
            }
        }
    }
}
