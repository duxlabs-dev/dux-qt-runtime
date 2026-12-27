//! Disks, as the UDisks2 of Linux tells of them. Network volumes aren't among them: the daemon finds those itself.

use std::collections::{BTreeMap, HashMap};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};

use rune_dbus::{EncodedBody, Message, ObjectPath, Signature, Value};

use crate::bus::{Bus, Failure, body, invalid, unknown};
use crate::ffi::{self, Volume};

pub const NAME: &str = "org.freedesktop.UDisks2";
const BLOCKS: &str = "/org/freedesktop/UDisks2/block_devices/";
const DRIVES: &str = "/org/freedesktop/UDisks2/drives/";

type Objects = BTreeMap<ObjectPath, BTreeMap<String, HashMap<String, Value>>>;

pub struct Volumes {
    bus: Bus,
    /// The disks of volumes that were just unmounted, by the name of their drive: ejecting comes second.
    unmounted: Mutex<HashMap<String, String>>,
}

impl Volumes {
    pub fn new(bus: Bus) -> Arc<Self> {
        Arc::new(Self { bus, unmounted: Mutex::default() })
    }

    /// Who listens asks for all of them again.
    pub fn changed(&self) {
        self.bus.signal("/org/freedesktop/DBus", "org.freedesktop.DBus", "NameOwnerChanged", &(NAME, ":1.0", ":1.0"));
    }

    pub fn call(&self, interface: &str, member: &str, message: &Message) -> Result<EncodedBody, Failure> {
        let path = message.header.path.as_ref().map_or("", |p| p.as_str());
        let which = path.rsplit('/').next().unwrap_or("");
        match (interface, member) {
            ("org.freedesktop.DBus.ObjectManager", "GetManagedObjects") => body(&(objects(&ffi::volumes())?,)),
            ("org.freedesktop.UDisks2.Filesystem", "Mount") => {
                let mounted = ffi::volumes().into_iter().find(|v| name(v) == which);
                body(&(mounted.ok_or_else(|| failed("macOS mounts disks itself."))?.path,))
            }
            ("org.freedesktop.UDisks2.Filesystem", "Unmount") => {
                let all = ffi::volumes();
                let volume = all.iter().find(|v| name(v) == which).ok_or_else(|| failed("It is gone."))?;
                let disk = disk_of(&run("info", &volume.path)?);
                run("unmount", &volume.path)?;
                if let Some(disk) = disk {
                    self.unmounted().insert(which.to_owned(), disk);
                }
                Ok(EncodedBody::empty())
            }
            ("org.freedesktop.UDisks2.Drive", "Eject") => {
                let mounted = ffi::volumes().into_iter().find(|v| name(v) == which).map(|v| v.path);
                let disk = mounted.or_else(|| self.unmounted().get(which).cloned());
                run("eject", &disk.ok_or_else(|| failed("It is gone."))?)?;
                self.unmounted().remove(which);
                Ok(EncodedBody::empty())
            }
            _ => Err(unknown(member)),
        }
    }

    fn unmounted(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.unmounted.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn failed(text: &str) -> Failure {
    ("org.freedesktop.UDisks2.Error.Failed", text.to_owned())
}

fn run(what: &str, volume: &str) -> Result<String, Failure> {
    let output =
        Command::new("/usr/sbin/diskutil").args([what, volume]).output().map_err(|e| failed(&e.to_string()))?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(text);
    }
    let why = format!("{text}{}", String::from_utf8_lossy(&output.stderr));
    let busy = why.contains("in use") || why.contains("dissented") || why.contains("busy");
    let error = if busy { "org.freedesktop.UDisks2.Error.DeviceBusy" } else { "org.freedesktop.UDisks2.Error.Failed" };
    Err((error, why.trim().to_owned()))
}

/// The whole disk a volume is on, from `diskutil info`.
fn disk_of(info: &str) -> Option<String> {
    let whole = info.lines().find_map(|line| line.trim().strip_prefix("Part of Whole:"))?;
    Some(whole.trim().to_owned()).filter(|d| d.starts_with("disk"))
}

/// The end of a volume's paths on the bus, which allow letters, digits and underscores.
fn name(volume: &Volume) -> String {
    let letter = |b: u8| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("_{b:02x}") };
    volume.path.bytes().map(letter).collect()
}

fn objects(volumes: &[Volume]) -> Result<Objects, Failure> {
    let bytes = |text: &str| Value::Bytes([text.as_bytes(), b"\0"].concat());
    let object = |folder: &str, name: &str| ObjectPath::new(format!("{folder}{name}")).map_err(invalid);
    let list = Signature::new("ay").map_err(invalid)?;
    let mut all = Objects::new();
    for volume in volumes {
        let name = name(volume);
        let drive = object(DRIVES, &name)?;
        let block = [
            ("Device", bytes(&volume.path)),
            ("Drive", Value::ObjectPath(drive.clone())),
            ("IdLabel", Value::Str(volume.name.clone())),
            ("IdType", Value::Str(volume.kind.clone())),
            ("Size", Value::U64(volume.size)),
        ];
        let system = [("MountPoints", Value::Array(list.clone(), vec![bytes(&volume.path)]))];
        let removable = Value::Bool(volume.removable || volume.ejectable);
        let about = [("Removable", removable), ("Ejectable", Value::Bool(volume.ejectable))];
        let own = |all: &[(&str, Value)]| all.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
        let interfaces = [(format!("{NAME}.Block"), own(&block)), (format!("{NAME}.Filesystem"), own(&system))];
        all.insert(object(BLOCKS, &name)?, interfaces.into());
        all.insert(drive, [(format!("{NAME}.Drive"), own(&about))].into());
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_as_udisks_tells_it() {
        let stick = Volume {
            path: "/Volumes/My é".into(),
            name: "My é".into(),
            kind: "msdos".into(),
            size: 8_000,
            removable: true,
            ejectable: true,
        };
        assert_eq!(name(&stick), "_2fVolumes_2fMy_20_c3_a9");
        let all = objects(&[stick]).unwrap();
        let block = &all[&ObjectPath::new(format!("{BLOCKS}_2fVolumes_2fMy_20_c3_a9")).unwrap()];
        assert_eq!(block["org.freedesktop.UDisks2.Block"]["Size"], Value::U64(8_000));
        let Value::ObjectPath(drive) = &block["org.freedesktop.UDisks2.Block"]["Drive"] else { panic!() };
        assert_eq!(all[drive]["org.freedesktop.UDisks2.Drive"]["Ejectable"], Value::Bool(true));
        let points = &block["org.freedesktop.UDisks2.Filesystem"]["MountPoints"];
        assert_eq!(points.value_signature().unwrap().as_str(), "aay");
    }

    #[test]
    fn the_disk_of_a_volume() {
        assert_eq!(disk_of("   Volume Name: a\n   Part of Whole:             disk4\n").as_deref(), Some("disk4"));
        assert_eq!(disk_of("nothing"), None);
    }

    #[test]
    fn this_mac_has_its_own_disk() {
        let root = ffi::volumes().into_iter().find(|v| v.path == "/").unwrap();
        assert!(root.size > 0 && !root.ejectable && !root.name.is_empty());
    }
}
