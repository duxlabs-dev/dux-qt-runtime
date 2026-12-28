//! The file dialog of Windows, on a thread of its own: it only returns once it is answered.

use std::cell::Cell;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use dux_scene::FileDialogKind;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IBindCtx,
};
use windows::Win32::System::Ole::IOleWindow;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FDE_OVERWRITE_RESPONSE, FDE_SHAREVIOLATION_RESPONSE, FDEOR_DEFAULT, FDESVR_DEFAULT, FOS_ALLOWMULTISELECT,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
    FileSaveDialog, IFileDialog, IFileDialogEvents, IFileDialogEvents_Impl, IFileOpenDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Interface, PCWSTR, Ref, Result, implement};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

/// What the dialog is to be, with nothing in it that belongs to the main thread.
pub struct Ask {
    pub kind: FileDialogKind,
    pub title: String,
    pub folder: Option<PathBuf>,
    pub name: String,
    /// The label, and patterns such as `*.png;*.jpg`.
    pub filters: Vec<(String, String)>,
    pub filter: usize,
    pub accept: String,
    /// The window that waits for it.
    pub owner: Option<isize>,
}

pub enum Told {
    Filter(usize),
    /// The last it tells.
    Files(Option<Vec<PathBuf>>),
}

/// Takes the dialog off the screen, from any thread.
#[derive(Clone, Default)]
pub struct Closer(Arc<Shown>);

#[derive(Default)]
struct Shown {
    window: AtomicUsize,
    unwanted: AtomicBool,
}

impl Closer {
    pub fn close(&self) {
        self.0.unwanted.store(true, Ordering::SeqCst);
        self.act();
    }

    /// Whichever of the two comes last, the window or the wish to close it, finds the other.
    fn act(&self) {
        let window = self.0.window.load(Ordering::SeqCst);
        if window != 0 && self.0.unwanted.load(Ordering::SeqCst) {
            // SAFETY: a window that is gone is an error.
            unsafe { PostMessageW(std::ptr::with_exposed_provenance_mut(window), WM_CLOSE, 0, 0) };
        }
    }
}

pub fn open(ask: Ask, tell: impl Fn(Told) + Send + 'static) -> Closer {
    let closer = Closer::default();
    let own = closer.clone();
    std::thread::spawn(move || {
        let tell: Rc<dyn Fn(Told)> = Rc::new(tell);
        let files = run(&ask, &own, &tell);
        own.0.window.store(0, Ordering::SeqCst);
        tell(Told::Files(files));
    });
    closer
}

/// COM on this thread, until it is dropped.
struct Com;

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: made only after it was set up on this thread, and outlives all that uses it.
        unsafe { CoUninitialize() };
    }
}

fn run(ask: &Ask, closer: &Closer, tell: &Rc<dyn Fn(Told)>) -> Option<Vec<PathBuf>> {
    // SAFETY: the thread is new, so that nothing on it expects another kind.
    let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok();
    if let Err(e) = ready {
        eprintln!("dux-rune: the file dialog: {e}");
        return None;
    }
    let _com = Com;
    match shown(ask, closer, tell) {
        Ok(files) => Some(files),
        Err(e) => {
            // `ERROR_CANCELLED`, as an `HRESULT`.
            if e.code().0 as u32 != 0x8007_04c7 {
                eprintln!("dux-rune: the file dialog: {e}");
            }
            None
        }
    }
}

fn shown(ask: &Ask, closer: &Closer, tell: &Rc<dyn Fn(Told)>) -> Result<Vec<PathBuf>> {
    let class = if ask.kind == FileDialogKind::Save { &FileSaveDialog } else { &FileOpenDialog };
    let owner = ask.owner.map(|w| HWND(std::ptr::with_exposed_provenance_mut::<c_void>(w as usize)));
    let sink = Sink { closer: closer.clone(), filter: Cell::new(ask.filter), tell: tell.clone() };
    let sink: IFileDialogEvents = sink.into();
    let (names, specs): (Vec<_>, Vec<_>) =
        ask.filters.iter().map(|(n, p)| (HSTRING::from(n), HSTRING::from(p))).unzip();
    let filters: Vec<_> = names
        .iter()
        .zip(&specs)
        .map(|(n, s)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(s.as_ptr()) })
        .collect();
    // SAFETY: COM is set up. The strings are there until the dialog has gone, and an owner that is gone is an error.
    unsafe {
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        let more = match ask.kind {
            FileDialogKind::Open => FOS_FILEMUSTEXIST,
            FileDialogKind::OpenMany => FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT,
            FileDialogKind::Save => Default::default(),
            FileDialogKind::Folder => FOS_PICKFOLDERS,
        };
        // Its own include the question before a file is replaced.
        let options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST | more;
        dialog.SetOptions(options)?;
        if !ask.title.is_empty() {
            dialog.SetTitle(&HSTRING::from(&ask.title))?;
        }
        if !ask.accept.is_empty() {
            dialog.SetOkButtonLabel(&HSTRING::from(&ask.accept))?;
        }
        if !ask.name.is_empty() {
            dialog.SetFileName(&HSTRING::from(&ask.name))?;
        }
        if !filters.is_empty() && ask.kind != FileDialogKind::Folder {
            dialog.SetFileTypes(&filters)?;
            // They count from 1.
            dialog.SetFileTypeIndex(ask.filter as u32 + 1)?;
        }
        // One that isn't there leaves the folder of the last time.
        if let Some(folder) = &ask.folder
            && let Ok(folder) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(folder.as_path()), None::<&IBindCtx>)
        {
            dialog.SetFolder(&folder)?;
        }
        let heard = dialog.Advise(&sink)?;
        let answer = dialog.Show(owner);
        dialog.Unadvise(heard)?;
        answer?;
        if ask.kind != FileDialogKind::OpenMany {
            return Ok(vec![path(&dialog.GetResult()?)?]);
        }
        let all = dialog.cast::<IFileOpenDialog>()?.GetResults()?;
        (0..all.GetCount()?).map(|i| path(&all.GetItemAt(i)?)).collect()
    }
}

fn path(item: &IShellItem) -> Result<PathBuf> {
    // SAFETY: the string is ours to free, after the copy is made.
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path.into())
    }
}

#[implement(IFileDialogEvents)]
struct Sink {
    closer: Closer,
    filter: Cell<usize>,
    tell: Rc<dyn Fn(Told)>,
}

impl IFileDialogEvents_Impl for Sink_Impl {
    fn OnFileOk(&self, _: Ref<'_, IFileDialog>) -> Result<()> {
        Ok(())
    }

    fn OnFolderChanging(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<()> {
        Ok(())
    }

    /// It also comes for the first folder, when the window is there.
    fn OnFolderChange(&self, dialog: Ref<'_, IFileDialog>) -> Result<()> {
        // SAFETY: the dialog calls, so it is there.
        let window = unsafe { dialog.ok()?.cast::<IOleWindow>()?.GetWindow()? };
        self.closer.0.window.store(window.0.expose_provenance(), Ordering::SeqCst);
        self.closer.act();
        Ok(())
    }

    fn OnSelectionChange(&self, _: Ref<'_, IFileDialog>) -> Result<()> {
        Ok(())
    }

    fn OnShareViolation(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<FDE_SHAREVIOLATION_RESPONSE> {
        Ok(FDESVR_DEFAULT)
    }

    fn OnTypeChange(&self, dialog: Ref<'_, IFileDialog>) -> Result<()> {
        // SAFETY: the dialog calls, so it is there.
        let now = (unsafe { dialog.ok()?.GetFileTypeIndex()? } as usize).saturating_sub(1);
        if self.filter.replace(now) != now {
            (self.tell)(Told::Filter(now));
        }
        Ok(())
    }

    fn OnOverwrite(&self, _: Ref<'_, IFileDialog>, _: Ref<'_, IShellItem>) -> Result<FDE_OVERWRITE_RESPONSE> {
        Ok(FDEOR_DEFAULT)
    }
}
