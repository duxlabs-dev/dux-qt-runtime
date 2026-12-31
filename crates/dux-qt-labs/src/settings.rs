//! Settings stores declared properties together, including changes arriving through aliases.
use super::*;
use dux_engine::{Error, Native, SigId, Slot, class};
use dux_services::replace::Replaced;
use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{self, Write};
use std::time::Duration;
type R = Result<Value, Error>;
class! {
    pub SETTINGS "Settings":dux_engine::builtin::QT_OBJECT,mod core{
        state: |_|Rc::new(Store::default());
        props { CATEGORY "category":Ty::String; LOCATION "location":Ty::Url; }
        methods { "value"=>value; "setValue"=>put; "sync"=>sync; }
    }
}
class! {
    pub LEGACY "Settings":dux_engine::builtin::QT_OBJECT,mod legacy{
        state: |_|Rc::new(Store::default());
        props { CATEGORY "category":Ty::String; FILE "fileName":Ty::String; }
        methods { "value"=>value; "setValue"=>put; "sync"=>sync; }
    }
}

fn file(o: &Obj) -> Option<PathBuf> {
    let cfg = config(o);
    let name = o.string(core::LOCATION);
    if name.is_empty() {
        // The second is Windows'.
        cfg.var("HOME").or_else(|| cfg.var("USERPROFILE"))?;
        return Some(cfg.locations(13).first()?.join(format!("{APPLICATION}.conf")));
    }
    if o.is_class(&SETTINGS)
        && let Some(ctx) = o.ctx()
    {
        return cfg.path(&dux_engine::link::resolve_url(ctx.doc().url(), &name));
    }
    cfg.path(&name)
}
type Ini = BTreeMap<String, BTreeMap<String, String>>;
fn read(file: &Path) -> io::Result<Ini> {
    // A pipe would wait for its writer, and a device may have no end.
    let regular = |meta: fs::Metadata| match meta.is_file() {
        true => fs::read_to_string(file),
        false => Err(io::Error::new(io::ErrorKind::InvalidInput, "Not a regular file")),
    };
    let text = match fs::metadata(file).and_then(regular) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        r => r?,
    };
    let mut ini = Ini::new();
    let mut group = "General".to_owned();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            group = if name == "%General" { name.into() } else { respelled(name) }
        } else if let Some((key, v)) = line.split_once('=') {
            ini.entry(group.clone()).or_default().insert(respelled(key.trim()), v.trim().to_owned());
        }
    }
    Ok(ini)
}
fn read_or_warn(o: &Obj, file: &Path) -> Ini {
    read(file).unwrap_or_else(|e| {
        o.warn(&format!("Cannot read {}: {e}", dux_engine::path_text(file)));
        Ini::new()
    })
}
fn write(file: &Path, ini: Ini) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?
    }
    let tmp = file.with_extension(format!("tmp.{}.{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(&tmp)?;
    let result = (|| {
        for (group, values) in ini {
            writeln!(f, "[{group}]")?;
            for (key, value) in values {
                writeln!(f, "{key}={value}")?
            }
        }
        f.sync_all()?;
        drop(f);
        dux_services::replace::rename(&tmp, file).map(Replaced::close_later)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn json(o: &Obj, method: &str, v: Value) -> R {
    let js = o.engine().js();
    let obj = js.global("JSON").unwrap_or_default();
    let Value::Js(r) = &obj else { return Err(Error::new("ReferenceError: JSON is not defined")) };
    o.engine().call(&js.get(r, method), &obj, &[v])
}
fn encode(o: &Obj, v: Value) -> Result<String, Error> {
    Ok(match v {
        Value::Array(_) | Value::Js(_) => match json(o, "stringify", v)? {
            Value::String(text) => format!("@Json({text})"),
            _ => return Err(Error::new("JSON has no text for it")),
        },
        Value::Null | Value::Undefined => "@Invalid()".into(),
        Value::Date(n) => format!("@Date({n})"),
        _ => {
            let mut s = v.text().replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('"', "\\\"");
            if s.starts_with('@') {
                s.insert(0, '@')
            }
            if s.trim() != s || s.contains([',', ';', '=']) { format!("\"{s}\"") } else { s }
        }
    })
}
fn decode(o: &Obj, v: &str) -> Value {
    if let Some(json_text) = v.strip_prefix("@Json(").and_then(|s| s.strip_suffix(')')) {
        return json(o, "parse", Value::str(json_text)).unwrap_or_else(|e| {
            o.warn(&format!("Cannot read a saved value: {}", e.message));
            Value::Undefined
        });
    }
    if let Some(date) = v.strip_prefix("@Date(").and_then(|s| s.strip_suffix(')')).and_then(|s| s.parse().ok()) {
        return Value::Date(date);
    }
    if v == "@Invalid()" {
        return Value::Undefined;
    }
    let v = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(v);
    let v = v.strip_prefix("@@").map_or(v, |_| &v[1..]);
    let mut chars = v.chars();
    let mut result = String::new();
    while let Some(c) = chars.next() {
        result.push(if c == '\\' {
            match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some(c) => c,
                None => '\\',
            }
        } else {
            c
        })
    }
    Value::str(result)
}
#[derive(Default)]
struct Store {
    path: RefCell<Option<PathBuf>>,
    group: RefCell<String>,
    values: RefCell<BTreeMap<String, Value>>,
    pending: RefCell<BTreeMap<String, String>>,
    timer: Cell<Option<u64>>,
    loading: Cell<bool>,
}
fn store(o: &Obj) -> &Store {
    o.state().unwrap()
}
fn value(o: &Obj, a: &[Value]) -> R {
    let key = arg(a, 0).text();
    Ok(store(o).values.borrow().get(&*key).cloned().unwrap_or_else(|| arg(a, 1)))
}
const ESCAPES: [(&str, &str); 9] = [
    ("\n", "%0A"),
    ("\r", "%0D"),
    ("\t", "%09"),
    (" ", "%20"),
    ("#", "%23"),
    (";", "%3B"),
    ("=", "%3D"),
    ("[", "%5B"),
    ("]", "%5D"),
];
fn escaped(s: &str) -> String {
    ESCAPES.iter().fold(s.replace('%', "%25"), |s, (c, code)| s.replace(c, code))
}
fn unescaped(s: &str) -> String {
    ESCAPES.iter().fold(s.to_owned(), |s, (c, code)| s.replace(code, c)).replace("%25", "%")
}
/// Older files, and those written by hand, have some of these as they are.
fn respelled(s: &str) -> String {
    escaped(&unescaped(s))
}
fn put(o: &Obj, a: &[Value]) -> R {
    let key = arg(a, 0).text();
    let v = arg(a, 1);
    let state = store(o);
    state.queue(o, &key, v.clone());
    state.values.borrow_mut().insert(key.to_string(), v);
    state.schedule(o);
    Ok(Value::Undefined)
}
fn sync(o: &Obj, _: &[Value]) -> R {
    let state = store(o);
    state.flush(o);
    let path = state.path.borrow().clone();
    let Some(path) = path else { return Ok(Value::Undefined) };
    let group = state.group.borrow().clone();
    for (k, v) in read_or_warn(o, &path).remove(&group).unwrap_or_default() {
        let key = unescaped(&k);
        let current = state.values.borrow().get(&key).cloned();
        if current.is_none_or(|value| encode(o, value).ok().as_ref() != Some(&v)) {
            let value = decode(o, &v);
            state.values.borrow_mut().insert(key, value);
        }
    }
    Ok(Value::Undefined)
}
impl Store {
    /// What has no text leaves the saved value as it is.
    fn queue(&self, o: &Obj, key: &str, v: Value) {
        match encode(o, v) {
            Ok(text) => {
                self.pending.borrow_mut().insert(escaped(key), text);
            }
            Err(e) => o.warn(&format!("Cannot save {key}: {}", e.message)),
        }
    }
    fn schedule(&self, o: &Obj) {
        if let Some(id) = self.timer.take() {
            o.engine().cancel(id)
        }
        let weak = o.downgrade();
        self.timer.set(Some(o.engine().after(Duration::from_millis(500), move || {
            if let Some(o) = weak.upgrade() {
                let s = store(&o);
                s.timer.take();
                s.flush(&o)
            }
        })))
    }
    fn flush(&self, o: &Obj) {
        if let Some(id) = self.timer.take() {
            o.engine().cancel(id)
        }
        let Some(file) = self.path.borrow().clone() else { return };
        if self.pending.borrow().is_empty() {
            return;
        }
        let group = self.group.borrow().clone();
        let result = read(&file).and_then(|mut ini| {
            ini.entry(group).or_default().extend(self.pending.borrow().clone());
            write(&file, ini)
        });
        if let Err(e) = result {
            o.warn(&format!("Cannot save {}: {e}", dux_engine::path_text(&file)))
        } else {
            self.pending.borrow_mut().clear()
        }
    }
    fn remember(&self, o: &Obj, slot: Slot) {
        if self.loading.get() {
            return;
        }
        let key = o.ty().props[slot].name.to_string();
        let v = o.get(slot);
        self.queue(o, &key, v.clone());
        self.values.borrow_mut().insert(key, v);
        self.schedule(o)
    }
    fn load(&self, o: &Obj) {
        self.flush(o);
        self.pending.borrow_mut().clear();
        let path = file(o);
        let group = match &*o.string(core::CATEGORY) {
            "" => "General".to_string(),
            "General" => "%General".to_string(),
            s => escaped(s),
        };
        let mut values = BTreeMap::new();
        if let Some(file) = &path {
            for (k, v) in read_or_warn(o, file).remove(&group).unwrap_or_default() {
                values.insert(unescaped(&k), decode(o, &v));
            }
        }
        self.path.replace(path);
        self.group.replace(group);
        self.values.replace(values);
        self.loading.set(true);
        for slot in o.ty().declared() {
            let prop = &o.ty().props[slot];
            let key = prop.name.to_string();
            let saved = self.values.borrow().get(&key).cloned();
            if let Some(mut v) = saved {
                if let Value::String(s) = &v
                    && matches!(o.get(slot), Value::Bool(_))
                {
                    v = Value::Bool(!matches!(&**s, "false" | "0" | ""))
                }
                if !prop.has(dux_engine::flag::READONLY)
                    && let Err(e) = o.write(slot, v)
                {
                    o.engine().warn(&e)
                }
            } else {
                self.queue(o, &key, o.get(slot));
            }
        }
        self.loading.set(false);
        if !self.pending.borrow().is_empty() {
            self.schedule(o)
        }
    }
}
impl Native for Store {
    fn complete(&self, o: &Obj) {
        if o.is_class(&LEGACY) {
            o.warn("The Settings type from Qt.labs.settings is deprecated and will be removed in a future release. Please use the one from QtCore instead.")
        }
        self.load(o);
        for slot in o.ty().declared() {
            o.on(SigId::changed(slot), move |o, _| store(o).remember(o, slot));
        }
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if o.is_complete() && matches!(slot, core::CATEGORY | core::LOCATION) && !self.loading.get() {
            self.load(o)
        }
    }
    fn leaving(&self, o: &Obj) {
        self.flush(o)
    }
}
pub fn register(e: &Engine) {
    e.register("QtCore", &["QtQml"], &[("Settings", &SETTINGS)]);
    e.register("Qt.labs.settings", &["QtQml"], &[("Settings", &LEGACY)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{create, temp_dir};
    #[test]
    fn category_and_alias_across_engines() {
        let dir = temp_dir("settings");
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let cfg = LabsConfig::new([(home, dir.to_string_lossy())], "/");
        let file = cfg.locations(13)[0].join("quickshell.conf");
        let o = create(
            r#"import QtQml
import QtCore
QtObject {
    id: root
    property int value: 3
    property Settings settings: Settings {
        category: "one"
        property alias stored: root.value
    }
    Component.onCompleted: {
        value = 42
        settings.setValue("other","a=b")
        settings.category = "two"
        value = 12
    }
}"#,
            cfg.clone(),
        );
        o.destroy();
        let data = read(&file).unwrap();
        assert_eq!(data["one"]["stored"], "42");
        assert_eq!(data["two"]["stored"], "12");
        let o = create(
            r#"import QtQml
import QtCore
Settings {category:"one"; property int stored:0; property string other:""}"#,
            cfg,
        );
        assert_eq!(o.get_named("stored").unwrap().number(), 42.);
        assert_eq!(&*o.get_named("other").unwrap().text(), "a=b");
        o.destroy();
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn without_a_location_they_are_with_the_users_own() {
        let home = temp_dir("home");
        // Windows sets no HOME.
        let cfg = LabsConfig::new([("USERPROFILE", home.to_string_lossy())], "/");
        let o = create("import QtQml\nimport QtCore\nSettings { property int stored: 5 }", cfg.clone());
        o.destroy();
        let file = cfg.locations(13)[0].join("quickshell.conf");
        assert!(file.starts_with(&home));
        assert_eq!(read(&file).unwrap()["General"]["stored"], "5");
        fs::remove_dir_all(home).unwrap();
    }
    /// Settings in a file of their own, and what is told from here on.
    fn in_file(dir: &Path, qml: &'static str) -> (Obj, Rc<RefCell<Vec<String>>>) {
        let home = [("HOME", dir.to_string_lossy()), ("USERPROFILE", dir.to_string_lossy())];
        let o = create(qml, LabsConfig::new(home, "/"));
        let told = Rc::new(RefCell::new(Vec::new()));
        let to = told.clone();
        o.engine().on_warning(move |e| to.borrow_mut().push(e.to_string()));
        (o, told)
    }
    #[test]
    fn what_json_cannot_hold_leaves_the_saved_value() {
        let dir = temp_dir("json");
        let (root, told) = in_file(
            &dir,
            "import QtQml
import QtCore
QtObject {
    property var round
    property var call: () => 1
    property Settings store: Settings { property var kept: ({ n: 1 }) }
    Component.onCompleted: { const a = {}; a.self = a; round = a }
}",
        );
        let o = root.get_named("store").unwrap().as_object().unwrap();
        let file = store(&o).path.borrow().clone().unwrap();
        let (round, call) = (root.get_named("round").unwrap(), root.get_named("call").unwrap());
        for value in [round, call] {
            sync(&o, &[]).unwrap();
            assert!(told.take().is_empty());
            o.set(o.ty().slot(dux_engine::Atom::new("kept")).unwrap(), value.clone());
            put(&o, &[Value::str("kept"), value]).unwrap();
            let told = told.take();
            assert_eq!(told.len(), 2, "{told:?}");
            assert!(
                told.iter().all(|w| w.starts_with("file:///Main.qml:6:30: ") && w.contains("Cannot save kept: ")),
                "{told:?}"
            );
            store(&o).flush(&o);
            assert_eq!(read(&file).unwrap()["General"]["kept"], r#"@Json({"n":1})"#);
        }
        root.destroy();
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_file_that_cannot_be_read_is_told_of() {
        let dir = temp_dir("unreadable");
        let (o, told) = in_file(&dir, "import QtQml\nimport QtCore\nSettings { property int stored: 5 }");
        store(&o).flush(&o);
        let file = store(&o).path.borrow().clone().unwrap();
        fs::write(&file, "[General]\nstored=@Json({)\n").unwrap();
        sync(&o, &[]).unwrap();
        fs::write(&file, b"\xff").unwrap();
        sync(&o, &[]).unwrap();
        let told = told.take();
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].contains("Cannot read a saved value: SyntaxError"), "{told:?}");
        assert!(told[1].contains(&format!("Cannot read {}: ", file.display())), "{told:?}");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn any_key_is_read_back() {
        let dir = temp_dir("keys");
        let code = r##"import QtQml
import QtCore
Settings {
    category: "my #g[x]"
    property var keys: ["#a", ";a", " a", "a\tb", "[x", "50%", "%20"]
    function write() { keys.forEach(k => setValue(k, "a]")) }
    function read() { return keys.filter(k => value(k) !== "a]").join() }
}"##;
        let (o, told) = in_file(&dir, code);
        o.engine().invoke(&o, "write", &[]).unwrap().unwrap();
        o.destroy();
        let (o, _) = in_file(&dir, code);
        assert_eq!(&*o.engine().invoke(&o, "read", &[]).unwrap().unwrap().text(), "");
        assert!(told.take().is_empty());
        o.destroy();
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn older_files_keep_their_categories_and_keys() {
        let dir = temp_dir("older");
        let (o, _) = in_file(&dir, "import QtQml\nimport QtCore\nSettings { category: \"my group\" }");
        let file = store(&o).path.borrow().clone().unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "[my group]\na key=1\n").unwrap();
        put(&o, &[Value::str("a key"), Value::str("2")]).unwrap();
        o.destroy();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[my%20group]\na%20key=2\n");
        fs::remove_dir_all(dir).unwrap();
    }
}
