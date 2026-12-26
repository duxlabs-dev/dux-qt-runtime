//! A style belongs to an engine. Explicit style imports override it for their own controls.
use crate::popup::{
    BAR as MENU_BAR, BAR_ITEM, BOX, DIALOG, DRAWER, MENU, MENU_ITEM, POPUP, SEPARATOR, TIP, box_props, drawer, popup,
    tip,
};
use crate::{
    buttons::*,
    combo::COMBO,
    control::{FRAME, GROUP_BOX, PAGE, PANE, TOOL_BAR, bar, c, group_box},
    fields::{AREA, LINE},
    navigation::{CONTAINER, TAB_BAR},
    ranges::*,
    scroll::{BAR, INDICATOR, VIEW},
};
use dux_engine::{Engine, Font, Obj, Slot, valuetype::base_font};
use dux_quick::palette::Theme;
use dux_scene::Color;
use std::rc::Rc;

pub(crate) fn delegate(o: &Obj) -> bool {
    o.is_class(&DELEGATE)
        || o.is_class(&CHECK_DELEGATE)
        || o.is_class(&RADIO_DELEGATE)
        || o.is_class(&SWITCH_DELEGATE)
        || o.is_class(&MENU_ITEM)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Basic,
    Fusion,
    Material,
}
impl Style {
    pub fn from_env(name: Option<&str>) -> Self {
        match name {
            Some(s) if s.eq_ignore_ascii_case("Fusion") => Self::Fusion,
            Some(s) if s.eq_ignore_ascii_case("Material") => Self::Material,
            None | Some("") if cfg!(target_os = "linux") => Self::Fusion,
            _ => Self::Basic,
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Fusion => "Fusion",
            Self::Material => "Material",
        }
    }
    /// The type of the entries of a combo box.
    pub(crate) fn entry(self) -> &'static str {
        if self == Self::Basic { "ItemDelegate" } else { "MenuItem" }
    }
    pub(crate) fn chosen_weight(self) -> u16 {
        if self == Self::Material { 400 } else { 600 }
    }
    pub(crate) fn uri(self) -> &'static str {
        match self {
            Self::Basic => "QtQuick.Controls.Basic",
            Self::Material => "QtQuick.Controls.Material",
            Self::Fusion => "QtQuick.Controls.Fusion",
        }
    }
}
pub(crate) fn of(o: &Obj) -> Style {
    o.state::<crate::Styled>().map_or(Style::Basic, |s| s.0)
}
pub(crate) fn omit_part(o: &Obj, slot: dux_engine::Slot) -> bool {
    if of(o) == Style::Basic {
        return false;
    }
    if slot == c::CONTENT {
        return o.is_class(&SLIDER) || o.is_class(&RANGE);
    }
    crate::parts::checkable(o) && !delegate(o)
        || o.is_class(&SEPARATOR)
        || o.is_class(&INDICATOR)
        || o.is_class(&BAR) && of(o) == Style::Fusion
}
/// The style whose fonts the controls have: that of the first module of controls the application imports.
struct Fonts(Style);
fn fonts(e: &Engine) -> Style {
    if let Some(fonts) = e.provided::<Fonts>() {
        return fonts.0;
    }
    let selected = e.provided::<Style>().map(|s| *s).unwrap_or_default();
    let styles = [Style::Basic, Style::Fusion, Style::Material].map(|s| (s.uri(), s));
    let first = styles
        .into_iter()
        .chain([("QtQuick.Controls", selected)])
        .filter_map(|(uri, style)| Some((e.module(uri)?.used.get(), style)))
        .filter(|(used, _)| *used > 0)
        .min_by_key(|(used, _)| *used);
    let Some((_, style)) = first else { return selected };
    e.provide(Rc::new(Fonts(style)));
    style
}
/// The one of its kind of control, if that isn't the application's.
pub(crate) fn font(o: &Obj) -> Option<Rc<Font>> {
    if fonts(o.engine()) != Style::Material {
        return None;
    }
    let large = is_spin(o)
        || delegate(o) && !o.is_class(&DELEGATE)
        || [&COMBO, &LINE, &AREA, &MENU, &MENU_BAR, &BAR_ITEM].iter().any(|c| o.is_class(c));
    let medium = [&BUTTON, &TAB, &DELEGATE, &TOOL_BAR, &TAB_BAR, &TIP].iter().any(|c| o.is_class(c));
    let mut font = Font { points: None, ..Font::clone(&base_font()) };
    font.pixel_size = if large { 16. } else { 14. };
    font.weight = if medium && !large { 500 } else { 400 };
    Some(Rc::new(font))
}
pub(crate) fn defaults(o: &Obj) {
    let material = of(o) == Style::Material;
    let choose = |fusion: f64, mat: f64| if material { mat } else { fusion };
    crate::inherited_font::inherit(o);
    if o.is_class(&ABSTRACT) {
        o.set(c::SPACING, 6.);
        if delegate(o) {
            o.set(c::SPACING, choose(6., 16.));
            o.set(c::PADDING, choose(6., 16.));
            if material {
                o.set(c::V_PADDING, if o.is_class(&MENU_ITEM) { 12. } else { 8. })
            }
        } else if o.is_class(&BAR_ITEM) {
            o.set(c::PADDING, choose(6., 16.));
            if material {
                o.set(c::SPACING, 16.);
                o.set(c::V_PADDING, 12.)
            }
        } else if o.is_class(&TOOL) || o.is_class(&ROUND) {
            o.set(c::PADDING, if o.is_class(&ROUND) { choose(6., 12.) } else { 6. });
        } else if o.is_class(&TAB) {
            o.set(c::PADDING, choose(2., 12.));
            if !material {
                o.set(c::H_PADDING, 4.)
            }
        } else if o.is_class(&DELAY) {
            o.set(c::PADDING, choose(6., 12.));
            o.set(c::SPACING, 0.)
        } else if o.is_class(&BUTTON) {
            o.set(c::PADDING, choose(4., 0.));
            if material {
                o.set(c::SPACING, 8.);
                o.set(c::V_PADDING, 14.);
            }
        } else {
            o.set(c::PADDING, choose(6., 8.));
            o.set(c::SPACING, choose(6., 8.));
        }
        if material && o.is_class(&BUTTON) && !o.is_class(&TOOL) {
            o.set(c::TOP_INSET, 6.);
            if o.is_class(&ROUND) {
                o.set(c::LEFT_INSET, 6.);
                o.set(c::RIGHT_INSET, 6.);
            }
            o.set(c::BOTTOM_INSET, 6.);
        }
    } else if o.is_class(&TOOL_BAR) {
        o.set(c::SPACING, choose(0., 16.));
    } else if o.is_class(&SEPARATOR) {
        o.set(c::PADDING, choose(5., 0.));
        o.set(c::V_PADDING, choose(1., 8.));
    } else if o.is_class(&GROUP_BOX) {
        o.set(c::PADDING, choose(9., 12.));
        o.set(c::SPACING, 6.);
    } else if o.is_class(&BOX) {
        o.set(c::PADDING, choose(6., 8.));
        o.set(c::SPACING, choose(6., 8.));
        o.set(box_props::ALIGNMENT, 2);
        if material {
            o.set(c::V_PADDING, 2.);
            o.set(box_props::LAYOUT, 4)
        }
    } else if o.is_class(&DIALOG) {
        o.set(c::PADDING, choose(6., 24.));
        if material {
            o.set(c::TOP, 16.);
            o.set(popup::MODAL, true)
        }
    } else if o.is_class(&POPUP) {
        let menu = o.is_class(&MENU);
        o.set(
            c::PADDING,
            if o.is_class(&TIP) {
                choose(6., 8.)
            } else if menu {
                choose(1., 0.)
            } else if o.is_class(&DRAWER) {
                0.
            } else {
                choose(6., 12.)
            },
        );
        if menu && material {
            o.set(c::V_PADDING, 8.)
        }
    } else if (o.is_class(&SLIDER) && !o.is_class(&DIAL)) || o.is_class(&RANGE) {
        o.set(c::PADDING, choose(0., 6.))
    } else if o.is_class(&INDICATOR) {
        o.set(c::PADDING, 2.)
    } else if o.is_class(&BAR) {
        o.set(c::PADDING, choose(2., 1.))
    } else if is_spin(o) {
        o.set(c::PADDING, choose(4., 0.));
        if material {
            o.set(c::TOP, 8.);
            o.set(c::BOTTOM, 8.);
            o.set(c::SPACING, 6.)
        }
    } else if o.is_class(&TAB_BAR) {
        o.set(c::SPACING, choose(-1., 1.))
    } else if o.is_class(&PANE) && !o.is_class(&CONTAINER) && !o.is_class(&PAGE) && !o.is_class(&VIEW) {
        o.set(c::PADDING, choose(9., 12.));
        if material && o.is_class(&FRAME) && !o.is_class(&GROUP_BOX) {
            o.set(c::V_PADDING, 12.)
        }
    }
}

/// Whether a property of a control has a say in its paddings.
pub(crate) fn pads(o: &Obj, s: Slot) -> bool {
    o.is_class(&BUTTON) && s == button::FLAT
        || o.is_class(&ABSTRACT) && s == b::DISPLAY
        || o.is_class(&DRAWER) && s == drawer::EDGE
        || o.is_class(&TOOL_BAR) && s == bar::POSITION
}

/// What a style makes of a padding that nobody wrote. `from` is what it has without one.
pub(crate) fn padding(o: &Obj, s: Slot, from: f64) -> f64 {
    let style = of(o);
    let material = style == Style::Material;
    let sideways = matches!(s, c::LEFT | c::RIGHT);
    let is = |edge: f64| f64::from(o.num(drawer::EDGE) == edge);
    if o.is_class(&ABSTRACT) {
        let wide = o.is_class(&BUTTON) && !o.is_class(&ROUND) && !o.is_class(&TOOL);
        return match style {
            Style::Basic if wide && s == c::H_PADDING => from + 2.,
            Style::Material if o.is_class(&DELAY) && s == c::H_PADDING => from - 4.,
            Style::Material if wide && !o.is_class(&DELAY) && sideways => beside_label(o, s),
            Style::Material if s == c::V_PADDING && !delegate(o) && o.is_class(&CHECK) => from + 7.,
            Style::Material if s == c::V_PADDING && !delegate(o) && o.is_class(&RADIO) => from + 6.,
            _ => from,
        };
    }
    if o.is_class(&COMBO) && sideways {
        return if (s == c::RIGHT) != o.flag(c::MIRRORED) { from + crate::combo::indicator_room(o) } else { from };
    }
    if is_spin(o) && sideways {
        let up = (s == c::RIGHT) != o.flag(c::MIRRORED);
        return match style {
            Style::Fusion if !up => from,
            Style::Material => button_width(o, up),
            _ => from + button_width(o, up),
        };
    }
    if o.is_class(&GROUP_BOX) && matches!(s, c::TOP | c::BOTTOM) {
        let title = if s == c::TOP && o.num(group_box::LABEL_W) > 0. {
            o.num(group_box::LABEL_H) + o.num(c::SPACING)
        } else {
            0.
        };
        return title + if material { 12. } else { from };
    }
    if (o.is_class(&TOOL_BAR) || o.is_class(&MENU_BAR)) && matches!(s, c::TOP..=c::BOTTOM) {
        // The rest is for what covers the edges of the screen.
        return match s {
            _ if style != Style::Fusion || o.is_class(&MENU_BAR) => 0.,
            c::LEFT | c::RIGHT => 6.,
            c::TOP => f64::from(o.num(bar::POSITION) != 0.),
            _ => f64::from(o.num(bar::POSITION) == 0.),
        };
    }
    if o.is_class(&SEPARATOR) && s == c::V_PADDING && style == Style::Basic {
        return from + 4.;
    }
    if o.is_class(&TIP) && s == c::H_PADDING && material {
        return from + 8.;
    }
    if o.is_class(&DRAWER) {
        let round = |away: f64| crate::material::drawer_scale(o) * (1. - is(away));
        // Room for a line towards the window.
        return match s {
            c::LEFT => is(4.),
            c::RIGHT => is(2.),
            c::TOP if material => round(1.),
            c::BOTTOM if material => round(8.),
            c::TOP => is(8.),
            c::BOTTOM => is(1.),
            _ => from,
        };
    }
    from
}

/// Material leaves less room beside an icon, and beside a flat button's label.
fn beside_label(o: &Obj, s: Slot) -> f64 {
    let display = o.num(b::DISPLAY);
    let label = !o.string(b::TEXT).is_empty() && display != 0.;
    let named = |i: Obj| !i.string(icon::NAME).is_empty() || !i.string(icon::SOURCE).is_empty();
    let icon = display != 1. && o.group(b::ICON).is_some_and(named);
    match (o.flag(button::FLAT), s == c::LEFT) {
        (true, true) => 12.,
        (true, false) => {
            if label && icon {
                16.
            } else {
                12.
            }
        }
        (false, true) => {
            if icon {
                16.
            } else {
                24.
            }
        }
        (false, false) => {
            if label {
                24.
            } else {
                16.
            }
        }
    }
}

pub(crate) fn sizes(o: &Obj, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let material = of(o) == Style::Material;
    let choose = |fusion: f64, mat: f64| if material { mat } else { fusion };
    if o.is_class(&TOOL_BAR) {
        (0., choose(26., 48.), 0., 0.)
    } else if o.is_class(&BOX) {
        let (width, height) = crate::popup::buttons_size(o);
        (0., choose(34., 52.), width, height)
    } else if o.is_class(&SEPARATOR) {
        (0., 0., choose(188., 200.), 1.)
    } else if o.is_class(&DIAL) {
        (100., 100., 0., 0.)
    } else if o.is_class(&TIP) {
        let width = dux_quick::host::text(o.engine())
            .map_or(0., |t| t.advance(&o.string(tip::TEXT), &o.get(c::FONT).as_font().unwrap_or_default()));
        (0., choose(0., 32.), width, choose(14., 17.))
    } else if delegate(o) {
        (
            if o.is_class(&MENU_ITEM) { 200. } else { choose(100., 0.) },
            choose(20., 48.),
            w,
            if o.is_class(&MENU_ITEM) && o.obj(b::INDICATOR).is_none() { h.max(choose(14., 0.)) } else { h },
        )
    } else if o.is_class(&BAR_ITEM) {
        let d = choose(20., 40.);
        (d, d, w, h)
    } else if o.is_class(&MENU_BAR) {
        (0., choose(20., 40.), w, h)
    } else if o.is_class(&MENU) {
        (200., choose(20., 48.), 0., 0.)
    } else if o.is_class(&TAB_BAR) {
        (0., choose(21., 0.), w, h)
    } else if o.is_class(&DRAWER) {
        (choose(0., 360.), 0., 0., 0.)
    } else if o.is_class(&TOOL) {
        let d = choose(20., 48.);
        (d, d, w, h)
    } else if o.is_class(&ROUND) {
        let d = choose(32., 40.);
        (d, d, w, h)
    } else if o.is_class(&BUTTON) {
        (choose(80., 64.), choose(24., 40.), w, h)
    } else if o.is_class(&TAB) {
        (0., choose(21., 48.), w, h)
    } else if o.is_class(&SLIDER) || o.is_class(&RANGE) {
        let vertical = if o.is_class(&RANGE) { o.flag(range::VERTICAL) } else { o.flag(slider::VERTICAL) };
        let (length, thickness) = (choose(160., 200.), choose(5., 48.));
        if vertical { (thickness, length, 0., 0.) } else { (length, thickness, 0., 0.) }
    } else if o.is_class(&PROGRESS) {
        (choose(120., 200.), choose(24., 4.), choose(120., 0.), choose(24., 4.))
    } else if is_spin(o) {
        (choose(120., 140.), choose(24., 56.), choose(8., 11.), choose(14., 19.))
    } else if o.is_class(&COMBO) {
        (120., choose(24., 56.), 0., crate::control::line_height(o) + choose(8., 16.))
    } else if o.is_class(&INDICATOR) {
        let d = choose(2., 4.);
        (0., 0., d, d)
    } else if o.is_class(&BAR) {
        let d = choose(0., 16.);
        let t = choose(6., 13.);
        (d, d, t, t)
    } else {
        (0., 0., w, h)
    }
}

pub(crate) fn documents(e: &dux_engine::Engine, selected: Style) {
    extend(e, selected, Style::Material, "Popup", include_str!("../qml/Material/Popup.qml"));
    for (name, source) in [
        ("ButtonLabel", include_str!("../qml/ButtonLabel.qml")),
        ("FieldHint", include_str!("../qml/FieldHint.qml")),
        ("SearchInput", include_str!("../qml/SearchInput.qml")),
        ("SearchIcon", include_str!("../qml/SearchIcon.qml")),
        ("FusionFieldFrame", include_str!("../qml/FusionFieldFrame.qml")),
        ("MaterialFieldHint", include_str!("../qml/MaterialFieldHint.qml")),
        ("MaterialCursor", include_str!("../qml/MaterialCursor.qml")),
        ("MaterialFieldFrame", include_str!("../qml/MaterialFieldFrame.qml")),
    ] {
        e.register_embedded("Dux.Controls.Parts", name, &format!("qrc:/controls/{name}.qml"), source);
    }
    for (style, popup, dialog) in [
        (Style::Basic, include_str!("../qml/Basic/ComboPopup.qml"), include_str!("../qml/Basic/Dialog.qml")),
        (Style::Fusion, include_str!("../qml/Fusion/ComboPopup.qml"), include_str!("../qml/Fusion/Dialog.qml")),
        (Style::Material, include_str!("../qml/Material/ComboPopup.qml"), include_str!("../qml/Material/Dialog.qml")),
    ] {
        extend(e, selected, style, "Dialog", dialog);
        let own = format!("Dux.Controls.{}", style.name());
        e.register_embedded(&own, "ComboPopup", &format!("qrc:/controls/{}/ComboPopup.qml", style.name()), popup)
    }
    macro_rules! documents {
        ($($name:literal),*) => {
            [$(
                ($name, include_str!(concat!("../qml/Fusion/", $name, ".qml")),
                        include_str!(concat!("../qml/Material/", $name, ".qml")))
            ),*]
        }
    }
    for (name, fusion, material) in documents!(
        "Button",
        "ProgressBar",
        "Label",
        "BusyIndicator",
        "TextField",
        "TextArea",
        "GroupBox",
        "Dial",
        "PageIndicator",
        "SearchField",
        "ToolSeparator"
    ) {
        extend(e, selected, Style::Fusion, name, fusion);
        extend(e, selected, Style::Material, name, material)
    }
}

/// Lets a document stand for a control of a style. It can still extend the native one.
fn extend(e: &dux_engine::Engine, selected: Style, style: Style, name: &'static str, source: &'static str) {
    let (uri, short) = (style.uri(), style.name());
    if let Some(dux_engine::link::TypeLoc::Class(base)) =
        e.module(uri).and_then(|m| m.find(dux_engine::Atom::new(name)))
    {
        e.register(&format!("Dux.Controls.{short}"), &[], &[(name, base)]);
    }
    let url = format!("qrc:/controls/{short}/{name}.qml");
    e.register_embedded(uri, name, &url, source);
    if style == selected {
        e.register_document("QtQuick.Controls", name, &url);
    }
}

pub(crate) fn slider_vertical(o: &Obj) -> Option<bool> {
    if of(o) == Style::Basic || o.is_class(&DIAL) {
        None
    } else if o.is_class(&RANGE) {
        Some(o.flag(range::VERTICAL))
    } else if o.is_class(&SLIDER) {
        Some(o.flag(slider::VERTICAL))
    } else {
        None
    }
}
pub(crate) fn background(o: &Obj, r: dux_scene::Rect) -> dux_scene::Rect {
    use dux_scene::Rect;
    if o.is_class(&GROUP_BOX) && (of(o) != Style::Basic || crate::control::basic(o, c::BACKGROUND)) {
        let offset = o.num(c::TOP) - o.num(c::PADDING);
        return Rect::new(r.x, r.y + offset, r.w, (r.h - offset).max(0.));
    }
    if !crate::control::basic(o, c::BACKGROUND) {
        return r;
    }
    if let Some(vertical) = slider_vertical(o) {
        let d = if of(o) == Style::Fusion { 5. } else { 4. };
        if vertical {
            Rect::new((r.w - d) / 2., o.num(c::TOP), d, o.num(c::AVAILABLE_H))
        } else {
            Rect::new(o.num(c::LEFT), (r.h - d) / 2., o.num(c::AVAILABLE_W), d)
        }
    } else {
        r
    }
}

/// What darkens a window below a popup.
pub fn dim_color(o: &Obj, modal: bool) -> dux_scene::Color {
    if of(o) == Style::Material {
        return crate::material::color(o, crate::material::m::BACKGROUND_DIM_COLOR);
    }
    dux_scene::Color::from_u8(
        0,
        0,
        0,
        if of(o) == Style::Fusion {
            18
        } else if modal {
            128
        } else {
            31
        },
    )
}

/// The colors of a control, label or text field in the Basic style. The others have the system's.
pub(crate) fn theme(o: &Obj) -> Option<Theme> {
    let basic = match o.state::<crate::Styled>() {
        Some(styled) => styled.0 == Style::Basic,
        None => o.ty().is_from(|url| url.starts_with("qrc:/controls/Basic")),
    };
    basic.then_some(basic_color as Theme)
}

fn basic_color(role: &str, disabled: bool) -> Option<Color> {
    let argb: u32 = match (role, disabled) {
        ("windowText", true) => 0xffbdbebf,
        ("base", true) => 0xffd6d6d6,
        ("text", true) => 0x7f353637,
        ("buttonText", true) => 0x4d26282a,
        ("brightText", true) => 0x4dffffff,
        ("highlight", true) => 0xfff0f6ff,
        ("window" | "toolTipBase", _) => 0xffffffff,
        ("windowText" | "buttonText", _) => 0xff26282a,
        ("placeholderText", _) => 0x88353637,
        ("text" | "dark", _) => 0xff353637,
        ("button", _) => 0xffe0e0e0,
        ("light", _) => 0xfff6f6f6,
        ("midlight", _) => 0xffe4e4e4,
        ("mid", _) => 0xffbdbdbd,
        ("shadow", _) => 0xff28282a,
        ("highlight", _) => 0xff0066ff,
        ("highlightedText", _) => 0xff090909,
        ("link", _) => 0xff45a7d7,
        _ => return None,
    };
    Some(Color::from_argb(argb))
}
