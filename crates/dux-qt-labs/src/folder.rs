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
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

class! {
    /// As in Qt, what is written to a file isn't told, neither to one that is there nor to one that was just made. The
    /// size of a new file can so stay 0 until something else in the folder changes.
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
#[derive(Clone, PartialEq)]
struct Row {
    path: PathBuf,
    name: String,
    dir: bool,
    size: u64,
    modified: Option<SystemTime>,
    accessed: Option<SystemTime>,
}
impl Row {
    /// Whether it is about the same file. The text of a path is much faster to compare than its parts.
    fn is(&self, other: &Self) -> bool {
        self.path.as_os_str() == other.path.as_os_str()
    }
    fn shows_as(&self, other: &Self) -> bool {
        let values = |r: &Self| (r.dir, r.size, r.modified, r.accessed);
        values(self) == values(other) && self.is(other)
    }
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
/// What happened to a folder between two looks at it. There are only rows that went, only rows that came, or none.
#[derive(Default)]
struct Difference {
    at: usize,
    gone: usize,
    come: usize,
    /// The first and the last of the other rows that show something else now, as numbers of the new.
    values: Option<(usize, usize)>,
}
impl Difference {
    /// As in Qt, rows that are as many as before stay, whatever they show now. Qt replaces all when the number differs.
    /// Here as many as possible stay then too, and with them what views have of them and where they are.
    fn between(old: &[Row], new: &[Row]) -> Self {
        let mut all = Self::default();
        if old.len() != new.len() {
            let least = old.len().min(new.len());
            let same = |(a, b): &(&Row, &Row)| a.is(b);
            let start = old.iter().zip(new).take_while(same).count();
            let end = old.iter().rev().zip(new.iter().rev()).take(least - start).take_while(same).count();
            all.at = least - end;
            all.gone = old.len() - least;
            all.come = new.len() - least;
        }
        let before = old[..all.at].iter().zip(&new[..all.at]).enumerate();
        let end = all.at + all.come;
        let after = old[all.at + all.gone..].iter().zip(&new[end..]).enumerate().map(|(i, rows)| (end + i, rows));
        for (i, (a, b)) in before.chain(after) {
            if !a.shows_as(b) {
                all.values = Some((all.values.map_or(i, |(first, _)| first), i));
            }
        }
        all
    }
}
#[derive(Default)]
struct Directory {
    rows: RefCell<Vec<Row>>,
    watchers: Watchers,
    generation: Cell<u64>,
    /// The generation of the rows.
    shown: Cell<u64>,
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
        if self.shown.replace(id) == id {
            return self.update(o, id, rows);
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
    /// Something else changed the folder. Qt goes through the statuses for that as well, even if no row differs.
    fn update(&self, o: &Obj, id: u64, rows: Vec<Row>) {
        // A folder that can't be watched is read every now and then, which is no news.
        let folders = o.engine().provided::<Folders>();
        let watched = folders.is_none_or(|f| f.owners.borrow().get(&o.id()).is_some_and(|own| own.watch.is_some()));
        if !watched && *self.rows.borrow() == rows {
            return;
        }
        o.set(STATUS, 2);
        if id != self.generation.get() || o.is_destroyed() {
            return;
        }
        let Difference { at, gone, come, values } = Difference::between(&self.rows.borrow(), &rows);
        let step = |change: Change, make: &mut dyn FnMut(&mut Vec<Row>)| {
            item_model::before(o, &change);
            make(&mut self.rows.borrow_mut());
            o.set_quiet(COUNT, self.count());
            item_model::after(o, &change);
            self.watchers.tell(&change);
        };
        if gone > 0 {
            step(Change::Remove { at, count: gone }, &mut |all| drop(all.drain(at..at + gone)));
        }
        let mut rows = rows;
        let mut renew = |all: &mut Vec<Row>| std::mem::swap(all, &mut rows);
        if come > 0 {
            step(Change::Insert { at, count: come }, &mut renew);
        }
        if let Some((first, last)) = values {
            let change = Change::Data { at: first, count: last + 1 - first, roles: Vec::new() };
            // Those that came brought the values of the others along.
            step(change, &mut |all| {
                if come == 0 {
                    renew(all)
                }
            });
        }
        if gone + come > 0 {
            o.announce(COUNT)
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
    asked: Condvar,
}
#[derive(Default)]
struct Wanted {
    query: Option<Arc<Query>>,
    changed: bool,
    running: bool,
    /// Changes of the folder wait until then, a new query doesn't. None before the first look for a query.
    rest: Option<Instant>,
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.scanner.look(None)
    }
}
/// How long the folder is left alone after a look at it that took `scan`, so that something that changes it all the
/// time doesn't keep a processor busy, and a view on it isn't laid out more often than it is drawn.
fn rest(scan: Duration) -> Duration {
    (scan * 4).clamp(Duration::from_millis(16), Duration::from_millis(500))
}
impl Scanner {
    fn wanted(&self) -> MutexGuard<'_, Wanted> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Answers a new query at once, or none any more.
    fn look(self: &Arc<Self>, query: Option<Query>) {
        let mut wanted = self.wanted();
        wanted.query = query.map(Arc::new);
        wanted.rest = None;
        self.asked.notify_one();
        self.start(wanted)
    }
    fn changed(self: &Arc<Self>) {
        self.start(self.wanted())
    }
    fn start(self: &Arc<Self>, mut wanted: MutexGuard<'_, Wanted>) {
        wanted.changed = wanted.query.is_some();
        if wanted.changed && !wanted.running {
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
                // The first change after a while is read at once. What follows waits, and the last isn't missed.
                while wanted.changed
                    && let Some(left) = wanted.rest.and_then(|end| end.checked_duration_since(Instant::now()))
                    && !left.is_zero()
                {
                    wanted = self.asked.wait_timeout(wanted, left).unwrap_or_else(PoisonError::into_inner).0;
                }
                let query = wanted.query.clone().filter(|_| wanted.changed);
                wanted.changed = false;
                wanted.running = query.is_some();
                query
            };
            let Some(query) = query else { return };
            let start = Instant::now();
            let rows = query.scan();
            let end = Instant::now();
            {
                let mut wanted = self.wanted();
                if wanted.query.as_ref().is_some_and(|now| Arc::ptr_eq(now, &query)) {
                    // The first look can take long only because nothing of the folder was in memory.
                    wanted.rest = Some(if wanted.rest.is_some() { end + rest(end - start) } else { end });
                }
            }
            if self.tx.send((self.owner, query.id, rows)).is_ok() {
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
            let scanner =
                Arc::new(Scanner { owner: o.id(), tx, wake, wanted: Mutex::default(), asked: Condvar::new() });
            Owner { model: o.downgrade(), scanner, path: PathBuf::new(), watch: None }
        });
        if owner.path != query.path {
            owner.path.clone_from(&query.path);
            owner.watch = None;
        }
        owner.watch(o);
        owner.scanner.look(Some(query))
    }
    fn poll(e: &Engine) {
        let Some(folders) = e.provided::<Self>() else { return };
        // Of several looks at a folder while the engine was busy, the last is enough.
        let last: BTreeMap<_, _> = folders.rx.try_iter().map(|(owner, id, rows)| (owner, (id, rows))).collect();
        for (owner, (id, rows)) in last {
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
            let watch = failed.replace(true).then(|| io.watch(path, Interest::Names, changed));
            watch?.ok().map(|watch| Box::new(watch) as _)
        });
        let o = create(
            "import Qt.labs.folderlistmodel\nFolderListModel {nameFilters:['[a-c]?.txt']}",
            LabsConfig { working_directory: path.clone(), watch: Some(watch), ..Default::default() },
        );
        wait(&o, 0);
        // Renamed into it, as it could be read before it is written.
        let elsewhere = temp_dir("elsewhere");
        fs::write(elsewhere.join("a1.txt"), "abc").unwrap();
        fs::rename(elsewhere.join("a1.txt"), path.join("a1.txt")).unwrap();
        fs::remove_dir(elsewhere).unwrap();
        wait(&o, 1);
        assert_eq!(dir(&o).data(0, Atom::new("fileSize")).number(), 3.);
        fs::rename(path.join("a1.txt"), path.join("d2.txt")).unwrap();
        wait(&o, 0);
        o.destroy();
        fs::remove_dir_all(path).unwrap();
    }
    /// What `find` gives once it gives something.
    fn poll_until<T>(o: &Obj, find: impl Fn() -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            o.engine().poll();
            if let Some(found) = find() {
                return found;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    /// The order and the statuses are those of Qt, which removes and inserts all rows when their number changes.
    #[test]
    fn what_others_change_is_told_in_ranges() {
        let path = temp_dir("ranges");
        for name in ["a", "b", "d", "e"] {
            fs::write(path.join(name), "1").unwrap();
        }
        // Told by hand, as systems may tell of one change several times.
        let told: Rc<RefCell<Option<Box<dyn Fn() + Send + Sync>>>> = Rc::default();
        let own = told.clone();
        let watch: crate::WatchFolder = Rc::new(move |_, changed| {
            own.replace(Some(changed));
            Some(Box::new(()))
        });
        let o = create(
            r#"import Qt.labs.folderlistmodel
            FolderListModel {
                property string log
                onStatusChanged: log += "status " + status + "\n"
                onCountChanged: log += "count " + count + "\n"
                onFolderChanged: log += "folder\n"
                onModelReset: log += "reset\n"
                onRowsAboutToBeRemoved: (p, a, b) => log += `removing ${a} ${b} of ${rowCount()}\n`
                onRowsRemoved: (p, a, b) => log += `removed ${a} ${b} of ${rowCount()} ${count}\n`
                onRowsAboutToBeInserted: (p, a, b) => log += `inserting ${a} ${b} of ${rowCount()}\n`
                onRowsInserted: (p, a, b) => log += `inserted ${a} ${b} of ${rowCount()} ${count}\n`
                onDataChanged: (a, b) => log += `data ${a.row} ${b.row}\n`
            }"#,
            LabsConfig { working_directory: path.clone(), watch: Some(watch), ..Default::default() },
        );
        let log = o.ty().slot(Atom::new("log")).unwrap();
        let after = |make: &dyn Fn()| {
            o.set(log, Value::str(""));
            make();
            told.borrow().as_ref().unwrap()();
            poll_until(&o, || Some(o.string(log)).filter(|log| log.ends_with("status 1\n")))
        };
        wait(&o, 4);
        assert_eq!(&*o.string(log), "status 2\nreset\ncount 4\nstatus 1\n");
        let make = || fs::File::create(path.join("c")).map(drop).unwrap();
        let log_of_c = "status 2\ninserting 2 2 of 4\ninserted 2 2 of 5 5\ncount 5\nstatus 1\n";
        assert_eq!(&*after(&make), log_of_c);
        let rename = || fs::rename(path.join("b"), path.join("dd")).unwrap();
        assert_eq!(&*after(&rename), "status 2\ndata 1 3\nstatus 1\n");
        let remove = || fs::remove_file(path.join("e")).unwrap();
        let log_of_e = "status 2\nremoving 4 4 of 5\nremoved 4 4 of 4 4\ncount 4\nstatus 1\n";
        assert_eq!(&*after(&remove), log_of_e);
        // Qt tells of a folder with the same rows as well.
        assert_eq!(&*after(&|| fs::write(path.join(".hidden"), "").unwrap()), "status 2\nstatus 1\n");
        // A removal and new values at once.
        let both = || {
            fs::write(path.join("a"), "123").unwrap();
            fs::remove_file(path.join("dd")).unwrap()
        };
        let log_of_both = "status 2\nremoving 3 3 of 4\nremoved 3 3 of 3 3\ndata 0 0\ncount 3\nstatus 1\n";
        assert_eq!(&*after(&both), log_of_both);
        // Two files far from each other leave the rows between them to a view.
        let ends = || ["0", "z"].iter().for_each(|name| drop(fs::File::create(path.join(name)).unwrap()));
        let log_of_ends = "status 2\ninserting 3 4 of 3\ninserted 3 4 of 5 5\ndata 0 2\ncount 5\nstatus 1\n";
        assert_eq!(&*after(&ends), log_of_ends);
        o.destroy();
        fs::remove_dir_all(path).unwrap();
    }
    /// What a view keeps of the rows by listening to the changes.
    #[derive(Default)]
    struct Mirror {
        rows: RefCell<Vec<Vec<String>>>,
        kept: Cell<usize>,
    }
    impl Mirror {
        fn row(d: &Directory, row: usize) -> Vec<String> {
            ROLES.iter().map(|role| d.data(row, Atom::new(role)).text().to_string()).collect()
        }
        fn hear(&self, d: &Directory, change: &Change) {
            let mut rows = self.rows.borrow_mut();
            match *change {
                Change::Remove { at, count } => drop(rows.drain(at..at + count)),
                Change::Insert { at, count } => drop(rows.splice(at..at, (at..at + count).map(|i| Self::row(d, i)))),
                Change::Data { at, count, .. } => (at..at + count).for_each(|i| rows[i] = Self::row(d, i)),
                _ => panic!("{change:?}"),
            }
            assert_eq!(rows.len(), d.count());
            self.kept.set(self.kept.get().min(rows.len()));
        }
    }
    #[test]
    fn ranges_lead_to_what_a_new_look_finds() {
        let path = temp_dir("random");
        let mut seed = 7_u32;
        let mut random = move |below: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) % below
        };
        let o = create("import Qt.labs.folderlistmodel\nFolderListModel {}", LabsConfig::new([("", ""); 0], &path));
        let d = dir(&o);
        for kind in 0..5 * 2 * 2 * 3 {
            let (sort, reverse, first, filter) = (kind % 5, kind / 5 % 2 == 1, kind / 10 % 2 == 1, kind / 20);
            let query = Query {
                path: path.clone(),
                id: u64::MAX,
                filters: [vec![], vec!["*1*"], vec!["*.b", "?0*"]][filter as usize]
                    .iter()
                    .map(|f| f.to_string())
                    .collect(),
                sort,
                reverse,
                files: true,
                dirs: filter != 1,
                first,
                dot: false,
                dotdot: false,
                hidden: false,
                readable: false,
                case: true,
                sort_case: first,
            };
            d.generation.set(query.id);
            d.shown.set(query.id);
            d.rows.replace(query.scan());
            o.set_quiet(COUNT, d.count());
            let mirror = Rc::new(Mirror::default());
            mirror.rows.replace((0..d.count()).map(|i| Mirror::row(d, i)).collect());
            let (own, model) = (mirror.clone(), o.clone());
            let watcher: Watcher = Rc::new(move |change| own.hear(dir(&model), change));
            d.watch(&watcher);
            for _ in 0..12 {
                for _ in 0..random(4) {
                    let mut name = || {
                        path.join(format!(
                            "{}{}.{}",
                            ["a", "B", "c"][random(3) as usize],
                            random(12),
                            ["a", "b"][random(2) as usize]
                        ))
                    };
                    let (one, other) = (name(), name());
                    match random(6) {
                        0 | 1 => _ = fs::write(&one, vec![b'x'; random(5) as usize]),
                        2 => _ = fs::remove_file(&one).or_else(|_| fs::remove_dir(&one)),
                        3 => _ = fs::rename(&one, &other),
                        4 => _ = fs::create_dir(&one),
                        _ => {
                            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(random(9).into());
                            _ = fs::File::options().write(true).open(&one).and_then(|file| file.set_modified(time));
                        }
                    }
                }
                let before = mirror.rows.borrow().len();
                mirror.kept.set(before);
                let rows = query.scan();
                let least = rows.len().min(before);
                // Not a second look: the access times change when anyone reads the folders.
                let fresh = Directory { rows: RefCell::new(rows.clone()), ..Default::default() };
                d.apply(&o, query.id, rows);
                let fresh: Vec<_> = (0..fresh.count()).map(|i| Mirror::row(&fresh, i)).collect();
                assert_eq!(*mirror.rows.borrow(), fresh, "{kind}");
                assert_eq!((o.num(COUNT), o.num(STATUS)), (fresh.len() as f64, 1.));
                assert_eq!(mirror.kept.get(), least, "no more rows go than there are less");
            }
        }
        o.destroy();
        fs::remove_dir_all(path).unwrap();
    }
}
