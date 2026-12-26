//! Material stores palette indices until read so changing the theme also changes inherited accents.
use crate::Style;
use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use dux_quick::{item, scene, window};
use dux_scene::Color;
use std::{cell::RefCell, rc::Rc};

pub fn register(e: &Engine) {
    e.register(Style::Material.uri(), &[], &[("Material", &MATERIAL)]);
    if e.provided::<Style>().as_deref() == Some(&Style::Material) {
        e.register("QtQuick.Controls", &[], &[("Material", &MATERIAL)]);
    }
}

class! {
    pub MATERIAL "Material", mod material {
        kind: Kind::Abstract("Material is an attached type");
        attached: ATTACHED;
        enums {
            "Theme" {Light=0,Dark=1,System=2}
            "Color" {Red=0,Pink=1,Purple=2,DeepPurple=3,Indigo=4,Blue=5,LightBlue=6,Cyan=7,Teal=8,Green=9,LightGreen=10,Lime=11,Yellow=12,Amber=13,Orange=14,DeepOrange=15,Brown=16,Grey=17,BlueGrey=18}
            "Shade" {Shade50=0,Shade100=1,Shade200=2,Shade300=3,Shade400=4,Shade500=5,Shade600=6,Shade700=7,Shade800=8,Shade900=9,ShadeA100=10,ShadeA200=11,ShadeA400=12,ShadeA700=13}
            "RoundedScale" {NotRounded=0,ExtraSmallScale=4,SmallScale=8,MediumScale=12,LargeScale=16,ExtraLargeScale=28,FullScale=255}
            "ContainerStyle" {Filled=0,Outlined=1}
            "Variant" {Normal=0,Dense=1}
        }
    }
}
class! {
    pub ATTACHED "QQuickMaterialStyle", mod m {
        state: |_|Rc::new(Material::default());
        tells: true;
        props {
            THEME "theme": Ty::Int, flag::COMPUTED|flag::RESET | flag::FINAL;
            PRIMARY "primary": Ty::Var, flag::COMPUTED|flag::RESET | flag::FINAL;
            ACCENT "accent": Ty::Var, flag::COMPUTED|flag::RESET | flag::FINAL;
            BACKGROUND "background": Ty::Var, flag::COMPUTED|flag::RESET | flag::FINAL;
            FOREGROUND "foreground": Ty::Var, flag::COMPUTED|flag::RESET | flag::FINAL;
            ELEVATION "elevation": Ty::Int, flag::COMPUTED|flag::RESET | flag::FINAL;
            ROUNDED "roundedScale": Ty::Int, flag::COMPUTED|flag::RESET | flag::FINAL;
            CONTAINER "containerStyle": Ty::Int, flag::COMPUTED|flag::RESET | flag::FINAL;
            PRIMARY_COLOR "primaryColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            ACCENT_COLOR "accentColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            BACKGROUND_COLOR "backgroundColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            PRIMARY_TEXT_COLOR "primaryTextColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            PRIMARY_HIGHLIGHTED_TEXT_COLOR "primaryHighlightedTextColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SECONDARY_TEXT_COLOR "secondaryTextColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            HINT_TEXT_COLOR "hintTextColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            TEXT_SELECTION_COLOR "textSelectionColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            DROP_SHADOW_COLOR "dropShadowColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            DIVIDER_COLOR "dividerColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            ICON_COLOR "iconColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            ICON_DISABLED_COLOR "iconDisabledColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            FRAME_COLOR "frameColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            RIPPLE_COLOR "rippleColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            HIGHLIGHTED_RIPPLE_COLOR "highlightedRippleColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_UNCHECKED_TRACK_COLOR "switchUncheckedTrackColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_CHECKED_TRACK_COLOR "switchCheckedTrackColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_UNCHECKED_HANDLE_COLOR "switchUncheckedHandleColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_UNCHECKED_HOVERED_HANDLE_COLOR "switchUncheckedHoveredHandleColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_DISABLED_UNCHECKED_TRACK_COLOR "switchDisabledUncheckedTrackColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_DISABLED_CHECKED_TRACK_COLOR "switchDisabledCheckedTrackColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_DISABLED_UNCHECKED_TRACK_BORDER_COLOR "switchDisabledUncheckedTrackBorderColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_CHECKED_HANDLE_COLOR "switchCheckedHandleColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_DISABLED_UNCHECKED_HANDLE_COLOR "switchDisabledUncheckedHandleColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_DISABLED_CHECKED_HANDLE_COLOR "switchDisabledCheckedHandleColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_DISABLED_CHECKED_ICON_COLOR "switchDisabledCheckedIconColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SWITCH_DISABLED_UNCHECKED_ICON_COLOR "switchDisabledUncheckedIconColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SCROLL_BAR_COLOR "scrollBarColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SCROLL_BAR_HOVERED_COLOR "scrollBarHoveredColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SCROLL_BAR_PRESSED_COLOR "scrollBarPressedColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            DIALOG_COLOR "dialogColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            BACKGROUND_DIM_COLOR "backgroundDimColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            LIST_HIGHLIGHT_COLOR "listHighlightColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            TOOLTIP_COLOR "tooltipColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            TOOL_BAR_COLOR "toolBarColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            TOOL_TEXT_COLOR "toolTextColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SPIN_BOX_DISABLED_ICON_COLOR "spinBoxDisabledIconColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            SLIDER_DISABLED_COLOR "sliderDisabledColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            TEXT_FIELD_FILLED_CONTAINER_COLOR "textFieldFilledContainerColor": Ty::Color, flag::COMPUTED|flag::READONLY | flag::FINAL;
            TOUCH_TARGET "touchTarget": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(48.);
            BUTTON_VERTICAL_PADDING "buttonVerticalPadding": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(14.);
            BUTTON_HEIGHT "buttonHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(40.);
            DELEGATE_HEIGHT "delegateHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(48.);
            DIALOG_BUTTON_BOX_HEIGHT "dialogButtonBoxHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(52.);
            DIALOG_TITLE_FONT_PIXEL_SIZE "dialogTitleFontPixelSize": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(24.);
            DIALOG_ROUNDED_SCALE "dialogRoundedScale": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(28.);
            FRAME_VERTICAL_PADDING "frameVerticalPadding": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(12.);
            MENU_ITEM_HEIGHT "menuItemHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(48.);
            MENU_ITEM_VERTICAL_PADDING "menuItemVerticalPadding": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(12.);
            SWITCH_INDICATOR_WIDTH "switchIndicatorWidth": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(52.);
            SWITCH_INDICATOR_HEIGHT "switchIndicatorHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(32.);
            SWITCH_NORMAL_HANDLE_HEIGHT "switchNormalHandleHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(16.);
            SWITCH_CHECKED_HANDLE_HEIGHT "switchCheckedHandleHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(24.);
            SWITCH_LARGEST_HANDLE_HEIGHT "switchLargestHandleHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(28.);
            SWITCH_DELEGATE_VERTICAL_PADDING "switchDelegateVerticalPadding": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(8.);
            TEXT_FIELD_HEIGHT "textFieldHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(56.);
            TEXT_FIELD_HORIZONTAL_PADDING "textFieldHorizontalPadding": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(16.);
            TEXT_FIELD_VERTICAL_PADDING "textFieldVerticalPadding": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(8.);
            TOOLTIP_HEIGHT "tooltipHeight": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(32.);
        }
        signals {
            THEME_OR_ACCENT_CHANGED "themeOrAccentChanged";
        }
        methods {
            "buttonLeftPadding(bool,bool)" => |_,a| Ok(if yes(a,0) {12} else if yes(a,1) {16} else {24}.into());
            "buttonRightPadding(bool,bool,bool)" => |_,a| Ok(if yes(a,0) {if yes(a,1){16}else{12}} else if yes(a,2) {24} else {16}.into());
            "buttonColor(QQuickMaterialStyle::Theme,QVariant,QVariant,bool,bool,bool,bool)" => |o,a| Ok(Value::Color(button(o,a)));
            "shade(QColor,QQuickMaterialStyle::Shade)" => |o,a| Ok(Value::Color(tone(a.first().and_then(Value::as_color).unwrap_or_default(),crate::number(a,1) as usize,o.num(m::THEME)==1.)));

            "color(QQuickMaterialStyle::Color)(QQuickMaterialStyle::Color,QQuickMaterialStyle::Shade)" => |_,args| Ok(Value::Color(shade(crate::number(args,0) as usize,args.get(1).map_or(5,|n|n.number() as usize))));
        }
    }
}
// Light and dark roles measured through the attached object on Qt 6.12.
#[rustfmt::skip]
const ROLES: &[(u32,u32)] = &[
    (0xff3f51b5, 0xff3f51b5), // primaryColor
    (0xffe91e63, 0xfff48fb1), // accentColor
    (0xfffffbfe, 0xff1c1b1f), // backgroundColor
    (0xdd000000, 0xffffffff), // primaryTextColor
    (0xffffffff, 0xffffffff), // primaryHighlightedTextColor
    (0x89000000, 0xb2ffffff), // secondaryTextColor
    (0x60000000, 0x4cffffff), // hintTextColor
    (0x66e91e63, 0x66f48fb1), // textSelectionColor
    (0x40000000, 0x40000000), // dropShadowColor
    (0x1e000000, 0x1effffff), // dividerColor
    (0x89000000, 0xffffffff), // iconColor
    (0x42000000, 0x4cffffff), // iconDisabledColor
    (0x60000000, 0x4cffffff), // frameColor
    (0x10000000, 0x20ffffff), // rippleColor
    (0x1ee91e63, 0x32f48fb1), // highlightedRippleColor
    (0xffe7e0ec, 0x0049454f), // switchUncheckedTrackColor
    (0xffe91e63, 0xfff8bbd0), // switchCheckedTrackColor
    (0xff757575, 0xffbdbdbd), // switchUncheckedHandleColor
    (0xff545454, 0xffe3e3e3), // switchUncheckedHoveredHandleColor
    (0x1ee7e0ec, 0x1e49454f), // switchDisabledUncheckedTrackColor
    (0x1e1c1b1f, 0x1ee6e1e5), // switchDisabledCheckedTrackColor
    (0x1e1c1b1f, 0x1ee6e1e5), // switchDisabledUncheckedTrackBorderColor
    (0xffffffff, 0xffad1457), // switchCheckedHandleColor
    (0x611c1b1f, 0x61424242), // switchDisabledUncheckedHandleColor
    (0xfffffbfe, 0xff1c1b1f), // switchDisabledCheckedHandleColor
    (0x611c1b1f, 0x61e6e1e5), // switchDisabledCheckedIconColor
    (0x611c1b1f, 0x61e6e1e5), // switchDisabledUncheckedIconColor
    (0x40000000, 0x40ffffff), // scrollBarColor
    (0x60000000, 0x60ffffff), // scrollBarHoveredColor
    (0x80000000, 0x80ffffff), // scrollBarPressedColor
    (0xffffffff, 0xff424242), // dialogColor
    (0x99303030, 0x99fafafa), // backgroundDimColor
    (0x1e000000, 0x1effffff), // listHighlightColor
    (0xff616161, 0xff616161), // tooltipColor
    (0xff3f51b5, 0xff3f51b5), // toolBarColor
    (0xffffffff, 0xffffffff), // toolTextColor
    (0xffcccccc, 0xff666666), // spinBoxDisabledIconColor
    (0xff9e9e9e, 0xff616161), // sliderDisabledColor
    (0xffe7e0ec, 0xff49454f), // textFieldFilledContainerColor
];
fn yes(a: &[Value], i: usize) -> bool {
    a.get(i).is_some_and(Value::truthy)
}
fn tone(c: Color, index: usize, dark: bool) -> Color {
    use dux_engine::color::{from_hsl, to_hsl};
    let (h, s, l) = to_hsl(c);
    let offset = if dark { 2. } else { 5. };
    let step = (offset - index as f32) * 0.1;
    from_hsl(h, s, (l + step).clamp(0., 1.), c.a)
}
fn button(a: &Obj, args: &[Value]) -> Color {
    let dark = yes(args, 0);
    let flat = yes(args, 4);
    let mut accent = args.get(2).and_then(Value::as_color).unwrap_or_default();
    if !yes(args, 3) && !flat {
        return Color::from_argb(if dark { 0x1effffff } else { 0x1e000000 });
    }
    if let Some(o) = a.parent()
        && raw(&o, m::BACKGROUND).is_some()
    {
        return color(&o, m::BACKGROUND);
    }
    if yes(args, 5) {
        if yes(args, 6) {
            accent = if dark { tone(accent, 1, true) } else { dux_engine::color::lighter(accent, 1.5) };
        }
        if flat {
            accent.a = 0.25
        }
        return accent;
    }
    if flat {
        Color::TRANSPARENT
    } else if dark {
        Color::from_argb(0x3fcccccc)
    } else {
        rgb(0xd6d7d7)
    }
}
#[derive(Default)]
struct Material(RefCell<[Option<Value>; 8]>);
fn shade(index: usize, shade: usize) -> Color {
    rgb(PALETTE.get(index).and_then(|r| r.get(shade)).copied().unwrap_or_default())
}
pub(crate) fn rgb(c: u32) -> Color {
    Color::from_rgb(c)
}
fn raw(o: &Obj, s: Slot) -> Option<Value> {
    let mut at = Some(o.clone());
    while let Some(p) = at {
        if let Some(a) = p.attached_if(&ATTACHED)
            && let Some(v) = a.state::<Material>()?.0.borrow()[s].clone()
        {
            return Some(v);
        }
        if s > m::FOREGROUND {
            break;
        }
        at = if p.is_class(&crate::popup::POPUP) {
            crate::popup::window(&p)
        } else if item::is_item(&p) {
            item::parent_item(&p).or_else(|| scene::of(&p)?.owner())
        } else {
            p.parent()
        };
    }
    None
}
/// Has the text of a control in the accent color, or in its own again.
pub(crate) fn accentuate(o: &Obj, on: bool) {
    if on {
        return o.attached(&ATTACHED).set(m::FOREGROUND, color(o, m::ACCENT));
    }
    if let Some(a) = o.attached_if(&ATTACHED) {
        let _ = a.write(m::FOREGROUND, Value::Undefined);
    }
}

pub fn is_dark(o: &Obj) -> bool {
    match raw(o, m::THEME).map(|v| v.number() as i32) {
        Some(1) => true,
        Some(2) => dux_quick::host::platform(o.engine()).and_then(|p| p.dark_mode()).unwrap_or(false),
        _ => false,
    }
}
pub fn color(o: &Obj, s: Slot) -> Color {
    let dark = is_dark(o);
    if s >= m::PRIMARY_COLOR {
        let (light, night) = ROLES[s - m::PRIMARY_COLOR];
        let base = Color::from_argb(if dark { night } else { light });
        let accent = || color(o, m::ACCENT);
        return match s {
            m::PRIMARY_COLOR | m::TOOL_BAR_COLOR => color(o, m::PRIMARY),
            m::BACKGROUND_COLOR => color(o, m::BACKGROUND),
            m::ACCENT_COLOR => accent(),
            m::TEXT_SELECTION_COLOR | m::HIGHLIGHTED_RIPPLE_COLOR => Color { a: base.a, ..accent() },
            m::SWITCH_CHECKED_TRACK_COLOR if !dark => accent(),
            m::SWITCH_CHECKED_TRACK_COLOR | m::SWITCH_CHECKED_HANDLE_COLOR if dark => {
                if let Some(v) = raw(o, m::ACCENT).and_then(|v| v.as_number()) {
                    shade(v as usize, if s == m::SWITCH_CHECKED_TRACK_COLOR { 1 } else { 8 })
                } else {
                    base
                }
            }
            _ => base,
        };
    }
    if let Some(v) = raw(o, s) {
        if let Some(c) = v.as_color() {
            return c;
        }
        if let Some(n) = v.as_number() {
            return shade(n as usize, if dark && s != m::PRIMARY { 2 } else { 5 });
        }
    }
    match s {
        m::PRIMARY => shade(4, 5),
        m::ACCENT => shade(1, if dark { 2 } else { 5 }),
        m::BACKGROUND => rgb(if dark { 0x1c1b1f } else { 0xfffbfe }),
        _ if dark => Color::WHITE,
        _ => Color::from_u8(0, 0, 0, 221),
    }
}
fn invalidate(o: &Obj, s: Slot, own: bool) {
    if let Some(a) = o.attached_if(&ATTACHED) {
        if !own {
            if a.state::<Material>().unwrap().0.borrow()[s].is_some() {
                return;
            }
            a.announce(s);
            theme_or_accent(&a, s);
        }
        if s <= m::FOREGROUND {
            for i in m::PRIMARY_COLOR..=m::TEXT_FIELD_FILLED_CONTAINER_COLOR {
                a.announce(i)
            }
        }
        if s == m::THEME {
            for i in m::ACCENT..=m::FOREGROUND {
                a.announce(i)
            }
        }
    }
    if s == m::ROUNDED && o.is_class(&crate::popup::DRAWER) {
        crate::control::refresh(o)
    }
    if item::is_item(o) {
        item::update(o);
        if s <= m::FOREGROUND {
            for c in item::children(o) {
                invalidate(&c, s, false)
            }
        }
    } else if s <= m::FOREGROUND
        && let Some(view) = window::scene_of(o)
    {
        invalidate(view.content(), s, false);
    }
}
fn theme_or_accent(a: &Obj, s: Slot) {
    if s == m::THEME || s == m::ACCENT {
        a.emit(m::THEME_OR_ACCENT_CHANGED, &[]);
    }
}
impl Native for Material {
    fn announced(&self, a: &Obj, s: Slot) {
        theme_or_accent(a, s);
    }
    fn complete(&self, a: &Obj) {
        let Some(o) = a.parent().filter(item::is_item) else { return };
        // Changing the visual parent can replace the inherited palette without
        // changing any of the values stored on either parent.
        item::watch(&o, |o, change| {
            if matches!(change, item::Change::Parent) {
                for slot in m::THEME..=m::FOREGROUND {
                    invalidate(o, slot, false);
                }
            }
        });
    }
    fn filter(&self, a: &Obj, s: Slot, v: Value) -> Option<Value> {
        if (m::PRIMARY..=m::FOREGROUND).contains(&s)
            && v.as_color().is_none()
            && !v.as_number().is_some_and(|n| (0.0..19.).contains(&n))
        {
            a.warn("Invalid Material color");
            return None;
        }
        let before = self.read(a, s);
        self.0.borrow_mut()[s] = Some(v);
        let after = self.read(a, s);
        if !before.same(&after) {
            a.set_quiet(s, before);
            Some(after)
        } else {
            None
        }
    }
    fn reset(&self, a: &Obj, s: Slot) -> bool {
        self.0.borrow_mut()[s] = None;
        if let Some(o) = a.parent() {
            invalidate(&o, s, false)
        }
        true
    }
    fn changed(&self, a: &Obj, s: Slot, _: &Value) {
        if let Some(o) = a.parent() {
            invalidate(&o, s, true)
        }
    }
    fn read(&self, a: &Obj, s: Slot) -> Value {
        let Some(o) = a.parent() else { return Value::Undefined };
        if s == m::THEME {
            return Value::Number(if is_dark(&o) { 1. } else { 0. });
        }
        if (m::PRIMARY..=m::FOREGROUND).contains(&s) || s >= m::PRIMARY_COLOR {
            return Value::Color(color(&o, s));
        }
        if let Some(v) = raw(&o, s) {
            return v;
        }
        if s == m::ROUNDED && o.is_class(&crate::popup::DRAWER) {
            return drawer_scale(&o).into();
        }
        if crate::style::of(&o) == Style::Material && o.is_class(&crate::buttons::BUTTON) {
            if s == m::ELEVATION {
                return 2.into();
            }
            if s == m::ROUNDED {
                return 255.into();
            }
        }
        0.into()
    }
}
/// How round a drawer is, which it is by itself.
pub(crate) fn drawer_scale(o: &Obj) -> f64 {
    raw(o, m::ROUNDED).map_or(16., |v| v.number())
}
// Material.color(index, shade) sampled on Qt 6.12, Shade50 through ShadeA700.
#[rustfmt::skip]
const PALETTE:[[u32;14];19]=[
    [0xffebee, 0xffcdd2, 0xef9a9a, 0xe57373, 0xef5350, 0xf44336, 0xe53935, 0xd32f2f, 0xc62828, 0xb71c1c, 0xff8a80, 0xff5252, 0xff1744, 0xd50000],
    [0xfce4ec, 0xf8bbd0, 0xf48fb1, 0xf06292, 0xec407a, 0xe91e63, 0xd81b60, 0xc2185b, 0xad1457, 0x880e4f, 0xff80ab, 0xff4081, 0xf50057, 0xc51162],
    [0xf3e5f5, 0xe1bee7, 0xce93d8, 0xba68c8, 0xab47bc, 0x9c27b0, 0x8e24aa, 0x7b1fa2, 0x6a1b9a, 0x4a148c, 0xea80fc, 0xe040fb, 0xd500f9, 0xaa00ff],
    [0xede7f6, 0xd1c4e9, 0xb39ddb, 0x9575cd, 0x7e57c2, 0x673ab7, 0x5e35b1, 0x512da8, 0x4527a0, 0x311b92, 0xb388ff, 0x7c4dff, 0x651fff, 0x6200ea],
    [0xe8eaf6, 0xc5cae9, 0x9fa8da, 0x7986cb, 0x5c6bc0, 0x3f51b5, 0x3949ab, 0x303f9f, 0x283593, 0x1a237e, 0x8c9eff, 0x536dfe, 0x3d5afe, 0x304ffe],
    [0xe3f2fd, 0xbbdefb, 0x90caf9, 0x64b5f6, 0x42a5f5, 0x2196f3, 0x1e88e5, 0x1976d2, 0x1565c0, 0x0d47a1, 0x82b1ff, 0x448aff, 0x2979ff, 0x2962ff],
    [0xe1f5fe, 0xb3e5fc, 0x81d4fa, 0x4fc3f7, 0x29b6f6, 0x03a9f4, 0x039be5, 0x0288d1, 0x0277bd, 0x01579b, 0x80d8ff, 0x40c4ff, 0x00b0ff, 0x0091ea],
    [0xe0f7fa, 0xb2ebf2, 0x80deea, 0x4dd0e1, 0x26c6da, 0x00bcd4, 0x00acc1, 0x0097a7, 0x00838f, 0x006064, 0x84ffff, 0x18ffff, 0x00e5ff, 0x00b8d4],
    [0xe0f2f1, 0xb2dfdb, 0x80cbc4, 0x4db6ac, 0x26a69a, 0x009688, 0x00897b, 0x00796b, 0x00695c, 0x004d40, 0xa7ffeb, 0x64ffda, 0x1de9b6, 0x00bfa5],
    [0xe8f5e9, 0xc8e6c9, 0xa5d6a7, 0x81c784, 0x66bb6a, 0x4caf50, 0x43a047, 0x388e3c, 0x2e7d32, 0x1b5e20, 0xb9f6ca, 0x69f0ae, 0x00e676, 0x00c853],
    [0xf1f8e9, 0xdcedc8, 0xc5e1a5, 0xaed581, 0x9ccc65, 0x8bc34a, 0x7cb342, 0x689f38, 0x558b2f, 0x33691e, 0xccff90, 0xb2ff59, 0x76ff03, 0x64dd17],
    [0xf9fbe7, 0xf0f4c3, 0xe6ee9c, 0xdce775, 0xd4e157, 0xcddc39, 0xc0ca33, 0xafb42b, 0x9e9d24, 0x827717, 0xf4ff81, 0xeeff41, 0xc6ff00, 0xaeea00],
    [0xfffde7, 0xfff9c4, 0xfff59d, 0xfff176, 0xffee58, 0xffeb3b, 0xfdd835, 0xfbc02d, 0xf9a825, 0xf57f17, 0xffff8d, 0xffff00, 0xffea00, 0xffd600],
    [0xfff8e1, 0xffecb3, 0xffe082, 0xffd54f, 0xffca28, 0xffc107, 0xffb300, 0xffa000, 0xff8f00, 0xff6f00, 0xffe57f, 0xffd740, 0xffc400, 0xffab00],
    [0xfff3e0, 0xffe0b2, 0xffcc80, 0xffb74d, 0xffa726, 0xff9800, 0xfb8c00, 0xf57c00, 0xef6c00, 0xe65100, 0xffd180, 0xffab40, 0xff9100, 0xff6d00],
    [0xfbe9e7, 0xffccbc, 0xffab91, 0xff8a65, 0xff7043, 0xff5722, 0xf4511e, 0xe64a19, 0xd84315, 0xbf360c, 0xff9e80, 0xff6e40, 0xff3d00, 0xdd2c00],
    [0xefebe9, 0xd7ccc8, 0xbcaaa4, 0xa1887f, 0x8d6e63, 0x795548, 0x6d4c41, 0x5d4037, 0x4e342e, 0x3e2723, 0x000000, 0x000000, 0x000000, 0x000000],
    [0xfafafa, 0xf5f5f5, 0xeeeeee, 0xe0e0e0, 0xbdbdbd, 0x9e9e9e, 0x757575, 0x616161, 0x424242, 0x212121, 0x000000, 0x000000, 0x000000, 0x000000],
    [0xeceff1, 0xcfd8dc, 0xb0bec5, 0x90a4ae, 0x78909c, 0x607d8b, 0x546e7a, 0x455a64, 0x37474f, 0x263238, 0x000000, 0x000000, 0x000000, 0x000000],
];
