use std::rc::Rc;

use dux_engine::{Obj, Ty, Value, WeakObj};
use dux_scene::Color;

pub trait Property {
    const TYPE: Ty;
    fn read(value: &Value) -> Self;
    fn value(&self) -> Value;
}

macro_rules! property {
    ($ty:ty, $kind:ident, $v:ident => $read:expr, $s:ident => $write:expr) => {
        impl Property for $ty {
            const TYPE: Ty = Ty::$kind;
            fn read($v: &Value) -> Self {
                $read
            }
            fn value(&self) -> Value {
                let $s = self;
                $write
            }
        }
    };
}

property!(bool, Bool, v => v.truthy(), s => Value::Bool(*s));
property!(i32, Int, v => v.number() as i32, s => Value::Number(f64::from(*s)));
property!(f32, Real, v => v.number() as f32, s => Value::Number(f64::from(*s)));
property!(f64, Real, v => v.number(), s => Value::Number(*s));
property!(Rc<str>, String, v => v.text(), s => Value::String(s.clone()));
property!(String, String, v => v.text().to_string(), s => Value::str(s));
property!(Color, Color, v => v.as_color().unwrap_or_default(), s => Value::Color(*s));
property!(Value, Var, v => v.clone(), s => s.clone());
property!(Option<WeakObj>, Var, v => v.as_object().map(|o| o.downgrade()),
    s => s.as_ref().and_then(WeakObj::upgrade).map_or(Value::Null, Value::Object));
property!((), Var, _v => (), _s => Value::Undefined);

impl<T: Property> Property for Rc<[T]> {
    const TYPE: Ty = Ty::Var;
    fn read(value: &Value) -> Self {
        match value {
            Value::Array(items) => items.iter().map(T::read).collect(),
            Value::Js(array) => array.js().map_or_else(Self::default, |js| {
                if !js.is_array(array) {
                    return Self::default();
                }
                js.entries(array).iter().map(|(_, item)| T::read(item)).collect()
            }),
            _ => Self::default(),
        }
    }
    fn value(&self) -> Value {
        Value::Array(Rc::new(self.iter().map(T::value).collect()))
    }
}

/// A JavaScript object or a QML object, read by name.
#[derive(Clone, Default)]
pub struct Record(Value);

impl Record {
    /// What isn't there, `undefined` or `null` is the default.
    pub fn get<T: Property + Default>(&self, name: &str) -> T {
        let field = match &self.0 {
            Value::Js(object) => object.js().map(|js| js.get(object, name)),
            Value::Object(object) => object.get_named(name),
            _ => None,
        };
        match field {
            None | Some(Value::Undefined | Value::Null) => T::default(),
            Some(value) => T::read(&value),
        }
    }
}

impl Property for Record {
    const TYPE: Ty = Ty::Var;
    fn read(value: &Value) -> Self {
        Self(value.clone())
    }
    fn value(&self) -> Value {
        self.0.clone()
    }
}

#[derive(Default)]
pub struct Events(Vec<Box<dyn FnOnce(&Obj)>>);

impl Events {
    /// Forward an El drag to the host's attached Quick Drag after Rune releases the view.
    pub fn drag(&mut self, gesture: &super::rune::Drag) {
        use super::rune::Phase;
        use dux_quick::drag::{DRAG, drag};
        let [x, y] = gesture.window;
        let phase = gesture.phase;
        let canceled = gesture.cancelled();
        self.push(move |host| {
            let d = host.attached(&DRAG);
            d.set(drag::HOT_SPOT, Value::Point(dux_scene::Point::new(x.into(), y.into())));
            match phase {
                Phase::Down => d.set(drag::ACTIVE, true),
                Phase::Move => {}
                Phase::Up => {
                    let method = if canceled { "cancel" } else { "drop" };
                    if let Some(Err(error)) = host.engine().invoke(&d, method, &[]) {
                        host.engine().warn(&error);
                    }
                }
            }
        });
    }

    pub fn push(&mut self, call: impl FnOnce(&Obj) + 'static) {
        self.0.push(Box::new(call));
    }

    pub(super) fn deliver(self, object: &Obj) {
        for call in self.0 {
            if object.is_ending() {
                break;
            }
            call(object);
        }
    }
}

pub fn color(value: Color) -> super::rune::Color {
    let byte = |v: f32| (v * 255.).round() as u8;
    super::rune::Color::srgba_u8(byte(value.r), byte(value.g), byte(value.b), byte(value.a))
}
