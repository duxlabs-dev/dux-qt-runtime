//! The pictures inside a text. Files are read at once, as Qt does it, and what comes from elsewhere when it comes.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use dux_engine::Obj;
use dux_scene::{
    Cap, Cmd, Color, DisplayList, FillRule, ImageCmd, Join, Paint, Path, PathCmd, PathEl, Point, Rect, Sampling, Size,
    Stroke, TextEngine, TextureSource,
};

use crate::decode::{self, Decoded, Request};
use crate::image::{self, ResultImage};
use crate::rich::{self, Document};

/// One that is drawn, from the top left of the text.
#[derive(Clone)]
pub struct Picture {
    pub rect: Rect,
    pub ink: Ink,
}

#[derive(Clone)]
pub enum Ink {
    Picture(Rc<dyn dux_scene::Picture>),
    /// A sign for one that isn't there.
    Missing,
}

#[derive(Clone)]
pub enum Found {
    Loading,
    Ready { picture: Rc<dyn dux_scene::Picture>, natural: Size },
    Failed(Rc<str>),
}

/// A URL, and the size it is wanted at.
type Key = (Rc<str>, [u64; 2]);

#[derive(Default)]
pub struct Pictures {
    all: Rc<RefCell<HashMap<Key, Found>>>,
    /// How many of the text at hand were seen to, with a warning if there is one.
    seen: Cell<usize>,
}

impl Pictures {
    /// For another text. Its warnings start over.
    pub fn renew(&self) {
        self.all.borrow_mut().clear();
        self.seen.set(0);
    }

    /// The `index`th picture of the text, for a size or as it is. When one comes later, `arrived` is told.
    pub fn get(&self, o: &Obj, index: usize, url: &str, size: Size, arrived: fn(&Obj)) -> Found {
        let key: Key = (url.into(), [size.w.to_bits(), size.h.to_bits()]);
        let known = self.all.borrow().get(&key).cloned();
        let found = known.unwrap_or_else(|| self.fetch(o, key, size, arrived));
        if index >= self.seen.get() && !matches!(found, Found::Loading) {
            self.seen.set(index + 1);
            if let Found::Failed(why) = &found {
                o.warn(why);
            }
        }
        found
    }

    fn fetch(&self, o: &Obj, key: Key, size: Size, arrived: fn(&Obj)) -> Found {
        let url = key.0.clone();
        let (auto, clip, scale) = (false, Rect::default(), image::scale(o));
        let r = Request {
            url: url.to_string(),
            size,
            scale,
            auto,
            clip,
            preserve_aspect: false,
            provider: 0,
            in_full: true,
            every_frame: false,
        };
        if !["http://", "https://", "image://"].iter().any(|s| r.url.starts_with(s)) {
            let found = found(file(r), &url);
            self.all.borrow_mut().insert(key, found.clone());
            return found;
        }
        self.all.borrow_mut().insert(key.clone(), Found::Loading);
        let (all, waits) = (Rc::downgrade(&self.all), Rc::new(Cell::new(false)));
        let (at, waited) = (key.clone(), waits.clone());
        let apply = move |o: &Obj, result: ResultImage| {
            let Some(all) = all.upgrade() else { return };
            // Another text may be there by now.
            let mut now = all.borrow_mut();
            let Some(f) = now.get_mut(&at) else { return };
            *f = found(result, &at.0);
            drop(now);
            if waited.get() {
                arrived(o);
            }
        };
        image::request(o, r, true, true, |_| true, apply);
        waits.set(true);
        self.all.borrow().get(&key).cloned().unwrap_or(Found::Loading)
    }
}

fn file(r: Request) -> ResultImage {
    if let Some(d) = decode::cached(&r) {
        return Ok(d);
    }
    let d = Arc::new(decode::file(&r)?);
    decode::remember(r, d.clone());
    Ok(d)
}

fn found(result: Result<Arc<Decoded>, String>, url: &str) -> Found {
    match result {
        Ok(d) => {
            let p = &d.frames[0];
            let natural = Size::new(f64::from(p.width) / d.scale, f64::from(p.height) / d.scale);
            Found::Ready { picture: image::still(d), natural }
        }
        Err(e) if e.starts_with("no image provider") => Found::Failed(format!("Invalid image provider: {url}").into()),
        Err(_) => Found::Failed(format!("Cannot open: {url}").into()),
    }
}

/// Makes room for the pictures of some of a document's blocks. `get` finds one by its place among them, source and the
/// size it is to have.
pub fn place(
    doc: &mut Document,
    t: &dyn TextEngine,
    blocks: Range<usize>,
    mut get: impl FnMut(usize, &str, Size) -> Found,
) -> Vec<Option<Ink>> {
    let mut all = Vec::new();
    rich::make_room(doc, t, blocks, |n, image| {
        let wanted = Size::new(image.width.unwrap_or(0.0), image.height.unwrap_or(0.0));
        let found = Some(&image.source).filter(|s| !s.is_empty()).map(|s| get(n, s, wanted));
        // One from the network has room for the sign, but doesn't get it, as Qt has it.
        let (natural, ink) = match found {
            Some(Found::Ready { picture, natural }) => (natural, Some(Ink::Picture(picture))),
            Some(Found::Loading) => (SIGN, None),
            Some(Found::Failed(_)) if image.source.starts_with("http") => (SIGN, None),
            Some(Found::Failed(_)) | None => (SIGN, Some(Ink::Missing)),
        };
        let is_there = matches!(ink, Some(Ink::Picture(_)));
        all.push(ink);
        match (image.width, image.height) {
            (Some(w), Some(h)) => Size::new(w, h),
            (w, h) if !is_there => Size::new(w.unwrap_or(SIGN.w), h.unwrap_or(SIGN.h)),
            (Some(w), None) => Size::new(w, (w * natural.h / natural.w).round()),
            (None, Some(h)) => Size::new((h * natural.w / natural.h).round(), h),
            (None, None) => natural,
        }
    });
    all
}

/// A document with room for its pictures.
pub struct Roomy {
    from: Rc<Document>,
    pub doc: Rc<Document>,
    pub ink: Vec<Option<Ink>>,
}

impl Roomy {
    /// Only asks for the pictures of blocks that the document before didn't have.
    pub fn new(
        from: Rc<Document>,
        t: &dyn TextEngine,
        before: Option<Self>,
        mut get: impl FnMut(usize, &str, Size) -> Found,
    ) -> Self {
        let ([head, tail], mut blocks, mut ink) = match before.filter(|b| b.from.base == from.base) {
            Some(before) if Rc::ptr_eq(&before.from, &from) => return before,
            Some(before) => (before.from.blocks.common(&from.blocks), before.doc.blocks.clone(), before.ink),
            None => Default::default(),
        };
        let (old, new) = (head..blocks.len() - tail, head..from.blocks.len() - tail);
        let gone = blocks.images_before(old.start)..blocks.images_before(old.end);
        blocks.splice(old, from.blocks.range(new.clone()).cloned());
        let mut doc = Document { blocks, ..(*from).clone() };
        let others = ink.len() - gone.len();
        ink.splice(gone, place(&mut doc, t, new, |n, source, size| get(others + n, source, size)));
        Self { from, doc: Rc::new(doc), ink }
    }
}

/// Those that are there, at the places a page gives them.
pub fn placed(places: &[(usize, Rect)], ink: &[Option<Ink>]) -> Vec<Picture> {
    let one = |(n, rect): &(usize, Rect)| Some(Picture { rect: *rect, ink: ink.get(*n)?.clone()? });
    places.iter().filter_map(one).collect()
}

pub fn paint(all: &[Picture], from: Point, list: &mut DisplayList) {
    for p in all.iter().filter(|p| !p.rect.is_empty()) {
        let dst = Rect { x: from.x + p.rect.x, y: from.y + p.rect.y, ..p.rect };
        let Ink::Picture(picture) = &p.ink else {
            missing(dst, list);
            continue;
        };
        let (width, height) = picture.size();
        list.cmds.push(Cmd::from(ImageCmd {
            source: TextureSource::Picture(picture.clone()),
            src: Rect::new(0.0, 0.0, width.into(), height.into()),
            dst,
            radii: [0.0; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        }));
    }
}

/// The size of the sign for one that is missing.
const SIGN: Size = Size { w: 16.0, h: 16.0 };

/// A sheet of paper with a corner folded, as wide and high as the picture was to be.
fn missing(to: Rect, list: &mut DisplayList) {
    let grey = |v| Paint::Solid(Color::rgba(v, v, v, 1.0));
    let pen =
        Stroke { width: 1.0, cap: Cap::Flat, join: Join::Miter, miter_limit: 4.0, dash: Vec::new(), dash_offset: 0.0 };
    let mut draw = |points: &[(f64, f64)], paper: f32| {
        let at = |(x, y): (f64, f64)| Point::new(to.x + x * to.w / SIGN.w, to.y + y * to.h / SIGN.h);
        let mut path = vec![PathEl::Move(at(points[0]))];
        path.extend(points[1..].iter().map(|p| PathEl::Line(at(*p))));
        path.push(PathEl::Close);
        list.cmds.push(Cmd::from(PathCmd {
            path: Rc::new(Path(path)),
            fill: Some((grey(paper), FillRule::NonZero)),
            stroke: Some((grey(0.66), pen.clone())),
            antialias: true,
        }));
    };
    draw(&[(1.5, 0.5), (10.5, 0.5), (14.5, 4.5), (14.5, 15.5), (1.5, 15.5)], 0.98);
    draw(&[(10.5, 0.5), (10.5, 4.5), (14.5, 4.5)], 0.88);
}
