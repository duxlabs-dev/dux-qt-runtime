//! GStreamer's list of its plugins, which all programs of a user share. The first program to need it looks through them
//! all, and again after each update. That takes seconds where it wakes a second graphics card. So here the list is taken
//! as it is, and where there is none a process of its own makes one without the plugins that ask a card. The next other
//! program that uses GStreamer completes it.

use std::ffi::{CString, OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::gst::{self, Api};

/// Those that start a card's driver to be listed. None is needed but for the decoders of NVIDIA and of Intel's older
/// way, and `load_rest` finds these where nothing else decodes a video.
const SLOW: [&str; 6] = ["nvcodec", "hip", "vulkan", "qsv", "msdk", "amfcodec"];
const NVIDIA: u64 = 3;

/// Holds, for a process that makes the list, the id of the one that started it.
const HELPS: &str = "__DUX_GSTREAMER_PLUGINS_FOR";
/// What this program is started with to make the list: its own arguments, since it may be another that loads this library.
/// Without them there is no such process.
static HELPERS_WORDS: OnceLock<Vec<OsString>> = OnceLock::new();
/// The list was taken as it is.
static AS_LISTED: AtomicBool = AtomicBool::new(false);

/// Whether this process was started to make the list, which is then done.
pub fn helped() -> bool {
    let parent = std::os::unix::process::parent_id().to_string();
    let is_meant = std::env::var_os(HELPS).is_some_and(|by| by == *parent);
    if is_meant {
        gst::list_plugins();
    } else {
        _ = HELPERS_WORDS.set(std::env::args_os().skip(1).collect());
    }
    is_meant
}

/// Whether a list is to be made, which is better done before it is needed.
pub fn is_missing() -> bool {
    HELPERS_WORDS.get().is_some() && file().is_some_and(|f| !f.exists())
}

/// Sees to it that there is a list, and says whether it can be taken as it is. The library has to be loaded.
pub fn list() -> bool {
    let Some(file) = file().filter(|_| HELPERS_WORDS.get().is_some()) else { return false };
    if !file.exists()
        && let Some(links) = links()
        && link(&links).is_ok()
        && let Some(mut helper) = helper()
    {
        _ = helper.env("GST_PLUGIN_SYSTEM_PATH_1_0", links).status();
    }
    let there = file.exists();
    AS_LISTED.store(there, Ordering::Relaxed);
    there
}

/// For a video without a decoder: loads what isn't in the list, once. Whether there may be one now.
pub fn load_rest(a: &Api) -> bool {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !AS_LISTED.load(Ordering::Relaxed) || DONE.swap(true, Ordering::Relaxed) {
        return false;
    }
    let text = |p: &Path| CString::new(p.as_os_str().as_bytes()).ok();
    let links = links().filter(|_| is_ours());
    for folder in folders() {
        if let Some(links) = &links {
            let is_new = |p: &PathBuf| p.file_name().is_some_and(|n| !links.join(n).exists());
            for plugin in plugins(&folder).filter(is_new).filter_map(|p| text(&p)) {
                (a.gst_plugin_load_file)(plugin.as_c_str().into(), None);
            }
        } else if let (Some(registry), Some(folder)) = ((a.gst_registry_get)(), text(&folder)) {
            (a.gst_registry_scan_path)(registry, folder.as_c_str().into());
        }
    }
    complete();
    true
}

/// A video is to be drawn by the card that has these layouts. NVIDIA's decoders come first in GStreamer, and wake its card
/// to decode what another one draws, which then goes through the processor.
pub fn drawn_with(a: &Api, layouts: impl Iterator<Item = u64>) {
    static DONE: AtomicBool = AtomicBool::new(false);
    /// Below those of the processor, but still in question.
    const LAST: u32 = 64;
    let mut makers = layouts.map(|l| l >> 56).filter(|m| *m != 0).peekable();
    if makers.peek().is_none() || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    if makers.any(|m| m == NVIDIA) {
        if is_ours() {
            complete()
        }
    } else if std::env::var_os("GST_PLUGIN_FEATURE_RANK").is_none()
        && let Some(registry) = (a.gst_registry_get)()
        && let Some(all) = (a.gst_registry_get_feature_list_by_plugin)(registry, c"nvcodec".into())
    {
        all.take().iter().for_each(|f| (a.gst_plugin_feature_set_rank)(f, LAST))
    }
}

/// Of the two decoders of the processor for VP9, GStreamer takes libvpx's. FFmpeg's needs 34 % less of it for 1080p60 and
/// 15 % less for 4K30, with 62 and 154 MB more memory. One of a card comes before both, as ever.
pub fn prefer(a: &Api) {
    let ranks = std::env::var("GST_PLUGIN_FEATURE_RANK").unwrap_or_default();
    if !ranks_one(&ranks, &["avdec_vp9", "vp9dec"])
        && let Some(registry) = (a.gst_registry_get)()
        && let Some(ffmpeg) = (a.gst_registry_lookup_feature)(registry, c"avdec_vp9".into())
        && let Some(vpx) = (a.gst_registry_lookup_feature)(registry, c"vp9dec".into())
    {
        // Those of cards have libvpx's or more.
        let first = (a.gst_plugin_feature_get_rank)(&vpx).saturating_sub(1);
        if (a.gst_plugin_feature_get_rank)(&ffmpeg) < first {
            (a.gst_plugin_feature_set_rank)(&ffmpeg, first);
            (a.gst_plugin_feature_set_rank)(&vpx, first.saturating_sub(1));
        }
    }
}

/// Whether GStreamer's variable for ranks, `name:rank,...`, says something of one of these.
fn ranks_one(ranks: &str, names: &[&str]) -> bool {
    ranks.split(',').filter_map(|r| r.split_once(':')).any(|(name, _)| names.contains(&name.trim()))
}

/// Has the whole list made, for the programs after this one.
fn complete() {
    let Some(mut helper) = helper() else { return };
    // It is waited for, or it stays as a zombie.
    _ = std::thread::Builder::new().name("gst-plugins".into()).spawn(move || helper.status());
}

fn helper() -> Option<Command> {
    // The link still leads to this program after an update has replaced its file.
    let mut c = Command::new("/proc/self/exe");
    c.args(HELPERS_WORDS.get()?).env(HELPS, std::process::id().to_string());
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    Some(c)
}

fn home(variable: &str, below: &str) -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    set(variable).or_else(|| Some(set("HOME")?.join(below)))
}

/// Where GStreamer has the list. Not if somebody chose another place, who then sees to it.
fn file() -> Option<PathBuf> {
    let is_chosen = ["GST_REGISTRY_1_0", "GST_REGISTRY"].iter().any(|v| std::env::var_os(v).is_some());
    let name = format!("gstreamer-1.0/registry.{}.bin", std::env::consts::ARCH);
    (!is_chosen).then(|| home("XDG_CACHE_HOME", ".cache"))?.map(|cache| cache.join(name))
}

/// The folder of links to the plugins that aren't slow. The list has their paths, so it stays.
fn links() -> Option<PathBuf> {
    Some(home("XDG_CACHE_HOME", ".cache")?.join("dux-gstreamer/plugins"))
}

/// Whether the list there is came from the links.
fn is_ours() -> bool {
    let (Some(file), Some(links)) = (file(), links()) else { return false };
    let links = links.as_os_str().as_bytes();
    std::fs::read(file).is_ok_and(|list| list.windows(links.len()).any(|w| w == links))
}

fn link(links: &Path) -> io::Result<()> {
    std::fs::create_dir_all(links)?;
    let mut any = false;
    for plugin in folders().iter().flat_map(|f| plugins(f)).filter(|p| !is_slow(p)) {
        let link = links.join(plugin.file_name().unwrap_or_default());
        any = true;
        // One from before may lead to where the plugin was.
        if std::fs::read_link(&link).is_ok_and(|to| to != plugin) {
            std::fs::remove_file(&link)?;
        }
        match std::os::unix::fs::symlink(&plugin, &link) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => (),
        }
    }
    if any { Ok(()) } else { Err(io::ErrorKind::NotFound.into()) }
}

/// Where GStreamer looks for its plugins, but for what `GST_PLUGIN_PATH` adds, which it does in any case.
fn folders() -> Vec<PathBuf> {
    let set = ["GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PLUGIN_SYSTEM_PATH"].iter().find_map(std::env::var_os);
    if let Some(all) = set {
        return std::env::split_paths(&all).filter(|p| p.is_absolute()).collect();
    }
    let own = home("XDG_DATA_HOME", ".local/share").map(|p| p.join("gstreamer-1.0/plugins"));
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    own.into_iter().chain(beside_library(&maps)).collect()
}

/// The system's are beside the library itself.
fn beside_library(maps: &str) -> Option<PathBuf> {
    let library =
        maps.lines().find_map(|l| l.find('/').map(|i| &l[i..]).filter(|p| p.contains("/libgstreamer-1.0.so")))?;
    Some(Path::new(library).with_file_name("gstreamer-1.0"))
}

fn plugins(folder: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    all.filter(|p| p.extension() == Some(OsStr::new("so")))
}

fn is_slow(plugin: &Path) -> bool {
    let name = plugin.file_stem().and_then(OsStr::to_str).and_then(|n| n.strip_prefix("libgst"));
    #[cfg(test)]
    if matches!(name, Some("vpx" | "libav")) && std::env::var_os(tests::ROLE).is_some() {
        return true;
    }
    name.is_some_and(|n| SLOW.contains(&n))
}

#[cfg(test)]
mod tests {
    use super::super::{Picture, Stream, Takes};
    use super::*;

    pub const ROLE: &str = "DUX_TEST_PLUGINS";

    #[test]
    fn plugins_are_beside_the_library() {
        let maps = "aaaa-bbbb r-xp 00000000 08:02 173521 /usr/bin/dbus daemon\n7f35-7f36 rw-p 00000000 00:00 0\n\
                    7f37-7f38 r--p 00000000 fe:01 12 /usr/lib64/libgstreamer-1.0.so.0.2810.0\n";
        assert_eq!(beside_library(maps), Some("/usr/lib64/gstreamer-1.0".into()));
        assert_eq!(beside_library(""), None);
        let slow = ["libgstnvcodec.so", "libgstva.so", "libgsthip.so", "libgsthls.so"].map(|n| is_slow(Path::new(n)));
        assert_eq!(slow, [true, false, true, false]);
    }

    #[test]
    fn ranks_of_others_say_nothing_of_ours() {
        let ours = |ranks| ranks_one(ranks, &["avdec_vp9", "vp9dec"]);
        assert!(!ours("") && !ours("vavp9dec:NONE,nvvp9dec:NONE"));
        assert!(ours("vp9dec:MAX") && ours("vavp9dec:NONE, avdec_vp9:0"));
    }

    #[test]
    #[ignore = "requires GStreamer with the VP8 plugin and FFmpeg's decoders"]
    fn ffmpeg_decodes_vp9_unless_a_card_does() {
        let a = gst::api().unwrap();
        let registry = (a.gst_registry_get)().unwrap();
        let rank = |name| (a.gst_plugin_feature_get_rank)(&(a.gst_registry_lookup_feature)(registry, name).unwrap());
        // Those of cards have 256 or more.
        assert_eq!((rank(c"avdec_vp9".into()), rank(c"vp9dec".into())), (255, 254));
        // What isn't asked about stays as it is.
        assert_eq!(rank(c"vp8dec".into()), 256);
    }

    fn myself(test: &str) -> Vec<OsString> {
        ["--ignored", "--exact", test].map(OsString::from).into()
    }

    /// In a home without a list, and with all that decodes VP8 taken for slow.
    #[test]
    #[ignore = "requires GStreamer with the WebM and VP8 plugins"]
    fn a_first_video_waits_for_no_card() {
        let home = std::env::temp_dir().join(format!("dux-plugins-{}", std::process::id()));
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(myself("platform::plugins::tests::plays")).env(ROLE, "1").env("XDG_CACHE_HOME", &home);
        for v in ["GST_REGISTRY", "GST_REGISTRY_1_0", "GST_PLUGIN_PATH", "GST_PLUGIN_PATH_1_0"] {
            c.env_remove(v);
        }
        let out = c.output().unwrap();
        _ = std::fs::remove_dir_all(&home);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    }

    #[test]
    #[ignore = "for a process that a_first_video_waits_for_no_card starts"]
    fn plays() {
        if std::env::var_os(ROLE).is_none() {
            return;
        }
        HELPERS_WORDS.set(myself("platform::plugins::tests::lists")).unwrap();
        assert!(is_missing() && gst::api().is_ok() && !is_missing() && is_ours());
        let listed = || std::fs::read(file().unwrap()).unwrap().windows(6).any(|w| w == b"vp8dec");
        assert!(!listed());
        let url = url::Url::from_file_path(crate::fixture("red.webm")).unwrap();
        let mut s = Stream::open(url.as_str(), None, Takes::default()).unwrap();
        assert!(s.info.video == 1 && matches!(s.tick().unwrap().pixels, Some(Picture::Pixels(_))));
        // The next program has it from the start.
        let start = std::time::Instant::now();
        while is_ours() {
            assert!(start.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(listed());
    }

    #[test]
    #[ignore = "for a process that plays starts"]
    fn lists() {
        if std::env::var_os(ROLE).is_some() {
            assert!(gst::list_plugins())
        }
    }
}
