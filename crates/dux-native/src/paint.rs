use super::{Fade, Insertion};
use dux_scene::{Affine, Clip, Cmd, DisplayList, Point, Rect};
use rune_runtime::render::{
    Instance, Kind, LAYER_SCROLL_FADE_BLUR_PARAM, LayerScrollFadeBlurDraw, LayerTransform, SpatialNode,
    pack_clip_radii, pack_fade, unpack_clip_radii, unpack_fade,
};
use std::borrow::Cow;
use std::rc::Rc;

pub(super) fn positioned<'a>(
    instances: &'a [Instance],
    nodes: &[SpatialNode],
    stops: [f32; 2],
) -> Result<Cow<'a, [Instance]>, String> {
    let Some(first) = instances.iter().position(|i| i.spatial_id() != 0) else { return Ok(Cow::Borrowed(instances)) };
    let mut placed = instances.to_vec();
    for i in &mut placed[first..] {
        let id = i.spatial_id();
        if id == 0 {
            continue;
        }
        let node = nodes.get(id as usize).ok_or("missing Rune spatial node")?;
        *i = i.with_spatial_id(0);
        if i.kind() == Some(Kind::LayerEnd) {
            continue;
        }
        i.translate(node.offset[0], node.offset[1]);
        if node.opacity != 1. {
            i.scale_opacity(node.opacity)
        }
        let is_folded = node.meta & 0xff00 == 0;
        *i =
            is_folded.then(|| seen_in(*i, node, stops)).flatten().ok_or("unsupported overlapping Rune scroll fades")?;
    }
    Ok(Cow::Owned(placed))
}

fn seen_in(i: Instance, node: &SpatialNode, stops: [f32; 2]) -> Option<Instance> {
    let clip = both(i.clip, node.clip);
    if node.fade == [0; 4] && (i.fade == [0; 4] || clip == i.clip) {
        return Some(Instance { clip, ..i });
    }
    if i.fade == [0; 4] && clip == node.clip {
        return Some(Instance { clip, fade: node.fade, ..i });
    }
    let around = Instance { clip: node.clip, fade: node.fade, ..i };
    let has_stops = node.fade[2] & STOPS != 0;
    fading(i, &if has_stops { smooth(around, stops) } else { around }, 0)
}

fn both([l, t, r, b]: [f32; 4], [x, y, u, v]: [f32; 4]) -> [f32; 4] {
    [l.max(x), t.max(y), r.min(u), b.min(v)]
}

pub(super) fn without(all: &[Instance], left_out: std::ops::Range<usize>) -> Cow<'_, [Instance]> {
    if left_out.is_empty() {
        return Cow::Borrowed(all);
    }
    Cow::Owned([&all[..left_out.start], &all[left_out.end..]].concat())
}

/// Rune fades a row, or a list that blurs at its edges, as one. Here each of its parts fades, unblurred.
pub(super) fn faded<'a>(
    instances: Cow<'a, [Instance]>,
    stops: [f32; 2],
    blurs: &[LayerScrollFadeBlurDraw],
) -> Result<Cow<'a, [Instance]>, String> {
    let has_stops = |i: &Instance| i.fade[2] & STOPS != 0;
    let is_layer = |i: &Instance| i.kind() == Some(Kind::Layer);
    let is_soft = |i: &Instance| is_layer(i) && (i.fade != [0; 4] || i.params[3] == LAYER_SCROLL_FADE_BLUR_PARAM);
    if !instances.iter().any(|i| has_stops(i) || is_soft(i)) {
        return Ok(instances);
    }
    let mut all = Vec::with_capacity(instances.len());
    let mut stack: Vec<Level> = Vec::new();
    for (at, mut i) in (0..).zip(instances.iter().copied()) {
        if has_stops(&i) {
            i = smooth(i, stops);
        }
        let around = stack.last().and_then(|level| level.fade);
        match (i.kind(), around) {
            (Some(Kind::Layer), None) if is_soft(&i) => {
                let level = Level::fading(&mut i, at)?;
                all.extend(level.is_kept.then_some(i));
                stack.push(level);
            }
            (Some(Kind::Layer), None) => {
                stack.push(Level { fade: None, is_kept: true });
                all.push(i);
            }
            (Some(Kind::Layer), Some((opened, around))) => {
                let is_even = i.fade[..3] == [0; 3];
                let fade =
                    seen_within(&around, &i).filter(|_| is_even).ok_or("unsupported layer in a fading Rune list")?;
                stack.push(Level { fade: Some((opened, fade)), is_kept: true });
                all.push(i);
            }
            (Some(Kind::LayerEnd), _) => all.extend(stack.pop().is_none_or(|level| level.is_kept).then_some(i)),
            (_, None) => all.push(i),
            (_, Some((opened, around))) => {
                let exempt = blurs.iter().filter(|b| b.layer_instance == opened).flat_map(|b| &b.exempt_ranges);
                let spared = exempt.filter(|r| (r.start..r.end).contains(&at)).fold(0, |all, r| all | r.edge_mask);
                all.push(fading(i, &around, spared).ok_or("unsupported clip in a fading Rune list")?);
            }
        }
    }
    Ok(Cow::Owned(all))
}

struct Level {
    /// The layer with the fade and where it opened, as the parts in this one meet it.
    fade: Option<(u32, Instance)>,
    is_kept: bool,
}

impl Level {
    /// Leaves the fade to the layer's parts. The layer stays only for what else it does.
    fn fading(layer: &mut Instance, at: u32) -> Result<Self, String> {
        if layer.params[3] == LAYER_SCROLL_FADE_BLUR_PARAM {
            layer.params[3] = 0.;
        }
        let is_kept = layer.params != [0., layer.params[1], 0., 0.] || layer.border[1] != 0. || layer.fill[3] != 1.;
        let mut fade = *layer;
        if is_kept {
            fade.fade[3] = 0;
            layer.fade = [0, 0, 0, layer.fade[3]];
        }
        let fade = seen_within(&fade, layer).ok_or("unsupported layer in a fading Rune list")?;
        Ok(Self { fade: Some((at, fade)), is_kept })
    }
}

/// What a fade doesn't reach is drawn without it.
pub(super) fn spared(mut instances: Cow<'_, [Instance]>) -> Cow<'_, [Instance]> {
    let is_spared = |i: &Instance| i.fade[..3] != [0; 3] && is_past_the_fade(i);
    if instances.iter().any(is_spared) {
        let all = instances.to_mut().iter_mut();
        all.filter(|i| is_spared(i)).for_each(|i| i.fade = [0, 0, 0, i.fade[3]]);
    }
    instances
}

fn is_past_the_fade(i: &Instance) -> bool {
    let (widths, passed) = unpack_fade(i.fade);
    let Some([l, t, r, b]) = i.quad_bounds() else { return false };
    let [x, y, u, v] = i.clip;
    let room = [l - x, t - y, u - r, v - b];
    i.fade[2] & STOPS == 0 && (0..4).all(|e| widths[e] == 0. || room[e] >= (1. - passed[e]) * widths[e].abs() + 1.)
}

const STOPS: u32 = 0x8080_8080;

fn fade_words(widths: [f32; 4], passed: [f32; 4], radii: u32) -> [u32; 4] {
    let origin = std::array::from_fn(|e| if e < 2 { -passed[e] } else { passed[e] } * widths[e].abs());
    let [a, b, c, _] = pack_fade(widths, origin, [0.; 4]);
    [a, b, c, radii]
}

fn moved_in(clip: [f32; 4], by: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|e| if e < 2 { clip[e] + by[e] } else { clip[e] - by[e] })
}

/// A fade along stops, as a smooth one from its last clear stop on.
fn smooth(mut i: Instance, stops: [f32; 2]) -> Instance {
    let [lo, hi] = stops.map(|s| (s + 0.5) as u32);
    let byte = |word: u32, at: u32| (word >> at & 0xff) as f32 / 200.;
    let stops = [(byte(lo, 0), byte(lo, 8)), (byte(lo, 16), byte(hi, 0)), (byte(hi, 8), byte(hi, 16))];
    let clear = stops.iter().take_while(|(_, alpha)| *alpha == 0.).map(|(t, _)| *t).fold(0., f32::max);
    let (mut widths, mut passed) = unpack_fade(i.fade);
    let mut cut = [0.; 4];
    for e in (0..4).filter(|e| clear < 1. && i.fade[2] >> (e * 8) & 0x80 != 0) {
        let width = widths[e].abs();
        cut[e] = (clear - passed[e]).max(0.) * width;
        widths[e] = (1. - clear) * width;
        passed[e] = (passed[e] - clear).max(0.) / (1. - clear);
    }
    i.fade = fade_words(widths, passed, i.fade[3]);
    i.clip = moved_in(i.clip, cut);
    i
}

/// A fade as what a stretched layer draws into meets it.
fn seen_within(around: &Instance, layer: &Instance) -> Option<Instance> {
    let [a, b, c, d, x, y] = match layer.layer_transform() {
        None => return Some(*around),
        Some(LayerTransform::Affine(m)) => m,
        Some(_) => return None,
    };
    if (b, c) != (0., 0.) || a <= 0. || d <= 0. {
        return None;
    }
    let mut seen = *around;
    let [l, t, r, b] = around.clip;
    seen.clip = [(l - x) / a, (t - y) / d, (r - x) / a, (b - y) / d];
    let (widths, passed) = unpack_fade(around.fade);
    let widths = std::array::from_fn(|e| widths[e] / [a, d][e % 2]);
    let radii = unpack_clip_radii(around.fade[3]).map(|r| r / a);
    seen.fade = fade_words(widths, passed, pack_clip_radii(seen.clip, radii));
    Some(seen)
}

fn fading(mut i: Instance, around: &Instance, spared: u8) -> Option<Instance> {
    if (i.fade, i.clip) == (around.fade, around.clip) {
        return Some(i);
    }
    if i.fade[..3] != [0; 3] {
        return None;
    }
    let cut = both(i.clip, around.clip);
    let radii = match (i.fade[3], around.fade[3]) {
        (0, 0) => 0,
        (own, 0) => corners_left(own, i.clip, cut),
        (0, outer) if cut == around.clip => outer,
        (own, outer) => corners_of_both((own, i.clip), (outer, around.clip), cut),
    };
    let (mut widths, mut passed) = unpack_fade(around.fade);
    for e in 0..4 {
        if spared >> e & 1 != 0 {
            widths[e] = 0.;
        }
        if widths[e] != 0. {
            passed[e] = (passed[e] + (cut[e] - around.clip[e]).abs() / widths[e].abs()).min(1.);
        }
    }
    i.fade = fade_words(widths, passed, radii);
    i.clip = cut;
    Some(i)
}

fn corners_of_both(inner: (u32, [f32; 4]), outer: (u32, [f32; 4]), cut: [f32; 4]) -> u32 {
    let [own, around] = [inner, outer].map(|(radii, whole)| unpack_clip_radii(corners_left(radii, whole, cut)));
    let [wide, whole] = [unpack_clip_radii(outer.0), outer.1];
    let [l, t, r, b] = std::array::from_fn(|e| (whole[e] - cut[e]).abs());
    let far = [[l, t], [r, t], [r, b], [l, b]];
    let is_inside = |corner: usize| {
        let [x, y] = far[corner].map(|by| wide[corner] - by - own[corner]);
        x <= 0. || y <= 0. || x.hypot(y) + own[corner] <= wide[corner] + 0.01
    };
    pack_clip_radii(cut, std::array::from_fn(|at| if is_inside(at) { own[at] } else { own[at].max(around[at]) }))
}

/// A corner that is cut off leaves a square one.
fn corners_left(radii: u32, whole: [f32; 4], cut: [f32; 4]) -> u32 {
    if whole == cut {
        return radii;
    }
    let [l, t, r, b] = std::array::from_fn(|e| (whole[e] - cut[e]).abs() < 0.01);
    let is_left = [l && t, r && t, r && b, l && b];
    let radii = unpack_clip_radii(radii);
    pack_clip_radii(cut, std::array::from_fn(|corner| if is_left[corner] { radii[corner] } else { 0. }))
}

fn clip(i: &Instance, scale: f64) -> Rect {
    let [l, t, r, b] = i.clip.map(|x| f64::from(x) / scale);
    Rect::new(l, t, r - l, b - t)
}

fn radii(i: &Instance, scale: f64) -> [f64; 4] {
    unpack_clip_radii(i.fade[3]).map(|r| f64::from(r.abs()) / scale)
}

fn list(mut cmds: Vec<Cmd>) -> Cmd {
    if cmds.len() == 1 {
        return cmds.pop().unwrap();
    }
    Cmd::List(Rc::new(DisplayList { cmds }))
}

fn turn(layer: &Instance, scale: f64) -> Result<(Affine, f64), String> {
    match layer.layer_transform() {
        None => Ok((Affine::IDENTITY, 0.)),
        Some(LayerTransform::Rotate { angle, pivot }) => {
            let [x, y] = pivot.map(|v| f64::from(v) / scale);
            let degrees = f64::from(angle.to_degrees());
            let m = Affine::translate(x, y).then_inner(Affine::rotate(degrees)).then_inner(Affine::translate(-x, -y));
            Ok((m, degrees))
        }
        Some(LayerTransform::Affine([a, b, c, d, x, y])) => {
            let [x, y] = [x, y].map(|v| f64::from(v) / scale);
            Ok((Affine([a.into(), c.into(), b.into(), d.into(), x, y]), 0.))
        }
        _ => Err("unsupported Rune layer transform".into()),
    }
}

fn slot(i: &Instance, layer: Option<&Instance>, scale: f64, count: u32) -> Result<Insertion, String> {
    let mark = i.effect_mark().unwrap();
    if u32::MAX - mark >= count {
        return Err(format!("unregistered Rune effect {mark}"));
    }
    if i.params[0] != 0. || i.params[2] != 0. || i.border[2] != 0. || i.radii != [0.; 4] || i.uv != [0.; 4] {
        return Err("unsupported QML slot decoration, clip or backdrop".into());
    }
    let (widths, passed) = unpack_fade(i.fade);
    let [x, y, w, h] = i.rect.map(|v| f64::from(v) / scale);
    let fade =
        Fade { around: clip(i, scale), widths: widths.map(|w| f64::from(w) / scale), passed: passed.map(f64::from) };
    let mut site = Insertion {
        mark,
        rect: Rect::new(x, y, w, h),
        clip: clip(i, scale),
        radii: radii(i, scale),
        opacity: i.fill[3],
        after: list(Vec::new()),
        rotation: 0.,
        scale: f64::from(i.params[3]) / scale,
        blur: 0.,
        fade: Some(fade).filter(|f| f.touches(Rect::new(x, y, w, h))),
    };
    if !site.scale.is_finite() || site.scale <= 0. {
        return Err("invalid QML slot scale".into());
    }
    let Some(layer) = layer else { return Ok(site) };
    if matches!(layer.layer_transform(), Some(LayerTransform::Affine(_))) {
        return Err("unsupported stretched group around a QML slot".into());
    }
    let (m, degrees) = turn(layer, scale)?;
    let is_round = i.fade[3] != 0 || layer.fade[3] != 0;
    if is_round && (degrees != 0. || layer.params[2] != 0.) {
        return Err("unsupported rounded clip around a turned or blurred QML slot".into());
    }
    if layer.fade[3] != 0 {
        if i.fade[3] != 0 && (i.fade[3], i.clip) != (layer.fade[3], layer.clip) {
            return Err("unsupported rounded clip inside another around a QML slot".into());
        }
        site.radii = radii(layer, scale);
    }
    let is_cut = {
        let ([l, t, r, b], [x, y, w, h]) = (i.clip, i.rect);
        x < l - 0.01 || y < t - 0.01 || x + w > r + 0.01 || y + h > b + 0.01
    };
    if degrees != 0. && is_cut {
        return Err("unsupported rotation inside a clipped QML slot".into());
    }
    let center = m.map(Point::new(x + w / 2., y + h / 2.));
    site.rect = Rect::new(center.x - w / 2., center.y - h / 2., w, h);
    site.rotation = degrees;
    site.blur = f64::from(layer.params[2]) / scale;
    if site.blur / site.scale > 32. {
        return Err("QML slot blur exceeds the supported radius".into());
    }
    site.opacity *= layer.fill[3];
    let around = clip(layer, scale);
    // What holds a turned slot is turned with it, and was seen above to be large enough.
    site.clip = if degrees == 0. { around.intersect(site.clip) } else { around };
    Ok(site)
}

pub(super) fn split(
    instances: Cow<'_, [Instance]>,
    scale: f64,
    count: u32,
    mut paint: impl FnMut(&[Instance]) -> Vec<Cmd>,
) -> Result<(Cmd, Vec<Insertion>), String> {
    // After a pause Rune can fold a scroll region into its instances.
    // Keep its scissor outside the rows just as Region::at does. A row
    // touching the edge can cover part of the next pixel after translation.
    let mut append = |cmds: &mut Vec<Cmd>, all: &[Instance]| {
        for run in all.chunk_by(|a, b| a.clip == b.clip && a.fade == b.fade) {
            let first = &run[0];
            let scissor = first.fade == [0; 4]
                && run.iter().any(|i| {
                    let [x, y, w, h] = i.rect;
                    let [l, t, r, b] = first.clip;
                    x == l || y == t || x + w == r || y + h == b
                });
            if scissor {
                cmds.push(Cmd::PushClip(Clip { rect: clip(first, scale), radii: [0.; 4] }));
            }
            cmds.extend(paint(run));
            if scissor {
                cmds.push(Cmd::PopClip);
            }
        }
    };
    let mut first = None;
    let mut slots: Vec<Insertion> = Vec::new();
    let mut stack = Vec::new();
    let mut cmds = Vec::new();
    let mut start = 0;
    for (at, i) in instances.iter().enumerate() {
        let Some(kind) = i.kind() else { return Err("unknown Rune primitive".into()) };
        if !matches!(kind, Kind::Layer | Kind::LayerEnd | Kind::Effect | Kind::BackdropBlur) {
            continue;
        }
        if start < at {
            append(&mut cmds, &instances[start..at]);
        }
        start = at + 1;
        match kind {
            Kind::BackdropBlur => return Err("Rune backdrop blur needs an explicit Quick source".into()),
            Kind::Layer => {
                let is_stretched = matches!(i.layer_transform(), Some(LayerTransform::Affine(_)));
                if i.params[0] != 0. || (i.params[3] != 0. && !is_stretched) || i.fade[..3] != [0; 3] {
                    return Err("unsupported Rune layer filter, blend or clip".into());
                }
                stack.push((at, std::mem::take(&mut cmds)));
            }
            Kind::LayerEnd => {
                let Some((from, mut outer)) = stack.pop() else { return Err("unmatched Rune layer end".into()) };
                let layer = &instances[from];
                if at == from + 2 && instances[from + 1].effect_mark().is_some() {
                    continue;
                }
                if layer.params[2] != 0. {
                    return Err("Rune blur needs a single QML slot".into());
                }
                let (transform, _) = turn(layer, scale)?;
                outer.push(Cmd::PushClip(Clip { rect: clip(layer, scale), radii: radii(layer, scale) }));
                outer.push(Cmd::Save { transform, opacity: layer.fill[3] });
                outer.push(Cmd::Group(Rc::new(DisplayList { cmds })));
                outer.extend([Cmd::Restore, Cmd::PopClip]);
                cmds = outer;
            }
            Kind::Effect => {
                let layer = match stack.as_mut_slice() {
                    [] => None,
                    [(from, outer)]
                        if at == *from + 1
                            && instances.get(at + 1).and_then(Instance::kind) == Some(Kind::LayerEnd) =>
                    {
                        cmds = std::mem::take(outer);
                        Some(&instances[*from])
                    }
                    _ => return Err("unsupported Rune group spanning a QML slot".into()),
                };
                let site = slot(i, layer, scale, count)?;
                if slots.iter().any(|s| s.mark == site.mark) {
                    return Err(format!("duplicate QML slot {}", u32::MAX - site.mark));
                }
                let run = list(std::mem::take(&mut cmds));
                match slots.last_mut() {
                    Some(previous) => previous.after = run,
                    None => first = Some(run),
                }
                slots.push(site);
            }
            _ => unreachable!(),
        }
    }
    if !stack.is_empty() {
        return Err("unclosed Rune layer".into());
    }
    append(&mut cmds, &instances[start..]);
    let last = list(cmds);
    if let Some(slot) = slots.last_mut() {
        slot.after = last;
        return Ok((first.unwrap(), slots));
    }
    Ok((last, slots))
}
