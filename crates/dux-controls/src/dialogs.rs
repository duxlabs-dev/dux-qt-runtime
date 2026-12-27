//! Native file panels use the platform callback. Each presentation has its own
//! serial so a late completion cannot accept a closed or reopened dialog.
use crate::{done, number};
use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use dux_quick::scene::{self, Scene};
use dux_scene::{FileDialog, FileDialogKind as Kind, FileDialogLink};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};
use url::Url;
const URI: &str = "QtQuick.Dialogs";
pub fn register(e: &Engine) {
    e.register_embedded(
        "QtQuick.Controls.impl",
        "DialogPanel",
        "qrc:/dialogs/DialogPanel.qml",
        include_str!("../qml/DialogPanel.qml"),
    );
    for (name, source) in [
        ("ColorDialog", include_str!("../qml/ColorDialog.qml")),
        ("FontDialog", include_str!("../qml/FontDialog.qml")),
        ("MessageDialog", include_str!("../qml/MessageDialog.qml")),
    ] {
        e.register_embedded(URI, name, &format!("qrc:/dialogs/{name}.qml"), source);
    }
    e.register(URI, &[], &[("FileDialog", &FILE), ("FolderDialog", &FOLDER)]);
}
class! {
    BASE "AbstractDialog":dux_engine::builtin::QT_OBJECT,mod dialog{
        state: |_|Rc::new(Panel::default());
        default:"data";
        props{
            DATA "data":Ty::List("");
            WINDOW "parentWindow":Ty::Object("Window");
            TITLE "title":Ty::String;
            FLAGS "flags":Ty::Int=>Def::Num(3.);
            MODAL "modality":Ty::Int=>Def::Num(1.);
            POPUP "popupType":Ty::Int=>Def::Num(1.);
            VISIBLE "visible":Ty::Bool;
            RESULT "result":Ty::Int;
            CURRENT "currentFolder":Ty::Url;
            OPTIONS "options":Ty::Int;
            ACCEPT "acceptLabel":Ty::String;
            REJECT "rejectLabel":Ty::String;
        }
        signals{ACCEPTED "accepted";REJECTED "rejected";}
        methods{
            "open"=>|o,_|{o.set(dialog::VISIBLE,true);done()};
            "close"=>|o,_|{if o.flag(dialog::VISIBLE){finish(o,0)}done()};
            "accept"=>|o,_|{finish(o,1);done()};
            "reject"=>|o,_|{finish(o,0);done()};
            "done"=>|o,a|{finish(o,number(a,0) as i32);done()};
        }
        enums{
            "StandardCode"{Rejected=0,Accepted=1}
            "Options"{ShowDirsOnly=1,DontResolveSymlinks=2,DontConfirmOverwrite=4,DontUseNativeDialog=8,ReadOnly=16,HideNameFilterDetails=32,DontUseCustomDirectoryIcons=64}
        }
    }
}
class! {
    pub FILE "FileDialog":BASE,mod file{
        props{
            MODE "fileMode":Ty::Int;
            FILE "selectedFile":Ty::Url;
            FILES "selectedFiles":Ty::Array;
            CURRENT "currentFile":Ty::Url;
            CURRENTS "currentFiles":Ty::Array;
            FILTERS "nameFilters":Ty::Array;
            FILTER "selectedNameFilter":Ty::Group(&FILTER),flag::READONLY;
            SUFFIX "defaultSuffix":Ty::String;
        }
        enums{"FileMode"{OpenFile=0,OpenFiles=1,SaveFile=2}}
    }
}
class! {
    pub FOLDER "FolderDialog":BASE,mod folder{
        props{SELECTED "selectedFolder":Ty::Url;}
    }
}
class! {
    FILTER "FileNameFilter",mod filter{
        props{
            INDEX "index":Ty::Int=>Def::Num(-1.);
            NAME "name":Ty::String,flag::READONLY;
            EXT "extensions":Ty::Array,flag::READONLY;
            GLOBS "globs":Ty::Array,flag::READONLY;
        }
    }
}
#[derive(Default)]
struct Panel {
    serial: Cell<u64>,
    link: RefCell<FileDialogLink>,
}
fn finish(o: &Obj, result: i32) {
    o.set(dialog::RESULT, result);
    if !o.flag(dialog::VISIBLE) {
        return;
    }
    o.set(dialog::VISIBLE, false);
    match result {
        0 => o.emit(dialog::REJECTED, &[]),
        1 => o.emit(dialog::ACCEPTED, &[]),
        _ => {}
    }
}
fn path(value: &str) -> Option<PathBuf> {
    dux_quick::local_path(&Url::parse(value).ok()?)
}
fn url(p: &Path) -> Value {
    Value::Url(dux_quick::file_url(p).map(|u| Rc::from(u.as_str())).unwrap_or_default())
}
fn filters(o: &Obj) -> Vec<(String, Vec<String>)> {
    let Value::Array(a) = o.get(file::FILTERS) else { return vec![] };
    a.iter()
        .map(|v| {
            let text = v.text();
            let (label, patterns) = text.strip_suffix(')').and_then(|s| s.rsplit_once('(')).unwrap_or(("", &text));
            (label.trim().to_string(), patterns.split_whitespace().map(String::from).collect())
        })
        .collect()
}
fn spec(o: &Obj) -> FileDialog {
    let mut request = FileDialog {
        title: o.string(dialog::TITLE).to_string(),
        kind: Kind::Folder,
        folder: path(&o.string(dialog::CURRENT)),
        accept: o.string(dialog::ACCEPT).to_string(),
        // Only a dialog that keeps a window waiting is attached to it.
        parent: (o.num(dialog::MODAL) == 1.)
            .then(|| scene_around(o, o.obj(dialog::WINDOW))?.client().window())
            .flatten(),
        ..FileDialog::default()
    };
    if o.is_class(&FILE) {
        request.kind = match o.num(file::MODE) as i32 {
            1 => Kind::OpenMany,
            2 => Kind::Save,
            _ => Kind::Open,
        };
        if let Some(p) = path(&o.string(file::FILE)) {
            request.name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            request.folder = p.parent().map(Path::to_owned)
        }
        request.filters = filters(o);
        if let Some(f) = o.group(file::FILTER) {
            let index = f.num(filter::INDEX);
            if index >= 0. && (index as usize) < request.filters.len() {
                request.filter = index as usize;
                pick(o, request.filter)
            }
        }
        let weak = o.downgrade();
        request.link.on_filter(move |n| {
            if let Some(o) = weak.upgrade() {
                pick(&o, n)
            }
        });
    }
    request
}
fn pick(o: &Obj, index: usize) {
    if let Some((label, globs)) = filters(o).into_iter().nth(index)
        && let Some(f) = o.group(file::FILTER)
    {
        let list = |f: fn(&str) -> &str| Value::Array(Rc::new(globs.iter().map(|g| f(g).into()).collect()));
        f.set_together(&[
            (filter::INDEX, (index as i32).into()),
            (filter::NAME, label.into()),
            (filter::EXT, list(|g| g.trim_start_matches("*."))),
            (filter::GLOBS, list(|g| g)),
        ]);
    }
}
/// The scene of the window a dialog was given, or of the one it was written in.
pub(crate) fn scene_around(o: &Obj, given: Option<Obj>) -> Option<Scene> {
    given.as_ref().and_then(scene::shown_in).or_else(|| scene::around(o))
}
/// The files a document may select: only a dialog to save in takes some that aren't there.
fn selectable(o: &Obj, v: &Value) -> bool {
    let all = match v {
        Value::Array(a) => a.as_ref().clone(),
        v => vec![v.clone()],
    };
    if o.num(file::MODE) == 2. {
        if all.len() > 1 {
            o.warn("Cannot set more than one selected file when fileMode is SaveFile");
            return false;
        }
        return true;
    }
    let missing = all.iter().map(|v| path(&v.text()).unwrap_or_default()).find(|p| !p.exists());
    if let Some(p) = &missing {
        o.warn(&format!("Cannot set {} as a selected file because it doesn't exist", dux_engine::path_text(p)))
    }
    missing.is_none()
}
fn apply(o: &Obj, id: u64, result: Option<Vec<PathBuf>>) {
    if o.is_destroyed() || !o.flag(dialog::VISIBLE) || o.state::<Panel>().unwrap().serial.get() != id {
        return;
    }
    let Some(files) = result.filter(|files| !files.is_empty()) else {
        finish(o, 0);
        return;
    };
    if o.is_class(&FOLDER) {
        o.set(folder::SELECTED, url(&files[0]));
    } else {
        if let Some(folder) = files[0].parent() {
            o.set(dialog::CURRENT, url(folder))
        }
        let n = if o.num(file::MODE) == 1. { files.len() } else { 1 };
        // What the system answers needn't be there yet.
        o.state::<Panel>().unwrap().selection(o, Value::Array(Rc::new(files[..n].iter().map(|p| url(p)).collect())));
    }
    if o.state::<Panel>().unwrap().serial.get() == id {
        finish(o, 1)
    }
}
impl Panel {
    fn present(&self, o: &Obj) {
        let id = self.serial.get().wrapping_add(1);
        self.serial.set(id);
        self.link.take().close();
        if !o.flag(dialog::VISIBLE) {
            return;
        }
        o.set(dialog::RESULT, 0);
        let spec = spec(o);
        self.link.replace(spec.link.clone());
        let Some(platform) = dux_quick::host::platform(o.engine()) else {
            o.warn("No platform is available for a file dialog");
            finish(o, 0);
            return;
        };
        let weak = o.downgrade();
        platform.file_dialog(
            spec,
            Box::new(move |files| {
                if let Some(o) = weak.upgrade() {
                    apply(&o, id, files)
                }
            }),
        );
    }
    /// Selects files, under all four names, before anyone hears of one.
    fn selection(&self, o: &Obj, v: Value) {
        let mut values = match v {
            Value::Array(a) => Rc::unwrap_or_clone(a),
            Value::Url(url) if !url.is_empty() => vec![Value::Url(url)],
            _ => vec![],
        };
        let suffix = o.string(file::SUFFIX);
        for v in &mut values {
            if let Some(mut p) = path(&v.text()) {
                if !suffix.is_empty() && p.extension().is_none() && o.num(file::MODE) == 2. {
                    p.set_extension(&*suffix);
                }
                *v = url(&p)
            }
        }
        let first = values.first().cloned().unwrap_or_else(|| Value::Url("".into()));
        let all = Value::Array(Rc::new(values));
        let named = [(file::FILE, &first), (file::CURRENT, &first), (file::FILES, &all), (file::CURRENTS, &all)];
        let new = named.map(|(s, v)| !o.get(s).same(v));
        for (s, v) in named {
            o.set_quiet(s, v.clone())
        }
        named.iter().zip(new).filter(|(_, new)| *new).for_each(|((s, _), _)| o.announce(*s))
    }
}
impl Native for Panel {
    fn begin(&self, o: &Obj) {
        if let Ok(cwd) = std::env::current_dir() {
            o.set(dialog::CURRENT, url(&cwd))
        }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if o.is_class(&FILE) && s == file::SUFFIX {
            let text = v.text();
            return Some(text.trim_start_matches('.').split(['/', '\\']).next().unwrap_or_default().into());
        }
        let files = [file::FILE, file::FILES, file::CURRENT, file::CURRENTS];
        if o.is_class(&FILE) && files.contains(&s) {
            if selectable(o, &v) {
                self.selection(o, v)
            }
            return None;
        }
        Some(v)
    }
    fn complete(&self, o: &Obj) {
        if o.flag(dialog::VISIBLE) {
            self.present(o)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == dialog::VISIBLE && o.is_complete() {
            self.present(o)
        }
        if o.is_class(&FILE) && matches!(s, file::SUFFIX | file::MODE) {
            self.selection(o, o.get(file::FILES))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_engine::{Error, Source};
    use std::sync::Arc;
    const TMP: &str = if cfg!(windows) { "C:/tmp" } else { "/tmp" };
    struct Test;
    impl Source for Test {
        fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
            Ok(Arc::new(
                dux_qml::compile(
                    url,
                    r#"import QtQuick.Dialogs
                FileDialog {
                    fileMode: FileDialog.SaveFile
                    nameFilters:["Images (*.png *.jpg)", "Notes (*.txt)"]
                    selectedNameFilter.index: 1
                    defaultSuffix: ".txt"
                    selectedFile:"file:///tmp/notes%20folder/" + "a%20b"
                }"#
                    .replace("/tmp", if cfg!(windows) { "/C:/tmp" } else { "/tmp" })
                    .as_str(),
                )
                .unwrap(),
            ))
        }
    }
    #[test]
    fn save_request() {
        let e = Engine::new(Test);
        register(&e);
        let d = e.create("file:///Test.qml").unwrap();
        let request = spec(&d);
        assert_eq!(request.kind, Kind::Save);
        assert_eq!(request.folder, Some(PathBuf::from(format!("{TMP}/notes folder"))));
        assert_eq!(request.name, "a b.txt");
        assert_eq!(
            request.filters,
            vec![("Images".into(), vec!["*.png".into(), "*.jpg".into()]), ("Notes".into(), vec!["*.txt".into()])]
        );
        let stale = || Some(vec![PathBuf::from(format!("{TMP}/stale"))]);
        apply(&d, 0, stale());
        d.set_quiet(dialog::VISIBLE, true);
        apply(&d, 1, stale());
        assert!(d.flag(dialog::VISIBLE));
        d.set_quiet(dialog::VISIBLE, false);
        let again = spec(&d);
        assert_eq!((again.name, again.filter), (request.name, 1));
        request.link.filter_picked(0);
        let f = d.group(file::FILTER).unwrap();
        assert_eq!((f.num(filter::INDEX), &*f.string(filter::NAME)), (0., "Images"));
        d.destroy();
        e.shut_down()
    }
}
