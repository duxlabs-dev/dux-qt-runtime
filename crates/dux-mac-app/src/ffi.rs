//! The runtime library, and the calls of macOS that have no safe binding.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, OsString, c_char, c_int};
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::OnceLock;

use block2::RcBlock;
use libloading::Library;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidMountNotification, NSWorkspaceDidRenameVolumeNotification,
    NSWorkspaceDidUnmountNotification, NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{
    NSArray, NSFileManager, NSNotification, NSNotificationName, NSNumber, NSString, NSURL, NSURLResourceKey,
    NSURLVolumeIsEjectableKey, NSURLVolumeIsLocalKey, NSURLVolumeIsRemovableKey, NSURLVolumeNameKey,
    NSURLVolumeTotalCapacityKey, NSURLVolumeTypeNameKey, NSUserDefaults, NSVolumeEnumerationOptions,
};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use objc2_uniform_type_identifiers::UTType;

/// `dqr_main` of `dux_qt_runtime.h`.
type Main = unsafe extern "C" fn(argc: c_int, argv: *const *const c_char) -> c_int;
type AppHandler = unsafe extern "C" fn(event: c_int, text: *const c_char);
/// `dqr_set_app_handler`, which only our runtime has.
type SetAppHandler = extern "C" fn(handler: Option<AppHandler>);

/// What macOS tells the app.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// Opened again while it runs, as by a click on the Dock.
    Reopen,
    /// A link or a file, as a URL.
    Open(String),
    Dark(bool),
}

static LISTENER: OnceLock<fn(Event)> = OnceLock::new();

/// # Safety
///
/// `text` is null or a C string that lives until this returns, as the runtime promises for its handler.
unsafe extern "C" fn app_event(event: c_int, text: *const c_char) {
    // SAFETY: as above.
    let text = (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_string_lossy());
    let event = match (event, text) {
        (1, _) => Event::Reopen,
        (2, Some(url)) => Event::Open(url.into_owned()),
        (3, Some(scheme)) => Event::Dark(scheme == "dark"),
        _ => return,
    };
    if let Some(listener) = LISTENER.get() {
        listener(event);
    }
}

pub struct Runtime(Library);

impl Runtime {
    pub fn load(path: &Path) -> Result<Self, String> {
        // SAFETY: the library is the one signed with this app, and runs nothing of note when loaded.
        unsafe { Library::new(path) }.map(Self).map_err(|e| e.to_string())
    }

    /// Runs the UI on the calling thread, which has to be the main one. Returns when the app ends.
    pub fn run(&self, arguments: &[&str], listener: fn(Event)) -> Result<c_int, String> {
        _ = LISTENER.set(listener);
        // SAFETY: a runtime with this name has it with this type.
        if let Ok(set) = unsafe { self.0.get::<SetAppHandler>(b"dqr_set_app_handler\0") } {
            set(Some(app_event));
        }
        // SAFETY: as in the header.
        let main = unsafe { self.0.get::<Main>(b"dqr_main\0") }.map_err(|e| e.to_string())?;
        let strings = arguments.iter().map(|a| CString::new(*a)).collect::<Result<Vec<_>, _>>();
        let strings = strings.map_err(|e| e.to_string())?;
        let mut argv: Vec<*const c_char> = strings.iter().map(|s| s.as_ptr()).collect();
        argv.push(std::ptr::null());
        // SAFETY: as many C strings as said, which live until it returns.
        Ok(unsafe { main(arguments.len() as c_int, argv.as_ptr()) })
    }
}

/// Changes the variables of this process, which the runtime reads. Fails once there are other threads, which might read
/// them at the same time.
pub fn set_environment(all: impl IntoIterator<Item = (String, OsString)>) -> Result<(), String> {
    let threads = threads().ok_or("macOS doesn't say how many threads there are.")?;
    if threads != 1 {
        return Err(format!("The environment can't change with {threads} threads."));
    }
    for (name, value) in all {
        // SAFETY: this thread is the only one, so none reads them or starts another meanwhile.
        unsafe { std::env::set_var(name, value) };
    }
    Ok(())
}

fn threads() -> Option<i32> {
    let mut info = MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = c_int::try_from(size_of::<libc::proc_taskinfo>()).ok()?;
    let id = c_int::try_from(std::process::id()).ok()?;
    // SAFETY: writes no more than `size` bytes to `info`, which has them.
    let written = unsafe { libc::proc_pidinfo(id, libc::PROC_PIDTASKINFO, 0, info.as_mut_ptr().cast(), size) };
    // SAFETY: all of it is written, and it is made of plain numbers.
    (written == size).then(|| unsafe { info.assume_init() }.pti_threadnum)
}

/// What the user chose, without needing the app to run yet.
pub fn dark() -> bool {
    let style = NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str("AppleInterfaceStyle"));
    style.is_some_and(|style| style.to_string().eq_ignore_ascii_case("dark"))
}

/// Calls whenever the Mac wakes, for as long as the program runs.
pub fn on_wake(f: impl Fn() + 'static) {
    // SAFETY: AppKit's own constant.
    on(unsafe { NSWorkspaceDidWakeNotification }, f);
}

/// Calls whenever a disk comes, goes or gets another name.
pub fn on_volumes(f: impl Fn() + Clone + 'static) {
    // SAFETY: AppKit's own constants.
    let names = unsafe {
        [NSWorkspaceDidMountNotification, NSWorkspaceDidUnmountNotification, NSWorkspaceDidRenameVolumeNotification]
    };
    for name in names {
        on(name, f.clone());
    }
}

fn on(name: &NSNotificationName, f: impl Fn() + 'static) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| f());
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: without a queue the block runs on the posting thread, which is the main one for these.
    let observer = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
    // The center keeps it as well, and it is never taken out.
    drop(observer);
}

#[derive(Clone, Debug)]
pub struct Volume {
    pub path: String,
    pub name: String,
    /// Of the file system, as `apfs`.
    pub kind: String,
    pub size: u64,
    pub removable: bool,
    pub ejectable: bool,
}

/// The volumes the Finder would show, without those of servers.
pub fn volumes() -> Vec<Volume> {
    // SAFETY: Foundation's own constants.
    let keys: [&NSURLResourceKey; 6] = unsafe {
        [
            NSURLVolumeNameKey,
            NSURLVolumeTypeNameKey,
            NSURLVolumeTotalCapacityKey,
            NSURLVolumeIsRemovableKey,
            NSURLVolumeIsEjectableKey,
            NSURLVolumeIsLocalKey,
        ]
    };
    let [name, kind, size, removable, ejectable, local] = keys;
    let keys = NSArray::from_slice(&keys);
    let files = NSFileManager::defaultManager();
    let shown = NSVolumeEnumerationOptions::SkipHiddenVolumes;
    let urls = files.mountedVolumeURLsIncludingResourceValuesForKeys_options(Some(&keys), shown);
    let volume = |url: Retained<NSURL>| {
        let values = url.resourceValuesForKeys_error(&keys).ok()?;
        let text = |key| Some(values.objectForKey(key)?.downcast::<NSString>().ok()?.to_string());
        let number = |key| values.objectForKey(key).and_then(|v| v.downcast::<NSNumber>().ok());
        let is = |key| number(key).is_some_and(|n| n.boolValue());
        is(local).then_some(())?;
        Some(Volume {
            path: url.path()?.to_string(),
            name: text(name)?,
            kind: text(kind).unwrap_or_default(),
            size: number(size).map_or(0, |n| n.unsignedLongLongValue()),
            removable: is(removable),
            ejectable: is(ejectable),
        })
    };
    urls.map(|urls| urls.iter().filter_map(volume).collect()).unwrap_or_default()
}

/// The app that opens files with this ending, and all that could.
pub fn openers(ending: &str) -> (Option<PathBuf>, Vec<PathBuf>) {
    let Some(kind) = UTType::typeWithFilenameExtension(&NSString::from_str(ending)) else { return (None, Vec::new()) };
    let workspace = NSWorkspace::sharedWorkspace();
    let path = |url: Retained<NSURL>| url.path().map(|p| PathBuf::from(p.to_string()));
    let first = workspace.URLForApplicationToOpenContentType(&kind).and_then(path);
    (first, workspace.URLsForApplicationsToOpenContentType(&kind).iter().filter_map(path).collect())
}

/// The agent of the bundle that opens the app at login.
pub struct LoginItem(Retained<SMAppService>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginStatus {
    Off,
    On,
    /// The user has to allow it in System Settings.
    Waiting,
}

impl LoginItem {
    pub fn new(plist: &str) -> Self {
        // SAFETY: takes the name of a file in the bundle, which doesn't have to exist.
        Self(unsafe { SMAppService::agentServiceWithPlistName(&NSString::from_str(plist)) })
    }

    pub fn status(&self) -> LoginStatus {
        // SAFETY: a getter without conditions.
        match unsafe { self.0.status() } {
            SMAppServiceStatus::Enabled => LoginStatus::On,
            SMAppServiceStatus::RequiresApproval => LoginStatus::Waiting,
            _ => LoginStatus::Off,
        }
    }

    pub fn set(&self, on: bool) -> Result<(), String> {
        let done = if on {
            // SAFETY: only reports errors.
            unsafe { self.0.registerAndReturnError() }
        } else {
            // SAFETY: as above.
            unsafe { self.0.unregisterAndReturnError() }
        };
        done.map_err(|e| e.localizedDescription().to_string())
    }

    pub fn show_settings() {
        // SAFETY: opens System Settings, nothing more.
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_runtime_tells() {
        static HEARD: std::sync::Mutex<Vec<Event>> = std::sync::Mutex::new(Vec::new());
        _ = LISTENER.set(|event| HEARD.lock().unwrap().push(event));
        let tell = |event, text: Option<&CStr>| {
            // SAFETY: the texts are literals.
            unsafe { app_event(event, text.map_or(std::ptr::null(), CStr::as_ptr)) }
        };
        tell(1, None);
        tell(2, Some(c"file:///a"));
        tell(2, None);
        tell(3, Some(c"dark"));
        tell(9, Some(c"x"));
        assert_eq!(*HEARD.lock().unwrap(), [Event::Reopen, Event::Open("file:///a".into()), Event::Dark(true)]);
    }

    #[test]
    fn the_environment_holds_still_with_other_threads() {
        // The test runner has some.
        assert!(threads().unwrap() > 1);
        assert!(set_environment([("DUX_TEST_NEVER".to_owned(), "1".into())]).is_err());
        assert!(std::env::var_os("DUX_TEST_NEVER").is_none());
    }
}
