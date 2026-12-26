//! Fusion's color helpers take the palette of the control being drawn.
use crate::Style;
use dux_engine::{
    Engine, Obj, Value, class,
    color::{darker, lighter},
};
use dux_scene::Color;

pub fn register(e: &Engine) {
    e.register(Style::Fusion.uri(), &[], &[("Fusion", &FUSION)]);
    if e.provided::<Style>().as_deref() == Some(&Style::Fusion) {
        e.register("QtQuick.Controls", &[], &[("Fusion", &FUSION)])
    }
}
class! {
    FUSION "Fusion", mod fusion {
        kind: Kind::Abstract("Fusion is an attached type");
        attached: ATTACHED;
    }
}
class! {
    ATTACHED "QQuickFusionStyle", mod attached {
        props {
            CONTRAST "highContrast": Ty::Bool,flag::READONLY | flag::FINAL;
            TOP "topShadow":Ty::Color,flag::READONLY=>Def::Color(0.,0.,0.,18./255.);
            INNER "innerContrastLine":Ty::Color,flag::READONLY=>Def::Color(1.,1.,1.,30./255.);
            LIGHT "lightShade":Ty::Color,flag::READONLY=>Def::Color(1.,1.,1.,90./255.);
            DARK "darkShade":Ty::Color,flag::READONLY=>Def::Color(0.,0.,0.,60./255.);
        }
        methods {
            "highlightedText(QQuickPalette*)" => |_,a|Ok(Value::Color(role(a,"highlightedText")));
            "tabFrameColor(QQuickPalette*)" => |_,a|Ok(Value::Color(lighter(role(a,"button"),1.01)));
            "mergedColors(QColor,QColor)(QColor,QColor,int)" => |_,a|Ok(Value::Color(merge(arg(a),a.get(1).and_then(Value::as_color).unwrap_or_default(),a.get(2).map_or(50,|n|n.number() as i32))));
            "buttonOutline(QQuickPalette*)(QQuickPalette*,bool)(QQuickPalette*,bool,bool)" => |_,a|Ok(Value::Color(if a.get(2).is_some_and(|v|!v.truthy()) {
                darker(role(a,"window"),1.22)
            } else if a.get(1).is_some_and(Value::truthy) {
                darker(role(a,"highlight"),1.25)
            } else {darker(role(a,"window"),1.4)}));
            "highlight(QQuickPalette*)" => |_,a|Ok(Value::Color(role(a,"highlight")));
            "highlightedOutline(QQuickPalette*)" => |_,a|Ok(Value::Color(darker(role(a,"highlight"),1.25)));
            "outline(QQuickPalette*)" => |_,a|Ok(Value::Color(darker(role(a,"window"),1.4)));
            "grooveColor(QQuickPalette*)" => |_,a|Ok(Value::Color(darker(role(a,"button"),1.15)));
            "gradientStart(QColor)" => |_,a|Ok(Value::Color(lighter(arg(a),1.24)));
            "gradientStop(QColor)" => |_,a|Ok(Value::Color(lighter(arg(a),1.02)));
            "buttonColor(QQuickPalette*)(QQuickPalette*,bool)(QQuickPalette*,bool,bool)(QQuickPalette*,bool,bool,bool)" => |_,a|Ok(Value::Color(button(a.first().and_then(Value::as_object).as_ref(),crate::number(a,1)!=0.,crate::number(a,2)!=0.,crate::number(a,3)!=0.)));
        }
    }
}
fn arg(a: &[Value]) -> Color {
    a.first().and_then(Value::as_color).unwrap_or_default()
}
fn role(a: &[Value], name: &str) -> Color {
    palette(a.first().and_then(Value::as_object).as_ref(), name)
}
pub fn palette(p: Option<&Obj>, name: &str) -> Color {
    p.and_then(|o| o.get_named(name)).and_then(|v| v.as_color()).unwrap_or_default()
}
pub fn button(p: Option<&Obj>, highlighted: bool, pressed: bool, hover: bool) -> Color {
    let mut c = lighter(palette(p, "button"), 1.01);
    if highlighted {
        c = merge(c, palette(p, "highlight"), 90);
    }
    if !hover {
        c = darker(c, 1.04)
    }
    if pressed {
        c = darker(c, 1.1)
    }
    c
}

pub(crate) fn merge(a: Color, b: Color, factor: i32) -> Color {
    let n = factor.clamp(0, 100);
    let mix = |a: f32, b: f32| ((n * (a * 255.).round() as i32 + (100 - n) * (b * 255.).round() as i32) / 100) as u8;
    Color::from_u8(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
}
