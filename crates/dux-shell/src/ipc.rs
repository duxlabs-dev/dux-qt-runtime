// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{
    Ty, WeakObj,
    coerce::type_name,
    types::{MethodInfo, PropTy},
};
use dux_services::ipc::{
    IpcRegistry, IpcType, IpcValue, MAX_ARGUMENTS, WireFunction, WireProperty, WireSignal, WireTarget,
};

type Forward = dyn Fn(&str, &str, &IpcValue);
/// Install with Engine::provide before creating the root.
pub struct IpcSignalHandler(pub Rc<Forward>);

/// The registered ones with their targets, the oldest first: it is the one that is used.
#[derive(Default)]
struct Handlers(RefCell<Vec<(Rc<str>, WeakObj)>>, RefCell<Vec<Remote>>);
thread_local! {
    /// The targets handlers of this process have had. A remote one answers to none of them, also while no handler has it.
    static OWN: RefCell<std::collections::HashSet<Rc<str>>> = RefCell::default();
}
type Ask = dyn Fn(&str, &str, Vec<String>);
/// Targets that are in another process and called through this one, as a shell does for its workers. Nobody waits for
/// them, so they return nothing.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Remote {
    /// The object that lists it, by its number.
    owner: u64,
    target: WireTarget,
    ask: Rc<Ask>,
}
/// Replaces what the owner listed before. A name goes to the first to take it, and to the next once that one is gone.
#[cfg(target_os = "linux")]
pub fn set_remote(o: &Obj, mut targets: Vec<WireTarget>, ask: Rc<Ask>) {
    let handlers = o.engine().provided_or(Handlers::default);
    let (owner, mut all) = (o.id(), handlers.1.borrow_mut());
    // What it still has keeps its place.
    all.retain_mut(|r| {
        let mut is_listed = r.owner != owner;
        if !is_listed && let Some(at) = targets.iter().position(|t| t.name == r.target.name) {
            (r.target, r.ask, is_listed) = (targets.remove(at), ask.clone(), true);
        }
        is_listed
    });
    all.extend(targets.into_iter().map(|target| Remote { owner, target, ask: ask.clone() }));
}
#[cfg(target_os = "linux")]
pub fn remove_remote(o: &Obj) {
    keep_remote(o, |_| false)
}
/// Of what the owner listed, only the names that `keep` is true for.
#[cfg(target_os = "linux")]
pub fn keep_remote(o: &Obj, keep: impl Fn(&str) -> bool) {
    if let Some(handlers) = o.engine().provided::<Handlers>() {
        handlers.1.borrow_mut().retain(|r| r.owner != o.id() || keep(&r.target.name));
    }
}
fn is_own(name: &str) -> bool {
    OWN.with_borrow(|own| own.contains(name))
}
pub fn ipc_registry(e: &Engine) -> impl IpcRegistry {
    Registry(e.provided_or(Handlers::default))
}
struct Registry(Rc<Handlers>);
impl Handlers {
    fn find(&self, name: &str) -> Option<Obj> {
        self.0.borrow().iter().filter(|(t, _)| **t == *name).find_map(|(_, o)| o.upgrade())
    }
    fn remote<T>(&self, name: &str, found: impl FnOnce(&Remote) -> T) -> Option<T> {
        if is_own(name) {
            return None;
        }
        self.1.borrow().iter().find(|r| r.target.name == name).map(found)
    }
    fn own_targets(&self) -> Vec<WireTarget> {
        let handlers: Vec<_> = self.0.borrow().iter().filter_map(|(_, o)| o.upgrade()).collect();
        let mut targets = handlers.iter().map(metadata).collect::<Vec<_>>();
        targets.sort_by(|a, b| a.name.cmp(&b.name));
        targets.dedup_by(|a, b| a.name == b.name);
        targets
    }
}
impl IpcRegistry for Registry {
    fn targets(&self) -> Vec<WireTarget> {
        let mut targets = self.0.own_targets();
        let remote = self.0.1.borrow();
        targets.extend(remote.iter().map(|r| &r.target).filter(|t| !is_own(&t.name)).cloned());
        targets.sort_by(|a, b| a.name.cmp(&b.name));
        targets.dedup_by(|a, b| a.name == b.name);
        targets
    }
    // Queries and calls name one target. Only "show" needs the full catalogue.
    fn target(&self, name: &str) -> Option<WireTarget> {
        self.0.find(name).as_ref().map(metadata).or_else(|| self.0.remote(name, |remote| remote.target.clone()))
    }
    fn call(&mut self, target: &str, function: &str, arguments: Vec<IpcValue>) -> IpcValue {
        let Some(o) = self.0.find(target) else {
            if let Some(ask) = self.0.remote(target, |remote| remote.ask.clone()) {
                // Qt's text of a number has fewer digits than it.
                let text = |v: &IpcValue| if let IpcValue::Real(n) = v { n.to_string() } else { v.to_string() };
                ask(target, function, arguments.iter().map(text).collect())
            }
            return IpcValue::Void;
        };
        let Some(f) = metadata(&o).functions.into_iter().find(|f| f.name == function) else { return IpcValue::Void };
        let args = arguments.into_iter().map(input).collect::<Vec<_>>();
        match o.engine().invoke(&o, function, &args) {
            Some(Ok(v)) => output(&f.return_type, &v),
            Some(Err(e)) => {
                o.engine().warn(&e);
                IpcValue::Void
            }
            None => IpcValue::Void,
        }
    }
    fn read_property(&mut self, target: &str, name: &str) -> IpcValue {
        let Some(o) = self.0.find(target) else { return IpcValue::Void };
        let Some(p) = metadata(&o).properties.into_iter().find(|p| p.name == name) else { return IpcValue::Void };
        output(&p.type_name, &o.get_named(name).unwrap_or_default())
    }
}
/// The targets of this process, for the shell that answers for it.
#[cfg(target_os = "linux")]
pub fn own_targets(e: &Engine) -> Vec<WireTarget> {
    e.provided_or(Handlers::default).own_targets()
}
/// Calls a function of a target of this process with its arguments as text. False if there is no such function or they
/// don't fit it.
#[cfg(target_os = "linux")]
pub fn call_with_text(e: &Engine, target: &str, function: &str, arguments: &[String]) -> bool {
    let handlers = e.provided_or(Handlers::default);
    let found = handlers.find(target).as_ref().map(metadata);
    let Some(f) = found.and_then(|t| t.functions.into_iter().find(|f| f.name == function)) else { return false };
    if f.arguments.len() != arguments.len() {
        return false;
    }
    let parse = |((_, kind), text): (&(String, String), &String)| IpcType::from_name(kind)?.parse(text);
    let Some(arguments) = f.arguments.iter().zip(arguments).map(parse).collect() else { return false };
    Registry(handlers).call(target, function, arguments);
    true
}
fn input(v: IpcValue) -> Value {
    match v {
        IpcValue::Void => Value::Undefined,
        IpcValue::String(s) => s.into(),
        IpcValue::Bool(b) => b.into(),
        IpcValue::Int(i) => i.into(),
        IpcValue::Real(n) => n.into(),
        IpcValue::Color(c) => dux_scene::Color::from_u8(c.r, c.g, c.b, c.a).into(),
    }
}
fn output(t: &str, v: &Value) -> IpcValue {
    match t {
        "string" => IpcValue::String(v.text().to_string()),
        "int" => IpcValue::Int(v.number() as i32),
        "real" => IpcValue::Real(v.number()),
        "bool" => IpcValue::Bool(v.truthy()),
        "color" => {
            let c = v.as_color().unwrap_or(dux_scene::Color::TRANSPARENT);
            let [r, g, b, a] = [c.r, c.g, c.b, c.a].map(|f| (f * 255.).round() as u8);
            IpcValue::Color(dux_services::qt::color::Color { r, g, b, a })
        }
        _ => IpcValue::Void,
    }
}
fn name(t: PropTy) -> Option<String> {
    let PropTy::Native(ty) = t else { return None };
    Some(
        match ty {
            Ty::String => "string",
            Ty::Bool => "bool",
            Ty::Int => "int",
            Ty::Real => "real",
            Ty::Color => "color",
            _ => return None,
        }
        .into(),
    )
}
fn wire_type(t: &str) -> Option<String> {
    IpcType::from_name(match t {
        "double" | "float" => "real",
        _ => t,
    })
    .map(|t| t.name().to_owned())
}
fn metadata(o: &Obj) -> WireTarget {
    members(o, |_| {})
}
/// What of `o` can be used from outside. The rest is reported.
fn members(o: &Obj, report: impl Fn(String)) -> WireTarget {
    let ty = o.ty();
    let functions = ty
        .methods
        .iter()
        .filter_map(|m| {
            let MethodInfo::Qml { name, func, doc } = *m else { return None };
            let f = ty.docs[doc as usize].unit().outline(func)?;
            let wrong = |e: String| report(format!("Error parsing function \"{name}\": {e}"));
            if f.params.len() > MAX_ARGUMENTS {
                wrong(format!("Due to technical limitations, IPC functions can only have {MAX_ARGUMENTS} arguments."));
                return None;
            }
            let mut arguments = Vec::new();
            for (i, p) in f.params.iter().enumerate() {
                let t = p.ty.as_ref().map_or("var", |t| t.name);
                let Some(wire) = wire_type(t).filter(|_| t != "void") else {
                    let (n, t) = (i + 1, qt_type(t));
                    wrong(format!("Type of argument {n} ({}: {t}) cannot be used across IPC.", p.name));
                    return None;
                };
                arguments.push((p.name.to_string(), wire));
            }
            let returns = f.returns.as_ref().map_or("void", |r| r.name);
            let Some(return_type) = wire_type(if returns == "var" { "void" } else { returns }) else {
                wrong(format!("Return type ({}) cannot be used across IPC.", qt_type(returns)));
                return None;
            };
            Some(WireFunction { name: name.to_string(), return_type, arguments })
        })
        .collect();
    let signals = ty
        .signals
        .iter()
        .filter_map(|s| {
            let wrong = |e: String| report(format!("Error parsing signal \"{}\": {e}", s.name));
            let (argument, argument_type) = match s.params.as_slice() {
                [] => (String::new(), String::new()),
                [(n, t)] => {
                    let t = t.unwrap_or(PropTy::Native(Ty::Var));
                    let Some(wire) = name(t) else {
                        wrong(format!(
                            "Type of argument ({n}: {}) cannot be used across IPC.",
                            type_name(o.engine(), &t)
                        ));
                        return None;
                    };
                    (n.to_string(), wire)
                }
                _ => {
                    wrong("Due to technical limitations, IPC signals can have at most one argument.".into());
                    return None;
                }
            };
            Some(WireSignal { name: s.name.to_string(), argument, argument_type })
        })
        .collect();
    let properties = ty
        .declared()
        .filter_map(|s| {
            let p = &ty.props[s];
            let Some(type_name) = name(p.ty) else {
                let t = type_name(o.engine(), &p.ty);
                report(format!("Error parsing property \"{}\": Type {t} cannot be used across IPC.", p.name));
                return None;
            };
            Some(WireProperty { name: p.name.to_string(), type_name })
        })
        .collect();
    WireTarget { name: o.string(handler::TARGET).to_string(), functions, properties, signals }
}
/// What Qt calls the type written `t`.
fn qt_type(t: &str) -> String {
    match t {
        "var" | "variant" => "QVariant".into(),
        "url" => "QUrl".into(),
        "date" => "QDateTime".into(),
        "point" => "QPointF".into(),
        "size" => "QSizeF".into(),
        "rect" => "QRectF".into(),
        "QtObject" => "QObject*".into(),
        _ => format!("{t}*"),
    }
}
pub fn register(e: &Engine) {
    e.register("Quickshell.Io", &[], &[("IpcHandler", &HANDLER)])
}
class! {
    HANDLER "IpcHandler", mod handler {
        qt: "qs::io::ipc::IpcHandler";
        state: |_| Rc::new(Handler::default());
        props {
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            TARGET "target": Ty::String;
        }
    }
}
#[derive(Default)]
struct Handler {
    /// Members that can't be used have been reported.
    is_read: Cell<bool>,
}
impl Native for Handler {
    fn complete(&self, o: &Obj) {
        reload::after(o, read);
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if self.is_read.get() && matches!(s, handler::ENABLED | handler::TARGET) {
            update(o);
        }
    }
    fn destroyed(&self, o: &Obj) {
        withdraw(o);
    }
}
fn read(o: &Obj) {
    let is_enabled = |o: &Obj| o.flag(handler::ENABLED);
    for s in members(o, |e| o.warn(&e)).signals {
        let Some(id) = o.ty().signal_named(&s.name) else { continue };
        o.on(id, move |o, a| {
            if is_enabled(o)
                && !o.string(handler::TARGET).is_empty()
                && let Some(f) = o.engine().provided::<IpcSignalHandler>()
            {
                (f.0)(&o.string(handler::TARGET), &s.name, &output(&s.argument_type, &arg(a, 0)))
            }
        });
    }
    if let Some(h) = o.state::<Handler>() {
        h.is_read.set(true);
    }
    update(o);
    if is_enabled(o) && o.string(handler::TARGET).is_empty() {
        o.warn("This IPC handler is enabled but no target is set. This means it is effectively inoperable.");
    }
}
fn withdraw(o: &Obj) {
    let handlers = o.engine().provided_or(Handlers::default);
    let count = handlers.0.borrow().len();
    handlers.0.borrow_mut().retain(|(_, w)| w.upgrade().is_some_and(|h| h != *o));
    if handlers.0.borrow().len() != count {
        crate::sandbox::worker::targets_changed(o.engine())
    }
}
/// Registers `o` anew, as the last one of its target.
fn update(o: &Obj) {
    withdraw(o);
    let target = o.string(handler::TARGET);
    if !o.flag(handler::ENABLED) || target.is_empty() {
        return;
    }
    let handlers = o.engine().provided_or(Handlers::default);
    let is_second = handlers.find(&target).is_some();
    handlers.0.borrow_mut().push((target.as_ref().into(), o.downgrade()));
    OWN.with_borrow_mut(|own| own.insert(target.as_ref().into()));
    crate::sandbox::worker::targets_changed(o.engine());
    if is_second {
        o.warn(&format!(
            "Handler was registered but will not be used because another handler is registered for target {target}"
        ));
    }
}
