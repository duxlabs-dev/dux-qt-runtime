use super::*;

class! {
    pub NAVIGATOR "PdfPageNavigator":dux_engine::builtin::QT_OBJECT,mod nav{
        state: |_|Rc::new(History::default());
        props{
            PAGE "currentPage":Ty::Int,flag::READONLY;
            LOCATION "currentLocation":Ty::Point,flag::READONLY;
            ZOOM "currentZoom":Ty::Real,flag::READONLY=>Def::Num(1.);
            BACK "backAvailable":Ty::Bool,flag::READONLY;
            FORWARD "forwardAvailable":Ty::Bool,flag::READONLY;
        }
        signals{JUMPED "jumped"("link");}
        methods{
            "jump"=>|o,a|{change(o,a,true);Ok(Value::Undefined)};
            "update"=>|o,a|{change(o,a,false);Ok(Value::Undefined)};
            "back"=>|o,_|{step(o,-1);Ok(Value::Undefined)};
            "forward"=>|o,_|{step(o,1);Ok(Value::Undefined)};
            "clear"=>|o,_|{clear(o,1.);Ok(Value::Undefined)};
        }
    }
}
use nav::*;
#[derive(Default)]
struct History {
    stack: RefCell<Vec<Link>>,
    at: Cell<usize>,
}
impl Native for History {
    fn begin(&self, o: &Obj) {
        clear(o, 1.)
    }
}
fn history(o: &Obj) -> &History {
    o.state().unwrap()
}
pub fn clear(o: &Obj, zoom: f64) {
    let h = history(o);
    h.stack.replace(vec![Link { zoom, ..Default::default() }]);
    h.at.set(0);
    publish(o, false)
}
fn publish(o: &Obj, signal: bool) {
    let h = history(o);
    let i = h.at.get();
    let l = h.stack.borrow()[i].clone();
    let forward = i + 1 < h.stack.borrow().len();
    o.set_together(&[
        (PAGE, l.page.into()),
        (LOCATION, Value::Point(l.point)),
        (ZOOM, l.zoom.into()),
        (BACK, (i > 0).into()),
        (FORWARD, forward.into()),
    ]);
    if signal {
        o.emit(JUMPED, &[model::value(o, &l)])
    }
}
pub fn step(o: &Obj, dir: isize) {
    let h = history(o);
    if let Some(i) = h.at.get().checked_add_signed(dir).filter(|&i| i < h.stack.borrow().len()) {
        h.at.set(i);
        publish(o, true)
    }
}
pub fn change(o: &Obj, a: &[Value], jump: bool) {
    let get = |i, name| match a.first() {
        Some(Value::Js(r)) => o.engine().js().get(r, name),
        _ => arg(a, i),
    };
    let zoom = get(2, "zoom").number();
    let l = Link {
        page: get(0, "page").number() as i32,
        point: point(&get(1, "location")),
        zoom: if zoom > 0. { zoom } else { o.num(ZOOM) },
        ..Default::default()
    };
    let h = history(o);
    let mut i = h.at.get();
    if jump {
        i += 1;
        h.stack.borrow_mut().truncate(i);
        h.stack.borrow_mut().push(l);
        h.at.set(i)
    } else {
        h.stack.borrow_mut()[i] = l
    }
    publish(o, jump)
}
