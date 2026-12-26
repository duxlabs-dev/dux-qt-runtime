//! Proxies arbitrate visual parentage without changing the target's object owner.
use super::*;
class! {
    pub(super) PROXY "LayoutItemProxy":ITEM,mod proxy{
        state: |_|Rc::new(Proxy::default());
        props{TARGET "target":Ty::Object("Item");}
        methods{
            "updatePos"=>|o,_|{update(o);crate::done()};
            "effectiveTarget"=>|o,_|Ok(o.get(proxy::TARGET));
        }
    }
}
#[derive(Default)]
struct Proxy {
    watch: Cell<Option<u64>>,
}
fn update(o: &Obj) {
    let Some(t) = o.obj(proxy::TARGET) else { return };
    if t == *o {
        return;
    }
    item::set_implicit_size(o, t.num(i::IMPLICIT_WIDTH), t.num(i::IMPLICIT_HEIGHT));
    let src = t.attached(&ATTACHED);
    let dst = o.attached(&ATTACHED);
    for s in a::MIN_W..=a::POLICY {
        dst.state::<Attached>().unwrap().inherit(&dst, s, src.get(s))
    }
    let parent = item::parent_item(&t);
    if o.flag(i::VISIBLE) {
        if parent.is_some_and(|p| p != *o && p.is_class(&PROXY) && p.flag(i::VISIBLE)) {
            return;
        }
        item::set_parent_item(&t, Some(o));
        item::set_geometry(&t, dux_scene::Rect::new(0., 0., o.num(i::WIDTH), o.num(i::HEIGHT)));
        t.set(i::VISIBLE, true);
    } else if parent.as_ref() == Some(o) {
        t.set(i::VISIBLE, false);
        item::set_parent_item(&t, None)
    }
}
impl Proxy {
    fn detach(&self, o: &Obj, t: &Obj) {
        if let Some(id) = self.watch.take() {
            item::unwatch(t, id)
        }
        if item::parent_item(t).as_ref() == Some(o) {
            item::set_parent_item(t, None);
            t.set(i::VISIBLE, false)
        }
    }
}
impl Native for Proxy {
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == proxy::TARGET {
            if let Some(t) = old.as_object() {
                self.detach(o, &t)
            }
            if let Some(t) = o.obj(s) {
                let weak = o.downgrade();
                self.watch.set(Some(item::watch(&t, move |_, change| {
                    if matches!(change, Change::ImplicitHeight | Change::ImplicitWidth)
                        && let Some(o) = weak.upgrade()
                    {
                        update(&o)
                    }
                })));
            }
        }
        if o.is_complete() && matches!(s, proxy::TARGET | i::VISIBLE | i::WIDTH | i::HEIGHT) {
            update(o)
        }
    }
    fn complete(&self, o: &Obj) {
        update(o)
    }
    fn leaving(&self, o: &Obj) {
        if let Some(t) = o.obj(proxy::TARGET) {
            self.detach(o, &t)
        }
    }
}
