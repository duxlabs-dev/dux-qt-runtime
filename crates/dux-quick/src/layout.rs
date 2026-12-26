//! Track-based layouts. Measure nested layouts bottom up and arrange top down.
//! The solver retains workspace across calls. Inputs use logical pixels.
use dux_scene::{Insets, Rect, Size};
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    #[default]
    Row,
    Column,
    Grid,
    Stack,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Baseline,
}
#[derive(Clone, Copy, Debug)]
pub struct Axis {
    pub minimum: f64,
    pub preferred: Option<f64>,
    pub maximum: f64,
    pub implicit: f64,
    /// None inherits the layout's default (true for Stack).
    pub fill: Option<bool>,
    /// An expanding control receives surplus before ordinary fill items.
    pub expanding: bool,
    /// A nested layout with nothing in it: it fills, but leaves the largest size to what is beside it in a track.
    pub open: bool,
    pub stretch: Option<u32>,
    pub alignment: Option<Align>,
}
impl Default for Axis {
    fn default() -> Self {
        Self {
            minimum: 0.,
            preferred: None,
            maximum: f64::INFINITY,
            implicit: 0.,
            fill: None,
            expanding: false,
            open: false,
            stretch: None,
            alignment: None,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub horizontal: Axis,
    pub vertical: Axis,
    pub margins: Insets,
    pub visible: bool,
    pub baseline: f64,
    pub column: Option<usize>,
    pub row: Option<usize>,
    pub column_span: usize,
    pub row_span: usize,
    /// Output. Hidden children retain their previous rect.
    pub rect: Rect,
}
impl Default for Item {
    fn default() -> Self {
        Self {
            horizontal: Axis::default(),
            vertical: Axis::default(),
            margins: Insets::default(),
            visible: true,
            baseline: 0.,
            column: None,
            row: None,
            column_span: 1,
            row_span: 1,
            rect: Rect::default(),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub kind: Kind,
    pub columns: usize,
    pub rows: usize,
    pub top_to_bottom: bool,
    pub rtl: bool,
    pub column_spacing: f64,
    pub row_spacing: f64,
    pub uniform_widths: bool,
    pub uniform_heights: bool,
    pub current_index: usize,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            kind: Kind::Row,
            columns: usize::MAX,
            rows: usize::MAX,
            top_to_bottom: false,
            rtl: false,
            column_spacing: 5.,
            row_spacing: 5.,
            uniform_widths: false,
            uniform_heights: false,
            current_index: 0,
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Hints {
    pub minimum: Size,
    pub preferred: Size,
    pub maximum: Size,
    /// Nothing visible is in it.
    pub empty: bool,
}
#[derive(Default, Clone, Copy)]
struct Track {
    min: f64,
    pref: f64,
    max: f64,
    expanding: bool,
    stretch: u32,
    before: f64,
    after: f64,
    pos: f64,
    len: f64,
    weight: f64,
    /// Nothing is in it that isn't in the one before too. It takes no room and no spacing.
    unused: bool,
    /// Something is in it alone, whose limits are its.
    own: bool,
    /// Something that spans it has given it its limit.
    spanned: bool,
    /// Something in it alone has no largest length, as nothing is in that itself.
    open: bool,
    /// Something in it alone has said how long it gets at most.
    said: bool,
    /// What is in it all starts before. The tracks around grow evenly then.
    inner: bool,
}
impl Axis {
    fn measure(self, padding: f64) -> Track {
        // A non-filling control can still occupy an expanding track.
        let fill = if self.expanding { Some(true) } else { self.fill };
        let t = Self { fill, ..self }.track(padding, false);
        // Tracks ask for whole pixels at least, what is in them needn't.
        let min = t.min.ceil();
        let pref = t.pref.max(min);
        let fill = fill.unwrap_or(false);
        Track { min, pref, max: if fill { t.max.max(min) } else { pref }, open: fill && self.open, ..t }
    }
    fn track(self, padding: f64, stack: bool) -> Track {
        let min = self.minimum.max(0.);
        let max = self.maximum.max(min);
        let pref = self.preferred.unwrap_or(self.implicit).clamp(min, max);
        let fill = self.fill.unwrap_or(stack);
        Track {
            min: padding + if fill { min } else { pref },
            pref: padding + pref,
            max: padding + if fill { max } else { pref },
            expanding: self.expanding,
            stretch: self.stretch.unwrap_or(0),
            ..Default::default()
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Cell {
    col: usize,
    row: usize,
    w: usize,
    h: usize,
}
impl Cell {
    fn overlaps(self, o: &Self) -> bool {
        self.col < o.col + o.w && o.col < self.col + self.w && self.row < o.row + o.h && o.row < self.row + self.h
    }
}
#[derive(Default)]
pub struct Scratch {
    cells: Vec<Cell>,
    cols: Vec<Track>,
    rows: Vec<Track>,
    /// What is wrong with a grid's cells, by item. The last run's.
    pub complaints: Vec<(usize, String)>,
}
/// Finds the tracks that no cell starts in or that follow on the end of none.
fn find_unused(tracks: &mut [Track], cells: impl Iterator<Item = (usize, usize)> + Clone) {
    for (n, t) in tracks.iter_mut().enumerate() {
        let mut inside = cells.clone().filter(|(at, len)| (*at..at + len).contains(&n)).peekable();
        let empty = inside.peek().is_none();
        t.inner = !empty && inside.all(|(at, _)| at < n);
        t.unused = empty || t.inner && !cells.clone().any(|(at, len)| len > 0 && at + len == n);
    }
}
fn measure(tracks: &mut [Track], hint: Track, spacing: f64, baseline: Option<f64>) {
    let mut used = tracks.iter().enumerate().filter(|(_, t)| !t.unused).map(|(n, _)| n);
    if let (Some(only), None) = (used.next(), used.next()) {
        let track = &mut tracks[only];
        track.own = true;
        track.min = track.min.max(hint.min);
        track.pref = track.pref.max(hint.pref);
        if hint.open {
            track.open = true
        } else {
            track.said = true;
            track.max = track.max.max(hint.max)
        }
        // At once, so an item that comes later can ask for more again.
        if track.open && track.said {
            track.max = track.max.max(track.min);
            track.pref = track.pref.clamp(track.min, track.max)
        }
        track.expanding |= hint.expanding;
        track.stretch = track.stretch.max(hint.stretch);
        if let Some(y) = baseline {
            track.before = track.before.max(y);
            track.after = track.after.max(hint.pref - y);
            track.pref = track.pref.max(track.before + track.after);
        }
    } else {
        let gaps = (tracks.iter().filter(|t| !t.unused).count() as f64 - 1.) * spacing;
        // Those with nothing alone in them take what is too long for the others.
        let limits: Vec<_> = tracks.iter().map(|t| t.max).collect();
        let used = || tracks.iter().filter(|t| !t.unused);
        // What is over goes on into a track that something has limited before only if there is no other.
        let fits =
            used().map(|t| if t.own || t.spanned { t.max } else { f64::INFINITY }).sum::<f64>() + gaps >= hint.max;
        let full = used().all(|t| !t.own || t.max.is_finite());
        for t in tracks.iter_mut().filter(|t| !t.unused && !t.own && !(t.spanned && fits)) {
            t.max = f64::INFINITY
        }
        // The tracks grow as they would in a layout of that size, past what is in them alone only for the minimum.
        let (mut least, mut most) = (tracks.to_vec(), tracks.to_vec());
        distribute(&mut least, hint.min, spacing);
        if hint.max.is_finite() {
            distribute(&mut most, hint.max, spacing);
        }
        let max = tracks.iter().map(|t| t.max).sum::<f64>();
        distribute(tracks, hint.pref.min(max + gaps), spacing);
        for (n, t) in tracks.iter_mut().enumerate().filter(|(_, t)| !t.unused) {
            t.expanding |= hint.expanding;
            t.stretch = t.stretch.max(hint.stretch);
            t.min = t.min.max(least[n].len);
            t.pref = t.pref.max(t.len).max(t.min);
            if !t.own && hint.max.is_finite() {
                t.max = limits[n].max(most[n].len);
                t.spanned |= full
            }
            t.max = t.max.max(t.pref);
        }
    }
}
/// Between what is in one track alone and what spans several.
fn settle(ts: &mut [Track], uniform: bool) {
    for t in ts.iter_mut().filter(|t| t.open) {
        if !t.said {
            t.max = f64::INFINITY
        }
    }
    let own = || ts.iter().filter(|t| t.own);
    let count = own().count() as f64;
    if !uniform || count == 0. {
        return;
    }
    let min = own().map(|t| t.min).fold(0., f64::max);
    let max = own().map(|t| t.max).fold(f64::INFINITY, f64::min).max(min);
    let pref = (own().map(|t| t.pref).sum::<f64>() / count).clamp(min, max);
    for t in ts.iter_mut().filter(|t| !t.unused) {
        (t.min, t.pref, t.max) = (min, pref, max)
    }
}
/// The sums of the least, the preferred and the largest lengths.
fn sums(ts: &[Track]) -> [f64; 3] {
    [ts.iter().map(|t| t.min).sum(), ts.iter().map(|t| t.pref).sum(), ts.iter().map(|t| t.max).sum()]
}
/// Shares out a length without the gaps, of which there is at least the least.
fn share(ts: &mut [Track], length: f64) {
    let [min, pref, max] = sums(ts);
    let length = length.max(min);
    let expanding = ts.iter().any(|t| t.expanding);
    let stretch: f64 = ts.iter().map(|t| t.stretch as f64).sum();
    let even = ts.iter().any(|t| t.inner && !t.unused);
    // By how much more it asks for than its part of what they have.
    let stretched = |t: &Track, has: f64, all: f64| {
        let share = t.stretch as f64 / stretch;
        if all == 0. {
            return if share > 0. { 1. } else { 0. };
        }
        let fraction = has / all;
        if share > fraction { share + 2. * (share - fraction) / (1. - fraction) } else { share }
    };
    for t in ts.iter_mut().filter(|t| !t.unused) {
        t.len = t.pref;
        t.weight = if length < pref {
            t.len = t.min;
            let room = t.pref - t.min;
            room * ((length - min) / (pref - min)).powf(room / (pref - min))
        } else if length >= max {
            t.len = t.max;
            // Also of what fills nothing.
            if stretch > 0. {
                stretched(t, t.max, max)
            } else if even {
                1.
            } else {
                t.max.max(1.)
            }
        } else if t.max <= t.pref || (expanding && !t.expanding) {
            0.
        } else if stretch > 0. {
            stretched(t, t.pref, pref)
        } else {
            if even { 1. } else { t.pref.max(1.) }
        };
    }
    let mut remaining = length - ts.iter().map(|t| t.len).sum::<f64>();
    // Reallocate surplus after each saturated track drops out.
    for _ in 0..=ts.len() {
        if remaining.abs() < 1e-9 {
            break;
        }
        let mut weight: f64 = ts.iter().map(|t| t.weight).sum();
        if weight == 0. {
            // Nothing without a factor grows next to what has one. The last one takes what is left.
            if stretch > 0. && length > pref && length < max {
                if let Some(last) = ts.iter_mut().rfind(|t| !t.unused) {
                    last.len += remaining
                }
                break;
            }
            for t in ts.iter_mut().filter(|t| !t.unused) {
                t.weight = if length >= max || t.len < t.max { 1. } else { 0. }
            }
            weight = ts.iter().map(|t| t.weight).sum();
            if weight == 0. {
                break;
            }
        }
        let increment = remaining / weight;
        remaining = 0.;
        for t in ts.iter_mut() {
            t.len += increment * t.weight;
            if length < max && t.len > t.max {
                remaining += t.len - t.max;
                t.len = t.max;
                t.weight = 0.
            }
        }
    }
}
fn distribute(ts: &mut [Track], available: f64, spacing: f64) -> [f64; 3] {
    let count = ts.iter().filter(|t| !t.unused).count() as f64;
    if count == 0. {
        return [0., 0., f64::INFINITY];
    }
    let gaps = (count - 1.) * spacing;
    let [min, pref, max] = sums(ts);
    let length = (available - gaps).max(min);
    share(ts, length);
    let mut pos: f64 = 0.;
    let mut before = 0.;
    for t in ts {
        if t.unused {
            (t.pos, t.len) = (before, 0.);
            continue;
        }
        t.pos = pos.round();
        pos += t.len;
        t.len = pos.round() - t.pos;
        before = t.pos + t.len;
        pos += spacing;
    }
    [min + gaps, pref + gaps, max + gaps]
}
/// Between whole pixels a track goes up to the next one's place without the spacing.
fn close_up(ts: &mut [Track], spacing: f64) {
    let mut next = None;
    for t in ts.iter_mut().rev().filter(|t| !t.unused) {
        if let Some(next) = next {
            t.len = f64::round(next - spacing) - t.pos
        }
        next = Some(t.pos)
    }
}
/// Where an item goes along with its margins, and how long it is without.
fn place(ts: &[Track], hint: Track, margins: f64, align: Align, baseline: f64) -> (f64, f64) {
    let first = ts[0];
    let last = ts[ts.len() - 1];
    let size = last.pos + last.len - first.pos;
    let len = (size - margins).clamp(hint.min, hint.max);
    let delta = match align {
        Align::Start => 0.,
        Align::End => size - margins - len,
        Align::Center => (size - margins - len) * 0.5,
        Align::Baseline => (size - first.before - first.after) * 0.5 + first.before - baseline,
    };
    (first.pos + delta.round(), len)
}
impl Layout {
    pub fn arrange(&self, size: Size, items: &mut [Item], s: &mut Scratch) -> Hints {
        if self.kind == Kind::Stack {
            return self.stack(size, items);
        }
        let (mut nc, mut nr, mut cursor) = (0, 0, 0);
        s.cells.clear();
        s.complaints.clear();
        let mut ended = false;
        for (n, item) in items.iter_mut().enumerate() {
            item.visible &= !ended;
            if !item.visible {
                s.cells.push(Cell::default());
                continue;
            }
            let mut cell = Cell { w: 1, h: 1, ..Default::default() };
            match self.kind {
                Kind::Row => cell.col = nc,
                Kind::Column => cell.row = nr,
                Kind::Grid => {
                    cell.w = item.column_span.max(1);
                    cell.h = item.row_span.max(1);
                    let vertical = self.top_to_bottom;
                    let limit = if vertical { self.rows } else { self.columns };
                    let (span, at) = if vertical { (cell.h, item.row) } else { (cell.w, item.column) };
                    for (span, name) in [(item.column_span, "column"), (item.row_span, "row")] {
                        if span == 0 && !ended {
                            s.complaints.push((n, format!("Layout: invalid {name} span: 0")));
                            ended = true;
                        }
                    }
                    // Qt gives up here too, and leaves the rest where it is.
                    if ended || span > limit {
                        ended = true;
                        item.visible = false;
                        s.cells.push(Cell::default());
                        continue;
                    }
                    if let Some(at) = at.filter(|at| *at >= limit) {
                        let name = if vertical { "row" } else { "column" };
                        let text = format!("Layout: {name} ({at}) should be less than the number of {name}s ({limit})");
                        s.complaints.push((n, text));
                        (item.column, item.row) = (None, None);
                    }
                    if item.column.is_some() || item.row.is_some() {
                        // One alone leaves the other at 0.
                        cell.col = item.column.unwrap_or(0);
                        cell.row = item.row.unwrap_or(0);
                        let (x, y) = (cell.col, cell.row);
                        if limit != usize::MAX {
                            cursor = if vertical { x * limit + y + 1 } else { y * limit + x + 1 }
                        }
                    } else {
                        loop {
                            let (a, b) = (cursor % limit, cursor / limit);
                            cursor += 1;
                            (cell.col, cell.row) = if vertical { (b, a) } else { (a, b) };
                            if a + if vertical { cell.h } else { cell.w } > limit {
                                continue;
                            }
                            if !s.cells.iter().any(|c| cell.overlaps(c)) {
                                break;
                            }
                        }
                    }
                }
                Kind::Stack => unreachable!(),
            }
            nc = nc.max(cell.col + cell.w);
            nr = nr.max(cell.row + cell.h);
            s.cells.push(cell);
        }
        s.cols.clear();
        s.rows.clear();
        s.cols.resize(nc, Track::default());
        s.rows.resize(nr, Track::default());
        if self.kind == Kind::Grid {
            find_unused(&mut s.cols, s.cells.iter().map(|c| (c.col, c.w)));
            find_unused(&mut s.rows, s.cells.iter().map(|c| (c.row, c.h)));
        }
        // One that spans a single used track has it for itself.
        let several = |ts: &[Track]| ts.iter().filter(|t| !t.unused).nth(1).is_some();
        for spans in [false, true] {
            for (item, c) in items.iter().zip(&s.cells) {
                if !item.visible {
                    continue;
                }
                let m = item.margins;
                if several(&s.cols[c.col..c.col + c.w]) == spans {
                    measure(
                        &mut s.cols[c.col..c.col + c.w],
                        item.horizontal.measure(m.left + m.right),
                        self.column_spacing,
                        None,
                    )
                }
                if several(&s.rows[c.row..c.row + c.h]) == spans {
                    measure(
                        &mut s.rows[c.row..c.row + c.h],
                        item.vertical.measure(m.top + m.bottom),
                        self.row_spacing,
                        (item.vertical.alignment == Some(Align::Baseline)).then_some(item.baseline + m.top),
                    )
                }
            }
            if !spans {
                settle(&mut s.cols, self.uniform_widths);
                settle(&mut s.rows, self.uniform_heights)
            }
        }
        let x = distribute(&mut s.cols, size.w, self.column_spacing);
        let y = distribute(&mut s.rows, size.h, self.row_spacing);
        close_up(&mut s.cols, self.column_spacing);
        close_up(&mut s.rows, self.row_spacing);
        for (item, c) in items.iter_mut().zip(&s.cells) {
            if !item.visible {
                continue;
            }
            let m = item.margins;
            let (left, w) = place(
                &s.cols[c.col..c.col + c.w],
                item.horizontal.track(0., false),
                m.left + m.right,
                item.horizontal.alignment.unwrap_or(Align::Start),
                0.,
            );
            let (top, h) = place(
                &s.rows[c.row..c.row + c.h],
                item.vertical.track(0., false),
                m.top + m.bottom,
                item.vertical.alignment.unwrap_or(Align::Center),
                item.baseline + m.top,
            );
            item.rect = Rect::new(
                if self.rtl { size.w - left - (w + m.left + m.right) } else { left } + m.left,
                top + m.top,
                w,
                h,
            );
        }
        Hints {
            minimum: Size::new(x[0], y[0]),
            preferred: Size::new(x[1], y[1]),
            maximum: Size::new(x[2], y[2]),
            empty: items.iter().all(|i| !i.visible),
        }
    }
    fn stack(&self, size: Size, items: &mut [Item]) -> Hints {
        let mut hints =
            Hints { maximum: Size::new(f64::INFINITY, f64::INFINITY), empty: items.is_empty(), ..Default::default() };
        for (idx, item) in items.iter_mut().enumerate() {
            let m = item.margins;
            let x = item.horizontal.track(m.left + m.right, true);
            let y = item.vertical.track(m.top + m.bottom, true);
            hints.minimum.w = hints.minimum.w.max(x.min);
            hints.minimum.h = hints.minimum.h.max(y.min);
            hints.preferred.w = hints.preferred.w.max(x.pref);
            hints.preferred.h = hints.preferred.h.max(y.pref);
            item.visible = self.current_index == idx;
            if item.visible {
                item.rect = Rect::new(0., 0., size.w.clamp(x.min, x.max), size.h.clamp(y.min, y.max))
            }
        }
        hints
    }
}

#[test]
fn qt_layouts() {
    let mut lines = include_str!("../tests/data/layout.txt").lines();
    let mut scratch = Scratch::default();
    let mut failures = 0;
    while let Some(line) = lines.next() {
        let mut h = line.split_whitespace();
        let name = h.next().unwrap();
        let kind = match h.next().unwrap() {
            "Row" => Kind::Row,
            "Column" => Kind::Column,
            "Stack" => Kind::Stack,
            _ => Kind::Grid,
        };
        let mut num = || h.next().unwrap().parse::<f64>().unwrap();
        let limit = |n: f64| if n > 0. { n as usize } else { usize::MAX };
        let layout = Layout {
            kind,
            rtl: num() == 1.,
            columns: limit(num()),
            rows: limit(num()),
            top_to_bottom: num() == 1.,
            column_spacing: num(),
            row_spacing: num(),
            uniform_widths: num() == 1.,
            uniform_heights: num() == 1.,
            current_index: 1,
        };
        let size = Size::new(num(), num());
        let implicit = Size::new(num(), num());
        let count = num() as usize;
        let mut items = Vec::new();
        let mut expected = Vec::new();
        for _ in 0..count {
            let mut w = lines.next().unwrap().split_whitespace();
            let mut n = || w.next().unwrap().parse::<f64>().unwrap();
            let visible = n() == 1.;
            let iw = n();
            let ih = n();
            let mut axis = |implicit| {
                let minimum = n();
                let pref = n();
                let maximum = n();
                let fill = Some(n() == 1.);
                let stretch = n();
                Axis {
                    minimum,
                    preferred: (pref >= 0.).then_some(pref),
                    maximum,
                    fill,
                    expanding: false,
                    open: false,
                    stretch: (stretch >= 0.).then_some(stretch as u32),
                    implicit,
                    alignment: None,
                }
            };
            let mut horizontal = axis(iw);
            let mut vertical = axis(ih);
            let margins = Insets { left: n(), top: n(), right: n(), bottom: n() };
            let flags = n() as u32;
            horizontal.alignment = Some(match flags & 7 {
                2 => Align::End,
                4 => Align::Center,
                _ => Align::Start,
            });
            vertical.alignment = Some(match flags & 480 {
                32 => Align::Start,
                64 => Align::End,
                256 => Align::Baseline,
                _ => Align::Center,
            });
            let col = n();
            let row = n();
            let item = Item {
                horizontal,
                vertical,
                margins,
                visible,
                baseline: 0.,
                column: (col >= 0.).then_some(col as usize),
                row: (row >= 0.).then_some(row as usize),
                column_span: n() as usize,
                row_span: n() as usize,
                rect: Rect::new(0., 0., iw, ih),
            };
            items.push(Item { baseline: n(), ..item });
            expected.push(Rect::new(n(), n(), n(), n()));
        }
        let hints = layout.arrange(size, &mut items, &mut scratch);
        let got: Vec<_> = items.iter().map(|i| i.rect).collect();
        if got != expected || implicit != hints.preferred {
            failures += 1;
            eprintln!("{name}: {:?} vs {implicit:?}", hints.preferred);
            for (a, b) in got.iter().zip(expected) {
                if *a != b {
                    eprintln!(" {a:?} vs {b:?}")
                }
            }
        }
    }
    assert_eq!(failures, 0);
}

#[test]
fn qt_defaults() {
    let a = Axis::default();
    let data: Vec<_> =
        include_str!("../tests/data/layout.defaults").split_whitespace().map(|s| s.parse::<f64>().unwrap()).collect();
    assert_eq!(
        data,
        [
            a.minimum,
            a.preferred.unwrap_or(-1.),
            a.maximum,
            a.fill.unwrap_or(false) as u8 as f64,
            a.stretch.map_or(-1., f64::from)
        ]
    );
}
