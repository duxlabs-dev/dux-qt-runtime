//! `PageIndicator`: a press chooses the nearest dot once it ends.
use crate::{
    control::{CONTROL, c},
    register_types,
};
use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use dux_quick::{
    item::{self, item as i},
    pointer::Pointer,
    repeater::REPEATER,
    scene,
};
use dux_scene::{Button, Point};
use std::rc::Rc;

pub fn register(e: &Engine) {
    register_types!(e, &[("PageIndicator", &PAGE_INDICATOR)])
}

class! {
    pub PAGE_INDICATOR "PageIndicator": CONTROL, mod pages {
        state: |_| Rc::new(Pages);
        props {
            COUNT "count": Ty::Int;
            CURRENT "currentIndex": Ty::Int;
            INTERACTIVE "interactive": Ty::Bool;
            DELEGATE "delegate": Ty::Component;
        }
    }
}

struct Pages;
impl Native for Pages {
    fn begin(&self, o: &Obj) {
        scene::set_input(o, &PagesInput);
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == pages::INTERACTIVE {
            scene::set_buttons(o, if o.flag(s) { Button::LEFT.0 } else { 0 });
        }
    }
}

fn nearest(o: &Obj, at: Point) -> Option<usize> {
    let content = o.obj(c::CONTENT)?;
    let at = Point::new(at.x - content.num(i::X), at.y - content.num(i::Y));
    let distance = |dot: &Obj| {
        let r = item::geometry(dot);
        let (dx, dy) = (at.x - (r.x + r.w / 2.), at.y - (r.y + r.h / 2.));
        dx.hypot(dy)
    };
    let dots = item::children(&content).into_iter().filter(|d| !d.is_class(&REPEATER));
    dots.map(|d| distance(&d)).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).map(|(index, _)| index)
}

struct PagesInput;
impl scene::Input for PagesInput {
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        o.flag(pages::INTERACTIVE) && e.button == Button::LEFT.0
    }
    fn released(&self, o: &Obj, e: &Pointer) {
        if let Some(index) = nearest(o, e.at(o)) {
            o.set(pages::CURRENT, index)
        }
    }
}
