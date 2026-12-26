use super::super::lists::moved_box;
use super::*;
use rune_paint::shader_consts::{IMAGE_FLAG_DISPLAY_P3, IMAGE_FLAG_OPAQUE, IMAGE_FLAG_PREMULTIPLIED, IMAGE_FLAG_TINT};
use rune_paint::{KIND_GRADIENT, KIND_RADIAL, KIND_SEGMENT, KIND_TRIANGLE, unpack_clip_radii, unpack_fade};
use rune_render_core::upload::occlude::candidate_bounds;

/// What a native view draws, in device pixels from its own corner.
struct Fragment {
    _resident: Rc<crate::text::Residency>,
    scale: f64,
    runs: Runs,
    /// All of it, where something is in the runs that must not be waited for.
    all: Box<[Instance]>,
}

/// In the order they are drawn. The shaders of Quick's own items draw all but a few: they move as those do, and are
/// there for the first frame.
#[derive(Default)]
struct Runs {
    all: Vec<Run>,
    glyphs: Vec<Glyph>,
    boxes: Vec<Instance>,
}

struct Run {
    /// Where the piece itself clips.
    clip: Option<Clip>,
    what: What,
}

enum What {
    /// Upright, on whole pixels.
    Glyphs { count: usize, page: u8, area: Area },
    /// Shadows, gradients, pictures, lines and triangles too.
    Boxes(usize),
    /// These and glyphs where the clip of their own is soft, of all.
    Soft(Range<usize>),
    /// Only Rune's shader for everything draws these, of all.
    Rune(Range<usize>),
}

/// What of an instance's clip there is to see.
enum Cut {
    None,
    To(Clip),
    Soft,
    /// Its corners are no circle's.
    Rune,
}

pub fn fragment(rect: Rect, scale: f64, instances: &[Instance], resident: Rc<crate::text::Residency>) -> Cmd {
    let runs = Runs::of(instances, scale, false);
    let all: Box<[Instance]> = if runs.of_all() { instances.into() } else { Box::default() };
    let rect = runs.areas(&all).map(|a| outward(a, scale)).fold(rect, Rect::union);
    Cmd::Fragment { rect, data: Rc::new(Fragment { scale, runs, all, _resident: resident }) }
}

/// The same drawn by our shaders and by Rune's.
#[cfg(test)]
pub(in crate::render) fn ours_and_runes(
    rect: Rect,
    instances: &[Instance],
    resident: &Rc<crate::text::Residency>,
) -> (Cmd, Cmd) {
    let ours = fragment(rect, 1.0, instances, resident.clone());
    let Cmd::Fragment { rect, data } = &ours else { unreachable!() };
    assert!(data.downcast_ref().is_some_and(|f: &Fragment| !f.runs.has_rune()));
    let run = Run { clip: None, what: What::Rune(0..instances.len()) };
    let runs = Runs { all: vec![run], ..Default::default() };
    let runes = Fragment { scale: 1.0, runs, all: instances.into(), _resident: resident.clone() };
    let runes = Cmd::Fragment { rect: *rect, data: Rc::new(runes) };
    (ours, runes)
}

impl Runs {
    /// If `now`, what only Rune's shader draws is left out, and what fades is cut instead.
    fn of(instances: &[Instance], scale: f64, now: bool) -> Self {
        let mut runs = Self::default();
        for (at, i) in instances.iter().enumerate() {
            let mut i = *i;
            if now {
                i.fade[..3].fill(0);
            }
            let cut = cut(&i, scale);
            let is_glyph = is_plain_glyph(&i);
            // The shader for quads has no soft clips.
            let is_soft_gradient = matches!(cut, Cut::Soft) && is_plain_gradient(&i);
            let is_plain = is_glyph || is_plain_box(&i) || is_plain_gradient(&i);
            if matches!(cut, Cut::Rune) || is_soft_gradient || !is_plain {
                match runs.all.last_mut() {
                    _ if now => {}
                    Some(Run { what: What::Rune(range), .. }) if range.end == at => range.end += 1,
                    _ => runs.all.push(Run { clip: None, what: What::Rune(at..at + 1) }),
                }
                continue;
            }
            if matches!(cut, Cut::Soft) {
                match runs.all.last_mut() {
                    Some(Run { what: What::Soft(range), .. }) if range.end == at => range.end += 1,
                    _ => runs.all.push(Run { clip: None, what: What::Soft(at..at + 1) }),
                }
                continue;
            }
            let clip = if let Cut::To(clip) = cut { Some(clip) } else { None };
            match is_glyph {
                true => runs.push_glyph(&i, clip),
                false => runs.push_box(i, clip),
            }
        }
        runs
    }

    fn push_glyph(&mut self, i: &Instance, mut clip: Option<Clip>) {
        let mut edges = [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY];
        if clip.as_ref().is_some_and(|c| c.radii == [0.0; 4]) && i.clip.into_iter().all(is_whole) {
            clip = None;
            edges = i.clip;
        }
        let Some(glyph) = Glyph::cut(i.rect, [i.uv[0], i.uv[1]], ink(i.fill), edges, Glyph::power(i.params[3])) else {
            return;
        };
        self.glyphs.push(glyph);
        let (of, new) = (i.params[2] as u8, glyph.rect.map(f32::from));
        if let Some(Run { clip: c, what: What::Glyphs { count, page, area } }) = self.all.last_mut()
            && *c == clip
            && *page == of
        {
            *count += 1;
            *area = union(*area, new);
            return;
        }
        self.all.push(Run { clip, what: What::Glyphs { count: 1, page: of, area: new } });
    }

    fn push_box(&mut self, mut i: Instance, clip: Option<Clip>) {
        if size(meeting(area_of(&i), i.clip)) <= 0.0 {
            return;
        }
        i.fade = [0; 4];
        self.boxes.push(i);
        match self.all.last_mut() {
            Some(Run { clip: c, what: What::Boxes(count) }) if *c == clip => *count += 1,
            _ => self.all.push(Run { clip, what: What::Boxes(1) }),
        }
    }

    fn has_rune(&self) -> bool {
        self.all.iter().any(|r| matches!(r.what, What::Rune(_)))
    }

    fn has_soft(&self) -> bool {
        self.all.iter().any(|r| matches!(r.what, What::Soft(_)))
    }

    /// Whether they are of all instances of the piece.
    fn of_all(&self) -> bool {
        self.has_rune() || self.has_soft()
    }

    /// Whether it can be drawn at another size than it was made for.
    fn can_grow(&self) -> bool {
        !self.of_all() && !self.boxes.iter().any(is_stroke)
    }

    fn has_round_clip(&self) -> bool {
        self.all.iter().any(|r| r.clip.as_ref().is_some_and(|c| c.radii != [0.0; 4]))
    }

    /// Whether the shader for quads can stand in for the others.
    fn has_only_boxes(&self) -> bool {
        self.boxes.iter().all(|i| [KIND_RECT, KIND_SHADOW].contains(&i.params[1]) || is_gradient(i))
    }

    /// The pixels it draws into. `all` as in [`Fragment`].
    fn areas(&self, all: &[Instance]) -> impl Iterator<Item = Area> {
        let glyphs = self.all.iter().filter_map(|r| match &r.what {
            What::Glyphs { area, .. } => Some(*area),
            _ => None,
        });
        let boxes = self.boxes.iter().map(|i| meeting(area_of(i), i.clip));
        glyphs.chain(boxes).chain(all.iter().filter_map(drawn))
    }
}

fn drawn(i: &Instance) -> Option<Area> {
    candidate_bounds(i).or_else(|| i.quad_bounds())
}

fn is_stroke(i: &Instance) -> bool {
    [KIND_SEGMENT, KIND_TRIANGLE].contains(&i.params[1])
}

fn is_gradient(i: &Instance) -> bool {
    [KIND_GRADIENT, KIND_RADIAL].contains(&i.params[1])
}

fn area_of(i: &Instance) -> Area {
    if [KIND_SHADOW, KIND_SEGMENT, KIND_TRIANGLE].contains(&i.params[1])
        && let Some(r) = i.quad_bounds()
    {
        return r;
    }
    let [x, y, w, h] = i.rect;
    [x, y, x + w, y + h]
}

fn is_whole(v: f32) -> bool {
    v as i32 as f32 == v
}

fn cut(i: &Instance, scale: f64) -> Cut {
    let (widths, passed) = unpack_fade(i.fade);
    let radii = unpack_clip_radii(i.fade[3]);
    let [l, t, r, b] = area_of(i);
    let on_pixels = i.clip.into_iter().all(is_whole);
    // The soft edges of the box itself, where the clip may lie within a pixel.
    let area = if on_pixels { [l, t, r, b] } else { [l.floor(), t.floor(), r.ceil(), b.ceil()] };
    // How far in from each edge it is whole.
    let soft: [f32; 4] = std::array::from_fn(|e| widths[e].abs() * (1.0 - passed[e]).max(0.0));
    let [x0, y0, x1, y1] = i.clip;
    let clear = [x0 + soft[0], y0 + soft[1], x1 - soft[2], y1 - soft[3]];
    let is_soft = soft != [0.0; 4] && !holds(&clear, &area);
    // Its fade is along steps.
    if is_soft && i.fade[2] & 0x8080_8080 != 0 {
        return Cut::Rune;
    }
    // A continuous corner begins further from it than its radius.
    let half = (x1 - x0).min(y1 - y0) / 2.0;
    let corner = radii.iter().map(|r| if *r < 0.0 { 2.0 * half.min(-r) } else { half.min(*r) }).fold(0.0, f32::max);
    let beside = [[x0 + corner, y0, x1 - corner, y1], [x0, y0 + corner, x1, y1 - corner]];
    let is_round = !beside.iter().any(|c| holds(c, &area));
    if is_round && radii.iter().any(|r| *r < 0.0) {
        return Cut::Rune;
    }
    if is_soft {
        return Cut::Soft;
    }
    if !is_round {
        return Cut::None;
    }
    let [l, t, r, b] = i.clip.map(|v| f64::from(v) / scale);
    Cut::To(Clip { rect: Rect::new(l, t, r - l, b - t), radii: radii.map(|r| f64::from(r) / scale) })
}

/// Whether [`Shape`] has a shader for it, apart from its clip.
fn is_plain_box(i: &Instance) -> bool {
    let whole = i.uv == [0.0; 4];
    match i.params[1] {
        KIND_RECT => whole && i.params[2] <= 0.5 && i.radii.iter().all(|r| *r >= 0.0),
        KIND_SHADOW => whole,
        KIND_SEGMENT | KIND_TRIANGLE => true,
        KIND_IMAGE => {
            const FLAGS: u32 = IMAGE_FLAG_PREMULTIPLIED | IMAGE_FLAG_TINT | IMAGE_FLAG_DISPLAY_P3 | IMAGE_FLAG_OPAQUE;
            // Clamped.
            i.params[2] as u32 & !FLAGS == 0 && i.params[3] <= 1.0 && i.radii.iter().all(|r| *r >= 0.0)
        }
        _ => false,
    }
}

/// Whether the shader for quads draws it, apart from its clip: from top to bottom without a border, along a line, or
/// around a circle. An ellipse too, where the box has no round corners to be stretched with it.
fn is_plain_gradient(i: &Instance) -> bool {
    let [x, y, w, h] = i.uv;
    let is_known = match i.params[1] {
        KIND_GRADIENT => i.params[0] == 0.0,
        KIND_RADIAL if w == 0.0 && h == 0.0 => [x, y] != [0.0; 2],
        KIND_RADIAL => w > 0.0 && h > 0.0 && (w == h || i.radii == [0.0; 4]),
        _ => false,
    };
    is_known && i.params[2] <= 0.5 && i.radii.iter().all(|r| *r >= 0.0)
}

fn is_plain_glyph(i: &Instance) -> bool {
    i.params[0] == 0.0
        && i.params[1] == KIND_GLYPH
        && i.params[3] > 0.0
        && i.radii == [0.0; 4]
        && i.uv[2] == 0.0
        && i.uv[3] == 0.0
        && i.rect.into_iter().all(is_whole)
        && area_of(i).iter().all(|v| v.abs() < 16384.0)
}

fn outward([l, t, r, b]: Area, scale: f64) -> Rect {
    let [l, t] = [l, t].map(|v| f64::from(v.floor()) / scale);
    let [r, b] = [r, b].map(|v| f64::from(v.ceil()) / scale);
    Rect::new(l, t, r - l, b - t)
}

impl Flatten<'_> {
    pub(super) fn fragment(&mut self, cmd: &Cmd, rect: Rect, data: &dyn std::any::Any) {
        let Some(view) = data.downcast_ref::<Fragment>() else { return self.problem("unknown display list fragment") };
        if rect.is_empty() || self.culled(self.m.map_rect(rect)) {
            return;
        }
        let [a, b, c, d, ..] = self.m.0;
        let grown = a / view.scale;
        let is_upright = [b, c, d] == [0., 0., a] && grown > 0.;
        if !is_upright || grown != 1. && !view.runs.can_grow() {
            return self.through_texture(cmd, rect, view.scale);
        }
        let for_now;
        let mut runs = &view.runs;
        let lacks = |shape| self.pipeline.later.shape(shape).is_none();
        let soft = [Shape::Clipped, Shape::Shadow, Shape::Image, Shape::Glyph, Shape::Stroke];
        if runs.has_rune() && lacks(Shape::Native) || runs.has_soft() && soft.into_iter().any(lacks) {
            (self.loose, self.scene.lacks) = (true, true);
            for_now = Runs::of(&view.all, view.scale, true);
            runs = &for_now;
        }
        // The shaders for these know a single rounded clip, or their own.
        let is_bare = |runs: &Runs| self.clip.for_rune().is_some() && !runs.has_round_clip();
        if self.clip.node != 0 && (runs.of_all() || !runs.has_only_boxes() && !is_bare(runs)) {
            return self.through_texture(cmd, rect, view.scale);
        }
        self.runs(runs, &view.all, rect, grown as f32);
    }

    fn runs(&mut self, runs: &Runs, all: &[Instance], rect: Rect, grown: f32) {
        let [.., x, y] = self.m.0;
        let by = [x as f32, y as f32];
        // Rune's shader puts a glyph between two pixels on the first.
        let whole = by.map(|v| (v - 0.5).ceil());
        let is_grown = grown != 1.;
        self.loose |= is_grown;
        let (mut glyphs, mut boxes) = (&runs.glyphs[..], &runs.boxes[..]);
        for run in &runs.all {
            let around = self.clip;
            if let Some(clip) = &run.clip {
                self.push_clip(clip);
            }
            match &run.what {
                What::Glyphs { count, page, area } => {
                    let (these, rest) = glyphs.split_at(*count);
                    glyphs = rest;
                    let from = self.scene.flat.glyphs.len();
                    let (outer, node, opacity) = (self.clip.rect, self.clip.node, self.opacity);
                    let (drawn, paints) = (&mut self.scene.flat.glyphs, &mut self.scene.paints);
                    if is_grown {
                        drawn.extend(these.iter().filter_map(|g| g.grown(grown, by, opacity, outer, node, paints)));
                    } else {
                        drawn.extend(these.iter().filter_map(|g| g.moved(whole, opacity, outer, node)));
                        self.trace(moved_box(*area, whole));
                    }
                    self.note_glyphs(from, Some(*page));
                }
                What::Boxes(count) => {
                    let (these, rest) = boxes.split_at(*count);
                    boxes = rest;
                    for i in these.chunk_by(|a, b| is_stroke(a) && is_stroke(b)) {
                        match i {
                            [first, ..] if is_stroke(first) => self.strokes(i, by),
                            _ => i.iter().for_each(|i| self.piece_box(*i, by, grown)),
                        }
                    }
                }
                What::Soft(range) => self.soft(&all[range.clone()], by),
                What::Rune(range) => self.runes(&all[range.clone()], by, rect),
            }
            self.clip = around;
        }
    }

    fn piece_box(&mut self, mut i: Instance, by: [f32; 2], grown: f32) {
        if grown != 1. {
            grow(&mut i, grown);
        }
        i.translate(by[0], by[1]);
        i.scale_opacity(self.opacity);
        let area = area_of(&i);
        self.trace(area);
        if self.clip.is_empty() || self.split_box(&i, area) {
            return;
        }
        if is_gradient(&i) {
            return self.gradient(&i);
        }
        if i.params[1] == KIND_IMAGE {
            self.note(hash(0, bytemuck::bytes_of(&i.uv)));
        }
        match self.clip.for_rune() {
            Some((clip, scissor)) => self.push_other(i, clip, scissor),
            None => self.stand_in(&i),
        }
    }

    /// One that [`is_plain_gradient`].
    fn gradient(&mut self, i: &Instance) {
        const CLEAR: [f32; 4] = [0.0; 4];
        let [x, y, w, h] = i.rect;
        // From the box's own corner, so that it moves as it is.
        let (mut kind, mut geometry, mut focal) = (1.0, [0.0, 0.0, 0.0, h], [0.0; 4]);
        let mut wider = 1.0;
        let (mut stops, mut n) = ([(0.0, CLEAR); 4], 0);
        let mut stop = |at: f32, color: [f32; 4]| {
            stops[n] = (at, color);
            n += 1;
        };
        if i.params[1] == KIND_GRADIENT {
            stop(0.0, i.fill);
            stop(1.0, i.uv);
        } else {
            let [a, b, across, radius] = i.uv;
            if radius > 0.0 {
                wider = across / radius;
                let a = a / wider;
                (kind, geometry, focal) = (2.0, [a, b, radius, 0.0], [a, b, 0.0, 0.0]);
            } else {
                // Half of the way lies on each side of the middle.
                let half = [a, b].map(|v| v / (a * a + b * b) / 2.0);
                let middle = [w / 2.0, h / 2.0];
                let [from, to] = [-1.0, 1.0].map(|s| [middle[0] + half[0] * s, middle[1] + half[1] * s]);
                geometry = [from[0], from[1], to[0], to[1]];
            }
            // Rune has a box for each two stops. Two more tell where another box goes on.
            let is_open = |t: f32| if t >= 1.5 { (t - 2.0, true) } else { (t, false) };
            let ((t0, before), (t1, after)) = (is_open(i.params[0]), is_open(i.params[3]));
            if before {
                stop(t0, CLEAR);
            }
            stop(t0, i.fill);
            stop(t1, i.border);
            if after {
                stop(t1, CLEAR);
            }
        }
        let paints = &mut self.scene.paints;
        let at = paints.len() as u32;
        paints.extend([[kind, 0.0, n as f32, 1.0], geometry, focal]);
        paints.extend(stops[..n].iter().flat_map(|(at, color)| [[*at, 0.0, 0.0, 0.0], *color]));
        let q = Quad {
            m: [wider, 0.0, 0.0, 1.0],
            rect: [0.0, 0.0, w / wider, h],
            radii: i.radii.map(|r| r.min(w.min(h) / 2.0)),
            params: [x, y, 0.0, 0.0],
            clip: self.clip.rect,
            refs: [quad::RECT, at, self.clip.node, 1],
            ..Quad::zeroed()
        };
        self.place_quad(q, Affine([f64::from(wider), 0.0, 0.0, 1.0, f64::from(x), f64::from(y)]), None);
    }

    /// Fills the inside of a large box without blending.
    fn split_box(&mut self, i: &Instance, area: Area) -> bool {
        let is_whole = area.into_iter().all(is_whole) || i.radii.iter().all(|r| *r > 0.);
        let is_bare = i.params[1] == KIND_RECT && i.params[0] == 0.;
        is_bare && is_whole && self.clip.node == 0 && self.split(area, i.radii, 0., i.fill, [0.; 4], None)
    }

    /// A path may be of thousands of them.
    fn strokes(&mut self, these: &[Instance], by: [f32; 2]) {
        let from = self.scene.flat.instances.len();
        let mut area = None;
        let clip = self.clip.for_rune().filter(|_| !self.clip.is_empty());
        for mut i in these.iter().copied() {
            i.translate(by[0], by[1]);
            i.scale_opacity(self.opacity);
            let own = area_of(&i);
            area = Some(area.map_or(own, |a| union(a, own)));
            if let Some((clip, _)) = &clip {
                clip.apply(&mut i);
                self.scene.flat.instances.push(i);
            }
        }
        area.into_iter().for_each(|a| self.trace(a));
        let Some((_, scissor)) = clip else { return };
        if self.pipeline.later.shape(Shape::Stroke).is_some() {
            return self.note_instances(from, Shape::Stroke, scissor);
        }
        self.scene.flat.instances.truncate(from);
        (self.loose, self.scene.lacks) = (true, true);
    }

    /// What has a clip of its own, in no rounded one.
    fn soft(&mut self, these: &[Instance], by: [f32; 2]) {
        for run in these.chunk_by(|a, b| Shape::of(a) == Shape::of(b) && a.clip == b.clip) {
            let from = self.scene.flat.instances.len();
            for mut i in run.iter().copied() {
                i.translate(by[0], by[1]);
                i.scale_opacity(self.opacity);
                if i.params[1] == KIND_IMAGE {
                    self.note(hash(0, bytemuck::bytes_of(&i.uv)));
                }
                self.trace(area_of(&i));
                self.scene.flat.instances.push(i);
            }
            let cuts = !holds(&self.clip.rect, &self.scene.flat.instances[from].clip);
            // A list that moves would take the cut along.
            self.loose |= cuts;
            self.note_instances(from, Shape::of(&run[0]), cuts.then_some(self.clip.rect));
        }
    }

    fn runes(&mut self, instances: &[Instance], by: [f32; 2], rect: Rect) {
        self.loose = true;
        let [l, t, r, b] = edges(self.m.map_rect(rect));
        let cut = meeting(self.clip.rect, [l.floor(), t.floor(), r.ceil(), b.ceil()]);
        let from = self.scene.flat.instances.len();
        for mut i in instances.iter().copied() {
            i.translate(by[0], by[1]);
            i.scale_opacity(self.opacity);
            if i.params[1] == KIND_IMAGE {
                self.note(hash(0, bytemuck::bytes_of(&i.uv)));
            }
            self.scene.flat.instances.push(i);
        }
        self.note_instances(from, Shape::Native, Some(cut));
    }
}

fn grow(i: &mut Instance, by: f32) {
    i.rect = i.rect.map(|v| v * by);
    i.clip = i.clip.map(|v| v * by);
    i.radii = i.radii.map(|v| v * by);
    match i.params[1] {
        KIND_RECT => i.params[0] *= by,
        KIND_SHADOW => i.params[2] *= by,
        // Along a line it has how far a pixel is.
        KIND_RADIAL if i.uv[2] == 0. => i.uv = i.uv.map(|v| v / by),
        KIND_RADIAL => i.uv = i.uv.map(|v| v * by),
        _ => {}
    }
}

pub(in crate::render) fn draw_fragment(
    renderer: &rune_render_core::Renderer,
    pass: &mut gpu::RenderPass<'_>,
    range: std::ops::Range<u32>,
) {
    use rune_render_core::BatchBind;

    let first = renderer.image_batches.partition_point(|(batch, _)| batch.end <= range.start);
    for (batch, page) in &renderer.image_batches[first..] {
        if batch.start >= range.end {
            break;
        }
        let group = match *page {
            BatchBind::Image(index) => {
                renderer.images.get(index).and_then(Option::as_ref).map_or(&renderer.bind_group, |image| &image.1)
            }
            BatchBind::Glyph(index) => {
                let Some((_, group)) = renderer.atlas_pages.get(index) else { continue };
                group
            }
        };
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..4, range.start.max(batch.start)..range.end.min(batch.end));
    }
}
