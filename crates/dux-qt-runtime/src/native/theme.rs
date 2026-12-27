use std::any::Any;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, binding::Binding, builtin::QT_OBJECT, class};
use dux_quick::host;
use dux_scene::TextEngine;

use super::Theme;

struct Project(Box<dyn Fn(&Obj, &dyn TextEngine) -> Rc<dyn Any>>);

pub fn register_theme<T: 'static>(engine: &Engine, project: impl Fn(&Obj, &dyn TextEngine) -> Theme<T> + 'static) {
    engine.provide(Rc::new(Project(Box::new(move |source, text| Rc::new(project(source, text))))));
}

class! {
    THEME "NativeTheme": QT_OBJECT, mod theme {
        state: |_| Rc::new(Shared::default());
        props {
            REVISION "revision": Ty::Int;
        }
    }
}

#[derive(Default)]
struct Shared {
    value: RefCell<Option<Rc<dyn Any>>>,
    watch: OnceCell<Rc<Binding>>,
}

impl Native for Shared {}

fn shared(source: &Obj) -> Obj {
    let cache = source.attached(&THEME);
    let state = cache.state::<Shared>().unwrap();
    state.watch.get_or_init(|| {
        let project = source.engine().provided::<Project>().expect("call register_theme before creating views");
        let text = host::text(source.engine()).expect("theme requires a text engine");
        let weak = cache.downgrade();
        Binding::effect(&cache, move || {
            let Some(cache) = weak.upgrade() else { return };
            let Some(source) = cache.parent() else { return };
            let value = (project.0)(&source, &*text);
            if cache.state::<Shared>().unwrap().value.replace(Some(value)).is_some() {
                cache.engine().untracked(|| cache.announce(theme::REVISION));
            }
        })
    });
    cache
}

#[doc(hidden)]
pub fn theme_for<T: Default + 'static>(item: &Obj, slot: Slot) -> Rc<Theme<T>> {
    let Some(source) = item.get(slot).as_object() else { return Rc::default() };
    let cache = shared(&source);
    let value = cache.state::<Shared>().unwrap().value.borrow();
    value.as_ref().unwrap().clone().downcast().expect("view and register_theme must use the same token type")
}

pub(super) fn watch(item: &Obj, slot: Slot, changed: impl Fn(&Obj) + 'static) -> Rc<Binding> {
    let weak = item.downgrade();
    Binding::effect(item, move || {
        let Some(item) = weak.upgrade() else { return };
        if let Some(source) = item.read(slot).as_object() {
            shared(&source).read(theme::REVISION);
        }
        item.engine().untracked(|| changed(&item));
    })
}
