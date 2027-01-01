// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use crate::sandbox::worker::{self, Wanted};
use dux_services::desktop::DesktopEntry;
use std::sync::{Arc, Weak};
pub fn register(e: &Engine) {
    e.register("Quickshell", &[], &[("DesktopEntries", &ENTRIES), ("DesktopEntry", &ENTRY), ("DesktopAction", &ACTION)])
}
class! {
    ENTRIES "DesktopEntries", mod entries {
        qt: "DesktopEntries";
        kind: Kind::Singleton;
        state: |_| Rc::new(Entries::default());
        props {
            APPS "applications": Ty::Object("ObjectModel"), flag::READONLY | flag::COMPUTED;
        }
        methods {
            "byId" => |o, a| lookup(o, a, false);
            "heuristicLookup" => |o, a| lookup(o, a, true);
        }
    }
}
class! {
    ENTRY "DesktopEntry", mod entry {
        qt: "DesktopEntry";
        kind: Kind::Abstract("use DesktopEntries");
        props {
            ID "id": Ty::String, flag::CONSTANT;
            NAME "name": Ty::String;
            GENERIC "genericName": Ty::String;
            CLASS "startupClass": Ty::String;
            HIDDEN "noDisplay": Ty::Bool;
            COMMENT "comment": Ty::String;
            ICON "icon": Ty::String;
            EXEC "execString": Ty::String;
            COMMAND "command": Ty::Array;
            DIR "workingDirectory": Ty::String;
            TERMINAL "runInTerminal": Ty::Bool;
            CATEGORIES "categories": Ty::Array;
            KEYWORDS "keywords": Ty::Array;
            ACTIONS "actions": Ty::Array, flag::READONLY;
        }
        methods {
            "execute" => launch;
        }
    }
}
class! {
    ACTION "DesktopAction", mod action {
        qt: "DesktopAction";
        kind: Kind::Abstract("use DesktopEntry");
        props {
            ID "id": Ty::String, flag::CONSTANT;
            NAME "name": Ty::String;
            ICON "icon": Ty::String;
            EXEC "execString": Ty::String;
            COMMAND "command": Ty::Array;
        }
        methods {
            "execute" => execute;
        }
    }
}
fn launch(o: &Obj, _: &[Value]) -> Result<Value, Error> {
    // In a sandbox the application is not there to be started, but may be the shell's to start.
    let by_id = ["gtk-launch".into(), o.get(entry::ID)];
    if process::relayed(o, &values(o, &o.get(entry::COMMAND))).is_none() && process::relayed(o, &by_id).is_some() {
        return start(o, &by_id, "");
    }
    execute(o, &[])
}
fn execute(o: &Obj, _: &[Value]) -> Result<Value, Error> {
    let args = values(o, &o.get_named("command").unwrap());
    let dir = o.get_named("workingDirectory").map(|v| v.text().to_string()).unwrap_or_default();
    start(o, &args, &dir)
}
fn start(o: &Obj, args: &[Value], dir: &str) -> Result<Value, Error> {
    if let Some(command) = process::relayed(o, args) {
        worker::start_detached(o.engine(), Wanted { command, dir, clear: false, environment: Value::Undefined });
        return Ok(Value::Undefined);
    }
    let mut cmd = process::command(o, args, dir, false, Value::Undefined)?;
    process::detach(&mut cmd);
    process::let_go(cmd);
    Ok(Value::Undefined)
}
fn strings(a: &[String]) -> Vec<Value> {
    a.iter().map(Value::str).collect()
}
#[derive(Default)]
struct Entries {
    /// Filled when it is read, and kept up to date from then on.
    model: std::cell::OnceCell<Obj>,
    made: RefCell<std::collections::HashMap<String, (Weak<DesktopEntry>, Obj)>>,
}
impl Native for Entries {
    fn begin(&self, o: &Obj) {
        if let Some(d) = &config(o).desktop {
            follow(o.engine()).entries.replace(Some(o.downgrade()));
            // Starts reading them.
            drop(d.borrow());
        }
    }
    fn read(&self, o: &Obj, _: Slot) -> Value {
        if self.model.get().is_none() {
            let _ = self.model.set(services::child(o, &models::OBJECT));
            fill(o)
        }
        Value::object(self.model.get().cloned())
    }
}
/// Whoever needs to know of installed applications.
#[derive(Default)]
struct Followers {
    entries: RefCell<Option<dux_engine::WeakObj>>,
    /// The first events tell of what was there all along.
    seen: Cell<bool>,
}
fn follow(e: &Engine) -> Rc<Followers> {
    e.provided_or(|| {
        e.on_poll(poll);
        Followers::default()
    })
}
/// Has the icon index scan again when applications change: they usually bring their icons.
pub fn follow_for_icons(e: &Engine) {
    if e.provided::<ShellConfig>().is_some_and(|c| c.desktop.is_some()) {
        follow(e);
    }
}
fn poll(e: &Engine) {
    let Some(c) = e.provided::<ShellConfig>() else { return };
    let Some(d) = &c.desktop else { return };
    if d.borrow_mut().drain().count() == 0 {
        return;
    }
    let followers = follow(e);
    if followers.seen.replace(true)
        && let Some(i) = &c.icons
    {
        i.borrow_mut().applications_changed()
    }
    if let Some(o) = followers.entries.borrow().as_ref().and_then(|o| o.upgrade()) {
        e.later(move || {
            fill(&o);
            o.announce(entries::APPS)
        })
    }
}
/// As in the original, whoever asks first waits until all entries were read, and isn't told of them as a change.
fn settled(o: &Obj) -> Option<LazyEntries> {
    let d = config(o).desktop.clone()?;
    if !follow(o.engine()).seen.replace(true) {
        let mut d = d.borrow_mut();
        d.wait();
        d.drain().for_each(drop)
    }
    Some(d)
}
/// Brings the model up to date, or only the entries that were asked for if nothing read it.
fn fill(o: &Obj) {
    let (Some(d), Some(s)) = (settled(o), o.state::<Entries>()) else { return };
    let all = s.model.get();
    let wanted = |a: &DesktopEntry| all.is_some() || s.made.borrow().contains_key(&a.id);
    let apps = d.borrow().applications().filter(|a| wanted(a)).cloned().collect::<Vec<_>>();
    let list = apps.iter().map(|a| Value::from(get(o, a))).collect::<Vec<_>>();
    if let Some(m) = all {
        m.set(crate::models::object::VALUES, list)
    }
}
fn lookup(o: &Obj, a: &[Value], heuristic: bool) -> Result<Value, Error> {
    let id = arg(a, 0).text();
    let app = settled(o).and_then(|d| {
        let d = d.borrow();
        if heuristic { d.heuristic_lookup(&id) } else { d.by_id(&id) }.cloned()
    });
    Ok(Value::object(app.map(|a| get(o, &a))))
}
fn get(o: &Obj, a: &Arc<DesktopEntry>) -> Obj {
    use entry::*;
    let cache = &o.state::<Entries>().unwrap().made;
    // A scan publishes immutable entries. Looking up the same entry again must
    // preserve its action objects, including when a handler re-enters lookup.
    let source = Arc::downgrade(a);
    let existing = cache.borrow().get(&a.id).cloned();
    let v = if let Some((before, v)) = existing {
        if before.ptr_eq(&source) {
            return v;
        }
        v
    } else {
        services::child(o, &ENTRY)
    };
    cache.borrow_mut().insert(a.id.clone(), (source, v.clone()));
    for (s, t) in [
        (ID, &a.id),
        (NAME, &a.name),
        (GENERIC, &a.generic_name),
        (CLASS, &a.startup_class),
        (COMMENT, &a.comment),
        (ICON, &a.icon),
        (EXEC, &a.exec_string),
        (DIR, &a.working_directory),
    ] {
        v.set(s, t.as_str())
    }
    v.set(HIDDEN, a.no_display);
    v.set(TERMINAL, a.run_in_terminal);
    v.set(COMMAND, strings(&a.command));
    v.set(CATEGORIES, strings(&a.categories));
    v.set(KEYWORDS, strings(&a.keywords));
    let actions = a
        .actions
        .iter()
        .map(|action| {
            let b = services::child(&v, &ACTION);
            b.set(action::ID, action.id.as_str());
            b.set(action::NAME, action.name.as_str());
            b.set(action::ICON, action.icon.as_str());
            b.set(action::EXEC, action.exec_string.as_str());
            b.set(action::COMMAND, strings(&action.command));
            Value::from(b)
        })
        .collect::<Vec<_>>();
    let previous = v.get(ACTIONS);
    v.set(ACTIONS, actions);
    if let Value::Array(old) = previous {
        for action in old.iter().filter_map(Value::as_object) {
            action.destroy_later();
        }
    }
    v
}
