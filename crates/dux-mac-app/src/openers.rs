//! What opens which files, and pictures of files, in the form of a Linux desktop's: `.desktop` files, `mimeapps.list`
//! and a thumbnailer.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{io, iter};

use crate::ffi;

/// Comes last, so that where it is, the rest is as well.
pub const LIST: &str = "mimeapps.list";

/// Asks macOS about each type in `globs`, and writes what it says to the folder `share`.
pub fn write(globs: &Path, share: &Path) -> io::Result<()> {
    let folder = share.join("applications");
    fs::create_dir_all(&folder)?;
    let mut apps: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    let mut firsts = Vec::new();
    for (kind, ending) in endings(&fs::read_to_string(globs)?) {
        let (first, all) = ffi::openers(&ending);
        for app in all {
            apps.entry(app).or_default().push(kind.clone());
        }
        firsts.extend(first.map(|app| (kind, app)));
    }
    let entries: BTreeMap<PathBuf, String> =
        apps.into_iter().filter_map(|(app, kinds)| entry(&app, &kinds).map(|text| (app, text))).collect();
    let ids = ids(entries.keys());
    let mut defaults = String::from("[Default Applications]\n");
    for (kind, app) in &firsts {
        if let Some(id) = ids.get(app) {
            defaults += &format!("{kind}={id}\n");
        }
    }
    let files: BTreeMap<&str, &String> = ids.iter().map(|(app, id)| (id.as_str(), &entries[*app])).collect();
    for old in fs::read_dir(&folder)? {
        let old = old?;
        if !files.contains_key(&*old.file_name().to_string_lossy()) {
            fs::remove_file(old.path())?;
        }
    }
    for (name, text) in &files {
        replace(&folder.join(name), text)?;
    }
    replace(&share.join(LIST), &defaults)
}

/// The daemon watches the dates, and may be reading.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    if fs::read_to_string(path).is_ok_and(|before| before == text) {
        return Ok(());
    }
    let new = path.with_extension("new");
    fs::write(&new, text)?;
    fs::rename(new, path)
}

/// The types with the first plain ending of each, from lines like `50:image/png:*.png`.
fn endings(globs: &str) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    for line in globs.lines().filter(|line| !line.starts_with('#')) {
        let mut parts = line.splitn(3, ':').skip(1);
        let Some((kind, pattern)) = parts.next().zip(parts.next()) else { continue };
        let Some(ending) = pattern.strip_prefix("*.").filter(|e| !e.contains('.')) else { continue };
        all.entry(kind.to_owned()).or_insert_with(|| ending.to_owned());
    }
    all
}

fn id(app: &Path) -> Option<String> {
    let name = app.file_stem()?.to_str()?;
    Some(format!("{}.desktop", name.replace(|c: char| c.is_whitespace() || "=;/".contains(c), "-")))
}

/// The first in order of their paths has the plain name, whatever type it is met with first.
fn ids<'a>(apps: impl IntoIterator<Item = &'a PathBuf>) -> BTreeMap<&'a PathBuf, String> {
    let mut taken = BTreeSet::new();
    let mut all = BTreeMap::new();
    for app in apps {
        let Some(plain) = id(app) else { continue };
        let name = plain.trim_end_matches(".desktop");
        let numbered = (2..).map(|n| format!("{name}-{n}.desktop"));
        // Most disks of macOS don't tell capitals apart.
        if let Some(id) = iter::once(plain.clone()).chain(numbered).find(|id| taken.insert(id.to_lowercase())) {
            all.insert(app, id);
        }
    }
    all
}

fn entry(app: &Path, kinds: &[String]) -> Option<String> {
    let name = app.file_stem()?.to_str()?;
    let path = app.to_str().filter(|p| !p.contains(['\n', '"', '\\', '`', '$']))?.replace('%', "%%");
    let kinds = kinds.join(";");
    Some(format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=/usr/bin/open -a \"{path}\" %F\nMimeType={kinds};\n"
    ))
}

/// Draws a picture of the file no larger than `size` with Quick Look.
pub fn thumbnail(size: &str, from: &Path, to: &Path) -> Result<(), String> {
    let folder = to.parent().ok_or("no folder")?.join(format!("quicklook-{}", std::process::id()));
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let mut draw = Command::new("/usr/bin/qlmanage");
    draw.args(["-t", "-s", size, "-o"]).arg(&folder).arg(from).stdout(Stdio::null()).stderr(Stdio::null());
    let done = draw.status().map_err(|e| e.to_string()).and_then(|_| {
        let picture = fs::read_dir(&folder).ok().and_then(|mut all| all.next()?.ok());
        let picture = picture.ok_or("Quick Look has no picture of it.")?;
        fs::rename(picture.path(), to).map_err(|e| e.to_string())
    });
    _ = fs::remove_dir_all(&folder);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLOBS: &str = include_str!("../../../xtask/apps/files/share/mime/globs2");

    #[test]
    fn types_and_their_endings() {
        let all = endings(GLOBS);
        assert_eq!(all["image/jpeg"], "jpg");
        // Its only endings have two parts or are shorter names of them.
        assert_eq!(all["application/x-compressed-tar"], "tgz");
        assert!(!all.contains_key("text/x-makefile"));
    }

    #[test]
    fn an_app_as_a_desktop_file() {
        let text = entry(Path::new("/Applications/A 100% b.app"), &["a/b".into(), "c/d".into()]).unwrap();
        assert!(text.contains("\nExec=/usr/bin/open -a \"/Applications/A 100%% b.app\" %F\n"));
        assert!(text.contains("\nMimeType=a/b;c/d;\n"));
        assert!(entry(Path::new("/A\"b.app"), &[]).is_none());
        assert_eq!(id(Path::new("/A/Text Edit.app")).unwrap(), "Text-Edit.desktop");
    }

    #[test]
    fn apps_of_the_same_name_have_files_of_their_own() {
        let paths = ["/A/A B.app", "/A/Foo.app", "/B/A-B.app", "/B/Foo.app", "/C/Foo.app"].map(PathBuf::from);
        let ids = ids(&paths);
        let ids: Vec<&str> = paths.iter().map(|p| ids[p].as_str()).collect();
        assert_eq!(ids, ["A-B.desktop", "Foo.desktop", "A-B-2.desktop", "Foo-2.desktop", "Foo-3.desktop"]);
    }

    #[test]
    fn asks_macos_and_replaces_what_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let globs = dir.path().join("globs2");
        fs::write(&globs, "50:text/plain:*.txt\n").unwrap();
        let old = dir.path().join("applications/gone.desktop");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "").unwrap();
        write(&globs, dir.path()).unwrap();
        assert!(!old.exists());
        let list = fs::read_to_string(dir.path().join(LIST)).unwrap();
        let app = list.lines().find_map(|l| l.strip_prefix("text/plain=")).unwrap();
        let text = fs::read_to_string(dir.path().join("applications").join(app)).unwrap();
        assert!(text.contains("MimeType=text/plain;"));
    }
}
