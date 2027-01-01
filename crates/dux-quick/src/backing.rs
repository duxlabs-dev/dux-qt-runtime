//! What `Window.window` gives in a window that isn't a `Window`, such as Quickshell's: the desktop's window behind it,
//! with the properties, methods and signals of a `Window`. Made when something asks for it.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use dux_engine::{Atom, Ends, Error, Native, Obj, ObjList, Slot, Value, class};
use dux_scene::{Frame, Size, WindowState};

use crate::item;
use crate::scene::{Scene, SceneChange, WeakScene};
use crate::window::{FRAMELESS, LARGEST};

class! {
    pub BACKING "ProxiedWindow": dux_engine::builtin::QT_OBJECT, mod backing {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Backing::default());
        props {
            TITLE "title": Ty::String, flag::COMPUTED;
            MODALITY "modality": Ty::Enum("WindowModality"), flag::READONLY;
            FLAGS "flags": Ty::Enum("WindowType"), flag::COMPUTED;
            X "x": Ty::Int, flag::READONLY | flag::COMPUTED;
            Y "y": Ty::Int, flag::READONLY | flag::COMPUTED;
            WIDTH "width": Ty::Int, flag::COMPUTED;
            HEIGHT "height": Ty::Int, flag::COMPUTED;
            MINIMUM_WIDTH "minimumWidth": Ty::Int, flag::READONLY | flag::COMPUTED;
            MINIMUM_HEIGHT "minimumHeight": Ty::Int, flag::READONLY | flag::COMPUTED;
            MAXIMUM_WIDTH "maximumWidth": Ty::Int, flag::READONLY | flag::COMPUTED;
            MAXIMUM_HEIGHT "maximumHeight": Ty::Int, flag::READONLY | flag::COMPUTED;
            VISIBLE "visible": Ty::Bool, flag::COMPUTED;
            ACTIVE "active": Ty::Bool, flag::READONLY | flag::COMPUTED;
            VISIBILITY "visibility": Ty::Enum("Visibility"), flag::COMPUTED;
            OPACITY "opacity": Ty::Real, flag::READONLY => Def::Num(1.0);
            TRANSIENT_PARENT "transientParent": Ty::Object("Window"), flag::READONLY | flag::COMPUTED;
            DATA "data": Ty::List(""), flag::READONLY | flag::COMPUTED;
            COLOR "color": Ty::Color, flag::COMPUTED;
            CONTENT_ITEM "contentItem": Ty::Object("Item"), flag::READONLY | flag::COMPUTED;
            ACTIVE_FOCUS_ITEM "activeFocusItem": Ty::Object("Item"), flag::READONLY | flag::COMPUTED;
            DEVICE_PIXEL_RATIO "devicePixelRatio": Ty::Real, flag::READONLY | flag::COMPUTED;
        }
        signals {
            FRAME_SWAPPED "frameSwapped";
            SCENE_GRAPH_INITIALIZED "sceneGraphInitialized";
            SCENE_GRAPH_INVALIDATED "sceneGraphInvalidated";
            SCENE_GRAPH_ABOUT_TO_STOP "sceneGraphAboutToStop";
            BEFORE_SYNCHRONIZING "beforeSynchronizing";
            AFTER_SYNCHRONIZING "afterSynchronizing";
            BEFORE_RENDERING "beforeRendering";
            AFTER_RENDERING "afterRendering";
            AFTER_ANIMATING "afterAnimating";
        }
        methods {
            "requestActivate" => |o, _| native(o, |w| w.activate());
            "raise" => |o, _| native(o, |w| w.activate());
            "lower" => |_, _| Ok(Value::Undefined);
            "alert" => |_, _| Ok(Value::Undefined);
            "show" => |o, _| show(o, true);
            "hide" => |o, _| show(o, false);
            "setVisible" => |o, a| show(o, a.first().is_some_and(Value::truthy));
            "showMinimized" => |o, _| native(o, |w| w.set_state(WindowState::Minimized));
            "showMaximized" => |o, _| native(o, |w| w.set_state(WindowState::Maximized));
            "showFullScreen" => |o, _| native(o, |w| w.set_state(WindowState::Fullscreen));
            "showNormal" => |o, _| native(o, |w| w.set_state(WindowState::Normal));
            "close" => |o, _| {
                if let Some(s) = scene(o) {
                    s.client().close_requested();
                }
                Ok(Value::Bool(true))
            };
            "startSystemMove" => |o, _| native(o, |w| w.start_move()).map(|_| Value::Bool(true));
            "startSystemResize" => |o, a| {
                let edges = a.first().map_or(0.0, Value::number) as u32;
                native(o, |w| w.start_resize(edges)).map(|_| Value::Bool(true))
            };
            "requestUpdate" => redraw;
            "update" => redraw;
            "releaseResources" => |_, _| Ok(Value::Undefined);
        }
        enums {
            "Visibility" {
                Hidden = 0, AutomaticVisibility = 1, Windowed = 2, Minimized = 3, Maximized = 4, FullScreen = 5
            }
        }
    }
}

#[derive(Default)]
struct Backing {
    scene: OnceCell<WeakScene>,
    /// `Qt.Window`, until code asks for more.
    flags: Cell<Option<u32>>,
    /// The size those who listen know.
    told: Cell<Size>,
}

fn scene(o: &Obj) -> Option<Scene> {
    o.state::<Backing>()?.scene.get()?.upgrade()
}

fn owner(o: &Obj) -> Option<Obj> {
    scene(o)?.owner().filter(|w| !w.is_destroyed())
}

fn native(o: &Obj, f: impl FnOnce(&dyn dux_scene::Window)) -> Result<Value, Error> {
    if let Some(w) = scene(o).and_then(|s| s.client().window()) {
        f(&*w);
    }
    Ok(Value::Undefined)
}

/// The owner passes it on to the desktop.
fn write(o: &Obj, name: &str, value: Value) -> Result<(), Error> {
    let Some(w) = owner(o) else { return Ok(()) };
    let slot = w.ty().slot(Atom::new(name)).ok_or_else(|| Error::new(format!("{name} can't be set here")))?;
    w.write(slot, value)
}

fn show(o: &Obj, on: bool) -> Result<Value, Error> {
    write(o, "visible", Value::Bool(on))?;
    Ok(Value::Undefined)
}

/// Draws a frame even if nothing changed: those who ask wait for its signals.
fn redraw(o: &Obj, _: &[Value]) -> Result<Value, Error> {
    if let Some(s) = scene(o) {
        s.mark();
    }
    Ok(Value::Undefined)
}

/// The window object of a scene whose owner isn't a `Window`.
pub(crate) fn of(s: &Scene, owner: &Obj) -> Obj {
    if let Some(o) = s.0.backing.borrow().upgrade() {
        return o;
    }
    let o = Obj::of(s.engine(), &BACKING);
    let state = o.state::<Backing>().expect("the class makes its state");
    _ = state.scene.set(s.downgrade());
    state.told.set(s.size());
    *s.0.backing.borrow_mut() = o.downgrade();
    owner.own(o.clone());
    let me = o.downgrade();
    s.watch(move |s, c| {
        let Some(o) = me.upgrade() else { return };
        match c {
            SceneChange::Size => {
                let now = s.size();
                let Some(old) = o.state::<Backing>().map(|b| b.told.replace(now)) else { return };
                for (slot, changed) in [(backing::WIDTH, old.w != now.w), (backing::HEIGHT, old.h != now.h)] {
                    if changed {
                        o.announce(slot);
                    }
                }
            }
            SceneChange::Active => o.announce(backing::ACTIVE),
            SceneChange::Visibility => {
                decorate(&o);
                o.announce(backing::VISIBLE);
                o.announce(backing::VISIBILITY);
            }
            SceneChange::FocusItem => o.announce(backing::ACTIVE_FOCUS_ITEM),
            SceneChange::Scale => o.announce(backing::DEVICE_PIXEL_RATIO),
            SceneChange::Screen | SceneChange::Shown => {}
        }
    });
    o
}

/// The desktop's window may be newer than what was asked for.
fn decorate(o: &Obj) {
    if let Some(flags) = o.state::<Backing>().and_then(|b| b.flags.get()) {
        _ = native(o, |w| w.set_decorations(flags & FRAMELESS == 0));
    }
}

/// For an owner that has just opened the desktop's window.
pub fn opened(s: &Scene) {
    let o = s.0.backing.borrow().upgrade();
    o.iter().for_each(decorate);
}

/// A shell can prepare a picture early only if its backing window will not
/// report that picture as swapped before the platform has a target.
pub fn can_prepare_frame(s: &Scene) -> bool {
    s.0.backing.borrow().upgrade().is_none_or(|o| !o.is_listened(backing::FRAME_SWAPPED))
}

/// Tells who follows the frames, around the drawing of one.
pub(crate) fn frame(s: &Scene, draw: impl FnOnce() -> Option<Frame>) -> Option<Frame> {
    let Some(o) = s.0.backing.borrow().upgrade() else { return draw() };
    o.emit(backing::AFTER_ANIMATING, &[]);
    let frame = draw()?;
    for signal in [
        backing::BEFORE_SYNCHRONIZING,
        backing::AFTER_SYNCHRONIZING,
        backing::BEFORE_RENDERING,
        backing::AFTER_RENDERING,
    ] {
        o.emit(signal, &[]);
    }
    if o.is_listened(backing::FRAME_SWAPPED) {
        let me = o.downgrade();
        o.engine().later(move || {
            if let Some(o) = me.upgrade() {
                o.emit(backing::FRAME_SWAPPED, &[]);
            }
        });
    }
    Some(frame)
}

impl Native for Backing {
    fn ends(&self, slot: Slot) -> Option<&'static Ends> {
        (slot == backing::DATA).then_some(&Ends::Fixed)
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        let name = match slot {
            backing::FLAGS => {
                let flags = value.number() as u32;
                if self.flags.replace(Some(flags)) != Some(flags) {
                    decorate(o);
                    o.announce(slot);
                }
                return None;
            }
            backing::VISIBILITY => {
                let state = match value.number() as u32 {
                    0 => {
                        _ = show(o, false);
                        return None;
                    }
                    3 => WindowState::Minimized,
                    4 => WindowState::Maximized,
                    5 => WindowState::Fullscreen,
                    _ => WindowState::Normal,
                };
                _ = show(o, true);
                _ = native(o, |w| w.set_state(state));
                return None;
            }
            backing::TITLE => "title",
            backing::WIDTH => "width",
            backing::HEIGHT => "height",
            backing::VISIBLE => "visible",
            backing::COLOR => "color",
            _ => return Some(value),
        };
        if let Err(e) = write(o, name, value) {
            o.warn(&e.to_string());
        }
        None
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        let Some(s) = scene(o) else { return Value::Undefined };
        // The owner knows its size before it is shown.
        let own = |name: &str| owner(o).and_then(|w| w.get_named(name));
        let limit = |name: &str, wide: bool, or: f64| match own(name) {
            Some(Value::Size(l)) => Value::Number(if wide { l.w } else { l.h }),
            _ => Value::Number(or),
        };
        // An unset size is negative.
        let least = |wide| Value::Number(limit("minimumSize", wide, 0.0).number().max(0.0));
        match slot {
            backing::TITLE => own("title").unwrap_or_else(|| Value::from("")),
            backing::FLAGS => Value::Number(f64::from(self.flags.get().unwrap_or(1))),
            backing::X => Value::Number(s.origin().x),
            backing::Y => Value::Number(s.origin().y),
            backing::WIDTH => own("width").unwrap_or(Value::Number(s.size().w)),
            backing::HEIGHT => own("height").unwrap_or(Value::Number(s.size().h)),
            backing::MINIMUM_WIDTH => least(true),
            backing::MINIMUM_HEIGHT => least(false),
            backing::MAXIMUM_WIDTH => limit("maximumSize", true, LARGEST),
            backing::MAXIMUM_HEIGHT => limit("maximumSize", false, LARGEST),
            backing::VISIBLE => Value::Bool(s.is_visible()),
            backing::ACTIVE => Value::Bool(s.is_active()),
            backing::VISIBILITY => Value::Number(f64::from(s.visibility())),
            // The backing window of the owner's `parentWindow`.
            backing::TRANSIENT_PARENT => Value::object(
                own("parentWindow")
                    .and_then(|p| p.as_object())
                    .and_then(|p| crate::scene::owned_by(&p))
                    .and_then(|s| s.window_object()),
            ),
            backing::DATA => Value::List(ObjList::copied(o, slot, item::children(s.content()))),
            backing::COLOR => own("color").unwrap_or(Value::Undefined),
            backing::CONTENT_ITEM => Value::Object(s.content().clone()),
            backing::ACTIVE_FOCUS_ITEM => Value::object(s.focus_item()),
            backing::DEVICE_PIXEL_RATIO => Value::Number(s.scale()),
            _ => Value::Undefined,
        }
    }
}
