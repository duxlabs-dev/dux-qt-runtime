use super::*;
use dux_engine::{Native, Slot, class};
use std::env::consts::{ARCH, OS};
class! {
    pub SYSTEM "SystemInformation":dux_engine::builtin::QT_OBJECT,mod system {
        kind: Kind::Singleton;
        state: |_|Rc::new(Info);
        props {
            WORD "wordSize":Ty::Int,flag::CONSTANT|flag::READONLY;
            ORDER "byteOrder":Ty::Enum("Endian"),flag::CONSTANT|flag::READONLY;
            BUILD "buildCpuArchitecture":Ty::String,flag::CONSTANT|flag::READONLY;
            CURRENT "currentCpuArchitecture":Ty::String,flag::CONSTANT|flag::READONLY;
            ABI "buildAbi":Ty::String,flag::CONSTANT|flag::READONLY;
            KERNEL "kernelType":Ty::String,flag::CONSTANT|flag::READONLY;
            RELEASE "kernelVersion":Ty::String,flag::CONSTANT|flag::READONLY;
            PRODUCT "productType":Ty::String,flag::CONSTANT|flag::READONLY;
            VERSION "productVersion":Ty::String,flag::CONSTANT|flag::READONLY;
            PRETTY "prettyProductName":Ty::String,flag::CONSTANT|flag::READONLY;
            HOST "machineHostName":Ty::String,flag::CONSTANT|flag::READONLY;
            MACHINE "machineUniqueId":Ty::Var,flag::COMPUTED|flag::READONLY;
            BOOT "bootUniqueId":Ty::Var,flag::COMPUTED|flag::READONLY;
        }
        enums{"Endian"{Big=0,Little=1}}
    }
}
use self::system::*;
struct Info;
fn arch(name: &str) -> &str {
    match name {
        "aarch64" => "arm64",
        "x86" | "i386" | "i686" => "i386",
        "amd64" => "x86_64",
        _ => name,
    }
}
impl Native for Info {
    fn begin(&self, o: &Obj) {
        let little = cfg!(target_endian = "little");
        o.set_quiet(WORD, usize::BITS as i32);
        o.set_quiet(ORDER, i32::from(little));
        let set = |slot: Slot, v: &str| o.set_quiet(slot, Value::str(v));
        let build = arch(ARCH);
        set(BUILD, build);
        set(
            ABI,
            &format!(
                "{}-{}-{}",
                build,
                if little { "little_endian" } else { "big_endian" },
                if usize::BITS == 32 {
                    "ilp32"
                } else if cfg!(windows) {
                    "llp64"
                } else {
                    "lp64"
                }
            ),
        );
        #[cfg(unix)]
        {
            let u = rustix::system::uname();
            set(CURRENT, arch(&u.machine().to_string_lossy()));
            set(KERNEL, &u.sysname().to_string_lossy().to_lowercase());
            set(RELEASE, &u.release().to_string_lossy());
            set(HOST, &u.nodename().to_string_lossy());
        }
        #[cfg(not(unix))]
        {
            set(CURRENT, build);
            set(KERNEL, OS);
            set(RELEASE, "unknown");
            set(HOST, config(o).var("COMPUTERNAME").unwrap_or(""));
        }
        let release = if cfg!(target_os = "linux") {
            let read = std::fs::read_to_string;
            read("/etc/os-release").or_else(|_| read("/usr/lib/os-release")).unwrap_or_default()
        } else {
            String::new()
        };
        let field = |key: &str| release.lines().find_map(|s| s.strip_prefix(key)).map(|s| s.trim_matches('"'));
        set(PRODUCT, field("ID=").unwrap_or(OS));
        set(VERSION, field("VERSION_ID=").unwrap_or("unknown"));
        set(PRETTY, field("PRETTY_NAME=").unwrap_or(OS));
    }
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        let data = if cfg!(target_os = "linux") {
            let file = if slot == MACHINE { "/etc/machine-id" } else { "/proc/sys/kernel/random/boot_id" };
            std::fs::read_to_string(file).unwrap_or_default().trim().to_owned()
        } else {
            String::new()
        };
        let js = o.engine().js();
        js.with(|c| {
            let v = c.new_bytes(data.as_bytes());
            js.from_js(c, v)
        })
    }
}
pub fn register(e: &Engine) {
    e.register("QtCore", &["QtQml"], &[("SystemInformation", &SYSTEM)])
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn the_id_of_the_boot_keeps_its_dashes() {
        let o = crate::tests::create(
            "import QtQml\nimport QtCore\nQtObject { property int size: SystemInformation.bootUniqueId.byteLength }",
            LabsConfig::default(),
        );
        let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
        assert_eq!(o.get_named("size").unwrap().number(), id.trim().len() as f64);
        o.destroy();
    }
}
