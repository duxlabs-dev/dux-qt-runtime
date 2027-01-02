//! Workers as a shell starts them, with bubblewrap and all that confines them.
//!
//! This program is the shell, and the worker as well: that is started from the file the runtime is in.

#[cfg(target_os = "linux")]
#[path = "sandbox/linux.rs"]
mod linux;

fn main() {
    #[cfg(target_os = "linux")]
    std::process::exit(linux::main());
}
