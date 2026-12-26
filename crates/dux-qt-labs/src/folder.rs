//! Only paths, query parameters and metadata cross the directory worker boundary.
use super::*;
use dux_engine::{
    Atom, Native, Slot, WeakObj, class,
    model::{Change, Model, Watcher, Watchers},
    models::item_model::{self, ITEM_MODEL},
};
use dux_services::qt::time::DateTime;
use std::cell::{Cell, RefCell};
use std::fs;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

class! {
    pub FOLDER_MODEL "FolderListModel":ITEM_MODEL,mod f{
        state: |_|Rc::new(Directory::default());
        props {
            FOLDER "folder":Ty::Url;
            ROOT "rootFolder":Ty::Url;
            PARENT "parentFolder":Ty::Url,flag::READONLY;
            FILTERS "nameFilters":Ty::Array;
            SORT "sortField":Ty::Enum("SortField")=>Def::Num(1.);
            REVERSED "sortReversed":Ty::Bool;
            FILES "showFiles":Ty::Bool=>Def::Bool(true);
            DIRS "showDirs":Ty::Bool=>Def::Bool(true);
            FIRST "showDirsFirst":Ty::Bool;
            DOTS "showDotAndDotDot":Ty::Bool;
            DOT "showDot":Ty::Bool;
            DOTDOT "showDotDot":Ty::Bool;
            HIDDEN "showHidden":Ty::Bool;
            READABLE "showOnlyReadable":Ty::Bool;
            CASE "caseSensitive":Ty::Bool=>Def::Bool(true);
            COUNT "count":Ty::Int,flag::READONLY;
            STATUS "status":Ty::Enum("Status"),flag::READONLY;
            SORT_CASE "sortCaseSensitive":Ty::Bool=>Def::Bool(true);
        }
        notify {
            "nameFilterChanged" => "nameFilters";
            "rowCountChanged" => "count";
        }
        methods{
            "isFolder"=>|o,a|Ok(dir(o).data(position(a,0),Atom::new("fileIsDir")).truthy().into());
            "get"=>|o,a|Ok(dir(o).data(position(a,0),Atom::new(&arg(a,1).text())));
            "indexOf"=>|o,a|{
                let p=config(o).path(&arg(a,0).text());
                Ok(dir(o).rows.borrow().iter().position(|v|Some(&v.path)==p.as_ref()).map_or(-1,|i|i as i32).into())
            };
        }
        enums{"SortField"{Unsorted=0,Name=1,Time=2,Size=3,Type=4} "Status"{Null=0,Ready=1,Loading=2}}
    }
}
use f::*;
const ROLES: [&str; 9] = [
    "fileName",
    "filePath",
    "fileBaseName",
    "fileSuffix",
    "fileSize",
    "fileModified",
    "fileAccessed",
    "fileIsDir",
    "fileUrl",
];
#[derive(PartialEq)]
struct Row {
    path: PathBuf,
    name: String,
    dir: bool,
    size: u64,
    modified: Option<SystemTime>,
    accessed: Option<SystemTime>,
}
impl Row {
    fn parts(&self) -> (&str, &str) {
        self.name.split_once('.').unwrap_or((&self.name, ""))
    }
    fn value(&self, role: &str) -> Value {
        let date = |t: Option<SystemTime>| Value::Date(t.map_or(f64::NAN, |d| DateTime::from(d).0 as f64));
        match role {
            "fileName" => Value::str(&self.name),
            "filePath" => Value::str(dux_engine::path_text(&self.path)),
            "fileBaseName" => Value::str(self.parts().0),
            "fileSuffix" => Value::str(self.parts().1),
            "fileSize" => (self.size as f64).into(),
            "fileModified" => date(self.modified),
            "fileAccessed" => date(self.accessed),
            "fileIsDir" => self.dir.into(),
            "fileUrl" => url(&self.path),
            _ => Value::Undefined,
        }
    }
}
#[derive(Default)]
struct Directory {
    rows: RefCell<Vec<Row>>,
    watchers: Watchers,
    generation: Cell<u64>,
    scheduled: Cell<bool>,
    folder_changed: Cell<bool>,
}
fn dir(o: &Obj) -> &Directory {
    o.state().unwrap()
}
impl Model for Directory {
    fn count(&self) -> usize {
        self.rows.borrow().len()
    }
    fn roles(&self) -> Vec<Atom> {
        ROLES.into_iter().map(Atom::new).collect()
    }
    fn data(&self, row: usize, role: Atom) -> Value {
        self.rows.borrow().get(row).map_or(Value::Undefined, |r| r.value(role.str()))
    }
    /// Unlike ListModel's, these roles start one past Qt.UserRole.
    fn first_role(&self) -> usize {
        257
    }
    fn watch(&self, w: &Watcher) {
        self.watchers.add(w)
    }
}
impl Native for Directory {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        // Qt notifies the new directory only once its rows are available.
        if slot == FOLDER && !o.get(slot).same(&v) {
            o.set_quiet(slot, v);
            self.folder_changed.set(true);
            if o.is_complete() {
                self.schedule(o)
            }
            return None;
        }
        Some(v)
    }
    fn complete(&self, o: &Obj) {
        if o.string(FOLDER).is_empty() {
            o.set_quiet(FOLDER, url(&config(o).working_directory))
        }
        self.schedule(o)
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == FILTERS {
            self.folder_changed.set(false)
        }
        if o.is_complete() && (FOLDER..=SORT_CASE).contains(&slot) && !matches!(slot, COUNT | STATUS | PARENT) {
            self.schedule(o)
        }
    }
    fn leaving(&self, o: &Obj) {
        if let Some(folders) = o.engine().provided::<Folders>() {
            folders.owners.borrow_mut().remove(&o.id());
        }
    }
}
impl Directory {
    fn schedule(&self, o: &Obj) {
        if self.scheduled.replace(true) {
            return;
        }
        let weak = o.downgrade();
        let id = o.engine().next_id();
        self.generation.set(id);
        o.engine().later(move || {
            let Some(o) = weak.upgrade() else { return };
            let state = dir(&o);
            state.scheduled.set(false);
            let e = o.engine();
            let folders = e.provided_or(|| Folders::new(e));
            let path = config(&o).path(&o.string(FOLDER)).unwrap_or_default();
            o.set(PARENT, path.parent().map_or_else(|| Value::Url(Rc::default()), url));
            o.set(STATUS, 2);
            if state.generation.get() != id || o.is_destroyed() {
                return;
            }
            let query = Query {
                path,
                id,
                filters: array(&o, &o.get(FILTERS)).iter().map(|v| v.text().to_string()).collect(),
                sort: o.num(SORT) as i32,
                reverse: o.flag(REVERSED),
                files: o.flag(FILES),
                dirs: o.flag(DIRS),
                first: o.flag(FIRST),
                dot: o.flag(DOTS) || o.flag(DOT),
                dotdot: o.flag(DOTS) || o.flag(DOTDOT),
                hidden: o.flag(HIDDEN),
                readable: o.flag(READABLE),
                case: o.flag(CASE),
                sort_case: o.flag(SORT_CASE),
            };
            folders.scan(&o, query);
        })
    }
    fn apply(&self, o: &Obj, id: u64, rows: Vec<Row>) {
        if id != self.generation.get() {
            return;
        }
        if *self.rows.borrow() != rows {
            let count = rows.len();
            item_model::before(o, &Change::Reset);
            self.rows.replace(rows);
            item_model::after(o, &Change::Reset);
            o.set(COUNT, count);
            self.watchers.tell(&Change::Reset);
        }
        if id == self.generation.get() && self.folder_changed.take() {
            o.announce(FOLDER)
        }
        if id == self.generation.get() {
            o.set(STATUS, 1)
        }
    }
}
struct Query {
    path: PathBuf,
    id: u64,
    filters: Vec<String>,
    sort: i32,
    reverse: bool,
    files: bool,
    dirs: bool,
    first: bool,
    dot: bool,
    dotdot: bool,
    hidden: bool,
    #[cfg_attr(windows, expect(dead_code, reason = "only checked on Unix"))]
    readable: bool,
    case: bool,
    sort_case: bool,
}
impl Query {
    fn scan(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |path: PathBuf, name: String| {
            if !self.hidden && name.starts_with('.') && name != "." && name != ".." {
                return;
            }
            let Ok(m) = path.metadata() else { return };
            let dir = m.is_dir();
            if dir && !self.dirs || !dir && !self.files {
                return;
            }
            if !dir && !self.filters.is_empty() && !self.filters.iter().any(|f| matches_name(f, &name, self.case)) {
                return;
            }
            #[cfg(unix)]
            if self.readable && rustix::fs::access(&path, rustix::fs::Access::READ_OK).is_err() {
                return;
            }
            rows.push(Row { path, name, dir, size: m.len(), modified: m.modified().ok(), accessed: m.accessed().ok() })
        };
        if self.dot {
            add(self.path.clone(), ".".into())
        }
        if self.dotdot {
            add(self.path.parent().unwrap_or(&self.path).to_owned(), "..".into())
        }
        if let Ok(entries) = fs::read_dir(&self.path) {
            for e in entries.flatten() {
                add(e.path(), e.file_name().to_string_lossy().into_owned())
            }
        }
        let cmp = |a: &str, b: &str| {
            if self.sort_case {
                a.encode_utf16().cmp(b.encode_utf16())
            } else {
                a.to_lowercase().cmp(&b.to_lowercase())
            }
        };
        rows.sort_by(|a, b| {
            if self.first && a.dir != b.dir {
                return b.dir.cmp(&a.dir);
            }
            let ord = match self.sort {
                0 => return std::cmp::Ordering::Equal,
                2 => b.modified.cmp(&a.modified),
                3 => b.size.cmp(&a.size),
                4 => cmp(a.name.rsplit_once('.').map_or("", |x| x.1), b.name.rsplit_once('.').map_or("", |x| x.1)),
                _ => std::cmp::Ordering::Equal,
            }
            .then_with(|| cmp(&a.name, &b.name));
            if self.reverse { ord.reverse() } else { ord }
        });
        rows
    }
}
// The last star is the only one that can still need more characters.
fn matches_name(pattern: &str, name: &str, case: bool) -> bool {
    let chars = |s: &str| if case { s.to_string() } else { s.to_lowercase() }.chars().collect::<Vec<_>>();
    let (p, n) = (chars(pattern), chars(name));
    let (mut i, mut j) = (0, 0);
    let mut star = None;
    while j < n.len() {
        if p.get(i) == Some(&'*') {
            i += 1;
            star = Some((i, j));
            continue;
        }
        let mut hit = matches!(p.get(i), Some('?')) || p.get(i) == Some(&n[j]);
        if p.get(i) == Some(&'[')
            && let Some(end) = p[i + 1..].iter().position(|c| *c == ']').map(|x| x + i + 1)
        {
            i += 1;
            let negate = matches!(p.get(i), Some('!' | '^'));
            i += usize::from(negate);
            hit = false;
            while i < end {
                if i + 2 < end && p[i + 1] == '-' {
                    hit |= (p[i]..=p[i + 2]).contains(&n[j]);
                    i += 3
                } else {
                    hit |= p[i] == n[j];
                    i += 1
                }
            }
            hit ^= negate;
        }
        if hit {
            i += 1;
            j += 1
        } else if let Some((at, k)) = star {
            i = at;
            j = k + 1;
            star = Some((at, j))
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

type Scanned = (u64, u64, Vec<Row>);
/// What the models of an engine show, and who tells them that it changed.
struct Folders {
    tx: Sender<Scanned>,
    rx: Receiver<Scanned>,
    owners: RefCell<BTreeMap<u64, Owner>>,
}
struct Owner {
    model: WeakObj,
    scanner: Arc<Scanner>,
    path: PathBuf,
    watch: Option<Box<dyn std::any::Any>>,
}
/// Reads a folder on a thread that ends once nothing has changed any more.
struct Scanner {
    owner: u64,
    tx: Sender<Scanned>,
    wake: Arc<dyn Fn() + Send + Sync>,
    wanted: Mutex<Wanted>,
}
#[derive(Default)]
struct Wanted {
    query: Option<Arc<Query>>,
    changed: bool,
    running: bool,
}
impl Scanner {
    fn wanted(&self) -> MutexGuard<'_, Wanted> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn changed(self: &Arc<Self>) {
        let mut wanted = self.wanted();
        wanted.changed = true;
        if !wanted.running {
            let own = self.clone();
            let thread = std::thread::Builder::new().name("folder-model".into());
            // Without a thread, the next change tries again.
            wanted.running = thread.spawn(move || own.run()).is_ok();
        }
    }
    fn run(&self) {
        loop {
            let query = {
                let mut wanted = self.wanted();
                let query = wanted.query.clone().filter(|_| wanted.changed);
                wanted.changed = false;
                wanted.running = query.is_some();
                query
            };
            let Some(query) = query else { return };
            if self.tx.send((self.owner, query.id, query.scan())).is_ok() {
                (self.wake)()
            }
        }
    }
}
impl Folders {
    fn new(e: &Engine) -> Self {
        let (tx, rx) = mpsc::channel();
        e.on_poll(Self::poll);
        Self { tx, rx, owners: RefCell::default() }
    }
    fn scan(&self, o: &Obj, query: Query) {
        let mut owners = self.owners.borrow_mut();
        let owner = owners.entry(o.id()).or_insert_with(|| {
            let (tx, wake) = (self.tx.clone(), o.engine().waker());
            let scanner = Arc::new(Scanner { owner: o.id(), tx, wake, wanted: Mutex::default() });
            Owner { model: o.downgrade(), scanner, path: PathBuf::new(), watch: None }
        });
        if owner.path != query.path {
            owner.path.clone_from(&query.path);
            owner.watch = None;
        }
        owner.scanner.wanted().query = Some(Arc::new(query));
        owner.watch(o);
        owner.scanner.changed()
    }
    fn poll(e: &Engine) {
        let Some(folders) = e.provided::<Self>() else { return };
        for (owner, id, rows) in folders.rx.try_iter() {
            let o = folders.owners.borrow().get(&owner).and_then(|owner| owner.model.upgrade());
            if let Some(o) = o {
                dir(&o).apply(&o, id, rows)
            }
        }
    }
}
impl Owner {
    /// Limits of the system can leave a folder unwatched. It is read every now and then until a watch succeeds.
    fn watch(&mut self, o: &Obj) {
        if self.watch.is_some() || self.path.as_os_str().is_empty() {
            return;
        }
        let Some(watch) = &config(o).watch else { return };
        let scanner = self.scanner.clone();
        self.watch = watch(&self.path, Box::new(move || scanner.changed()));
        if self.watch.is_none() {
            let (weak, path) = (o.downgrade(), self.path.clone());
            o.engine().after(Duration::from_secs(2), move || {
                if let Some(o) = weak.upgrade()
                    && let Some(folders) = o.engine().provided::<Folders>()
                    && let Some(owner) = folders.owners.borrow_mut().get_mut(&o.id())
                    && owner.path == path
                    && owner.watch.is_none()
                {
                    owner.watch(&o);
                    owner.scanner.changed()
                }
            });
        }
    }
}
pub fn register(e: &Engine) {
    e.register("Qt.labs.folderlistmodel", &["QtQml"], &[("FolderListModel", &FOLDER_MODEL)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{create, temp_dir};
    use dux_services::io::{Interest, Io};
    use std::time::Instant;
    fn wait(o: &Obj, want: usize) {
        let end = Instant::now() + Duration::from_secs(3);
        while o.num(STATUS) != 1. || dir(o).count() != want {
            assert!(Instant::now() < end);
            o.engine().poll();
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    #[cfg(unix)]
    #[test]
    fn only_what_the_user_can_read_is_shown() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_dir("readable");
        for (name, mode) in [("own", 0o644), ("others", 0o044)] {
            fs::write(path.join(name), "").unwrap();
            fs::set_permissions(path.join(name), fs::Permissions::from_mode(mode)).unwrap();
        }
        let root = fs::File::open(path.join("others")).is_ok();
        let o = create(
            "import Qt.labs.folderlistmodel\nFolderListModel { showOnlyReadable: true }",
            LabsConfig::new(std::iter::empty::<(String, String)>(), &path),
        );
        o.set(FOLDER, url(&path));
        wait(&o, if root { 2 } else { 1 });
        o.destroy();
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn current_directory_is_watched() {
        let path = temp_dir("folder");
        let io = Io::default();
        // The first attempt fails, as with too many watches.
        let failed = Cell::new(false);
        let watch: crate::WatchFolder = Rc::new(move |path, changed| {
            let watch = failed.replace(true).then(|| io.watch(path, Interest::Contents, changed));
            watch?.ok().map(|watch| Box::new(watch) as _)
        });
        let o = create(
            "import Qt.labs.folderlistmodel\nFolderListModel {nameFilters:['[a-c]?.txt']}",
            LabsConfig { working_directory: path.clone(), watch: Some(watch), ..Default::default() },
        );
        wait(&o, 0);
        fs::write(path.join("a1.txt"), "abc").unwrap();
        wait(&o, 1);
        assert_eq!(dir(&o).data(0, Atom::new("fileSize")).number(), 3.);
        fs::rename(path.join("a1.txt"), path.join("d2.txt")).unwrap();
        wait(&o, 0);
        o.destroy();
        fs::remove_dir_all(path).unwrap();
    }
}
