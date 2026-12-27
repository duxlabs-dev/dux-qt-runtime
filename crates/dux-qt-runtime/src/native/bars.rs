use dux_engine::{Error, Making, Recipe, SigId};
use dux_quick::flickable::{self, FLICKABLE, flickable as f};

use super::*;

const PLAIN: &str = "qrc:/dux-native/Scroller.qml";
const RESTS_AFTER: Duration = Duration::from_millis(50);

struct Scroller(String);

/// The app's own `Flickable` with its scroll bars. A list that a view names with `#[qml(scroll_bar = "list")]` gets
/// one, which has the size and offset of the list and shows only the bars. Without it they are those of Controls.
pub fn register_scroller(engine: &dux_engine::Engine, url: &str) {
    engine.provide(Rc::new(Scroller(url.to_owned())));
}

struct Bar {
    key: &'static str,
    view: Option<Obj>,
    is_lent: bool,
    offset: Cell<[f64; 2]>,
    timer: Cell<Option<u64>>,
}

#[derive(Default)]
pub(super) struct Bars {
    made: RefCell<Vec<Rc<Bar>>>,
    is_following: Cell<bool>,
    is_pushed: Cell<bool>,
}

impl Bars {
    pub(super) fn push(&self) {
        self.is_pushed.set(true);
    }

    /// Whether the app's own `Flickable` scrolls a list here.
    pub(super) fn is_lent(&self) -> bool {
        self.made.borrow().iter().any(|bar| bar.is_lent)
    }

    pub(super) fn clear(&self) {
        self.made.take();
    }

    fn find(&self, key: &str) -> Option<Rc<Bar>> {
        self.made.borrow().iter().find(|bar| bar.key == key).cloned()
    }
}

struct Place {
    rect: Rect,
    offset: [f64; 2],
    max: [f64; 2],
}

fn make(o: &Obj) -> Result<Obj, Vec<Error>> {
    let engine = o.engine();
    let url = match engine.provided::<Scroller>() {
        Some(own) => own.0.clone(),
        None => {
            engine.register_embedded("Dux.Native", "Scroller", PLAIN, include_str!("Scroller.qml"));
            PLAIN.to_owned()
        }
    };
    let recipe = Recipe::Type(engine.load(&url)?);
    let one = |e| vec![e];
    let making = Making::start(engine, &recipe, Some(o), None, None).map_err(one)?;
    if !making.root().is_class(&FLICKABLE) {
        making.root().destroy();
        return Err(one(Error::new("a scroller must be a Flickable")));
    }
    item::set_parent_item(making.root(), Some(o));
    let view = making.finish().map_err(one)?;
    view.set(f::INTERACTIVE, false);
    view.set(item::item::Z, f64::from(u32::MAX));
    Ok(view)
}

impl<S: View> Mount<S> {
    /// The `Flickable` that stands for a list with a scroll bar. Setting its `contentY` scrolls the list.
    pub fn scroller(o: &Obj, key: &str) -> Option<Obj> {
        o.state::<Self>()?.bars.find(key)?.view.clone()
    }

    /// Lets a `Flickable` of the app scroll the list. The piece lies in its content, held in view with
    /// `y: contentY`. The wheel and fingers go to it. It gives the content size.
    pub fn scroll_in(o: &Obj, key: &'static str, flickable: &Obj) {
        if !flickable.is_class(&FLICKABLE) {
            return o.warn("scroll_in needs a Flickable");
        }
        let Some(mount) = o.state::<Self>() else { return };
        if let Some(own) = mount.bars.find(key).filter(|bar| !bar.is_lent) {
            mount.drop_bar(o, &own);
        }
        mount.bars.made.borrow_mut().retain(|bar| bar.key != key);
        mount.bar(o, key, Some(flickable.clone()), true);
        mount.schedule(o);
    }

    fn drop_bar(&self, o: &Obj, bar: &Bar) {
        if let Some(timer) = bar.timer.take() {
            o.engine().cancel(timer);
            self.bars.is_pushed.set(false);
        }
        if let Some(view) = &bar.view {
            view.destroy_later();
        }
    }

    pub(super) fn follow_lists(&self, o: &Obj) {
        for key in S::SCROLL_BARS.iter().filter(|key| self.bars.find(key).is_none_or(|bar| !bar.is_lent)) {
            self.follow_list(o, key);
        }
        let lent: Vec<_> = self.bars.made.borrow().iter().filter(|bar| bar.is_lent).cloned().collect();
        lent.iter().for_each(|bar| self.hold_list(o, bar));
    }

    /// A list can only go where the app's `Flickable` is once it has its rows.
    fn hold_list(&self, o: &Obj, bar: &Bar) {
        let (Some(view), Some(place)) = (&bar.view, self.list_at(bar.key)) else { return };
        let asked = [view.num(f::CONTENT_X), view.num(f::CONTENT_Y)];
        let is_there = |axis: usize| (asked[axis].clamp(0., place.max[axis].max(0.)) - place.offset[axis]).abs() < 0.01;
        if !(is_there(0) && is_there(1)) {
            self.scroll_as(o, bar.key, view);
        }
    }

    fn list_at(&self, key: &str) -> Option<Place> {
        self.read(|rt| {
            let ([x, y, w, h], _) = rt.presented(key)?;
            let rect = Rect::new(x.into(), y.into(), w.into(), h.into());
            Some(Place { rect, offset: rt.scroll_offset_f64(key)?.into(), max: rt.scroll_max_f64(key)?.into() })
        })
    }

    fn follow_list(&self, o: &Obj, key: &'static str) {
        let place = self.list_at(key);
        let scrolls = place.as_ref().is_some_and(|place| place.max != [0.; 2]);
        let bar = match self.bars.find(key) {
            Some(bar) => bar,
            None if scrolls => self.make_bar(o, key),
            None => return,
        };
        let Some(view) = &bar.view else { return };
        self.bars.is_following.set(true);
        view.set(item::item::VISIBLE, place.is_some());
        if let Some(Place { rect, offset, max }) = place {
            item::set_geometry(view, rect);
            view.set(f::CONTENT_WIDTH, rect.w + max[0]);
            view.set(f::CONTENT_HEIGHT, rect.h + max[1]);
            view.set(f::CONTENT_X, offset[0]);
            view.set(f::CONTENT_Y, offset[1]);
            let before = bar.offset.replace(offset);
            if before != offset && self.bars.is_pushed.get() {
                self.moves(o, &bar, [before[0] != offset[0], before[1] != offset[1]]);
            }
        }
        self.bars.is_following.set(false);
    }

    #[cold]
    fn make_bar(&self, o: &Obj, key: &'static str) -> Rc<Bar> {
        let view = make(o).map_err(|errors| errors.iter().for_each(|e| o.warn(&e.to_string()))).ok();
        self.bar(o, key, view, false)
    }

    fn bar(&self, o: &Obj, key: &'static str, view: Option<Obj>, is_lent: bool) -> Rc<Bar> {
        let owner = o.downgrade();
        if let Some(view) = &view {
            for slot in [f::CONTENT_X, f::CONTENT_Y] {
                let owner = owner.clone();
                view.on(SigId::changed(slot), move |view, _| {
                    if let Some(o) = owner.upgrade() {
                        Self::guard(&o, || Self::of(&o).scroll_as(&o, key, view));
                    }
                });
            }
        }
        let bar = Rc::new(Bar { key, view, is_lent, offset: Cell::default(), timer: Cell::default() });
        self.bars.made.borrow_mut().push(bar.clone());
        bar
    }

    fn scroll_as(&self, o: &Obj, key: &str, view: &Obj) {
        if self.bars.is_following.get() || self.dispatching.get() {
            return;
        }
        let (x, y) = (view.num(f::CONTENT_X), view.num(f::CONTENT_Y));
        self.with_tree(o, |tree| {
            tree.update(|_, tx| {
                tx.live_only();
                tx.scroll_to_instant_f64(key, x, y);
            });
        });
        self.schedule(o);
    }

    fn moves(&self, o: &Obj, bar: &Rc<Bar>, along: [bool; 2]) {
        let Some(view) = &bar.view else { return };
        if let Some(timer) = bar.timer.take() {
            o.engine().cancel(timer);
        }
        flickable::set_moving(view, along);
        let (owner, resting) = (o.downgrade(), Rc::downgrade(bar));
        bar.timer.set(Some(o.engine().after(RESTS_AFTER, move || {
            let (Some(o), Some(bar)) = (owner.upgrade(), resting.upgrade()) else { return };
            bar.timer.take();
            Self::of(&o).bars.is_pushed.set(false);
            bar.view.iter().for_each(|view| flickable::set_moving(view, [false; 2]));
        })));
    }
}
