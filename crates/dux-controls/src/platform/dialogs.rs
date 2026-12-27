// Ported from Qt.labs.platform as used by dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{SigId, coerce::values};
use dux_quick::scene::{self, Scene};
use dux_scene::{FileDialog, FileDialogKind};
use std::path::{Path, PathBuf};
use url::Url;

pub fn register(e: &Engine) {
    let uri = "Qt.labs.platform";
    e.register(
        uri,
        &[],
        &[
            ("Dialog", &DIALOG),
            ("FileDialog", &FILE),
            ("FolderDialog", &FOLDER),
            ("MessageDialog", &MESSAGE),
            ("ColorDialog", &COLOR),
            ("FontDialog", &FONT),
        ],
    );
}
class! {
    DIALOG "Dialog", mod dialog {
        kind: Kind::Abstract("Dialog is an abstract base class");
        state: |_| Rc::new(Dialog::default());
        default: "data";
        props {
            DATA "data": Ty::List(""), flag::FINAL;
            PARENT "parentWindow": Ty::Object(""), flag::FINAL;
            TITLE "title": Ty::String, flag::FINAL;
            FLAGS "flags": Ty::Int, flag::FINAL => Def::Num(3.);
            MODALITY "modality": Ty::Int, flag::FINAL => Def::Num(1.);
            VISIBLE "visible": Ty::Bool, flag::FINAL;
            RESULT "result": Ty::Int, flag::FINAL;
        }
        signals {
            ACCEPTED "accepted";
            REJECTED "rejected";
        }
        methods {
            "open()" => |o, _| visible(o, true);
            "close()" => |o, _| visible(o, false);
            "accept()" => |o, _| done(o, 1);
            "reject()" => |o, _| done(o, 0);
            "done(int)" => |o, a| done(o, crate::number(a, 0) as i32);
        }
        enums {
            "StandardCode" { Rejected = 0, Accepted = 1 }
        }
    }
}
class! {
    FILTER "FileNameFilter", mod filter {
        state: |_| Rc::new(Filter);
        tells: true;
        props {
            INDEX "index": Ty::Int, flag::VALUED | flag::FINAL => Def::Num(-1.);
            NAME "name": Ty::String, flag::READONLY | flag::VALUED | flag::FINAL;
            EXTENSIONS "extensions": Ty::Array, flag::READONLY | flag::VALUED | flag::FINAL;
        }
    }
}
class! {
    FILE "FileDialog": DIALOG, mod file {
        props {
            MODE "fileMode": Ty::Int, flag::FINAL;
            FILE "file": Ty::Url, flag::FINAL;
            FILES "files": Ty::Array, flag::FINAL;
            CURRENT "currentFile": Ty::Url, flag::FINAL;
            CURRENTS "currentFiles": Ty::Array, flag::FINAL;
            FOLDER "folder": Ty::Url, flag::FINAL;
            OPTIONS "options": Ty::Int, flag::FINAL | flag::RESET;
            FILTERS "nameFilters": Ty::Array, flag::FINAL | flag::RESET;
            SELECTED "selectedNameFilter": Ty::Group(&FILTER), flag::READONLY | flag::FINAL;
            SUFFIX "defaultSuffix": Ty::String, flag::FINAL | flag::RESET;
            ACCEPT "acceptLabel": Ty::String, flag::FINAL | flag::RESET;
            REJECT "rejectLabel": Ty::String, flag::FINAL | flag::RESET;
        }
        enums {
            "FileMode" { OpenFile = 0, OpenFiles = 1, SaveFile = 2 }
            "Option" { ShowDirsOnly = 1, DontResolveSymlinks = 2, DontConfirmOverwrite = 4, DontUseNativeDialog = 8, ReadOnly = 16, HideNameFilterDetails = 32, DontUseCustomDirectoryIcons = 64 }
        }
    }
}
class! {
    FOLDER "FolderDialog": DIALOG, mod folder {
        props {
            FOLDER "folder": Ty::Url, flag::FINAL;
            CURRENT "currentFolder": Ty::Url, flag::FINAL;
            OPTIONS "options": Ty::Int, flag::FINAL | flag::RESET;
            ACCEPT "acceptLabel": Ty::String, flag::FINAL | flag::RESET;
            REJECT "rejectLabel": Ty::String, flag::FINAL | flag::RESET;
        }
        enums {
            "Option" { ShowDirsOnly = 1, DontResolveSymlinks = 2, DontConfirmOverwrite = 4, DontUseNativeDialog = 8, ReadOnly = 16, HideNameFilterDetails = 32, DontUseCustomDirectoryIcons = 64 }
        }
    }
}
class! {
    COLOR "ColorDialog": DIALOG, mod color {
        props {
            COLOR "color": Ty::Color, flag::FINAL;
            CURRENT "currentColor": Ty::Color, flag::FINAL;
            OPTIONS "options": Ty::Int, flag::FINAL;
        }
        enums {
            "Option" { ShowAlphaChannel = 1, NoButtons = 2, DontUseNativeDialog = 4, NoEyeDropperButton = 8 }
        }
    }
}
class! {
    FONT "FontDialog": DIALOG, mod font {
        props {
            FONT "font": Ty::Font, flag::FINAL;
            CURRENT "currentFont": Ty::Font, flag::FINAL;
            OPTIONS "options": Ty::Int, flag::FINAL;
        }
        enums {
            "Option" { NoButtons = 1, DontUseNativeDialog = 2, ScalableFonts = 4, NonScalableFonts = 8, MonospacedFonts = 16, ProportionalFonts = 32 }
        }
    }
}
class! {
    MESSAGE "MessageDialog": DIALOG, mod message {
        props {
            TEXT "text": Ty::String, flag::FINAL;
            INFO "informativeText": Ty::String, flag::FINAL;
            DETAIL "detailedText": Ty::String, flag::FINAL;
            BUTTONS "buttons": Ty::Int, flag::FINAL => Def::Num(1024.);
        }
        signals {
            CLICK "clicked"("button");
            OK "okClicked";
            SAVE "saveClicked";
            SAVE_ALL "saveAllClicked";
            OPEN "openClicked";
            YES "yesClicked";
            YES_ALL "yesToAllClicked";
            NO "noClicked";
            NO_ALL "noToAllClicked";
            ABORT "abortClicked";
            RETRY "retryClicked";
            IGNORE "ignoreClicked";
            CLOSE "closeClicked";
            CANCEL "cancelClicked";
            DISCARD "discardClicked";
            HELP "helpClicked";
            APPLY "applyClicked";
            RESET "resetClicked";
            RESTORE "restoreDefaultsClicked";
        }
        enums {
            "StandardButton" {
                NoButton = 0, Ok = 1024, Save = 2048, SaveAll = 4096, Open = 8192, Yes = 16384,
                YesToAll = 32768, No = 65536, NoToAll = 131072, Abort = 262144, Retry = 524288,
                Ignore = 1048576, Close = 2097152, Cancel = 4194304, Discard = 8388608,
                Help = 16777216, Apply = 33554432, Reset = 67108864, RestoreDefaults = 134217728
            }
        }
    }
}
#[derive(Default)]
struct Dialog {
    generation: Cell<u64>,
    /// To the system's own dialog.
    link: RefCell<dux_scene::FileDialogLink>,
    /// What shows the dialogs that no system does, and the button that closed it with its role.
    panel: RefCell<Option<Obj>>,
    clicked: Cell<Option<(i32, i32)>>,
}
impl Native for Dialog {
    fn begin(&self, o: &Obj) {
        if o.is_class(&FILE) {
            o.set_quiet(file::FILTERS, vec![Value::str("All Files (*)")])
        }
    }
    fn complete(&self, o: &Obj) {
        if o.is_class(&FILE)
            && let Some(f) = o.group(file::SELECTED)
        {
            describe(o, &f)
        }
        settling::after(o, present)
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        // Nothing can show without a platform.
        if s == dialog::VISIBLE && v.truthy() && o.is_complete() && platform(o.engine()).is_none() {
            return None;
        }
        if !o.is_class(&FILE) {
            return Some(v);
        }
        match s {
            file::FILE | file::CURRENT => {
                if !o.get(s).same(&v) {
                    choose(o, if s == file::FILE { SELECTED } else { SHOWN }, v.clone(), vec![v])
                }
                None
            }
            file::FILES | file::CURRENTS => {
                if !o.get(s).same(&v) {
                    let all = values(o, &v);
                    let first = all.first().cloned().unwrap_or_else(|| Value::Url("".into()));
                    choose(o, if s == file::FILES { SELECTED } else { SHOWN }, first, all)
                }
                None
            }
            file::SUFFIX => {
                let text = v.text();
                Some(text.strip_prefix('.').unwrap_or(&text).into())
            }
            _ => Some(v),
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == dialog::VISIBLE {
            self.generation.set(self.generation.get().wrapping_add(1));
            let link = self.link.take();
            if !o.flag(s) {
                link.close()
            }
            if !o.flag(s)
                && let Some(p) = self.panel.borrow().clone()
            {
                give(&p, "visible", false)
            }
            if o.is_complete() && settling::ready(o) {
                present(o)
            }
        } else if o.is_class(&FILE) && s == file::FILTERS && o.is_complete() {
            let f = o.group(file::SELECTED).unwrap();
            f.set(filter::INDEX, if filters(o).is_empty() { -1 } else { 0 });
            describe(o, &f)
        } else if o.is_class(&COLOR) && s == color::COLOR {
            o.set(color::CURRENT, o.get(s))
        } else if o.is_class(&FONT) && s == font::FONT {
            o.set(font::CURRENT, o.get(s))
        }
    }
}
const SELECTED: (Slot, Slot) = (file::FILE, file::FILES);
const SHOWN: (Slot, Slot) = (file::CURRENT, file::CURRENTS);
/// The one file and the list of them, before anyone hears of either.
fn choose(o: &Obj, (one, many): (Slot, Slot), first: Value, all: Vec<Value>) {
    let new = !o.get(one).same(&first);
    o.set_quiet(one, first);
    o.set_quiet(many, all);
    if new {
        o.announce(one)
    }
    o.announce(many)
}
struct Filter;
impl Native for Filter {
    fn announced(&self, f: &Obj, s: Slot) {
        if s == filter::INDEX
            && let Some(o) = f.parent().filter(Obj::is_complete)
        {
            describe(&o, f)
        }
    }
}
fn filters(o: &Obj) -> Vec<(String, Vec<String>)> {
    values(o, &o.get(file::FILTERS))
        .iter()
        .map(|v| {
            let text = v.text();
            let (name, patterns) = text.rsplit_once('(').unwrap_or(("", &text));
            (name.trim().to_owned(), patterns.trim_end_matches(')').split_whitespace().map(str::to_owned).collect())
        })
        .collect()
}
/// All at once, for a handler of one to find the others in step.
fn pick(f: &Obj, index: usize) {
    if let Some(o) = f.parent() {
        let (name, extensions) = described(&o, index);
        f.set_together(&[
            (filter::INDEX, (index as i32).into()),
            (filter::NAME, name),
            (filter::EXTENSIONS, extensions),
        ])
    }
}
/// Has the selected filter's name and extensions follow its index.
fn describe(o: &Obj, f: &Obj) {
    let (name, extensions) = described(o, f.num(filter::INDEX) as i32 as usize);
    f.set_together(&[(filter::NAME, name), (filter::EXTENSIONS, extensions)])
}
fn described(o: &Obj, index: usize) -> (Value, Value) {
    let (name, patterns) = filters(o).get(index).cloned().unwrap_or_default();
    let extensions = patterns.iter().map(|s| Value::str(s.trim_start_matches("*."))).collect::<Vec<_>>();
    (name.into(), extensions.into())
}
fn visible(o: &Obj, visible: bool) -> Result<Value, Error> {
    o.set(dialog::VISIBLE, visible);
    Ok(Value::Undefined)
}
fn done(o: &Obj, result: i32) -> Result<Value, Error> {
    if result == 1 {
        if o.is_class(&FOLDER) {
            if !o.string(folder::CURRENT).is_empty() {
                o.set(folder::FOLDER, o.get(folder::CURRENT))
            }
        } else if o.is_class(&COLOR) {
            o.set(color::COLOR, o.get(color::CURRENT))
        } else if o.is_class(&FONT) {
            o.set(font::FONT, o.get(font::CURRENT))
        }
    }
    o.set_together(&[(dialog::RESULT, result.into()), (dialog::VISIBLE, false.into())]);
    if result == 0 {
        o.emit(dialog::REJECTED, &[])
    }
    if result == 1 {
        o.emit(dialog::ACCEPTED, &[])
    }
    Ok(Value::Undefined)
}
fn local(v: Value) -> Option<PathBuf> {
    let text = v.text();
    if text.is_empty() {
        return None;
    }
    Url::parse(&text).map(|u| dux_quick::local_path(&u)).unwrap_or_else(|_| Some(PathBuf::from(text.as_ref())))
}
fn url(path: &Path) -> Option<Value> {
    Some(Value::Url(dux_quick::file_url(path)?.as_str().into()))
}
fn present(o: &Obj) {
    if !o.flag(dialog::VISIBLE) {
        return;
    }
    let Some(platform) = platform(o.engine()) else {
        o.set_quiet(dialog::VISIBLE, false);
        return;
    };
    let mut spec = FileDialog {
        title: o.string(dialog::TITLE).to_string(),
        kind: FileDialogKind::Folder,
        // As in Qt, one that wasn't given a window stands alone.
        parent: o.obj(dialog::PARENT).and_then(|_| around(o)?.client().window()),
        ..FileDialog::default()
    };
    if o.is_class(&FOLDER) {
        spec.accept = o.string(folder::ACCEPT).to_string();
        spec.folder = local(o.get(folder::CURRENT)).or_else(|| local(o.get(folder::FOLDER)))
    } else if o.is_class(&FILE) {
        spec.kind = match o.num(file::MODE) as i32 {
            1 => FileDialogKind::OpenMany,
            2 => FileDialogKind::Save,
            _ => FileDialogKind::Open,
        };
        spec.folder = local(o.get(file::FOLDER));
        if let Some(current) = local(o.get(file::CURRENT)).or_else(|| local(o.get(file::FILE))) {
            spec.name = current.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if spec.folder.is_none() {
                spec.folder = current.parent().map(Path::to_path_buf)
            }
        }
        spec.filters = filters(o);
        spec.accept = o.string(file::ACCEPT).to_string();
        if let Some(f) = o.group(file::SELECTED) {
            spec.filter = f.num(filter::INDEX).max(0.) as usize;
            let weak = f.downgrade();
            spec.link.on_filter(move |n| {
                if let Some(f) = weak.upgrade() {
                    pick(&f, n)
                }
            })
        }
        spec.filter = spec.filter.min(spec.filters.len().saturating_sub(1));
    } else {
        show_panel(o);
        return;
    }
    let state = o.state::<Dialog>().unwrap();
    state.link.replace(spec.link.clone());
    let generation = state.generation.get();
    let weak = o.downgrade();
    platform.file_dialog(
        spec,
        Box::new(move |files| {
            if let Some(o) = weak.upgrade().filter(|o| {
                !o.is_ending() && o.flag(dialog::VISIBLE) && o.state::<Dialog>().unwrap().generation.get() == generation
            }) {
                finish(&o, files.unwrap_or_default())
            }
        }),
    )
}
fn finish(o: &Obj, mut files: Vec<PathBuf>) {
    if files.is_empty() {
        let _ = done(o, 0);
        return;
    }
    if o.is_class(&FOLDER) {
        if let Some(v) = url(&files[0]) {
            o.set(folder::CURRENT, v)
        }
    } else {
        let suffix = o.string(file::SUFFIX);
        for path in &mut files {
            if path.extension().is_none() && !suffix.is_empty() && !suffix.contains(std::path::is_separator) {
                path.set_extension(suffix.trim_start_matches('.'));
            }
        }
        if let Some(v) = files[0].parent().and_then(url) {
            o.set(file::FOLDER, v)
        }
        // Not every system says which filter was on.
        let chosen = files[0].extension().map(|e| format!("*.{}", e.to_string_lossy()));
        let all = filters(o);
        let f = o.group(file::SELECTED).unwrap();
        let on = f.num(filter::INDEX) as i32;
        let suits = |n: usize| all[n].1.iter().any(|p| p == "*" || p == "*.*" || Some(p) == chosen.as_ref());
        let first = usize::try_from(on).ok().filter(|n| *n < all.len());
        if let Some(n) = first.into_iter().chain(0..all.len()).find(|n| suits(*n)) {
            pick(&f, n)
        }
        let files: Value = files.iter().filter_map(|p| url(p)).collect::<Vec<_>>().into();
        o.set(file::CURRENTS, files.clone());
        o.set(file::FILES, files)
    }
    let _ = done(o, 1);
}

/// The scene of the window it was given, or of the one around it.
fn around(o: &Obj) -> Option<Scene> {
    crate::dialogs::scene_around(o, o.obj(dialog::PARENT))
}
/// The scene to show a panel in: also that of the window in use.
fn stage(o: &Obj) -> Option<Scene> {
    let all = || {
        let all = scene::all(o.engine());
        all.iter().find(|s| s.has_keyboard()).or_else(|| all.iter().find(|s| s.is_visible())).cloned()
    };
    around(o).or_else(all)
}
fn give(p: &Obj, name: &str, v: impl Into<Value>) {
    if let Some(s) = p.ty().slot(dux_engine::Atom::new(name)) {
        p.set(s, v)
    }
}
/// Color, font and message dialogs look like those of QtQuick.Dialogs.
fn show_panel(o: &Obj) {
    let state = o.state::<Dialog>().unwrap();
    let Some(stage) = stage(o) else {
        o.warn("no window to show this dialog in");
        o.set_quiet(dialog::VISIBLE, false);
        return;
    };
    if state.panel.borrow().is_none() {
        let name = if o.is_class(&COLOR) {
            "ColorDialog"
        } else if o.is_class(&FONT) {
            "FontDialog"
        } else {
            "MessageDialog"
        };
        let panel = match o.engine().create(&format!("qrc:/dialogs/{name}.qml")) {
            Ok(p) => p,
            Err(why) => {
                o.warn(&why.first().map(|e| e.to_string()).unwrap_or_default());
                o.set_quiet(dialog::VISIBLE, false);
                return;
            }
        };
        panel.set_parent(Some(o));
        for (signal, yes) in [("accepted", true), ("rejected", false)] {
            let weak = o.downgrade();
            on(&panel, signal, move |p, _| {
                if let Some(o) = weak.upgrade().filter(|o| !o.is_ending() && o.flag(dialog::VISIBLE)) {
                    answered(&o, p, yes)
                }
            })
        }
        let weak = o.downgrade();
        on(&panel, "buttonClicked", move |_, a| {
            if let (Some(o), [button, role, ..]) = (weak.upgrade(), a) {
                o.state::<Dialog>().unwrap().clicked.set(Some((button.number() as i32, role.number() as i32)))
            }
        });
        state.panel.replace(Some(panel));
    }
    let panel = state.panel.borrow().clone().unwrap();
    state.clicked.set(None);
    give(&panel, "parent", stage.content().clone());
    for (slot, name) in [(dialog::TITLE, "title"), (dialog::FLAGS, "flags"), (dialog::MODALITY, "modality")] {
        give(&panel, name, o.get(slot))
    }
    if o.is_class(&COLOR) {
        give(&panel, "options", o.get(color::OPTIONS));
        give(&panel, "selectedColor", o.get(color::CURRENT))
    } else if o.is_class(&FONT) {
        give(&panel, "options", o.get(font::OPTIONS));
        give(&panel, "selectedFont", o.get(font::CURRENT))
    } else {
        for (slot, name) in [
            (message::TEXT, "text"),
            (message::INFO, "informativeText"),
            (message::DETAIL, "detailedText"),
            (message::BUTTONS, "buttons"),
        ] {
            give(&panel, name, o.get(slot))
        }
    }
    give(&panel, "visible", true)
}
fn on(p: &Obj, signal: &str, f: impl Fn(&Obj, &[Value]) + 'static) {
    if let Some(s) = p.ty().signal_named(signal) {
        p.on(s, f);
    }
}
fn answered(o: &Obj, panel: &Obj, yes: bool) {
    if o.is_class(&MESSAGE) {
        let Some((button, role)) = o.state::<Dialog>().unwrap().clicked.take() else {
            let _ = done(o, 0);
            return;
        };
        o.set_together(&[(dialog::RESULT, button.into()), (dialog::VISIBLE, false.into())]);
        o.emit(message::CLICK, &[button.into()]);
        if let Some(n) = BUTTONS.iter().position(|(b, _)| *b == button) {
            o.emit(BUTTONS[n].1, &[])
        }
        // Accept and Yes, Reject and No.
        match role {
            0 | 5 => o.emit(dialog::ACCEPTED, &[]),
            1 | 6 => o.emit(dialog::REJECTED, &[]),
            _ => {}
        }
        return;
    }
    if yes {
        let (from, to) =
            if o.is_class(&COLOR) { ("selectedColor", color::CURRENT) } else { ("selectedFont", font::CURRENT) };
        if let Some(v) = panel.get_named(from) {
            o.set(to, v)
        }
    }
    let _ = done(o, yes.into());
}
const BUTTONS: [(i32, SigId); 18] = [
    (1 << 10, message::OK),
    (1 << 11, message::SAVE),
    (1 << 12, message::SAVE_ALL),
    (1 << 13, message::OPEN),
    (1 << 14, message::YES),
    (1 << 15, message::YES_ALL),
    (1 << 16, message::NO),
    (1 << 17, message::NO_ALL),
    (1 << 18, message::ABORT),
    (1 << 19, message::RETRY),
    (1 << 20, message::IGNORE),
    (1 << 21, message::CLOSE),
    (1 << 22, message::CANCEL),
    (1 << 23, message::DISCARD),
    (1 << 24, message::HELP),
    (1 << 25, message::APPLY),
    (1 << 26, message::RESET),
    (1 << 27, message::RESTORE),
];

#[test]
fn file_selection() {
    let o = tests::qml(
        r#"import Qt.labs.platform as Platform
    Platform.FileDialog {
        fileMode: Platform.FileDialog.SaveFile
        nameFilters: ["Calendar (*.ics)", "Text (*.txt)"]
        defaultSuffix: "ics"
        property bool saved: false
        onAccepted: saved = true
    }"#,
    );
    let temp = tempfile::tempdir().unwrap();
    finish(&o, vec![temp.path().join("New event")]);
    assert_eq!(local(o.get(file::FILE)), Some(temp.path().join("New event.ics")));
    assert!(o.get_named("saved").unwrap().truthy());
    let selected = o.group(file::SELECTED).unwrap();
    assert_eq!(selected.string(filter::NAME).as_ref(), "Calendar");
    finish(&o, vec![temp.path().join("notes.txt")]);
    assert_eq!(selected.string(filter::NAME).as_ref(), "Text");
    let o = tests::qml("import Qt.labs.platform as P\nP.FolderDialog {}");
    finish(&o, vec![temp.path().to_owned()]);
    assert_eq!(local(o.get(folder::FOLDER)).as_deref(), Some(temp.path()));
}

#[test]
fn dialog_state() {
    let o = tests::qml(
        r#"import Qt.labs.platform as P
    Item {
        P.ColorDialog { id: colors; currentColor: "red" }
        P.FontDialog { id: fonts; currentFont.pixelSize: 19 }
        P.MessageDialog { id: msg; buttons: P.MessageDialog.Yes | P.MessageDialog.No }
        Component.onCompleted: {
            colors.accept()
            fonts.accept()
            msg.open()
            msg.reject()
        }
        property bool ok: colors.color.r === 1 && fonts.font.pixelSize === 19 && !msg.visible && msg.result === P.Dialog.Rejected
    }"#,
    );
    assert!(o.get_named("ok").unwrap().truthy());
}

#[test]
fn panels_answer() {
    let e = Engine::new(tests::Source(
        r#"import QtQuick
    import QtQuick.Window
    import Qt.labs.platform as P
    Window {
        id: root
        property string said
        P.MessageDialog {
            buttons: P.MessageDialog.Yes | P.MessageDialog.No
            text: "Sure?"
            onClicked: b => root.said += `clicked ${b} ${result} ${visible},`
            onYesClicked: root.said += "yes,"
            onNoClicked: root.said += "no,"
            onAccepted: root.said += "accepted,"
            onRejected: root.said += "rejected,"
        }
        P.ColorDialog { color: "red"; onAccepted: root.said += `color ${color},` }
    }"#
        .into(),
    ));
    dux_quick::register(&e);
    crate::register(&e);
    let root = e.create("file:///tmp/Test.qml").unwrap();
    let Value::List(all) = root.get_named("data").unwrap() else { panic!() };
    let of = |class| all.to_vec().into_iter().find(|o| o.is_class(class)).unwrap();
    let show = |o: &Obj| {
        o.set_quiet(dialog::VISIBLE, true);
        show_panel(o);
        o.state::<Dialog>().unwrap().panel.borrow().clone().unwrap()
    };
    let tell = |p: &Obj, name: &str, a: &[Value]| p.emit(p.ty().signal_named(name).unwrap(), a);
    let message = of(&MESSAGE);
    let panel = show(&message);
    assert_eq!(panel.get_named("text").unwrap().text().as_ref(), "Sure?");
    assert!(panel.get_named("visible").unwrap().truthy());
    tell(&panel, "buttonClicked", &[(1 << 14).into(), 5.into()]);
    tell(&panel, "accepted", &[]);
    assert!(!panel.get_named("visible").unwrap().truthy());
    let panel = show(&message);
    tell(&panel, "buttonClicked", &[(1 << 16).into(), 6.into()]);
    tell(&panel, "rejected", &[]);
    let panel = show(&message);
    tell(&panel, "rejected", &[]);
    let panel = show(&of(&COLOR));
    assert_eq!(panel.get_named("selectedColor").unwrap().text().as_ref(), "#ff0000");
    give(&panel, "selectedColor", Value::Color(dux_scene::Color::rgba(0., 0., 1., 1.)));
    tell(&panel, "accepted", &[]);
    assert_eq!(
        root.get_named("said").unwrap().text().as_ref(),
        "clicked 16384 16384 false,yes,accepted,clicked 65536 65536 false,no,rejected,rejected,color #0000ff,"
    );
    root.destroy();
    e.shut_down()
}
