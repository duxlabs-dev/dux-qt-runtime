use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use dux_engine::{Engine, class};
use dux_native::{Guest, Guests};
use dux_quick::item::ITEM;
use dux_quick::screens;

use super::rune::App;
use super::*;

class! {
    SURFACE "RuneSurface": ITEM, mod surface {
        state: |_| Mount::<Surface>::create();
        props {
            NAME "name": Ty::String;
            DARK "dark": Ty::Bool;
            SHOWN "shown": Ty::Bool, flag::READONLY;
            WANTS_KEYS "wantsKeys": Ty::Bool, flag::READONLY;
        }
    }
}

pub(super) struct Surface {
    is_dark: bool,
}

impl View for Surface {
    const HOSTS: bool = true;
    const THEME: Option<Slot> = Some(surface::DARK);

    fn new(o: &Obj) -> Self {
        Self { is_dark: o.flag(surface::DARK) }
    }

    fn changed(&mut self, o: &Obj, _: Slot) {
        self.is_dark = o.flag(surface::DARK);
    }

    fn dark(&self) -> bool {
        self.is_dark
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        unreachable!("the app draws it")
    }
}

/// What a Rune app opens, by name, and the items that show it. It outlives the engines, so a reload keeps the app.
pub struct Surfaces {
    guests: RefCell<Guests>,
    homes: RefCell<HashMap<String, Home>>,
    waker: Arc<Mutex<Option<dux_scene::Waker>>>,
}

#[derive(Default)]
struct Home {
    item: Option<WeakObj>,
    waiting: Option<Guest>,
}

impl Surfaces {
    pub fn of<S: 'static>(app: App<S>) -> Rc<Self> {
        let waker = Arc::<Mutex<Option<dux_scene::Waker>>>::default();
        let current = waker.clone();
        let wake = move || {
            let wake = current.lock().unwrap().clone();
            if let Some(wake) = wake {
                wake();
            }
        };
        let guests = RefCell::new(Guests::of(app, Arc::new(wake)));
        Rc::new(Self { guests, homes: RefCell::default(), waker })
    }

    pub fn register(self: &Rc<Self>, engine: &Engine, module: &str) {
        engine.register(module, &[], &[("RuneSurface", &SURFACE)]);
        self.waker.lock().unwrap().replace(engine.waker());
        engine.provided_or(Hosted::default).0.borrow_mut().push(self.clone());
        engine.on_poll(poll);
    }

    fn poll(&self) {
        let arrived = self.guests.borrow_mut().arrived();
        for (name, guest) in arrived {
            self.settle(name, guest);
        }
        let items: Vec<_> = self.homes.borrow().values().filter_map(|home| home.item.as_ref()?.upgrade()).collect();
        for item in items {
            Mount::<Surface>::of(&item).hear(&item);
        }
    }

    fn settle(&self, name: &str, guest: Guest) {
        let item = self.homes.borrow().get(name).and_then(|home| home.item.as_ref()?.upgrade());
        match item.filter(|o| !o.is_ending()) {
            Some(item) => Mount::<Surface>::of(&item).welcome(&item, guest),
            None => self.homes.borrow_mut().entry(name.to_owned()).or_default().waiting = Some(guest),
        }
    }

    fn move_in(&self, o: &Obj) {
        let waiting = {
            let mut homes = self.homes.borrow_mut();
            let home = homes.entry(o.string(surface::NAME).to_string()).or_default();
            home.item = Some(o.downgrade());
            home.waiting.take()
        };
        if let Some(guest) = waiting {
            Mount::<Surface>::of(o).welcome(o, guest);
        }
    }
}

#[derive(Default)]
struct Hosted(RefCell<Vec<Rc<Surfaces>>>);

fn hosted(engine: &Engine) -> Vec<Rc<Surfaces>> {
    engine.provided::<Hosted>().map(|all| all.0.borrow().clone()).unwrap_or_default()
}

fn poll(engine: &Engine) {
    hosted(engine).iter().for_each(|surfaces| surfaces.poll());
}

pub(super) fn begin(o: &Obj) {
    if o.is_class(&SURFACE) {
        hosted(o.engine()).iter().for_each(|surfaces| surfaces.move_in(o));
    }
}

pub(super) fn tell(o: &Obj) {
    if o.is_class(&SURFACE) {
        Mount::<Surface>::of(o).tell(o);
    }
}

/// The next generation's item goes on with what this one showed.
pub(super) fn leave<S>(o: &Obj, tree: Option<Tree<S>>) {
    let Some(guest) = tree.and_then(Tree::into_guest) else { return };
    let name = o.string(surface::NAME);
    if let Some(surfaces) = hosted(o.engine()).iter().find(|s| s.homes.borrow().contains_key(&*name)) {
        surfaces.settle(&name, guest);
    }
}

impl Mount<Surface> {
    fn welcome(&self, o: &Obj, guest: Guest) {
        Self::guard(o, || {
            let mut tree = Tree::hosting(Self::resources(o), guest, Surface::new(o), Self::waker(o));
            Self::appearance(&mut tree);
            self.tree.replace(Some(tree));
            self.catch_up(o);
        });
    }

    fn hear(&self, o: &Obj) {
        let has_news = self.tree.borrow().as_ref().and_then(Tree::guest).is_some_and(Guest::has_news);
        if has_news {
            Self::guard(o, || self.catch_up(o));
        }
    }

    fn catch_up(&self, o: &Obj) {
        let screen = screens::current(o.engine(), scene::of(o).as_ref());
        self.with_tree(o, |tree| {
            if let (Some(guest), Some(screen)) = (tree.guest_mut(), screen) {
                guest.set_display(Size::new(screen.geometry.w, screen.geometry.h));
            }
            tree.catch_up(Instant::now())
        });
        self.tell(o);
        self.schedule(o);
    }

    fn tell(&self, o: &Obj) {
        let Some(showing) = self.tree.borrow().as_ref().and_then(Tree::guest).map(Guest::showing) else { return };
        if showing.is_closed {
            self.stop(o);
            self.tree.take();
            self.paint.take();
            item::update(o);
        }
        self.ask(o, showing.size);
        o.set(surface::WANTS_KEYS, showing.wants_keys);
        o.set(surface::SHOWN, showing.is_shown);
    }
}
