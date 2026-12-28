//! What a frame costs the CPU: 1100x850, 2,000 rectangles and 1,500 pieces of text in 100 lists.
//!
//! `cargo bench -p dux-rune --bench frames [-- PART OF A CASE'S NAME]`. A case named is run for ten seconds, to profile.

use std::alloc::System;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_rune::{Cost, Offscreen};
use dux_scene::*;

use stats_alloc::{INSTRUMENTED_SYSTEM, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const LISTS: usize = 100;

fn list(cmds: Vec<Cmd>) -> Rc<DisplayList> {
    Rc::new(DisplayList { cmds })
}

fn rounded(rect: Rect, radius: f64, color: Color) -> Cmd {
    let (radii, border_color) = ([radius; 4], Color::WHITE);
    Cmd::from(RectCmd { rect, radii, fill: Paint::Solid(color), border: 0.0, border_color, antialias: true })
}

fn label(text: &dyn TextEngine, content: &str, pixel_size: f32, origin: Point, render: TextRender) -> Cmd {
    let font = FontSpec { pixel_size, ..Default::default() };
    let layout = text.layout(&TextRequest::new(content, font));
    let (color, style) = (Color::WHITE, TextStyleEffect::Normal);
    Cmd::from(TextCmd { layout, origin, color, style, render, selection: None })
}

fn cell(text: &dyn TextEngine, i: usize, version: usize) -> Rc<DisplayList> {
    let mut cmds = Vec::new();
    for k in 0..20 {
        let (x, y) = ((k % 5) as f64 * 20.0 + 2.0, (k / 5) as f64 * 20.0 + 2.0);
        let shade = ((i * 7 + k * 13 + version) % 200) as f32 / 255.0;
        cmds.push(Cmd::from(RectCmd {
            rect: Rect::new(x, y, 18.0, 16.0),
            radii: [(k % 4) as f64 * 2.0; 4],
            fill: Paint::Solid(Color::rgba(0.2, shade, 0.6, 1.0)),
            border: (k % 3) as f64,
            border_color: Color::rgba(0.9, 0.9, 1.0, 0.8),
            antialias: true,
        }));
    }
    for k in 0..15 {
        let n = if k == 0 { i + version } else { i + k };
        let at = Point::new((k % 2) as f64 * 52.0 + 2.0, (k / 2) as f64 * 10.0);
        cmds.push(label(text, &format!("Event {}", n % 1000), 11.0, at, TextRender::Qt));
    }
    list(cmds)
}

/// `x` is where a square on top of it all is.
fn window(cells: &[Rc<DisplayList>], x: f64) -> Frame {
    let mut frame = scrolled(cells, 0.0);
    let cmds = &mut Rc::get_mut(&mut frame.list).expect("new").cmds;
    cmds.push(rounded(Rect::new(x, 400.0, 48.0, 48.0), 12.0, Color::WHITE));
    frame
}

fn scrolled(cells: &[Rc<DisplayList>], y: f64) -> Frame {
    let mut cmds = Vec::new();
    for (i, list) in cells.iter().enumerate() {
        let at = Affine::translate((i % 10) as f64 * 110.0, (i / 10) as f64 * 85.0 + y);
        cmds.push(Cmd::Save { transform: at, opacity: 1.0 });
        cmds.push(Cmd::PushClip(Clip { rect: Rect::new(0.0, 0.0, 108.0, 83.0), radii: [0.0; 4] }));
        cmds.extend([Cmd::List(list.clone()), Cmd::PopClip, Cmd::Restore]);
    }
    Frame { list: Rc::new(DisplayList { cmds }), size: Size::new(1100.0, 850.0), clear: Color::BLACK }
}

/// A page of 300 rows in lists within lists, as items leave them, most of them out of sight.
fn page(text: &dyn TextEngine, render: TextRender) -> Rc<DisplayList> {
    let child = |x: f64, y: f64, list| Cmd::Child { transform: Affine::translate(x, y), opacity: 1.0, list };
    let words = |t: String, x: f64| child(x, 12.0, list(vec![label(text, &t, 13.0, Point::new(0.0, 0.0), render)]));
    let row = |i: usize| {
        let back = rounded(Rect::new(0.0, 0.0, 1060.0, 36.0), 8.0, Color::rgba(0.2, 0.2, 0.3, 1.0));
        let texts = vec![words(format!("{}:30", i % 24), 12.0), words(format!("Event {i}"), 80.0)];
        child(20.0, i as f64 * 40.0, list(vec![child(0.0, 0.0, list(vec![back])), child(0.0, 0.0, list(texts))]))
    };
    list((0..300).map(row).collect())
}

/// The page with a list around its first row that is another one in each frame, as with a clock in it.
fn ticking(page: &Rc<DisplayList>, y: f64) -> Frame {
    let mut cmds = page.cmds.clone();
    if let Cmd::Child { list, .. } = &mut cmds[0] {
        *list = Rc::new(DisplayList::clone(list));
    }
    paged(&Rc::new(DisplayList { cmds }), y)
}

fn paged(page: &Rc<DisplayList>, y: f64) -> Frame {
    let cmds = vec![
        Cmd::PushClip(Clip { rect: Rect::new(0.0, 50.0, 1100.0, 800.0), radii: [0.0; 4] }),
        Cmd::Child { transform: Affine::translate(0.0, y), opacity: 1.0, list: page.clone() },
        Cmd::PopClip,
    ];
    Frame { list: Rc::new(DisplayList { cmds }), size: Size::new(1100.0, 850.0), clear: Color::BLACK }
}

/// Rows of two texts, made as they come into sight and dropped once out of it, as a list view does.
struct Rows<'a> {
    size: Size,
    text: &'a dyn TextEngine,
    shown: Vec<(usize, Rc<DisplayList>)>,
    /// Of all rows. Another one whenever a row comes or goes.
    all: Rc<DisplayList>,
}

impl Rows<'_> {
    fn row(&self, i: usize) -> Rc<DisplayList> {
        let boxed = |rect, radius, shade| rounded(rect, radius, Color::rgba(shade, 0.2, 0.3, 1.0));
        let words = |t: String, y: f64, pixel_size: f32| {
            let t = label(self.text, &t, pixel_size, Point::new(0.0, 0.0), TextRender::Qt);
            Cmd::Child { transform: Affine::translate(50.0, y), opacity: 1.0, list: list(vec![t]) }
        };
        list(vec![
            boxed(Rect::new(0.0, 0.0, self.size.w, 44.0), 0.0, if i.is_multiple_of(2) { 0.2 } else { 0.25 }),
            boxed(Rect::new(10.0, 8.0, 28.0, 28.0), 14.0, (i % 40) as f32 / 40.0),
            words(format!("Row {i}"), 5.0, 14.0),
            words(format!("Second line of row {i}"), 23.0, 12.0),
        ])
    }

    /// `y` pixels down the list, in a window with corners of this radius.
    fn frame(&mut self, y: usize, radius: f64) -> Frame {
        let size = self.size;
        let (first, last) = (y / 44, (y + size.h as usize).div_ceil(44));
        if self.shown.first().map(|r| r.0) != Some(first) || self.shown.last().map(|r| r.0 + 1) != Some(last) {
            let rows = (first..last).map(|i| {
                let known = self.shown.iter().find(|r| r.0 == i);
                (i, known.map_or_else(|| self.row(i), |r| r.1.clone()))
            });
            self.shown = rows.collect();
            let at = |i: usize| Affine::translate(0.0, i as f64 * 44.0);
            let child = |(i, list): &(usize, Rc<DisplayList>)| Cmd::Child {
                transform: at(*i),
                opacity: 1.0,
                list: list.clone(),
            };
            self.all = Rc::new(DisplayList { cmds: self.shown.iter().map(child).collect() });
        }
        let cmds = vec![
            Cmd::PushClip(Clip { rect: Rect::new(0.0, 0.0, size.w, size.h), radii: [radius; 4] }),
            Cmd::Child { transform: Affine::translate(0.0, -(y as f64)), opacity: 1.0, list: self.all.clone() },
            Cmd::PopClip,
        ];
        Frame { list: Rc::new(DisplayList { cmds }), size, clear: Color::BLACK }
    }
}

/// The median and the worst twentieth of 300 frames, after 30 to warm up, and what a frame allocates.
fn run(name: &str, mut frame: impl FnMut(usize) -> Cost) {
    let wanted = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let long = wanted.is_some();
    if wanted.is_some_and(|w| !name.contains(&w)) {
        return;
    }
    let start = Instant::now();
    for i in 0..30 {
        frame(i);
    }
    let before = ALLOCATOR.stats();
    let costs: Vec<_> = (30..330).map(&mut frame).collect();
    let after = ALLOCATOR.stats() - before;
    let ms = |of: fn(&Cost) -> Duration| {
        let mut all: Vec<_> = costs.iter().map(of).collect();
        all.sort();
        [all[150], all[285]].map(|d| d.as_secs_f64() * 1e3)
    };
    let ([cpu, worst], [gpu, _]) = (ms(|c| c.cpu), ms(|c| c.gpu));
    let Cost { passes, batches, drawn, kept, shaded, .. } = costs[299];
    let (count, kb) = ((after.allocations + after.reallocations) / 300, after.bytes_allocated / 300 / 1024);
    println!(
        "{name:<20} cpu {cpu:.3} (95% {worst:.3}) gpu {gpu:.3} ms, {passes} passes, {batches} batches, \
         {drawn} drawn, {kept} kept, {count} allocations of {kb} KB\n\
         {:<20} {shaded}",
        ""
    );
    for i in 330.. {
        if !long {
            break;
        }
        if start.elapsed() > Duration::from_secs(10) {
            println!("{:<20} {i} frames in all", "");
            break;
        }
        frame(i);
    }
}

fn main() {
    let off = Offscreen::default();
    let text = off.text();
    let cells: Vec<_> = (0..LISTS).map(|i| cell(&*text, i, 0)).collect();
    let pages = [TextRender::Qt, TextRender::Native].map(|render| page(&*text, render));
    // Without the driver's caches: `MESA_SHADER_CACHE_DISABLE=1 RUNE_PIPELINE_CACHE=off`.
    let start = Instant::now();
    off.info();
    let ready = start.elapsed();
    off.measure(&window(&cells, 0.0), 1.0).unwrap();
    println!("start: device and pipelines {ready:.1?}, first frame {:.1?}", start.elapsed() - ready);
    for scale in [1.0, 2.0] {
        println!("scale {scale}");
        let still = window(&cells, 0.0);
        run("nothing changes", |_| off.measure(&still, scale).unwrap());
        // The first frame since the window was still for a while.
        run("after a rest", |_| {
            off.rest();
            off.measure(&still, scale).unwrap()
        });
        run("one item moves", |v| off.measure(&window(&cells, (v % 100) as f64), scale).unwrap());
        run("one list changes", |v| {
            let mut cells = cells.clone();
            cells[v % LISTS] = cell(&*text, v % LISTS, v);
            off.measure(&window(&cells, 0.0), scale).unwrap()
        });
        // As when a list scrolls.
        run("all lists move", |v| off.measure(&scrolled(&cells, -((v % 100) as f64)), scale).unwrap());
        // As one does after a flick, anywhere between two pixels.
        run("all lists glide", |v| off.measure(&scrolled(&cells, (v % 100) as f64 * -0.77), scale).unwrap());
        for (page, case) in pages.iter().zip(["a page glides", "native text glides"]) {
            run(case, |v| off.measure(&paged(page, (v % 300) as f64 * -33.37), scale).unwrap());
        }
        run("a page ticks", |v| off.measure(&ticking(&pages[1], -4000.0 - (v % 2) as f64), scale).unwrap());
        run("it glides and ticks", |v| off.measure(&ticking(&pages[1], (v % 300) as f64 * -33.37), scale).unwrap());
        // As a window draws them, only what changed. The GPU's time is in the CPU's.
        let (small, large) = (Size::new(800.0, 600.0), Size::new(1920.0, 1200.0));
        let cases =
            [("rows scroll by", 9, small, 0.0), ("rows fly by", 19, large, 12.0), ("rows creep by", 3, large, 12.0)];
        for (case, by, size, radius) in cases {
            let mut rows = Rows { size, text: &*text, shown: Vec::new(), all: Rc::default() };
            let mut on = None;
            run(case, |v| {
                let frame = rows.frame(v * by, radius);
                let start = Instant::now();
                off.show(&mut on, &frame, scale).unwrap();
                Cost { cpu: start.elapsed(), ..Cost::default() }
            });
        }
        // As when a window or a popup grows into place.
        run("all grows", |v| {
            let mut frame = scrolled(&cells, 0.0);
            let zoom = 0.8 + (v % 331) as f64 * 0.0006;
            let cmds = &mut Rc::get_mut(&mut frame.list).expect("new").cmds;
            cmds.insert(0, Cmd::Save { transform: Affine::scale(zoom, zoom), opacity: 1.0 });
            cmds.push(Cmd::Restore);
            off.measure(&frame, scale).unwrap()
        });
        run("every list changes", |v| {
            let cells: Vec<_> = (0..LISTS).map(|i| cell(&*text, i, v)).collect();
            off.measure(&window(&cells, 0.0), scale).unwrap()
        });
    }
}
