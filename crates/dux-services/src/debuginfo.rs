//! What `qs --version` tells about the program and the system.
//!
//! Ported from src/core/debuginfo.cpp and src/core/scanenv.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::fmt::Write;

use crate::env::Env;

/// QML configs check this version with `hasVersion()`.
pub const VERSION: (i32, i32, i32) = (0, 4, 93);
/// Features of the next version, which configs can ask for by name.
pub const UNRELEASED_FEATURES: &[&str] = &["icon-color"];

/// `Quickshell.hasVersion()`: whether this is at least a version. At exactly that one, all the features named must be
/// there too.
pub fn has_version(major: i32, minor: i32, features: &[&str]) -> bool {
    (VERSION.0, VERSION.1) > (major, minor)
        || (VERSION.0, VERSION.1) == (major, minor) && features.iter().all(|f| UNRELEASED_FEATURES.contains(f))
}

/// What only the program itself knows about its build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    pub revision: String,
    pub distributor: String,
    /// The program that runs the config, and its version.
    pub runtime: String,
    pub build_type: String,
    pub compiler: String,
    pub compile_flags: String,
    /// Lines of what was built in.
    pub configuration: String,
}

impl Default for BuildInfo {
    fn default() -> Self {
        let unset = || "unset".to_owned();
        Self {
            revision: unset(),
            distributor: option_env!("DISTRIBUTOR").unwrap_or("Unset").to_owned(),
            runtime: concat!("dux-qt-runtime ", env!("CARGO_PKG_VERSION")).to_owned(),
            build_type: if cfg!(debug_assertions) { "Debug" } else { "Release" }.to_owned(),
            compiler: "rustc".to_owned(),
            compile_flags: String::new(),
            configuration: String::new(),
        }
    }
}

impl BuildInfo {
    /// As in `Quickshell 0.4.93 (revision abc, distributed by Someone)`, without the name.
    pub fn version(&self) -> String {
        let (major, minor, patch) = VERSION;
        format!("{major}.{minor}.{patch} (revision {}, distributed by {})", self.revision, self.distributor)
    }

    /// All there is to know, for a bug report.
    pub fn combined(&self, env: &Env) -> String {
        format!(
            "===== Version Information =====\nQuickshell: {}\nRuntime: {}\n\n\
             ===== Build Information =====\nBuild Type: {}\nCompiler: {}\nCompile Flags: {}\nConfiguration:\n{}\n\n\
             ===== System Information =====\n{}\n\
             ===== Environment (trimmed) =====\n{}",
            self.version(),
            self.runtime,
            self.build_type,
            self.compiler,
            self.compile_flags,
            self.configuration,
            system_info(),
            env_info(env)
        )
    }
}

fn env_info(env: &Env) -> String {
    let prefixes = ["QS_", "QT_", "QML_", "QML2_", "QSG_"];
    let mut out = String::new();
    for (name, value) in env.iter() {
        if name == "XDG_CURRENT_DESKTOP" || prefixes.iter().any(|p| name.starts_with(p)) {
            _ = writeln!(out, "{name}={value}");
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn system_info() -> String {
    let release = |path: &str| match std::fs::read(path) {
        Ok(text) => format!("{path}:\n{}\n", String::from_utf8_lossy(&text)),
        Err(_) => format!("{path}:FAILED TO OPEN\n"),
    };
    format!("{}\n{}{}", gpu::info(), release("/etc/os-release"), release("/etc/lsb-release"))
}

#[cfg(target_os = "macos")]
fn system_info() -> String {
    let system = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").unwrap_or_default();
    let kernel = rustix::system::uname();
    mac_info(&system, &kernel.release().to_string_lossy(), &kernel.machine().to_string_lossy())
}

/// The lines Qt's `QSysInfo` fills, without the marketing name of the version.
#[cfg(any(target_os = "macos", test))]
fn mac_info(system: &str, kernel: &str, architecture: &str) -> String {
    let version = system.split_once("<key>ProductVersion</key>").and_then(|(_, rest)| {
        let (_, rest) = rest.split_once("<string>")?;
        Some(rest.split_once("</string>")?.0)
    });
    format!("OS: macOS {}\nKernel: darwin {kernel}\nArchitecture: {architecture}\n", version.unwrap_or("unknown"))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn system_info() -> String {
    format!("OS: {}\nArchitecture: {}\n", std::env::consts::OS, std::env::consts::ARCH)
}

/// Devices as libdrm would list them, but from sysfs.
#[cfg(target_os = "linux")]
mod gpu {
    use std::fmt::Write;
    use std::path::Path;

    use crate::qt::path::sorted_entries;

    pub fn info() -> String {
        let mut out = String::new();
        for device in sorted_entries(Path::new("/sys/class/drm")) {
            let Some(name) = device.file_name().and_then(|n| n.to_str()).filter(|n| n.starts_with("renderD")) else {
                continue;
            };
            let node = Path::new("/dev/dri").join(name);
            let read = |name: &str| std::fs::read_to_string(device.join("device").join(name)).ok();
            let hex = |name: &str| read(name).and_then(|id| Some(id.trim().strip_prefix("0x")?.to_owned()));
            let product = match (hex("vendor"), hex("device")) {
                (Some(vendor), Some(device)) => format!("{vendor}:{device}"),
                _ => "unknown".to_owned(),
            };
            let address = read("uevent").and_then(|uevent| {
                let slot = uevent.lines().find_map(|l| l.strip_prefix("PCI_SLOT_NAME="))?;
                Some(format!("PCI {}", slot.split_once(':')?.1))
            });
            _ = writeln!(
                out,
                "GPU {}\n  Driver: {}\n  Model: {product}\n  Address: {}",
                node.display(),
                driver(&device.join("device")),
                address.as_deref().unwrap_or("unknown")
            );
        }
        out
    }

    /// libdrm asks the device itself, which takes an ioctl.
    fn driver(device: &Path) -> String {
        let Ok(driver) = device.join("driver").canonicalize() else { return "unknown".to_owned() };
        let name = driver.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Only modules from outside the kernel have a version of their own.
        match std::fs::read_to_string(driver.join("module/version")) {
            Ok(version) => format!("{name} {}", version.trim()),
            Err(_) => name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_macos() {
        let system = "<dict>\n\t<key>ProductName</key>\n\t<string>macOS</string>\n\t<key>ProductVersion</key>\n\t\
                      <string>26.1</string>\n</dict>";
        assert_eq!(mac_info(system, "25.1.0", "arm64"), "OS: macOS 26.1\nKernel: darwin 25.1.0\nArchitecture: arm64\n");
        assert!(mac_info("", "", "").starts_with("OS: macOS unknown\n"));
    }

    #[test]
    fn versions_compare_without_the_patch() {
        assert!(has_version(0, 3, &["anything"]));
        assert!(has_version(0, 4, &[]));
        assert!(has_version(0, 4, &["icon-color"]));
        assert!(!has_version(0, 4, &["something-else"]));
        assert!(!has_version(0, 5, &[]));
        assert!(!has_version(1, 0, &[]));
    }

    #[test]
    fn only_telling_variables_are_shown() {
        let env = Env::from_iter([("QS_X", "1"), ("SECRET", "2"), ("XDG_CURRENT_DESKTOP", "a"), ("QML2_IMPORT", "b")]);
        assert_eq!(env_info(&env), "QML2_IMPORT=b\nQS_X=1\nXDG_CURRENT_DESKTOP=a\n");
    }
}
