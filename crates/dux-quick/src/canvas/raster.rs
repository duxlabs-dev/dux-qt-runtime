//! Replay Canvas primitives for readback and composites that need destination pixels.
//! Keep geometry until paint, so a series of blends needs just one raster pass.
use super::*;
use ::image::{DynamicImage, ImageFormat, RgbaImage};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use dux_scene::Color;
use resvg::tiny_skia as sk;
use sk::{BlendMode::*, Mask, Pixmap, Transform};

pub(super) struct Shadow {
    pub color: Color,
    pub offset: Point,
    pub blur: f64,
}
pub(super) struct Op {
    pub command: Cmd,
    pub transform: Affine,
    pub alpha: f32,
    pub clips: Rc<Vec<PathCmd>>,
    pub mode: BlendMode,
    pub shadow: Option<Shadow>,
}
pub(super) fn blend(name: &str) -> Option<BlendMode> {
    Some(match name {
        "source-over" => SourceOver,
        "source-in" => SourceIn,
        "source-out" => SourceOut,
        "source-atop" => SourceAtop,
        "destination-over" => DestinationOver,
        "destination-in" => DestinationIn,
        "destination-out" => DestinationOut,
        "destination-atop" => DestinationAtop,
        "copy" => Source,
        "xor" => Xor,
        "lighter" => Plus,
        "qt-clear" => Clear,
        "qt-destination" => Destination,
        "qt-multiply" => Multiply,
        "qt-screen" => Screen,
        "qt-overlay" => Overlay,
        "qt-darken" => Darken,
        "qt-lighten" => Lighten,
        "qt-color-dodge" => ColorDodge,
        "qt-color-burn" => ColorBurn,
        "qt-hard-light" => HardLight,
        "qt-soft-light" => SoftLight,
        "qt-difference" => Difference,
        "qt-exclusion" => Exclusion,
        _ => return None,
    })
}
fn size(w: u32, h: u32) -> Result<sk::IntSize, Error> {
    sk::IntSize::from_wh(w, h)
        .filter(|_| u64::from(w) * u64::from(h) <= 64 << 20)
        .ok_or_else(|| Error::new("invalid canvas size"))
}
fn image_cmd(p: Rc<Pixels>) -> Cmd {
    let r = Rect::new(0., 0., p.width.into(), p.height.into());
    Cmd::from(ImageCmd {
        source: TextureSource::Pixels(p),
        src: r,
        dst: r,
        sampling: Default::default(),
        radii: [0.; 4],
        tint: Color::WHITE,
    })
}
impl Op {
    fn shader(&self, area: Rect) -> Option<&'static str> {
        let full = matches!(&self.command,Cmd::Rect(r) if self.transform.is_axis_aligned() && self.transform.map_rect(r.rect).intersect(area)==area)
            && self.clips.is_empty();
        Some(match self.mode {
            SourceIn if full => "source-in",
            SourceOut if full => "source-out",
            DestinationIn if full => "destination-in",
            DestinationAtop if full => "destination-atop",
            DestinationOut | Clear => "destination-out",
            SourceAtop => "source-atop",
            Xor => "xor",
            Plus => "lighter",
            _ => return None,
        })
    }
}
impl Context {
    pub(super) fn clear(&self) {
        self.ops.borrow_mut().clear();
        self.snapshot.take();
    }
    pub(super) fn display(&self, o: &Obj) -> Result<Vec<Cmd>, Error> {
        let ops = self.ops.borrow();
        let area = area(o);
        // Texture composition covers the full canvas. Qt's painter only replaces
        // pixels under the shape, even in copy and source-in modes.
        let prefix = ops
            .iter()
            .rposition(|op| {
                op.shadow.is_some() || (!matches!(op.mode, SourceOver | DestinationOver) && op.shader(area).is_none())
            })
            .map_or(0, |i| i + 1);
        let mut out = Vec::new();
        if prefix > 0 {
            out.push(image_cmd(self.render(o, &ops[..prefix])?));
        }
        for op in &ops[prefix..] {
            if op.mode == SourceOver && op.transform == Affine::IDENTITY && op.alpha == 1. && op.clips.is_empty() {
                out.push(op.command.clone());
                continue;
            }
            let mut src = Vec::new();
            let save = op.transform != Affine::IDENTITY || op.alpha != 1.;
            if save {
                src.push(Cmd::Save { transform: op.transform, opacity: op.alpha });
            }
            src.push(op.command.clone());
            if save {
                src.push(Cmd::Restore);
            }
            for clip in op.clips.iter() {
                src = composite::compose(vec![Cmd::from(clip.clone())], src, "source-in", area).map_err(Error::new)?;
            }
            if let Some(mode) = op.shader(area) {
                out = composite::compose(out, src, mode, area).map_err(Error::new)?;
            } else if op.mode == DestinationOver {
                src.append(&mut out);
                out = src;
            } else {
                out.extend(src);
            }
        }
        Ok(out)
    }
    pub(super) fn pixels(&self, o: &Obj) -> Result<Rc<Pixels>, Error> {
        self.render(o, &self.ops.borrow())
    }
    fn render(&self, o: &Obj, ops: &[Op]) -> Result<Rc<Pixels>, Error> {
        let r = area(o);
        let (width, height) = (r.w.ceil() as u32, r.h.ceil() as u32);
        let dims = size(width, height)?;
        let cached = self.snapshot.take().filter(|(n, p)| *n <= ops.len() && p.width == width && p.height == height);
        let (start, mut dst) = if let Some((n, p)) = cached {
            if n == ops.len() {
                self.snapshot.replace(Some((n, p.clone())));
                return Ok(p);
            }
            let data = Rc::try_unwrap(p).map(|p| p.rgba.into_vec()).unwrap_or_else(|p| p.rgba.to_vec());
            (n, Pixmap::from_vec(data, dims).unwrap())
        } else {
            (0, Pixmap::new(width, height).unwrap())
        };
        for op in &ops[start..] {
            let mask = op.mask(width, height);
            if let Some(shadow) = &op.shadow {
                let mut src = Pixmap::new(width, height).unwrap();
                op.draw(&mut src, None, SourceOver);
                let mut alpha = ::image::GrayImage::from_fn(width, height, |x, y| {
                    ::image::Luma([src.pixel(x, y).unwrap().alpha()])
                });
                if shadow.blur > 0. {
                    alpha = ::image::imageops::fast_blur(&alpha, (shadow.blur as f32 * 0.5).clamp(0.1, 256.));
                }
                for (p, a) in src.pixels_mut().iter_mut().zip(alpha.into_raw()) {
                    *p = ink(shadow.color.with_opacity(f32::from(a) / 255.)).premultiply().to_color_u8();
                }
                dst.draw_pixmap(
                    shadow.offset.x.round() as i32,
                    shadow.offset.y.round() as i32,
                    src.as_ref(),
                    &sk::PixmapPaint { blend_mode: op.mode, ..Default::default() },
                    Transform::identity(),
                    mask.as_ref(),
                );
            }
            op.draw(&mut dst, mask.as_ref(), op.mode);
        }
        let p = Rc::new(Pixels { width, height, rgba: dst.take().into() });
        self.snapshot.replace(Some((ops.len(), p.clone())));
        Ok(p)
    }
}
fn ink(c: Color) -> sk::Color {
    sk::Color::from_rgba(c.r, c.g, c.b, c.a).unwrap_or(sk::Color::TRANSPARENT)
}
fn point(p: Point) -> sk::Point {
    sk::Point::from_xy(p.x as f32, p.y as f32)
}
fn transform(a: Affine) -> Transform {
    let [a, b, c, d, e, f] = a.0.map(|v| v as f32);
    Transform::from_row(a, b, c, d, e, f)
}
fn shape(path: &Path) -> Option<sk::Path> {
    let mut b = sk::PathBuilder::new();
    for el in &path.0 {
        match *el {
            PathEl::Move(p) => b.move_to(p.x as f32, p.y as f32),
            PathEl::Line(p) => b.line_to(p.x as f32, p.y as f32),
            PathEl::Quad(a, p) => b.quad_to(a.x as f32, a.y as f32, p.x as f32, p.y as f32),
            PathEl::Cubic(a, c, p) => {
                b.cubic_to(a.x as f32, a.y as f32, c.x as f32, c.y as f32, p.x as f32, p.y as f32)
            }
            PathEl::Close => b.close(),
        }
    }
    b.finish()
}
fn pen(s: &Stroke) -> sk::Stroke {
    let w = s.width as f32;
    sk::Stroke {
        width: w,
        miter_limit: s.miter_limit as f32,
        line_cap: match s.cap {
            Cap::Round => sk::LineCap::Round,
            Cap::Flat => sk::LineCap::Butt,
            Cap::Square => sk::LineCap::Square,
        },
        line_join: match s.join {
            Join::Round => sk::LineJoin::Round,
            Join::Bevel => sk::LineJoin::Bevel,
            Join::Miter => sk::LineJoin::Miter,
        },
        dash: sk::StrokeDash::new(s.dash.iter().map(|x| *x as f32 * w).collect(), s.dash_offset as f32 * w),
    }
}
fn rule(r: FillRule) -> sk::FillRule {
    if r == FillRule::OddEven { sk::FillRule::EvenOdd } else { sk::FillRule::Winding }
}
fn rect_path(r: Rect) -> Option<sk::Path> {
    Some(sk::PathBuilder::from_rect(sk::Rect::from_xywh(r.x as f32, r.y as f32, r.w as f32, r.h as f32)?))
}
fn brush(p: &Paint) -> Option<sk::Shader<'static>> {
    let stops = |s: &Stops| s.0.iter().map(|(x, c)| sk::GradientStop::new(*x, ink(*c))).collect();
    let t = Transform::identity();
    let pad = sk::SpreadMode::Pad;
    match p {
        Paint::Solid(c) => Some(sk::Shader::SolidColor(ink(*c))),
        Paint::Linear { from, to, stops: s, .. } => sk::LinearGradient::new(point(*from), point(*to), stops(s), pad, t),
        Paint::Radial { center, radius, focal, focal_radius, stops: s, .. } => sk::RadialGradient::new(
            point(*focal),
            *focal_radius as f32,
            point(*center),
            *radius as f32,
            stops(s),
            pad,
            t,
        ),
        Paint::Conical { center, angle, stops: s } => {
            let m = Affine::translate(center.x, center.y)
                .then_inner(Affine::rotate(-angle))
                .then_inner(Affine::scale(1., -1.));
            sk::SweepGradient::new(point(Point::default()), 0., 360., stops(s), pad, transform(m))
        }
    }
}
impl Op {
    fn mask(&self, w: u32, h: u32) -> Option<Mask> {
        if self.clips.is_empty() {
            return None;
        }
        let mut mask = Mask::new(w, h)?;
        mask.data_mut().fill(255);
        for clip in self.clips.iter() {
            let Some(path) = shape(&clip.path) else {
                mask.data_mut().fill(0);
                break;
            };
            if let Some((_, stroke)) = &clip.stroke {
                if let Some(outline) = path.stroke(&pen(stroke), 1.) {
                    mask.intersect_path(&outline, sk::FillRule::Winding, clip.antialias, Transform::identity());
                } else {
                    mask.data_mut().fill(0)
                }
            } else if let Some((_, r)) = clip.fill.as_ref() {
                mask.intersect_path(&path, rule(*r), clip.antialias, Transform::identity());
            }
        }
        Some(mask)
    }
    fn draw(&self, dst: &mut Pixmap, mask: Option<&Mask>, mode: BlendMode) {
        let t = transform(self.transform);
        fn paint(mut shader: sk::Shader, aa: bool, mode: BlendMode, alpha: f32) -> sk::Paint {
            shader.apply_opacity((alpha * 255.).floor() / 255.);
            sk::Paint { shader, anti_alias: aa, blend_mode: mode, ..Default::default() }
        }
        match &self.command {
            Cmd::Rect(r) => {
                if let (Some(p), Some(b)) = (rect_path(r.rect), brush(&r.fill)) {
                    dst.fill_path(&p, &paint(b, r.antialias, mode, self.alpha), sk::FillRule::Winding, t, mask);
                }
            }
            Cmd::Path(c) => {
                let Some(p) = shape(&c.path) else { return };
                if let Some((f, r)) = &c.fill
                    && let Some(b) = brush(f)
                {
                    dst.fill_path(&p, &paint(b, c.antialias, mode, self.alpha), rule(*r), t, mask);
                }
                if let Some((f, s)) = &c.stroke
                    && let Some(b) = brush(f)
                {
                    let stroke = pen(s);
                    dst.stroke_path(&p, &paint(b, c.antialias, mode, self.alpha), &stroke, t, mask);
                }
            }
            Cmd::Image(i) => {
                _ = i.source.read(|p| {
                    let Some(src) = sk::PixmapRef::from_bytes(&p.rgba, p.width, p.height) else { return };
                    let Some(path) = rect_path(i.dst) else { return };
                    let wrap = if i.sampling.wrap_x == Wrap::Repeat || i.sampling.wrap_y == Wrap::Repeat {
                        sk::SpreadMode::Repeat
                    } else {
                        sk::SpreadMode::Pad
                    };
                    let quality =
                        if i.sampling.smooth { sk::FilterQuality::Bilinear } else { sk::FilterQuality::Nearest };
                    let m = Affine::translate(i.dst.x, i.dst.y)
                        .then_inner(Affine::scale(i.dst.w / i.src.w, i.dst.h / i.src.h))
                        .then_inner(Affine::translate(-i.src.x, -i.src.y));
                    let shader = sk::Pattern::new(src, wrap, quality, 1., transform(m));
                    dst.fill_path(&path, &paint(shader, false, mode, self.alpha), sk::FillRule::Winding, t, mask);
                })
            }
            _ => unreachable!("Canvas only emits rectangles, paths and images"),
        }
    }
}
fn data(o: &Obj, width: u32, height: u32, rgba: &[u8]) -> Value {
    let js = o.engine().js();
    let bytes = js.with(|c| {
        let v = c.new_bytes(rgba);
        js.from_js(c, v)
    });
    js.object(&[("width", (width as f64).into()), ("height", (height as f64).into()), ("data", bytes)])
}
pub(super) fn image_data(o: &Obj, v: &Value) -> Option<Pixels> {
    let Value::Js(r) = v else { return None };
    let js = o.engine().js();
    let width = js.get(r, "width").number() as u32;
    let height = js.get(r, "height").number() as u32;
    size(width, height).ok()?;
    let bytes = js.get(r, "data");
    let mut rgba = js.with(|c| {
        let v = js.to_js(c, &bytes);
        c.bytes(v).filter(|b| b.len() == width as usize * height as usize * 4).map(<[u8]>::to_vec)
    })?;
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for v in &mut p[..3] {
            *v = ((u16::from(*v) * a + 127) / 255) as u8
        }
    }
    Some(Pixels { width, height, rgba: rgba.into() })
}
fn straight(p: &mut [u8; 4]) {
    let a = u16::from(p[3]);
    if a > 0 && a < 255 {
        for c in &mut p[..3] {
            *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8
        }
    }
}
fn extract(p: &Pixels, r: Rect) -> Result<Vec<u8>, Error> {
    let (w, h) = (r.w as u32, r.h as u32);
    size(w, h)?;
    let mut bytes = vec![0; w as usize * h as usize * 4];
    let x = r.x as i64;
    let start = x.clamp(0, p.width.into());
    let end = x.saturating_add(w.into()).clamp(0, p.width.into());
    if end <= start {
        return Ok(bytes);
    }
    let count = (end - start) as usize * 4;
    for y in 0..h {
        let sy = (r.y as i64).saturating_add(y.into());
        if !(0..i64::from(p.height)).contains(&sy) {
            continue;
        }
        let at = (sy as usize * p.width as usize + start as usize) * 4;
        let dst = (y as usize * w as usize + (start - x) as usize) * 4;
        bytes[dst..dst + count].copy_from_slice(&p.rgba[at..at + count]);
    }
    bytes.as_chunks_mut::<4>().0.iter_mut().for_each(straight);
    Ok(bytes)
}
pub(super) fn get(o: &Obj, a: &[Value]) -> R {
    let Some(canvas) = o.parent() else { return Ok(Value::Null) };
    let r = rect(a);
    if r.is_empty() {
        return Err(Error::new("getImageData(): Invalid arguments"));
    }
    let p = state(o).pixels(&canvas)?;
    Ok(data(o, r.w as u32, r.h as u32, &extract(&p, r)?))
}
pub(super) fn create(o: &Obj, a: &[Value]) -> R {
    let (w, h) = if let [v] = a {
        if let Value::Js(r) = v {
            let js = o.engine().js();
            (js.get(r, "width").number() as u32, js.get(r, "height").number() as u32)
        } else if let Some((source, _, r)) = picture(o, v)
            && let Some(copied) = source.read(|p| extract(p, r).map(|px| data(o, p.width, p.height, &px)))
        {
            return copied;
        } else {
            return Ok(Value::Null);
        }
    } else {
        (num(a, 0) as u32, num(a, 1) as u32)
    };
    size(w, h)?;
    Ok(data(o, w, h, &vec![0; w as usize * h as usize * 4]))
}
pub(super) fn put(o: &Obj, a: &[Value]) -> R {
    if a.len() < 7 {
        return Ok(Value::Undefined);
    }
    let Some(p) = a.first().and_then(|v| image_data(o, v)) else { return Err(Error::new("expected ImageData")) };
    let dirty = rect(&a[3..]);
    let normalized = Rect::new(dirty.x.min(dirty.right()), dirty.y.min(dirty.bottom()), dirty.w.abs(), dirty.h.abs());
    let crop = normalized.intersect(Rect::new(0., 0., p.width.into(), p.height.into()));
    if crop.is_empty() {
        return Ok(Value::Undefined);
    }
    // Qt applies the source rectangle to a copy already cropped to that
    // rectangle. Sample the resulting subregion without making the copy.
    let src = crop.intersect(crop.translate(crop.x, crop.y));
    if src.is_empty() {
        return ok(o);
    }
    let cmd = ImageCmd {
        source: TextureSource::Pixels(Rc::new(p)),
        src,
        dst: Rect::new(num(a, 1), num(a, 2), src.w, src.h),
        sampling: Default::default(),
        radii: [0.; 4],
        tint: Color::WHITE,
    };
    emit(o, Cmd::from(cmd), state(o).matrix.get(), false)
}
fn export(o: &Obj) -> Result<Rc<Pixels>, Error> {
    let ctx = o.obj(canvas::CONTEXT).ok_or_else(|| Error::new("canvas has no context"))?;
    state(&ctx).pixels(o)
}
pub(super) fn data_url(o: &Obj, a: &[Value]) -> R {
    let (mime, format) = match key(a).to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => ("image/jpeg", ImageFormat::Jpeg),
        "image/webp" => ("image/webp", ImageFormat::WebP),
        _ => ("image/png", ImageFormat::Png),
    };
    let p = export(o)?;
    let mut rgba = p.rgba.to_vec();
    if format != ImageFormat::Jpeg {
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(straight);
    }
    let mut img = DynamicImage::ImageRgba8(RgbaImage::from_raw(p.width, p.height, rgba).unwrap());
    // What shows through is black, as Qt has it.
    if format == ImageFormat::Jpeg {
        img = img.into_rgb8().into();
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, format).map_err(|e| Error::new(e.to_string()))?;
    Ok(Value::str(format!("data:{mime};base64,{}", STANDARD.encode(bytes.into_inner()))))
}
pub(super) fn save_file(o: &Obj, a: &[Value]) -> R {
    let mut p = export(o)?;
    if let Some(s) = a.get(1).and_then(Value::as_size)
        && !s.is_empty()
    {
        size(s.w as u32, s.h as u32)?;
        let own = Pixels { width: p.width, height: p.height, rgba: p.rgba.to_vec().into() };
        p = Rc::new(crate::decode::resize(own, s.w as u32, s.h as u32));
    }
    let path = crate::decode::target(&key(a)).map_err(Error::new)?;
    Ok(Value::Bool(crate::decode::save(&p, &path).is_ok()))
}
