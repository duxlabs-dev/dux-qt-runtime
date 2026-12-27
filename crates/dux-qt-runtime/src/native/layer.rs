use std::collections::BTreeMap;
use std::time::Instant;

use dux_engine::{Engine, Error};
use dux_scene::{AccessTree, Frame, InputEvent, Platform, Window, WindowEvent, WindowHandler, WindowRole, WindowSpec};
use dux_shell::HostedWindow;

use super::*;

pub(crate) type Factory = Box<dyn Fn(&Engine, Option<&Screen>) -> Result<Option<Layer>, Vec<Error>>>;

pub struct Layer {
    root: Obj,
    spec: Option<LayerSpec>,
    closed: fn(&Obj),
    title: String,
    app_id: String,
    size: Size,
}

impl Layer {
    pub fn new<S: View>(root: Obj, spec: LayerSpec, size: Size) -> Result<Self, Vec<Error>> {
        let mut layer = Self::toplevel::<S>(root, &spec.namespace, &spec.namespace, size)?;
        layer.spec = Some(spec);
        Ok(layer)
    }

    /// Changes the layer of a shown root in place. False without one.
    pub fn reshape(root: &Obj, spec: LayerSpec, size: Size) -> bool {
        let Some(open) = root.engine().provided::<Open>() else { return false };
        let Some(surface) = open.0.borrow().get(&root.id()).and_then(std::rc::Weak::upgrade) else { return false };
        let shape = (Some(spec), size);
        if surface.shape.borrow().0.is_none() {
            return false;
        }
        if *surface.shape.borrow() == shape {
            return true;
        }
        surface.window.set_layer(shape.0.as_ref().unwrap());
        surface.window.set_size(size);
        surface.shape.replace(shape);
        true
    }

    pub(crate) fn toplevel<S: View>(root: Obj, app_id: &str, title: &str, size: Size) -> Result<Self, Vec<Error>> {
        root.mark_complete();
        if root.is_ending() || root.state::<Mount<S>>().is_none_or(|m| m.failed.get()) {
            root.destroy();
            return Err(vec![Error::new(format!("{title} needs a live native view"))]);
        }
        Ok(Self {
            root,
            closed: |o| Mount::<S>::guard(o, || S::window_closed(o)),
            spec: None,
            size,
            app_id: app_id.to_owned(),
            title: title.to_owned(),
        })
    }
}

#[derive(Default)]
pub(crate) struct Layers(BTreeMap<Option<u64>, Vec<Panel>>);

struct Panel {
    index: usize,
    layer: Layer,
    hosted: Rc<HostedWindow>,
    surface: Rc<Surface>,
}

#[derive(Default)]
struct Open(RefCell<BTreeMap<u64, std::rc::Weak<Surface>>>);

struct Surface {
    shape: RefCell<(Option<LayerSpec>, Size)>,
    window: Rc<dyn Window>,
    handler: Rc<Handler>,
}

#[derive(Default)]
struct Handler {
    target: RefCell<Option<Target>>,
    keyboard: Cell<bool>,
    shown: Cell<bool>,
    closed: Cell<bool>,
    listening: Cell<bool>,
}

#[derive(Clone)]
struct Target {
    hosted: std::rc::Weak<HostedWindow>,
    events: Rc<dyn WindowHandler>,
    root: dux_engine::WeakObj,
    closed: fn(&Obj),
}

impl Layers {
    pub(crate) fn prepare(app: &crate::App, engine: &Engine, old: Option<&Self>) -> Result<Self, Vec<Error>> {
        let mut layers = Self::default();
        if app.layers.is_empty() {
            return Ok(layers);
        }
        let platform = host::platform(engine).expect("layer requires a host");
        let screens = platform.screens();
        for screen in std::iter::once(None).chain(screens.iter().map(Some)) {
            let id = screen.map(|s| s.id);
            let previous = old.and_then(|layers| layers.0.get(&id));
            let panels = Self::open(app, engine, &*platform, screen, previous.map_or(&[][..], Vec::as_slice))?;
            layers.0.insert(id, panels);
        }
        Ok(layers)
    }

    fn open(
        app: &crate::App,
        engine: &Engine,
        platform: &dyn Platform,
        screen: Option<&Screen>,
        old: &[Panel],
    ) -> Result<Vec<Panel>, Vec<Error>> {
        let mut panels = Vec::new();
        for (index, make) in app.layers.iter().enumerate() {
            let Some(layer) = make(engine, screen)? else { continue };
            let previous = old.iter().find(|p| p.index == index);
            panels.push(Panel::open(platform, screen.map(|s| s.id), index, layer, previous)?);
        }
        Ok(panels)
    }

    pub(crate) fn roots<'a>(&'a self, old: Option<&'a Self>) -> impl Iterator<Item = (&'a Obj, Option<&'a Obj>)> {
        self.0.iter().flat_map(move |(screen, panels)| {
            let previous = old.and_then(|old| old.0.get(screen));
            panels.iter().map(move |panel| {
                let prior =
                    previous.and_then(|list| list.iter().find(|p| p.index == panel.index && !p.layer.root.is_ending()));
                (&panel.layer.root, prior.map(|p| &p.layer.root))
            })
        })
    }

    pub(crate) fn show(&self) {
        for panel in self.0.values().flatten() {
            panel.show();
        }
    }

    pub(crate) fn screens_changed(&mut self, app: &crate::App, engine: &Engine) {
        if app.layers.is_empty() {
            return;
        }
        let platform = host::platform(engine).expect("layer requires a host");
        self.sync(app, engine, &*platform, &platform.screens());
    }

    pub(super) fn sync(&mut self, app: &crate::App, engine: &Engine, platform: &dyn Platform, screens: &[Screen]) {
        self.0.retain(|id, _| id.is_none_or(|id| screens.iter().any(|s| s.id == id)));
        for screen in screens {
            let std::collections::btree_map::Entry::Vacant(slot) = self.0.entry(Some(screen.id)) else { continue };
            match Self::open(app, engine, platform, Some(screen), &[]) {
                Ok(panels) => slot.insert(panels).iter().for_each(Panel::show),
                Err(errors) => errors.iter().for_each(|e| engine.warn(e)),
            }
        }
    }
}

impl Panel {
    fn open(
        platform: &dyn Platform,
        screen: Option<u64>,
        index: usize,
        layer: Layer,
        old: Option<&Self>,
    ) -> Result<Self, Vec<Error>> {
        let surface = match old.filter(|p| {
            !p.surface.handler.closed.get()
                && *p.surface.shape.borrow() == (layer.spec.clone(), layer.size)
                && p.layer.app_id == layer.app_id
        }) {
            Some(panel) => panel.surface.clone(),
            None => Surface::open(platform, screen, &layer).map_err(|why| {
                layer.root.destroy();
                vec![Error::new(format!("{}: {why}", layer.title))]
            })?,
        };
        let hosted = Rc::new(HostedWindow::new(layer.root.engine(), screen));
        let content = hosted.scene().content();
        layer.root.set_parent(Some(content));
        item::set_parent_item(&layer.root, Some(content));
        Ok(Self { index, layer, hosted, surface })
    }

    fn show(&self) {
        let Surface { window, handler, .. } = &*self.surface;
        let target = Target {
            hosted: Rc::downgrade(&self.hosted),
            events: self.hosted.handler(),
            root: self.layer.root.downgrade(),
            closed: self.layer.closed,
        };
        handler.target.replace(Some(target));
        let surface = Rc::downgrade(&self.surface);
        let open = self.layer.root.engine().provided_or(Open::default);
        open.0.borrow_mut().insert(self.layer.root.id(), surface.clone());
        self.hosted.on_close_requested(move || {
            if let Some(surface) = surface.upgrade() {
                surface.window.close();
                surface.handler.event(WindowEvent::Closed);
            }
        });
        window.set_title(&self.layer.title);
        item::set_size(&self.layer.root, window.size().w, window.size().h);
        self.hosted.show(window.clone());
        for (is_on, event) in
            [(&handler.shown, WindowEvent::Shown), (&handler.keyboard, WindowEvent::ActiveChanged(true))]
        {
            if is_on.get() {
                handler.event(event);
            }
        }
        self.hosted.scene().shown();
        if handler.listening.get() {
            window.set_accessibility(dux_quick::access::ask(self.hosted.scene()));
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let target = &self.surface.handler.target;
        let is_shown = target.borrow().as_ref().is_some_and(|t| t.hosted.ptr_eq(&Rc::downgrade(&self.hosted)));
        if is_shown {
            target.take();
        }
        if let Some(open) = self.layer.root.engine().provided::<Open>() {
            open.0.borrow_mut().remove(&self.layer.root.id());
        }
        self.hosted.end();
    }
}

impl Surface {
    fn open(platform: &dyn Platform, screen: Option<u64>, layer: &Layer) -> Result<Rc<Self>, String> {
        let role = layer.spec.clone().map_or(WindowRole::Toplevel { parent: None }, WindowRole::Layer);
        let spec = WindowSpec {
            title: layer.title.clone(),
            app_id: layer.app_id.clone(),
            screen,
            transparent: layer.spec.is_some(),
            decorations: layer.spec.is_none(),
            own_frame: false,
            ..WindowSpec::new(role, layer.size)
        };
        let handler = Rc::new(Handler::default());
        let window = platform.open(spec, handler.clone())?;
        Ok(Rc::new(Self { shape: RefCell::new((layer.spec.clone(), layer.size)), window, handler }))
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.handler.target.take();
        self.window.close();
    }
}

impl Handler {
    fn events(&self) -> Option<Rc<dyn WindowHandler>> {
        self.target.borrow().as_ref().map(|t| t.events.clone())
    }

    fn close(&self) {
        self.closed.set(true);
        let Some(target) = self.target.take() else { return };
        if let Some(root) = target.root.upgrade() {
            (target.closed)(&root);
        }
        target.events.event(WindowEvent::Closed);
        if let Some(hosted) = target.hosted.upgrade() {
            hosted.end();
        }
    }
}

impl WindowHandler for Handler {
    fn can_prepare_frame(&self) -> bool {
        self.events().is_some_and(|to| to.can_prepare_frame())
    }

    fn frame(&self, now: Instant) -> Option<Frame> {
        self.events()?.frame(now)
    }

    fn input(&self, event: InputEvent) -> bool {
        self.events().is_some_and(|to| to.input(event))
    }

    fn drop_action(&self) -> u32 {
        self.events().map_or(0, |to| to.drop_action())
    }

    fn event(&self, event: WindowEvent) {
        match event {
            WindowEvent::Closed => return self.close(),
            WindowEvent::Shown => self.shown.set(true),
            WindowEvent::Hidden => self.shown.set(false),
            WindowEvent::ActiveChanged(on) => self.keyboard.set(on),
            _ => {}
        }
        let Some(target) = self.target.borrow().clone() else { return };
        if let (WindowEvent::Resized(size), Some(root)) = (&event, target.root.upgrade()) {
            item::set_size(&root, size.w, size.h);
        }
        target.events.event(event);
    }

    fn accessibility(&self) -> Option<Rc<AccessTree>> {
        self.listening.set(true);
        self.events()?.accessibility()
    }

    fn accessibility_stopped(&self) {
        self.listening.set(false);
        if let Some(to) = self.events() {
            to.accessibility_stopped();
        }
    }
}
