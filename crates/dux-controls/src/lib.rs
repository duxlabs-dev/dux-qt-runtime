//! Qt Quick Layouts, Templates and Controls.

mod access;
pub mod application;
pub mod buttons;
mod calendar;
pub mod combo;
pub mod control;
mod delaying;
mod delegates;
pub mod dialogs;
mod editing;
mod field_presses;
mod fields;
mod fusion;
mod hovering;
mod implementation;
mod inherited_font;
mod inherited_locale;
pub mod input;
pub mod layouts;
mod material;
pub mod navigation;
mod pages;
mod parts;
mod platform;
pub mod popup;
pub mod ranges;
pub mod scroll;
mod scroll_fade;
mod skin;
mod sliding;
mod stepping;
pub mod style;
use style::Style;

pub fn register(e: &dux_engine::Engine) {
    register_with_style(e, Style::Basic)
}

pub fn register_with_style(e: &dux_engine::Engine, style: Style) {
    e.provide(std::rc::Rc::new(style));
    e.provide(std::rc::Rc::new(dux_quick::palette::Themes(style::theme)));
    layouts::register(e);
    control::register(e);
    calendar::register(e);
    implementation::register(e);
    fields::register(e);
    inherited_font::register(e);
    delegates::register(e);
    dialogs::register(e);
    platform::register(e);
    ranges::register(e);
    buttons::register(e);
    combo::register(e);
    scroll::register(e);
    popup::register(e);
    navigation::register(e);
    pages::register(e);
    material::register(e);
    fusion::register(e);
    access::register(e);
    for uri in MODULES {
        e.register(uri, &[], &[("ApplicationWindow", &application::APPLICATION)]);
    }
    for (name, source) in [
        ("Label", include_str!("../qml/Label.qml")),
        ("TextField", include_str!("../qml/TextField.qml")),
        ("TextArea", include_str!("../qml/TextArea.qml")),
        ("ToolSeparator", include_str!("../qml/ToolSeparator.qml")),
        ("HorizontalHeaderView", include_str!("../qml/HorizontalHeaderView.qml")),
        ("VerticalHeaderView", include_str!("../qml/VerticalHeaderView.qml")),
        ("SearchField", include_str!("../qml/SearchField.qml")),
        ("BusyIndicator", include_str!("../qml/BusyIndicator.qml")),
    ] {
        for uri in MODULES {
            e.register_embedded(uri, name, &format!("qrc:/controls/{name}.qml"), source)
        }
    }
    // Controls imports the selected style. A directly imported type of the same
    // name wins even when the Controls import appears later in the document.
    e.module("QtQuick.Controls").unwrap().indirect.set(true);
    style::documents(e, style);
    e.register_embedded(
        "QtQuick.Controls.FluentWinUI3",
        "TextField",
        "qrc:/controls/FluentWinUI3/TextField.qml",
        include_str!("../qml/FluentWinUI3/TextField.qml"),
    );
    for uri in [Style::Basic.uri(), "QtQuick.Controls"] {
        if uri == "QtQuick.Controls" && style != Style::Basic {
            continue;
        }
        for (name, source) in [
            ("PageIndicator", include_str!("../qml/BasicPageIndicator.qml")),
            ("ToolSeparator", include_str!("../qml/BasicToolSeparator.qml")),
            ("Label", include_str!("../qml/BasicLabel.qml")),
            ("TextField", include_str!("../qml/BasicTextField.qml")),
            ("TextArea", include_str!("../qml/BasicTextArea.qml")),
            ("SearchField", include_str!("../qml/BasicSearchField.qml")),
        ] {
            e.register_embedded(uri, name, &format!("qrc:/controls/Basic{name}.qml"), source);
        }
    }
}

use dux_engine::{Class, Error, Obj, Value, coerce::number};
use dux_quick::item;

/// Calls a function of the user's. As in Qt, one that throws gives what it threw, here as text.
fn call_or_warn(o: &Obj, f: &Value, args: &[Value]) -> Value {
    o.engine().call(f, &o.clone().into(), args).unwrap_or_else(|e| {
        o.engine().warn(&e);
        Value::str(&*e.message)
    })
}

const MODULES: [&str; 5] = [
    "QtQuick.Templates",
    "QtQuick.Controls",
    "QtQuick.Controls.Basic",
    "QtQuick.Controls.Fusion",
    "QtQuick.Controls.Material",
];
// Keep the template in the native class chain. Its public slots have identical
// numbers in both imports, and a custom template gets no Basic delegates.
struct Styled(Style);

macro_rules! styled_class {
    ($name:literal,$base:path,$style:ident) => {{
        static CLASS: dux_engine::Class = dux_engine::Class {
            name: $name,
            qt: None,
            notify: &[],
            base: Some(&$base),
            depth: dux_engine::Class::below(Some(&$base)),
            kind: $base.kind,
            attached: $base.attached,
            props: &[],
            signals: &[],
            methods: &[],
            enums: &[],
            default: None,
            custom: false,
            absent: &[],
            fixed: &[],
            freed: &[],
            tells: false,
            alone: false,
            defer_handlers: false,
            state: Some(|_| std::rc::Rc::new($crate::Styled($crate::Style::$style))),
            filters: None,
        };
        &CLASS
    }};
}
pub(crate) use styled_class;

macro_rules! register_types {
    ($e:expr, &[$(($name:literal, &$base:path)),* $(,)?] $(,)?) => {{
        $e.register("QtQuick.Templates", &[], &[$(($name, &$base)),*]);
        for style in [$crate::Style::Basic,$crate::Style::Fusion,$crate::Style::Material] {
            let types = &[$(($name, if !$base.is(&$crate::control::CONTROL) { &$base } else {
                match style {
                    $crate::Style::Basic => $crate::styled_class!($name,$base,Basic),
                    $crate::Style::Fusion => $crate::styled_class!($name,$base,Fusion),
                    $crate::Style::Material => $crate::styled_class!($name,$base,Material),
                }
            })),*];
            $e.register(style.uri(), &[], types);
            if $e.provided::<$crate::Style>().as_deref() == Some(&style) {
                $e.register("QtQuick.Controls", &[], types);
            }
        }
    }};
}
pub(crate) use register_types;
type ResultValue = Result<Value, Error>;
fn done() -> ResultValue {
    Ok(Value::Undefined)
}
/// A control of the same style, or any other object, that belongs to `o`.
fn child(o: &Obj, class: &'static Class) -> Obj {
    use dux_engine::{builtin, link::TypeLoc};
    let adopt = |c: &Obj| {
        c.set_parent(Some(o));
        if item::is_item(c) && item::is_item(o) {
            item::set_parent_item(c, Some(o))
        }
    };
    let e = o.engine();
    let styled = (o.state::<Styled>().is_some() && class.is(&control::CONTROL))
        .then(|| e.module(style::of(o).uri())?.find(dux_engine::Atom::new(class.name)))
        .flatten();
    let class = match styled {
        Some(TypeLoc::Class(styled)) => styled,
        Some(TypeLoc::Qml(document)) => {
            let component = builtin::component_from_url(e, document.url.str(), Some(o), None);
            match builtin::make(&component, None, adopt) {
                Ok(c) => return c,
                Err(error) => e.warn(&error),
            }
            class
        }
        None => class,
    };
    let c = Obj::of(e, class);
    adopt(&c);
    c
}
/// Negative ones address nothing.
fn index_at(args: &[Value], at: usize) -> Option<usize> {
    let n = number(args, at);
    (n >= 0.).then_some(n as usize)
}
/// Signals of an object that another one can take the place of.
#[derive(Default)]
struct Connections(std::cell::RefCell<Vec<(dux_engine::WeakObj, u64)>>);
impl Connections {
    fn add(&self, from: &Obj, signal: dux_engine::SigId, f: impl Fn(&Obj, &[Value]) + 'static) {
        self.0.borrow_mut().push((from.downgrade(), from.on(signal, f)))
    }
    fn clear(&self) {
        for (from, id) in self.0.take() {
            if let Some(from) = from.upgrade() {
                from.disconnect(id);
            }
        }
    }
}
