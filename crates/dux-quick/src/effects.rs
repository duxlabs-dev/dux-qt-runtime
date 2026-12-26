//! QtQuick.Effects.
use crate::{
    item::{self, ITEM, Visual},
    texture::{self, Capture},
};
use dux_engine::{Atom, Engine, Native, Obj, Slot, Value, class};
use dux_scene::{
    Clip, Cmd, Color, DisplayList, EffectCmd, EffectMask, EffectShadow, Point, Rect, ShadowCmd, TextureSource,
};
use std::cell::Cell;
use std::rc::Rc;

class! {
    pub MULTI "MultiEffect":ITEM,mod multi{
        state: |_|Rc::new(Multi::default());
        props{
            SOURCE "source":Ty::Object("Item");
            AUTO "autoPaddingEnabled":Ty::Bool=>Def::Bool(true);
            PADDING "paddingRect":Ty::Rect;
            BRIGHTNESS "brightness":Ty::Real;
            CONTRAST "contrast":Ty::Real;
            SATURATION "saturation":Ty::Real;
            COLORIZATION "colorization":Ty::Real;
            COLOR "colorizationColor":Ty::Color=>Def::Color(1.,0.,0.,1.);
            BLUR_ENABLED "blurEnabled":Ty::Bool;
            BLUR "blur":Ty::Real;
            MAX "blurMax":Ty::Int=>Def::Num(32.);
            MULTIPLIER "blurMultiplier":Ty::Real;
            SHADOW "shadowEnabled":Ty::Bool;
            OPACITY "shadowOpacity":Ty::Real=>Def::Num(1.);
            SHADOW_BLUR "shadowBlur":Ty::Real=>Def::Num(1.);
            X "shadowHorizontalOffset":Ty::Real;
            Y "shadowVerticalOffset":Ty::Real;
            SHADOW_COLOR "shadowColor":Ty::Color;
            SCALE "shadowScale":Ty::Real=>Def::Num(1.);
            MASK "maskEnabled":Ty::Bool;
            MASK_SOURCE "maskSource":Ty::Object("Item");
            MIN "maskThresholdMin":Ty::Real;
            LOW "maskSpreadAtMin":Ty::Real;
            HIGH "maskThresholdMax":Ty::Real=>Def::Num(1.);
            TOP "maskSpreadAtMax":Ty::Real;
            INVERT "maskInverted":Ty::Bool;
            RECT "itemRect":Ty::Rect,flag::READONLY;
            FRAGMENT "fragmentShader":Ty::String,flag::READONLY;
            VERTEX "vertexShader":Ty::String,flag::READONLY;
            PROXY "hasProxySource":Ty::Bool,flag::READONLY;
        }
        signals{
            UPDATED "shaderChanged";
            ITEM_SIZE_CHANGED "itemSizeChanged";
        }
    }
}
class! {
    pub SHADOW "RectangularShadow":ITEM,mod shadow{
        state: |_|Rc::new(Shadow::default());
        props{
            OFFSET "offset":Ty::Vec2;
            COLOR "color":Ty::Color;
            BLUR "blur":Ty::Real=>Def::Num(10.);
            RADIUS "radius":Ty::Real;
            TL "topLeftRadius":Ty::Real,flag::RESET;
            TR "topRightRadius":Ty::Real,flag::RESET;
            BL "bottomLeftRadius":Ty::Real,flag::RESET;
            BR "bottomRightRadius":Ty::Real,flag::RESET;
            SPREAD "spread":Ty::Real;
            CACHED "cached":Ty::Bool;
            MATERIAL "material":Ty::Object("Item");
        }
    }
}
#[derive(Default)]
struct Multi {
    source: Capture,
    mask: Capture,
    initialized: Cell<bool>,
    pending: Cell<bool>,
}
fn radius(o: &Obj) -> f64 {
    o.num(multi::MAX) * (1. + o.num(multi::MULTIPLIER))
}
fn padded(o: &Obj) -> bool {
    o.flag(multi::AUTO) || matches!(o.get(multi::PADDING), Value::Rect(p) if *p != Rect::default())
}
fn area(o: &Obj) -> Rect {
    let mut r = item::local_rect(o);
    if o.flag(multi::AUTO) && (o.flag(multi::SHADOW) || o.flag(multi::BLUR_ENABLED)) {
        r = r.inflate(radius(o).trunc())
    }
    if let Value::Rect(p) = o.get(multi::PADDING) {
        r = Rect::new(r.x - p.x, r.y - p.y, r.w + p.x + p.w, r.h + p.y + p.h)
    }
    r
}
impl Multi {
    // Qt exposes these diagnostics once it has built the effect for a window.
    fn sync(&self, o: &Obj) {
        let blur = o.flag(multi::BLUR_ENABLED);
        let shadow = o.flag(multi::SHADOW);
        let max = o.num(multi::MAX);
        let level = if !(blur || shadow) || max <= 0. {
            0
        } else if max <= 16. {
            1
        } else if max <= 32. {
            2
        } else {
            3
        };
        let mask = if o.flag(multi::MASK) { "m" } else { "" };
        let b = if blur { "b" } else { "" };
        let s = if shadow { "s" } else { "" };
        let fragment = format!("multieffect_c{mask}{b}{s}{level}");
        let vertex = format!("multieffect_c{s}");
        let changed = o.string(multi::FRAGMENT).as_ref() != fragment;
        let proxy = o.obj(multi::SOURCE).is_some_and(|p| {
            texture::enabled(&p).is_none()
                && (o.flag(multi::AUTO) && (blur || shadow)
                    || (!p.is_class(&crate::image::IMAGE_BASE) && !p.is_class(&texture::SOURCE)))
        });
        let rect = Value::rect(area(o));
        let sized = !o.get(multi::RECT).same(&rect);
        o.set_together(&[
            (multi::PROXY, proxy.into()),
            (multi::RECT, rect),
            (multi::FRAGMENT, Value::str(fragment)),
            (multi::VERTEX, Value::str(vertex)),
        ]);
        if sized {
            o.emit(multi::ITEM_SIZE_CHANGED, &[])
        }
        if changed {
            o.emit(multi::UPDATED, &[])
        }
    }
    fn rendered(&self, o: &Obj) {
        if self.pending.replace(true) {
            return;
        }
        let weak = o.downgrade();
        o.engine().later(move || {
            if let Some(o) = weak.upgrade() {
                let m = o.state::<Multi>().unwrap();
                m.pending.set(false);
                m.initialized.set(true);
                m.sync(&o);
            }
        });
    }
}
impl Native for Multi {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if (multi::SOURCE..=multi::INVERT).contains(&s) || matches!(s, item::item::WIDTH | item::item::HEIGHT) {
            item::update(o);
            if self.initialized.get() {
                self.sync(o)
            }
        }
    }
}
#[derive(Default)]
struct Shadow {
    explicit: Cell<u8>,
    texture: Capture,
}
fn material(o: &Obj) {
    let Some(m) = o.obj(shadow::MATERIAL) else { return };
    if m == *o {
        return;
    }
    let Value::Vec2([x, y]) = o.get(shadow::OFFSET) else { return };
    let blur = o.num(shadow::BLUR);
    let r = item::local_rect(o).inflate(blur + o.num(shadow::SPREAD)).translate(x.into(), y.into());
    item::set_geometry(&m, r);
    for (name, value) in [("color", o.get(shadow::COLOR)), ("blur", Value::Number(1. + 2.1 * blur))] {
        if let Some(s) = m.ty().slot(Atom::new(name)) {
            m.set(s, value);
        }
    }
    if let Some(l) = m.obj(item::item::LAYER) {
        l.set(item::layer::ENABLED, o.flag(shadow::CACHED));
    }
}
impl Native for Shadow {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw)
    }
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if (shadow::TL..=shadow::BR).contains(&s) {
            self.explicit.set(self.explicit.get() | 1 << (s - shadow::TL))
        }
        if (shadow::BLUR..=shadow::BR).contains(&s) {
            return Some(Value::Number(v.number().max(0.)));
        }
        Some(v)
    }
    fn complete(&self, o: &Obj) {
        material(o)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        if !(shadow::TL..=shadow::BR).contains(&s) {
            return false;
        }
        self.explicit.set(self.explicit.get() & !(1 << (s - shadow::TL)));
        self.changed(o, shadow::RADIUS, &Value::Undefined);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == shadow::RADIUS {
            for i in shadow::TL..=shadow::BR {
                if self.explicit.get() & (1 << (i - shadow::TL)) == 0 && o.num(i) != o.num(s) {
                    o.set_quiet(i, o.num(s));
                    o.announce(i)
                }
            }
        }
        if s == shadow::MATERIAL {
            if let Some(prev) = old.as_object()
                && item::parent_item(&prev).as_ref() == Some(o)
            {
                item::set_parent_item(&prev, None);
            }
            if let Some(m) = o.obj(s)
                && item::parent_item(&m).as_ref() != Some(o)
            {
                item::set_parent_item(&m, Some(o));
            }
        }
        if (shadow::OFFSET..=shadow::MATERIAL).contains(&s) || matches!(s, item::item::WIDTH | item::item::HEIGHT) {
            if o.is_complete() {
                material(o)
            }
            item::update(o)
        }
    }
}
struct Draw;
impl Visual for Draw {
    fn paint(&self, o: &Obj, l: &mut DisplayList) {
        let rect = item::local_rect(o);
        if rect.is_empty() {
            return;
        }
        let color = |s| o.get(s).as_color().unwrap_or(Color::BLACK);
        if o.is_class(&SHADOW) {
            if o.obj(shadow::MATERIAL).is_some() {
                return;
            }
            let Value::Vec2([x, y]) = o.get(shadow::OFFSET) else { return };
            let radii = [shadow::TL, shadow::TR, shadow::BR, shadow::BL].map(|s| o.num(s));
            l.cmds.push(Cmd::from(ShadowCmd {
                rect,
                radii,
                color: color(shadow::COLOR),
                offset: Point::new(x.into(), y.into()),
                blur: o.num(shadow::BLUR),
                spread: o.num(shadow::SPREAD),
            }));
            if o.flag(shadow::CACHED) {
                let bounds = rect.inflate(o.num(shadow::BLUR) + o.num(shadow::SPREAD)).translate(x.into(), y.into());
                if !bounds.is_empty() {
                    o.state::<Shadow>().unwrap().texture.cached(bounds, l)
                }
            }
            return;
        }
        let m = o.state::<Multi>().unwrap();
        m.rendered(o);
        let mut get = |s, proxy: &Capture| -> Option<TextureSource> {
            let src = o.obj(s)?;
            if o == &src {
                return None;
            }
            Some(texture::sample(&src, o, l).map_or_else(|| proxy.proxy(&src, o, l), |v| v.0))
        };
        let Some(source) = get(multi::SOURCE, &m.source) else { return };
        let f = |s| o.num(s) as f32;
        let mask = if o.flag(multi::MASK) {
            get(multi::MASK_SOURCE, &m.mask).map(|source| EffectMask {
                source,
                inverted: o.flag(multi::INVERT),
                threshold: (f(multi::MIN), f(multi::HIGH)),
                spread: (f(multi::LOW), f(multi::TOP)),
            })
        } else {
            None
        };
        let shadow = o.flag(multi::SHADOW).then(|| EffectShadow {
            color: color(multi::SHADOW_COLOR),
            opacity: f(multi::OPACITY),
            blur: o.num(multi::SHADOW_BLUR) * o.num(multi::MAX),
            offset: Point::new(o.num(multi::X), o.num(multi::Y)),
            scale: o.num(multi::SCALE),
        });
        l.cmds.push(Cmd::PushClip(Clip { rect: area(o), radii: [0.; 4] }));
        l.cmds.push(Cmd::from(EffectCmd {
            source,
            rect,
            brightness: f(multi::BRIGHTNESS),
            contrast: f(multi::CONTRAST),
            saturation: f(multi::SATURATION),
            colorization: f(multi::COLORIZATION),
            colorization_color: color(multi::COLOR),
            blur: if o.flag(multi::BLUR_ENABLED) { o.num(multi::BLUR) * o.num(multi::MAX) } else { 0. },
            blur_multiplier: o.num(multi::MULTIPLIER),
            repeats_edge: !padded(o),
            shadow,
            mask,
        }));
        l.cmds.push(Cmd::PopClip)
    }
}
pub fn register(e: &Engine) {
    e.register("QtQuick.Effects", &[], &[("MultiEffect", &MULTI), ("RectangularShadow", &SHADOW)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;

    #[test]
    fn padded_mask_and_shadow() {
        let o = create(
            "import QtQuick
            import QtQuick.Effects
            MultiEffect {
                width:80;height:80
                source:Rectangle {width:80;height:80;visible:false}
                maskSource:Rectangle {width:80;height:80;visible:false;radius:40;layer.enabled:true}
                maskEnabled:true; maskThresholdMin:0.25; maskSpreadAtMin:0.5; maskInverted:true
                blurEnabled:true;blur:0.5;blurMax:15;blurMultiplier:0.5
                shadowEnabled:true;shadowOpacity:0.75;shadowHorizontalOffset:4
                paddingRect:Qt.rect(1,2,3,4)
            }",
        );
        let list = item::tree(&o);
        let l = &list;
        let [Cmd::Texture(a), Cmd::Texture(b), Cmd::PushClip(clip), Cmd::Effect(e), Cmd::PopClip] = l.cmds.as_slice()
        else {
            panic!()
        };
        assert_ne!(a.id, b.id);
        assert!(matches!(e.source,TextureSource::Texture(id) if id==a.id));
        let mask = e.mask.as_ref().unwrap();
        assert!(matches!(mask.source, TextureSource::Texture(id) if id==b.id));
        assert_eq!(mask.threshold, (0.25, 1.));
        assert_eq!(mask.spread, (0.5, 0.));
        assert!(mask.inverted);
        let shadow = e.shadow.as_ref().unwrap();
        assert_eq!(shadow.opacity, 0.75);
        assert_eq!(shadow.offset.x, 4.);
        assert_eq!(shadow.blur, 15.);
        assert_eq!((e.blur, e.blur_multiplier), (7.5, 0.5));
        assert_eq!(clip.rect, Rect::new(-23., -24., 128., 130.));
        o.engine().poll();
        assert!(o.flag(multi::PROXY));
        assert!(o.get(multi::RECT).same(&Value::rect(clip.rect)));
        assert_eq!(&*o.string(multi::FRAGMENT), "multieffect_cmbs1");
        assert_eq!(&*o.string(multi::VERTEX), "multieffect_cs");
        o.set(multi::MAX, 64);
        assert_eq!(&*o.string(multi::FRAGMENT), "multieffect_cmbs3");
    }

    #[test]
    fn cached_shadow_includes_offset_and_blur() {
        let o=create("import QtQuick
            import QtQuick.Effects
            RectangularShadow {width:80;height:40;offset:Qt.vector2d(3,4);radius:4;bottomLeftRadius:0;blur:12;spread:3;cached:true}");
        let capture = || {
            let list = item::tree(&o);
            let l = &list;
            let [Cmd::Texture(def), Cmd::Image(img)] = l.cmds.as_slice() else { panic!() };
            assert_eq!(def.source_rect, img.dst);
            def.clone()
        };
        let def = capture();
        assert_eq!(def.source_rect, Rect::new(-12., -11., 110., 70.));
        let Cmd::Shadow(cmd) = &def.list.cmds[0] else { panic!() };
        assert_eq!(cmd.radii, [4., 4., 4., 0.]);
        o.set(shadow::RADIUS, 6.);
        assert_eq!(capture().revision, def.revision + 1);
    }
}
