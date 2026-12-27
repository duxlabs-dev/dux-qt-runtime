//! What `grabImage` gives.

use std::cell::RefCell;
use std::rc::Rc;

use dux_engine::builtin::QT_OBJECT;
use dux_engine::{Engine, Error, Native, Obj, Value, class};
use dux_quick::{grab, item};
use dux_scene::{Color, Pixels, Size};

use crate::result::argument;

type R = Result<Value, Error>;

class! {
    PICTURE "QuickTestImageObject": QT_OBJECT, mod picture {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Picture::default());
        props {
            WIDTH "width": Ty::Int, flag::READONLY | flag::CONSTANT;
            HEIGHT "height": Ty::Int, flag::READONLY | flag::CONSTANT;
            SIZE "size": Ty::Size, flag::READONLY | flag::CONSTANT;
        }
        methods {
            "red" => |o, a| channel(o, a, |c| c.r);
            "green" => |o, a| channel(o, a, |c| c.g);
            "blue" => |o, a| channel(o, a, |c| c.b);
            "alpha" => |o, a| channel(o, a, |c| c.a);
            "pixel" => |o, a| Ok(at(o, a).map_or(Value::Undefined, Value::Color));
            "equals" => equals;
            "save" => |o, a| {
                let name = argument(a, 0).text();
                pixels(o).map_or(Ok(Value::Undefined), |p| {
                    let saved = grab::save_pixels(&p, &name);
                    saved.map(|()| Value::Undefined).map_err(|why| Error::new(format!("Can't save to {name}: {why}")))
                })
            };
        }
    }
}

#[derive(Default)]
struct Picture(RefCell<Option<Rc<Pixels>>>);

impl Native for Picture {}

fn pixels(o: &Obj) -> Option<Rc<Pixels>> {
    o.state::<Picture>()?.0.borrow().clone()
}

pub fn grab(e: &Engine, target: &Value) -> R {
    let Some(target) = target.as_object().filter(item::is_item) else {
        return Err(Error::new("TypeError: grabImage requires an Item"));
    };
    let drawn = grab::shown(&target).map_err(|why| Error::new(format!("grabImage: {why}")))?;
    let o = Obj::of(e, &PICTURE);
    let (w, h) = (f64::from(drawn.width), f64::from(drawn.height));
    o.set_quiet(picture::WIDTH, w);
    o.set_quiet(picture::HEIGHT, h);
    o.set_quiet(picture::SIZE, Value::Size(Size::new(w, h)));
    o.state::<Picture>().expect("a picture keeps its pixels").0.replace(Some(Rc::new(drawn)));
    o.set_script_owned(true);
    Ok(Value::Object(o))
}

fn at(o: &Obj, a: &[Value]) -> Option<Color> {
    let p = pixels(o)?;
    let (x, y) = (argument(a, 0).number(), argument(a, 1).number());
    if !(0.0..f64::from(p.width)).contains(&x) || !(0.0..f64::from(p.height)).contains(&y) {
        return None;
    }
    let from = (y as usize * p.width as usize + x as usize) * 4;
    let [r, g, b, alpha] = p.rgba[from..from + 4].try_into().ok()?;
    let whole = f32::from(alpha).max(1.0);
    let plain = |c: u8| (f32::from(c) * 255.0 / whole).round() / 255.0;
    Some(Color { r: plain(r), g: plain(g), b: plain(b), a: f32::from(alpha) / 255.0 })
}

fn channel(o: &Obj, a: &[Value], of: fn(Color) -> f32) -> R {
    Ok(at(o, a).map_or(Value::Undefined, |c| Value::Number(f64::from((of(c) * 255.0).round()))))
}

fn equals(o: &Obj, a: &[Value]) -> R {
    let other = argument(a, 0).as_object().and_then(|o| pixels(&o));
    let same =
        pixels(o).zip(other).is_some_and(|(a, b)| (a.width, a.height) == (b.width, b.height) && a.rgba == b.rgba);
    Ok(same.into())
}
