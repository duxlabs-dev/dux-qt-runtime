//! "Start at login". The daemon writes and removes the file a Linux desktop would read, and macOS follows it.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::ffi::{LoginItem, LoginStatus};

/// At the start the user's choice in System Settings holds, whatever the file says.
pub fn adopt(plist: &str, file: &Path) {
    let on = LoginItem::new(plist).status() != LoginStatus::Off;
    let done = match (on, file.exists()) {
        (true, false) => fs::write(file, "[Desktop Entry]\n"),
        (false, true) => fs::remove_file(file),
        _ => Ok(()),
    };
    if let Err(e) = done {
        eprintln!("{}: {e}", file.display());
    }
}

/// After the file came or went. Without `allowed` it goes again: a profile to try things out starts at no login.
pub fn follow(plist: &str, file: &Path, allowed: bool) {
    let wanted = file.exists();
    if !allowed {
        if wanted {
            eprintln!("A profile doesn't start at login.");
            remove(file);
        }
        return;
    }
    let item = LoginItem::new(plist);
    if wanted == (item.status() != LoginStatus::Off) {
        return;
    }
    if let Err(e) = item.set(wanted) {
        eprintln!("The login item: {e}");
    }
    match (wanted, item.status()) {
        (true, LoginStatus::Off) => remove(file),
        (true, LoginStatus::Waiting) => LoginItem::show_settings(),
        _ => {}
    }
}

fn remove(file: &Path) {
    if let Err(e) = fs::remove_file(file)
        && e.kind() != ErrorKind::NotFound
    {
        eprintln!("{}: {e}", file.display());
    }
}
